//! Part shapes for the engine (PLAN §8.2): conservative collision shapes per (angle, mirror, spacing) and
//! a bounded LRU cache.
//!
//! Preparation, once per (part, spacing): conservative arc polygonization of the outlines (holes are
//! ignored without part-in-part) → integers → inflate by `spacing/2 + SAFETY` (round joins) → conservative
//! simplification (ε = min(20 µm, spacing/20)). Per angle and mirror: mirror (x → −x), rotate, round to
//! µm (≤ 0.71 µm, covered by SAFETY), rebuild bbox, hull and poles. Every collision shape contains the
//! original material grown by `spacing/2`.

use crate::collide::POLE_PAIRS;
use crate::edges::EdgeGrid;
use nest_geom::ops::{self, GeomError};
use nest_geom::polygonize::{ARC_TOL_MM, conservative, to_ipoly};
use nest_geom::surrogate::{PoleOptions, convex_hull, poles};
use nest_geom::{Circle, IP, IPoly, IPolyHoles, IRect, MilliDeg, PartGeometry, SAFETY_UM, Um};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// Largest simplification tolerance (µm).
pub const MAX_SIMPLIFY_UM: Um = 20;

/// A collision shape at one angle/mirror, in part coordinates (place it by translating).
#[derive(Clone, Debug, PartialEq)]
pub struct CollisionShape {
    /// Inflated outlines (CCW, disjoint).
    pub polys: Vec<IPoly>,
    /// Convex hull of all outlines (CCW).
    pub hull: IPoly,
    /// Bounding box.
    pub bbox: IRect,
    /// Inscribed circles (for certain collisions).
    pub poles: Vec<Circle>,
    /// Twice the area (exact).
    pub area2: i128,
    /// Rotation used (millidegrees).
    pub angle: MilliDeg,
    /// Mirrored before rotating.
    pub mirror: bool,
    /// Spacing (µm) the shape was inflated for.
    pub spacing: Um,
    /// Edge buckets, one per outline in `polys`.
    pub grids: Vec<EdgeGrid>,
    /// One convex outline (equal to its hull): the hull test is exact.
    pub convex: bool,
}

impl CollisionShape {
    /// Approximate memory use (bytes) for the cache bound.
    pub fn bytes(&self) -> usize {
        let pts: usize =
            self.polys.iter().map(|p| p.pts.len()).sum::<usize>() + self.hull.pts.len();
        std::mem::size_of::<CollisionShape>()
            + pts * std::mem::size_of::<IP>()
            + self.poles.len() * std::mem::size_of::<Circle>()
            + self.polys.len() * (std::mem::size_of::<IPoly>() + std::mem::size_of::<EdgeGrid>())
            + self.grids.iter().map(EdgeGrid::bytes).sum::<usize>()
    }
}

/// Rotates an integer point by `angle` millidegrees after an optional mirror; exact for quarter turns,
/// rounded to µm otherwise.
pub fn transform_point(p: IP, angle: MilliDeg, mirror: bool, sc: (f64, f64)) -> IP {
    let x = if mirror { -p.x } else { p.x };
    let y = p.y;
    match angle.rem_euclid(360_000) {
        0 => IP::new(x, y),
        90_000 => IP::new(-y, x),
        180_000 => IP::new(-x, -y),
        270_000 => IP::new(y, -x),
        _ => {
            let (s, c) = sc;
            let (xf, yf) = (x as f64, y as f64);
            IP::new(
                (c * xf - s * yf).round() as Um,
                (s * xf + c * yf).round() as Um,
            )
        }
    }
}

/// Prepared (inflated, simplified, unrotated) outlines of a part for one spacing.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    /// Outlines.
    pub polys: Vec<IPolyHoles>,
    /// Poles of the prepared outlines.
    pub poles: Vec<Circle>,
}

/// Engine view of one part: original geometry + lazily prepared collision shapes.
#[derive(Debug)]
pub struct PartShapes {
    /// Stable key (part id and revision) for the cache.
    pub key: u64,
    /// Original geometry (part coordinates; the local origin is normally the outline centroid).
    pub geometry: PartGeometry,
    /// Conservative polygons of the outlines (no inflation), µm.
    pub base: Vec<IPolyHoles>,
    /// Net area (mm²).
    pub net_area: f64,
    prepared: Mutex<HashMap<Um, Arc<Prepared>>>,
}

