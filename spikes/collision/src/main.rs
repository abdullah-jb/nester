//! T0.5 spike: collision engine — (a) jagua-rs 2.0 CDE vs (b) own integer engine (grid + hull SAT + exact).
//!
//! Run: `cargo run --release --manifest-path spikes/collision/Cargo.toml`
//!
//! Both engines answer the same question "does shape S at pose P collide with the container or any placed
//! shape?" for the same geometry: each item's polygon is taken from jagua-rs' internal (centred) shape, so
//! poses mean the same in both. A shared bottom-left-fill (BLF) placer drives each engine; results are
//! validated by an exact overlap check (integer polygon intersection area, i_overlay).

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::point::IntPoint;
use jagua_rs::collision_detection::CDEConfig;
use jagua_rs::collision_detection::hazards::filter::NoFilter;
use jagua_rs::entities::{Container, Item, Layout};
use jagua_rs::geometry::fail_fast::SPSurrogateConfig;
use jagua_rs::geometry::geo_enums::RotationRange;
use jagua_rs::geometry::geo_traits::TransformableFrom;
use jagua_rs::geometry::primitives::{Point, SPolygon};
use jagua_rs::geometry::shape_modification::{ShapeModifyConfig, ShapeModifyMode};
use jagua_rs::geometry::{AllowedOrientations, DTransformation, OriginalShape};
use std::sync::Arc;
use std::time::{Duration, Instant};

// ------------------------------------------------------------------ instances

struct Instance {
    name: String,
    height: f64,
    /// (polygon in source units, demand)
    items: Vec<(Vec<(f64, f64)>, usize)>,
}

fn load_esicup(path: &str) -> Instance {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
    let items = v["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|it| {
                    let pts = it["shape"]["data"]
                        .as_array()
                        .map(|p| p.iter().map(|q| (q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0))).collect())
                        .unwrap_or_default();
                    (pts, it["demand"].as_u64().unwrap_or(1) as usize)
                })
                .collect()
        })
        .unwrap_or_default();
    Instance { name: v["name"].as_str().unwrap_or("?").to_string(), height: v["strip_height"].as_f64().unwrap_or(1.0), items }
}

fn circle_poly(cx: f64, cy: f64, r: f64, n: usize, ccw: bool) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect();
    if !ccw {
        v.reverse();
    }
    v
}

/// Inflate by `d` (round joins) with i_overlay in µm, return in mm.
fn inflate(poly: &[(f64, f64)], d: f64) -> Vec<(f64, f64)> {
    use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
    use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};
    let path: Vec<IntPoint<i32>> = poly.iter().map(|&(x, y)| IntPoint::new((x * 1000.0).round() as i32, (y * 1000.0).round() as i32)).collect();
    let style = IntOutlineStyle::new((d * 1000.0) as i32).line_join(IntLineJoin::Round(Default::default()));
    let out = vec![path].outline(&style).unwrap_or_default();
    out.first()
        .and_then(|s| s.first())
        .map(|c| c.iter().map(|p| (p.x as f64 / 1000.0, p.y as f64 / 1000.0)).collect())
        .unwrap_or_default()
}

/// Jobs built from the corpus part shapes (mm), parts inflated by spacing/2 = 1 mm.
fn corpus_jobs() -> Vec<Instance> {
    let bracket = vec![(0.0, 0.0), (120.0, 0.0), (120.0, 40.0), (40.0, 40.0), (40.0, 80.0), (0.0, 80.0)];
    let plate = vec![(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)];
    let washer = circle_poly(0.0, 0.0, 40.0, 72, true);
    let mut obround = Vec::new();
    for k in 0..=18 {
        let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 18.0;
        obround.push((100.0 + 20.0 * a.cos(), 20.0 + 20.0 * a.sin()));
    }
    for k in 0..=18 {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 18.0;
        obround.push((20.0 + 20.0 * a.cos(), 20.0 + 20.0 * a.sin()));
    }
    let gusset = vec![(0.0, 0.0), (150.0, 0.0), (150.0, 10.0), (10.0, 100.0), (0.0, 100.0)];
    let f = |p: &Vec<(f64, f64)>| inflate(p, 1.0);
    vec![
        Instance { name: "corpus_mix".into(), height: 1250.0, items: vec![(f(&bracket), 40), (f(&plate), 30), (f(&washer), 20)] },
        Instance { name: "corpus_obround_gusset".into(), height: 1000.0, items: vec![(f(&obround), 60), (f(&gusset), 40)] },
    ]
}

