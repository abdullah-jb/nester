//! Collision engine (ADR-003, PLAN §8.4): the sheet container and an incremental index of placed shapes.
//!
//! All tests are exact integer tests on closed sets: shapes that touch collide, and a shape must lie in
//! the open interior of the container. Since every collision shape is the part grown by `spacing/2 +
//! SAFETY`, a "free" answer always means the original parts keep at least `spacing` between them,
//! `edge_margin` from the sheet edge and `zone_margin` from forbidden zones.
//!
//! Query pipeline per placed shape: grid broad phase → bbox → poles (certain collision) → convex-hull
//! separation (certain non-collision; exact for convex shapes) → edge–edge intersection through edge
//! buckets → one containment test each way.

use crate::edges::{EdgeGrid, edge};
use crate::shapes::CollisionShape;
use nest_geom::int::{orient, segments_intersect};
use nest_geom::ops::{self, GeomError};
use nest_geom::{IP, IPoly, IPolyHoles, IRect, Location, Um};
use std::collections::HashMap;
use std::sync::Arc;

/// Identifies a placement in a [`LayoutIndex`].
pub type PlacementKey = u64;

/// Poles compared per pair of shapes (the largest ones); no more are computed per shape.
pub(crate) const POLE_PAIRS: usize = 4;
/// Hulls with at most this many vertices are scanned; larger ones are walked to the farthest vertex.
const SCAN_VERTICES: usize = 8;

/// A direction of motion along an axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dir {
    /// −x.
    Left,
    /// +x.
    Right,
    /// −y.
    Down,
    /// +y.
    Up,
}

impl Dir {
    /// All four directions.
    pub const ALL: [Dir; 4] = [Dir::Left, Dir::Right, Dir::Down, Dir::Up];

    /// The opposite direction.
    pub fn opposite(self) -> Dir {
        match self {
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
            Dir::Down => Dir::Up,
            Dir::Up => Dir::Down,
        }
    }

    /// Rotates a point so that this direction becomes +x.
    fn map(self, p: IP) -> IP {
        match self {
            Dir::Right => p,
            Dir::Left => IP::new(-p.x, -p.y),
            Dir::Up => IP::new(p.y, -p.x),
            Dir::Down => IP::new(-p.y, p.x),
        }
    }

    /// `p` moved by `t` in this direction.
    pub fn step(self, p: IP, t: Um) -> IP {
        match self {
            Dir::Right => p.offset(t, 0),
            Dir::Left => p.offset(-t, 0),
            Dir::Up => p.offset(0, t),
            Dir::Down => p.offset(0, -t),
        }
    }

    /// `r` swept by `t` in this direction.
    fn sweep(self, mut r: IRect, t: Um) -> IRect {
        debug_assert!(t >= 0 && !r.is_empty());
        match self {
            Dir::Right => r.max.x += t,
            Dir::Left => r.min.x -= t,
            Dir::Up => r.max.y += t,
            Dir::Down => r.min.y -= t,
        }
        r
    }
}

/// Spacing and margins (µm), as in `NestConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Margins {
    /// Minimum distance between parts.
    pub spacing: Um,
    /// Minimum distance between a part and the sheet edge.
    pub edge_margin: Um,
    /// Minimum distance between a part and a forbidden zone.
    pub zone_margin: Um,
}

impl Margins {
    /// Half the spacing, rounded down (shapes are grown by half the spacing rounded up).
    fn half(&self) -> Um {
        self.spacing.max(0) / 2
    }
}

/// Intersection of two rectangles (may be empty).
fn meet(a: IRect, b: IRect) -> IRect {
    IRect::new(
        IP::new(a.min.x.max(b.min.x), a.min.y.max(b.min.y)),
        IP::new(a.max.x.min(b.max.x), a.max.y.min(b.max.y)),
    )
}

/// `a` lies in the open interior of `b`.
fn strictly_inside(a: &IRect, b: &IRect) -> bool {
    a.min.x > b.min.x && a.min.y > b.min.y && a.max.x < b.max.x && a.max.y < b.max.y
}

fn sub(a: IP, b: IP) -> IP {
    IP::new(a.x - b.x, a.y - b.y)
}

/// A ring with its edge buckets, placed at an offset.
#[derive(Clone, Copy)]
struct Ring<'a> {
    poly: &'a IPoly,
    grid: &'a EdgeGrid,
    at: IP,
}

impl Ring<'_> {
    fn bbox(&self) -> IRect {
        self.grid.bbox().offset(self.at.x, self.at.y)
    }
    fn first(&self) -> IP {
        let p = self.poly.pts[0];
        p.offset(self.at.x, self.at.y)
    }
    fn locate(&self, p: IP) -> Location {
        self.poly.locate(sub(p, self.at))
    }
}

