//! Manual editing of a nest result (PLAN §11.4, Phase 5): every operation takes a [`Solution`] and
//! returns a new one, so the caller records it as one undoable step. Nothing here touches the UI.
//!
//! A layout with `repeat > 1` stands for several identical sheets. An edit changes **one** of them: the
//! edited sheet keeps its index with `repeat = 1` and the untouched copies follow it (ADR-070).
//!
//! Locked parts are never moved by any operation.

use crate::commands::PlacementRef;
use crate::job::sheet_parts;
use crate::project::NestPlan;
use nest_engine::collide::{Dir, LayoutIndex};
use nest_engine::model::Placement;
use nest_engine::place::{Frame, PoseShape, SheetState};
use nest_engine::problem::{FixedSheet, GroupRequest, UnplacedReason};
use nest_engine::shapes::{CollisionShape, ShapeCache};
use nest_engine::solution::{GroupSolution, SheetLayout, Solution, Stats, Unplaced};
use nest_geom::orig::BBox;
use nest_geom::{Affine2, IP, MilliDeg, P2, PartGeometry, Pose, Um};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Shape cache of the editor.
const CACHE_BYTES: usize = 128 << 20;
/// Smallest useful remnant (width, length), mm (`filler.min_remnant_*`).
const MIN_REMNANT: (f64, f64) = (200.0, 300.0);
/// Positions tried per direction by the nearest-free search.
const SEARCH_STEPS: Um = 48;

/// Why an edit was refused. The solution is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The group, sheet or placement does not exist.
    #[error("no such part or sheet")]
    Missing,
    /// Every selected part is locked.
    #[error("locked")]
    Locked,
    /// The rotation or mirroring is not allowed for this part.
    #[error("rotation not allowed")]
    NotAllowed,
    /// There is no free place for the part.
    #[error("no room")]
    NoRoom,
    /// Parts of different material groups cannot share a sheet.
    #[error("different material")]
    OtherMaterial,
    /// Geometry failed.
    #[error("geometry: {0}")]
    Geom(String),
}

type EditResult<T> = Result<T, EditError>;

/// The collision index of one sheet; keys are placement indices.
pub struct SheetIndex {
    index: LayoutIndex,
    shapes: Vec<Arc<CollisionShape>>,
    poses: Vec<Pose>,
    locked: Vec<bool>,
}

impl SheetIndex {
    fn at(p: Pose) -> IP {
        IP::new(p.x, p.y)
    }

    /// Which of the `moving` placements would collide (with the sheet edge or a part that stays) when
    /// all of them are shifted by `(dx, dy)` µm. Used by the live overlay while dragging.
    pub fn collisions(&self, moving: &[usize], dx: Um, dy: Um) -> Vec<usize> {
        let ignore: Vec<u64> = moving.iter().map(|&i| i as u64).collect();
        moving
            .iter()
            .copied()
            .filter(|&i| {
                self.shapes.get(i).is_some_and(|s| {
                    self.index
                        .collides(s, Self::at(self.poses[i]).offset(dx, dy), &ignore)
                })
            })
            .collect()
    }

    /// Every placement that collides where it is (red outlines after free nudging).
    pub fn all_collisions(&self) -> Vec<usize> {
        (0..self.shapes.len())
            .filter(|&i| {
                self.index
                    .collides(&self.shapes[i], Self::at(self.poses[i]), &[i as u64])
            })
            .collect()
    }

    /// Adjusts a drag offset so that parts within `dist` µm of a neighbour or the margin touch it
    /// (at spacing distance), and a small overlap of at most `dist` is backed out. The offset is
    /// returned unchanged when nothing is near.
    pub fn snap(&self, moving: &[usize], dx: Um, dy: Um, dist: Um) -> (Um, Um) {
        if dist <= 0 || moving.is_empty() {
            return (dx, dy);
        }
        let ignore: Vec<u64> = moving.iter().map(|&i| i as u64).collect();
        let (mut dx, mut dy) = (dx, dy);
        if !self.collisions(moving, dx, dy).is_empty() {
            // back out of a small overlap: nearest free offset for the whole selection
            let step = (dist / 8).max(1);
            let mut near: Vec<(i128, Um, Um)> = Vec::new();
            for j in -8..=8 {
                for i in -8..=8 {
                    let (x, y) = (i * step, j * step);
                    let d2 = i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
                    if d2 <= i128::from(dist) * i128::from(dist) {
                        near.push((d2, x, y));
                    }
                }
            }
            near.sort_unstable();
            match near
                .iter()
                .find(|&&(_, x, y)| self.collisions(moving, dx + x, dy + y).is_empty())
            {
                Some(&(_, x, y)) => {
                    dx += x;
                    dy += y;
                }
                None => return (dx, dy),
            }
        }
        for axis in [[Dir::Left, Dir::Right], [Dir::Down, Dir::Up]] {
            // the closest contact of any moving part along this axis
            let mut best: Option<(Um, Dir)> = None;
            for dir in axis {
                let travel = moving
                    .iter()
                    .filter_map(|&i| {
                        let at = Self::at(*self.poses.get(i)?).offset(dx, dy);
                        let to = self
                            .index
                            .push_to_contact(&self.shapes[i], at, dir, &ignore);
                        Some((to.x - at.x).abs() + (to.y - at.y).abs())
                    })
                    .min();
                if let Some(t) = travel
                    && t <= dist
                    && best.is_none_or(|b| t < b.0)
                {
                    best = Some((t, dir));
                }
            }
            if let Some((t, dir)) = best {
                let d = dir.step(IP::new(0, 0), t);
                dx += d.x;
                dy += d.y;
            }
        }
        (dx, dy)
    }
}

