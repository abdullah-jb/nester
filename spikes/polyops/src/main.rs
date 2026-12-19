//! T0.4 spike: `i_overlay` 9 vs `clipper2` 0.6 for offset (round join), union and difference.
//!
//! Run: `cargo run --release -p nest-geom --example spike_polyops`
//! Coordinates are integer micrometres (µm), like the engine geometry (PLAN D12).

use clipper2::{EndType, JoinType, Paths};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::i_float::int::angle::Angle;
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::mesh::int::arc::ArcOptions;
use i_overlay::mesh::int::outline::offset::IntOutlineOffset;
use i_overlay::mesh::int::style::{IntLineJoin, IntOutlineStyle};
use std::time::{Duration, Instant};

type Poly = Vec<(i64, i64)>;

/// Small deterministic PRNG (SplitMix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Random simple star-shaped CCW polygon, radius 10–200 mm, 6–120 vertices.
fn random_poly(r: &mut Rng) -> Poly {
    let n = 6 + (r.f() * 114.0) as usize;
    let big = 10_000.0 + r.f() * 190_000.0;
    let (cx, cy) = (r.f() * 1e6, r.f() * 1e6);
    let mut angles: Vec<f64> = (0..n).map(|_| r.f() * std::f64::consts::TAU).collect();
    angles.sort_by(|a, b| a.total_cmp(b));
    angles.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    // Polar order gives a simple polygon only when every angular gap is below π.
    let gap_ok = angles.windows(2).all(|w| w[1] - w[0] < 2.5)
        && angles.first().zip(angles.last()).is_some_and(|(f, l)| f + std::f64::consts::TAU - l < 2.5);
    if !gap_ok || angles.len() < 3 {
        return random_poly(r);
    }
    angles
        .iter()
        .map(|&a| {
            let rr = big * (0.35 + 0.65 * r.f());
            ((cx + rr * a.cos()).round() as i64, (cy + rr * a.sin()).round() as i64)
        })
        .collect()
}

fn area2(p: &[(i64, i64)]) -> i128 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            a.0 as i128 * b.1 as i128 - b.0 as i128 * a.1 as i128
        })
        .sum()
}

fn orient(a: (i64, i64), b: (i64, i64), c: (i64, i64)) -> i128 {
    (b.0 - a.0) as i128 * (c.1 - a.1) as i128 - (b.1 - a.1) as i128 * (c.0 - a.0) as i128
}

/// Proper crossing of two segments (shared endpoints and touching do not count).
fn proper_cross(a: (i64, i64), b: (i64, i64), c: (i64, i64), d: (i64, i64)) -> bool {
    let (o1, o2, o3, o4) = (orient(a, b, c), orient(a, b, d), orient(c, d, a), orient(c, d, b));
    o1 != 0 && o2 != 0 && o3 != 0 && o4 != 0 && (o1 > 0) != (o2 > 0) && (o3 > 0) != (o4 > 0)
}

/// Whether any two edges of the contour set cross (brute force with bbox rejection).
fn has_crossing(contours: &[Poly]) -> bool {
    let mut segs = Vec::new();
    for c in contours {
        for i in 0..c.len() {
            segs.push((c[i], c[(i + 1) % c.len()]));
        }
    }
    for i in 0..segs.len() {
        let (a, b) = segs[i];
        let (minx, maxx, miny, maxy) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        for &(c, d) in &segs[i + 1..] {
            if c.0.max(d.0) < minx || c.0.min(d.0) > maxx || c.1.max(d.1) < miny || c.1.min(d.1) > maxy {
                continue;
            }
            if proper_cross(a, b, c, d) {
                return true;
            }
        }
    }
    false
}

fn seg_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
    let (x, y) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    (x * x + y * y).sqrt()
}