/// Any edge of `a` touches any edge of `b` (closed segments).
fn rings_touch(a: Ring, b: Ring) -> bool {
    let (a, b) = if a.poly.pts.len() <= b.poly.pts.len() {
        (a, b)
    } else {
        (b, a)
    };
    let d = sub(a.at, b.at); // a's coordinates → b's coordinates
    let overlap = meet(a.grid.bbox().offset(d.x, d.y), b.grid.bbox());
    if overlap.is_empty() {
        return false;
    }
    let zero = IP::new(0, 0);
    for i in 0..a.poly.pts.len() {
        let (p, q) = edge(a.poly, i, d);
        let r = IRect::of(&[p, q]);
        if !r.intersects(&overlap) {
            continue;
        }
        if b.grid.any(&r, |j| {
            let (c, e) = edge(b.poly, j, zero);
            segments_intersect(p, q, c, e)
        }) {
            return true;
        }
    }
    false
}

/// Two simple polygons (closed sets) intersect.
fn polys_meet(a: Ring, b: Ring) -> bool {
    if !a.bbox().intersects(&b.bbox()) {
        return false;
    }
    if rings_touch(a, b) {
        return true;
    }
    // no boundary contact: one inside the other, or apart
    (b.bbox().contains_rect(&a.bbox()) && b.locate(a.first()) != Location::Outside)
        || (a.bbox().contains_rect(&b.bbox()) && a.locate(b.first()) != Location::Outside)
}

/// Every point of `o` (at `d_o`) lies strictly outside one edge line of the convex CCW polygon `h` (at
/// `d_h`). Both are convex hulls (CCW, no collinear points).
fn edge_separates(h: &IPoly, d_h: IP, o: &IPoly, d_o: IP) -> bool {
    let d = sub(d_o, d_h);
    let n = h.pts.len();
    let m = o.pts.len();
    // `side(i, j)` ≥ 0: vertex j of `o` is on the inner side of edge i of `h` (or on its line)
    let side = |i: usize, j: usize| {
        let (p, q) = (h.pts[i], h.pts[(i + 1) % n]);
        orient(p, q, o.pts[j].offset(d.x, d.y))
    };
    if m <= SCAN_VERTICES {
        return (0..n).any(|i| (0..m).all(|j| side(i, j) < 0));
    }
    // Large hulls: climb to the vertex farthest toward the inner side, starting from the previous
    // edge's one (on a convex polygon a local maximum is the maximum, so this is exact).
    let mut j = 0;
    (0..n).any(|i| {
        let mut best = side(i, j);
        let mut steps = 0;
        // counter-clockwise, ties included to cross a flat bottom
        while best < 0 && steps < m {
            let next = if j + 1 == m { 0 } else { j + 1 };
            let v = side(i, next);
            if v < best {
                break;
            }
            (j, best) = (next, v);
            steps += 1;
        }
        // clockwise, when the maximum is behind
        while best < 0 && steps < 2 * m {
            let prev = if j == 0 { m - 1 } else { j - 1 };
            let v = side(i, prev);
            if v <= best {
                break;
            }
            (j, best) = (prev, v);
            steps += 1;
        }
        best < 0
    })
}

/// Convex hulls are strictly separated (exact separating-axis test on hull edges).
fn hulls_apart(a: &IPoly, da: IP, b: &IPoly, db: IP) -> bool {
    a.pts.len() >= 3
        && b.pts.len() >= 3
        && (edge_separates(a, da, b, db) || edge_separates(b, db, a, da))
}

/// Exact closed-set collision of two shapes at offsets.
pub fn shapes_collide(s: &CollisionShape, sa: IP, t: &CollisionShape, ta: IP) -> bool {
    let sb = s.bbox.offset(sa.x, sa.y);
    let tb = t.bbox.offset(ta.x, ta.y);
    if !sb.intersects(&tb) {
        return false;
    }
    for p in s.poles.iter().take(POLE_PAIRS) {
        for q in t.poles.iter().take(POLE_PAIRS) {
            let dx = (p.c.x + sa.x - q.c.x - ta.x) as i128;
            let dy = (p.c.y + sa.y - q.c.y - ta.y) as i128;
            let rr = (p.r + q.r) as i128;
            if dx * dx + dy * dy <= rr * rr {
                return true;
            }
        }
    }
    if hulls_apart(&s.hull, sa, &t.hull, ta) {
        return false;
    }
    if s.convex && t.convex {
        return true;
    }
    for (pa, ga) in s.polys.iter().zip(&s.grids) {
        let a = Ring {
            poly: pa,
            grid: ga,
            at: sa,
        };
        if !a.bbox().intersects(&tb) {
            continue;
        }
        for (pb, gb) in t.polys.iter().zip(&t.grids) {
            let b = Ring {
                poly: pb,
                grid: gb,
                at: ta,
            };
            if polys_meet(a, b) {
                return true;
            }
        }
    }
    false
}