// ------------------------------------------------------------------ engine trait

trait Engine {
    fn name(&self) -> &'static str;
    /// True when item `t` at angle index `a`, translated by (x, y) in source units, collides.
    fn collides(&mut self, t: usize, a: usize, x: f64, y: f64) -> bool;
    fn place(&mut self, t: usize, a: usize, x: f64, y: f64);
}

// ------------------------------------------------------------------ (a) jagua-rs

struct Jagua {
    items: Vec<Arc<Item>>,
    angles: Vec<f64>,
    layout: Layout,
    bufs: Vec<SPolygon>,
}

impl Jagua {
    fn new(base: &[Vec<(f64, f64)>], angles: &[f64], height: f64, length: f64) -> Self {
        let cfg = SPSurrogateConfig { n_pole_limits: [(100, 0.0), (20, 0.75), (10, 0.90)], ff_pole_area_ratio: 0.5 };
        let mk = |pts: &[(f64, f64)]| SPolygon::new(pts.iter().map(|&(x, y)| Point(x as f32, y as f32)).collect()).expect("polygon");
        let orig = |s: SPolygon| OriginalShape {
            shape: s,
            pre_transform: DTransformation::empty(),
            modify_mode: ShapeModifyMode::Inflate,
            modify_config: ShapeModifyConfig::default(),
        };
        let items: Vec<Arc<Item>> = base
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let ao = AllowedOrientations::new(RotationRange::Discrete(angles.iter().map(|a| a.to_radians() as f32).collect()), vec![]).expect("ao");
                Arc::new(Item::new(i, i as u64, orig(mk(p)), ao, None, cfg).expect("item"))
            })
            .collect();
        let rect = mk(&[(0.0, 0.0), (length, 0.0), (length, height), (0.0, height)]);
        let container = Container::new(orig(rect), vec![], CDEConfig { item_surrogate_config: cfg }).expect("container");
        let bufs = items.iter().map(|i| i.shape_cd().as_ref().clone()).collect();
        Jagua { items, angles: angles.to_vec(), layout: Layout::new(container), bufs }
    }
    fn dt(&self, a: usize, x: f64, y: f64) -> DTransformation {
        DTransformation::new(self.angles[a].to_radians() as f32, (x as f32, y as f32))
    }
    /// Internal (centred) polygon of item `t`, used as the common geometry for both engines.
    fn internal(&self, t: usize) -> Vec<(f64, f64)> {
        self.items[t].shape_cd().vertices().iter().map(|p| (p.0 as f64, p.1 as f64)).collect()
    }
}

impl Engine for Jagua {
    fn name(&self) -> &'static str {
        "jagua-rs"
    }
    fn collides(&mut self, t: usize, a: usize, x: f64, y: f64) -> bool {
        let tr = self.dt(a, x, y).compose();
        self.bufs[t].transform_from(self.items[t].shape_cd(), &tr);
        self.layout.cde().detect_poly_collision(&self.bufs[t], &NoFilter)
    }
    fn place(&mut self, t: usize, a: usize, x: f64, y: f64) {
        let dt = self.dt(a, x, y);
        self.layout.place_item(&self.items[t], dt);
    }
}

// ------------------------------------------------------------------ (b) own engine (integer µm)

type P = (i64, i64);

#[derive(Clone)]
struct Shape {
    pts: Vec<P>,
    hull: Vec<P>,
    bbox: (i64, i64, i64, i64),
}

fn bbox(p: &[P]) -> (i64, i64, i64, i64) {
    p.iter().fold((i64::MAX, i64::MAX, i64::MIN, i64::MIN), |b, &(x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))
}

fn cross(o: P, a: P, b: P) -> i128 {
    (a.0 - o.0) as i128 * (b.1 - o.1) as i128 - (a.1 - o.1) as i128 * (b.0 - o.0) as i128
}

