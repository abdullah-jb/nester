//! Exact validation of sheet layouts on the original geometry (PLAN §10.1).
//!
//! Every check works on the imported lines and arcs (f64 mm), never on the engine's polygons:
//! - each part lies inside the sheet material, at least `edge_margin` from the sheet boundary;
//! - no part overlaps a forbidden zone, and keeps `zone_margin` from it;
//! - no two parts overlap, and their boundaries are at least `spacing` apart (a part-in-part guest must
//!   sit inside a hole of its host);
//! - placed quantities reach the required quantities (warning otherwise).
//!
//! A distance passes when it is ≥ required − `tol`. Boundary distances use the closed-form
//! segment/arc formulas of `nest_geom::dist`. Material overlap without a boundary crossing (one part
//! inside the other) is found with point-in-material tests; with zero spacing, where parts may touch,
//! crossings are told from touching by sampling each boundary and looking for points deeper than `tol`
//! inside the other part.

use nest_geom::dist::{bbox_gap, edge_edge};
use nest_geom::orig::BBox;
use nest_geom::{Affine2, Contour, Edge, Island, P2, PartGeometry};

/// Validation parameters (mm).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValidationParams {
    /// Minimum distance between parts.
    pub spacing: f64,
    /// Minimum distance between a part and the sheet boundary.
    pub edge_margin: f64,
    /// Minimum distance between a part and a forbidden zone.
    pub zone_margin: f64,
    /// Tolerance (`validate.tolerance_um` / 1000).
    pub tol: f64,
}

impl Default for ValidationParams {
    fn default() -> Self {
        ValidationParams {
            spacing: 0.0,
            edge_margin: 0.0,
            zone_margin: 0.0,
            tol: 0.001,
        }
    }
}

/// One placement to validate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValidationPlacement {
    /// Index of the part (item) in the parts list.
    pub item: usize,
    /// Part coordinates → sheet coordinates (rigid, possibly mirrored).
    pub transform: Affine2,
    /// Placement index of the host when this is a part-in-part guest.
    pub host: Option<usize>,
}

/// One sheet layout to validate (sheet coordinates, mm).
#[derive(Clone, Debug, PartialEq)]
pub struct ValidationSheet {
    /// Sheet material: outline and holes (a rectangle in v1; remnants later).
    pub outline: Island,
    /// Forbidden zones (material regions).
    pub forbidden: Vec<Island>,
    /// Placements.
    pub placements: Vec<ValidationPlacement>,
    /// How many times this layout is cut.
    pub repeat: u32,
}

impl ValidationSheet {
    /// A rectangular sheet `w × h` with its corner at the origin.
    pub fn rectangle(w: f64, h: f64) -> ValidationSheet {
        ValidationSheet {
            outline: Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(w, 0.0),
                    P2::new(w, h),
                    P2::new(0.0, h),
                ]),
                holes: Vec::new(),
            },
            forbidden: Vec::new(),
            placements: Vec::new(),
            repeat: 1,
        }
    }
}

/// Kind of violation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViolationKind {
    /// The part is not inside the sheet material.
    OutsideSheet,
    /// The part is closer to the sheet boundary than the edge margin.
    EdgeMargin,
    /// The part overlaps a forbidden zone.
    ForbiddenZone,
    /// The part is closer to a forbidden zone than the zone margin.
    ZoneMargin,
    /// Two parts overlap.
    Overlap,
    /// Two parts are closer than the spacing.
    Spacing,
    /// A part-in-part guest is not inside a hole of its host.
    GuestNotInHole,
    /// The placement's transform is not a rigid motion, or the item does not exist.
    BadPlacement,
}

/// One error.
#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    /// Kind.
    pub kind: ViolationKind,
    /// Sheet index.
    pub sheet: usize,
    /// Placements involved (one or two).
    pub placements: Vec<usize>,
    /// Forbidden zone index, for zone violations.
    pub zone: Option<usize>,
    /// Where to look (sheet coordinates).
    pub location: Option<P2>,
    /// Measured distance (mm), for distance violations.
    pub measured: Option<f64>,
    /// Required distance (mm), for distance violations.
    pub required: Option<f64>,
}

