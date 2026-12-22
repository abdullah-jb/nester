//! What the canvas draws: part outlines flattened once per item, and a scene of sheets and placements in
//! world millimetres (Y up), built from a nesting result or as a preview of the job's parts.

use nest_core::job::sheet_parts;
use nest_core::project::{Job, NestPlan};
use nest_engine::model::{Axis, Corner};
use nest_engine::solution::Solution;
use nest_geom::orig::BBox;
use nest_geom::polygonize::flatten;
use nest_geom::{Affine2, P2, PartGeometry};
use std::sync::Arc;

/// Flattened geometry of one item (local coordinates, mm).
pub struct ItemGeo {
    /// Outer contours and holes (even-odd fill).
    pub rings: Vec<Vec<P2>>,
    /// Marking paths (open or closed).
    pub marks: Vec<Vec<P2>>,
    /// Local bounding box.
    pub bbox: BBox,
    /// Label anchor and the radius available there.
    pub anchor: Option<(P2, f64)>,
}

impl ItemGeo {
    /// Flattens a part with a chord tolerance relative to its size.
    pub fn new(g: &PartGeometry) -> ItemGeo {
        let bbox = g.bbox();
        let size = if bbox.is_empty() {
            1.0
        } else {
            bbox.width().max(bbox.height())
        };
        let tol = (size / 2000.0).clamp(0.01, 0.5);
        let mut rings = Vec::new();
        for i in &g.islands {
            rings.push(flatten(&i.outer.edges, tol, true));
            for h in &i.holes {
                rings.push(flatten(&h.edges, tol, true));
            }
        }
        let marks = g
            .marks
            .iter()
            .map(|m| flatten(&m.edges, tol, m.closed))
            .collect();
        ItemGeo {
            rings,
            marks,
            bbox,
            anchor: nest_render::label_anchor(g),
        }
    }

