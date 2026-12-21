//! Constructive placement on one sheet (PLAN §8.5): bottom-left fill with gravity.
//!
//! For each instance (in the given order) and each allowed pose, candidate positions are taken from the
//! start corner, beside and above every placed shape, and a coarse grid over the used part of the sheet.
//! The free candidates with the best scores slide toward the start corner (along the fill axis, then the
//! other axis, until stable; exact sweeps) and the best final pose wins. Scores are lexicographic: the
//! sheet's used length after placing, then the shape's far edge along the fill axis, then its position on
//! the other axis. Everything is deterministic: candidates come in a fixed order and ties keep the first.

use crate::collide::{Dir, LayoutIndex, PlacementKey};
use crate::model::{Axis, Corner, ItemSpec};
use crate::shapes::{CollisionShape, ShapeCache};
use nest_geom::ops::GeomError;
use nest_geom::{IP, IRect, MilliDeg, Um};
use std::sync::Arc;

/// Free candidates per pose kept for gravity (the best by pre-gravity score).
pub const GRAVITY_PER_POSE: usize = 4;
/// Candidates over all poses that get gravity (the best of the kept ones).
pub const GRAVITY_CANDIDATES: usize = 12;
/// Items with at least this many poses are searched coarse to fine (step 5°, step 1°, small custom steps).
pub const COARSE_TO_FINE_MIN_POSES: usize = 37;
/// Grid samples per axis over the used part of the sheet.
pub const GRID_SAMPLES: i64 = 6;

/// Start corner and fill axis, as coordinate helpers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// Start corner.
    pub corner: Corner,
    /// Fill axis.
    pub fill: Axis,
}

impl Frame {
    fn starts_at_max(&self, axis_x: bool) -> bool {
        if axis_x {
            matches!(self.corner, Corner::BottomRight | Corner::TopRight)
        } else {
            matches!(self.corner, Corner::TopLeft | Corner::TopRight)
        }
    }

    /// Gravity: toward the start corner along the fill axis, then along the other axis.
    pub fn gravity(&self) -> (Dir, Dir) {
        let dx = if self.starts_at_max(true) {
            Dir::Right
        } else {
            Dir::Left
        };
        let dy = if self.starts_at_max(false) {
            Dir::Up
        } else {
            Dir::Down
        };
        match self.fill {
            Axis::X => (dx, dy),
            Axis::Y => (dy, dx),
        }
    }

    fn span(&self, r: &IRect, c: &IRect, axis_x: bool) -> (Um, Um) {
        let (rmin, rmax, cmin, cmax) = if axis_x {
            (r.min.x, r.max.x, c.min.x, c.max.x)
        } else {
            (r.min.y, r.max.y, c.min.y, c.max.y)
        };
        if self.starts_at_max(axis_x) {
            (cmax - rmax, cmax - rmin)
        } else {
            (rmin - cmin, rmax - cmin)
        }
    }

    /// (near, far) of a world rectangle along the fill axis, measured from the start side of `c`.
    pub fn fill_span(&self, r: &IRect, c: &IRect) -> (Um, Um) {
        self.span(r, c, self.fill == Axis::X)
    }

    /// (near, far) along the other axis.
    pub fn cross_span(&self, r: &IRect, c: &IRect) -> (Um, Um) {
        self.span(r, c, self.fill == Axis::Y)
    }

    /// The part of `c` within `len` of the start side along the fill axis.
    pub fn fill_window(&self, c: &IRect, len: Um) -> IRect {
        let mut r = *c;
        match (self.fill, self.starts_at_max(self.fill == Axis::X)) {
            (Axis::X, false) => r.max.x = c.min.x + len,
            (Axis::X, true) => r.min.x = c.max.x - len,
            (Axis::Y, false) => r.max.y = c.min.y + len,
            (Axis::Y, true) => r.min.y = c.max.y - len,
        }
        r
    }

