//! Manual editing state of the canvas (PLAN §11.4): selection, dragging with live collision and
//! snapping, the measure tool and the edit commands. It reads the current result and returns the new
//! one; the app records that as one undoable step.

use crate::scene::Scene;
use nest_core::commands::PlacementRef;
use nest_core::edit::{EditError, Editor, SheetIndex};
use nest_core::settings::EditSettings;
use nest_engine::collide::Dir;
use nest_engine::solution::Solution;
use nest_geom::orig::BBox;
use nest_geom::{IP, P2, Um};
use std::collections::BTreeSet;

/// Radius searched by the magnetic drop, µm.
const DROP_RADIUS: Um = 500_000;

/// An edit asked for by a key, a button or the context panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EditCmd {
    /// Arrow keys: direction and step factor (10 with Shift, 0.1 with Ctrl).
    Nudge(Dir, f64),
    /// `Alt+Arrow`.
    Push(Dir),
    /// `R` (+1) / `Shift+R` (−1); `true` = Alt override of the rotation rules.
    Rotate(i8, bool),
    /// Typed angle, degrees CCW.
    RotateBy(f64, bool),
    /// `M`.
    Mirror(bool),
    /// `L`.
    ToggleLock,
    /// Lock or unlock every part of the sheet of the selection (or the given scene sheet).
    LockSheet(usize, bool),
    /// `Del`.
    Remove,
    /// `C`.
    Compact,
    /// `S`.
    Swap,
    /// Move the selection to a scene sheet.
    MoveToSheet(usize),
    /// Put one unplaced instance on a scene sheet.
    Add(usize, u64),
    /// Append an empty sheet to the group of a scene sheet.
    AddSheet(usize),
}

/// What an input did.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Only the selection or an overlay changed.
    None,
    /// A new result; `label` is the history entry's i18n key.
    Apply(Box<Solution>, &'static str),
    /// The edit was refused; the key explains why.
    Refused(&'static str),
}

/// A drag of the selection.
struct Drag {
    start: P2,
    index: SheetIndex,
    at: Vec<PlacementRef>,
    moving: Vec<usize>,
    offset: (Um, Um),
    colliding: BTreeSet<usize>,
    pointer: P2,
}

/// The measure tool: first point, second point (follows the pointer until clicked).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measure {
    pub a: Option<P2>,
    pub b: Option<P2>,
    pub done: bool,
}

/// Inputs shared by every operation.
pub struct Ctx<'a> {
    pub editor: &'a Editor,
    pub solution: &'a Solution,
    pub scene: &'a Scene,
    pub settings: &'a EditSettings,
    /// Canvas zoom, pixels per mm.
    pub zoom: f64,
}

/// Selection and tools.
#[derive(Default)]
pub struct EditState {
    pub selected: BTreeSet<PlacementRef>,
    drag: Option<Drag>,
    pub measure: Option<Measure>,
}

/// (group, sheet) of every scene sheet, in the order the scene draws them.
pub fn sheet_refs(solution: &Solution) -> Vec<(usize, usize)> {
    solution
        .groups
        .iter()
        .enumerate()
        .flat_map(|(g, gs)| (0..gs.sheets.len()).map(move |s| (g, s)))
        .collect()
}

/// The placement drawn as scene part `part`.
pub fn part_ref(solution: &Solution, scene: &Scene, part: usize) -> Option<PlacementRef> {
    let sheet = scene.parts.get(part)?.sheet?;
    let index = scene.parts[..part]
        .iter()
        .filter(|p| p.sheet == Some(sheet))
        .count();
    let &(group, s) = sheet_refs(solution).get(sheet)?;
    Some(PlacementRef {
        group,
        sheet: s,
        index,
    })
}

/// The scene part drawing a placement.
pub fn scene_part(solution: &Solution, scene: &Scene, at: PlacementRef) -> Option<usize> {
    let sheet = sheet_refs(solution)
        .iter()
        .position(|&r| r == (at.group, at.sheet))?;
    scene
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.sheet == Some(sheet))
        .nth(at.index)
        .map(|(i, _)| i)
}

pub(crate) fn um(mm: f64) -> Um {
    (mm * 1000.0).round() as Um
}

