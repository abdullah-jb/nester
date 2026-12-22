//! Connects manual editing (`editing`) to the app: canvas gestures, keys, the edit panel, partial
//! re-nest and the history list. Every edit goes through [`App::exec`], so it can be undone.

use crate::app::{App, CanvasMode, Message, RunCtx, Running, SCENE_INTERVAL, SideTab, ToastKind};
use crate::editing::{
    Ctx as EditCtx, EditCmd, EditState, Outcome, refusal, scene_part, sheet_refs, um,
};
use crate::sheet_canvas::{CanvasMsg, EditView};
use crate::shortcuts::Action;
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, muted, num_input, setting_row, text_button};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, column, container, row, text, toggler};
use iced::{Alignment, Element, Length};
use nest_core::commands::{Command, PlacementRef};
use nest_core::edit::{Editor, Renest};
use nest_core::settings::AutoMode;
use nest_engine::collide::Dir;
use nest_engine::optimize::CancelToken;
use nest_engine::problem::UnplacedReason;
use nest_engine::solution::Unplaced;
use nest_geom::{IP, P2};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

/// History entries listed in the panel.
const HISTORY_SHOWN: usize = 12;

/// Editing state kept by the app.
#[derive(Default)]
pub struct EditUi {
    pub state: EditState,
    /// Editing context of the shown result, rebuilt when its inputs change.
    editor: Option<(Arc<RunCtx>, Arc<Editor>)>,
    /// Typed angle and offsets, as typed.
    angle: String,
    nudge: Option<String>,
    step: Option<String>,
    /// The "compact now?" question for a (group, sheet).
    ask_compact: Option<(usize, usize)>,
    show_history: bool,
    show_options: bool,
}

impl EditUi {
    pub fn reset_gestures(&mut self) {
        self.state.clear();
        self.ask_compact = None;
    }
}