    /// Length of `c` along the fill axis.
    pub fn fill_len(&self, c: &IRect) -> Um {
        if self.fill == Axis::X {
            c.width()
        } else {
            c.height()
        }
    }

    /// Length of `c` along the other axis.
    pub fn cross_len(&self, c: &IRect) -> Um {
        if self.fill == Axis::X {
            c.height()
        } else {
            c.width()
        }
    }

    /// The offset that puts a shape with local bbox `s` at fill-near `f` and cross-near `g` in `c`.
    pub fn offset_for(&self, s: &IRect, c: &IRect, f: Um, g: Um) -> IP {
        let place = |axis_x: bool, v: Um| -> Um {
            let (smin, smax, cmin, cmax) = if axis_x {
                (s.min.x, s.max.x, c.min.x, c.max.x)
            } else {
                (s.min.y, s.max.y, c.min.y, c.max.y)
            };
            if self.starts_at_max(axis_x) {
                cmax - v - smax
            } else {
                cmin + v - smin
            }
        };
        let (vx, vy) = match self.fill {
            Axis::X => (f, g),
            Axis::Y => (g, f),
        };
        IP::new(place(true, vx), place(false, vy))
    }
}

/// Lexicographic placement score, lower is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score {
    /// Used length of the sheet along the fill axis after placing.
    pub used: Um,
    /// Far edge of the shape along the fill axis.
    pub far: Um,
    /// Near edge of the shape along the other axis.
    pub cross: Um,
}

/// One allowed pose of an item with its collision shape.
#[derive(Clone, Debug)]
pub struct PoseShape {
    /// Rotation.
    pub angle: MilliDeg,
    /// Mirrored.
    pub mirror: bool,
    /// Collision shape at that pose.
    pub shape: Arc<CollisionShape>,
}

/// A shape placed on a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placed {
    /// Key in the sheet's index.
    pub key: PlacementKey,
    /// Item index (caller's numbering).
    pub item: usize,
    /// Index into the item's pose list (`None` for a locked pose outside the list).
    pub pose: Option<usize>,
    /// Rotation.
    pub angle: MilliDeg,
    /// Mirrored.
    pub mirror: bool,
    /// Offset of the local origin.
    pub at: IP,
    /// Locked (never moved by the engine).
    pub locked: bool,
}

/// One sheet being filled.
#[derive(Clone, Debug)]
pub struct SheetState {
    /// Collision index.
    pub index: LayoutIndex,
    /// Placements in placing order.
    pub placed: Vec<Placed>,
    /// Used length along the fill axis (shape bboxes, from the container's start side).
    pub used: Um,
    /// Start corner and fill axis.
    pub frame: Frame,
    /// Container area minus the placed shapes' areas (µm², an upper bound of the free area).
    pub free_area: i128,
    next_key: PlacementKey,
}

/// The best pose found for one instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Index into the pose list.
    pub pose: usize,
    /// Offset.
    pub at: IP,
    /// Score.
    pub score: Score,
}

impl SheetState {
    /// An empty sheet.
    pub fn new(index: LayoutIndex, frame: Frame) -> SheetState {
        let free_area = index.container().regions().map(|r| r.area2()).sum::<i128>() / 2;
        SheetState {
            index,
            placed: Vec::new(),
            used: 0,
            frame,
            free_area,
            next_key: 0,
        }
    }

    fn container(&self) -> IRect {
        self.index.container().bbox()
    }

    /// Adds a placement (no collision check) and returns its key.
    pub fn add(
        &mut self,
        item: usize,
        pose: Option<usize>,
        ps: &PoseShape,
        at: IP,
        locked: bool,
    ) -> PlacementKey {
        let key = self.next_key;
        self.next_key += 1;
        self.index.insert(key, ps.shape.clone(), at);
        self.free_area -= ps.shape.area2 / 2;
        let c = self.container();
        let bb = ps.shape.bbox.offset(at.x, at.y);
        self.used = self.used.max(self.frame.fill_span(&bb, &c).1);
        self.placed.push(Placed {
            key,
            item,
            pose,
            angle: ps.angle,
            mirror: ps.mirror,
            at,
            locked,
        });
        key
    }

