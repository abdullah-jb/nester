//! Pair clustering (PLAN §8.9): for items with a large quantity, find a rigid pair of two copies whose
//! convex hull is clearly smaller than two separate hulls, and nest pairs as composite items.

use crate::angles::{AngleSet, FULL_TURN, QUARTER_TURN};
use crate::collide::{Dir, LayoutIndex, Margins};
use crate::model::ItemSpec;
use crate::shapes::{CollisionShape, PartShapes, ShapeCache, transform_point};
use nest_geom::ops::GeomError;
use nest_geom::surrogate::convex_hull;
use nest_geom::{Affine2, IP, IPoly, IPolyHoles, MilliDeg, PartGeometry, Pose, Um};
use std::sync::Arc;

/// A pair is used when its hull area is below this fraction of two single hulls.
pub const PAIR_GAIN: f64 = 0.95;
/// Approach directions sampled per pose of the second copy.
pub const PAIR_DIRECTIONS: usize = 16;

/// A member of a composite: pose relative to the composite's local origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Member {
    /// Rotation.
    pub angle: MilliDeg,
    /// Mirrored.
    pub mirror: bool,
    /// Offset of the member's local origin (µm).
    pub at: IP,
}

impl Member {
    /// The member's pose when the composite is placed at `pose` (composites are never mirrored).
    pub fn world(&self, pose: Pose) -> Pose {
        let sc = (f64::from(pose.rot) / 1000.0).to_radians().sin_cos();
        let o = transform_point(self.at, pose.rot, false, sc);
        Pose::new(
            pose.x + o.x,
            pose.y + o.y,
            i64::from(pose.rot) + i64::from(self.angle),
            self.mirror,
        )
    }
}

/// A rigid pair of two copies of one item.
#[derive(Clone, Debug)]
pub struct Pair {
    /// Both members.
    pub members: [Member; 2],
    /// Geometry and shapes of the composite.
    pub shapes: Arc<PartShapes>,
    /// Allowed composite angles (both members stay on allowed angles).
    pub angles: AngleSet,
    /// Hull area of the pair / (2 × single hull area).
    pub ratio: f64,
}

fn hull_area2(polys: &[(&IPoly, IP)]) -> i128 {
    convex_hull(
        polys
            .iter()
            .flat_map(|(p, d)| p.pts.iter().map(move |q| q.offset(d.x, d.y))),
    )
    .area2()
}

fn composite_geometry(g: &PartGeometry, m: &[Member; 2]) -> Option<PartGeometry> {
    let mut out = PartGeometry::default();
    for mem in m {
        let t: Affine2 = Pose::new(mem.at.x, mem.at.y, i64::from(mem.angle), mem.mirror).affine();
        let gi = g.transform(&t)?;
        out.islands.extend(gi.islands);
        out.marks.extend(gi.marks);
        out.texts.extend(gi.texts);
    }
    Some(out)
}

/// Searches the best pair of an item (PLAN §8.9). `None` when no pair gains enough or the angles do not
/// allow one.
pub fn find_pair(
    item: &ItemSpec,
    cache: &ShapeCache,
    spacing: Um,
) -> Result<Option<Pair>, GeomError> {
    let Some(&a0) = item.angles.normal.first() else {
        return Ok(None);
    };
    let a = cache.get(&item.shapes, a0, false, spacing)?;
    let single = a.hull.area2();
    if single <= 0 {
        return Ok(None);
    }
    // second copy: half turn first, then the other quarter turns and the mirrored ones
    let mut b_poses: Vec<(MilliDeg, bool)> = Vec::new();
    for (d, m) in [
        (180_000, false),
        (90_000, false),
        (270_000, false),
        (0, true),
        (180_000, true),
    ] {
        let ang = (a0 + d).rem_euclid(FULL_TURN);
        if item.angles.allows(ang, m) {
            b_poses.push((ang, m));
        }
    }
    let size = a.bbox.width().max(a.bbox.height());
    let outline = IPolyHoles {
        outer: IPoly::new(vec![
            IP::new(-8 * size, -8 * size),
            IP::new(8 * size, -8 * size),
            IP::new(8 * size, 8 * size),
            IP::new(-8 * size, 8 * size),
        ]),
        holes: Vec::new(),
    };
    let margins = Margins {
        spacing,
        edge_margin: 0,
        zone_margin: 0,
    };
    let mut idx = LayoutIndex::new(&outline, &[], margins, Some(size.max(1_000)))?;
    idx.insert(0, a.clone(), IP::new(0, 0));
    let mut best: Option<(i128, MilliDeg, bool, IP)> = None;
    for &(ang, m) in &b_poses {
        let b: Arc<CollisionShape> = cache.get(&item.shapes, ang, m, spacing)?;
        for k in 0..PAIR_DIRECTIONS {
            let phi = std::f64::consts::TAU * k as f64 / PAIR_DIRECTIONS as f64;
            let r = 3.0 * size as f64;
            let mut at = IP::new((r * phi.cos()).round() as Um, (r * phi.sin()).round() as Um);
            if idx.collides(&b, at, &[]) {
                continue;
            }
            for _ in 0..8 {
                let dx = if at.x > 0 { Dir::Left } else { Dir::Right };
                let dy = if at.y > 0 { Dir::Down } else { Dir::Up };
                let p1 = idx.push_to_contact(&b, at, dx, &[]);
                let p2 = idx.push_to_contact(&b, p1, dy, &[]);
                if p2 == at {
                    break;
                }
                at = p2;
            }
            let mut parts: Vec<(&IPoly, IP)> = a.polys.iter().map(|p| (p, IP::new(0, 0))).collect();
            parts.extend(b.polys.iter().map(|p| (p, at)));
            let area = hull_area2(&parts);
            if best.is_none_or(|x| area < x.0) {
                best = Some((area, ang, m, at));
            }
        }
    }
    let Some((area, ang_b, mir_b, off)) = best else {
        return Ok(None);
    };
    let ratio = area as f64 / (2.0 * single as f64);
    if ratio >= PAIR_GAIN {
        return Ok(None);
    }
    // centre the composite on its outline centroid (whole µm)
    let mut members = [
        Member {
            angle: a0,
            mirror: false,
            at: IP::new(0, 0),
        },
        Member {
            angle: ang_b,
            mirror: mir_b,
            at: off,
        },
    ];
    let Some(g0) = composite_geometry(&item.shapes.geometry, &members) else {
        return Ok(None);
    };
    let c = g0.centroid();
    let shift = IP::new((c.x * 1000.0).round() as Um, (c.y * 1000.0).round() as Um);
    for mem in &mut members {
        mem.at = IP::new(mem.at.x - shift.x, mem.at.y - shift.y);
    }
    let Some(geometry) = composite_geometry(&item.shapes.geometry, &members) else {
        return Ok(None);
    };
    let shapes = Arc::new(PartShapes::new(item.shapes.key | (1 << 63), geometry));
    // composite angles: quarter turns that keep both members on allowed angles
    let mut normal: Vec<MilliDeg> = (0..4)
        .map(|k| k * QUARTER_TURN)
        .filter(|&t| {
            members.iter().all(|mem| {
                item.angles
                    .allows((mem.angle + t).rem_euclid(FULL_TURN), mem.mirror)
            })
        })
        .collect();
    normal.sort_unstable();
    if normal.is_empty() {
        return Ok(None);
    }
    Ok(Some(Pair {
        members,
        shapes,
        angles: AngleSet {
            normal,
            mirrored: Vec::new(),
            smart_added: false,
        },
        ratio,
    }))
}
