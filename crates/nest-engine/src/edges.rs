//! Edge buckets (ADR-003): a uniform grid over one ring's bounding box that lists the edges overlapping
//! each cell, so edge–edge tests between large polygons only look at nearby edges.

use nest_geom::{IP, IPoly, IRect, Um};

/// Rings with at most this many edges use one cell (a plain scan is faster than the grid).
const SMALL_RING: usize = 16;

/// Edge buckets of one ring, in the ring's own coordinates. Edge `i` runs from vertex `i` to `i + 1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeGrid {
    bbox: IRect,
    cell: Um,
    nx: usize,
    ny: usize,
    /// CSR offsets into `edges`, `nx·ny + 1` entries.
    start: Vec<u32>,
    edges: Vec<u32>,
}

impl EdgeGrid {
    /// Builds the buckets of a ring (about √n cells along the longer side).
    pub fn new(ring: &IPoly) -> EdgeGrid {
        let n = ring.pts.len();
        let bbox = ring.bbox();
        if n <= SMALL_RING || bbox.is_empty() {
            return EdgeGrid {
                bbox,
                cell: Um::MAX,
                nx: 1,
                ny: 1,
                start: vec![0, n as u32],
                edges: (0..n as u32).collect(),
            };
        }
        let (w, h) = (bbox.width().max(1), bbox.height().max(1));
        let k = ((n as f64).sqrt().ceil() as Um).max(2);
        let cell = (w.max(h) / k).max(1);
        let nx = (w / cell + 1) as usize;
        let ny = (h / cell + 1) as usize;
        let mut g = EdgeGrid {
            bbox,
            cell,
            nx,
            ny,
            start: vec![0; nx * ny + 1],
            edges: Vec::new(),
        };
        let edge_rect = |i: usize| IRect::of(&[ring.pts[i], ring.pts[(i + 1) % n]]);
        for i in 0..n {
            if let Some((x0, y0, x1, y1)) = g.cells(&edge_rect(i)) {
                for cy in y0..=y1 {
                    for cx in x0..=x1 {
                        g.start[cy * nx + cx + 1] += 1;
                    }
                }
            }
        }
        for c in 0..nx * ny {
            g.start[c + 1] += g.start[c];
        }
        let mut cursor: Vec<u32> = g.start[..nx * ny].to_vec();
        g.edges = vec![0; g.start[nx * ny] as usize];
        for i in 0..n {
            if let Some((x0, y0, x1, y1)) = g.cells(&edge_rect(i)) {
                for cy in y0..=y1 {
                    for cx in x0..=x1 {
                        let c = cy * nx + cx;
                        g.edges[cursor[c] as usize] = i as u32;
                        cursor[c] += 1;
                    }
                }
            }
        }
        g
    }

    /// Bounding box of the ring.
    pub fn bbox(&self) -> IRect {
        self.bbox
    }

    /// Cell range covering `r`, or `None` when `r` misses the ring's bbox.
    fn cells(&self, r: &IRect) -> Option<(usize, usize, usize, usize)> {
        if !r.intersects(&self.bbox) {
            return None;
        }
        if self.nx == 1 && self.ny == 1 {
            return Some((0, 0, 0, 0));
        }
        let ix = |x: Um| (((x - self.bbox.min.x).max(0) / self.cell) as usize).min(self.nx - 1);
        let iy = |y: Um| (((y - self.bbox.min.y).max(0) / self.cell) as usize).min(self.ny - 1);
        Some((ix(r.min.x), iy(r.min.y), ix(r.max.x), iy(r.max.y)))
    }

    /// Calls `f` with the index of every edge whose cell overlaps `r` (an edge may come more than once)
    /// until `f` returns true; returns whether it did.
    pub fn any(&self, r: &IRect, mut f: impl FnMut(usize) -> bool) -> bool {
        let Some((x0, y0, x1, y1)) = self.cells(r) else {
            return false;
        };
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                let c = cy * self.nx + cx;
                for &e in &self.edges[self.start[c] as usize..self.start[c + 1] as usize] {
                    if f(e as usize) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Approximate heap size (bytes).
    pub fn bytes(&self) -> usize {
        (self.start.len() + self.edges.len()) * std::mem::size_of::<u32>()
    }
}

/// Edge `i` of a ring, translated by `d`.
#[inline]
pub fn edge(ring: &IPoly, i: usize, d: IP) -> (IP, IP) {
    let n = ring.pts.len();
    (
        ring.pts[i].offset(d.x, d.y),
        ring.pts[(i + 1) % n].offset(d.x, d.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn star(n: usize, r1: f64, r2: f64) -> IPoly {
        IPoly::new(
            (0..2 * n)
                .map(|i| {
                    let a = std::f64::consts::PI * i as f64 / n as f64;
                    let r = if i % 2 == 0 { r1 } else { r2 };
                    IP::new((r * a.cos()).round() as Um, (r * a.sin()).round() as Um)
                })
                .collect(),
        )
    }

    #[test]
    fn every_edge_is_found_through_its_own_bbox() {
        for ring in [star(5, 1000.0, 400.0), star(200, 50_000.0, 30_000.0)] {
            let g = EdgeGrid::new(&ring);
            for i in 0..ring.pts.len() {
                let (a, b) = edge(&ring, i, IP::new(0, 0));
                let r = IRect::of(&[a, b]);
                assert!(g.any(&r, |e| e == i), "edge {i}");
            }
            // a rect outside finds nothing
            let far = IRect::new(
                IP::new(1 << 25, 1 << 25),
                IP::new((1 << 25) + 5, (1 << 25) + 5),
            );
            assert!(!g.any(&far, |_| true));
        }
    }

    #[test]
    fn large_rings_use_several_cells() {
        let ring = star(200, 50_000.0, 30_000.0);
        let g = EdgeGrid::new(&ring);
        assert!(g.nx * g.ny > 100);
        // a small query near one spike sees few edges
        let p = ring.pts[0];
        let mut seen = 0;
        g.any(&IRect::new(p, p), |_| {
            seen += 1;
            false
        });
        assert!(seen < 40, "{seen}");
    }
}