    /// Point inside the part (even-odd over all rings), local coordinates.
    pub fn contains(&self, p: P2) -> bool {
        if self.bbox.is_empty() || !self.bbox.contains(p) {
            return false;
        }
        let mut inside = false;
        for r in &self.rings {
            let n = r.len();
            let mut j = n.wrapping_sub(1);
            for i in 0..n {
                let (a, b) = (r[i], r[j]);
                if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x
                {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    }
}

/// One sheet in the scene.
#[derive(Clone, Debug)]
pub struct SceneSheet {
    /// World offset of the sheet's origin.
    pub origin: P2,
    /// Size (x, y), mm.
    pub size: (f64, f64),
    /// Edge margin, mm.
    pub edge: f64,
    /// Spacing between parts, mm.
    pub spacing: f64,
    /// Repeat count.
    pub repeat: u32,
    /// Utilization of this layout (net).
    pub utilization: f64,
    /// Used length, mm.
    pub used_length: f64,
    /// Number of parts.
    pub parts: usize,
    /// Material label.
    pub material: String,
    /// Remnant (length, width), mm.
    pub remnant: Option<(f64, f64)>,
    /// The sheet fills up along Y (`nest.fill_direction`), otherwise along X.
    pub fill_y: bool,
    /// Filling starts at the far end of that axis (right or top start corner).
    pub from_max: bool,
}

impl SceneSheet {
    /// The sheet cut at the used length: (used part, the rest beyond it), world mm. `None` when nothing is
    /// left beyond the parts.
    pub fn used_split(&self) -> Option<(BBox, BBox)> {
        let full = self.rect();
        let len = if self.fill_y {
            self.size.1
        } else {
            self.size.0
        };
        if self.used_length <= 0.0 || self.used_length >= len - 1.0 {
            return None;
        }
        let at = match (self.fill_y, self.from_max) {
            (false, false) => full.min.x + self.used_length,
            (false, true) => full.max.x - self.used_length,
            (true, false) => full.min.y + self.used_length,
            (true, true) => full.max.y - self.used_length,
        };
        let (mut low, mut high) = (full, full);
        if self.fill_y {
            low.max.y = at;
            high.min.y = at;
        } else {
            low.max.x = at;
            high.min.x = at;
        }
        Some(if self.from_max {
            (high, low)
        } else {
            (low, high)
        })
    }

    /// World rectangle.
    pub fn rect(&self) -> BBox {
        BBox::EMPTY.include(self.origin).include(P2::new(
            self.origin.x + self.size.0,
            self.origin.y + self.size.1,
        ))
    }
}

/// One placed part.
#[derive(Clone, Debug)]
pub struct ScenePart {
    /// Item index.
    pub item: usize,
    /// Local → world.
    pub transform: Affine2,
    /// World bounding box.
    pub bbox: BBox,
    /// Sheet index (`None` in the preview).
    pub sheet: Option<usize>,
    /// Rotation in degrees (for the tooltip).
    pub angle: f64,
    /// Mirrored.
    pub mirrored: bool,
    /// Placed by the gap filler (drawn in its own style).
    pub filler: bool,
}

/// Everything the canvas draws.
pub struct Scene {
    /// Sheets.
    pub sheets: Vec<SceneSheet>,
    /// Parts.
    pub parts: Vec<ScenePart>,
    /// World bounds.
    pub bounds: BBox,
    /// Preview labels: (item, world position, quantity).
    pub preview_labels: Vec<(usize, P2, u32)>,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            sheets: Vec::new(),
            parts: Vec::new(),
            bounds: BBox::EMPTY,
            preview_labels: Vec::new(),
        }
    }
}

fn world_bbox(local: &BBox, t: &Affine2) -> BBox {
    if local.is_empty() {
        return BBox::EMPTY;
    }
    [
        local.min,
        P2::new(local.max.x, local.min.y),
        local.max,
        P2::new(local.min.x, local.max.y),
    ]
    .into_iter()
    .fold(BBox::EMPTY, |b, p| b.include(t.apply(p)))
}

/// Gap between sheets, as a fraction of the larger sheet side.
const SHEET_GAP: f64 = 0.10;

impl Scene {
    /// Sheets of a solution, stacked top to bottom in order (group by group).
    pub fn from_solution(sol: &Solution, plan: &NestPlan, geo: &[Arc<ItemGeo>]) -> Scene {
        let mut s = Scene::default();
        let mut y = 0.0f64;
        let sol = plan.resolve(sol);
        let job_parts = plan.job_part_count();
        for g in &sol.groups {
            let Some(gp) = plan.group(g.group) else {
                continue;
            };
            let (w, h) = gp.settings.sheet;
            for sh in &g.sheets {
                let origin = P2::new(0.0, y - h);
                let placed = sheet_parts(sh);
                let net: f64 = placed
                    .iter()
                    // filler never counts towards the job's figures (§9.1.6)
                    .filter(|(i, _)| *i < job_parts)
                    .filter_map(|(i, _)| plan.parts.get(*i))
                    .map(|p| p.geometry.net_area())
                    .sum();
                let idx = s.sheets.len();
                s.sheets.push(SceneSheet {
                    origin,
                    size: (w, h),
                    edge: gp.settings.edge_margin,
                    spacing: gp.settings.spacing,
                    repeat: sh.repeat,
                    utilization: if w * h > 0.0 { net / (w * h) } else { 0.0 },
                    used_length: sh.used_length,
                    parts: placed.iter().filter(|(i, _)| *i < job_parts).count(),
                    material: gp.material_label.clone(),
                    remnant: sh.remnant,
                    fill_y: gp.settings.fill_dir == Axis::Y,
                    from_max: match gp.settings.fill_dir {
                        Axis::X => matches!(
                            gp.settings.start_corner,
                            Corner::BottomRight | Corner::TopRight
                        ),
                        Axis::Y => {
                            matches!(gp.settings.start_corner, Corner::TopLeft | Corner::TopRight)
                        }
                    },
                });
                for (item, t) in placed {
                    let world = Affine2::translate(origin.x, origin.y).then_after(&t);
                    let bbox = geo
                        .get(item)
                        .map_or(BBox::EMPTY, |g| world_bbox(&g.bbox, &world));
                    let mirrored = t.is_mirror();
                    let angle = t.c.atan2(if mirrored { -t.a } else { t.a }).to_degrees();
                    s.parts.push(ScenePart {
                        item,
                        transform: world,
                        bbox,
                        sheet: Some(idx),
                        angle: (angle + 360.0) % 360.0,
                        mirrored,
                        filler: item >= job_parts,
                    });
                }
                y -= h * (1.0 + SHEET_GAP);
            }
        }
        s.bounds = s
            .sheets
            .iter()
            .fold(BBox::EMPTY, |b, sh| b.union(sh.rect()));
        s
    }

    /// The job's parts side by side (one of each, quantity as a label), rows of about square shape.
    pub fn preview(job: &Job, geo: &[Arc<ItemGeo>]) -> Scene {
        let mut s = Scene::default();
        let sizes: Vec<(f64, f64)> = geo
            .iter()
            .map(|g| {
                if g.bbox.is_empty() {
                    (1.0, 1.0)
                } else {
                    (g.bbox.width(), g.bbox.height())
                }
            })
            .collect();
        let area: f64 = sizes.iter().map(|(w, h)| w * h).sum();
        let max_w = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
        let row_w = (area.sqrt() * 1.6).max(max_w);
        let gap = (area.sqrt() * 0.04).max(5.0);
        let (mut x, mut y, mut row_h) = (0.0f64, 0.0f64, 0.0f64);
        for (i, g) in geo.iter().enumerate() {
            let (w, h) = sizes[i];
            if x > 0.0 && x + w > row_w {
                x = 0.0;
                y -= row_h + gap * 2.5;
                row_h = 0.0;
            }
            let t = Affine2::translate(x - g.bbox.min.x, y - h - g.bbox.min.y);
            s.parts.push(ScenePart {
                item: i,
                transform: t,
                bbox: world_bbox(&g.bbox, &t),
                sheet: None,
                angle: 0.0,
                mirrored: false,
                filler: false,
            });
            let qty = job.items.get(i).map_or(0, |it| it.qty);
            s.preview_labels
                .push((i, P2::new(x + w / 2.0, y - h - gap * 0.4), qty));
            x += w + gap;
            row_h = row_h.max(h);
        }
        s.bounds = s
            .parts
            .iter()
            .fold(BBox::EMPTY, |b, p| b.union(p.bbox))
            .grow(gap);
        s
    }