/// One warning.
#[derive(Clone, Debug, PartialEq)]
pub enum ValidationWarning {
    /// Fewer pieces placed than required.
    QuantityShort {
        /// Item index.
        item: usize,
        /// Pieces placed (with sheet repeats).
        placed: u64,
        /// Pieces required.
        required: u64,
    },
}

/// Result of a validation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValidationReport {
    /// Errors (export is blocked unless `validate.block_export_on_error = false`).
    pub errors: Vec<Violation>,
    /// Warnings.
    pub warnings: Vec<ValidationWarning>,
}

impl ValidationReport {
    /// True when there are no errors.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }
}

/// A placed part (or a sheet, or a zone) in sheet coordinates.
struct Body {
    islands: Vec<Island>,
    edges: Vec<Edge>,
    ebox: Vec<BBox>,
    bbox: BBox,
}

impl Body {
    fn new(islands: Vec<Island>) -> Body {
        let mut edges = Vec::new();
        for i in &islands {
            for c in std::iter::once(&i.outer).chain(&i.holes) {
                edges.extend(c.edges.iter().copied());
            }
        }
        let ebox: Vec<BBox> = edges.iter().map(Edge::bbox).collect();
        let bbox = ebox.iter().fold(BBox::EMPTY, |b, e| b.union(*e));
        Body {
            islands,
            edges,
            ebox,
            bbox,
        }
    }

    /// Point inside the material (inside an island outline, outside its holes).
    fn inside(&self, p: P2) -> bool {
        self.bbox.contains(p) && self.islands.iter().any(|i| i.contains(p))
    }

    /// Distance from a point to the boundary.
    fn boundary_distance(&self, p: P2) -> f64 {
        self.edges
            .iter()
            .map(|e| e.distance_to(p))
            .fold(f64::INFINITY, f64::min)
    }

    /// One point on each island outline (for containment tests).
    fn probe_points(&self) -> Vec<P2> {
        self.islands
            .iter()
            .filter_map(|i| i.outer.edges.first().map(|e| e.point_at(0.5)))
            .collect()
    }

    /// Boundary samples every `step` mm (and every vertex) on the edges that touch `region`.
    fn samples(&self, step: f64, region: &BBox) -> Vec<P2> {
        let mut out = Vec::new();
        for (e, b) in self.edges.iter().zip(&self.ebox) {
            if !b.intersects(region) {
                continue;
            }
            let m = (e.length() / step).ceil().clamp(1.0, 100_000.0) as usize;
            for k in 0..m {
                out.push(e.point_at(k as f64 / m as f64));
            }
        }
        out
    }
}

/// Smallest boundary distance between two bodies, looking only at edge pairs closer than `cap`; returns
/// the distance and a location, or `None` when every pair is at least `cap` apart.
fn near_distance(a: &Body, b: &Body, cap: f64) -> Option<(f64, P2)> {
    if bbox_gap(&a.bbox, &b.bbox) >= cap {
        return None;
    }
    let bb_a = a.bbox.grow(cap);
    let bb_b = b.bbox.grow(cap);
    let bi: Vec<usize> = (0..b.edges.len())
        .filter(|&j| bb_a.intersects(&b.ebox[j]))
        .collect();
    let mut best: Option<(f64, usize, usize)> = None;
    for (i, ea) in a.edges.iter().enumerate() {
        if !bb_b.intersects(&a.ebox[i]) {
            continue;
        }
        for &j in &bi {
            let bound = best.map_or(cap, |x| x.0.min(cap));
            if bbox_gap(&a.ebox[i], &b.ebox[j]) >= bound {
                continue;
            }
            let d = edge_edge(ea, &b.edges[j]);
            if best.is_none_or(|x| d < x.0) {
                best = Some((d, i, j));
            }
        }
    }
    best.map(|(d, i, j)| {
        // location: the sample of edge i closest to edge j
        let ea = &a.edges[i];
        let eb = &b.edges[j];
        let p = (0..=16)
            .map(|k| ea.point_at(f64::from(k) / 16.0))
            .min_by(|p, q| eb.distance_to(*p).total_cmp(&eb.distance_to(*q)))
            .unwrap_or_else(|| ea.start());
        (d, p)
    })
}

/// Sampling step for the crossing test (mm).
const DEPTH_STEP: f64 = 0.05;