pub(crate) fn refusal(e: &EditError) -> &'static str {
    match e {
        EditError::Missing => "edit-no-selection",
        EditError::Locked => "edit-locked",
        EditError::NotAllowed => "edit-not-allowed",
        EditError::NoRoom => "edit-no-room",
        EditError::OtherMaterial => "edit-other-material",
        EditError::Geom(_) => "edit-failed",
    }
}

fn outcome(r: Result<Solution, EditError>, label: &'static str) -> Outcome {
    match r {
        Ok(s) => Outcome::Apply(Box::new(s), label),
        Err(e) => Outcome::Refused(refusal(&e)),
    }
}

/// A turned or mirrored part that no longer fits where it is moves to the nearest free place
/// (magnetic drop). Without one it stays, shown red, and the check reports it.
fn settle(
    ctx: &Ctx,
    edited: Result<Solution, EditError>,
    sel: &[PlacementRef],
) -> Result<Solution, EditError> {
    let edited = edited?;
    if !ctx.settings.magnetic_drop {
        return Ok(edited);
    }
    // the split of a repeated sheet keeps the indices of the selection
    Ok(ctx
        .editor
        .drop_at(&edited, sel, (0, 0), true, DROP_RADIUS)
        .unwrap_or(edited))
}

impl EditState {
    /// Forgets the selection and any gesture (another result, undo, a new run).
    pub fn clear(&mut self) {
        self.selected.clear();
        self.drag = None;
        if self.measure.is_some() {
            self.measure = Some(Measure::default());
        }
    }

    /// The selected placements that still exist.
    fn selection(&self, solution: &Solution) -> Vec<PlacementRef> {
        self.selected
            .iter()
            .copied()
            .filter(|r| {
                solution
                    .groups
                    .get(r.group)
                    .and_then(|g| g.sheets.get(r.sheet))
                    .is_some_and(|s| r.index < s.placements.len())
            })
            .collect()
    }

    /// A click or the start of a drag on a part (`None` = empty space).
    pub fn click(&mut self, hit: Option<PlacementRef>, extend: bool) {
        match hit {
            Some(r) if extend => {
                if !self.selected.remove(&r) {
                    // a selection lives on one sheet
                    self.selected
                        .retain(|s| (s.group, s.sheet) == (r.group, r.sheet));
                    self.selected.insert(r);
                }
            }
            Some(r) => {
                if !self.selected.contains(&r) {
                    self.selected.clear();
                    self.selected.insert(r);
                }
            }
            None if !extend => self.selected.clear(),
            None => {}
        }
    }