    /// The topmost part under a world point.
    pub fn hit(&self, p: P2, geo: &[Arc<ItemGeo>]) -> Option<usize> {
        self.parts.iter().rposition(|sp| {
            sp.bbox.contains(p)
                && sp
                    .transform
                    .inverse()
                    .is_some_and(|inv| geo.get(sp.item).is_some_and(|g| g.contains(inv.apply(p))))
        })
    }

    /// The sheet under a world point.
    pub fn sheet_at(&self, p: P2) -> Option<usize> {
        self.sheets.iter().position(|s| s.rect().contains(p))
    }
}

/// Camera: world point at the canvas centre and pixels per mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: P2,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            center: P2::new(0.0, 0.0),
            zoom: 0.2,
        }
    }
}

impl Camera {
    /// Fits a world box into a canvas of `w × h` px with a margin.
    pub fn fit(b: BBox, w: f32, h: f32) -> Camera {
        if b.is_empty() || w <= 1.0 || h <= 1.0 {
            return Camera::default();
        }
        let margin = 0.06;
        let zx = f64::from(w) * (1.0 - 2.0 * margin) / b.width().max(1e-6);
        let zy = f64::from(h) * (1.0 - 2.0 * margin) / b.height().max(1e-6);
        Camera {
            center: P2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0),
            zoom: zx.min(zy).clamp(1e-4, 1e3),
        }
    }

    /// World → screen (canvas pixels, Y down).
    pub fn to_screen(self, p: P2, w: f32, h: f32) -> iced::Point {
        iced::Point::new(
            ((p.x - self.center.x) * self.zoom + f64::from(w) / 2.0) as f32,
            (f64::from(h) / 2.0 - (p.y - self.center.y) * self.zoom) as f32,
        )
    }

    /// Screen → world.
    pub fn to_world(self, s: iced::Point, w: f32, h: f32) -> P2 {
        P2::new(
            (f64::from(s.x) - f64::from(w) / 2.0) / self.zoom + self.center.x,
            (f64::from(h) / 2.0 - f64::from(s.y)) / self.zoom + self.center.y,
        )
    }

    /// Pans by a screen delta.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.center.x -= f64::from(dx) / self.zoom;
        self.center.y += f64::from(dy) / self.zoom;
    }

    /// Zooms by `f` keeping the world point under `s` fixed.
    pub fn zoom_at(&mut self, f: f64, s: iced::Point, w: f32, h: f32) {
        let before = self.to_world(s, w, h);
        self.zoom = (self.zoom * f).clamp(1e-4, 1e3);
        let after = self.to_world(s, w, h);
        self.center.x += before.x - after.x;
        self.center.y += before.y - after.y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_round_trips() {
        let mut c = Camera::fit(
            BBox::EMPTY
                .include(P2::new(0.0, 0.0))
                .include(P2::new(3000.0, 1500.0)),
            1000.0,
            600.0,
        );
        let p = P2::new(123.0, 456.0);
        let s = c.to_screen(p, 1000.0, 600.0);
        let q = c.to_world(s, 1000.0, 600.0);
        assert!((p.x - q.x).abs() < 1e-3 && (p.y - q.y).abs() < 1e-3);
        let anchor = iced::Point::new(200.0, 100.0);
        let w0 = c.to_world(anchor, 1000.0, 600.0);
        c.zoom_at(2.0, anchor, 1000.0, 600.0);
        let w1 = c.to_world(anchor, 1000.0, 600.0);
        assert!((w0.x - w1.x).abs() < 1e-6 && (w0.y - w1.y).abs() < 1e-6);
    }

    #[test]
    fn hit_test_respects_holes() {
        use nest_geom::{Contour, Island};
        let outer = Contour::polygon(&[
            P2::new(0.0, 0.0),
            P2::new(100.0, 0.0),
            P2::new(100.0, 100.0),
            P2::new(0.0, 100.0),
        ]);
        let mut hole = Contour::circle(P2::new(50.0, 50.0), 20.0);
        hole.orient(false);
        let g = PartGeometry {
            islands: vec![Island {
                outer,
                holes: vec![hole],
            }],
            marks: Vec::new(),
            texts: Vec::new(),
        };
        let ig = ItemGeo::new(&g);
        assert!(ig.contains(P2::new(10.0, 10.0)));
        assert!(!ig.contains(P2::new(50.0, 50.0)));
        assert!(!ig.contains(P2::new(150.0, 50.0)));
    }
}
