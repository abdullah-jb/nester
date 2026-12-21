//! Shape signatures (PLAN §7.3): boundary sampling, alignment frames, tolerance matching, rotational and
//! mirror symmetry.
//!
//! A [`Shape`] holds a part's cut contours moved so that the area centroid is the origin, boundary samples
//! every Δ = max(0.5 mm, perimeter / 2000) and a grid over those samples. Two shapes match when one
//! rotation about the centroids (optionally after a mirror) brings every sample of each shape within the
//! tolerance of the other shape's true boundary (symmetric Hausdorff distance of the boundaries). Candidate
//! rotations come from the minimum-area rectangle (4 variants per orientation), the longest convex-hull
//! edge and the principal axes; the candidates only steer the search, the distance check decides.

use crate::orig::{Edge, P2, PartGeometry};
use crate::pose::Affine2;
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Smallest sampling step (mm).
pub const MIN_STEP_MM: f64 = 0.5;
/// The sampling step is at least perimeter / this.
pub const SAMPLES_PER_PERIMETER: f64 = 2000.0;
/// Rotational symmetry orders tested, largest first.
pub const SYMMETRY_ORDERS: [u32; 7] = [12, 8, 6, 5, 4, 3, 2];
/// Relative slack under which two rectangle orientations count as equally small.
const RECT_TIE: f64 = 1e-4;
/// Most rectangle orientations kept as alignment candidates.
const MAX_RECT_FRAMES: usize = 8;

/// Alignment frames of a shape (angles in radians).
#[derive(Clone, Debug, Default, PartialEq)]
struct Frames {
    /// Orientations (mod π/2) of the minimum-area rectangle, smallest area first.
    rect: Vec<f64>,
    /// Direction of the longest convex-hull edge (CCW hull), when it is unique.
    hull: Option<f64>,
    /// Major principal axis (mod π), when the second moments are not isotropic.
    principal: Option<f64>,
}

/// A part's boundary prepared for matching and symmetry tests.
#[derive(Clone, Debug)]
pub struct Shape {
    /// Net area (mm²).
    pub net_area: f64,
    /// Total cut length of all contours (mm).
    pub perimeter: f64,
    /// Hole areas, ascending (mm²).
    pub hole_areas: Vec<f64>,
    /// Area centroid of the outlines in drawing coordinates (the local origin).
    pub centroid: P2,
    /// Sampling step Δ (mm).
    pub step: f64,
    edges: Vec<Edge>,
    /// Every contour is a full circle centred on the centroid.
    concentric_circles: bool,
    samples: Vec<P2>,
    sample_edge: Vec<u32>,
    grid: HashMap<(i64, i64), Vec<u32>>,
    frames: Frames,
}

fn rot(p: P2, (s, c): (f64, f64)) -> P2 {
    P2::new(c * p.x - s * p.y, s * p.x + c * p.y)
}

/// True when the edges form one full circle (all arcs on one circle, total sweep 2π).
fn full_circle(edges: &[Edge]) -> Option<(P2, f64)> {
    let mut sweep = 0.0;
    let mut first: Option<(P2, f64)> = None;
    for e in edges {
        let Edge::Arc { c, r, sweep: s, .. } = *e else {
            return None;
        };
        match first {
            None => first = Some((c, r)),
            Some((c0, r0)) => {
                if c.dist(c0) > 1e-6 * r0.max(1.0) || (r - r0).abs() > 1e-6 * r0.max(1.0) {
                    return None;
                }
            }
        }
        sweep += s;
    }
    let f = first?;
    ((sweep.abs() - TAU).abs() < 1e-6).then_some(f)
}

/// Convex hull (CCW, no collinear points) of a point set; monotone chain.
fn hull(points: &[P2]) -> Vec<P2> {
    let mut p: Vec<P2> = points.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.dist(*b) < 1e-12);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: P2, a: P2, b: P2| (a - o).cross(b - o);
    let mut h: Vec<P2> = Vec::with_capacity(2 * p.len());
    for &q in &p {
        while h.len() >= 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 1e-12 {
            h.pop();
        }
        h.push(q);
    }
    let lower = h.len() + 1;
    for &q in p.iter().rev().skip(1) {
        while h.len() >= lower && cross(h[h.len() - 2], h[h.len() - 1], q) <= 1e-12 {
            h.pop();
        }
        h.push(q);
    }
    h.pop();
    h
}