fn hull(pts: &[P]) -> Vec<P> {
    let mut p = pts.to_vec();
    p.sort_unstable();
    p.dedup();
    if p.len() < 3 {
        return p;
    }
    let mut h: Vec<P> = Vec::with_capacity(p.len() * 2);
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &P>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

impl Shape {
    fn new(pts: Vec<P>) -> Self {
        let hull = hull(&pts);
        let bbox = bbox(&pts);
        Shape { pts, hull, bbox }
    }
    fn translated(&self, dx: i64, dy: i64) -> Shape {
        Shape {
            pts: self.pts.iter().map(|&(x, y)| (x + dx, y + dy)).collect(),
            hull: self.hull.iter().map(|&(x, y)| (x + dx, y + dy)).collect(),
            bbox: (self.bbox.0 + dx, self.bbox.1 + dy, self.bbox.2 + dx, self.bbox.3 + dy),
        }
    }
}

/// Closed segments intersect (touching counts).
fn seg_hit(a: P, b: P, c: P, d: P) -> bool {
    if a.0.max(b.0) < c.0.min(d.0) || c.0.max(d.0) < a.0.min(b.0) || a.1.max(b.1) < c.1.min(d.1) || c.1.max(d.1) < a.1.min(b.1) {
        return false;
    }
    let (d1, d2, d3, d4) = (cross(a, b, c), cross(a, b, d), cross(c, d, a), cross(c, d, b));
    if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
        return true;
    }
    (d1 == 0 && on_seg(a, b, c)) || (d2 == 0 && on_seg(a, b, d)) || (d3 == 0 && on_seg(c, d, a)) || (d4 == 0 && on_seg(c, d, b))
}
fn on_seg(a: P, b: P, p: P) -> bool {
    p.0 >= a.0.min(b.0) && p.0 <= a.0.max(b.0) && p.1 >= a.1.min(b.1) && p.1 <= a.1.max(b.1)
}

/// Point inside polygon (boundary counts as inside); exact with i128.
fn inside(p: P, poly: &[P]) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if cross(a, b, p) == 0 && on_seg(a, b, p) {
            return true;
        }
        if (a.1 > p.1) != (b.1 > p.1) {
            // x-intersection > p.x  ⇔  sign test
            let s = cross(a, b, p);
            if (s > 0) == (b.1 > a.1) {
                c = !c;
            }
        }
    }
    c
}

/// Separating axis between two convex hulls (CCW). True = certainly disjoint (strictly separated).
fn sat_separated(a: &[P], b: &[P]) -> bool {
    for (h, o) in [(a, b), (b, a)] {
        let n = h.len();
        for i in 0..n {
            let (p, q) = (h[i], h[(i + 1) % n]);
            if o.iter().all(|&r| cross(p, q, r) < 0) {
                return true;
            }
        }
    }
    false
}

fn bbox_overlap(a: (i64, i64, i64, i64), b: (i64, i64, i64, i64)) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3
}

/// Exact closed-set intersection test of two simple polygons.
fn polys_hit(a: &Shape, b: &Shape) -> bool {
    if !bbox_overlap(a.bbox, b.bbox) {
        return false;
    }
    if a.hull.len() >= 3 && b.hull.len() >= 3 && sat_separated(&a.hull, &b.hull) {
        return false;
    }
    let (na, nb) = (a.pts.len(), b.pts.len());
    for i in 0..na {
        let (p, q) = (a.pts[i], a.pts[(i + 1) % na]);
        let eb = (p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1));
        if !bbox_overlap(eb, b.bbox) {
            continue;
        }
        for j in 0..nb {
            if seg_hit(p, q, b.pts[j], b.pts[(j + 1) % nb]) {
                return true;
            }
        }
    }
    inside(a.pts[0], &b.pts) || inside(b.pts[0], &a.pts)
}