#[derive(Debug, Clone)]
pub enum EditMsg {
    Cmd(EditCmd),
    Angle(String),
    ApplyAngle,
    Renest(RenestScope),
    Measure,
    Deselect,
    SelectAll,
    ZoomSelection,
    /// Answer to the compact question: compact now / not now / never ask again.
    Compact(bool, bool),
    History(usize),
    ToggleHistory,
    ToggleOptions,
    Live(bool),
    Snap(bool),
    Magnetic(bool),
    Rules(bool),
    AutoCompact(AutoMode),
    Nudge(String),
    Step(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenestScope {
    Unlocked,
    Selection,
    Sheet,
}

impl App {
    /// The sheets on screen can be edited.
    pub fn editable(&self) -> bool {
        self.canvas_mode == CanvasMode::Sheets
            && self.run.is_none()
            && self.doc.solution.is_some()
            && self.result.as_ref().is_some_and(|r| r.finished)
    }

    pub fn has_locked(&self) -> bool {
        self.doc.solution.as_ref().is_some_and(|s| {
            s.groups
                .iter()
                .flat_map(|g| &g.sheets)
                .flat_map(|sh| &sh.placements)
                .any(|p| p.locked)
        })
    }

    fn editor(&mut self) -> Option<Arc<Editor>> {
        let ctx = self.result.as_ref()?.ctx.clone();
        match &self.edit.editor {
            Some((k, e)) if Arc::ptr_eq(k, &ctx) => Some(e.clone()),
            _ => {
                let e = Arc::new(Editor::new(&ctx.plan));
                self.edit.editor = Some((ctx, e.clone()));
                Some(e)
            }
        }
    }

    /// Runs `f` with everything an editing operation reads.
    fn with_edit<R>(&mut self, f: impl FnOnce(&mut EditState, &EditCtx) -> R) -> Option<R> {
        if !self.editable() {
            return None;
        }
        let editor = self.editor()?;
        let solution = self.doc.solution.as_ref()?;
        let ctx = EditCtx {
            editor: &editor,
            solution,
            scene: &self.scene,
            settings: &self.settings.edit,
            zoom: self.camera.zoom,
        };
        Some(f(&mut self.edit.state, &ctx))
    }

    /// Records an edit, or says why it was refused.
    fn apply_outcome(&mut self, outcome: Option<Outcome>) {
        match outcome {
            Some(Outcome::Apply(mut solution, label)) => {
                let first = self.edit.state.selected.iter().next().copied();
                // only edits that leave holes behind are worth compacting after
                let gaps = matches!(label, "cmd-remove-parts" | "cmd-move-sheet");
                if gaps && let Some(at) = first.or_else(|| self.current_sheet_ref()) {
                    match self.settings.edit.auto_compact {
                        AutoMode::Auto => {
                            if let Some(c) = self
                                .editor()
                                .and_then(|e| e.compact(&solution, at.group, at.sheet).ok())
                            {
                                *solution = c;
                            }
                        }
                        AutoMode::Ask => self.edit.ask_compact = Some((at.group, at.sheet)),
                        AutoMode::Off => {}
                    }
                }
                self.exec(Command::EditResult {
                    solution,
                    label,
                    old: None,
                });
            }
            Some(Outcome::Refused(key)) => {
                let m = self.tr(key);
                self.toast(ToastKind::Warning, m, None);
            }
            Some(Outcome::None) | None => {}
        }
    }

    /// The sheet of the selection, else the one in the middle of the view.
    fn current_sheet(&self) -> usize {
        let refs = self
            .doc
            .solution
            .as_ref()
            .map(sheet_refs)
            .unwrap_or_default();
        self.edit
            .state
            .selected
            .iter()
            .next()
            .and_then(|r| refs.iter().position(|&s| s == (r.group, r.sheet)))
            .or_else(|| self.scene.sheet_at(self.camera.center))
            .unwrap_or(0)
    }

    fn current_sheet_ref(&self) -> Option<PlacementRef> {
        let refs = sheet_refs(self.doc.solution.as_ref()?);
        refs.get(self.current_sheet())
            .map(|&(group, sheet)| PlacementRef {
                group,
                sheet,
                index: 0,
            })
    }

    /// Puts one piece of job line `uid` at the nearest free spot to `at` (world mm) on the sheet
    /// under it (PLAN T6.1: from the library onto the sheet). One undo step per piece.
    pub(crate) fn place_from_library(&mut self, uid: u64, at: P2) {
        if !self.editable() {
            return;
        }
        let (Some(shown), Some(mut solution)) = (self.result.as_ref(), self.doc.solution.clone())
        else {
            return;
        };
        let Some(row) = self.doc.job.items.iter().position(|i| i.uid == uid) else {
            self.lib.place = None;
            return;
        };
        let Some(i) = self.scene.sheet_at(at) else {
            return;
        };
        let (Some(&(group, sheet)), Some(origin)) = (
            sheet_refs(&solution).get(i),
            self.scene.sheets.get(i).map(|s| s.origin),
        ) else {
            return;
        };
        // the run behind the layout may not know the part yet: take today's job
        let ctx = Arc::new(shown.ctx.current(&self.doc.job, &self.settings, &self.geo));
        let item = row as u64;
        let placed: u64 = solution
            .groups
            .iter()
            .flat_map(|g| &g.sheets)
            .map(|s| {
                let n = s.placements.iter().filter(|p| p.item == item).count();
                n as u64 * u64::from(s.repeat)
            })
            .sum();
        let left = u64::from(self.doc.job.items[row].qty).saturating_sub(placed);
        if left == 0 {
            self.lib.place = None;
            return;
        }
        let Some(g) = solution.groups.get_mut(group) else {
            return;
        };
        g.unplaced.retain(|u| u.item != item);
        g.unplaced.push(Unplaced {
            item,
            count: u32::try_from(left).unwrap_or(u32::MAX),
            reason: UnplacedReason::NoSheetsLeft,
        });
        let near = IP::new(um(at.x - origin.x), um(at.y - origin.y));
        match Editor::new(&ctx.plan).add(&solution, group, sheet, item, near) {
            Ok(next) => {
                self.show_layout(ctx, next);
                if left == 1 {
                    self.lib.place = None;
                }
            }
            Err(e) => {
                let m = self.tr(refusal(&e));
                self.toast(ToastKind::Warning, m, None);
            }
        }
    }

    pub fn on_edit_canvas(&mut self, m: CanvasMsg) {
        if let (Some(uid), CanvasMsg::Press { at, .. }) = (self.lib.place, &m) {
            self.place_from_library(uid, *at);
            return;
        }
        let picks = matches!(m, CanvasMsg::Press { .. } | CanvasMsg::BoxSelect { .. });
        let out = self.with_edit(|state, ctx| match m {
            CanvasMsg::Press { at, hit, extend } => {
                let hit = hit.and_then(|i| crate::editing::part_ref(ctx.solution, ctx.scene, i));
                state.click(hit, extend);
                // shift-click only changes the selection
                if hit.is_some() && !extend {
                    state.drag_start(ctx, at);
                }
                Outcome::None
            }
            CanvasMsg::DragTo { at, free } => {
                state.drag_to(ctx, at, free);
                Outcome::None
            }
            CanvasMsg::DragEnd { free } => state.drag_end(ctx, free),
            CanvasMsg::BoxSelect { a, b, extend } => {
                state.box_select(ctx, a, b, extend);
                Outcome::None
            }
            CanvasMsg::Rotated { deg, free } => {
                if deg.abs() < 0.001 {
                    Outcome::None
                } else {
                    state.run(ctx, EditCmd::RotateBy(deg, free))
                }
            }
            CanvasMsg::Measure { at, click, free } => {
                state.measure_at(ctx, at, click, free);
                Outcome::None
            }
            _ => Outcome::None,
        });
        // a plain press on a part also selects its row in the job table
        if let Some(r) = self.edit.state.selected.iter().next()
            && let Some(p) = self
                .doc
                .solution
                .as_ref()
                .and_then(|s| s.groups.get(r.group))
                .and_then(|g| g.sheets.get(r.sheet))
                .and_then(|s| s.placements.get(r.index))
        {
            self.selected = self.doc.job.items.get(p.item as usize).map(|i| i.uid);
        }
        self.apply_outcome(out);
        // choosing parts on a sheet opens the editing tools
        if picks && !self.edit.state.selected.is_empty() {
            self.side_tab = SideTab::Edit;
        }
    }

    pub fn on_edit(&mut self, m: EditMsg) {
        match m {
            EditMsg::Cmd(cmd) => {
                let out = self.with_edit(|s, ctx| s.run(ctx, cmd));
                self.apply_outcome(out);
            }
            EditMsg::Angle(a) => self.edit.angle = a,
            EditMsg::ApplyAngle => {
                if let Ok(deg) = self.edit.angle.trim().replace(',', ".").parse::<f64>()
                    && deg.is_finite()
                {
                    self.on_edit(EditMsg::Cmd(EditCmd::RotateBy(deg, false)));
                }
            }
            EditMsg::Renest(scope) => {
                let selection: Vec<PlacementRef> = match scope {
                    RenestScope::Unlocked => Vec::new(),
                    RenestScope::Selection => self.edit.state.selected.iter().copied().collect(),
                    RenestScope::Sheet => {
                        let at = self.current_sheet_ref();
                        let n = at
                            .and_then(|a| {
                                let s = self.doc.solution.as_ref()?;
                                Some(s.groups.get(a.group)?.sheets.get(a.sheet)?.placements.len())
                            })
                            .unwrap_or(0);
                        at.map_or_else(Vec::new, |a| {
                            (0..n).map(|index| PlacementRef { index, ..a }).collect()
                        })
                    }
                };
                let what = match scope {
                    RenestScope::Unlocked => Renest::Unlocked,
                    _ => Renest::Selection(selection),
                };
                self.start_renest(what, false);
            }
            EditMsg::Measure => self.edit.state.toggle_measure(),
            EditMsg::Deselect if self.lib.place.is_some() => self.lib.place = None,
            EditMsg::Deselect => {
                if !self.edit.state.cancel_drag() {
                    if self.edit.state.measure.is_some() {
                        self.edit.state.measure = None;
                    } else {
                        self.edit.state.selected.clear();
                        self.selected = None;
                    }
                }
            }
            EditMsg::SelectAll => {
                let sheet = self.current_sheet();
                self.with_edit(|s, ctx| s.select_all(ctx, sheet));
            }
            EditMsg::ZoomSelection => {
                let Some(solution) = &self.doc.solution else {
                    return;
                };
                let b = self
                    .edit
                    .state
                    .selected
                    .iter()
                    .filter_map(|&r| scene_part(solution, &self.scene, r))
                    .filter_map(|i| self.scene.parts.get(i))
                    .fold(nest_geom::orig::BBox::EMPTY, |b, p| b.union(p.bbox));
                if !b.is_empty() {
                    self.camera = crate::scene::Camera::fit(
                        b.grow(b.width().max(b.height()) * 0.3),
                        self.canvas_size.width,
                        self.canvas_size.height,
                    );
                }
            }
            EditMsg::Compact(now, never) => {
                let at = self.edit.ask_compact.take();
                if never {
                    self.settings.edit.auto_compact =
                        if now { AutoMode::Auto } else { AutoMode::Off };
                    self.save_edit_settings();
                }
                if now
                    && let Some((g, s)) = at
                    && let Some(solution) = self
                        .editor()
                        .zip(self.doc.solution.as_ref())
                        .and_then(|(e, sol)| e.compact(sol, g, s).ok())
                {
                    self.exec(Command::EditResult {
                        solution: Box::new(solution),
                        label: "cmd-compact",
                        old: None,
                    });
                }
            }
            EditMsg::History(n) => {
                if self.history.jump_to(&mut self.doc, n).is_ok() {
                    self.edit.reset_gestures();
                    self.bufs.clear();
                    self.after_change();
                }
            }
            EditMsg::ToggleHistory => self.edit.show_history = !self.edit.show_history,
            EditMsg::ToggleOptions => self.edit.show_options = !self.edit.show_options,
            EditMsg::Live(on) => {
                self.settings.edit.live_collision = on;
                self.save_edit_settings();
            }
            EditMsg::Snap(on) => {
                self.settings.edit.snap = on;
                self.save_edit_settings();
            }
            EditMsg::Magnetic(on) => {
                self.settings.edit.magnetic_drop = on;
                self.save_edit_settings();
            }
            EditMsg::Rules(on) => {
                self.settings.edit.respect_rotation_rules = on;
                self.save_edit_settings();
            }
            EditMsg::AutoCompact(mode) => {
                self.settings.edit.auto_compact = mode;
                self.save_edit_settings();
            }
            EditMsg::Nudge(s) => {
                if let Ok(v) = s.trim().replace(',', ".").parse::<f64>()
                    && (0.001..=1000.0).contains(&v)
                {
                    self.settings.edit.nudge_mm = v;
                    self.save_edit_settings();
                }
                self.edit.nudge = Some(s);
            }
            EditMsg::Step(s) => {
                if let Ok(v) = s.trim().replace(',', ".").parse::<f64>()
                    && (0.001..=360.0).contains(&v)
                {
                    self.settings.edit.rotate_step_deg = v;
                    self.save_edit_settings();
                }
                self.edit.step = Some(s);
            }
        }
    }

    fn save_edit_settings(&mut self) {
        if let Err(e) = crate::persist::save(&self.settings) {
            let m = self.i18n.ta("toast-settings-save", &[("e", e.into())]);
            self.toast(ToastKind::Error, m, None);
        }
    }

    /// Places the free parts again around the kept ones. With `improve` the result replaces the
    /// current one only when it is better.
    pub fn start_renest(&mut self, what: Renest, improve: bool) {
        if self.run.is_some() {
            return;
        }
        let (Some(before), Some(shown)) = (self.doc.solution.clone(), self.result.as_ref()) else {
            return;
        };
        // today's job (added parts and quantities are included)
        let ctx = Arc::new(shown.ctx.current(&self.doc.job, &self.settings, &self.geo));
        let editor = Arc::new(Editor::new(&ctx.plan));
        let requests = match editor.renest_requests(&before, &what) {
            Ok(r) => r,
            Err(e) => {
                let m = self
                    .i18n
                    .ta("toast-nest-failed", &[("e", e.to_string().into())]);
                self.toast(ToastKind::Error, m, None);
                return;
            }
        };
        let mut opts = ctx.plan.opts;
        opts.seed = Some(before.seed.wrapping_add(0x9E37_79B9));
        let cancel = CancelToken::new();
        let rx = nest_engine::engine::run(requests, opts, cancel.clone());
        let before = Arc::new(before);
        self.edit.reset_gestures();
        self.run = Some(Running {
            rx,
            cancel,
            started: Instant::now(),
            limit: opts.limits.time,
            iterations: 0,
            best: None,
            base: improve.then(|| before.clone()),
            improve,
            last_scene: Instant::now() - SCENE_INTERVAL,
            pending: None,
            ctx,
            keep: Some((editor, before)),
        });
    }

    /// Selection, drag and measure overlays for the canvas.
    pub fn edit_view(&self) -> Option<EditView> {
        if !self.editable() {
            return None;
        }
        let solution = self.doc.solution.as_ref()?;
        let state = &self.edit.state;
        let (offset, colliding) = state.drag_view(solution, &self.scene);
        let selected: BTreeSet<usize> = state
            .selected
            .iter()
            .filter_map(|&r| scene_part(solution, &self.scene, r))
            .collect();
        let mut locked = BTreeSet::new();
        let mut i = 0;
        for g in &solution.groups {
            for p in g.sheets.iter().flat_map(|s| &s.placements) {
                if p.locked {
                    locked.insert(i);
                }
                i += 1;
            }
        }
        Some(EditView {
            selected,
            locked,
            colliding,
            offset,
            measure: state.measure,
        })
    }

    /// The editing shortcuts (PLAN §11.4). `None` = not an editing key.
    pub fn edit_key(
        &self,
        key: &Key,
        mods: keyboard::Modifiers,
        action: Option<Action>,
    ) -> Option<Message> {
        if self.modal.is_some() || self.import.is_some() || !self.editable() {
            return None;
        }
        let ctrl = mods.command();
        let selected = !self.edit.state.selected.is_empty();
        let factor = if mods.shift() {
            10.0
        } else if ctrl {
            0.1
        } else {
            1.0
        };
        let arrow = |d: Dir| {
            selected.then_some(if mods.alt() {
                EditCmd::Push(d)
            } else {
                EditCmd::Nudge(d, factor)
            })
        };
        let msg = match key.as_ref() {
            Key::Named(Named::ArrowLeft) => EditMsg::Cmd(arrow(Dir::Left)?),
            Key::Named(Named::ArrowRight) => EditMsg::Cmd(arrow(Dir::Right)?),
            Key::Named(Named::ArrowUp) => EditMsg::Cmd(arrow(Dir::Up)?),
            Key::Named(Named::ArrowDown) => EditMsg::Cmd(arrow(Dir::Down)?),
            Key::Named(Named::Escape)
                if selected || self.edit.state.measure.is_some() || self.lib.place.is_some() =>
            {
                EditMsg::Deselect
            }
            _ => match action? {
                Action::Delete if selected => EditMsg::Cmd(EditCmd::Remove),
                Action::SelectAll => EditMsg::SelectAll,
                Action::Renest => EditMsg::Renest(RenestScope::Unlocked),
                Action::Rotate if selected => EditMsg::Cmd(EditCmd::Rotate(1, mods.alt())),
                Action::RotateBack if selected => EditMsg::Cmd(EditCmd::Rotate(-1, mods.alt())),
                Action::Mirror if selected && self.settings.features.mirror => {
                    EditMsg::Cmd(EditCmd::Mirror(mods.alt()))
                }
                Action::Lock if selected => EditMsg::Cmd(EditCmd::ToggleLock),
                Action::Compact => EditMsg::Cmd(EditCmd::Compact),
                Action::Swap if selected => EditMsg::Cmd(EditCmd::Swap),
                Action::Measure => EditMsg::Measure,
                Action::ZoomSelection if selected => EditMsg::ZoomSelection,
                _ => return None,
            },
        };
        Some(Message::Editing(msg))
    }

    pub fn compact_question<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        self.edit.ask_compact?;
        let button = |key: &str, now: bool, never: bool, kind| {
            text_button(
                c,
                c.tr(key),
                Some(Message::Editing(EditMsg::Compact(now, never))),
                kind,
            )
        };
        Some(
            container(
                row![
                    text(c.tr("ed-compact-ask")).size(theme::FONT_M),
                    button("ed-yes", true, false, Btn::Primary),
                    button("ed-no", false, false, Btn::Secondary),
                    button("ed-never", false, true, Btn::Ghost),
                ]
                .spacing(theme::S2)
                .align_y(Alignment::Center),
            )
            .padding([6, 10])
            .style(theme::card(c.t))
            .into(),
        )
    }

    /// The editing section of the properties panel.
    pub fn edit_panel<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.editable() {
            return None;
        }
        let solution = self.doc.solution.as_ref()?;
        let state = &self.edit.state;
        let act = |key: &str, msg: EditMsg| {
            text_button(c, c.tr(key), Some(Message::Editing(msg)), Btn::Secondary)
        };
        let cmd = |key: &str, k: EditCmd| act(key, EditMsg::Cmd(k));
        let keyed = |key: &str, a: Action, msg: EditMsg| {
            text_button(
                c,
                c.hint(key, a),
                Some(Message::Editing(msg)),
                Btn::Secondary,
            )
        };
        let keyed_cmd = |key: &str, a: Action, k: EditCmd| keyed(key, a, EditMsg::Cmd(k));
        let mut col = column![].spacing(theme::S2);
        let placement = |r: &PlacementRef| {
            solution
                .groups
                .get(r.group)?
                .sheets
                .get(r.sheet)?
                .placements
                .get(r.index)
        };
        let selected: Vec<PlacementRef> = state
            .selected
            .iter()
            .copied()
            .filter(|r| placement(r).is_some())
            .collect();
        if selected.is_empty() {
            col = col.push(muted(c, c.tr("ed-hint")));
        } else {
            if let [one] = selected[..]
                && let Some(p) = placement(&one)
            {
                let name = self
                    .doc
                    .job
                    .items
                    .get(p.item as usize)
                    .map_or("", |i| i.name.as_str());
                col = col.push(text(name).size(theme::FONT_M).font(theme::INTER_SEMIBOLD));
                col = col.push(muted(
                    c,
                    c.i.ta(
                        "ed-pose",
                        &[
                            ("x", format!("{:.2}", p.pose.x as f64 / 1000.0).into()),
                            ("y", format!("{:.2}", p.pose.y as f64 / 1000.0).into()),
                            ("a", format!("{:.1}", f64::from(p.pose.rot) / 1000.0).into()),
                        ],
                    ),
                ));
                if p.locked {
                    col = col.push(muted(c, c.tr("edit-locked")));
                }
            } else {
                col = col.push(text(
                    c.i.ta("n-parts", &[("n", (selected.len() as u64).into())]),
                ));
                if let [a, b] = selected[..]
                    && let Some((_, editor)) = &self.edit.editor
                    && let Ok(gap) = editor.gap(solution, a, b)
                {
                    col = col.push(muted(
                        c,
                        c.i.ta("ed-gap", &[("d", format!("{gap:.2}").into())]),
                    ));
                }
            }
            col = col.push(
                row![
                    keyed_cmd("ed-rotate-ccw", Action::Rotate, EditCmd::Rotate(1, false)),
                    keyed_cmd(
                        "ed-rotate-cw",
                        Action::RotateBack,
                        EditCmd::Rotate(-1, false)
                    ),
                ]
                .spacing(theme::S1)
                .wrap(),
            );
            col = col.push(
                row![
                    num_input(c, &self.edit.angle, 80.0, |s| Message::Editing(
                        EditMsg::Angle(s)
                    )),
                    act("ed-rotate-by", EditMsg::ApplyAngle),
                ]
                .spacing(theme::S1)
                .align_y(Alignment::Center),
            );
            let mut r = row![
                keyed_cmd("ed-lock", Action::Lock, EditCmd::ToggleLock),
                keyed_cmd("ed-remove", Action::Delete, EditCmd::Remove),
            ]
            .spacing(theme::S1);
            if self.settings.features.mirror {
                r = r.push(keyed_cmd(
                    "ed-mirror",
                    Action::Mirror,
                    EditCmd::Mirror(false),
                ));
            }
            if selected.len() == 2 {
                r = r.push(keyed_cmd("ed-swap", Action::Swap, EditCmd::Swap));
            }
            col = col.push(r.wrap());
            col = col.push(act(
                "ed-renest-selection",
                EditMsg::Renest(RenestScope::Selection),
            ));
        }
        // the current sheet
        let sheet = self.current_sheet();
        col = col.push(muted(
            c,
            c.i.ta("ed-sheet", &[("n", (sheet as u64 + 1).into())]),
        ));
        col = col.push(
            row![
                keyed_cmd("ed-compact", Action::Compact, EditCmd::Compact),
                act("ed-renest-sheet", EditMsg::Renest(RenestScope::Sheet)),
            ]
            .spacing(theme::S1)
            .wrap(),
        );
        col = col.push(
            row![
                cmd("ed-lock-sheet", EditCmd::LockSheet(sheet, true)),
                cmd("ed-unlock-sheet", EditCmd::LockSheet(sheet, false)),
            ]
            .spacing(theme::S1)
            .wrap(),
        );
        col = col.push(
            row![
                cmd("ed-add-sheet", EditCmd::AddSheet(sheet)),
                act("ed-renest", EditMsg::Renest(RenestScope::Unlocked)),
                keyed("ed-measure", Action::Measure, EditMsg::Measure),
            ]
            .spacing(theme::S1)
            .wrap(),
        );
        if !selected.is_empty() && self.scene.sheets.len() > 1 {
            col = col.push(muted(c, c.tr("ed-move-to")));
            let mut r = row![].spacing(theme::S1);
            for i in (0..self.scene.sheets.len()).filter(|&i| i != sheet) {
                r = r.push(text_button(
                    c,
                    format!("S{}", i + 1),
                    Some(Message::Editing(EditMsg::Cmd(EditCmd::MoveToSheet(i)))),
                    Btn::Secondary,
                ));
            }
            col = col.push(r.wrap());
        }
        // unplaced parts can be put on the current sheet by hand
        for u in solution.groups.iter().flat_map(|g| &g.unplaced) {
            let Some(item) = self.doc.job.items.get(u.item as usize) else {
                continue;
            };
            col = col.push(
                row![
                    text(format!("{} ×{}", item.name, u.count)).size(theme::FONT_S),
                    Space::new().width(Length::Fill),
                    cmd("ed-place", EditCmd::Add(sheet, u.item)),
                ]
                .align_y(Alignment::Center),
            );
        }
        col = col.push(self.edit_options(c));
        col = col.push(self.history_list(c));
        Some(col.into())
    }