    /// Removes a placement by key; recomputes the used length.
    pub fn remove(&mut self, key: PlacementKey) -> Option<Placed> {
        let i = self.placed.iter().position(|p| p.key == key)?;
        let p = self.placed.remove(i);
        if let Some((s, _)) = self.index.get(key) {
            self.free_area += s.area2 / 2;
        }
        self.index.remove(key);
        self.recompute_used();
        Some(p)
    }

    /// Recomputes the used length from the placements.
    pub fn recompute_used(&mut self) {
        let c = self.container();
        let frame = self.frame;
        self.used = self
            .placed
            .iter()
            .filter_map(|p| self.index.get(p.key))
            .map(|(s, at)| frame.fill_span(&s.bbox.offset(at.x, at.y), &c).1)
            .max()
            .unwrap_or(0);
    }

    fn score(&self, s: &CollisionShape, at: IP) -> Score {
        let c = self.container();
        let bb = s.bbox.offset(at.x, at.y);
        let (_, far) = self.frame.fill_span(&bb, &c);
        let (cross, _) = self.frame.cross_span(&bb, &c);
        Score {
            used: self.used.max(far),
            far,
            cross,
        }
    }

    /// Candidate offsets for a shape (deduplicated, fixed order).
    fn candidates(&self, s: &CollisionShape, out: &mut Vec<IP>) {
        out.clear();
        let c = self.container();
        let f = &self.frame;
        let sf = f.fill_len(&s.bbox);
        let sc = f.cross_len(&s.bbox);
        let cl = f.cross_len(&c);
        out.push(f.offset_for(&s.bbox, &c, 1, 1));
        // the far cross side of the sheet (gravity then pulls the shape back if there is room)
        out.push(f.offset_for(&s.bbox, &c, 1, cl - sc - 1));
        for p in &self.placed {
            if let Some((ps, at)) = self.index.get(p.key) {
                let r = ps.bbox.offset(at.x, at.y);
                let (fnear, ffar) = f.fill_span(&r, &c);
                let (cnear, cfar) = f.cross_span(&r, &c);
                // beside: near-aligned and far-aligned along the other axis
                out.push(f.offset_for(&s.bbox, &c, ffar + 1, cnear));
                out.push(f.offset_for(&s.bbox, &c, ffar + 1, cfar - sc));
                // above: near-aligned and far-aligned along the fill axis
                out.push(f.offset_for(&s.bbox, &c, fnear, cfar + 1));
                out.push(f.offset_for(&s.bbox, &c, ffar - sf, cfar + 1));
            }
        }
        // coarse grid over the used region (holes left behind), or the whole sheet while it is empty
        {
            let fl = if self.placed.is_empty() {
                f.fill_len(&c)
            } else {
                self.used
            };
            for i in 0..GRID_SAMPLES {
                for j in 0..GRID_SAMPLES {
                    out.push(f.offset_for(
                        &s.bbox,
                        &c,
                        fl * i / GRID_SAMPLES + 1,
                        cl * j / GRID_SAMPLES + 1,
                    ));
                }
            }
        }
        let mut seen = std::collections::HashSet::with_capacity(out.len());
        out.retain(|p| seen.insert(*p));
    }

    /// Slides a free shape toward the start corner until it is stable.
    pub fn gravity(&self, s: &CollisionShape, at: IP) -> IP {
        let (p, q) = self.frame.gravity();
        let mut cur = at;
        for _ in 0..8 {
            let a = self.index.push_to_contact(s, cur, p, &[]);
            let b = self.index.push_to_contact(s, a, q, &[]);
            if b == cur {
                break;
            }
            cur = b;
        }
        cur
    }