/// A polygon with holes and edge buckets for every ring (outer first).
#[derive(Clone, Debug)]
struct Body {
    shape: IPolyHoles,
    grids: Vec<EdgeGrid>,
    bbox: IRect,
    /// Axis-aligned rectangle without holes.
    rect: bool,
}

impl Body {
    fn new(shape: IPolyHoles) -> Body {
        let mut grids = vec![EdgeGrid::new(&shape.outer)];
        grids.extend(shape.holes.iter().map(EdgeGrid::new));
        let bbox = shape.outer.bbox();
        let rect = shape.holes.is_empty()
            && shape.outer.pts.len() == 4
            && shape.outer.area2().abs() == 2 * bbox.width() as i128 * bbox.height() as i128;
        Body {
            shape,
            grids,
            bbox,
            rect,
        }
    }
    fn rings(&self) -> impl Iterator<Item = Ring<'_>> {
        std::iter::once(&self.shape.outer)
            .chain(&self.shape.holes)
            .zip(&self.grids)
            .map(|(poly, grid)| Ring {
                poly,
                grid,
                at: IP::new(0, 0),
            })
    }

    /// The polygon `a` lies in the open interior of this body.
    fn holds(&self, a: Ring) -> bool {
        let ab = a.bbox();
        if !strictly_inside(&ab, &self.bbox) {
            return false;
        }
        if self.rect {
            return true;
        }
        if self
            .rings()
            .any(|r| r.bbox().intersects(&ab) && rings_touch(a, r))
        {
            return false;
        }
        let p = a.first();
        if self.shape.outer.locate(p) != Location::Inside {
            return false;
        }
        self.rings().skip(1).all(|h| {
            !(h.bbox().intersects(&ab)
                && (h.locate(p) != Location::Outside
                    || (ab.contains_rect(&h.bbox()) && a.locate(h.first()) != Location::Outside)))
        })
    }

    /// The polygon `a` meets this body (closed sets).
    fn meets(&self, a: Ring) -> bool {
        let ab = a.bbox();
        if !ab.intersects(&self.bbox) {
            return false;
        }
        if self
            .rings()
            .any(|r| r.bbox().intersects(&ab) && rings_touch(a, r))
        {
            return true;
        }
        self.shape.locate(a.first()) != Location::Outside
            || (ab.contains_rect(&self.bbox)
                && a.locate(self.shape.outer.pts[0]) != Location::Outside)
    }
}

/// The free area of a sheet: the outline shrunk by `edge_margin − spacing/2` minus the forbidden zones grown
/// by `zone_margin − spacing/2` (PLAN §8.2).
#[derive(Clone, Debug)]
pub struct Container {
    regions: Vec<Body>,
    zones: Vec<Body>,
    bbox: IRect,
}

impl Container {
    /// Builds the container of a sheet outline (holes allowed) with forbidden zones.
    pub fn new(
        outline: &IPolyHoles,
        forbidden: &[IPolyHoles],
        m: Margins,
    ) -> Result<Container, GeomError> {
        let shrink = m.edge_margin - m.half();
        let regions = ops::offset(std::slice::from_ref(outline), -shrink)?;
        let grow = m.zone_margin - m.half();
        let zones = if forbidden.is_empty() {
            Vec::new()
        } else {
            ops::offset(forbidden, grow)?
        };
        let regions: Vec<Body> = regions.into_iter().map(Body::new).collect();
        let bbox = regions.iter().fold(IRect::EMPTY, |b, r| b.union(r.bbox));
        Ok(Container {
            regions,
            zones: zones.into_iter().map(Body::new).collect(),
            bbox,
        })
    }

    /// Bounding box of the free area.
    pub fn bbox(&self) -> IRect {
        self.bbox
    }

    /// No free area at all.
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// The free area restricted to a rectangle (closed), e.g. the first `L` µm along the fill axis for
    /// last-sheet compaction.
    pub fn restricted(&self, keep: IRect) -> Result<Container, GeomError> {
        let rect = IPolyHoles {
            outer: IPoly::new(vec![
                keep.min,
                IP::new(keep.max.x, keep.min.y),
                keep.max,
                IP::new(keep.min.x, keep.max.y),
            ]),
            holes: Vec::new(),
        };
        let shapes: Vec<IPolyHoles> = self.regions.iter().map(|b| b.shape.clone()).collect();
        let cut = ops::intersection(&shapes, std::slice::from_ref(&rect))?;
        let regions: Vec<Body> = cut.into_iter().map(Body::new).collect();
        let bbox = regions.iter().fold(IRect::EMPTY, |b, r| b.union(r.bbox));
        Ok(Container {
            regions,
            zones: self.zones.clone(),
            bbox,
        })
    }