/// What a partial re-nest keeps in place (PLAN T5.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Renest {
    /// Keep locked parts; place everything else again.
    Unlocked,
    /// Place the selected parts (and anything unplaced) again; keep the rest.
    Selection(Vec<PlacementRef>),
}

struct Group {
    request: GroupRequest,
    frame: Frame,
}

/// Editing context of one nest result: shapes, allowed angles, spacing and sheet of each group.
pub struct Editor {
    groups: HashMap<u64, Group>,
    geometry: Vec<PartGeometry>,
    /// Rotational symmetry order per part (0 = circle).
    symmetry: Vec<u32>,
    cache: ShapeCache,
}

impl Editor {
    /// The context of a plan (the frozen inputs of the run that produced the result).
    pub fn new(plan: &NestPlan) -> Editor {
        let groups = plan
            .groups
            .iter()
            .map(|g| {
                let request = plan.request(g);
                let frame = Frame {
                    corner: request.cfg.start_corner,
                    fill: request.cfg.fill_dir,
                };
                (g.group, Group { request, frame })
            })
            .collect();
        Editor {
            groups,
            geometry: plan.parts.iter().map(|p| p.geometry.clone()).collect(),
            symmetry: plan.parts.iter().map(|p| p.symmetry).collect(),
            cache: ShapeCache::new(CACHE_BYTES),
        }
    }

