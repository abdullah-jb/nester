//! Allowed angles per item (PLAN §8.3): rotation mode, smart alignment angles, grain lock, symmetry
//! reduction and mirroring, resolved once into an [`AngleSet`].
//!
//! Smart angles come from the convex hull of the part's conservative outline at angle 0: the orientation of
//! the minimum-area rectangle (rotating calipers) and the direction of the longest hull edge, when it is
//! unique up to quarter turns. For mirrored poses the alignment angles are mirrored too (an edge at θ is at
//! −θ after the mirror), so each side has its own list.

use crate::shapes::PartShapes;
use nest_geom::surrogate::convex_hull;
use nest_geom::{IP, MilliDeg};

/// A full turn in millidegrees.
pub const FULL_TURN: MilliDeg = 360_000;
/// A quarter turn in millidegrees.
pub const QUARTER_TURN: MilliDeg = 90_000;

/// Rotation mode (`nest.rotation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RotationMode {
    /// Only 0°.
    None,
    /// Quarter turns.
    Step90,
    /// Every 10°.
    Step10,
    /// Every 5°.
    Step5,
    /// Every 1°.
    Step1,
    /// Every `s` millidegrees (`nest.rotation_custom_deg`, 0.001° resolution).
    Custom(MilliDeg),
}

impl RotationMode {
    /// The step in millidegrees (a full turn for `None`).
    pub fn step(self) -> MilliDeg {
        match self {
            RotationMode::None => FULL_TURN,
            RotationMode::Step90 => 90_000,
            RotationMode::Step10 => 10_000,
            RotationMode::Step5 => 5_000,
            RotationMode::Step1 => 1_000,
            RotationMode::Custom(s) => s.clamp(1, FULL_TURN),
        }
    }
}

/// Grain lock (`nest.grain_lock`, only with `features.grain`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grain {
    /// No constraint.
    #[default]
    None,
    /// 0° or 180° only.
    ZeroOr180,
    /// 0° only.
    Fixed,
}

/// Everything that decides an item's angles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AngleRequest {
    /// Rotation mode.
    pub mode: RotationMode,
    /// Add alignment angles (`nest.smart_angles`).
    pub smart: bool,
    /// Grain lock (overrides the mode).
    pub grain: Grain,
    /// Rotational symmetry order (0 = circle: any angle is the same; 1 = none).
    pub symmetry: u32,
    /// Mirroring allowed (`nest.mirror` with `features.mirror`).
    pub mirror: bool,
    /// The mirror image equals the part up to a rotation.
    pub mirror_symmetric: bool,
}

impl Default for AngleRequest {
    fn default() -> Self {
        AngleRequest {
            mode: RotationMode::Step90,
            smart: true,
            grain: Grain::None,
            symmetry: 1,
            mirror: false,
            mirror_symmetric: false,
        }
    }
}

/// Alignment angles of a part at angle 0: rotating the part by these makes the minimum-area rectangle or
/// the longest hull edge axis-parallel (mod 90°, rounded to 0.001°).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alignment {
    /// Rotation that aligns the minimum-area rectangle.
    pub rect: Option<MilliDeg>,
    /// Rotation that aligns the longest hull edge (when unique up to quarter turns).
    pub hull_edge: Option<MilliDeg>,
}

impl Alignment {
    /// Alignment of a part from the hull of its conservative outlines.
    pub fn of(part: &PartShapes) -> Alignment {
        let hull = convex_hull(part.base.iter().flat_map(|p| p.outer.pts.iter().copied()));
        Alignment::of_hull(&hull.pts)
    }