    /// The free-area pieces (for drawing and tests).
    pub fn regions(&self) -> impl Iterator<Item = &IPolyHoles> {
        self.regions.iter().map(|b| &b.shape)
    }

    /// The grown forbidden zones.
    pub fn zones(&self) -> impl Iterator<Item = &IPolyHoles> {
        self.zones.iter().map(|b| &b.shape)
    }

    /// The single rectangle, when the free area is one axis-aligned rectangle without zones.
    pub fn rect(&self) -> Option<IRect> {
        (self.regions.len() == 1 && self.regions[0].rect && self.zones.is_empty())
            .then(|| self.regions[0].bbox)
    }

    /// The shape at `at` lies inside the free area, away from every zone.
    pub fn holds(&self, s: &CollisionShape, at: IP) -> bool {
        let sb = s.bbox.offset(at.x, at.y);
        if !strictly_inside(&sb, &self.bbox) {
            return false;
        }
        let one_rect = self.regions.len() == 1 && self.regions[0].rect;
        for (poly, grid) in s.polys.iter().zip(&s.grids) {
            let a = Ring { poly, grid, at };
            if !one_rect && !self.regions.iter().any(|r| r.holds(a)) {
                return false;
            }
            if self.zones.iter().any(|z| z.meets(a)) {
                return false;
            }
        }
        true
    }
}

/// Largest `t ≥ 0` such that the point `v` moved by `t` along +x does not touch the segment `[p, q]`, when
/// it would touch it further on (`None` when it never does).
fn ray_hit(v: IP, p: IP, q: IP) -> Option<Um> {
    if v.y < p.y.min(q.y) || v.y > p.y.max(q.y) {
        return None;
    }
    if p.y == q.y {
        if p.x.max(q.x) < v.x {
            return None;
        }
        return Some(((p.x.min(q.x) - v.x).max(0) - 1).max(0));
    }
    // contact at s = num / den
    let den = (q.y - p.y) as i128;
    let num = (p.x - v.x) as i128 * den + (v.y - p.y) as i128 * (q.x - p.x) as i128;
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    if num < 0 {
        return None;
    }
    let t = (num + den - 1) / den - 1;
    Some(t.max(0) as Um)
}

/// Largest free travel (≤ `limit`) of ring `a` moving in `dir` before it touches the fixed ring `b`.
fn sweep_rings(a: Ring, b: Ring, dir: Dir, limit: Um) -> Um {
    let mut best = limit;
    let bb = b.bbox();
    if !dir.sweep(a.bbox(), best).intersects(&bb) {
        return best;
    }
    // vertices of a against edges of b
    for &v in &a.poly.pts {
        let w = v.offset(a.at.x, a.at.y);
        let ray = dir.sweep(IRect::new(w, w), best);
        if !ray.intersects(&bb) {
            continue;
        }
        let mw = dir.map(w);
        b.grid.any(&ray.offset(-b.at.x, -b.at.y), |j| {
            let (c, e) = edge(b.poly, j, b.at);
            if let Some(t) = ray_hit(mw, dir.map(c), dir.map(e)) {
                best = best.min(t);
            }
            false
        });
    }
    // vertices of b against edges of a (b moves the other way relative to a)
    let back = dir.opposite();
    let ab = a.bbox();
    for &v in &b.poly.pts {
        let w = v.offset(b.at.x, b.at.y);
        let ray = back.sweep(IRect::new(w, w), best);
        if !ray.intersects(&ab) {
            continue;
        }
        let mw = back.map(w);
        a.grid.any(&ray.offset(-a.at.x, -a.at.y), |j| {
            let (c, e) = edge(a.poly, j, a.at);
            if let Some(t) = ray_hit(mw, back.map(c), back.map(e)) {
                best = best.min(t);
            }
            false
        });
    }
    best
}

/// One placed shape.
#[derive(Clone, Debug)]
struct Entry {
    key: PlacementKey,
    shape: Arc<CollisionShape>,
    at: IP,
    bbox: IRect,
    cells: (usize, usize, usize, usize),
}

/// Incremental collision index for one sheet (PLAN §6.5): the container plus a uniform grid over the
/// bounding boxes of placed shapes. Shapes are placed by translation; the rotation and mirror are part of
/// the [`CollisionShape`]. All shapes must be built for the index's spacing.
#[derive(Clone, Debug)]
pub struct LayoutIndex {
    container: Container,
    margins: Margins,
    origin: IP,
    cell: Um,
    nx: usize,
    ny: usize,
    cells: Vec<Vec<u32>>,
    slots: Vec<Option<Entry>>,
    free: Vec<u32>,
    keys: HashMap<PlacementKey, u32>,
}