    /// Box selection: the parts fully or partly inside, on the sheet where most of them are.
    pub fn box_select(&mut self, ctx: &Ctx, a: P2, b: P2, extend: bool) {
        let area = BBox::EMPTY.include(a).include(b);
        let hits: Vec<PlacementRef> = ctx
            .scene
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.bbox.intersects(&area))
            .filter_map(|(i, _)| part_ref(ctx.solution, ctx.scene, i))
            .collect();
        if !extend {
            self.selected.clear();
        }
        let sheet = self
            .selected
            .iter()
            .next()
            .map(|r| (r.group, r.sheet))
            .or_else(|| {
                hits.iter()
                    .max_by_key(|h| {
                        hits.iter()
                            .filter(|o| (o.group, o.sheet) == (h.group, h.sheet))
                            .count()
                    })
                    .map(|r| (r.group, r.sheet))
            });
        self.selected.extend(
            hits.into_iter()
                .filter(|r| Some((r.group, r.sheet)) == sheet),
        );
    }

    /// `Ctrl+A`: every part of the sheet of the selection, else of the given scene sheet.
    pub fn select_all(&mut self, ctx: &Ctx, scene_sheet: usize) {
        let at = self
            .selected
            .iter()
            .next()
            .map(|r| (r.group, r.sheet))
            .or_else(|| sheet_refs(ctx.solution).get(scene_sheet).copied());
        let Some((group, sheet)) = at else {
            return;
        };
        let n = ctx.solution.groups[group].sheets[sheet].placements.len();
        self.selected = (0..n)
            .map(|index| PlacementRef {
                group,
                sheet,
                index,
            })
            .collect();
    }

    /// Starts dragging the selection from a world point.
    pub fn drag_start(&mut self, ctx: &Ctx, at: P2) {
        let sel: Vec<PlacementRef> = self
            .selection(ctx.solution)
            .into_iter()
            .filter(|r| !ctx.solution.groups[r.group].sheets[r.sheet].placements[r.index].locked)
            .collect();
        let Some(first) = sel.first().copied() else {
            return;
        };
        let Ok(index) = ctx.editor.index(ctx.solution, first.group, first.sheet) else {
            return;
        };
        self.drag = Some(Drag {
            start: at,
            index,
            moving: sel.iter().map(|r| r.index).collect(),
            at: sel,
            offset: (0, 0),
            colliding: BTreeSet::new(),
            pointer: at,
        });
    }

    /// Follows the pointer; `free` (Alt) bypasses snapping and the collision overlay.
    pub fn drag_to(&mut self, ctx: &Ctx, to: P2, free: bool) {
        let Some(d) = &mut self.drag else {
            return;
        };
        d.pointer = to;
        let (mut dx, mut dy) = (um(to.x - d.start.x), um(to.y - d.start.y));
        if ctx.settings.snap && !free {
            let dist = um(f64::from(ctx.settings.snap_distance_px) / ctx.zoom.max(1e-6));
            (dx, dy) = d.index.snap(&d.moving, dx, dy, dist);
        }
        d.offset = (dx, dy);
        d.colliding = if ctx.settings.live_collision && !free {
            d.index.collisions(&d.moving, dx, dy).into_iter().collect()
        } else {
            BTreeSet::new()
        };
    }

    /// Ends the drag: on another sheet the parts move there; on their own sheet they are dropped.
    pub fn drag_end(&mut self, ctx: &Ctx, free: bool) -> Outcome {
        let Some(d) = self.drag.take() else {
            return Outcome::None;
        };
        if d.offset == (0, 0) {
            return Outcome::None;
        }
        let first = d.at[0];
        let target = ctx
            .scene
            .sheet_at(d.pointer)
            .and_then(|i| sheet_refs(ctx.solution).get(i).copied());
        if let Some((g, s)) = target
            && (g, s) != (first.group, first.sheet)
        {
            let r = ctx.editor.move_to_sheet(ctx.solution, &d.at, g, s);
            if r.is_ok() {
                self.selected.clear();
            }
            return outcome(r, "cmd-move-sheet");
        }
        // Alt: leave the part exactly where it was released, even over another one
        let r = if free {
            ctx.editor
                .translate(ctx.solution, &d.at, d.offset.0, d.offset.1)
        } else {
            ctx.editor.drop_at(
                ctx.solution,
                &d.at,
                d.offset,
                ctx.settings.magnetic_drop,
                DROP_RADIUS,
            )
        };
        outcome(r, "cmd-move-part")
    }

    /// Drops the gesture without changing anything (`Esc`).
    pub fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// Offset (mm) of the dragged parts and which of them collide, as scene parts.
    pub fn drag_view(&self, solution: &Solution, scene: &Scene) -> (P2, BTreeSet<usize>) {
        let Some(d) = &self.drag else {
            return (P2::new(0.0, 0.0), BTreeSet::new());
        };
        let bad =
            d.at.iter()
                .filter(|r| d.colliding.contains(&r.index))
                .filter_map(|&r| scene_part(solution, scene, r))
                .collect();
        (
            P2::new(d.offset.0 as f64 / 1000.0, d.offset.1 as f64 / 1000.0),
            bad,
        )
    }

    /// `D`: switches the measure tool on or off.
    pub fn toggle_measure(&mut self) {
        self.measure = match self.measure {
            Some(_) => None,
            None => Some(Measure::default()),
        };
    }

    /// A measuring point under the pointer (`click` fixes it); snaps to corners and edges unless `free`.
    pub fn measure_at(&mut self, ctx: &Ctx, world: P2, click: bool, free: bool) {
        let Some(m) = &mut self.measure else {
            return;
        };
        let mut p = world;
        if !free
            && let Some(i) = ctx.scene.sheet_at(world)
            && let Some(&(g, s)) = sheet_refs(ctx.solution).get(i)
        {
            let o = ctx.scene.sheets[i].origin;
            let radius = f64::from(ctx.settings.snap_distance_px) / ctx.zoom.max(1e-6);
            let local = ctx.editor.measure_snap(
                &ctx.solution.groups[g].sheets[s],
                P2::new(world.x - o.x, world.y - o.y),
                radius,
            );
            p = P2::new(local.x + o.x, local.y + o.y);
        }
        if click {
            if m.done || m.a.is_none() {
                *m = Measure {
                    a: Some(p),
                    b: None,
                    done: false,
                };
            } else {
                m.b = Some(p);
                m.done = true;
            }
        } else if !m.done && m.a.is_some() {
            m.b = Some(p);
        }
    }

    /// Runs an edit command on the selection.
    pub fn run(&mut self, ctx: &Ctx, cmd: EditCmd) -> Outcome {
        let sel = self.selection(ctx.solution);
        let ed = ctx.editor;
        let sol = ctx.solution;
        let respect = |alt: bool| ctx.settings.respect_rotation_rules && !alt;
        let sheet = |i: usize| sheet_refs(sol).get(i).copied();
        if sel.is_empty()
            && !matches!(
                cmd,
                EditCmd::Add(..) | EditCmd::AddSheet(_) | EditCmd::Compact | EditCmd::LockSheet(..)
            )
        {
            return Outcome::Refused("edit-no-selection");
        }
        match cmd {
            EditCmd::Nudge(dir, factor) => {
                let d = dir.step(IP::new(0, 0), um(ctx.settings.nudge_mm * factor));
                outcome(ed.translate(sol, &sel, d.x, d.y), "cmd-move-part")
            }
            EditCmd::Push(dir) => outcome(ed.push(sol, &sel, dir), "cmd-push"),
            EditCmd::Rotate(sign, alt) => {
                let delta = um(ctx.settings.rotate_step_deg) as i32 * i32::from(sign);
                let turned = ed.rotate(sol, &sel, delta, respect(alt), false);
                outcome(settle(ctx, turned, &sel), "cmd-rotate")
            }
            EditCmd::RotateBy(deg, alt) => {
                let delta = (deg * 1000.0).round() as i32;
                let turned = ed.rotate(sol, &sel, delta, respect(alt), true);
                outcome(settle(ctx, turned, &sel), "cmd-rotate")
            }
            EditCmd::Mirror(alt) => {
                let mirrored = ed.mirror(sol, &sel, respect(alt));
                outcome(settle(ctx, mirrored, &sel), "cmd-mirror")
            }
            EditCmd::ToggleLock => {
                let lock = sel
                    .iter()
                    .any(|r| !sol.groups[r.group].sheets[r.sheet].placements[r.index].locked);
                outcome(
                    ed.set_locked(sol, &sel, lock),
                    if lock { "cmd-lock" } else { "cmd-unlock" },
                )
            }
            EditCmd::LockSheet(i, lock) => {
                let Some((group, s)) = sheet(i) else {
                    return Outcome::None;
                };
                let all: Vec<PlacementRef> = (0..sol.groups[group].sheets[s].placements.len())
                    .map(|index| PlacementRef {
                        group,
                        sheet: s,
                        index,
                    })
                    .collect();
                outcome(
                    ed.set_locked(sol, &all, lock),
                    if lock { "cmd-lock" } else { "cmd-unlock" },
                )
            }
            EditCmd::Remove => {
                let r = ed.remove(sol, &sel);
                if r.is_ok() {
                    self.selected.clear();
                }
                outcome(r, "cmd-remove-parts")
            }
            EditCmd::Compact => {
                let at = sel.first().map(|r| (r.group, r.sheet)).or_else(|| sheet(0));
                match at {
                    Some((g, s)) => outcome(ed.compact(sol, g, s), "cmd-compact"),
                    None => Outcome::None,
                }
            }
            EditCmd::Swap => match sel[..] {
                [a, b] => outcome(ed.swap(sol, a, b), "cmd-swap"),
                _ => Outcome::Refused("edit-swap-two"),
            },
            EditCmd::MoveToSheet(i) => {
                let Some((g, s)) = sheet(i) else {
                    return Outcome::None;
                };
                let r = ed.move_to_sheet(sol, &sel, g, s);
                if r.is_ok() {
                    self.selected.clear();
                }
                outcome(r, "cmd-move-sheet")
            }
            EditCmd::Add(i, item) => {
                let Some((g, s)) = sheet(i) else {
                    return Outcome::None;
                };
                let size = ctx.scene.sheets.get(i).map_or((0.0, 0.0), |s| s.size);
                let near = IP::new(um(size.0 / 2.0), um(size.1 / 2.0));
                outcome(ed.add(sol, g, s, item, near), "cmd-add-part")
            }
            EditCmd::AddSheet(i) => {
                let Some((g, _)) = sheet(i) else {
                    return Outcome::None;
                };
                outcome(ed.add_sheet(sol, g), "cmd-add-sheet")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::ItemGeo;
    use nest_core::project::{Job, JobItem};
    use nest_core::settings::AppSettings;
    use nest_engine::engine::nest;
    use nest_engine::optimize::{CancelToken, Limits};
    use nest_geom::{Contour, Island, PartGeometry};
    use std::sync::Arc;

    #[test]
    fn select_drag_and_commands_on_a_real_result() {
        let s = AppSettings::default();
        let mut job = Job::new(&s);
        let uid = job.next_uid();
        let square = PartGeometry {
            islands: vec![Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(300.0, 0.0),
                    P2::new(300.0, 200.0),
                    P2::new(0.0, 200.0),
                ]),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        };
        let item = JobItem::new(uid, "a", "a.dxf", &square, 3, 2, true);
        job.items.extend(item);
        let mut plan = job.plan(&s);
        plan.opts.seed = Some(1);
        plan.opts.limits = Limits {
            time: None,
            iterations: Some(5),
        };
        let (tx, _rx) = std::sync::mpsc::channel();
        let Ok(sol) = nest(plan.requests(), plan.opts, &CancelToken::new(), &tx) else {
            panic!("nesting failed");
        };
        let geo: Vec<Arc<ItemGeo>> = job
            .items
            .iter()
            .map(|i| Arc::new(ItemGeo::new(&i.geometry)))
            .collect();
        let scene = Scene::from_solution(&sol, &plan, &geo);
        let editor = Editor::new(&plan);
        let settings = EditSettings::default();
        let ctx = Ctx {
            editor: &editor,
            solution: &sol,
            scene: &scene,
            settings: &settings,
            zoom: 0.5,
        };
        for i in 0..scene.parts.len() {
            let r = part_ref(&sol, &scene, i);
            assert_eq!(r.and_then(|r| scene_part(&sol, &scene, r)), Some(i));
        }
        let mut e = EditState::default();
        assert_eq!(
            e.run(&ctx, EditCmd::ToggleLock),
            Outcome::Refused("edit-no-selection")
        );
        e.box_select(&ctx, scene.bounds.min, scene.bounds.max, false);
        assert_eq!(e.selected.len(), 3);
        e.click(part_ref(&sol, &scene, 0), false);
        assert_eq!(e.selected.len(), 3, "a selected part keeps the group");
        e.click(None, false);
        e.click(part_ref(&sol, &scene, 0), false);
        assert_eq!(e.selected.len(), 1);

        let c = scene.parts[0].bbox;
        let start = P2::new((c.min.x + c.max.x) / 2.0, (c.min.y + c.max.y) / 2.0);
        e.drag_start(&ctx, start);
        e.drag_to(&ctx, P2::new(start.x, start.y + 900.0), false);
        assert!(e.drag_view(&sol, &scene).1.is_empty());
        let Outcome::Apply(moved, "cmd-move-part") = e.drag_end(&ctx, false) else {
            panic!("drag did not apply");
        };
        assert!(plan.validate(&moved).iter().all(|r| r.errors.is_empty()));

        let Outcome::Apply(turned, _) = e.run(&ctx, EditCmd::Rotate(1, false)) else {
            panic!("rotate did not apply");
        };
        assert!(plan.validate(&turned).iter().all(|r| r.errors.is_empty()));
        assert!(matches!(e.run(&ctx, EditCmd::Remove), Outcome::Apply(..)));
        assert!(e.selected.is_empty());
        e.toggle_measure();
        e.measure_at(&ctx, P2::new(10.0, scene.bounds.min.y + 10.0), true, true);
        e.measure_at(&ctx, P2::new(110.0, scene.bounds.min.y + 10.0), true, true);
        let m = e.measure.unwrap_or_default();
        assert!(m.done);
    }
}
