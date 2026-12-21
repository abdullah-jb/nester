//! Engine geometry: integer micrometres and exact predicates (PLAN G3, G10).

use crate::UM_PER_MM;

/// Length in micrometres.
pub type Um = i64;
/// Angle in millidegrees, normalized to `[0, 360000)`.
pub type MilliDeg = i32;

/// Integer point (µm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct IP {
    /// x in µm.
    pub x: Um,
    /// y in µm.
    pub y: Um,
}

impl IP {
    /// New point.
    pub const fn new(x: Um, y: Um) -> Self {
        IP { x, y }
    }
    /// Rounds a millimetre position to µm (error ≤ 0.5 µm per axis).
    pub fn from_mm(x: f64, y: f64) -> Self {
        IP {
            x: (x * UM_PER_MM).round() as Um,
            y: (y * UM_PER_MM).round() as Um,
        }
    }
    /// Position in mm.
    pub fn to_mm(self) -> (f64, f64) {
        (self.x as f64 / UM_PER_MM, self.y as f64 / UM_PER_MM)
    }
    /// Translated copy.
    pub fn offset(self, dx: Um, dy: Um) -> Self {
        IP {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

/// Twice the signed area of triangle (o, a, b): > 0 when CCW. Exact (`i128`).
pub fn orient(o: IP, a: IP, b: IP) -> i128 {
    (a.x - o.x) as i128 * (b.y - o.y) as i128 - (a.y - o.y) as i128 * (b.x - o.x) as i128
}

/// True when `p` lies on the closed segment `[a, b]` (assuming collinearity was checked or is checked here).
pub fn on_segment(a: IP, b: IP, p: IP) -> bool {
    orient(a, b, p) == 0
        && p.x >= a.x.min(b.x)
        && p.x <= a.x.max(b.x)
        && p.y >= a.y.min(b.y)
        && p.y <= a.y.max(b.y)
}

/// Closed segments `[a, b]` and `[c, d]` intersect (touching counts). Exact.
pub fn segments_intersect(a: IP, b: IP, c: IP, d: IP) -> bool {
    if a.x.max(b.x) < c.x.min(d.x)
        || c.x.max(d.x) < a.x.min(b.x)
        || a.y.max(b.y) < c.y.min(d.y)
        || c.y.max(d.y) < a.y.min(b.y)
    {
        return false;
    }
    let (d1, d2, d3, d4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    if ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0)) {
        return true;
    }
    on_segment(a, b, c) || on_segment(a, b, d) || on_segment(c, d, a) || on_segment(c, d, b)
}

/// Segments cross properly (interiors cross at one point, no touching). Exact.
pub fn segments_cross(a: IP, b: IP, c: IP, d: IP) -> bool {
    let (d1, d2, d3, d4) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))
}

/// Location of a point relative to a polygon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    /// Strictly inside.
    Inside,
    /// On the boundary.
    Boundary,
    /// Strictly outside.
    Outside,
}

/// Axis-aligned rectangle (µm), inclusive bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IRect {
    /// Lower-left corner.
    pub min: IP,
    /// Upper-right corner.
    pub max: IP,
}

impl IRect {
    /// Empty rectangle (min > max), the neutral element of [`IRect::union`].
    pub const EMPTY: IRect = IRect {
        min: IP::new(Um::MAX, Um::MAX),
        max: IP::new(Um::MIN, Um::MIN),
    };

    /// Rectangle from corners.
    pub fn new(min: IP, max: IP) -> Self {
        IRect { min, max }
    }
    /// Bounding box of points (EMPTY when there are none).
    pub fn of(pts: &[IP]) -> Self {
        pts.iter().fold(Self::EMPTY, |r, &p| r.include(p))
    }
    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y
    }
    /// Grows to include a point.
    pub fn include(self, p: IP) -> Self {
        IRect {
            min: IP::new(self.min.x.min(p.x), self.min.y.min(p.y)),
            max: IP::new(self.max.x.max(p.x), self.max.y.max(p.y)),
        }
    }
    /// Smallest rectangle containing both.
    pub fn union(self, o: IRect) -> Self {
        if o.is_empty() {
            return self;
        }
        self.include(o.min).include(o.max)
    }
    /// Closed rectangles overlap (touching counts).
    pub fn intersects(&self, o: &IRect) -> bool {
        self.min.x <= o.max.x
            && o.min.x <= self.max.x
            && self.min.y <= o.max.y
            && o.min.y <= self.max.y
    }
    /// `o` lies inside `self` (closed).
    pub fn contains_rect(&self, o: &IRect) -> bool {
        o.min.x >= self.min.x
            && o.min.y >= self.min.y
            && o.max.x <= self.max.x
            && o.max.y <= self.max.y
    }
    /// Width in µm.
    pub fn width(&self) -> Um {
        self.max.x - self.min.x
    }
    /// Height in µm.
    pub fn height(&self) -> Um {
        self.max.y - self.min.y
    }
    /// Grown by `d` on every side.
    pub fn grow(&self, d: Um) -> Self {
        IRect {
            min: self.min.offset(-d, -d),
            max: self.max.offset(d, d),
        }
    }
    /// Translated copy.
    pub fn offset(&self, dx: Um, dy: Um) -> Self {
        IRect {
            min: self.min.offset(dx, dy),
            max: self.max.offset(dx, dy),
        }
    }
}