impl LayoutIndex {
    /// An empty index for a sheet. `cell` is the grid cell size (µm); `None` picks 1/32 of the sheet's longer
    /// side (the placer passes about the median part size).
    pub fn new(
        outline: &IPolyHoles,
        forbidden: &[IPolyHoles],
        margins: Margins,
        cell: Option<Um>,
    ) -> Result<LayoutIndex, GeomError> {
        let container = Container::new(outline, forbidden, margins)?;
        Ok(LayoutIndex::with_container(container, margins, cell))
    }

    /// An empty index over a prepared container.
    pub fn with_container(container: Container, margins: Margins, cell: Option<Um>) -> LayoutIndex {
        let bb = if container.bbox.is_empty() {
            IRect::new(IP::new(0, 0), IP::new(1, 1))
        } else {
            container.bbox
        };
        let side = bb.width().max(bb.height()).max(1);
        let cell = cell.unwrap_or(side / 32).max(1_000).max(side / 1024);
        let nx = (bb.width() / cell + 1) as usize;
        let ny = (bb.height() / cell + 1) as usize;
        LayoutIndex {
            container,
            margins,
            origin: bb.min,
            cell,
            nx,
            ny,
            cells: vec![Vec::new(); nx * ny],
            slots: Vec::new(),
            free: Vec::new(),
            keys: HashMap::new(),
        }
    }

    /// The container.
    pub fn container(&self) -> &Container {
        &self.container
    }

    /// Spacing and margins.
    pub fn margins(&self) -> Margins {
        self.margins
    }

    /// Number of placed shapes.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// No placed shapes.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The shape and offset of a placement.
    pub fn get(&self, key: PlacementKey) -> Option<(&Arc<CollisionShape>, IP)> {
        let slot = *self.keys.get(&key)?;
        self.slots[slot as usize].as_ref().map(|e| (&e.shape, e.at))
    }