impl PartShapes {
    /// Builds the base polygons of a part (outlines only; holes are not collision geometry in v1).
    pub fn new(key: u64, geometry: PartGeometry) -> PartShapes {
        let base = geometry
            .islands
            .iter()
            .map(|isl| {
                let mut i = isl.clone();
                i.normalize();
                IPolyHoles {
                    outer: to_ipoly(&conservative(&i.outer, ARC_TOL_MM)),
                    holes: Vec::new(),
                }
            })
            .filter(|p| p.outer.pts.len() >= 3)
            .collect();
        PartShapes {
            key,
            net_area: geometry.net_area(),
            geometry,
            base,
            prepared: Mutex::new(HashMap::new()),
        }
    }

    /// Inflated and simplified outlines for a spacing (µm), cached per spacing.
    pub fn prepared(&self, spacing: Um) -> Result<Arc<Prepared>, GeomError> {
        if let Ok(m) = self.prepared.lock()
            && let Some(p) = m.get(&spacing)
        {
            return Ok(p.clone());
        }
        let grow = spacing.max(0) / 2 + spacing.max(0) % 2 + SAFETY_UM;
        let inflated = ops::offset(&self.base, grow)?;
        let eps = MAX_SIMPLIFY_UM.min(spacing.max(0) / 20);
        let simple = ops::simplify_conservative(&inflated, eps)?;
        // outlines only: holes of the inflated shape are filled (no part-in-part in v1)
        let polys: Vec<IPolyHoles> = simple
            .into_iter()
            .map(|p| IPolyHoles {
                outer: p.outer,
                holes: Vec::new(),
            })
            .collect();
        let polys = ops::normalize(&polys)?;
        // collision tests compare only the first `POLE_PAIRS`: computing more would be wasted
        let pl = poles(
            &polys,
            PoleOptions {
                max_poles: POLE_PAIRS,
                ..PoleOptions::default()
            },
        );
        let p = Arc::new(Prepared { polys, poles: pl });
        if let Ok(mut m) = self.prepared.lock() {
            m.insert(spacing, p.clone());
        }
        Ok(p)
    }

    /// Builds the collision shape at an angle/mirror for a spacing (no cache).
    pub fn build_shape(
        &self,
        angle: MilliDeg,
        mirror: bool,
        spacing: Um,
    ) -> Result<CollisionShape, GeomError> {
        let prep = self.prepared(spacing)?;
        let sc = (f64::from(angle) / 1000.0).to_radians().sin_cos();
        let mut polys = Vec::with_capacity(prep.polys.len());
        let mut area2 = 0i128;
        for p in &prep.polys {
            let mut q = IPoly::new(
                p.outer
                    .pts
                    .iter()
                    .map(|&v| transform_point(v, angle, mirror, sc))
                    .collect(),
            );
            if mirror {
                q.reverse(); // mirroring flips the orientation back to CCW
            }
            area2 += q.area2().abs();
            polys.push(q);
        }
        let hull = convex_hull(polys.iter().flat_map(|p| p.pts.iter().copied()));
        let bbox = polys.iter().fold(IRect::of(&[]), |b, p| b.union(p.bbox()));
        let poles = prep
            .poles
            .iter()
            .filter_map(|c| {
                // rounding moves the centre and the boundary by ≤ 0.71 µm each: shrink by 2 µm
                let r = c.r - 2;
                (r > 0).then(|| Circle {
                    c: transform_point(c.c, angle, mirror, sc),
                    r,
                })
            })
            .collect();
        let grids = polys.iter().map(EdgeGrid::new).collect();
        let convex = polys.len() == 1 && polys[0].pts.len() == hull.pts.len();
        Ok(CollisionShape {
            polys,
            hull,
            bbox,
            poles,
            area2,
            angle: angle.rem_euclid(360_000),
            mirror,
            spacing,
            grids,
            convex,
        })
    }
}

/// Cache key: (part key, angle, mirror, spacing).
type Key = (u64, MilliDeg, bool, Um);

struct Lru {
    map: HashMap<Key, (Arc<CollisionShape>, u64, usize)>,
    order: BTreeMap<u64, Key>,
    tick: u64,
    bytes: usize,
    hits: u64,
    misses: u64,
}

/// Bounded LRU cache of collision shapes (`perf.shape_cache_mb`), shared by all workers.
pub struct ShapeCache {
    max_bytes: usize,
    inner: Mutex<Lru>,
}