    /// Alignment from a CCW convex hull.
    pub fn of_hull(h: &[IP]) -> Alignment {
        let n = h.len();
        if n < 3 {
            return Alignment::default();
        }
        let dir = |i: usize| {
            let (a, b) = (h[i], h[(i + 1) % n]);
            ((b.x - a.x) as f64, (b.y - a.y) as f64)
        };
        // minimum-area rectangle: one side is collinear with a hull edge
        let mut best: Option<(f64, MilliDeg)> = None;
        for i in 0..n {
            let (dx, dy) = dir(i);
            let len = dx.hypot(dy);
            if len == 0.0 {
                continue;
            }
            let (ux, uy) = (dx / len, dy / len);
            let (mut lo_u, mut hi_u, mut lo_v, mut hi_v) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for p in h {
                let (x, y) = ((p.x - h[i].x) as f64, (p.y - h[i].y) as f64);
                let (u, v) = (x * ux + y * uy, -x * uy + y * ux);
                lo_u = lo_u.min(u);
                hi_u = hi_u.max(u);
                lo_v = lo_v.min(v);
                hi_v = hi_v.max(v);
            }
            let area = (hi_u - lo_u) * (hi_v - lo_v);
            let a = align(dy.atan2(dx));
            let better = match best {
                None => true,
                Some((ba, bang)) => {
                    area < ba * (1.0 - 1e-9) || (area <= ba * (1.0 + 1e-9) && a < bang)
                }
            };
            if better {
                best = Some((area, a));
            }
        }
        // longest hull edge, unique up to quarter turns
        let mut longest: Option<(i128, MilliDeg)> = None;
        let mut tie = false;
        for i in 0..n {
            let (a, b) = (h[i], h[(i + 1) % n]);
            let l2 = (b.x - a.x) as i128 * (b.x - a.x) as i128
                + (b.y - a.y) as i128 * (b.y - a.y) as i128;
            let ang = align(((b.y - a.y) as f64).atan2((b.x - a.x) as f64));
            match longest {
                Some((bl, bang)) if l2 == bl => tie |= bang != ang,
                Some((bl, _)) if l2 < bl => {}
                _ => {
                    longest = Some((l2, ang));
                    tie = false;
                }
            }
        }
        Alignment {
            rect: best.map(|b| b.1),
            hull_edge: if tie { None } else { longest.map(|l| l.1) },
        }
    }

    /// The alignment of the mirrored part (x → −x).
    pub fn mirrored(self) -> Alignment {
        let m = |a: MilliDeg| (QUARTER_TURN - a).rem_euclid(QUARTER_TURN);
        Alignment {
            rect: self.rect.map(m),
            hull_edge: self.hull_edge.map(m),
        }
    }
}

/// The rotation (millidegrees, in [0, 90°)) that turns a direction `theta` (radians) axis-parallel.
fn align(theta: f64) -> MilliDeg {
    let deg = -theta.to_degrees();
    let md = (deg * 1000.0).round() as i64;
    md.rem_euclid(i64::from(QUARTER_TURN)) as MilliDeg
}

/// The resolved angles of one item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AngleSet {
    /// Angles for the part as drawn (ascending, in [0, 360°)).
    pub normal: Vec<MilliDeg>,
    /// Angles for the mirrored part (empty when mirroring is off or useless).
    pub mirrored: Vec<MilliDeg>,
    /// Smart angles added angles that the mode alone does not have (UI label "90° + smart").
    pub smart_added: bool,
}

