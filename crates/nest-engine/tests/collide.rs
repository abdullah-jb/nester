//! T2.2: the collision engine never says "free" where the exact validator finds a violation (PLAN §8.4).
//!
//! A sheet with a forbidden zone is filled through the index (random poses pushed to contact), the whole
//! layout is validated, then random and near-contact queries are cross-checked against the validator.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use nest_engine::collide::{Dir, LayoutIndex, Margins};
use nest_engine::shapes::{CollisionShape, PartShapes, ShapeCache};
use nest_engine::validate::{ValidationParams, ValidationPlacement, ValidationSheet, validate};
use nest_geom::{
    Contour, Edge, IP, IPoly, IPolyHoles, IRect, Island, MilliDeg, P2, PartGeometry, Pose, Um,
};
use std::sync::Arc;
use std::time::Instant;

const SHEET_W: Um = 1_200_000;
const SHEET_H: Um = 800_000;
const ZONE: (Um, Um, Um, Um) = (500_000, 300_000, 600_000, 380_000);
const MARGINS: Margins = Margins {
    spacing: 3_000,
    edge_margin: 8_000,
    zone_margin: 5_000,
};

/// Small deterministic generator (splitmix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn range(&mut self, lo: Um, hi: Um) -> Um {
        lo + self.below((hi - lo).max(1) as u64) as Um
    }
}

fn island(outer: Contour, holes: Vec<Contour>) -> Island {
    let mut i = Island { outer, holes };
    i.normalize();
    i
}

fn single(outer: Contour, holes: Vec<Contour>) -> PartGeometry {
    PartGeometry {
        islands: vec![island(outer, holes)],
        ..PartGeometry::default()
    }
}

fn poly(pts: &[(f64, f64)]) -> Contour {
    Contour::polygon(&pts.iter().map(|&(x, y)| P2::new(x, y)).collect::<Vec<_>>())
}

fn star(n: usize, r1: f64, r2: f64) -> Contour {
    let pts: Vec<(f64, f64)> = (0..2 * n)
        .map(|i| {
            let a = std::f64::consts::PI * i as f64 / n as f64;
            let r = if i % 2 == 0 { r1 } else { r2 };
            (r * a.cos(), r * a.sin())
        })
        .collect();
    poly(&pts)
}

/// Test parts (mm, roughly centred): concave, arcs, holes, compound, thin, many vertices.
fn parts() -> Vec<PartGeometry> {
    let l = Contour::new(vec![
        Edge::line(P2::new(-50.0, -40.0), P2::new(50.0, -40.0)),
        Edge::line(P2::new(50.0, -40.0), P2::new(50.0, -10.0)),
        Edge::line(P2::new(50.0, -10.0), P2::new(0.0, -10.0)),
        Edge::from_bulge(
            P2::new(0.0, -10.0),
            P2::new(-10.0, 0.0),
            -(std::f64::consts::PI / 8.0).tan(),
        ),
        Edge::line(P2::new(-10.0, 0.0), P2::new(-10.0, 40.0)),
        Edge::line(P2::new(-10.0, 40.0), P2::new(-50.0, 40.0)),
        Edge::line(P2::new(-50.0, 40.0), P2::new(-50.0, -40.0)),
    ]);
    let rect = |w: f64, h: f64| {
        poly(&[
            (-w / 2.0, -h / 2.0),
            (w / 2.0, -h / 2.0),
            (w / 2.0, h / 2.0),
            (-w / 2.0, h / 2.0),
        ])
    };
    let compound = PartGeometry {
        islands: vec![
            island(Contour::circle(P2::new(-40.0, 0.0), 15.0), vec![]),
            island(
                poly(&[(20.0, -30.0), (50.0, -30.0), (50.0, 30.0), (20.0, 30.0)]),
                vec![],
            ),
        ],
        ..PartGeometry::default()
    };
    vec![
        single(l, vec![]),
        single(Contour::circle(P2::new(0.0, 0.0), 40.0), vec![]),
        single(star(7, 60.0, 25.0), vec![]),
        single(rect(120.0, 30.0), vec![]),
        single(
            rect(90.0, 90.0),
            vec![Contour::circle(P2::new(0.0, 0.0), 30.0)],
        ),
        compound,
        single(rect(200.0, 4.0), vec![]),
        single(star(120, 80.0, 74.0), vec![]),
    ]
}

fn sheet_outline() -> IPolyHoles {
    IPolyHoles {
        outer: IPoly::new(vec![
            IP::new(0, 0),
            IP::new(SHEET_W, 0),
            IP::new(SHEET_W, SHEET_H),
            IP::new(0, SHEET_H),
        ]),
        holes: Vec::new(),
    }
}

