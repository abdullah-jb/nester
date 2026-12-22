//! Commands and undo/redo (PLAN §11.7).
//!
//! Every change to the open job or its nest result is a [`Command`]. `apply` records what it replaces
//! inside the command, so `revert` restores the exact previous state and a later `apply` (redo) gives
//! the same result again. [`History`] keeps the done and undone commands, merges the steps of one drag
//! into a single entry, and can jump to any entry (history panel).
//!
//! Library operations are not commands: they use revisions and archiving (§11.7).

use crate::project::{GrainChoice, Job, JobItem};
use crate::settings::Rotation;
use nest_engine::model::Placement;
use nest_engine::solution::Solution;
use nest_geom::Pose;

/// What the user edits: the open job and the nest result shown on the canvas. Item ids in the solution
/// are indices into `job.items` (as produced by [`crate::project::Job::plan`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    /// The job.
    pub job: Job,
    /// The current nest result, if any.
    pub solution: Option<Solution>,
    /// Which run the result came from (0 = none or unknown), so that undo brings back the right
    /// frozen inputs with the right layout. Not stored in recovery files.
    pub run: u64,
}

/// One field of a job item (job table edits and item overrides).
#[derive(Clone, Debug, PartialEq)]
pub enum ItemEdit {
    /// Name.
    Name(String),
    /// Required quantity.
    Qty(u32),
    /// Priority.
    Priority(i32),
    /// Material label override.
    Material(Option<String>),
    /// Rotation override.
    Rotation(Option<Rotation>),
    /// Grain lock.
    Grain(GrainChoice),
    /// Mirroring allowed.
    Mirror(bool),
    /// Excluded from nesting.
    Skip(bool),
}

impl ItemEdit {
    /// Whether applying this edit would change the item.
    pub fn changes(&self, it: &JobItem) -> bool {
        let mut after = it.clone();
        self.swap_into(&mut after);
        after != *it
    }

    fn swap_into(&self, it: &mut JobItem) -> ItemEdit {
        match self {
            ItemEdit::Name(v) => ItemEdit::Name(std::mem::replace(&mut it.name, v.clone())),
            ItemEdit::Qty(v) => ItemEdit::Qty(std::mem::replace(&mut it.qty, (*v).max(1))),
            ItemEdit::Priority(v) => ItemEdit::Priority(std::mem::replace(&mut it.priority, *v)),
            ItemEdit::Material(v) => {
                ItemEdit::Material(std::mem::replace(&mut it.material, v.clone()))
            }
            ItemEdit::Rotation(v) => ItemEdit::Rotation(std::mem::replace(&mut it.rotation, *v)),
            ItemEdit::Grain(v) => ItemEdit::Grain(std::mem::replace(&mut it.grain, *v)),
            ItemEdit::Mirror(v) => ItemEdit::Mirror(std::mem::replace(&mut it.mirror, *v)),
            ItemEdit::Skip(v) => ItemEdit::Skip(std::mem::replace(&mut it.skip, *v)),
        }
    }
}

/// Address of a top-level placement in the solution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlacementRef {
    /// Group index in `solution.groups`.
    pub group: usize,
    /// Sheet layout index in the group.
    pub sheet: usize,
    /// Placement index on the sheet.
    pub index: usize,
}

/// A command could not be applied (its target does not exist). The document is unchanged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// No item with this id.
    #[error("no item {0}")]
    NoItem(u64),
    /// No such placement, or no nest result.
    #[error("no placement {0:?}")]
    NoPlacement(PlacementRef),
    /// Nothing to undo or redo, or no such history entry.
    #[error("nothing to do")]
    Nothing,
}