struct Own {
    scale: f64,
    shapes: Vec<Vec<Shape>>, // [type][angle], rotated about origin, µm
    container: (i64, i64, i64, i64),
    placed: Vec<Shape>,
    cell: i64,
    grid_w: usize,
    grid_h: usize,
    grid: Vec<Vec<u32>>,
    stamp: Vec<u32>,
    epoch: u32,
    poses: Vec<(usize, usize, f64, f64)>,
}

impl Own {
    fn new(base: &[Vec<(f64, f64)>], angles: &[f64], height: f64, length: f64, scale: f64) -> Self {
        let shapes: Vec<Vec<Shape>> = base
            .iter()
            .map(|p| {
                angles
                    .iter()
                    .map(|a| {
                        let (s, c) = a.to_radians().sin_cos();
                        Shape::new(p.iter().map(|&(x, y)| (((x * c - y * s) * scale).round() as i64, ((x * s + y * c) * scale).round() as i64)).collect())
                    })
                    .collect()
            })
            .collect();
        let mut sizes: Vec<i64> = shapes.iter().map(|s| (s[0].bbox.2 - s[0].bbox.0).max(s[0].bbox.3 - s[0].bbox.1)).collect();
        sizes.sort_unstable();
        let cell = sizes[sizes.len() / 2].max(1);
        let (w, h) = ((length * scale) as i64, (height * scale) as i64);
        let gw = (w / cell + 1) as usize;
        let gh = (h / cell + 1) as usize;
        Own { scale, shapes, container: (0, 0, w, h), placed: Vec::new(), cell, grid_w: gw, grid_h: gh, grid: vec![Vec::new(); gw * gh], stamp: Vec::new(), epoch: 0, poses: Vec::new() }
    }
    fn at(&self, t: usize, a: usize, x: f64, y: f64) -> Shape {
        self.shapes[t][a].translated((x * self.scale).round() as i64, (y * self.scale).round() as i64)
    }
    fn cells(&self, b: (i64, i64, i64, i64)) -> (usize, usize, usize, usize) {
        let c = |v: i64, n: usize| ((v.max(0) / self.cell) as usize).min(n - 1);
        (c(b.0, self.grid_w), c(b.1, self.grid_h), c(b.2, self.grid_w), c(b.3, self.grid_h))
    }
    fn hit(&mut self, s: &Shape) -> bool {
        let k = self.container;
        if s.bbox.0 < k.0 || s.bbox.1 < k.1 || s.bbox.2 > k.2 || s.bbox.3 > k.3 {
            return true;
        }
        self.epoch += 1;
        let (x0, y0, x1, y1) = self.cells(s.bbox);
        for gy in y0..=y1 {
            for gx in x0..=x1 {
                for &i in &self.grid[gy * self.grid_w + gx] {
                    let i = i as usize;
                    if self.stamp[i] == self.epoch {
                        continue;
                    }
                    self.stamp[i] = self.epoch;
                    if polys_hit(s, &self.placed[i]) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Engine for Own {
    fn name(&self) -> &'static str {
        "own"
    }
    fn collides(&mut self, t: usize, a: usize, x: f64, y: f64) -> bool {
        let s = self.at(t, a, x, y);
        self.hit(&s)
    }
    fn place(&mut self, t: usize, a: usize, x: f64, y: f64) {
        let s = self.at(t, a, x, y);
        let id = self.placed.len() as u32;
        let (x0, y0, x1, y1) = self.cells(s.bbox);
        for gy in y0..=y1 {
            for gx in x0..=x1 {
                self.grid[gy * self.grid_w + gx].push(id);
            }
        }
        self.placed.push(s);
        self.stamp.push(0);
        self.poses.push((t, a, x, y));
    }
}

// ------------------------------------------------------------------ BLF driver

struct Run {
    placements: Vec<(usize, usize, f64, f64)>,
    length: f64,
    queries: u64,
    time: Duration,
}

/// Rotated bbox (source units) of polygon `p` at `deg`.
fn rbbox(p: &[(f64, f64)], deg: f64) -> (f64, f64, f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    p.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, &(x, y)| {
        let (u, v) = (x * c - y * s, x * s + y * c);
        (b.0.min(u), b.1.min(v), b.2.max(u), b.3.max(v))
    })
}

fn blf(e: &mut dyn Engine, base: &[Vec<(f64, f64)>], order: &[usize], angles: &[f64], height: f64, length: f64, ny: usize, nx_step: f64) -> Run {
    let t0 = Instant::now();
    let mut queries = 0u64;
    let mut placements = Vec::new();
    let mut used = 0.0f64;
    let dx = height / nx_step;
    for &t in order {
        let mut best: Option<(f64, f64, usize, f64, f64)> = None; // (right edge, y, angle, x, y)
        for (ai, &deg) in angles.iter().enumerate() {
            let b = rbbox(&base[t], deg);
            let (w, h) = (b.2 - b.0, b.3 - b.1);
            if h > height {
                continue;
            }
            for k in 0..=ny {
                let y = -b.1 + (height - h) * k as f64 / ny as f64;
                // scan x
                let mut x = -b.0;
                let xmax = length - b.2;
                let mut prev_bad = None;
                let mut found = None;
                while x <= xmax {
                    if let Some((r, _, _, _, _)) = best {
                        if x + b.2 >= r {
                            break; // cannot beat the best right edge
                        }
                    }
                    queries += 1;
                    if !e.collides(t, ai, x, y) {
                        found = Some(x);
                        break;
                    }
                    prev_bad = Some(x);
                    x += dx;
                }
                let Some(mut good) = found else { continue };
                if let Some(mut bad) = prev_bad {
                    for _ in 0..10 {
                        let mid = (bad + good) / 2.0;
                        queries += 1;
                        if e.collides(t, ai, mid, y) {
                            bad = mid;
                        } else {
                            good = mid;
                        }
                    }
                }
                let right = good + b.2;
                let cand = (right, y + b.3, ai, good, y);
                if best.is_none_or(|bb| (cand.0, cand.1) < (bb.0, bb.1)) {
                    best = Some(cand);
                }
                let _ = w;
            }
        }
        if let Some((r, _, ai, x, y)) = best {
            e.place(t, ai, x, y);
            placements.push((t, ai, x, y));
            used = used.max(r);
        }
    }
    Run { placements, length: used, queries, time: t0.elapsed() }
}

// ------------------------------------------------------------------ exact validation

fn overlap_area(a: &[(f64, f64)], b: &[(f64, f64)], scale: f64) -> f64 {
    let c = |p: &[(f64, f64)]| -> Vec<IntPoint<i64>> { p.iter().map(|&(x, y)| IntPoint::new((x * scale).round() as i64, (y * scale).round() as i64)).collect() };
    let r = i_overlay::core::overlay::Overlay::from_subj_and_clip(&vec![c(a)], &vec![c(b)]).overlay(OverlayRule::Intersect, FillRule::NonZero);
    r.iter().flatten().map(|cont| {
        let n = cont.len();
        (0..n).map(|i| cont[i].x as f64 * cont[(i + 1) % n].y as f64 - cont[(i + 1) % n].x as f64 * cont[i].y as f64).sum::<f64>() / 2.0
    }).sum::<f64>().abs()
}

fn world(p: &[(f64, f64)], deg: f64, x: f64, y: f64) -> Vec<(f64, f64)> {
    let (s, c) = deg.to_radians().sin_cos();
    p.iter().map(|&(u, v)| (u * c - v * s + x, u * s + v * c + y)).collect()
}

/// Returns (overlapping pairs, max overlap area in µm², out-of-container count).
fn validate(base: &[Vec<(f64, f64)>], angles: &[f64], run: &Run, height: f64, scale: f64) -> (usize, f64, usize) {
    let polys: Vec<Vec<(f64, f64)>> = run.placements.iter().map(|&(t, a, x, y)| world(&base[t], angles[a], x, y)).collect();
    let bbs: Vec<(f64, f64, f64, f64)> = polys.iter().map(|p| p.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, &(x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))).collect();
    let tol = 0.5 / scale;
    let out = bbs.iter().filter(|b| b.0 < -tol || b.1 < -tol || b.3 > height + tol).count();
    let (mut n, mut worst) = (0, 0.0f64);
    for i in 0..polys.len() {
        for j in i + 1..polys.len() {
            let (a, b) = (bbs[i], bbs[j]);
            if a.0 > b.2 || b.0 > a.2 || a.1 > b.3 || b.1 > a.3 {
                continue;
            }
            let ar = overlap_area(&polys[i], &polys[j], scale);
            if ar > 0.0 {
                n += 1;
                worst = worst.max(ar);
            }
        }
    }
    (n, worst, out)
}

// ------------------------------------------------------------------ random cross-check

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ------------------------------------------------------------------ main

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/bench/esicup/");
    let mut instances: Vec<Instance> = ["albano", "jakobs1", "shirts"].iter().map(|n| load_esicup(&format!("{root}{n}.json"))).collect();
    instances.extend(corpus_jobs());

    println!("| instance | rotation | engine | instances placed | strip length | utilization | queries | time | µs/query | overlaps (pairs, max µm²) | outside |");
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    let mut cross_rows = Vec::new();
    for inst in &instances {
        for (rot_name, step) in [("90°", 90.0), ("10°", 10.0)] {
            let angles: Vec<f64> = (0..(360.0 / step) as usize).map(|k| k as f64 * step).collect();
            let scale = 1_000_000.0 / inst.height; // container height = 1 m = 10^6 µm for the integer engine
            let total_area: f64 = inst.items.iter().map(|(p, d)| area(p) * *d as f64).sum();
            let length = total_area / inst.height * 3.0 + inst.height;
            let raw: Vec<Vec<(f64, f64)>> = inst.items.iter().map(|(p, _)| ccw(p)).collect();
            let mut jag = Jagua::new(&raw, &angles, inst.height, length);
            let base: Vec<Vec<(f64, f64)>> = (0..raw.len()).map(|t| jag.internal(t)).collect();
            let mut order: Vec<usize> = inst.items.iter().enumerate().flat_map(|(t, (_, d))| std::iter::repeat_n(t, *d)).collect();
            order.sort_by(|&a, &b| area(&base[b]).total_cmp(&area(&base[a])).then(a.cmp(&b)));
            let (ny, nx) = if step < 90.0 { (8, 24.0) } else { (16, 48.0) };
            let mut own = Own::new(&base, &angles, inst.height, length, scale);
            for e in [&mut jag as &mut dyn Engine, &mut own as &mut dyn Engine] {
                let run = blf(e, &base, &order, &angles, inst.height, length, ny, nx);
                let (n, worst, out) = validate(&base, &angles, &run, inst.height, scale);
                let util = total_area_placed(&base, &run) / (inst.height * run.length);
                println!(
                    "| {} | {} | {} | {}/{} | {:.1} | {:.1} % | {} | {:.2} s | {:.2} | {}, {:.0} | {} |",
                    inst.name, rot_name, e.name(), run.placements.len(), order.len(), run.length, util * 100.0, run.queries,
                    run.time.as_secs_f64(), run.time.as_secs_f64() * 1e6 / run.queries as f64, n, worst, out
                );
            }
            // Random cross-check on the own engine's final layout: both engines vs brute-force exact.
            if step == 90.0 {
                let mut jag2 = Jagua::new(&raw, &angles, inst.height, length);
                for p in &own.placed_poses() {
                    jag2.place(p.0, p.1, p.2, p.3);
                }
                let mut rng = Rng(42);
                let (mut ff_j, mut fc_j, mut ff_o, mut fc_o, mut hits) = (0, 0, 0, 0, 0);
                let used = own.used_length();
                let (mut tj, mut to) = (Duration::ZERO, Duration::ZERO);
                let mut nq = 0usize;
                let mut ff_by_delta = [0usize; 8];
                let mut cur_delta: Option<usize> = None;
                let mut query = |t: usize, a: usize, x: f64, y: f64, own: &mut Own, cur: Option<usize>| {
                    let s = own.at(t, a, x, y);
                    let exact = own.brute(&s);
                    let t1 = Instant::now();
                    let j = jag2.collides(t, a, x, y);
                    tj += t1.elapsed();
                    let t1 = Instant::now();
                    let o = own.collides(t, a, x, y);
                    to += t1.elapsed();
                    nq += 1;
                    hits += usize::from(exact);
                    if exact && !j {
                        ff_j += 1;
                        if let Some(k) = cur { ff_by_delta[k] += 1 }
                    }
                    if !exact && j { fc_j += 1 }
                    if exact && !o { ff_o += 1 }
                    if !exact && o { fc_o += 1 }
                };
                // 50,000 uniform random poses over the used area.
                for _ in 0..50_000 {
                    let t = (rng.f() * base.len() as f64) as usize % base.len();
                    let a = (rng.f() * angles.len() as f64) as usize % angles.len();
                    query(t, a, rng.f() * used, rng.f() * inst.height, &mut own, None);
                }
                // Near-contact poses: find the exact first free x on a random row (bisection on the brute-force
                // answer), then query at offsets of ±0.1, ±1, ±5, ±20 µm around that contact.
                let um = 1.0 / scale;
                for _ in 0..6_000 {
                    let t = (rng.f() * base.len() as f64) as usize % base.len();
                    let a = (rng.f() * angles.len() as f64) as usize % angles.len();
                    let y = rng.f() * inst.height;
                    let x0 = rng.f() * used;
                    let free = |x: f64, own: &Own| !own.brute(&own.at(t, a, x, y));
                    if free(x0, &own) { continue; }
                    let mut hi = x0;
                    let mut ok = false;
                    while hi < used + inst.height { hi += inst.height / 50.0; if free(hi, &own) { ok = true; break; } }
                    if !ok { continue; }
                    let mut lo = hi - inst.height / 50.0;
                    for _ in 0..60 { let m = (lo + hi) / 2.0; if free(m, &own) { hi = m } else { lo = m } }
                    for (k, d) in [-20.0, -5.0, -1.0, -0.1, 0.1, 1.0, 5.0, 20.0].into_iter().enumerate() {
                        cur_delta = Some(k);
                        query(t, a, hi + d * um, y, &mut own, cur_delta);
                    }
                }
                let _ = cur_delta;
                cross_rows.push(format!("| {} | jagua-rs false free by offset (−20/−5/−1/−0.1 µm into contact) | {:?} | | |", inst.name, &ff_by_delta[..4]));
                cross_rows.push(format!(
                    "| {} | {} | {} ({:.0} % colliding) | {} / {} ({:.2} µs) | {} / {} ({:.2} µs) |",
                    inst.name, own.placed.len(), nq, hits as f64 * 100.0 / nq as f64, ff_j, fc_j, tj.as_secs_f64() * 1e6 / nq as f64, ff_o, fc_o, to.as_secs_f64() * 1e6 / nq as f64
                ));
            }
        }
    }
    println!("\n## Query cross-check on the own engine's 90° layout (50,000 uniform random poses + near-contact poses at ±0.1/1/5/20 µm; exact = brute force on the integer geometry, closed sets)\n");
    println!("| instance | placed | queries | jagua-rs false free / false collide (time) | own false free / false collide (time) |");
    println!("|---|---|---|---|---|");
    for r in cross_rows {
        println!("{r}");
    }
}

impl Own {
    fn placed_poses(&self) -> Vec<(usize, usize, f64, f64)> {
        self.poses.clone()
    }
    fn used_length(&self) -> f64 {
        self.placed.iter().map(|s| s.bbox.2).max().unwrap_or(0) as f64 / self.scale
    }
    fn brute(&self, s: &Shape) -> bool {
        let k = self.container;
        if s.bbox.0 < k.0 || s.bbox.1 < k.1 || s.bbox.2 > k.2 || s.bbox.3 > k.3 {
            return true;
        }
        self.placed.iter().any(|p| polys_hit(s, p))
    }
}

fn area(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    ((0..n).map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1).sum::<f64>() / 2.0).abs()
}
fn ccw(p: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let n = p.len();
    let s: f64 = (0..n).map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1).sum();
    let mut v = p.to_vec();
    if s < 0.0 {
        v.reverse();
    }
    v
}
fn total_area_placed(base: &[Vec<(f64, f64)>], run: &Run) -> f64 {
    run.placements.iter().map(|&(t, _, _, _)| area(&base[t])).sum()
}