/// True when some boundary point of `a` lies inside `b`'s material deeper than `tol`.
fn pokes_into(a: &Body, b: &Body, tol: f64) -> Option<P2> {
    let zone = b.bbox.grow(-tol);
    a.samples(DEPTH_STEP, &b.bbox)
        .into_iter()
        .filter(|p| zone.contains(*p))
        .find(|&p| b.inside(p) && b.boundary_distance(p) > tol)
}

/// Overlap of two material bodies (one inside the other, or crossing boundaries).
fn overlap(a: &Body, b: &Body, d: Option<f64>, tol: f64) -> Option<P2> {
    for p in a.probe_points() {
        if b.inside(p) && b.boundary_distance(p) > tol {
            return Some(p);
        }
    }
    for p in b.probe_points() {
        if a.inside(p) && a.boundary_distance(p) > tol {
            return Some(p);
        }
    }
    if d.is_some_and(|d| d <= tol) {
        return pokes_into(a, b, tol).or_else(|| pokes_into(b, a, tol));
    }
    None
}

/// Part material outside the sheet material: a part point outside the sheet, a sheet hole inside the part,
/// or (with a boundary contact) a part boundary point outside the sheet deeper than `tol`.
fn outside_sheet(part: &Body, sheet: &Body, d: Option<f64>, tol: f64) -> Option<P2> {
    for p in part.probe_points() {
        if !sheet.inside(p) && sheet.boundary_distance(p) > tol {
            return Some(p);
        }
    }
    for h in sheet.islands.iter().flat_map(|i| &i.holes) {
        if let Some(p) = h.edges.first().map(|e| e.point_at(0.5))
            && part.inside(p)
            && part.boundary_distance(p) > tol
        {
            return Some(p);
        }
    }
    if d.is_some_and(|d| d <= tol) {
        let zone = sheet.bbox;
        let everywhere = part.bbox.grow(1.0);
        return part
            .samples(DEPTH_STEP, &everywhere)
            .into_iter()
            .find(|&p| {
                (!zone.contains(p) || !sheet.inside(p)) && sheet.boundary_distance(p) > tol
            });
    }
    None
}

fn is_rigid(t: &Affine2) -> bool {
    let (sx, sy) = t.scale_factors();
    t.is_similarity(1e-9) && (sx - 1.0).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9
}