impl std::fmt::Debug for ShapeCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShapeCache")
            .field("max_bytes", &self.max_bytes)
            .field("stats", &self.stats())
            .finish()
    }
}

/// Cache counters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheStats {
    /// Lookups answered from the cache.
    pub hits: u64,
    /// Lookups that built a shape.
    pub misses: u64,
    /// Shapes held.
    pub entries: usize,
    /// Approximate bytes held.
    pub bytes: usize,
}

impl ShapeCache {
    /// A cache holding at most `max_bytes` (approximate) of shapes.
    pub fn new(max_bytes: usize) -> ShapeCache {
        ShapeCache {
            max_bytes,
            inner: Mutex::new(Lru {
                map: HashMap::new(),
                order: BTreeMap::new(),
                tick: 0,
                bytes: 0,
                hits: 0,
                misses: 0,
            }),
        }
    }

    /// The collision shape of `part` at an angle/mirror for a spacing; built on a miss.
    pub fn get(
        &self,
        part: &PartShapes,
        angle: MilliDeg,
        mirror: bool,
        spacing: Um,
    ) -> Result<Arc<CollisionShape>, GeomError> {
        let key = (part.key, angle.rem_euclid(360_000), mirror, spacing);
        if let Ok(mut g) = self.inner.lock() {
            let lru = &mut *g;
            lru.tick += 1;
            let tick = lru.tick;
            if let Some(entry) = lru.map.get_mut(&key) {
                lru.order.remove(&entry.1);
                entry.1 = tick;
                lru.order.insert(tick, key);
                lru.hits += 1;
                return Ok(entry.0.clone());
            }
            lru.misses += 1;
        }
        // build outside the lock (other workers keep going)
        let shape = Arc::new(part.build_shape(key.1, mirror, spacing)?);
        let size = shape.bytes();
        if let Ok(mut g) = self.inner.lock() {
            let lru = &mut *g;
            if size <= self.max_bytes && !lru.map.contains_key(&key) {
                lru.tick += 1;
                let tick = lru.tick;
                lru.map.insert(key, (shape.clone(), tick, size));
                lru.order.insert(tick, key);
                lru.bytes += size;
                while lru.bytes > self.max_bytes {
                    let Some((_, old)) = lru.order.pop_first() else {
                        break;
                    };
                    if let Some((_, _, b)) = lru.map.remove(&old) {
                        lru.bytes -= b;
                    }
                }
            }
        }
        Ok(shape)
    }