impl AngleSet {
    /// Every (angle, mirror) pose, normal ones first.
    pub fn poses(&self) -> impl Iterator<Item = (MilliDeg, bool)> + '_ {
        self.normal
            .iter()
            .map(|&a| (a, false))
            .chain(self.mirrored.iter().map(|&a| (a, true)))
    }

    /// Number of poses.
    pub fn len(&self) -> usize {
        self.normal.len() + self.mirrored.len()
    }

    /// No poses (never the case for a resolved set).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when the pose is allowed.
    pub fn allows(&self, angle: MilliDeg, mirror: bool) -> bool {
        let a = angle.rem_euclid(FULL_TURN);
        if mirror {
            self.mirrored.binary_search(&a).is_ok()
        } else {
            self.normal.binary_search(&a).is_ok()
        }
    }

    /// Resolves the angles of an item (PLAN §8.3).
    pub fn resolve(req: &AngleRequest, align: Alignment) -> AngleSet {
        let base: Vec<MilliDeg> = match req.grain {
            Grain::ZeroOr180 => vec![0, 180_000],
            Grain::Fixed => vec![0],
            Grain::None => {
                let s = req.mode.step();
                (0..FULL_TURN).step_by(s as usize).collect()
            }
        };
        // "no rotation" means 0° only: smart angles never rotate such a part
        let smart = req.smart && req.grain == Grain::None && req.mode != RotationMode::None;
        let period = match req.symmetry {
            0 => None,
            n => Some(FULL_TURN / n.min(360) as MilliDeg),
        };
        let side = |al: Alignment| -> (Vec<MilliDeg>, bool) {
            let mut v = base.clone();
            if smart {
                for a in [al.rect, al.hull_edge].into_iter().flatten() {
                    for k in 0..4 {
                        v.push((a + k * QUARTER_TURN).rem_euclid(FULL_TURN));
                    }
                }
            }
            let reduce = |v: &mut Vec<MilliDeg>| match period {
                None => {
                    v.clear();
                    v.push(0);
                }
                Some(p) => {
                    for a in v.iter_mut() {
                        *a = a.rem_euclid(p);
                    }
                    v.sort_unstable();
                    v.dedup();
                }
            };
            let mut only_base = base.clone();
            reduce(&mut only_base);
            reduce(&mut v);
            let added = v.len() > only_base.len();
            (v, added)
        };
        let (normal, added) = side(align);
        let (mirrored, added_m) = if req.mirror && !req.mirror_symmetric {
            side(align.mirrored())
        } else {
            (Vec::new(), false)
        };
        AngleSet {
            normal,
            mirrored,
            smart_added: added || added_m,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_geom::{Affine2, Contour, Island, P2, PartGeometry};

    fn req(mode: RotationMode) -> AngleRequest {
        AngleRequest {
            mode,
            smart: false,
            ..AngleRequest::default()
        }
    }

    fn rect_at(w: f64, h: f64, deg: f64) -> PartShapes {
        let c = Contour::polygon(&[
            P2::new(-w / 2.0, -h / 2.0),
            P2::new(w / 2.0, -h / 2.0),
            P2::new(w / 2.0, h / 2.0),
            P2::new(-w / 2.0, h / 2.0),
        ]);
        let c = c
            .transform(&Affine2::rotate_deg(deg))
            .unwrap_or_else(|| panic!("transform"));
        PartShapes::new(
            1,
            PartGeometry {
                islands: vec![Island {
                    outer: c,
                    holes: Vec::new(),
                }],
                ..PartGeometry::default()
            },
        )
    }

    #[test]
    fn every_mode() {
        let none = Alignment::default();
        let n = |m| AngleSet::resolve(&req(m), none).normal.len();
        assert_eq!(n(RotationMode::None), 1);
        assert_eq!(n(RotationMode::Step90), 4);
        assert_eq!(n(RotationMode::Step10), 36);
        assert_eq!(n(RotationMode::Step5), 72);
        assert_eq!(n(RotationMode::Step1), 360);
        assert_eq!(n(RotationMode::Custom(15_000)), 24);
        assert_eq!(n(RotationMode::Custom(7_500)), 48);
        // 0.001° resolution: a 359.999° step gives 0 and 359.999
        assert_eq!(n(RotationMode::Custom(359_999)), 2);
        // nonsense steps are clamped
        assert_eq!(n(RotationMode::Custom(0)), 360_000);
        assert_eq!(n(RotationMode::Custom(400_000)), 1);
        let s = AngleSet::resolve(&req(RotationMode::Step90), none);
        assert_eq!(s.normal, vec![0, 90_000, 180_000, 270_000]);
        assert!(s.mirrored.is_empty() && !s.smart_added);
        assert!(s.allows(-90_000, false) && !s.allows(45_000, false) && !s.allows(0, true));
    }

    #[test]
    fn grain_overrides_the_mode_and_smart_angles() {
        let al = Alignment {
            rect: Some(30_000),
            hull_edge: None,
        };
        let mut r = req(RotationMode::Step1);
        r.smart = true;
        r.grain = Grain::ZeroOr180;
        let s = AngleSet::resolve(&r, al);
        assert_eq!(s.normal, vec![0, 180_000]);
        assert!(!s.smart_added);
        r.grain = Grain::Fixed;
        assert_eq!(AngleSet::resolve(&r, al).normal, vec![0]);
        // rotation "none" stays at 0° even with smart angles on
        let mut none = req(RotationMode::None);
        none.smart = true;
        let s = AngleSet::resolve(&none, al);
        assert_eq!(s.normal, vec![0]);
        assert!(!s.smart_added);
        // a 2-fold symmetric part under 0/180 grain needs only 0
        r.grain = Grain::ZeroOr180;
        r.symmetry = 2;
        assert_eq!(AngleSet::resolve(&r, al).normal, vec![0]);
    }

    #[test]
    fn symmetry_reduction() {
        let none = Alignment::default();
        let mut r = req(RotationMode::Step10);
        r.symmetry = 4;
        assert_eq!(
            AngleSet::resolve(&r, none).normal,
            (0..9).map(|k| k * 10_000).collect::<Vec<_>>()
        );
        r.symmetry = 0; // circle
        assert_eq!(AngleSet::resolve(&r, none).normal, vec![0]);
        r.mode = RotationMode::Step90;
        r.symmetry = 2;
        assert_eq!(AngleSet::resolve(&r, none).normal, vec![0, 90_000]);
        r.symmetry = 3; // 120° period: 0, 90 and 180 mod 120 = 60, 270 mod 120 = 30
        assert_eq!(
            AngleSet::resolve(&r, none).normal,
            vec![0, 30_000, 60_000, 90_000]
        );
        r.symmetry = 1;
        assert_eq!(AngleSet::resolve(&r, none).normal.len(), 4);
    }

    #[test]
    fn smart_angles_align_a_rotated_rectangle() {
        let part = rect_at(200.0, 50.0, 30.0);
        let al = Alignment::of(&part);
        // rotating by −30° (= 330° = 60° mod 90) aligns it
        assert_eq!(al.rect, Some(60_000));
        assert_eq!(al.hull_edge, Some(60_000));
        let mut r = req(RotationMode::Step90);
        r.smart = true;
        let s = AngleSet::resolve(&r, al);
        assert!(s.smart_added);
        assert_eq!(
            s.normal,
            vec![
                0, 60_000, 90_000, 150_000, 180_000, 240_000, 270_000, 330_000
            ]
        );
        // at a smart angle the shape's bbox is the rectangle itself (plus the inflation)
        let shape = part
            .build_shape(330_000, false, 0)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = (
            shape.bbox.width() as f64 / 1000.0,
            shape.bbox.height() as f64 / 1000.0,
        );
        assert!(
            (w - 200.0).abs() < 0.05 && (h - 50.0).abs() < 0.05,
            "{w} × {h}"
        );
        // a step90 mode label: nothing added for an upright part
        let upright = Alignment::of(&rect_at(200.0, 50.0, 0.0));
        assert_eq!(upright.rect, Some(0));
        assert!(!AngleSet::resolve(&r, upright).smart_added);
        // smart angles are reduced by symmetry too (a rectangle is 2-fold symmetric)
        r.symmetry = 2;
        assert_eq!(
            AngleSet::resolve(&r, al).normal,
            vec![0, 60_000, 90_000, 150_000]
        );
    }

    #[test]
    fn longest_edge_ties_are_ignored() {
        // a square: four equal edges at quarter turns → one direction mod 90°
        let sq = [
            IP::new(0, 0),
            IP::new(10, 0),
            IP::new(10, 10),
            IP::new(0, 10),
        ];
        assert_eq!(Alignment::of_hull(&sq).hull_edge, Some(0));
        // a rhombus: four equal edges in two directions that differ mod 90° → ambiguous
        let rh = [
            IP::new(-1000, 0),
            IP::new(0, -500),
            IP::new(1000, 0),
            IP::new(0, 500),
        ];
        let a = Alignment::of_hull(&rh);
        assert_eq!(a.hull_edge, None);
        assert!(a.rect.is_some());
        // degenerate input
        assert_eq!(Alignment::of_hull(&rh[..2]), Alignment::default());
    }

    #[test]
    fn mirror() {
        let al = Alignment {
            rect: Some(60_000),
            hull_edge: None,
        };
        let mut r = req(RotationMode::Step90);
        r.mirror = true;
        let s = AngleSet::resolve(&r, al);
        assert_eq!(s.mirrored, s.normal);
        assert_eq!(s.poses().count(), 8);
        assert!(s.allows(90_000, true));
        // mirror-symmetric parts gain nothing from mirroring
        r.mirror_symmetric = true;
        assert!(AngleSet::resolve(&r, al).mirrored.is_empty());
        // smart angles of the mirrored side are mirrored: 60° → 30°
        r.mirror_symmetric = false;
        r.smart = true;
        let s = AngleSet::resolve(&r, al);
        assert!(s.normal.contains(&60_000) && !s.normal.contains(&30_000));
        assert!(s.mirrored.contains(&30_000) && !s.mirrored.contains(&60_000));
        // the mirrored part of a rotated rectangle is aligned by the mirrored angle
        let part = rect_at(200.0, 50.0, 30.0);
        let alm = Alignment::of(&part).mirrored();
        let a = alm.rect.unwrap_or_else(|| panic!("no angle"));
        let shape = part
            .build_shape(a, true, 0)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let (w, h) = (
            shape.bbox.width() as f64 / 1000.0,
            shape.bbox.height() as f64 / 1000.0,
        );
        assert!(
            ((w - 200.0).abs() < 0.05 && (h - 50.0).abs() < 0.05)
                || ((w - 50.0).abs() < 0.05 && (h - 200.0).abs() < 0.05),
            "{w} × {h}"
        );
    }
}