/// Simple polygon (µm). Counter-clockwise for outlines, not closed explicitly.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct IPoly {
    /// Vertices.
    pub pts: Vec<IP>,
}

impl IPoly {
    /// Polygon from vertices.
    pub fn new(pts: Vec<IP>) -> Self {
        IPoly { pts }
    }
    /// Twice the signed area (exact). > 0 for CCW.
    pub fn area2(&self) -> i128 {
        let n = self.pts.len();
        (0..n)
            .map(|i| {
                let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
                a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128
            })
            .sum()
    }
    /// True when counter-clockwise (positive area).
    pub fn is_ccw(&self) -> bool {
        self.area2() > 0
    }
    /// Reverses the vertex order.
    pub fn reverse(&mut self) {
        self.pts.reverse();
    }
    /// Bounding box.
    pub fn bbox(&self) -> IRect {
        IRect::of(&self.pts)
    }
    /// Edges as (start, end) pairs.
    pub fn edges(&self) -> impl Iterator<Item = (IP, IP)> + '_ {
        let n = self.pts.len();
        (0..n).map(move |i| (self.pts[i], self.pts[(i + 1) % n]))
    }
    /// Translated copy.
    pub fn translated(&self, dx: Um, dy: Um) -> IPoly {
        IPoly {
            pts: self.pts.iter().map(|p| p.offset(dx, dy)).collect(),
        }
    }
    /// Exact location of `p` (crossing number with a half-open rule; boundary detected exactly).
    pub fn locate(&self, p: IP) -> Location {
        let mut inside = false;
        for (a, b) in self.edges() {
            if on_segment(a, b, p) {
                return Location::Boundary;
            }
            if (a.y > p.y) != (b.y > p.y) {
                // Edge crosses the horizontal line through p; is the crossing to the right of p?
                let o = orient(a, b, p);
                if (o > 0) == (b.y > a.y) {
                    inside = !inside;
                }
            }
        }
        if inside {
            Location::Inside
        } else {
            Location::Outside
        }
    }
    /// Closed containment (boundary counts).
    pub fn contains(&self, p: IP) -> bool {
        self.locate(p) != Location::Outside
    }
    /// True when any two non-adjacent edges intersect, or adjacent edges overlap (brute force, for tests and
    /// import checks of small polygons).
    pub fn is_self_intersecting(&self) -> bool {
        let n = self.pts.len();
        if n < 3 {
            return true;
        }
        for i in 0..n {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
            for j in i + 1..n {
                let (c, d) = (self.pts[j], self.pts[(j + 1) % n]);
                let adjacent = j == i + 1 || (i == 0 && j == n - 1);
                if adjacent {
                    // Adjacent edges share one vertex; they must not fold back onto each other.
                    let shared = if j == i + 1 { b } else { a };
                    let (other1, other2) = if j == i + 1 { (a, d) } else { (b, c) };
                    if orient(shared, other1, other2) == 0 {
                        let dot = (other1.x - shared.x) as i128 * (other2.x - shared.x) as i128
                            + (other1.y - shared.y) as i128 * (other2.y - shared.y) as i128;
                        if dot > 0 {
                            return true;
                        }
                    }
                    continue;
                }
                if segments_intersect(a, b, c, d) {
                    return true;
                }
            }
        }
        false
    }
}

/// Polygon with holes (µm). Outer CCW, holes CW.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct IPolyHoles {
    /// Outer boundary.
    pub outer: IPoly,
    /// Holes.
    pub holes: Vec<IPoly>,
}

impl IPolyHoles {
    /// Exact location of `p` (holes subtract; hole boundaries count as boundary).
    pub fn locate(&self, p: IP) -> Location {
        match self.outer.locate(p) {
            Location::Outside => Location::Outside,
            Location::Boundary => Location::Boundary,
            Location::Inside => {
                for h in &self.holes {
                    match h.locate(p) {
                        Location::Inside => return Location::Outside,
                        Location::Boundary => return Location::Boundary,
                        Location::Outside => {}
                    }
                }
                Location::Inside
            }
        }
    }
    /// Twice the net area (outer minus holes), exact.
    pub fn area2(&self) -> i128 {
        self.outer.area2().abs() - self.holes.iter().map(|h| h.area2().abs()).sum::<i128>()
    }
}