/// Minimum-area enclosing rectangle orientations by rotating calipers: `(angle mod π/2, area)` per hull edge.
fn rect_orientations(h: &[P2]) -> Vec<(f64, f64)> {
    let n = h.len();
    if n < 3 {
        return Vec::new();
    }
    let proj = |k: usize, d: P2| h[k % n].dot(d);
    let mut out = Vec::with_capacity(n);
    // caliper indices: max along u, max along v (= away from the edge), min along u
    let (mut iu, mut iv, mut imin) = (0usize, 0usize, 0usize);
    let mut init = false;
    for i in 0..n {
        let e = h[(i + 1) % n] - h[i];
        let l = e.len();
        if l < 1e-12 {
            continue;
        }
        let u = e.scale(1.0 / l);
        let v = P2::new(-u.y, u.x);
        if !init {
            init = true;
            iu = (0..n)
                .max_by(|&a, &b| proj(a, u).total_cmp(&proj(b, u)))
                .unwrap_or(0);
            iv = (0..n)
                .max_by(|&a, &b| proj(a, v).total_cmp(&proj(b, v)))
                .unwrap_or(0);
            imin = (0..n)
                .min_by(|&a, &b| proj(a, u).total_cmp(&proj(b, u)))
                .unwrap_or(0);
        }
        let mut guard = 0;
        while proj(iu + 1, u) >= proj(iu, u) - 1e-12 && guard < n {
            iu = (iu + 1) % n;
            guard += 1;
        }
        guard = 0;
        while proj(iv + 1, v) >= proj(iv, v) - 1e-12 && guard < n {
            iv = (iv + 1) % n;
            guard += 1;
        }
        guard = 0;
        while proj(imin + 1, u) <= proj(imin, u) + 1e-12 && guard < n {
            imin = (imin + 1) % n;
            guard += 1;
        }
        let w = proj(iu, u) - proj(imin, u);
        let hgt = proj(iv, v) - h[i].dot(v);
        out.push((u.y.atan2(u.x).rem_euclid(FRAC_PI_2), w * hgt));
    }
    out
}

fn frames(outer_samples: &[P2], all_samples: &[P2]) -> Frames {
    let h = hull(outer_samples);
    let mut f = Frames::default();
    // rectangle orientations
    let mut r = rect_orientations(&h);
    r.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    if let Some(&(_, amin)) = r.first() {
        for &(ang, area) in &r {
            if area > amin * (1.0 + RECT_TIE) + 1e-12 || f.rect.len() >= MAX_RECT_FRAMES {
                break;
            }
            let near = |x: f64| {
                let d = (x - ang).rem_euclid(FRAC_PI_2);
                d.min(FRAC_PI_2 - d) < 1e-7
            };
            if !f.rect.iter().any(|&x| near(x)) {
                f.rect.push(ang);
            }
        }
    }
    // longest hull edge, if unique
    if h.len() >= 3 {
        let mut best: Option<(f64, f64)> = None;
        let mut tie = false;
        for i in 0..h.len() {
            let e = h[(i + 1) % h.len()] - h[i];
            let l = e.len();
            match best {
                Some((bl, _)) if (l - bl).abs() <= 1e-6 * bl => tie = true,
                Some((bl, _)) if l < bl => {}
                _ => {
                    tie = false;
                    best = Some((l, e.y.atan2(e.x)));
                }
            }
        }
        if !tie {
            f.hull = best.map(|b| b.1);
        }
    }
    // principal axes of the boundary samples
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in all_samples {
        sxx += p.x * p.x;
        syy += p.y * p.y;
        sxy += p.x * p.y;
    }
    let spread = ((sxx - syy).powi(2) + 4.0 * sxy * sxy).sqrt();
    if spread > 1e-3 * (sxx + syy) {
        f.principal = Some((0.5 * (2.0 * sxy).atan2(sxx - syy)).rem_euclid(PI));
    }
    f
}