fn dist_to_poly(p: (f64, f64), poly: &Poly) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let a = (poly[i].0 as f64, poly[i].1 as f64);
            let b = (poly[(i + 1) % n].0 as f64, poly[(i + 1) % n].1 as f64);
            seg_dist(p, a, b)
        })
        .fold(f64::INFINITY, f64::min)
}

fn inside(p: (i64, i64), poly: &Poly) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) {
            let x = a.0 as f64 + (p.1 - a.1) as f64 * (b.0 - a.0) as f64 / (b.1 - a.1) as f64;
            if (p.0 as f64) < x {
                c = !c;
            }
        }
    }
    c
}

#[derive(Default)]
struct OffsetStats {
    time: Duration,
    invalid: usize,
    not_containing: usize,
    vertex_dev_max: f64,
    edge_inward_max: f64,
    out_vertices: usize,
}

fn check_offset(orig: &Poly, out: &[Poly], d: f64, s: &mut OffsetStats) {
    if out.is_empty() || has_crossing(out) {
        s.invalid += 1;
        return;
    }
    s.out_vertices += out.iter().map(Vec::len).sum::<usize>();
    let outer = out.iter().max_by_key(|c| area2(c).abs()).cloned().unwrap_or_default();
    if orig.iter().any(|&p| !inside(p, &outer) && dist_to_poly((p.0 as f64, p.1 as f64), &outer) > 0.5) {
        s.not_containing += 1;
    }
    for c in out {
        for i in 0..c.len() {
            let p = (c[i].0 as f64, c[i].1 as f64);
            let dv = dist_to_poly(p, orig);
            if (dv - d).abs() > s.vertex_dev_max && dv < d * 1.5 {
                s.vertex_dev_max = (dv - d).abs();
            }
            let q = c[(i + 1) % c.len()];
            let m = ((c[i].0 + q.0) as f64 / 2.0, (c[i].1 + q.1) as f64 / 2.0);
            let dm = dist_to_poly(m, orig);
            s.edge_inward_max = s.edge_inward_max.max(d - dm);
        }
    }
}

fn to_io(p: &Poly) -> Vec<IntPoint<i32>> {
    p.iter().map(|&(x, y)| IntPoint::new(x as i32, y as i32)).collect()
}
fn from_io(shapes: &[Vec<Vec<IntPoint<i32>>>]) -> Vec<Poly> {
    shapes.iter().flatten().map(|c| c.iter().map(|p| (p.x as i64, p.y as i64)).collect()).collect()
}
fn to_cl(p: &Poly) -> Paths<clipper2::One> {
    Paths::from(vec![p.iter().map(|&(x, y)| (x as f64, y as f64)).collect::<Vec<_>>()])
}
fn from_cl(p: Paths<clipper2::One>) -> Vec<Poly> {
    let v: Vec<Vec<(f64, f64)>> = p.into();
    v.into_iter().map(|c| c.into_iter().map(|(x, y)| (x.round() as i64, y.round() as i64)).collect()).collect()
}

fn total_area(cs: &[Poly]) -> f64 {
    cs.iter().map(|c| area2(c) as f64 / 2.0).sum::<f64>().abs()
}

#[derive(Default)]
struct BoolStats {
    time: Duration,
    invalid: usize,
    area_err_max: f64,
}