fn zone() -> IPolyHoles {
    let (x0, y0, x1, y1) = ZONE;
    IPolyHoles {
        outer: IPoly::new(vec![
            IP::new(x0, y0),
            IP::new(x1, y0),
            IP::new(x1, y1),
            IP::new(x0, y1),
        ]),
        holes: Vec::new(),
    }
}

fn mm(v: Um) -> f64 {
    v as f64 / 1000.0
}

fn validation_sheet() -> ValidationSheet {
    let (x0, y0, x1, y1) = ZONE;
    let mut s = ValidationSheet::rectangle(mm(SHEET_W), mm(SHEET_H));
    s.forbidden.push(island(
        poly(&[
            (mm(x0), mm(y0)),
            (mm(x1), mm(y0)),
            (mm(x1), mm(y1)),
            (mm(x0), mm(y1)),
        ]),
        vec![],
    ));
    s
}

fn params() -> ValidationParams {
    ValidationParams {
        spacing: mm(MARGINS.spacing),
        edge_margin: mm(MARGINS.edge_margin),
        zone_margin: mm(MARGINS.zone_margin),
        tol: 0.0,
    }
}

#[derive(Clone, Copy, Debug)]
struct Placed {
    part: usize,
    angle: MilliDeg,
    mirror: bool,
    at: IP,
    bbox: IRect,
}

fn vplacement(p: &Placed) -> ValidationPlacement {
    ValidationPlacement {
        item: p.part,
        transform: Pose::new(p.at.x, p.at.y, i64::from(p.angle), p.mirror).affine(),
        host: None,
    }
}

struct World {
    geoms: Vec<PartGeometry>,
    parts: Vec<PartShapes>,
    cache: ShapeCache,
    angles: Vec<MilliDeg>,
}

impl World {
    fn new() -> World {
        let geoms = parts();
        let parts = geoms
            .iter()
            .enumerate()
            .map(|(i, g)| PartShapes::new(i as u64, g.clone()))
            .collect();
        World {
            geoms,
            parts,
            cache: ShapeCache::new(256 << 20),
            angles: vec![0, 90_000, 180_000, 270_000, 33_333, 123_456, 301_001],
        }
    }
    fn shape(&self, part: usize, angle: MilliDeg, mirror: bool) -> Arc<CollisionShape> {
        self.cache
            .get(&self.parts[part], angle, mirror, MARGINS.spacing)
            .unwrap()
    }
    fn random_pose(&self, rng: &mut Rng) -> (usize, MilliDeg, bool, IP) {
        let part = rng.below(self.parts.len() as u64) as usize;
        let angle = self.angles[rng.below(self.angles.len() as u64) as usize];
        let mirror = rng.below(2) == 0;
        let at = IP::new(rng.range(0, SHEET_W), rng.range(0, SHEET_H));
        (part, angle, mirror, at)
    }
}

/// Fills the sheet: random free poses pushed left and down to contact.
fn fill(
    w: &World,
    idx: &mut LayoutIndex,
    rng: &mut Rng,
    attempts: usize,
    max: usize,
) -> Vec<Placed> {
    let mut placed = Vec::new();
    for _ in 0..attempts {
        if placed.len() >= max {
            break;
        }
        let (part, angle, mirror, at) = w.random_pose(rng);
        let s = w.shape(part, angle, mirror);
        if idx.collides(&s, at, &[]) {
            continue;
        }
        let mut p = at;
        for _ in 0..3 {
            p = idx.push_to_contact(&s, p, Dir::Left, &[]);
            p = idx.push_to_contact(&s, p, Dir::Down, &[]);
        }
        assert!(!idx.collides(&s, p, &[]));
        idx.insert(placed.len() as u64, s.clone(), p);
        placed.push(Placed {
            part,
            angle,
            mirror,
            at: p,
            bbox: s.bbox.offset(p.x, p.y),
        });
    }
    placed
}

#[test]
fn filled_layout_is_valid_and_index_operations_agree() {
    let w = World::new();
    let mut idx = LayoutIndex::new(&sheet_outline(), &[zone()], MARGINS, Some(60_000)).unwrap();
    let mut rng = Rng(7);
    let placed = fill(&w, &mut idx, &mut rng, 1_500, usize::MAX);
    assert!(placed.len() > 40, "only {} placed", placed.len());
    let mut vs = validation_sheet();
    vs.placements = placed.iter().map(vplacement).collect();
    let rep = validate(&w.geoms, &[vs], &[], &params());
    assert!(rep.is_valid(), "{:?}", rep.errors.first());
    // every placed shape collides with itself, and not when ignored
    for (k, p) in placed.iter().enumerate() {
        let s = w.shape(p.part, p.angle, p.mirror);
        assert!(idx.collides(&s, p.at, &[]));
        assert!(!idx.collides(&s, p.at, &[k as u64]));
    }
    // removing and re-inserting keeps answers identical
    let probe: Vec<_> = (0..300).map(|_| w.random_pose(&mut rng)).collect();
    let before: Vec<bool> = probe
        .iter()
        .map(|&(part, a, m, at)| idx.collides(&w.shape(part, a, m), at, &[]))
        .collect();
    for k in (0..placed.len()).step_by(3) {
        assert!(idx.remove(k as u64));
    }
    for k in (0..placed.len()).step_by(3) {
        let p = &placed[k];
        idx.insert(k as u64, w.shape(p.part, p.angle, p.mirror), p.at);
    }
    let after: Vec<bool> = probe
        .iter()
        .map(|&(part, a, m, at)| idx.collides(&w.shape(part, a, m), at, &[]))
        .collect();
    assert_eq!(before, after);
}