/// An undoable change. Fields named `old…` are filled by `apply` and used by `revert`.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Edit one field of an item.
    SetItem {
        /// Item.
        uid: u64,
        /// New value.
        edit: ItemEdit,
        /// Previous value.
        old: Option<ItemEdit>,
    },
    /// Append items to the job (their uids come from `Job::next_uid`).
    AddItems {
        /// Items.
        items: Vec<JobItem>,
    },
    /// Remove items; their placements leave the nest result.
    RemoveItems {
        /// Items.
        uids: Vec<u64>,
        /// Removed items with their former index.
        old_items: Vec<(usize, JobItem)>,
        /// Former nest result.
        old_solution: Option<Option<Solution>>,
    },
    /// Move an item to another row of the job table.
    MoveItem {
        /// Item.
        uid: u64,
        /// New row.
        to: usize,
        /// Former row.
        old: Option<usize>,
    },
    /// Change job-level settings (material, sheet, spacing, rotation, quality…); items are kept.
    SetJob {
        /// Job with the new settings (its items are ignored).
        job: Box<Job>,
        /// Former settings.
        old: Option<Box<Job>>,
    },
    /// Move, rotate or mirror one placement. Steps with the same `drag` id merge into one entry.
    SetPose {
        /// Placement.
        at: PlacementRef,
        /// New pose.
        pose: Pose,
        /// Drag gesture id (`None` = a single step such as a typed angle).
        drag: Option<u64>,
        /// Former pose.
        old: Option<Pose>,
    },
    /// Lock or unlock placements.
    SetLocked {
        /// Placements.
        at: Vec<PlacementRef>,
        /// New state.
        locked: bool,
        /// Former states.
        old: Vec<bool>,
    },
    /// Remove placements from the sheets (they become unplaced).
    RemovePlacements {
        /// Placements.
        at: Vec<PlacementRef>,
        /// Former nest result.
        old: Option<Solution>,
    },
    /// Several commands as one history entry (e.g. a batch edit of the job table).
    Batch {
        /// Commands, applied in order.
        commands: Vec<Command>,
    },
    /// A manual edit of the layout ([`crate::edit`]): move, rotate, swap, sheet operations…
    EditResult {
        /// The edited layout.
        solution: Box<Solution>,
        /// i18n key of the history label.
        label: &'static str,
        /// Former layout.
        old: Option<Box<Solution>>,
    },
    /// Apply a nest result (from a run or Improve), replacing the current one.
    ApplyResult {
        /// The result (`None` clears it).
        solution: Option<Box<Solution>>,
        /// [`Doc::run`] of the new result.
        run: u64,
        /// Former result and run.
        old: Option<(Option<Solution>, u64)>,
    },
}

fn item_mut(job: &mut Job, uid: u64) -> Result<&mut JobItem, CommandError> {
    job.items
        .iter_mut()
        .find(|i| i.uid == uid)
        .ok_or(CommandError::NoItem(uid))
}

fn placement_mut(
    sol: &mut Option<Solution>,
    at: PlacementRef,
) -> Result<&mut Placement, CommandError> {
    sol.as_mut()
        .and_then(|s| s.groups.get_mut(at.group))
        .and_then(|g| g.sheets.get_mut(at.sheet))
        .and_then(|s| s.placements.get_mut(at.index))
        .ok_or(CommandError::NoPlacement(at))
}

/// Removes the placements of the given item indices and renumbers the rest (items above a removed
/// index move down).
fn drop_items(sol: &mut Solution, removed: &[usize], rows: usize) {
    let from: Vec<u64> = (0..rows as u64).collect();
    let to: Vec<u64> = from
        .iter()
        .copied()
        .filter(|i| !removed.contains(&(*i as usize)))
        .collect();
    align_solution(sol, &from, &to);
}