    fn group<'a>(&'a self, sol: &Solution, group: usize) -> EditResult<&'a Group> {
        let id = sol.groups.get(group).ok_or(EditError::Missing)?.group;
        self.groups.get(&id).ok_or(EditError::Missing)
    }

    fn layout(sol: &Solution, group: usize, sheet: usize) -> EditResult<&SheetLayout> {
        sol.groups
            .get(group)
            .and_then(|g| g.sheets.get(sheet))
            .ok_or(EditError::Missing)
    }

    fn placement(sol: &Solution, at: PlacementRef) -> EditResult<&Placement> {
        Self::layout(sol, at.group, at.sheet)?
            .placements
            .get(at.index)
            .ok_or(EditError::Missing)
    }

    /// Collision shape of an item at a rotation / mirror.
    fn shape(
        &self,
        g: &Group,
        item: u64,
        rot: MilliDeg,
        mirror: bool,
    ) -> EditResult<Arc<CollisionShape>> {
        let it = g
            .request
            .items
            .iter()
            .find(|i| i.id == item)
            .ok_or(EditError::Missing)?;
        self.cache
            .get(&it.shapes, rot, mirror, g.request.cfg.margins.spacing)
            .map_err(|e| EditError::Geom(e.to_string()))
    }

    /// Prepares the outlines of the parts on a sheet on all cores (already done after a run; a nest
    /// that was opened from the library prepares them here, at the first edit).
    fn prepare(g: &Group, layout: &SheetLayout) {
        let used: HashSet<u64> = layout.placements.iter().map(|p| p.item).collect();
        let todo: Vec<_> = g
            .request
            .items
            .iter()
            .filter(|i| used.contains(&i.id))
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let spacing = g.request.cfg.margins.spacing;
        let next = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads.min(todo.len()) {
                sc.spawn(|| {
                    while let Some(item) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        // a failure shows again, and is reported, when the shape is asked for
                        let _ = item.shapes.prepared(spacing);
                    }
                });
            }
        });
    }

    fn empty_index(g: &Group) -> EditResult<LayoutIndex> {
        let spec = g.request.sheets.first().ok_or(EditError::Missing)?;
        LayoutIndex::new(&spec.outline, &spec.forbidden, g.request.cfg.margins, None)
            .map_err(|e| EditError::Geom(e.to_string()))
    }

    /// The collision index of a sheet.
    pub fn index(&self, sol: &Solution, group: usize, sheet: usize) -> EditResult<SheetIndex> {
        let g = self.group(sol, group)?;
        let layout = Self::layout(sol, group, sheet)?;
        Self::prepare(g, layout);
        let mut index = Self::empty_index(g)?;
        let (mut shapes, mut poses, mut locked) = (Vec::new(), Vec::new(), Vec::new());
        for (i, p) in layout.placements.iter().enumerate() {
            let s = self.shape(g, p.item, p.pose.rot, p.pose.mirror)?;
            index.insert(i as u64, s.clone(), IP::new(p.pose.x, p.pose.y));
            shapes.push(s);
            poses.push(p.pose);
            locked.push(p.locked);
        }
        Ok(SheetIndex {
            index,
            shapes,
            poses,
            locked,
        })
    }

    /// Allowed angles of an item: (normal, mirrored).
    pub fn allowed(&self, sol: &Solution, at: PlacementRef) -> EditResult<(Vec<MilliDeg>, bool)> {
        let g = self.group(sol, at.group)?;
        let p = Self::placement(sol, at)?;
        let it = g
            .request
            .items
            .iter()
            .find(|i| i.id == p.item)
            .ok_or(EditError::Missing)?;
        Ok(if p.pose.mirror {
            (it.angles.mirrored.clone(), true)
        } else {
            (it.angles.normal.clone(), false)
        })
    }

    fn allows(&self, g: &Group, item: u64, rot: MilliDeg, mirror: bool) -> bool {
        // the engine lists one angle of every set that looks the same: a symmetric part turned by
        // its own period is still at an allowed angle
        let reduced = match self.symmetry.get(item as usize) {
            Some(0) => 0,
            Some(&n) => rot % (360_000 / n.min(360) as MilliDeg),
            None => rot,
        };
        g.request
            .items
            .iter()
            .find(|i| i.id == item)
            .is_some_and(|i| i.angles.allows(rot, mirror) || i.angles.allows(reduced, mirror))
    }

    /// Selected, unlocked placement indices of one sheet; all refs must be on that sheet.
    fn movable(sol: &Solution, at: &[PlacementRef]) -> EditResult<(usize, usize, Vec<usize>)> {
        let first = *at.first().ok_or(EditError::Missing)?;
        let mut idx = Vec::new();
        for &a in at {
            if (a.group, a.sheet) != (first.group, first.sheet) {
                return Err(EditError::Missing);
            }
            if !Self::placement(sol, a)?.locked {
                idx.push(a.index);
            }
        }
        idx.sort_unstable();
        idx.dedup();
        if idx.is_empty() {
            return Err(EditError::Locked);
        }
        Ok((first.group, first.sheet, idx))
    }

    /// Makes `sheet` a single physical sheet so it can be edited alone.
    fn split(sol: &mut Solution, group: usize, sheet: usize) {
        let Some(g) = sol.groups.get_mut(group) else {
            return;
        };
        let Some(s) = g.sheets.get_mut(sheet) else {
            return;
        };
        if s.repeat > 1 {
            let mut rest = s.clone();
            rest.repeat -= 1;
            s.repeat = 1;
            g.sheets.insert(sheet + 1, rest);
        }
    }

    /// Recomputes used lengths, remnants and statistics of every group.
    fn refresh(&self, sol: &mut Solution) {
        for gs in &mut sol.groups {
            let Some(g) = self.groups.get(&gs.group) else {
                continue;
            };
            let Some(spec) = g.request.sheets.first() else {
                continue;
            };
            let sb = spec.outline.outer.bbox();
            let (w, h) = (sb.width() as f64 / 1000.0, sb.height() as f64 / 1000.0);
            let spacing = g.request.cfg.margins.spacing as f64 / 1000.0;
            let mut st = Stats::default();
            for sh in &mut gs.sheets {
                let mut bb = BBox::EMPTY;
                let r = f64::from(sh.repeat);
                for (item, t) in sheet_parts(sh) {
                    let Some(part) = self.geometry.get(item) else {
                        continue;
                    };
                    if let Some(world) = part.transform(&t) {
                        bb = bb.union(world.bbox());
                    }
                    st.net_part_area += r * part.net_area();
                    st.gross_part_area += r * part.gross_area();
                    st.cut_length += r * part.cut_length();
                    st.pierces += u64::from(sh.repeat) * part.pierces() as u64;
                    st.placed += u64::from(sh.repeat);
                }
                // bottom-left start, filling along x (the only frame the app offers in v1)
                sh.used_length = if bb.is_empty() { 0.0 } else { bb.max.x };
                let rest = w - sh.used_length - if sh.used_length > 0.0 { spacing } else { 0.0 };
                sh.remnant = (rest.min(h) >= MIN_REMNANT.0 && rest.max(h) >= MIN_REMNANT.1)
                    .then_some((rest, h));
                st.sheet_count += sh.repeat;
                st.sheet_area += r * w * h;
                if let Some((l, wd)) = sh.remnant {
                    st.useful_remnant_area += r * l * wd;
                }
            }
            if st.sheet_area > 0.0 {
                st.utilization_net = st.net_part_area / st.sheet_area;
                st.utilization_gross = st.gross_part_area / st.sheet_area;
            }
            st.last_sheet_used_length = gs.sheets.last().map_or(0.0, |s| s.used_length);
            gs.stats = st;
        }
    }

    fn finish(&self, mut sol: Solution) -> Solution {
        self.refresh(&mut sol);
        sol
    }

    /// Moves the selection by `(dx, dy)` µm (drag without magnetic drop, arrow keys). Overlaps are
    /// allowed here: they show in red and the validator blocks the export.
    pub fn translate(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        dx: Um,
        dy: Um,
    ) -> EditResult<Solution> {
        let (g, s, idx) = Self::movable(sol, at)?;
        let mut out = sol.clone();
        Self::split(&mut out, g, s);
        for i in idx {
            let p = &mut out.groups[g].sheets[s].placements[i];
            p.pose.x += dx;
            p.pose.y += dy;
        }
        Ok(self.finish(out))
    }

    /// Ends a drag. A free spot is taken as is. On an invalid spot, with `magnetic` the selection goes
    /// to the nearest free offset within `radius` µm; otherwise (or with none) the drag is refused.
    pub fn drop_at(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        (dx, dy): (Um, Um),
        magnetic: bool,
        radius: Um,
    ) -> EditResult<Solution> {
        let (g, s, idx) = Self::movable(sol, at)?;
        let index = self.index(sol, g, s)?;
        if index.collisions(&idx, dx, dy).is_empty() {
            return self.translate(sol, at, dx, dy);
        }
        if !magnetic {
            return Err(EditError::NoRoom);
        }
        let step = (radius / SEARCH_STEPS).max(100);
        let k = radius / step;
        let mut near = Vec::new();
        for j in -k..=k {
            for i in -k..=k {
                let (x, y) = (i * step, j * step);
                let d2 = i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
                if d2 <= i128::from(radius) * i128::from(radius) {
                    near.push((d2, x, y));
                }
            }
        }
        near.sort_unstable();
        let (x, y) = near
            .into_iter()
            .find(|&(_, x, y)| index.collisions(&idx, dx + x, dy + y).is_empty())
            .map(|(_, x, y)| (dx + x, dy + y))
            .ok_or(EditError::NoRoom)?;
        // close the gap left by the search grid
        let (x, y) = index.snap(&idx, x, y, step);
        self.translate(sol, at, x, y)
    }

    /// Centre of the selection's original outlines, µm.
    fn centre(&self, layout: &SheetLayout, idx: &[usize]) -> IP {
        let mut bb = BBox::EMPTY;
        for &i in idx {
            let p = &layout.placements[i];
            if let Some(w) = self
                .geometry
                .get(p.item as usize)
                .and_then(|g| g.transform(&p.pose.affine()))
            {
                bb = bb.union(w.bbox());
            }
        }
        IP::from_mm((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0)
    }

    /// Rotates the selection by `delta` millidegrees (CCW) about its common centre. With `respect` the
    /// new angle of every part must be allowed; a part moves on to the next allowed angle in the same
    /// direction when `rot + delta` is not allowed (`exact` = typed angle: refuse instead).
    pub fn rotate(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        delta: MilliDeg,
        respect: bool,
        exact: bool,
    ) -> EditResult<Solution> {
        let (gi, s, idx) = Self::movable(sol, at)?;
        let g = self.group(sol, gi)?;
        let layout = Self::layout(sol, gi, s)?;
        let centre = self.centre(layout, &idx);
        // the angle actually turned follows the first part, so a group stays rigid
        let first = &layout.placements[idx[0]];
        let full = 360_000i64;
        let mut turn = i64::from(delta).rem_euclid(full);
        if respect && !exact {
            let target = (i64::from(first.pose.rot) + turn).rem_euclid(full) as MilliDeg;
            if !self.allows(g, first.item, target, first.pose.mirror) {
                let (angles, _) = self.allowed(
                    sol,
                    PlacementRef {
                        group: gi,
                        sheet: s,
                        index: idx[0],
                    },
                )?;
                let now = i64::from(first.pose.rot);
                let toward = |a: MilliDeg| {
                    if delta >= 0 {
                        (i64::from(a) - now).rem_euclid(full)
                    } else {
                        (now - i64::from(a)).rem_euclid(full)
                    }
                };
                let next = angles
                    .into_iter()
                    .filter(|&a| toward(a) != 0)
                    .min_by_key(|&a| toward(a))
                    .ok_or(EditError::NotAllowed)?;
                turn = (i64::from(next) - now).rem_euclid(full);
            }
        }
        if turn == 0 {
            return Err(EditError::NotAllowed);
        }
        let mut out = sol.clone();
        Self::split(&mut out, gi, s);
        let t = Affine2::rotate_deg(turn as f64 / 1000.0);
        for &i in &idx {
            let p = &mut out.groups[gi].sheets[s].placements[i];
            let rot = i64::from(p.pose.rot) + turn;
            let pose = Pose::new(p.pose.x, p.pose.y, rot, p.pose.mirror);
            if respect && !self.allows(g, p.item, pose.rot, pose.mirror) {
                return Err(EditError::NotAllowed);
            }
            let rel = P2::new(
                (p.pose.x - centre.x) as f64 / 1000.0,
                (p.pose.y - centre.y) as f64 / 1000.0,
            );
            let r = t.apply(rel);
            p.pose = Pose {
                x: centre.x + (r.x * 1000.0).round() as Um,
                y: centre.y + (r.y * 1000.0).round() as Um,
                ..pose
            };
        }
        Ok(self.finish(out))
    }

    /// Mirrors each selected part left-right in place. With `respect` the mirrored pose must be allowed.
    pub fn mirror(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        respect: bool,
    ) -> EditResult<Solution> {
        let (gi, s, idx) = Self::movable(sol, at)?;
        let g = self.group(sol, gi)?;
        let mut out = sol.clone();
        Self::split(&mut out, gi, s);
        for i in idx {
            let p = &mut out.groups[gi].sheets[s].placements[i];
            let pose = Pose::new(p.pose.x, p.pose.y, -i64::from(p.pose.rot), !p.pose.mirror);
            if respect && !self.allows(g, p.item, pose.rot, pose.mirror) {
                return Err(EditError::NotAllowed);
            }
            p.pose = pose;
        }
        Ok(self.finish(out))
    }

    /// Unlocked indices ordered so that the part nearest the target side moves first.
    fn lead_order(index: &SheetIndex, idx: &mut [usize], dir: Dir) {
        idx.sort_by_key(|&i| {
            let b = index.shapes[i]
                .bbox
                .offset(index.poses[i].x, index.poses[i].y);
            match dir {
                Dir::Left => b.min.x,
                Dir::Right => -b.max.x,
                Dir::Down => b.min.y,
                Dir::Up => -b.max.y,
            }
        });
    }

    fn slide(index: &mut SheetIndex, i: usize, dir: Dir) -> bool {
        let at = SheetIndex::at(index.poses[i]);
        let to = index
            .index
            .push_to_contact(&index.shapes[i], at, dir, &[i as u64]);
        if to == at {
            return false;
        }
        index.poses[i].x = to.x;
        index.poses[i].y = to.y;
        index.index.insert(i as u64, index.shapes[i].clone(), to);
        true
    }

    fn write_back(&self, sol: &Solution, g: usize, s: usize, index: &SheetIndex) -> Solution {
        let mut out = sol.clone();
        Self::split(&mut out, g, s);
        for (p, pose) in out.groups[g].sheets[s]
            .placements
            .iter_mut()
            .zip(&index.poses)
        {
            p.pose = *pose;
        }
        self.finish(out)
    }

    /// Slides the selection in `dir` until it touches a neighbour or the margin (`Alt+Arrow`).
    pub fn push(&self, sol: &Solution, at: &[PlacementRef], dir: Dir) -> EditResult<Solution> {
        let (g, s, mut idx) = Self::movable(sol, at)?;
        let mut index = self.index(sol, g, s)?;
        Self::lead_order(&index, &mut idx, dir);
        let mut moved = false;
        for i in idx {
            moved |= Self::slide(&mut index, i, dir);
        }
        if !moved {
            return Err(EditError::NoRoom);
        }
        Ok(self.write_back(sol, g, s, &index))
    }

    /// Pushes every unlocked part of a sheet toward the start corner until nothing moves (`C`).
    pub fn compact(&self, sol: &Solution, group: usize, sheet: usize) -> EditResult<Solution> {
        let frame = self.group(sol, group)?.frame;
        let mut index = self.index(sol, group, sheet)?;
        let (first, second) = frame.gravity();
        let mut idx: Vec<usize> = (0..index.poses.len())
            .filter(|&i| !index.locked[i])
            .collect();
        let mut moved = false;
        for _ in 0..8 {
            let mut round = false;
            for dir in [first, second] {
                Self::lead_order(&index, &mut idx, dir);
                for &i in &idx {
                    round |= Self::slide(&mut index, i, dir);
                }
            }
            moved |= round;
            if !round {
                break;
            }
        }
        if !moved {
            return Err(EditError::NoRoom);
        }
        Ok(self.write_back(sol, group, sheet, &index))
    }

    /// Locks or unlocks parts. A lock applies to every copy of a repeated sheet.
    pub fn set_locked(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        locked: bool,
    ) -> EditResult<Solution> {
        let mut out = sol.clone();
        for &a in at {
            Self::placement(sol, a)?;
            out.groups[a.group].sheets[a.sheet].placements[a.index].locked = locked;
        }
        Ok(out)
    }

    fn unplace(g: &mut GroupSolution, item: u64, count: u32) {
        match g
            .unplaced
            .iter_mut()
            .find(|u| u.item == item && u.reason == UnplacedReason::SearchEnded)
        {
            Some(u) => u.count += count,
            None => g.unplaced.push(Unplaced {
                item,
                count,
                reason: UnplacedReason::SearchEnded,
            }),
        }
    }

    /// Takes one instance of an item off the unplaced list.
    fn take_unplaced(g: &mut GroupSolution, item: u64) -> EditResult<()> {
        let u = g
            .unplaced
            .iter_mut()
            .find(|u| u.item == item && u.count > 0)
            .ok_or(EditError::Missing)?;
        u.count -= 1;
        g.unplaced.retain(|u| u.count > 0);
        Ok(())
    }

    /// Removes parts from their sheet to the unplaced list (`Del`). Empty sheets disappear.
    pub fn remove(&self, sol: &Solution, at: &[PlacementRef]) -> EditResult<Solution> {
        let (g, s, idx) = Self::movable(sol, at)?;
        let mut out = sol.clone();
        Self::split(&mut out, g, s);
        for &i in idx.iter().rev() {
            let p = out.groups[g].sheets[s].placements.remove(i);
            Self::unplace(&mut out.groups[g], p.item, 1);
        }
        out.groups[g].sheets.retain(|s| !s.placements.is_empty());
        Ok(self.finish(out))
    }

    /// Places one unplaced instance of `item` as near to `near` (µm, sheet coordinates) as it fits,
    /// at any of its allowed angles (magnetic drop from the unplaced list or a library).
    pub fn add(
        &self,
        sol: &Solution,
        group: usize,
        sheet: usize,
        item: u64,
        near: IP,
    ) -> EditResult<Solution> {
        let g = self.group(sol, group)?;
        let it = g
            .request
            .items
            .iter()
            .find(|i| i.id == item)
            .ok_or(EditError::OtherMaterial)?;
        let poses: Vec<(MilliDeg, bool)> = it.angles.poses().take(8).collect();
        let shapes = poses
            .iter()
            .map(|&(a, m)| self.shape(g, item, a, m))
            .collect::<EditResult<Vec<_>>>()?;
        let index = self.index(sol, group, sheet)?;
        let c = index.index.container().bbox();
        let radius = c.width().max(c.height());
        // fine search close to the cursor first, then the whole sheet
        let found = [(radius / 16, 1_000), (radius, radius / 200)]
            .iter()
            .find_map(|&(r, step)| {
                index
                    .index
                    .nearest_free(&shapes, near, r, step.max(1_000), &[])
            })
            .ok_or(EditError::NoRoom)?;
        let (k, p) = found;
        let mut out = sol.clone();
        Self::take_unplaced(&mut out.groups[group], item)?;
        Self::split(&mut out, group, sheet);
        out.groups[group].sheets[sheet].placements.push(Placement {
            item,
            pose: Pose {
                x: p.x,
                y: p.y,
                rot: poses[k].0,
                mirror: poses[k].1,
            },
            locked: false,
            filler: false,
            children: Vec::new(),
        });
        Ok(self.finish(out))
    }

    /// Adds an empty sheet at the end of a group (to drag parts onto).
    pub fn add_sheet(&self, sol: &Solution, group: usize) -> EditResult<Solution> {
        let g = self.group(sol, group)?;
        let spec = g.request.sheets.first().ok_or(EditError::Missing)?.id;
        let mut out = sol.clone();
        out.groups[group].sheets.push(SheetLayout {
            spec,
            repeat: 1,
            placements: Vec::new(),
            used_length: 0.0,
            remnant: None,
        });
        Ok(self.finish(out))
    }

    /// A sheet filled with its current placements, for bottom-left placement of more parts.
    fn sheet_state(&self, g: &Group, layout: &SheetLayout) -> EditResult<SheetState> {
        let mut st = SheetState::new(Self::empty_index(g)?, g.frame);
        for p in &layout.placements {
            let shape = self.shape(g, p.item, p.pose.rot, p.pose.mirror)?;
            let ps = PoseShape {
                angle: p.pose.rot,
                mirror: p.pose.mirror,
                shape,
            };
            st.add(
                p.item as usize,
                None,
                &ps,
                IP::new(p.pose.x, p.pose.y),
                p.locked,
            );
        }
        Ok(st)
    }

    /// Moves parts to another sheet of the same material, keeping their angles; each takes the best
    /// free place there. Refused when one of them does not fit.
    pub fn move_to_sheet(
        &self,
        sol: &Solution,
        at: &[PlacementRef],
        group: usize,
        sheet: usize,
    ) -> EditResult<Solution> {
        let (gi, from, idx) = Self::movable(sol, at)?;
        if gi != group {
            return Err(EditError::OtherMaterial);
        }
        if from == sheet {
            return Err(EditError::Missing);
        }
        let g = self.group(sol, gi)?;
        Self::layout(sol, gi, sheet)?;
        let mut out = sol.clone();
        Self::split(&mut out, gi, sheet);
        let from = if from > sheet && out.groups[gi].sheets.len() > sol.groups[gi].sheets.len() {
            from + 1
        } else {
            from
        };
        Self::split(&mut out, gi, from);
        let sheet = if sheet > from && sol.groups[gi].sheets[at[0].sheet].repeat > 1 {
            sheet + 1
        } else {
            sheet
        };
        let mut state = self.sheet_state(g, &out.groups[gi].sheets[sheet])?;
        for &i in idx.iter().rev() {
            let mut p = out.groups[gi].sheets[from].placements.remove(i);
            let shape = self.shape(g, p.item, p.pose.rot, p.pose.mirror)?;
            let ps = [PoseShape {
                angle: p.pose.rot,
                mirror: p.pose.mirror,
                shape,
            }];
            let ch = state.best_pose(&ps).ok_or(EditError::NoRoom)?;
            state.add(p.item as usize, None, &ps[0], ch.at, false);
            p.pose.x = ch.at.x;
            p.pose.y = ch.at.y;
            out.groups[gi].sheets[sheet].placements.push(p);
        }
        out.groups[gi].sheets.retain(|s| !s.placements.is_empty());
        Ok(self.finish(out))
    }

    /// Exchanges the positions of two parts of one sheet, keeping their angles; each settles at the
    /// nearest free place (`S`).
    pub fn swap(&self, sol: &Solution, a: PlacementRef, b: PlacementRef) -> EditResult<Solution> {
        if (a.group, a.sheet) != (b.group, b.sheet) || a.index == b.index {
            return Err(EditError::Missing);
        }
        let (pa, pb) = (Self::placement(sol, a)?, Self::placement(sol, b)?);
        if pa.locked || pb.locked {
            return Err(EditError::Locked);
        }
        let mut index = self.index(sol, a.group, a.sheet)?;
        index.index.remove(a.index as u64);
        index.index.remove(b.index as u64);
        let (ca, cb) = (IP::new(pa.pose.x, pa.pose.y), IP::new(pb.pose.x, pb.pose.y));
        // the larger part is harder to fit: place it first
        let mut order = [(a.index, cb), (b.index, ca)];
        if index.shapes[b.index].area2 > index.shapes[a.index].area2 {
            order.swap(0, 1);
        }
        let c = index.index.container().bbox();
        let radius = c.width().max(c.height()) / 4;
        for (i, target) in order {
            let shape = [index.shapes[i].clone()];
            let (_, p) = index
                .index
                .nearest_free(&shape, target, radius, (radius / 250).max(1_000), &[])
                .ok_or(EditError::NoRoom)?;
            index.index.insert(i as u64, shape[0].clone(), p);
            index.poses[i].x = p.x;
            index.poses[i].y = p.y;
        }
        Ok(self.write_back(sol, a.group, a.sheet, &index))
    }

    /// Engine requests that place the free parts again around the kept ones (PLAN T5.6). Feed the
    /// result to [`Editor::merge_renest`].
    pub fn renest_requests(&self, sol: &Solution, what: &Renest) -> EditResult<Vec<GroupRequest>> {
        let mut out = Vec::new();
        for (gi, gs) in sol.groups.iter().enumerate() {
            let g = self.group(sol, gi)?;
            let mut req = g.request.clone();
            for (si, sh) in gs.sheets.iter().enumerate() {
                let keep: Vec<(u64, Pose)> = sh
                    .placements
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| {
                        p.locked
                            || match what {
                                Renest::Unlocked => false,
                                Renest::Selection(sel) => !sel.contains(&PlacementRef {
                                    group: gi,
                                    sheet: si,
                                    index: *i,
                                }),
                            }
                    })
                    .filter(|(_, p)| req.items.iter().any(|it| it.id == p.item))
                    .map(|(_, p)| (p.item, p.pose))
                    .collect();
                if keep.is_empty() {
                    continue;
                }
                for _ in 0..sh.repeat {
                    req.fixed.push(FixedSheet {
                        spec: sh.spec,
                        placements: keep.clone(),
                    });
                }
            }
            out.push(req);
        }
        // material groups that have no layout yet (parts added after the run)
        let mut new: Vec<&Group> = self
            .groups
            .iter()
            .filter(|(id, _)| sol.groups.iter().all(|g| g.group != **id))
            .map(|(_, g)| g)
            .collect();
        new.sort_by_key(|g| g.request.group);
        out.extend(new.into_iter().map(|g| g.request.clone()));
        Ok(out)
    }

    /// The re-nest result with the user's own lock flags (the engine marks every kept part locked).
    pub fn merge_renest(&self, before: &Solution, mut after: Solution) -> Solution {
        for g in &mut after.groups {
            let mine: Vec<(u64, Pose)> = before
                .groups
                .iter()
                .filter(|b| b.group == g.group)
                .flat_map(|b| &b.sheets)
                .flat_map(|s| &s.placements)
                .filter(|p| p.locked)
                .map(|p| (p.item, p.pose))
                .collect();
            for p in g.sheets.iter_mut().flat_map(|s| &mut s.placements) {
                p.locked = mine.contains(&(p.item, p.pose));
            }
        }
        after
    }

    /// Snaps a measuring point to the nearest outline corner, else the nearest outline point, of the
    /// parts on a sheet within `radius` mm (sheet coordinates).
    pub fn measure_snap(&self, layout: &SheetLayout, p: P2, radius: f64) -> P2 {
        let mut corner: Option<(f64, P2)> = None;
        let mut edge: Option<(f64, P2)> = None;
        for (item, t) in sheet_parts(layout) {
            let Some(g) = self.geometry.get(item).and_then(|g| g.transform(&t)) else {
                continue;
            };
            let near = g.bbox().grow(radius);
            if !near.contains(p) {
                continue;
            }
            for c in g
                .islands
                .iter()
                .flat_map(|i| std::iter::once(&i.outer).chain(&i.holes))
            {
                for e in &c.edges {
                    let v = e.start();
                    let d = v.dist(p);
                    if d <= radius && corner.is_none_or(|b| d < b.0) {
                        corner = Some((d, v));
                    }
                    if e.distance_to(p) <= radius {
                        for k in 0..=200 {
                            let q = e.point_at(f64::from(k) / 200.0);
                            let d = q.dist(p);
                            if d <= radius && edge.is_none_or(|b| d < b.0) {
                                edge = Some((d, q));
                            }
                        }
                    }
                }
            }
        }
        corner.or(edge).map_or(p, |b| b.1)
    }

    /// Smallest distance between the outlines of two placed parts, mm.
    pub fn gap(&self, sol: &Solution, a: PlacementRef, b: PlacementRef) -> EditResult<f64> {
        let edges = |r: PlacementRef| -> EditResult<Vec<nest_geom::Edge>> {
            let p = Self::placement(sol, r)?;
            let g = self
                .geometry
                .get(p.item as usize)
                .and_then(|g| g.transform(&p.pose.affine()))
                .ok_or(EditError::Missing)?;
            Ok(g.islands.into_iter().flat_map(|i| i.outer.edges).collect())
        };
        Ok(nest_geom::dist::edges_distance(&edges(a)?, &edges(b)?, 0.0))
    }
}