/// Validates sheet layouts. `required[item]` is the required quantity of each item (missing = 0).
pub fn validate(
    parts: &[PartGeometry],
    sheets: &[ValidationSheet],
    required: &[u64],
    p: &ValidationParams,
) -> ValidationReport {
    let mut rep = ValidationReport::default();
    let tol = p.tol.max(0.0);
    let mut placed = vec![0u64; parts.len()];
    for (si, s) in sheets.iter().enumerate() {
        let sheet = Body::new(vec![s.outline.clone()]);
        let zones: Vec<Body> = s
            .forbidden
            .iter()
            .map(|z| Body::new(vec![z.clone()]))
            .collect();
        let mut bodies: Vec<Option<Body>> = Vec::with_capacity(s.placements.len());
        for (pi, pl) in s.placements.iter().enumerate() {
            let body = parts
                .get(pl.item)
                .filter(|_| is_rigid(&pl.transform))
                .and_then(|g| {
                    g.islands
                        .iter()
                        .map(|i| i.transform(&pl.transform))
                        .collect::<Option<Vec<_>>>()
                })
                .map(Body::new);
            if body.is_none() {
                rep.errors.push(Violation {
                    kind: ViolationKind::BadPlacement,
                    sheet: si,
                    placements: vec![pi],
                    zone: None,
                    location: None,
                    measured: None,
                    required: None,
                });
            } else if let Some(c) = placed.get_mut(pl.item) {
                *c += u64::from(s.repeat);
            }
            bodies.push(body);
        }

        // Sheet and zones.
        for (pi, b) in bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let cap = p.edge_margin - tol;
            let near = near_distance(b, &sheet, cap.max(tol) + 1e-9);
            if let Some(at) = outside_sheet(b, &sheet, near.map(|x| x.0), tol) {
                rep.errors.push(Violation {
                    kind: ViolationKind::OutsideSheet,
                    sheet: si,
                    placements: vec![pi],
                    zone: None,
                    location: Some(at),
                    measured: None,
                    required: None,
                });
            } else if let Some((d, at)) = near
                && d < cap
            {
                rep.errors.push(Violation {
                    kind: ViolationKind::EdgeMargin,
                    sheet: si,
                    placements: vec![pi],
                    zone: None,
                    location: Some(at),
                    measured: Some(d),
                    required: Some(p.edge_margin),
                });
            }
            for (zi, z) in zones.iter().enumerate() {
                let cap = p.zone_margin - tol;
                let near = near_distance(b, z, cap.max(tol) + 1e-9);
                if let Some(at) = overlap(b, z, near.map(|x| x.0), tol) {
                    rep.errors.push(Violation {
                        kind: ViolationKind::ForbiddenZone,
                        sheet: si,
                        placements: vec![pi],
                        zone: Some(zi),
                        location: Some(at),
                        measured: None,
                        required: None,
                    });
                } else if let Some((d, at)) = near
                    && d < cap
                {
                    rep.errors.push(Violation {
                        kind: ViolationKind::ZoneMargin,
                        sheet: si,
                        placements: vec![pi],
                        zone: Some(zi),
                        location: Some(at),
                        measured: Some(d),
                        required: Some(p.zone_margin),
                    });
                }
            }
        }

        // Pairs: sweep and prune on x, then y, with boxes grown by the spacing.
        let grow = p.spacing.max(0.0) + tol;
        let mut order: Vec<usize> = (0..bodies.len()).filter(|&i| bodies[i].is_some()).collect();
        let bx = |i: usize| bodies[i].as_ref().map_or(BBox::EMPTY, |b| b.bbox);
        order.sort_by(|&i, &j| bx(i).min.x.total_cmp(&bx(j).min.x).then(i.cmp(&j)));
        for (k, &i) in order.iter().enumerate() {
            let bi = bx(i);
            for &j in &order[k + 1..] {
                let bj = bx(j);
                if bj.min.x > bi.max.x + grow {
                    break;
                }
                if bj.min.y > bi.max.y + grow || bi.min.y > bj.max.y + grow {
                    continue;
                }
                let (Some(a), Some(b)) = (&bodies[i], &bodies[j]) else {
                    continue;
                };
                let (lo, hi) = (i.min(j), i.max(j));
                let cap = p.spacing - tol;
                let near = near_distance(a, b, cap.max(tol) + 1e-9);
                if let Some(at) = overlap(a, b, near.map(|x| x.0), tol) {
                    rep.errors.push(Violation {
                        kind: ViolationKind::Overlap,
                        sheet: si,
                        placements: vec![lo, hi],
                        zone: None,
                        location: Some(at),
                        measured: None,
                        required: None,
                    });
                } else if let Some((d, at)) = near
                    && d < cap
                {
                    rep.errors.push(Violation {
                        kind: ViolationKind::Spacing,
                        sheet: si,
                        placements: vec![lo, hi],
                        zone: None,
                        location: Some(at),
                        measured: Some(d),
                        required: Some(p.spacing),
                    });
                }
            }
        }

        // Guests must sit inside a hole of their host.
        for (gi, pl) in s.placements.iter().enumerate() {
            let Some(hi) = pl.host else { continue };
            let (Some(Some(g)), Some(Some(h))) = (bodies.get(gi), bodies.get(hi)) else {
                rep.errors.push(Violation {
                    kind: ViolationKind::GuestNotInHole,
                    sheet: si,
                    placements: vec![gi],
                    zone: None,
                    location: None,
                    measured: None,
                    required: None,
                });
                continue;
            };
            let in_hole = g.probe_points().iter().all(|&q| {
                h.islands
                    .iter()
                    .any(|i| i.outer.contains(q) && i.holes.iter().any(|hh| hh.contains(q)))
            });
            if !in_hole {
                rep.errors.push(Violation {
                    kind: ViolationKind::GuestNotInHole,
                    sheet: si,
                    placements: vec![gi, hi],
                    zone: None,
                    location: g.probe_points().first().copied(),
                    measured: None,
                    required: None,
                });
            }
        }
    }
    for (item, &req) in required.iter().enumerate() {
        let got = placed.get(item).copied().unwrap_or(0);
        if got < req {
            rep.warnings.push(ValidationWarning::QuantityShort {
                item,
                placed: got,
                required: req,
            });
        }
    }
    rep
}