impl Command {
    /// Applies the command, recording what it replaces. On error the document is unchanged.
    pub fn apply(&mut self, doc: &mut Doc) -> Result<(), CommandError> {
        match self {
            Command::SetItem { uid, edit, old } => {
                let it = item_mut(&mut doc.job, *uid)?;
                *old = Some(edit.swap_into(it));
            }
            Command::AddItems { items } => doc.job.items.extend(items.iter().cloned()),
            Command::RemoveItems {
                uids,
                old_items,
                old_solution,
            } => {
                let mut idx: Vec<usize> = uids
                    .iter()
                    .map(|u| {
                        doc.job
                            .items
                            .iter()
                            .position(|i| i.uid == *u)
                            .ok_or(CommandError::NoItem(*u))
                    })
                    .collect::<Result<_, _>>()?;
                idx.sort_unstable();
                idx.dedup();
                *old_solution = Some(doc.solution.clone());
                if let Some(s) = doc.solution.as_mut() {
                    drop_items(s, &idx, doc.job.items.len());
                }
                old_items.clear();
                for &i in idx.iter().rev() {
                    old_items.push((i, doc.job.items.remove(i)));
                }
                old_items.reverse();
            }
            Command::MoveItem { uid, to, old } => {
                let from = doc
                    .job
                    .items
                    .iter()
                    .position(|i| i.uid == *uid)
                    .ok_or(CommandError::NoItem(*uid))?;
                // item ids in the solution are indices: moving a row would mislabel placements, so
                // the solution is remapped together with the rows
                let it = doc.job.items.remove(from);
                let to_i = (*to).min(doc.job.items.len());
                doc.job.items.insert(to_i, it);
                if let Some(s) = doc.solution.as_mut() {
                    remap_move(s, from, to_i);
                }
                *old = Some(from);
                *to = to_i;
            }
            Command::SetJob { job, old } => {
                let mut prev = doc.job.clone();
                prev.items.clear();
                doc.job.set_settings_from(job);
                *old = Some(Box::new(prev));
            }
            Command::SetPose { at, pose, old, .. } => {
                let p = placement_mut(&mut doc.solution, *at)?;
                *old = Some(std::mem::replace(&mut p.pose, *pose));
            }
            Command::SetLocked { at, locked, old } => {
                for a in at.iter() {
                    placement_mut(&mut doc.solution, *a)?;
                }
                old.clear();
                for a in at.iter() {
                    let p = placement_mut(&mut doc.solution, *a)?;
                    old.push(std::mem::replace(&mut p.locked, *locked));
                }
            }
            Command::RemovePlacements { at, old } => {
                for a in at.iter() {
                    placement_mut(&mut doc.solution, *a)?;
                }
                *old = doc.solution.clone();
                if let Some(s) = doc.solution.as_mut() {
                    remove_placements(s, at);
                }
            }
            Command::Batch { commands } => {
                for i in 0..commands.len() {
                    if let Err(e) = commands[i].apply(doc) {
                        for c in commands[..i].iter().rev() {
                            c.revert(doc);
                        }
                        return Err(e);
                    }
                }
            }
            Command::EditResult { solution, old, .. } => {
                let current = doc.solution.as_mut().ok_or(CommandError::Nothing)?;
                *old = Some(Box::new(std::mem::replace(current, (**solution).clone())));
            }
            Command::ApplyResult { solution, run, old } => {
                let prev = std::mem::replace(&mut doc.solution, solution.as_deref().cloned());
                *old = Some((prev, std::mem::replace(&mut doc.run, *run)));
            }
        }
        Ok(())
    }