fn main() {
    let mut rng = Rng(0x5EED_2026);
    let polys: Vec<Poly> = (0..1000).map(|_| random_poly(&mut rng)).collect();
    assert!(polys.iter().all(|p| !has_crossing(&[p.clone()])), "generator must produce simple polygons");
    let verts: usize = polys.iter().map(Vec::len).sum();
    println!("input: {} polygons, {} vertices (avg {:.1})", polys.len(), verts, verts as f64 / polys.len() as f64);

    let d: f64 = 1000.0; // 1 mm offset = spacing/2 for 2 mm spacing
    let chord_err: f64 = 1.0; // 1 µm
    // Round-join step so that chord error ≤ 1 µm: δ = 2·acos(1 − e/r)
    let step = 2.0 * (1.0 - chord_err / d).acos();

    // ---------------- offset: i_overlay
    let mut si = OffsetStats::default();
    let style = IntOutlineStyle::new(d as i32).line_join(IntLineJoin::Round(ArcOptions {
        max_step: Angle::from_radians(step).unwrap_or(ArcOptions::MIN_STEP),
        rotation_precision: 32,
    }));
    for p in &polys {
        let path = to_io(p);
        let t = Instant::now();
        let r = vec![path].outline(&style);
        si.time += t.elapsed();
        match r {
            Ok(shapes) => check_offset(p, &from_io(&shapes), d, &mut si),
            Err(_) => si.invalid += 1,
        }
    }

    // ---------------- offset: clipper2
    let mut sc = OffsetStats::default();
    for p in &polys {
        let path = to_cl(p);
        let t = Instant::now();
        let r = clipper2::inflate_with_arc_tolerance(path, d, JoinType::Round, EndType::Polygon, 2.0, chord_err);
        sc.time += t.elapsed();
        check_offset(p, &from_cl(r), d, &mut sc);
    }

    // ---------------- booleans: pairs (i, i+1) moved so that they overlap
    let pairs: Vec<(Poly, Poly)> = (0..polys.len())
        .map(|i| {
            let a = polys[i].clone();
            let b0 = &polys[(i + 1) % polys.len()];
            let ca = centroid(&a);
            let cb = centroid(b0);
            let shift = ((ca.0 - cb.0) as f64 * 0.7, (ca.1 - cb.1) as f64 * 0.7);
            let b = b0.iter().map(|&(x, y)| (x + shift.0 as i64 + 3000, y + shift.1 as i64 + 2000)).collect();
            (a, b)
        })
        .collect();
    let mut bi = [BoolStats::default(), BoolStats::default()];
    let mut bc = [BoolStats::default(), BoolStats::default()];
    for (a, b) in &pairs {
        let (aa, ab) = (total_area(&[a.clone()]), total_area(&[b.clone()]));
        // i_overlay
        let (ia, ib) = (vec![to_io(a)], vec![to_io(b)]);
        let t = Instant::now();
        let u = from_io(&i_overlay::core::overlay::Overlay::from_subj_and_clip(&ia, &ib).overlay(OverlayRule::Union, FillRule::NonZero));
        bi[0].time += t.elapsed();
        let t = Instant::now();
        let df = from_io(&i_overlay::core::overlay::Overlay::from_subj_and_clip(&ia, &ib).overlay(OverlayRule::Difference, FillRule::NonZero));
        bi[1].time += t.elapsed();
        let inter = from_io(&i_overlay::core::overlay::Overlay::from_subj_and_clip(&ia, &ib).overlay(OverlayRule::Intersect, FillRule::NonZero));
        record(&mut bi, &u, &df, &inter, aa, ab);
        // clipper2
        let t = Instant::now();
        let u = from_cl(clipper2::union(to_cl(a), to_cl(b), clipper2::FillRule::NonZero).unwrap_or_default());
        bc[0].time += t.elapsed();
        let t = Instant::now();
        let df = from_cl(clipper2::difference(to_cl(a), to_cl(b), clipper2::FillRule::NonZero).unwrap_or_default());
        bc[1].time += t.elapsed();
        let inter = from_cl(clipper2::intersect(to_cl(a), to_cl(b), clipper2::FillRule::NonZero).unwrap_or_default());
        record(&mut bc, &u, &df, &inter, aa, ab);
    }

    // ---------------- union of many (all 1000 polygons at once, scaled into a 1 m square → many overlaps)
    let all_io: Vec<Vec<IntPoint<i32>>> = polys.iter().map(to_io).collect();
    let t = Instant::now();
    let big_i = i_overlay::core::overlay::Overlay::from_subj(&all_io).overlay(OverlayRule::Subject, FillRule::NonZero);
    let ti = t.elapsed();
    let all_cl: Paths<clipper2::One> = Paths::from(polys.iter().map(|p| p.iter().map(|&(x, y)| (x as f64, y as f64)).collect::<Vec<_>>()).collect::<Vec<_>>());
    let t = Instant::now();
    let big_c = clipper2::union(all_cl, Paths::<clipper2::One>::default(), clipper2::FillRule::NonZero).unwrap_or_default();
    let tc = t.elapsed();
    let big_c = from_cl(big_c);
    let big_i = from_io(&big_i);
    let ai: f64 = big_i.iter().map(|c| area2(c) as f64 / 2.0).sum();
    let ac: f64 = big_c.iter().map(|c| area2(c) as f64 / 2.0).sum();

    println!("\n## Offset +1 mm, round joins, chord error ≤ 1 µm (1000 polygons)\n");
    println!("| library | total time | per polygon | invalid (self-crossing/empty) | not containing input | max vertex |dist−d| (µm) | max edge inward (µm) | output vertices |");
    println!("|---|---|---|---|---|---|---|---|");
    for (n, s) in [("i_overlay 9.3", &si), ("clipper2 0.6", &sc)] {
        println!(
            "| {n} | {:.1} ms | {:.1} µs | {} | {} | {:.2} | {:.2} | {} |",
            s.time.as_secs_f64() * 1e3,
            s.time.as_secs_f64() * 1e6 / 1000.0,
            s.invalid,
            s.not_containing,
            s.vertex_dev_max,
            s.edge_inward_max,
            s.out_vertices
        );
    }
    println!("\n## Boolean operations on 1000 overlapping pairs\n");
    println!("| library | union time | difference time | invalid results | max area identity error (relative) |");
    println!("|---|---|---|---|---|");
    for (n, s) in [("i_overlay 9.3", &bi), ("clipper2 0.6", &bc)] {
        println!(
            "| {n} | {:.1} ms | {:.1} ms | {} | {:.2e} |",
            s[0].time.as_secs_f64() * 1e3,
            s[1].time.as_secs_f64() * 1e3,
            s[0].invalid + s[1].invalid,
            s[0].area_err_max.max(s[1].area_err_max)
        );
    }
    println!("\n## Union of all 1000 polygons at once\n");
    println!("| library | time | contours | area (mm²) |");
    println!("|---|---|---|---|");
    println!("| i_overlay 9.3 | {:.1} ms | {} | {:.1} |", ti.as_secs_f64() * 1e3, big_i.len(), ai / 1e6);
    println!("| clipper2 0.6 | {:.1} ms | {} | {:.1} |", tc.as_secs_f64() * 1e3, big_c.len(), ac / 1e6);
}

fn centroid(p: &Poly) -> (i64, i64) {
    let n = p.len() as i64;
    (p.iter().map(|q| q.0).sum::<i64>() / n, p.iter().map(|q| q.1).sum::<i64>() / n)
}

/// Checks |A∪B| + |A∩B| = |A| + |B| and |A−B| = |A| − |A∩B|, and that results do not self-cross.
fn record(s: &mut [BoolStats; 2], u: &[Poly], df: &[Poly], inter: &[Poly], aa: f64, ab: f64) {
    let signed = |cs: &[Poly]| cs.iter().map(|c| area2(c) as f64 / 2.0).sum::<f64>().abs();
    let (au, ad, ai) = (signed(u), signed(df), signed(inter));
    let e1 = ((au + ai) - (aa + ab)).abs() / (aa + ab);
    let e2 = (ad - (aa - ai)).abs() / aa;
    s[0].area_err_max = s[0].area_err_max.max(e1);
    s[1].area_err_max = s[1].area_err_max.max(e2);
    if has_crossing(u) {
        s[0].invalid += 1;
    }
    if has_crossing(df) {
        s[1].invalid += 1;
    }
}