    /// True when some candidate position is free for some pose (no gravity, no scoring).
    pub fn fits_somewhere(&self, poses: &[PoseShape]) -> bool {
        let mut cands = Vec::new();
        poses.iter().any(|ps| {
            self.candidates(&ps.shape, &mut cands);
            cands
                .iter()
                .any(|&at| !self.index.collides(&ps.shape, at, &[]))
        })
    }

    /// The best pose for one instance among `poses`, or `None` when nothing fits.
    pub fn best_pose(&self, poses: &[PoseShape]) -> Option<Choice> {
        self.ranked_poses(poses, 1).into_iter().next()
    }

    /// Up to `n` distinct final poses, best first (randomized placement picks among them). Items with many
    /// angles are searched coarse to fine (PLAN §8.8).
    pub fn ranked_poses(&self, poses: &[PoseShape], n: usize) -> Vec<Choice> {
        if poses.len() >= COARSE_TO_FINE_MIN_POSES {
            self.ranked_coarse_to_fine(poses, n)
        } else {
            self.ranked_among(poses, None, n)
        }
    }

    /// Coarse to fine (PLAN §8.8): multiples of 15° and off-grid (smart) angles first, then every allowed
    /// angle within ±7.5° of the 3 best, then within ±2.5° of the best.
    fn ranked_coarse_to_fine(&self, poses: &[PoseShape], n: usize) -> Vec<Choice> {
        let coarse: Vec<usize> = (0..poses.len())
            .filter(|&i| poses[i].angle % 15_000 == 0 || poses[i].angle % 1_000 != 0)
            .collect();
        let mut all = self.ranked_among(poses, Some(&coarse), n.max(6));
        let near = |set: &[usize], w: MilliDeg| -> Vec<usize> {
            (0..poses.len())
                .filter(|&i| {
                    set.iter().any(|&j| {
                        let d = (poses[i].angle - poses[j].angle).rem_euclid(360_000);
                        poses[i].mirror == poses[j].mirror && d.min(360_000 - d) <= w
                    })
                })
                .collect()
        };
        let mut top: Vec<usize> = Vec::new();
        for c in &all {
            if !top.contains(&c.pose) {
                top.push(c.pose);
            }
            if top.len() == 3 {
                break;
            }
        }
        let merge = |all: &mut Vec<Choice>, more: Vec<Choice>| {
            for c in more {
                if !all.iter().any(|a| a.pose == c.pose && a.at == c.at) {
                    let pos = all.partition_point(|a| a.score <= c.score);
                    all.insert(pos, c);
                }
            }
        };
        let fine = near(&top, 7_500);
        merge(&mut all, self.ranked_among(poses, Some(&fine), n.max(3)));
        if let Some(b) = all.first().map(|c| c.pose) {
            let finest = near(&[b], 2_500);
            merge(&mut all, self.ranked_among(poses, Some(&finest), n));
        }
        all.truncate(n);
        all
    }