    /// Restores the state before the last `apply`.
    pub fn revert(&self, doc: &mut Doc) {
        match self {
            Command::SetItem { uid, old, .. } => {
                if let (Some(o), Ok(it)) = (old, item_mut(&mut doc.job, *uid)) {
                    o.swap_into(it);
                }
            }
            Command::AddItems { items } => {
                let n = items.len().min(doc.job.items.len());
                doc.job.items.truncate(doc.job.items.len() - n);
            }
            Command::RemoveItems {
                old_items,
                old_solution,
                ..
            } => {
                for (i, it) in old_items {
                    let i = (*i).min(doc.job.items.len());
                    doc.job.items.insert(i, it.clone());
                }
                if let Some(s) = old_solution {
                    doc.solution = s.clone();
                }
            }
            Command::MoveItem { to, old, .. } => {
                if let Some(from) = *old
                    && *to < doc.job.items.len()
                {
                    let it = doc.job.items.remove(*to);
                    doc.job.items.insert(from.min(doc.job.items.len()), it);
                    if let Some(s) = doc.solution.as_mut() {
                        remap_move(s, *to, from);
                    }
                }
            }
            Command::SetJob { old, .. } => {
                if let Some(o) = old {
                    doc.job.set_settings_from(o);
                }
            }
            Command::SetPose { at, old, .. } => {
                if let (Some(o), Ok(p)) = (old, placement_mut(&mut doc.solution, *at)) {
                    p.pose = *o;
                }
            }
            Command::SetLocked { at, old, .. } => {
                // reverse order: a placement listed twice gets its first recorded state back
                for (a, o) in at.iter().zip(old).rev() {
                    if let Ok(p) = placement_mut(&mut doc.solution, *a) {
                        p.locked = *o;
                    }
                }
            }
            Command::RemovePlacements { old, .. } => {
                if old.is_some() {
                    doc.solution = old.clone();
                }
            }
            Command::Batch { commands } => {
                for c in commands.iter().rev() {
                    c.revert(doc);
                }
            }
            Command::EditResult { old, .. } => {
                if let Some(o) = old {
                    doc.solution = Some((**o).clone());
                }
            }
            Command::ApplyResult { old, .. } => {
                if let Some((solution, run)) = old {
                    doc.solution = solution.clone();
                    doc.run = *run;
                }
            }
        }
    }

    /// i18n key of the history label.
    pub fn label_key(&self) -> &'static str {
        match self {
            Command::SetItem { edit, .. } => match edit {
                ItemEdit::Name(_) => "cmd-rename-item",
                ItemEdit::Qty(_) => "cmd-set-qty",
                ItemEdit::Priority(_) => "cmd-set-priority",
                ItemEdit::Material(_) => "cmd-set-material",
                ItemEdit::Rotation(_) => "cmd-set-rotation",
                ItemEdit::Grain(_) => "cmd-set-grain",
                ItemEdit::Mirror(_) => "cmd-set-mirror",
                ItemEdit::Skip(_) => "cmd-set-skip",
            },
            Command::AddItems { .. } => "cmd-add-items",
            Command::RemoveItems { .. } => "cmd-remove-items",
            Command::MoveItem { .. } => "cmd-move-item",
            Command::SetJob { .. } => "cmd-job-settings",
            Command::SetPose { .. } => "cmd-move-part",
            Command::SetLocked { locked: true, .. } => "cmd-lock",
            Command::SetLocked { locked: false, .. } => "cmd-unlock",
            Command::RemovePlacements { .. } => "cmd-remove-parts",
            Command::Batch { .. } => "cmd-batch",
            Command::EditResult { label, .. } => label,
            Command::ApplyResult { .. } => "cmd-apply-result",
        }
    }

    /// Merges `next` (already applied) into `self` when both are steps of the same drag of the same
    /// placement: `self` keeps its old pose and takes the new one.
    fn merge(&mut self, next: &Command) -> bool {
        match (self, next) {
            (
                Command::SetPose {
                    at,
                    pose,
                    drag: Some(d),
                    ..
                },
                Command::SetPose {
                    at: at2,
                    pose: pose2,
                    drag: Some(d2),
                    ..
                },
            ) if d == d2 && at == at2 => {
                *pose = *pose2;
                true
            }
            _ => false,
        }
    }
}