/// Validates one query against the placed shapes around it.
fn violates(w: &World, placed: &[Placed], q: &Placed) -> bool {
    let reach = q.bbox.grow(MARGINS.spacing + 2_000);
    let mut vs = validation_sheet();
    vs.placements = placed
        .iter()
        .filter(|p| p.bbox.intersects(&reach))
        .map(vplacement)
        .collect();
    vs.placements.push(vplacement(q));
    !validate(&w.geoms, &[vs], &[], &params()).is_valid()
}

#[test]
fn one_hundred_thousand_queries_never_falsely_free() {
    let w = World::new();
    let mut idx = LayoutIndex::new(&sheet_outline(), &[zone()], MARGINS, Some(60_000)).unwrap();
    let mut rng = Rng(2026);
    // about half full, so that random poses are often free
    let placed = fill(&w, &mut idx, &mut rng, 1_500, 40);

    // queries: 40 % uniform, 60 % around contacts (at the contact and 1–30 µm into it)
    let mut queries: Vec<Placed> = Vec::with_capacity(100_000);
    while queries.len() < 100_000 {
        let (part, angle, mirror, mut at) = w.random_pose(&mut rng);
        let s = w.shape(part, angle, mirror);
        let near_contact = rng.below(10) >= 4;
        if near_contact {
            for _ in 0..50 {
                if !idx.collides(&s, at, &[]) {
                    break;
                }
                at = IP::new(rng.range(0, SHEET_W), rng.range(0, SHEET_H));
            }
        }
        let mk = |at: IP| Placed {
            part,
            angle,
            mirror,
            at,
            bbox: s.bbox.offset(at.x, at.y),
        };
        if !near_contact || idx.collides(&s, at, &[]) {
            queries.push(mk(at));
            continue;
        }
        let dir = Dir::ALL[rng.below(4) as usize];
        let c = idx.push_to_contact(&s, at, dir, &[]);
        for d in [0, 1, 3, 10, 30] {
            queries.push(mk(dir.step(c, d)));
        }
    }
    queries.truncate(100_000);

    let shapes: Vec<Arc<CollisionShape>> = queries
        .iter()
        .map(|q| w.shape(q.part, q.angle, q.mirror))
        .collect();
    let (mut t_free, mut t_hit) = (0.0f64, 0.0f64);
    let answers: Vec<bool> = queries
        .iter()
        .zip(&shapes)
        .map(|(q, s)| {
            let t0 = Instant::now();
            let hit = idx.collides(s, q.at, &[]);
            let dt = t0.elapsed().as_secs_f64();
            if hit {
                t_hit += dt;
            } else {
                t_free += dt;
            }
            hit
        })
        .collect();
    // push-to-contact speed from free poses
    let t0 = Instant::now();
    let mut pushes = 0;
    for (q, s) in queries.iter().zip(&shapes).take(20_000) {
        if !idx.collides(s, q.at, &[]) {
            let _ = idx.push_to_contact(s, q.at, Dir::Left, &[]);
            pushes += 1;
        }
    }
    let t_push = t0.elapsed().as_secs_f64();

    let mut false_free = 0;
    let mut free = 0;
    for (q, &hit) in queries.iter().zip(&answers) {
        if !hit {
            free += 1;
            if violates(&w, &placed, q) {
                false_free += 1;
                eprintln!("false free: {q:?}");
            }
        }
    }
    // conservativeness near contact: collisions within 30 µm of a contact that the validator accepts
    let collided = answers.iter().filter(|&&h| h).count();
    eprintln!(
        "T2.2 cross-check: {} placed, {} queries ({} free, {} collide), {} false free; \
         collide answer {:.2} µs, free answer {:.2} µs, push_to_contact {:.1} µs",
        placed.len(),
        queries.len(),
        free,
        collided,
        false_free,
        t_hit * 1e6 / collided.max(1) as f64,
        t_free * 1e6 / free.max(1) as f64,
        t_push * 1e6 / f64::from(pushes.max(1)),
    );
    assert_eq!(false_free, 0);
    assert!(free > 10_000 && collided > 10_000);
}