/// Circle (µm).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Circle {
    /// Centre.
    pub c: IP,
    /// Radius.
    pub r: Um,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sq(x: Um, y: Um, s: Um) -> IPoly {
        IPoly::new(vec![
            IP::new(x, y),
            IP::new(x + s, y),
            IP::new(x + s, y + s),
            IP::new(x, y + s),
        ])
    }

    #[test]
    fn square_locations() {
        let s = sq(0, 0, 10);
        assert_eq!(s.locate(IP::new(5, 5)), Location::Inside);
        assert_eq!(s.locate(IP::new(10, 5)), Location::Boundary);
        assert_eq!(s.locate(IP::new(0, 0)), Location::Boundary);
        assert_eq!(s.locate(IP::new(11, 5)), Location::Outside);
        assert_eq!(s.locate(IP::new(5, 10)), Location::Boundary);
        assert_eq!(s.locate(IP::new(-1, 0)), Location::Outside);
        assert!(s.is_ccw());
        assert_eq!(s.area2(), 200);
    }

    #[test]
    fn holes_subtract() {
        let p = IPolyHoles {
            outer: sq(0, 0, 100),
            holes: vec![{
                let mut h = sq(40, 40, 20);
                h.reverse();
                h
            }],
        };
        assert_eq!(p.locate(IP::new(50, 50)), Location::Outside);
        assert_eq!(p.locate(IP::new(40, 50)), Location::Boundary);
        assert_eq!(p.locate(IP::new(10, 10)), Location::Inside);
        assert_eq!(p.area2(), 2 * (10_000 - 400));
    }

    #[test]
    fn intersections() {
        let o = IP::new(0, 0);
        assert!(segments_intersect(
            o,
            IP::new(10, 10),
            IP::new(0, 10),
            IP::new(10, 0)
        ));
        assert!(segments_intersect(
            o,
            IP::new(10, 0),
            IP::new(10, 0),
            IP::new(20, 0)
        )); // touching end
        assert!(!segments_cross(
            o,
            IP::new(10, 0),
            IP::new(10, 0),
            IP::new(20, 0)
        ));
        assert!(segments_intersect(
            o,
            IP::new(10, 0),
            IP::new(5, 0),
            IP::new(20, 0)
        )); // collinear overlap
        assert!(!segments_intersect(
            o,
            IP::new(10, 0),
            IP::new(11, 0),
            IP::new(20, 0)
        ));
        // huge coordinates do not overflow (i128)
        let big = 4_000_000_000_000;
        assert!(segments_intersect(
            IP::new(-big, -big),
            IP::new(big, big),
            IP::new(-big, big),
            IP::new(big, -big)
        ));
    }

    #[test]
    fn self_intersection() {
        let bow = IPoly::new(vec![
            IP::new(0, 0),
            IP::new(10, 10),
            IP::new(10, 0),
            IP::new(0, 10),
        ]);
        assert!(bow.is_self_intersecting());
        assert!(!sq(0, 0, 5).is_self_intersecting());
    }

    proptest! {
        /// Point location agrees with a sampled-ray reference on random star polygons.
        #[test]
        fn locate_matches_reference(seed in 0u64..10_000, px in -200i64..200, py in -200i64..200) {
            let n = 3 + (seed % 17) as usize;
            let pts: Vec<IP> = (0..n).map(|i| {
                let a = std::f64::consts::TAU * i as f64 / n as f64;
                let r = 50.0 + ((seed.wrapping_mul(31).wrapping_add(i as u64 * 7919)) % 100) as f64;
                IP::new((r * a.cos()).round() as i64, (r * a.sin()).round() as i64)
            }).collect();
            let poly = IPoly::new(pts);
            let p = IP::new(px, py);
            let loc = poly.locate(p);
            // Reference: winding number in f64 (valid away from the boundary).
            let mut w = 0.0f64;
            for (a, b) in poly.edges() {
                let (ax, ay, bx, by) = ((a.x - p.x) as f64, (a.y - p.y) as f64, (b.x - p.x) as f64, (b.y - p.y) as f64);
                w += (ax * by - ay * bx).atan2(ax * bx + ay * by);
            }
            let inside_ref = w.abs() > 3.0;
            if loc != Location::Boundary {
                prop_assert_eq!(loc == Location::Inside, inside_ref);
            }
        }
    }
}