    /// Up to `n` distinct final poses among `subset` (all poses when `None`), best first.
    fn ranked_among(&self, poses: &[PoseShape], subset: Option<&[usize]>, n: usize) -> Vec<Choice> {
        let mut ranked: Vec<Choice> = Vec::new();
        let smallest = poses.iter().map(|p| p.shape.area2 / 2).min().unwrap_or(0);
        if smallest > self.free_area {
            return ranked;
        }
        let mut cands = Vec::new();
        let mut scored: Vec<(Score, usize, IP)> = Vec::new();
        let mut pool: Vec<(Score, usize, IP)> = Vec::new();
        let c = self.container();
        for (pi, ps) in poses.iter().enumerate() {
            if subset.is_some_and(|sub| !sub.contains(&pi)) {
                continue;
            }
            let s = &ps.shape;
            // a shape larger than the container in either direction cannot fit
            if s.bbox.width() >= c.width() || s.bbox.height() >= c.height() {
                continue;
            }
            self.candidates(s, &mut cands);
            // score first (cheap), then test collisions best first and stop once enough are free: the
            // same result as testing every candidate and keeping the best free ones
            scored.clear();
            scored.extend(cands.iter().map(|&at| (self.score(s, at), pi, at)));
            scored.sort_unstable();
            let mut kept = 0;
            for &cand in &scored {
                if kept == GRAVITY_PER_POSE {
                    break;
                }
                if !self.index.collides(s, cand.2, &[]) {
                    pool.push(cand);
                    kept += 1;
                }
            }
        }
        pool.sort_unstable();
        for &(_, pi, at) in pool.iter().take(GRAVITY_CANDIDATES) {
            let s = &poses[pi].shape;
            let p = self.gravity(s, at);
            let ch = Choice {
                pose: pi,
                at: p,
                score: self.score(s, p),
            };
            if ranked.iter().any(|r| r.pose == ch.pose && r.at == ch.at) {
                continue;
            }
            // keep the n best, first found wins ties
            let pos = ranked.partition_point(|r| r.score <= ch.score);
            if pos < n {
                ranked.insert(pos, ch);
                ranked.truncate(n);
            }
        }
        ranked
    }
}

/// The collision shapes of every allowed pose of an item.
pub fn pose_shapes(
    item: &ItemSpec,
    cache: &ShapeCache,
    spacing: Um,
) -> Result<Vec<PoseShape>, GeomError> {
    item.angles
        .poses()
        .map(|(angle, mirror)| {
            Ok(PoseShape {
                angle,
                mirror,
                shape: cache.get(&item.shapes, angle, mirror, spacing)?,
            })
        })
        .collect()
}

/// Instances (item indices, one per required piece) in the default order: priority descending, then net
/// area descending, then item order.
pub fn default_order(items: &[ItemSpec]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..items.len()).collect();
    idx.sort_by(|&a, &b| {
        items[b]
            .priority
            .cmp(&items[a].priority)
            .then(
                items[b]
                    .shapes
                    .net_area
                    .total_cmp(&items[a].shapes.net_area),
            )
            .then(a.cmp(&b))
    });
    idx.into_iter()
        .flat_map(|i| std::iter::repeat_n(i, items[i].qty_min as usize))
        .collect()
}

/// Places instances on one sheet in order; returns the instances that did not fit (in order).
pub fn fill_sheet(sheet: &mut SheetState, poses: &[Vec<PoseShape>], order: &[usize]) -> Vec<usize> {
    let mut left = Vec::new();
    for &item in order {
        match sheet.best_pose(&poses[item]) {
            Some(ch) => {
                sheet.add(item, Some(ch.pose), &poses[item][ch.pose], ch.at, false);
            }
            None => left.push(item),
        }
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_coordinates_round_trip() {
        let c = IRect::new(IP::new(1_000, 2_000), IP::new(101_000, 52_000));
        let s = IRect::new(IP::new(-5_000, -3_000), IP::new(5_000, 3_000));
        for corner in [
            Corner::BottomLeft,
            Corner::BottomRight,
            Corner::TopLeft,
            Corner::TopRight,
        ] {
            for fill in [Axis::X, Axis::Y] {
                let f = Frame { corner, fill };
                let at = f.offset_for(&s, &c, 7, 11);
                let r = s.offset(at.x, at.y);
                assert_eq!(f.fill_span(&r, &c).0, 7, "{corner:?} {fill:?}");
                assert_eq!(f.cross_span(&r, &c).0, 11, "{corner:?} {fill:?}");
                assert!(c.contains_rect(&r));
            }
        }
        let f = Frame {
            corner: Corner::TopRight,
            fill: Axis::Y,
        };
        assert_eq!(f.gravity(), (Dir::Up, Dir::Right));
        assert_eq!(Frame::default().gravity(), (Dir::Left, Dir::Down));
    }
}