/// Rewrites a result whose item indices refer to the rows `from` (item uids) so that they refer to the
/// rows `to`: placements of items that are gone are dropped. Used when the job table changed while a
/// run was in progress.
pub fn align_solution(sol: &mut Solution, from: &[u64], to: &[u64]) {
    let new_index: Vec<Option<u64>> = from
        .iter()
        .map(|uid| to.iter().position(|u| u == uid).map(|i| i as u64))
        .collect();
    let map = |id: u64| new_index.get(id as usize).copied().flatten();
    fn fix(p: &mut Placement, map: &dyn Fn(u64) -> Option<u64>) -> bool {
        if p.filler {
            return true;
        }
        if p.children.is_empty() {
            match map(p.item) {
                Some(n) => {
                    p.item = n;
                    true
                }
                None => false,
            }
        } else {
            p.children.retain_mut(|c| fix(c, map));
            if let Some(n) = map(p.item) {
                p.item = n;
            }
            !p.children.is_empty()
        }
    }
    for g in &mut sol.groups {
        for s in &mut g.sheets {
            s.placements.retain_mut(|p| fix(p, &map));
        }
        // filler alone does not keep a sheet
        g.sheets.retain(|s| s.placements.iter().any(|p| !p.filler));
        g.unplaced.retain_mut(|u| match map(u.item) {
            Some(n) => {
                u.item = n;
                true
            }
            None => false,
        });
    }
}

fn remap_move(sol: &mut Solution, from: usize, to: usize) {
    let map = |id: u64| -> u64 {
        let i = id as usize;
        let n = if i == from {
            to
        } else if from < to && i > from && i <= to {
            i - 1
        } else if to < from && i >= to && i < from {
            i + 1
        } else {
            i
        };
        n as u64
    };
    fn fix(p: &mut Placement, map: &dyn Fn(u64) -> u64) {
        p.item = map(p.item);
        for c in &mut p.children {
            fix(c, map);
        }
    }
    for g in &mut sol.groups {
        for s in &mut g.sheets {
            for p in &mut s.placements {
                fix(p, &map);
            }
        }
        for u in &mut g.unplaced {
            u.item = map(u.item);
        }
    }
}

fn remove_placements(sol: &mut Solution, at: &[PlacementRef]) {
    let mut at = at.to_vec();
    at.sort_unstable();
    at.dedup();
    for a in at.iter().rev() {
        let Some(g) = sol.groups.get_mut(a.group) else {
            continue;
        };
        let Some(s) = g.sheets.get_mut(a.sheet) else {
            continue;
        };
        if a.index < s.placements.len() {
            let p = s.placements.remove(a.index);
            let repeat = s.repeat;
            if p.filler {
                continue;
            }
            for item in leaves(&p) {
                match g.unplaced.iter_mut().find(|u| {
                    u.item == item && u.reason == nest_engine::problem::UnplacedReason::SearchEnded
                }) {
                    Some(u) => u.count += repeat,
                    None => g.unplaced.push(nest_engine::solution::Unplaced {
                        item,
                        count: repeat,
                        reason: nest_engine::problem::UnplacedReason::SearchEnded,
                    }),
                }
            }
        }
    }
}

fn leaves(p: &Placement) -> Vec<u64> {
    if p.children.is_empty() {
        vec![p.item]
    } else {
        p.children.iter().flat_map(leaves).collect()
    }
}

/// One entry of the history.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The command (with its recorded old values).
    pub command: Command,
}

/// Undo/redo history.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    done: Vec<Entry>,
    undone: Vec<Entry>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        History::new(500)
    }
}