    fn edit_options<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let e = &self.settings.edit;
        let mut col = column![text_button(
            c,
            c.tr("ed-options"),
            Some(Message::Editing(EditMsg::ToggleOptions)),
            Btn::Ghost,
        )];
        if !self.edit.show_options {
            return col.into();
        }
        let switch = |key: &str, on: bool, f: fn(bool) -> EditMsg| {
            setting_row(
                c,
                c.tr(key),
                String::new(),
                toggler(on)
                    .on_toggle(move |v| Message::Editing(f(v)))
                    .size(18),
            )
        };
        col = col.push(switch(
            "setting-edit-live-collision",
            e.live_collision,
            EditMsg::Live,
        ));
        col = col.push(switch("setting-edit-snap", e.snap, EditMsg::Snap));
        col = col.push(switch(
            "setting-edit-magnetic-drop",
            e.magnetic_drop,
            EditMsg::Magnetic,
        ));
        col = col.push(switch(
            "setting-edit-respect-rotation-rules",
            e.respect_rotation_rules,
            EditMsg::Rules,
        ));
        col = col.push(setting_row(
            c,
            c.tr("setting-edit-nudge-mm"),
            String::new(),
            num_input(
                c,
                self.edit
                    .nudge
                    .as_deref()
                    .unwrap_or(&e.nudge_mm.to_string()),
                70.0,
                |s| Message::Editing(EditMsg::Nudge(s)),
            ),
        ));
        col = col.push(setting_row(
            c,
            c.tr("setting-edit-rotate-step-deg"),
            String::new(),
            num_input(
                c,
                self.edit
                    .step
                    .as_deref()
                    .unwrap_or(&e.rotate_step_deg.to_string()),
                70.0,
                |s| Message::Editing(EditMsg::Step(s)),
            ),
        ));
        let next = match e.auto_compact {
            AutoMode::Off => AutoMode::Ask,
            AutoMode::Ask => AutoMode::Auto,
            AutoMode::Auto => AutoMode::Off,
        };
        col = col.push(setting_row(
            c,
            c.tr("setting-edit-auto-compact"),
            String::new(),
            text_button(
                c,
                c.tr(match e.auto_compact {
                    AutoMode::Off => "ed-auto-off",
                    AutoMode::Ask => "ed-auto-ask",
                    AutoMode::Auto => "ed-auto-auto",
                }),
                Some(Message::Editing(EditMsg::AutoCompact(next))),
                Btn::Secondary,
            ),
        ));
        col.into()
    }

    /// Undo history: click an entry to go back (or forward) to it.
    fn history_list<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let mut col = column![text_button(
            c,
            c.tr("ed-history"),
            Some(Message::Editing(EditMsg::ToggleHistory)),
            Btn::Ghost,
        )];
        if !self.edit.show_history {
            return col.into();
        }
        let (labels, done) = self.history.labels();
        let from = done.saturating_sub(HISTORY_SHOWN);
        for (i, key) in labels.iter().enumerate().skip(from).take(HISTORY_SHOWN * 2) {
            let n = i + 1;
            let kind = if n == done { Btn::Selected } else { Btn::Ghost };
            col = col.push(
                text_button(
                    c,
                    format!("{n}. {}", c.tr(key)),
                    Some(Message::Editing(EditMsg::History(n))),
                    kind,
                )
                .width(Length::Fill),
            );
        }
        col.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editing::part_ref;
    use nest_core::library::Quality;
    use nest_core::project::{Job, JobItem, placed_counts};
    use nest_core::settings::AppSettings;
    use nest_geom::{Contour, Island, P2, PartGeometry};
    use std::time::Duration;

    fn wait(app: &mut App) {
        let start = Instant::now();
        while app.run.is_some() || app.busy() {
            assert!(start.elapsed() < Duration::from_secs(120), "stuck");
            std::thread::sleep(Duration::from_millis(5));
            let _ = app.update(Message::Tick);
        }
    }

    fn send(app: &mut App, m: EditMsg) {
        let _ = app.update(Message::Editing(m));
        wait(app);
    }

    fn click(app: &mut App, part: usize) {
        let b = app.scene.parts[part].bbox;
        let at = P2::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        for m in [
            CanvasMsg::Press {
                at,
                hit: Some(part),
                extend: false,
            },
            CanvasMsg::DragEnd { free: false },
        ] {
            let _ = app.update(Message::Canvas(m));
        }
    }

    /// Select, move, lock, re-nest and undo through the app's own messages.
    #[test]
    fn editing_goes_through_undo_and_keeps_locked_parts() {
        let (mut app, _) = App::new();
        app.settings = AppSettings::default();
        app.doc.job = Job::new(&app.settings);
        app.doc.job.quality = Quality::Fast;
        app.doc.job.time_limit_s = 1;
        let square = PartGeometry {
            islands: vec![Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(200.0, 0.0),
                    P2::new(200.0, 200.0),
                    P2::new(0.0, 200.0),
                ]),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        };
        let uid = app.doc.job.next_uid();
        let items = JobItem::new(uid, "sq", "sq.dxf", &square, 6, 4, true)
            .into_iter()
            .collect();
        assert!(app.exec(Command::AddItems { items }));
        let _ = app.update(Message::Nest);
        wait(&mut app);
        assert!(app.editable());

        click(&mut app, 0);
        assert_eq!(app.edit.state.selected.len(), 1);
        let nested = app.doc.solution.clone();
        // free nudges move exactly, and show in the check when they overlap
        send(&mut app, EditMsg::Cmd(EditCmd::Nudge(Dir::Right, 10.0)));
        assert_ne!(app.doc.solution, nested);
        let _ = app.update(Message::Undo);
        wait(&mut app);
        assert_eq!(app.doc.solution, nested);

        click(&mut app, 0);
        send(&mut app, EditMsg::Cmd(EditCmd::ToggleLock));
        assert!(app.has_locked());
        let Some(at) = app
            .doc
            .solution
            .as_ref()
            .and_then(|s| part_ref(s, &app.scene, 0))
        else {
            panic!("no part");
        };
        let pose = |app: &App| {
            app.doc.solution.as_ref().map(|s| {
                s.groups[0].sheets[at.sheet]
                    .placements
                    .iter()
                    .filter(|p| p.locked)
                    .map(|p| p.pose)
                    .collect::<Vec<_>>()
            })
        };
        let locked = pose(&app);

        send(&mut app, EditMsg::Renest(RenestScope::Unlocked));
        assert_eq!(pose(&app), locked);
        let solution = app.doc.solution.clone().unwrap_or_else(|| panic!("result"));
        assert_eq!(placed_counts(&solution, 1), [6]);
        assert_eq!(app.result.as_ref().and_then(|r| r.valid()), Some(true));

        // parts added to the job are placed around the locked one
        let _ = app.update(Message::QtyStep(uid, 2));
        send(&mut app, EditMsg::Renest(RenestScope::Unlocked));
        let solution = app.doc.solution.clone().unwrap_or_else(|| panic!("result"));
        assert_eq!(placed_counts(&solution, 1), [8]);
        assert_eq!(pose(&app), locked);
        assert!(!app.stale);

        // history: jump back to the lock and forward again
        let (_, done) = app.history.labels();
        send(&mut app, EditMsg::History(done - 2));
        send(&mut app, EditMsg::History(done));
        assert_eq!(app.doc.solution.as_ref(), Some(&solution));
    }
}