    /// Largest size in bytes.
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Counters.
    pub fn stats(&self) -> CacheStats {
        match self.inner.lock() {
            Ok(g) => CacheStats {
                hits: g.hits,
                misses: g.misses,
                entries: g.map.len(),
                bytes: g.bytes,
            },
            Err(_) => CacheStats {
                hits: 0,
                misses: 0,
                entries: 0,
                bytes: 0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_geom::{Contour, Edge, Island, P2, Pose};
    use proptest::prelude::*;

    /// An L-shaped part with a rounded corner and a hole, centred near the origin.
    fn l_part() -> PartGeometry {
        let outer = Contour::new(vec![
            Edge::line(P2::new(-50.0, -40.0), P2::new(50.0, -40.0)),
            Edge::line(P2::new(50.0, -40.0), P2::new(50.0, -10.0)),
            Edge::line(P2::new(50.0, -10.0), P2::new(0.0, -10.0)),
            // concave quarter arc
            Edge::from_bulge(
                P2::new(0.0, -10.0),
                P2::new(-10.0, 0.0),
                -(std::f64::consts::PI / 8.0).tan(),
            ),
            Edge::line(P2::new(-10.0, 0.0), P2::new(-10.0, 40.0)),
            Edge::line(P2::new(-10.0, 40.0), P2::new(-50.0, 40.0)),
            Edge::line(P2::new(-50.0, 40.0), P2::new(-50.0, -40.0)),
        ]);
        PartGeometry {
            islands: vec![Island {
                outer,
                holes: vec![Contour::circle(P2::new(-30.0, -25.0), 5.0)],
            }],
            ..PartGeometry::default()
        }
    }

    fn disc(r: f64) -> PartGeometry {
        PartGeometry {
            islands: vec![Island {
                outer: Contour::circle(P2::new(0.0, 0.0), r),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        }
    }

    /// Distance (µm) from a real point to the boundary of an integer polygon, negative outside.
    fn signed_depth(polys: &[IPoly], p: P2) -> f64 {
        let (x, y) = (p.x * 1000.0, p.y * 1000.0);
        let mut best = f64::INFINITY;
        let mut inside = false;
        for poly in polys {
            let mut wn = false;
            for (a, b) in poly.edges() {
                let (ax, ay, bx, by) = (a.x as f64, a.y as f64, b.x as f64, b.y as f64);
                let (dx, dy) = (bx - ax, by - ay);
                let l2 = dx * dx + dy * dy;
                let t = if l2 == 0.0 {
                    0.0
                } else {
                    (((x - ax) * dx + (y - ay) * dy) / l2).clamp(0.0, 1.0)
                };
                let (ex, ey) = (x - ax - t * dx, y - ay - t * dy);
                best = best.min((ex * ex + ey * ey).sqrt());
                if (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax) {
                    wn = !wn;
                }
            }
            inside |= wn;
        }
        if inside { best } else { -best }
    }

    /// Points along every outer contour of `g` after mirror/rotation.
    fn outline_samples(g: &PartGeometry, angle: MilliDeg, mirror: bool) -> Vec<P2> {
        let t = Pose::new(0, 0, i64::from(angle), mirror).affine();
        let mut out = Vec::new();
        for isl in &g.islands {
            for e in &isl.outer.edges {
                for k in 0..40 {
                    out.push(t.apply(e.point_at(f64::from(k) / 40.0)));
                }
            }
        }
        out
    }

    #[test]
    fn shapes_contain_the_grown_outline() {
        let part = PartShapes::new(1, l_part());
        for spacing in [0, 1, 2_000, 5_001] {
            for (angle, mirror) in [(0, false), (90_000, true), (12_345, false), (200_500, true)] {
                let s = part
                    .build_shape(angle, mirror, spacing)
                    .unwrap_or_else(|e| panic!("{e:?}"));
                let need = (spacing as f64) / 2.0;
                for p in outline_samples(&part.geometry, angle, mirror) {
                    let d = signed_depth(&s.polys, p);
                    assert!(
                        d >= need + 2.0,
                        "spacing {spacing} angle {angle} mirror {mirror}: depth {d}"
                    );
                }
                for poly in &s.polys {
                    assert!(poly.is_ccw());
                    assert!(s.bbox.contains_rect(&poly.bbox()));
                    for &v in &poly.pts {
                        assert_ne!(s.hull.locate(v), nest_geom::Location::Outside);
                    }
                }
                // poles lie inside the shape
                for c in &s.poles {
                    let p = P2::new(c.c.x as f64 / 1000.0, c.c.y as f64 / 1000.0);
                    assert!(signed_depth(&s.polys, p) >= c.r as f64);
                }
                assert!(s.area2 > 0);
            }
        }
    }

    #[test]
    fn holes_are_not_collision_geometry_and_the_shape_stays_tight() {
        let part = PartShapes::new(2, l_part());
        let s = part
            .build_shape(0, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(s.polys.len(), 1);
        // gross L area 100×30 + 40×50 − small concave corner, grown by ~1 mm all round: well under +5 %
        let area = s.area2 as f64 / 2.0 / 1e6;
        let gross = part.geometry.gross_area();
        assert!(
            area > gross && area < gross * 1.05 + 400.0,
            "area {area} gross {gross}"
        );
    }

    #[test]
    fn quarter_turns_are_exact() {
        let part = PartShapes::new(3, l_part());
        let base = part
            .build_shape(0, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let q = part
            .build_shape(90_000, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let expect: Vec<IP> = base.polys[0]
            .pts
            .iter()
            .map(|p| IP::new(-p.y, p.x))
            .collect();
        assert_eq!(q.polys[0].pts, expect);
        let half = part
            .build_shape(180_000, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(half.area2, base.area2);
        // −90° is normalized to 270°
        let neg = part
            .build_shape(-90_000, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(neg.angle, 270_000);
        // mirroring keeps the area and the CCW orientation
        let m = part
            .build_shape(0, true, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(m.area2, base.area2);
        assert!(m.polys[0].is_ccw());
        let mirrored: Vec<IP> = base.polys[0]
            .pts
            .iter()
            .map(|p| IP::new(-p.x, p.y))
            .collect();
        let mut a = m.polys[0].pts.clone();
        let mut b = mirrored;
        a.sort_by_key(|p| (p.x, p.y));
        b.sort_by_key(|p| (p.x, p.y));
        assert_eq!(a, b);
    }

    #[test]
    fn compound_parts_keep_each_island() {
        let mut g = disc(10.0);
        g.islands.push(Island {
            outer: Contour::circle(P2::new(100.0, 0.0), 10.0),
            holes: Vec::new(),
        });
        let part = PartShapes::new(4, g);
        let s = part
            .build_shape(45_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(s.polys.len(), 2);
        // the hull spans both islands
        assert!(s.hull.contains(IP::new(35_355, 35_355)));
    }

    #[test]
    fn cache_hits_and_misses() {
        let part = PartShapes::new(5, l_part());
        let cache = ShapeCache::new(64 << 20);
        let a = cache
            .get(&part, 30_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let b = cache
            .get(&part, 30_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(Arc::ptr_eq(&a, &b));
        // 390° is the same key as 30°
        let c = cache
            .get(&part, 390_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(Arc::ptr_eq(&a, &c));
        // mirror, spacing and part are part of the key
        let _ = cache
            .get(&part, 30_000, true, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let _ = cache
            .get(&part, 30_000, false, 3_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let other = PartShapes::new(6, disc(20.0));
        let _ = cache
            .get(&other, 30_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let st = cache.stats();
        assert_eq!((st.hits, st.misses, st.entries), (2, 4, 4));
        assert!(st.bytes > 0);
    }

    #[test]
    fn cache_respects_its_memory_bound_and_evicts_least_recent() {
        let part = PartShapes::new(7, l_part());
        let one = part
            .build_shape(1_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .bytes();
        let bound = one * 3 + one / 2;
        let cache = ShapeCache::new(bound);
        for k in 0..40 {
            let _ = cache
                .get(&part, 1_000 * (k + 1), false, 2_000)
                .unwrap_or_else(|e| panic!("{e:?}"));
            let st = cache.stats();
            assert!(st.bytes <= bound, "bytes {} > bound {bound}", st.bytes);
            assert!(st.entries <= 3);
        }
        // LRU: touch the oldest of the three, add one more, the touched one survives
        let st = cache.stats();
        assert_eq!(st.entries, 3);
        let _ = cache
            .get(&part, 38_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}")); // hit
        let _ = cache
            .get(&part, 99_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}")); // evicts 39°
        let before = cache.stats();
        let _ = cache
            .get(&part, 38_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(cache.stats().hits, before.hits + 1);
        let _ = cache
            .get(&part, 39_000, false, 2_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(cache.stats().misses, before.misses + 1);
    }

    #[test]
    fn a_shape_larger_than_the_cache_is_returned_but_not_kept() {
        let part = PartShapes::new(8, l_part());
        let cache = ShapeCache::new(16);
        let s = cache
            .get(&part, 0, false, 0)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert!(!s.polys.is_empty());
        let st = cache.stats();
        assert_eq!((st.entries, st.bytes, st.misses), (0, 0, 1));
    }

    #[test]
    fn cache_is_shared_between_threads() {
        let part = PartShapes::new(9, l_part());
        let cache = ShapeCache::new(1 << 20);
        std::thread::scope(|sc| {
            for _ in 0..4 {
                sc.spawn(|| {
                    for k in 0..50 {
                        let s = cache.get(&part, 5_000 * (k % 10), k % 2 == 0, 1_000);
                        assert!(s.is_ok());
                    }
                });
            }
        });
        let st = cache.stats();
        assert_eq!(st.hits + st.misses, 200);
        assert!(st.entries <= 20 && st.bytes <= 1 << 20);
        // a shape built twice concurrently is the same shape
        let a = part
            .build_shape(5_000, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let b = cache
            .get(&part, 5_000, false, 1_000)
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(a, *b);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        #[test]
        fn any_pose_is_conservative(angle in 0i32..360_000, mirror: bool, spacing in 0i64..8_000) {
            let part = PartShapes::new(10, l_part());
            let s = part.build_shape(angle, mirror, spacing).unwrap_or_else(|e| panic!("{e:?}"));
            let need = spacing as f64 / 2.0;
            for p in outline_samples(&part.geometry, angle, mirror) {
                let d = signed_depth(&s.polys, p);
                prop_assert!(d >= need + 2.0, "depth {} < {}", d, need + 2.0);
            }
        }
    }
}