impl Shape {
    /// Builds the shape of a part's cut contours (marks and texts are not part of the shape).
    pub fn new(g: &PartGeometry) -> Shape {
        Self::build(g, g.centroid(), false)
    }

    fn build(g: &PartGeometry, centroid: P2, mirror: bool) -> Shape {
        let mut t = Affine2::translate(-centroid.x, -centroid.y);
        if mirror {
            t = Affine2::scale(-1.0, 1.0).then_after(&t);
        }
        let perimeter = g.cut_length();
        let step = MIN_STEP_MM.max(perimeter / SAMPLES_PER_PERIMETER);
        let mut edges = Vec::new();
        let mut samples = Vec::new();
        let mut sample_edge = Vec::new();
        let mut outer_samples = Vec::new();
        let mut hole_areas = Vec::new();
        let mut concentric_circles = true;
        for isl in &g.islands {
            for (k, c) in std::iter::once(&isl.outer).chain(&isl.holes).enumerate() {
                if k > 0 {
                    hole_areas.push(c.area());
                }
                let moved: Vec<Edge> = c.edges.iter().filter_map(|e| e.transform(&t)).collect();
                match full_circle(&moved) {
                    Some((cc, _)) if cc.len() <= 1e-6 => {}
                    _ => concentric_circles = false,
                }
                for e in moved {
                    let id = edges.len() as u32;
                    let m = (e.length() / step).ceil().max(1.0) as usize;
                    for s in 0..=m {
                        let p = e.point_at(s as f64 / m as f64);
                        samples.push(p);
                        sample_edge.push(id);
                        if k == 0 {
                            outer_samples.push(p);
                        }
                    }
                    edges.push(e);
                }
            }
        }
        hole_areas.sort_by(f64::total_cmp);
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (i, p) in samples.iter().enumerate() {
            grid.entry(Self::cell_of(*p, step))
                .or_default()
                .push(i as u32);
        }
        let frames = frames(&outer_samples, &samples);
        Shape {
            net_area: g.net_area(),
            perimeter,
            hole_areas,
            centroid,
            step,
            edges,
            concentric_circles: concentric_circles && !g.islands.is_empty(),
            samples,
            sample_edge,
            grid,
            frames,
        }
    }

    /// The mirror image (x → −x about the centroid) as a shape of its own.
    pub fn mirrored(&self) -> Shape {
        let mut g = PartGeometry::default();
        // Rebuild from the centred edges: one island per edge set is enough for sampling and frames.
        let isl = crate::orig::Island {
            outer: crate::orig::Contour::new(self.edges.clone()),
            holes: Vec::new(),
        };
        g.islands.push(isl);
        let mut s = Self::build(&g, P2::new(0.0, 0.0), true);
        s.net_area = self.net_area;
        s.perimeter = self.perimeter;
        s.hole_areas = self.hole_areas.clone();
        s.centroid = self.centroid;
        s.step = self.step;
        s.concentric_circles = self.concentric_circles;
        s
    }