impl History {
    /// An empty history keeping at most `limit` entries (oldest dropped first).
    pub fn new(limit: usize) -> History {
        History {
            done: Vec::new(),
            undone: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Applies a command and records it. Clears the redo list. A drag step merges into the previous
    /// entry of the same drag.
    pub fn execute(&mut self, doc: &mut Doc, mut cmd: Command) -> Result<(), CommandError> {
        cmd.apply(doc)?;
        self.undone.clear();
        if let Some(top) = self.done.last_mut()
            && top.command.merge(&cmd)
        {
            return Ok(());
        }
        self.done.push(Entry { command: cmd });
        if self.done.len() > self.limit {
            let extra = self.done.len() - self.limit;
            self.done.drain(..extra);
        }
        Ok(())
    }

    /// Undoes the last command.
    pub fn undo(&mut self, doc: &mut Doc) -> Result<(), CommandError> {
        let e = self.done.pop().ok_or(CommandError::Nothing)?;
        e.command.revert(doc);
        self.undone.push(e);
        Ok(())
    }

    /// Redoes the last undone command.
    pub fn redo(&mut self, doc: &mut Doc) -> Result<(), CommandError> {
        let mut e = self.undone.pop().ok_or(CommandError::Nothing)?;
        match e.command.apply(doc) {
            Ok(()) => {
                self.done.push(e);
                Ok(())
            }
            Err(err) => {
                self.undone.push(e);
                Err(err)
            }
        }
    }

    /// Jumps so that exactly `n` commands are done (history panel click; 0 = before the first).
    pub fn jump_to(&mut self, doc: &mut Doc, n: usize) -> Result<(), CommandError> {
        if n > self.done.len() + self.undone.len() {
            return Err(CommandError::Nothing);
        }
        while self.done.len() > n {
            self.undo(doc)?;
        }
        while self.done.len() < n {
            self.redo(doc)?;
        }
        Ok(())
    }

    /// Labels (i18n keys) of done then undone entries, oldest first, and how many are done.
    pub fn labels(&self) -> (Vec<&'static str>, usize) {
        let mut v: Vec<&'static str> = self.done.iter().map(|e| e.command.label_key()).collect();
        v.extend(self.undone.iter().rev().map(|e| e.command.label_key()));
        (v, self.done.len())
    }

    /// Can undo.
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Can redo.
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Forgets everything (e.g. another job opened).
    pub fn clear(&mut self) {
        self.done.clear();
        self.undone.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::SheetSize;
    use crate::settings::AppSettings;
    use nest_engine::problem::UnplacedReason;
    use nest_engine::solution::{GroupSolution, SheetLayout, Stats, Unplaced};
    use nest_geom::{Contour, Edge, Island, P2, PartGeometry};
    use proptest::prelude::*;

    fn rect(w: f64, h: f64) -> PartGeometry {
        let p = |x, y| P2 { x, y };
        let pts = [p(0.0, 0.0), p(w, 0.0), p(w, h), p(0.0, h)];
        PartGeometry {
            islands: vec![Island {
                outer: Contour::new(
                    (0..4)
                        .map(|i| Edge::Line {
                            a: pts[i],
                            b: pts[(i + 1) % 4],
                        })
                        .collect(),
                ),
                holes: vec![],
            }],
            ..PartGeometry::default()
        }
    }

    fn doc(n: usize) -> Doc {
        let mut job = Job::new(&AppSettings::default());
        for i in 0..n {
            let uid = job.next_uid();
            let it = JobItem::new(
                uid,
                &format!("p{i}"),
                "f.dxf",
                &rect(10.0 + i as f64, 5.0),
                2,
                2,
                true,
            )
            .unwrap();
            job.items.push(it);
        }
        let pl = |item: u64, x: i64| Placement {
            item,
            pose: Pose {
                x,
                y: 0,
                rot: 0,
                mirror: false,
            },
            locked: false,
            filler: false,
            children: vec![],
        };
        let sheets = (0..2)
            .map(|s| SheetLayout {
                spec: 1,
                repeat: 1 + s,
                placements: (0..n as u64)
                    .map(|i| pl(i, i as i64 * 20_000))
                    .chain([Placement {
                        item: 0,
                        pose: Pose::default(),
                        locked: false,
                        filler: false,
                        children: vec![pl(0, 1), pl((n as u64).saturating_sub(1), 2)],
                    }])
                    .collect(),
                used_length: 100.0,
                remnant: None,
            })
            .collect();
        Doc {
            job,
            run: 1,
            solution: Some(Solution {
                groups: vec![GroupSolution {
                    group: 1,
                    sheets,
                    unplaced: vec![Unplaced {
                        item: (n as u64).saturating_sub(1),
                        count: 1,
                        reason: UnplacedReason::NoSheetsLeft,
                    }],
                    stats: Stats::default(),
                }],
                seed: 1,
            }),
        }
    }

    /// A random command valid or not for `d` (invalid ones must leave `d` untouched).
    fn random_command(d: &mut Doc, r: &mut u64) -> Command {
        let mut next = |m: usize| -> usize {
            *r ^= *r << 13;
            *r ^= *r >> 7;
            *r ^= *r << 17;
            (*r % m.max(1) as u64) as usize
        };
        let n = d.job.items.len();
        let uid = if n > 0 && next(10) > 0 {
            d.job.items[next(n)].uid
        } else {
            9999
        };
        let pref = |next: &mut dyn FnMut(usize) -> usize, d: &Doc| -> PlacementRef {
            let sheets = d
                .solution
                .as_ref()
                .map_or(0, |s| s.groups.first().map_or(0, |g| g.sheets.len()));
            let sheet = next(sheets + 1);
            let len = d
                .solution
                .as_ref()
                .and_then(|s| s.groups.first())
                .and_then(|g| g.sheets.get(sheet))
                .map_or(1, |s| s.placements.len() + 1);
            PlacementRef {
                group: 0,
                sheet,
                index: next(len),
            }
        };
        match next(12) {
            0 => Command::SetItem {
                uid,
                edit: ItemEdit::Qty(next(50) as u32),
                old: None,
            },
            1 => Command::SetItem {
                uid,
                edit: ItemEdit::Rotation(Some(Rotation::Step5)),
                old: None,
            },
            2 => Command::SetItem {
                uid,
                edit: ItemEdit::Material(Some("Steel 3 mm".into())),
                old: None,
            },
            3 => {
                let new_uid = d.job.next_uid();
                let it =
                    JobItem::new(new_uid, "new", "x.dxf", &rect(7.0, 7.0), 3, 4, true).unwrap();
                Command::AddItems { items: vec![it] }
            }
            4 => Command::RemoveItems {
                uids: vec![uid],
                old_items: vec![],
                old_solution: None,
            },
            5 => Command::MoveItem {
                uid,
                to: next(n + 2),
                old: None,
            },
            6 => {
                let mut j = d.job.clone();
                j.sheet = SheetSize {
                    length_mm: 1000.0 + next(5000) as f64,
                    width_mm: 1000.0,
                };
                j.spacing = Some(next(5) as f64);
                Command::SetJob {
                    job: Box::new(j),
                    old: None,
                }
            }
            7 => Command::SetPose {
                at: pref(&mut next, d),
                pose: Pose {
                    x: next(1000) as i64,
                    y: 3,
                    rot: 90_000,
                    mirror: next(2) == 1,
                },
                drag: Some(next(3) as u64),
                old: None,
            },
            8 => Command::SetLocked {
                at: vec![pref(&mut next, d), pref(&mut next, d)],
                locked: next(2) == 1,
                old: vec![],
            },
            9 => Command::RemovePlacements {
                at: vec![pref(&mut next, d)],
                old: None,
            },
            10 => Command::ApplyResult {
                run: next(5) as u64,
                solution: if next(3) == 0 {
                    None
                } else {
                    doc(3).solution.map(Box::new)
                },
                old: None,
            },
            _ => Command::SetItem {
                uid,
                edit: ItemEdit::Skip(true),
                old: None,
            },
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// For every command: apply then revert restores the state, and a failed apply changes nothing.
        /// Undo of the whole history gives the start state; redo of all gives the end state.
        #[test]
        fn apply_then_revert_restores(seed in 1u64..u64::MAX, items in 0usize..6) {
            let mut d = doc(items);
            let start = d.clone();
            let mut h = History::new(10_000);
            let mut r = seed;
            for _ in 0..60 {
                let mut cmd = random_command(&mut d, &mut r);
                let before = d.clone();
                let mut probe = cmd.clone();
                let mut trial = d.clone();
                match probe.apply(&mut trial) {
                    Ok(()) => {
                        probe.revert(&mut trial);
                        prop_assert_eq!(&trial, &before, "revert of {:?}", cmd);
                        // the id counter may advance, nothing else
                        h.execute(&mut d, cmd.clone()).unwrap();
                    }
                    Err(_) => {
                        prop_assert_eq!(&trial, &before, "failed apply changed state");
                        prop_assert!(cmd.apply(&mut d).is_err());
                    }
                }
            }
            let end = d.clone();
            let n = h.labels().1;
            h.jump_to(&mut d, 0).unwrap();
            prop_assert_eq!(&d.solution, &start.solution);
            prop_assert_eq!(&d.job.items, &start.job.items);
            h.jump_to(&mut d, n).unwrap();
            prop_assert_eq!(&d, &end);
        }
    }

    #[test]
    fn drag_steps_merge_into_one_entry() {
        let mut d = doc(3);
        let mut h = History::default();
        let at = PlacementRef {
            group: 0,
            sheet: 0,
            index: 1,
        };
        let start = d.clone();
        for x in 1..=20 {
            h.execute(
                &mut d,
                Command::SetPose {
                    at,
                    pose: Pose {
                        x: x * 1000,
                        y: 0,
                        rot: 0,
                        mirror: false,
                    },
                    drag: Some(7),
                    old: None,
                },
            )
            .unwrap();
        }
        // a new drag of the same part is a new entry
        h.execute(
            &mut d,
            Command::SetPose {
                at,
                pose: Pose::default(),
                drag: Some(8),
                old: None,
            },
        )
        .unwrap();
        assert_eq!(h.labels().0, vec!["cmd-move-part", "cmd-move-part"]);
        h.undo(&mut d).unwrap();
        let p = &d.solution.as_ref().unwrap().groups[0].sheets[0].placements[1];
        assert_eq!(p.pose.x, 20_000);
        h.undo(&mut d).unwrap();
        assert_eq!(d, start);
        assert!(h.undo(&mut d).is_err());
        h.redo(&mut d).unwrap();
        assert_eq!(
            d.solution.as_ref().unwrap().groups[0].sheets[0].placements[1]
                .pose
                .x,
            20_000
        );
        assert!(h.can_redo());
        // a new command clears the redo list
        let uid = d.job.items[0].uid;
        h.execute(
            &mut d,
            Command::SetItem {
                uid,
                edit: ItemEdit::Qty(9),
                old: None,
            },
        )
        .unwrap();
        assert!(!h.can_redo());
    }

    #[test]
    fn removing_an_item_renumbers_placements() {
        let mut d = doc(3);
        let uid = d.job.items[1].uid;
        let mut h = History::default();
        let before = d.clone();
        h.execute(
            &mut d,
            Command::RemoveItems {
                uids: vec![uid],
                old_items: vec![],
                old_solution: None,
            },
        )
        .unwrap();
        let s = d.solution.as_ref().unwrap();
        let items: Vec<u64> = s.groups[0].sheets[0]
            .placements
            .iter()
            .map(|p| p.item)
            .collect();
        // item 1 gone, item 2 is now 1; the pair (0, 2) became (0, 1)
        assert_eq!(&items[..2], &[0, 1]);
        assert_eq!(s.groups[0].unplaced[0].item, 1);
        assert_eq!(d.job.items.len(), 2);
        h.undo(&mut d).unwrap();
        assert_eq!(d, before);
    }

    #[test]
    fn removed_placements_become_unplaced_with_repeats() {
        let mut d = doc(2);
        let mut h = History::default();
        h.execute(
            &mut d,
            Command::RemovePlacements {
                at: vec![PlacementRef {
                    group: 0,
                    sheet: 1,
                    index: 0,
                }],
                old: None,
            },
        )
        .unwrap();
        let g = &d.solution.as_ref().unwrap().groups[0];
        let u = g.unplaced.iter().find(|u| u.item == 0).unwrap();
        assert_eq!(u.count, 2, "sheet 1 is cut twice");
        assert_eq!(h.labels().0, vec!["cmd-remove-parts"]);
    }
}