    /// Placed keys in insertion-slot order.
    pub fn keys(&self) -> impl Iterator<Item = PlacementKey> + '_ {
        self.slots.iter().flatten().map(|e| e.key)
    }

    fn cell_range(&self, r: &IRect) -> (usize, usize, usize, usize) {
        let ix = |x: Um| (((x - self.origin.x).max(0) / self.cell) as usize).min(self.nx - 1);
        let iy = |y: Um| (((y - self.origin.y).max(0) / self.cell) as usize).min(self.ny - 1);
        (ix(r.min.x), iy(r.min.y), ix(r.max.x), iy(r.max.y))
    }

    /// Adds a placement (replacing one with the same key). No collision check: locked parts may overlap.
    pub fn insert(&mut self, key: PlacementKey, shape: Arc<CollisionShape>, at: IP) {
        debug_assert_eq!(
            shape.spacing, self.margins.spacing,
            "shape built for another spacing"
        );
        self.remove(key);
        let bbox = shape.bbox.offset(at.x, at.y);
        let cells = self.cell_range(&bbox);
        let slot = match self.free.pop() {
            Some(s) => s,
            None => {
                self.slots.push(None);
                (self.slots.len() - 1) as u32
            }
        };
        for cy in cells.1..=cells.3 {
            for cx in cells.0..=cells.2 {
                self.cells[cy * self.nx + cx].push(slot);
            }
        }
        self.slots[slot as usize] = Some(Entry {
            key,
            shape,
            at,
            bbox,
            cells,
        });
        self.keys.insert(key, slot);
    }

    /// Removes a placement; false when the key is unknown.
    pub fn remove(&mut self, key: PlacementKey) -> bool {
        let Some(slot) = self.keys.remove(&key) else {
            return false;
        };
        if let Some(e) = self.slots[slot as usize].take() {
            let (x0, y0, x1, y1) = e.cells;
            for cy in y0..=y1 {
                for cx in x0..=x1 {
                    self.cells[cy * self.nx + cx].retain(|&s| s != slot);
                }
            }
        }
        self.free.push(slot);
        true
    }

    /// Calls `f` once for every placed entry whose bbox meets `r` (closed), skipping `ignore`, until `f`
    /// returns true.
    fn any_near(
        &self,
        r: &IRect,
        ignore: &[PlacementKey],
        mut f: impl FnMut(&Entry) -> bool,
    ) -> bool {
        let (x0, y0, x1, y1) = self.cell_range(r);
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &slot in &self.cells[cy * self.nx + cx] {
                    let Some(e) = &self.slots[slot as usize] else {
                        continue;
                    };
                    // visit each entry once: in the first cell shared by both ranges
                    if cx != x0.max(e.cells.0) || cy != y0.max(e.cells.1) {
                        continue;
                    }
                    if !e.bbox.intersects(r) || ignore.contains(&e.key) {
                        continue;
                    }
                    if f(e) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The shape at `at` leaves the container, touches a zone, or touches a placed shape (except `ignore`).
    pub fn collides(&self, shape: &CollisionShape, at: IP, ignore: &[PlacementKey]) -> bool {
        if !self.container.holds(shape, at) {
            return true;
        }
        let bb = shape.bbox.offset(at.x, at.y);
        self.any_near(&bb, ignore, |e| shapes_collide(shape, at, &e.shape, e.at))
    }

    /// The shape at `at` touches a placed shape (container and zones not checked).
    pub fn overlaps_placed(&self, shape: &CollisionShape, at: IP, ignore: &[PlacementKey]) -> bool {
        let bb = shape.bbox.offset(at.x, at.y);
        self.any_near(&bb, ignore, |e| shapes_collide(shape, at, &e.shape, e.at))
    }

    /// Slides a free shape in `dir` until the next move of 1 µm would touch something; returns the last
    /// free offset (exact: the slide never jumps over a gap or a thin part). A shape that collides at `at`
    /// is returned unchanged.
    pub fn push_to_contact(
        &self,
        shape: &CollisionShape,
        at: IP,
        dir: Dir,
        ignore: &[PlacementKey],
    ) -> IP {
        if self.collides(shape, at, ignore) {
            return at;
        }
        let room = self.room(shape, at, dir);
        if room == 0 {
            return at;
        }
        let mut best = room;
        let n = shape.polys.len();
        let moving = |i: usize| Ring {
            poly: &shape.polys[i],
            grid: &shape.grids[i],
            at,
        };
        // container rings (unless the free area is one rectangle) and zones
        let one_rect = self.container.regions.len() == 1 && self.container.regions[0].rect;
        let statics = self
            .container
            .regions
            .iter()
            .filter(|_| !one_rect)
            .chain(&self.container.zones);
        for body in statics {
            for r in body.rings() {
                for i in 0..n {
                    best = sweep_rings(moving(i), r, dir, best);
                }
            }
        }
        // placed shapes in the swept box, nearest first: stop once a box is farther than the best slide
        let sb = shape.bbox.offset(at.x, at.y);
        let mut near: Vec<(Um, u32)> = Vec::new();
        self.any_near(&dir.sweep(sb, best), ignore, |e| {
            let gap = match dir {
                Dir::Right => e.bbox.min.x - sb.max.x,
                Dir::Left => sb.min.x - e.bbox.max.x,
                Dir::Up => e.bbox.min.y - sb.max.y,
                Dir::Down => sb.min.y - e.bbox.max.y,
            };
            if let Some(&slot) = self.keys.get(&e.key) {
                near.push((gap.max(0), slot));
            }
            false
        });
        near.sort_unstable();
        for (gap, slot) in near {
            if gap > best {
                break;
            }
            let Some(e) = &self.slots[slot as usize] else {
                continue;
            };
            for i in 0..n {
                for (poly, grid) in e.shape.polys.iter().zip(&e.shape.grids) {
                    let fixed = Ring {
                        poly,
                        grid,
                        at: e.at,
                    };
                    best = sweep_rings(moving(i), fixed, dir, best);
                }
            }
            if best == 0 {
                break;
            }
        }
        dir.step(at, best)
    }

    /// Room to the bounding box of the free area in `dir` (strict), an upper bound of any slide.
    fn room(&self, shape: &CollisionShape, at: IP, dir: Dir) -> Um {
        let sb = shape.bbox.offset(at.x, at.y);
        let cb = self.container.bbox;
        let r = match dir {
            Dir::Right => cb.max.x - sb.max.x,
            Dir::Left => sb.min.x - cb.min.x,
            Dir::Up => cb.max.y - sb.max.y,
            Dir::Down => sb.min.y - cb.min.y,
        };
        (r - 1).max(0)
    }

    /// The free offset nearest to `near` (within `radius`, on a grid of `step`), trying `shapes` (one per
    /// allowed angle) in order at each position. Returns the shape index and the offset.
    pub fn nearest_free(
        &self,
        shapes: &[Arc<CollisionShape>],
        near: IP,
        radius: Um,
        step: Um,
        ignore: &[PlacementKey],
    ) -> Option<(usize, IP)> {
        let step = step.max(1);
        let k = (radius.max(0) / step).min(512);
        let r2 = radius as i128 * radius as i128;
        let mut cands: Vec<(i128, Um, Um)> = Vec::new();
        for dy in -k..=k {
            for dx in -k..=k {
                let (x, y) = (dx * step, dy * step);
                let d2 = x as i128 * x as i128 + y as i128 * y as i128;
                if d2 <= r2 {
                    cands.push((d2, y, x));
                }
            }
        }
        cands.sort_unstable();
        for (_, y, x) in cands {
            let p = near.offset(x, y);
            for (i, s) in shapes.iter().enumerate() {
                if !self.collides(s, p, ignore) {
                    return Some((i, p));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::PartShapes;
    use nest_geom::{Contour, Island, P2, PartGeometry};

    fn rect_part(w: f64, h: f64) -> PartShapes {
        PartShapes::new(
            1,
            PartGeometry {
                islands: vec![Island {
                    outer: Contour::polygon(&[
                        P2::new(-w / 2.0, -h / 2.0),
                        P2::new(w / 2.0, -h / 2.0),
                        P2::new(w / 2.0, h / 2.0),
                        P2::new(-w / 2.0, h / 2.0),
                    ]),
                    holes: Vec::new(),
                }],
                ..PartGeometry::default()
            },
        )
    }

    fn sheet(w: Um, h: Um) -> IPolyHoles {
        IPolyHoles {
            outer: IPoly::new(vec![
                IP::new(0, 0),
                IP::new(w, 0),
                IP::new(w, h),
                IP::new(0, h),
            ]),
            holes: Vec::new(),
        }
    }

    fn shape(p: &PartShapes, angle: i32, spacing: Um) -> Arc<CollisionShape> {
        Arc::new(
            p.build_shape(angle, false, spacing)
                .unwrap_or_else(|e| panic!("{e:?}")),
        )
    }

    #[test]
    fn hull_separation_matches_the_plain_scan() {
        let mut rng = crate::optimize::Rng::new(9);
        let mut hull = |spread: usize| {
            let n = 3 + rng.below(60);
            // points on a ring (many hull vertices) or anywhere in a box
            let ring = rng.below(2) == 0;
            let pts: Vec<IP> = (0..n)
                .map(|_| {
                    if ring {
                        let a = rng.unit() * std::f64::consts::TAU;
                        let r = spread as f64 / 2.0;
                        IP::new((r * a.cos()).round() as Um, (r * a.sin()).round() as Um)
                    } else {
                        IP::new(rng.below(spread) as Um, rng.below(spread) as Um)
                    }
                })
                .collect();
            nest_geom::surrogate::convex_hull(pts)
        };
        let mut separated = 0;
        for k in 0..20_000 {
            // small spreads give many collinear and touching cases
            let spread = [12, 200, 100_000][k % 3];
            let (a, b) = (hull(spread), hull(spread));
            if a.pts.len() < 3 || b.pts.len() < 3 {
                continue;
            }
            let shift = (spread as Um) * (k as Um % 5 - 2) / 2;
            let (da, db) = (IP::new(0, 0), IP::new(shift, shift / 3));
            let plain = (0..a.pts.len()).any(|i| {
                let (p, q) = (a.pts[i], a.pts[(i + 1) % a.pts.len()]);
                b.pts.iter().all(|v| orient(p, q, v.offset(db.x, db.y)) < 0)
            });
            assert_eq!(
                edge_separates(&a, da, &b, db),
                plain,
                "case {k}: {a:?} {b:?}"
            );
            separated += usize::from(plain);
        }
        assert!(separated > 1_000, "{separated}");
    }

    #[test]
    fn ray_hits() {
        let o = IP::new(0, 0);
        // vertical edge at x = 10
        assert_eq!(ray_hit(o, IP::new(10, -5), IP::new(10, 5)), Some(9));
        // behind
        assert_eq!(ray_hit(o, IP::new(-10, -5), IP::new(-10, 5)), None);
        // slanted edge: contact at x = 2.5 → last free t = 2
        assert_eq!(ray_hit(o, IP::new(0, -5), IP::new(5, 5)), Some(2));
        // collinear horizontal edge ahead
        assert_eq!(ray_hit(o, IP::new(7, 0), IP::new(20, 0)), Some(6));
        // passes above
        assert_eq!(ray_hit(o, IP::new(5, 1), IP::new(6, 9)), None);
    }

    #[test]
    fn container_margins() {
        let m = Margins {
            spacing: 4_000,
            edge_margin: 10_000,
            zone_margin: 5_000,
        };
        let c =
            Container::new(&sheet(1_000_000, 500_000), &[], m).unwrap_or_else(|e| panic!("{e:?}"));
        // shrunk by 10 − 2 = 8 mm
        assert_eq!(
            c.rect(),
            Some(IRect::new(IP::new(8_000, 8_000), IP::new(992_000, 492_000)))
        );
        // margin smaller than half the spacing grows the sheet
        let m2 = Margins {
            spacing: 10_000,
            edge_margin: 0,
            zone_margin: 0,
        };
        let c2 =
            Container::new(&sheet(1_000_000, 500_000), &[], m2).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(c2.bbox().min.x <= -5_000 + 1 && c2.bbox().min.x >= -5_000 - 1);
    }

    #[test]
    fn touching_counts_as_collision() {
        let part = rect_part(100.0, 50.0);
        let m = Margins::default();
        let s = shape(&part, 0, 0);
        let mut idx = LayoutIndex::new(&sheet(1_000_000, 1_000_000), &[], m, None)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let w = s.bbox.width();
        let at = IP::new(200_000, 200_000);
        assert!(!idx.collides(&s, at, &[]));
        idx.insert(1, s.clone(), at);
        assert!(idx.collides(&s, at, &[]));
        assert!(!idx.collides(&s, at, &[1]));
        // exactly touching on the right: collision; one µm further: free
        assert!(idx.collides(&s, at.offset(w, 0), &[]));
        assert!(!idx.collides(&s, at.offset(w + 1, 0), &[]));
        // push from far right toward the placed one stops at 1 µm gap
        let p = idx.push_to_contact(&s, at.offset(500_000, 0), Dir::Left, &[]);
        assert_eq!(p, at.offset(w + 1, 0));
        // remove frees the spot
        assert!(idx.remove(1));
        assert!(!idx.remove(1));
        assert!(!idx.collides(&s, at, &[]));
        assert!(idx.is_empty());
    }

    #[test]
    fn push_never_jumps_over_a_thin_part() {
        let thin = rect_part(1.0, 400.0);
        let block = rect_part(50.0, 50.0);
        let m = Margins {
            spacing: 2_000,
            edge_margin: 0,
            zone_margin: 0,
        };
        let mut idx = LayoutIndex::new(&sheet(1_000_000, 1_000_000), &[], m, None)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let t = shape(&thin, 0, 2_000);
        idx.insert(7, t.clone(), IP::new(300_000, 500_000));
        let b = shape(&block, 0, 2_000);
        let start = IP::new(800_000, 500_000);
        let p = idx.push_to_contact(&b, start, Dir::Left, &[]);
        // stops right of the thin part
        assert_eq!(p.x, 300_000 + t.bbox.max.x - b.bbox.min.x + 1);
        assert!(!idx.collides(&b, p, &[]));
        assert!(idx.collides(&b, p.offset(-1, 0), &[]));
        // push down to the container edge
        let q = idx.push_to_contact(&b, p, Dir::Down, &[]);
        assert!(!idx.collides(&b, q, &[]));
        assert!(idx.collides(&b, q.offset(0, -1), &[]));
    }

    #[test]
    fn zones_and_sheet_holes_are_obstacles() {
        let part = rect_part(20.0, 20.0);
        let m = Margins {
            spacing: 0,
            edge_margin: 0,
            zone_margin: 0,
        };
        let mut outline = sheet(200_000, 100_000);
        // a hole in the sheet (CW) at x 20..40 mm
        outline.holes.push(IPoly::new(vec![
            IP::new(20_000, 20_000),
            IP::new(20_000, 80_000),
            IP::new(40_000, 80_000),
            IP::new(40_000, 20_000),
        ]));
        let zone = sheet(30_000, 30_000);
        let zone = IPolyHoles {
            outer: zone.outer.translated(120_000, 40_000),
            holes: Vec::new(),
        };
        let idx = LayoutIndex::new(&outline, &[zone], m, None).unwrap_or_else(|e| panic!("{e:?}"));
        let s = shape(&part, 0, 0);
        assert!(idx.container().rect().is_none());
        assert!(!idx.collides(&s, IP::new(60_000, 50_000), &[]));
        assert!(idx.collides(&s, IP::new(30_000, 50_000), &[])); // in the sheet hole
        assert!(idx.collides(&s, IP::new(135_000, 55_000), &[])); // in the zone
        assert!(idx.collides(&s, IP::new(5_000, 50_000), &[])); // over the sheet edge
        // pushing left from x = 100 mm stops at the hole's right edge
        let p = idx.push_to_contact(&s, IP::new(100_000, 50_000), Dir::Left, &[]);
        assert!(!idx.collides(&s, p, &[]));
        assert!(idx.collides(&s, p.offset(-1, 0), &[]));
        assert!(p.x + s.bbox.min.x > 40_000);
        // pushing right stops before the zone
        let q = idx.push_to_contact(&s, IP::new(60_000, 55_000), Dir::Right, &[]);
        assert!(q.x + s.bbox.max.x < 120_000);
        assert!(idx.collides(&s, q.offset(1, 0), &[]));
    }

    #[test]
    fn nearest_free_finds_the_closest_gap() {
        let part = rect_part(50.0, 50.0);
        let m = Margins::default();
        let mut idx = LayoutIndex::new(&sheet(1_000_000, 1_000_000), &[], m, None)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let s = shape(&part, 0, 0);
        idx.insert(1, s.clone(), IP::new(500_000, 500_000));
        let found = idx.nearest_free(
            std::slice::from_ref(&s),
            IP::new(500_000, 500_000),
            200_000,
            1_000,
            &[],
        );
        let Some((0, p)) = found else {
            panic!("nothing found")
        };
        assert!(!idx.collides(&s, p, &[]));
        let d = (p.x - 500_000).abs().max((p.y - 500_000).abs());
        assert!((50_000..=51_000).contains(&d), "{p:?}");
    }
}