    fn cell_of(p: P2, cell: f64) -> (i64, i64) {
        ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64)
    }

    /// True when `p` (centred coordinates) is within `tol` of the boundary.
    fn near(&self, p: P2, tol: f64) -> bool {
        let r = self.step / 2.0 + tol + 1e-9;
        let k = (r / self.step).ceil() as i64;
        let (cx, cy) = Self::cell_of(p, self.step);
        let mut tried: Vec<u32> = Vec::new();
        for dx in -k..=k {
            for dy in -k..=k {
                let Some(ids) = self.grid.get(&(cx + dx, cy + dy)) else {
                    continue;
                };
                for &i in ids {
                    let e = self.sample_edge[i as usize];
                    if tried.contains(&e) {
                        continue;
                    }
                    tried.push(e);
                    if self.edges[e as usize].distance_to(p) <= tol {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Every sample of `self`, rotated by `sc`, lies within `tol` of `other`.
    fn covered_by(&self, other: &Shape, sc: (f64, f64), tol: f64) -> bool {
        let n = self.samples.len();
        // a coarse pass first: wrong rotations fail fast
        let coarse = (0..n).step_by(37);
        coarse
            .chain(0..n)
            .all(|i| other.near(rot(self.samples[i], sc), tol))
    }

    /// Symmetric check: `R(angle)·self ≈ other` within `tol`.
    fn fits(&self, other: &Shape, angle: f64, tol: f64) -> bool {
        let sc = angle.sin_cos();
        self.covered_by(other, sc, tol) && other.covered_by(self, (-sc.0, sc.1), tol)
    }

    /// Cheap pre-filter (PLAN §7.3 bucket key with neighbouring buckets): equal hole counts and areas,
    /// perimeters close enough for a match within `tol` to be possible.
    pub fn compatible(&self, other: &Shape, tol: f64) -> bool {
        let slack = |a: f64, b: f64, per: f64| (a - b).abs() <= tol * per + 1.0 + 1e-3 * a.max(b);
        self.hole_areas.len() == other.hole_areas.len()
            && slack(
                self.net_area,
                other.net_area,
                self.perimeter + other.perimeter,
            )
            && (self.perimeter - other.perimeter).abs()
                <= 0.01 * self.perimeter.max(other.perimeter) + 0.1
            && self
                .hole_areas
                .iter()
                .zip(&other.hole_areas)
                .all(|(a, b)| (a - b).abs() <= 1.0 + 0.01 * a.max(*b))
    }

    /// Candidate rotations bringing `self`'s frames onto `other`'s.
    fn candidates(&self, other: &Shape) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        let (a, b) = (&self.frames, &other.frames);
        if let Some(&rb) = b.rect.first() {
            for &ra in &a.rect {
                for k in 0..4 {
                    out.push(rb - ra + k as f64 * FRAC_PI_2);
                }
            }
        }
        if let (Some(ha), Some(hb)) = (a.hull, b.hull) {
            out.push(hb - ha);
        }
        if let (Some(pa), Some(pb)) = (a.principal, b.principal) {
            out.push(pb - pa);
            out.push(pb - pa + PI);
        }
        if out.is_empty() {
            out.push(0.0);
        }
        let mut dedup: Vec<f64> = Vec::with_capacity(out.len());
        for x in out {
            let x = x.rem_euclid(TAU);
            let same = |y: f64| {
                let d = (x - y).rem_euclid(TAU);
                d.min(TAU - d) < 1e-9
            };
            if !dedup.iter().any(|&y| same(y)) {
                dedup.push(x);
            }
        }
        dedup
    }

    /// Rotation `φ` (about the centroids) with `R(φ)·self ≈ other` within `tol`, if any.
    pub fn match_rotation(&self, other: &Shape, tol: f64) -> Option<f64> {
        if !self.compatible(other, tol) {
            return None;
        }
        if self.concentric_circles && other.concentric_circles {
            return self.fits(other, 0.0, tol).then_some(0.0);
        }
        self.candidates(other)
            .into_iter()
            .find(|&phi| self.fits(other, phi, tol))
    }

    /// Transform (drawing coordinates) mapping this part onto `other`, within `tol`. With `mirror` the
    /// transform mirrors (x → −x about this part's centroid) before rotating.
    pub fn match_transform(&self, other: &Shape, tol: f64, mirror: bool) -> Option<Affine2> {
        let phi = if mirror {
            self.mirrored().match_rotation(other, tol)?
        } else {
            self.match_rotation(other, tol)?
        };
        let mut t = Affine2::translate(-self.centroid.x, -self.centroid.y);
        if mirror {
            t = Affine2::scale(-1.0, 1.0).then_after(&t);
        }
        let t = Affine2::rotate_deg(phi.to_degrees()).then_after(&t);
        Some(Affine2::translate(other.centroid.x, other.centroid.y).then_after(&t))
    }

    /// Rotational symmetry order about the centroid: the largest n in [`SYMMETRY_ORDERS`] whose rotation by
    /// 360°/n maps the shape onto itself within `tol`; 0 when every contour is a full circle centred on the
    /// centroid (any angle is equivalent); 1 when none fits.
    pub fn rotational_symmetry(&self, tol: f64) -> u32 {
        if self.concentric_circles {
            return 0;
        }
        SYMMETRY_ORDERS
            .into_iter()
            .find(|&n| self.fits(self, TAU / n as f64, tol))
            .unwrap_or(1)
    }

    /// True when the mirror image equals the shape up to a rotation (within `tol`).
    pub fn mirror_symmetric(&self, tol: f64) -> bool {
        self.concentric_circles || self.mirrored().match_rotation(self, tol).is_some()
    }

    /// Orientation (radians, mod π/2) of the minimum-area rectangle, for upright canonical orientation.
    pub fn rect_angle(&self) -> f64 {
        self.frames.rect.first().copied().unwrap_or(0.0)
    }

    /// Number of boundary samples (diagnostics).
    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orig::{Contour, Island};

    fn part(outer: Contour, holes: Vec<Contour>) -> PartGeometry {
        let mut isl = Island { outer, holes };
        isl.normalize();
        PartGeometry {
            islands: vec![isl],
            ..Default::default()
        }
    }

    fn poly(pts: &[(f64, f64)]) -> Contour {
        Contour::polygon(&pts.iter().map(|&(x, y)| P2::new(x, y)).collect::<Vec<_>>())
    }

    fn regular(n: usize, r: f64) -> Contour {
        let pts: Vec<P2> = (0..n)
            .map(|k| P2::polar(P2::new(0.0, 0.0), r, TAU * k as f64 / n as f64))
            .collect();
        Contour::polygon(&pts)
    }

    fn l_shape() -> PartGeometry {
        part(
            poly(&[
                (0.0, 0.0),
                (60.0, 0.0),
                (60.0, 15.0),
                (15.0, 15.0),
                (15.0, 40.0),
                (0.0, 40.0),
            ]),
            vec![],
        )
    }

    const TOL: f64 = 0.05;

    #[test]
    fn symmetry_orders() {
        let rect = part(
            poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]),
            vec![],
        );
        let square = part(
            poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)]),
            vec![],
        );
        let hex = part(regular(6, 30.0), vec![]);
        let circle = part(Contour::circle(P2::new(5.0, 7.0), 20.0), vec![]);
        let washer = part(
            Contour::circle(P2::new(5.0, 7.0), 40.0),
            vec![Contour::circle(P2::new(5.0, 7.0), 15.0)],
        );
        let plate = part(
            poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]),
            vec![Contour::circle(P2::new(20.0, 25.0), 5.0)],
        );
        assert_eq!(Shape::new(&rect).rotational_symmetry(TOL), 2);
        assert_eq!(Shape::new(&square).rotational_symmetry(TOL), 4);
        assert_eq!(Shape::new(&hex).rotational_symmetry(TOL), 6);
        assert_eq!(Shape::new(&circle).rotational_symmetry(TOL), 0);
        assert_eq!(Shape::new(&washer).rotational_symmetry(TOL), 0);
        assert_eq!(Shape::new(&l_shape()).rotational_symmetry(TOL), 1);
        assert_eq!(Shape::new(&plate).rotational_symmetry(TOL), 1);
        assert_eq!(
            Shape::new(&part(regular(5, 30.0), vec![])).rotational_symmetry(TOL),
            5
        );
        assert_eq!(
            Shape::new(&part(regular(12, 30.0), vec![])).rotational_symmetry(TOL),
            12
        );
        // mirror symmetry
        assert!(Shape::new(&rect).mirror_symmetric(TOL));
        assert!(Shape::new(&hex).mirror_symmetric(TOL));
        assert!(Shape::new(&plate).mirror_symmetric(TOL));
        assert!(!Shape::new(&l_shape()).mirror_symmetric(TOL));
    }

    #[test]
    fn rotated_copies_match_and_mirror_copies_only_with_mirror() {
        let l = l_shape();
        let a = Shape::new(&l);
        for deg in [0.0, 13.0, 90.0, 180.0, 271.5] {
            let t = Affine2::translate(500.0, -30.0).then_after(&Affine2::rotate_deg(deg));
            let lb = l.transform(&t).unwrap();
            let b = Shape::new(&lb);
            let m = a
                .match_transform(&b, TOL, false)
                .expect("rotated copy matches");
            // the found transform maps the outline onto the copy
            for e in &l.islands[0].outer.edges {
                let p = m.apply(e.start());
                assert!(lb.islands[0].outer.distance_to(p) < 1e-6, "{deg}");
            }
            assert!(a.match_transform(&b, TOL, true).is_none(), "{deg}");
            // mirrored copy
            let mt = t.then_after(&Affine2::scale(-1.0, 1.0));
            let lm = l.transform(&mt).unwrap();
            let c = Shape::new(&lm);
            assert!(a.match_transform(&c, TOL, false).is_none(), "{deg}");
            let mm = a.match_transform(&c, TOL, true).expect("mirror match");
            assert!(mm.is_mirror());
            for e in &l.islands[0].outer.edges {
                assert!(lm.islands[0].outer.distance_to(mm.apply(e.start())) < 1e-6);
            }
        }
    }

    #[test]
    fn tolerance_decides() {
        let a = part(
            poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]),
            vec![],
        );
        let near = part(
            poly(&[(0.0, 0.0), (100.03, 0.0), (100.03, 50.0), (0.0, 50.0)]),
            vec![],
        );
        let far = part(
            poly(&[(0.0, 0.0), (100.2, 0.0), (100.2, 50.0), (0.0, 50.0)]),
            vec![],
        );
        let sa = Shape::new(&a);
        assert!(sa.match_rotation(&Shape::new(&near), TOL).is_some());
        assert!(sa.match_rotation(&Shape::new(&far), TOL).is_none());
        // same outline, hole moved
        let h1 = part(
            poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]),
            vec![Contour::circle(P2::new(20.0, 25.0), 5.0)],
        );
        let h2 = part(
            poly(&[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)]),
            vec![Contour::circle(P2::new(20.0, 20.0), 5.0)],
        );
        assert!(
            Shape::new(&h1)
                .match_rotation(&Shape::new(&h2), TOL)
                .is_none()
        );
    }

    #[test]
    fn sampling_step() {
        let big = part(
            poly(&[(0.0, 0.0), (3000.0, 0.0), (3000.0, 1500.0), (0.0, 1500.0)]),
            vec![],
        );
        let s = Shape::new(&big);
        assert!((s.step - 4.5).abs() < 1e-9);
        assert!(s.sample_count() <= 2000 + 8);
        let small = Shape::new(&l_shape());
        assert!((small.step - MIN_STEP_MM).abs() < 1e-12);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(200))]
        #[test]
        fn random_copies_match(
            radii in proptest::collection::vec(20.0f64..80.0, 5..20),
            deg in 0.0f64..360.0,
            tx in -2000.0f64..2000.0,
            ty in -2000.0f64..2000.0,
            bump in 0.2f64..2.0,
        ) {
            let n = radii.len();
            let pts: Vec<P2> = radii
                .iter()
                .enumerate()
                .map(|(k, &r)| P2::polar(P2::new(0.0, 0.0), r, TAU * k as f64 / n as f64))
                .collect();
            let g = part(Contour::polygon(&pts), vec![]);
            let t = Affine2::translate(tx, ty).then_after(&Affine2::rotate_deg(deg));
            let a = Shape::new(&g);
            let b = Shape::new(&g.transform(&t).unwrap());
            proptest::prop_assert!(a.match_rotation(&b, TOL).is_some());
            let m = Affine2::translate(tx, ty)
                .then_after(&Affine2::rotate_deg(deg))
                .then_after(&Affine2::scale(-1.0, 1.0));
            let c = Shape::new(&g.transform(&m).unwrap());
            proptest::prop_assert!(a.match_transform(&c, TOL, true).is_some());
            // one vertex pushed outwards by more than the tolerance: no match
            let mut q = pts.clone();
            q[0] = P2::polar(P2::new(0.0, 0.0), radii[0] + bump, 0.0);
            let d = Shape::new(&part(Contour::polygon(&q), vec![]).transform(&t).unwrap());
            proptest::prop_assert!(a.match_rotation(&d, TOL).is_none());
        }
    }
}
