//! Gap filler screens (PLAN §9.1): the panel beside a result with its preview, *Fill gaps* and *Remove
//! filler*, and the filler mark and limits in the library.

use crate::app::{App, Bg, BgKind, CanvasMode, Message, Modal, RunCtx, SideTab, ToastKind};
use crate::library_ui::{LibMsg, Reply};
use crate::library_view::thumb;
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, body, field, muted, section, segmented, strong};
use iced::widget::{
    Space, button, checkbox, column, container, row, scrollable, text, text_input, toggler,
};
use iced::{Alignment, Element, Length, Task};
use nest_core::commands::Command;
use nest_core::filler::{FillSummary, FillerChoice, FillerPart, JobFill, NothingAdded};
use nest_core::model::LibraryPart;
use nest_core::settings::{AutoMode, FillModeChoice, FillSelection};
use nest_engine::solution::Solution;
use nest_store::library::{BatchEdit, PartQuery, PartRow, PartView};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Messages of the filler screens.
#[derive(Debug, Clone)]
pub enum FillerMsg {
    Fill,
    Apply,
    Cancel,
    Remove,
    Tick(String, bool),
    Mode(FillModeChoice),
    /// "Don't ask again" on the question after a run.
    Remember(bool),
    // one sheet of the layout (canvas index)
    FillSheet(usize),
    RemoveSheet(usize),
    // library
    Mark(bool),
    /// Tick a row of the manager.
    Select(String, bool),
    /// Show or hide the material chips of a row.
    Materials(String),
    Active(String, bool),
    Form(String, FormField, String),
    Material(String, String, bool),
    Save(String),
    Up(String),
    Down(String),
    ImportAsFiller,
    PickFromLibrary,
    // the job's filler settings
    OpenJob,
    JobOn(bool),
    JobMode(FillModeChoice),
    JobTick(String, bool),
    JobPerSheet(String, String),
    JobPerJob(String, String),
    JobOk,
}

#[derive(Debug, Clone, Copy)]
pub enum FormField {
    Priority,
    PerSheet,
    PerJob,
    Needed,
}

/// The limits being edited for one library part.
#[derive(Debug, Clone, Default)]
pub struct Form {
    priority: String,
    per_sheet: String,
    per_job: String,
    needed: String,
}

/// One change to the filler fields of a library part.
#[derive(Clone, Debug)]
enum Change {
    Active(bool),
    Priority(Option<i32>),
    PerSheet(Option<u32>),
    PerJob(Option<u32>),
    Needed(Option<u32>),
    Material(String, bool),
}

impl Change {
    fn apply(&self, p: &mut LibraryPart) {
        match self {
            Change::Active(v) => p.filler_active = *v,
            Change::Priority(v) => p.filler_priority = *v,
            Change::PerSheet(v) => p.filler_max_per_sheet = *v,
            Change::PerJob(v) => p.filler_max = *v,
            Change::Needed(v) => p.filler_needed = *v,
            Change::Material(label, on) => {
                p.filler_materials.retain(|m| m != label);
                if *on {
                    p.filler_materials.push(label.clone());
                }
            }
        }
    }
}

/// The job's filler settings being edited (§9.1.3).
#[derive(Default)]
pub struct JobDialog {
    fill: JobFill,
    /// Limits as typed, by part id: (per sheet, per job).
    limits: BTreeMap<String, (String, String)>,
}

/// A filled layout waiting for *Apply*.
pub struct Preview {
    /// The layout it was made from; a change to it drops the preview.
    pub base: Solution,
    pub solution: Arc<Solution>,
    pub ctx: Arc<RunCtx>,
    pub summary: FillSummary,
}

/// State of the filler screens.
#[derive(Default)]
pub struct FillerState {
    /// Filler parts being read from the library.
    loading: Option<Receiver<Result<Vec<FillerPart>, String>>>,
    /// The filler parts as last read.
    library: Vec<FillerPart>,
    /// Fill only this sheet: (group, sheet in the group).
    only: Option<(u64, usize)>,
    pub dialog: Option<JobDialog>,
    /// The next import into the library marks its parts as filler.
    pub mark_imports: bool,
    /// Apply the result without a preview (`filler.after_nest = auto`).
    auto: bool,
    pub preview: Option<Preview>,
    /// The preview answers `filler.after_nest = ask`.
    asked: bool,
    remember: bool,
    /// Rows with typed but unsaved limits, by part id.
    forms: BTreeMap<String, Form>,
    /// The row whose materials are shown.
    materials_open: Option<String>,
}

impl FillerState {
    /// Waiting for the library.
    pub fn waiting(&self) -> bool {
        self.loading.is_some()
    }
}

/// Utilization counting job parts, then job parts and filler.
fn utilization(s: &Solution) -> (f64, f64) {
    let (mut net, mut filler, mut sheet) = (0.0, 0.0, 0.0);
    for g in &s.groups {
        net += g.stats.net_part_area;
        filler += g.stats.filler_area;
        sheet += g.stats.sheet_area;
    }
    if sheet > 0.0 {
        (net / sheet, (net + filler) / sheet)
    } else {
        (0.0, 0.0)
    }
}

/// Filler pieces in a layout, counting repeated sheets.
fn filler_count(s: &Solution) -> u64 {
    s.groups.iter().map(|g| g.stats.filler_placed).sum()
}

fn reason_key(r: NothingAdded) -> &'static str {
    match r {
        NothingAdded::NoActiveFiller => "fl-none-active",
        NothingAdded::NoneForMaterial => "fl-none-material",
        NothingAdded::LimitsReached => "fl-none-limits",
        NothingAdded::NoGap => "fl-none-gap",
    }
}

/// `None` for an empty text, the number otherwise, `Err` when it is not a whole number.
fn limit(s: &str) -> Result<Option<u32>, ()> {
    let t = s.trim();
    if t.is_empty() {
        Ok(None)
    } else {
        t.parse().map(Some).map_err(|_| ())
    }
}

fn small_more<'a>(c: Ctx<'a>, n: usize) -> Element<'a, Message> {
    button(text(c.i.ta("lib-more", &[("n", n.into())])).size(theme::FONT_S))
        .style(theme::button(c.t, Btn::Secondary))
        .on_press(Message::Library(LibMsg::More))
        .into()
}

fn msg(m: FillerMsg) -> Message {
    Message::Filler(m)
}

impl App {
    /// The result can be filled: a finished, current layout and the feature on for this job.
    pub(crate) fn can_fill(&self) -> bool {
        self.settings.features.filler
            && !self.doc.job.fill.off
            && self.run.is_none()
            && !self.stale
            && self.result.as_ref().is_some_and(|r| r.finished)
    }

    /// Reads the filler parts from the library, then fills (`auto`: without a preview).
    pub(crate) fn start_fill(&mut self, auto: bool) {
        if !self.can_fill() || self.filler.loading.is_some() {
            return;
        }
        self.filler.auto = auto;
        self.filler.preview = None;
        self.load_fillers();
    }

    /// Reads the filler parts from the library; [`App::poll_filler`] takes them.
    fn load_fillers(&mut self) {
        let Some(store) = &self.store else {
            let m = self.tr("lib-unavailable");
            self.toast(ToastKind::Error, m, None);
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        // the reply travels through our own channel
        let _ = store.call(move |s| {
            let read = (|| {
                let page = s.query_parts(&PartQuery {
                    view: PartView::Filler,
                    limit: 100_000,
                    ..PartQuery::default()
                })?;
                let mut out = Vec::new();
                for row in page.rows {
                    let p = row.part;
                    let rev = s.revision(&p.id, p.current_rev)?;
                    let Some(mut f) = FillerPart::new(&p.id, &p.name, &rev.geometry) else {
                        continue;
                    };
                    f.symmetry = rev.symmetry;
                    f.mirror_symmetric = rev.mirror_symmetric;
                    f.active = p.filler_active;
                    f.priority = p.filler_priority.unwrap_or(0);
                    f.max_per_sheet = p.filler_max_per_sheet;
                    f.max_per_job = p.filler_max;
                    f.needed = p.filler_needed;
                    f.materials = p.filler_materials;
                    out.push(f);
                }
                Ok::<_, nest_store::StoreError>(out)
            })();
            let _ = tx.send(read.map_err(|e| e.to_string()));
            Ok(())
        });
        self.filler.loading = Some(rx);
    }

    /// Called on every tick.
    pub(crate) fn poll_filler(&mut self) {
        let Some(rx) = &self.filler.loading else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(parts)) => {
                self.filler.loading = None;
                self.filler.library = parts;
                if self.filler.dialog.is_none() {
                    self.run_fill();
                }
            }
            Ok(Err(e)) => {
                self.filler.loading = None;
                let m = self.i18n.ta("toast-task-failed", &[("e", e.into())]);
                self.toast(ToastKind::Error, m, None);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.filler.loading = None,
        }
    }

    /// Fills the current layout in the background with the parts read last.
    fn run_fill(&mut self) {
        if !self.can_fill() {
            return;
        }
        let (Some(r), Some(doc)) = (&self.result, &self.doc.solution) else {
            return;
        };
        let ctx = r.ctx.clone();
        let base = doc.clone();
        let job = self.doc.job.clone();
        // fillers already on the sheets being filled are replaced
        let only = self.filler.only;
        let sheets = only.map(|(g, i)| (g, [i]));
        let pick = sheets.as_ref().map(|(g, i)| (*g, i.as_slice()));
        let clean = ctx.plan.remove_fillers(&base, pick, true);
        // parts of the pieces that stay keep their ids
        let keep = match &ctx.plan.filler {
            Some(f) if filler_count(&clean) > 0 => f.parts.clone(),
            _ => Vec::new(),
        };
        let mut plan = ctx.plan.clone();
        plan.parts.truncate(plan.job_part_count());
        plan.filler = None;
        plan.add_fillers_keeping(&job, &self.settings, &self.filler.library, &keep);
        let geo = self.geo.clone();
        self.spawn_bg("task-fill", BgKind::Fill, move |task| {
            let pick = sheets.as_ref().map(|(g, i)| (*g, i.as_slice()));
            let (solution, summary) = plan
                .fill(&clean, pick, &task.cancel_token())
                .map_err(|e| e.to_string())?;
            let ctx = Arc::new(RunCtx::of(plan, &job, &geo));
            Ok(Bg::Filled(Box::new(Preview {
                base,
                solution: Arc::new(solution),
                ctx,
                summary,
            })))
        });
    }

    /// A filling run finished.
    pub(crate) fn filled(&mut self, p: Preview) {
        if self.doc.solution.as_ref() != Some(&p.base) || self.run.is_some() {
            return;
        }
        if p.summary.total() == 0 {
            if let Some(r) = p.summary.nothing {
                let m = self.tr(reason_key(r));
                self.toast(ToastKind::Warning, m, None);
            }
            // keep the preview panel so that unticked parts can be ticked again
            if self.filler.auto {
                return;
            }
        }
        let auto = self.filler.auto;
        self.filler.preview = Some(p);
        if auto {
            self.apply_fill();
        } else {
            self.canvas_mode = CanvasMode::Sheets;
            self.rebuild_scene();
        }
    }

    /// Makes a layout with its filler parts the job's layout, as one undo step.
    fn commit_fill(&mut self, solution: Solution, ctx: Arc<RunCtx>) {
        let mut job = self.doc.job.clone();
        job.filled = ctx
            .plan
            .filler
            .as_ref()
            .map(|f| f.parts.clone())
            .unwrap_or_default();
        let (seconds, iterations) = self
            .result
            .as_ref()
            .map_or((0.0, 0), |r| (r.seconds, r.iterations));
        let run = self.new_run(ctx, seconds, iterations);
        self.result = None;
        self.canvas_mode = CanvasMode::Sheets;
        self.exec(Command::Batch {
            commands: vec![
                Command::SetJob {
                    job: Box::new(job),
                    old: None,
                },
                Command::ApplyResult {
                    solution: Some(Box::new(solution)),
                    run,
                    old: None,
                },
            ],
        });
    }

    fn apply_fill(&mut self) {
        let Some(p) = self.filler.preview.take() else {
            return;
        };
        self.commit_fill((*p.solution).clone(), p.ctx);
    }

    /// The (group, sheet in the group) shown as sheet `n` on the canvas, and its filler pieces.
    fn sheet_at(&self, n: usize) -> Option<(u64, usize, usize)> {
        let r = self.result.as_ref()?;
        r.solution
            .groups
            .iter()
            .filter(|g| r.ctx.plan.group(g.group).is_some())
            .flat_map(|g| {
                g.sheets
                    .iter()
                    .enumerate()
                    .map(move |(i, s)| (g.group, i, s))
            })
            .nth(n)
            .map(|(g, i, s)| (g, i, s.placements.iter().filter(|p| p.filler).count()))
    }

    /// Removes the filler from the whole nest or one sheet, as one undo step.
    fn remove_fill(&mut self, only: Option<(u64, usize)>) {
        let (Some(r), Some(doc)) = (&self.result, &self.doc.solution) else {
            return;
        };
        let sheets = only.map(|(g, i)| (g, [i]));
        let pick = sheets.as_ref().map(|(g, i)| (*g, i.as_slice()));
        let solution = r.ctx.plan.remove_fillers(doc, pick, true);
        let ctx = if filler_count(&solution) == 0 {
            let mut plan = r.ctx.plan.clone();
            plan.parts.truncate(plan.job_part_count());
            plan.filler = None;
            Arc::new(RunCtx::of(plan, &self.doc.job, &self.geo))
        } else {
            r.ctx.clone()
        };
        self.commit_fill(solution, ctx);
    }

    fn open_job_dialog(&mut self) {
        let mut d = JobDialog {
            fill: self.doc.job.fill.clone(),
            limits: BTreeMap::new(),
        };
        let num = |n: Option<u32>| n.map_or(String::new(), |n| n.to_string());
        for (id, c) in &d.fill.parts {
            d.limits
                .insert(id.clone(), (num(c.max_per_sheet), num(c.max_per_job)));
        }
        self.filler.dialog = Some(d);
        self.modal = Some(Modal::FillerJob);
        self.load_fillers();
    }

    /// The tick a part has when the job says nothing about it.
    fn ticked_by_default(&self) -> bool {
        self.settings.filler.selection == FillSelection::AllMatching
    }

    fn close_job_dialog(&mut self) {
        let ticked = self.ticked_by_default();
        let Some(d) = &self.filler.dialog else {
            return;
        };
        let mut fill = d.fill.clone();
        for (id, (per_sheet, per_job)) in &d.limits {
            let (Ok(per_sheet), Ok(per_job)) = (limit(per_sheet), limit(per_job)) else {
                let m = self.tr("fl-bad-number");
                self.toast(ToastKind::Warning, m, None);
                return;
            };
            let known = fill.parts.contains_key(id);
            if !known && per_sheet.is_none() && per_job.is_none() {
                continue;
            }
            let c = fill.parts.entry(id.clone()).or_insert(FillerChoice {
                enabled: ticked,
                ..FillerChoice::default()
            });
            c.max_per_sheet = per_sheet;
            c.max_per_job = per_job;
        }
        self.filler.dialog = None;
        self.modal = None;
        if fill != self.doc.job.fill {
            let mut job = self.doc.job.clone();
            job.fill = fill;
            let previewing = self.filler.preview.take().is_some();
            self.exec(Command::SetJob {
                job: Box::new(job),
                old: None,
            });
            if previewing {
                self.run_fill();
            }
        }
    }

    /// Saves changes to a filler part; a change to a selected row goes to every selected part.
    fn save_changes(&mut self, id: String, changes: Vec<Change>) {
        if changes.is_empty() {
            return;
        }
        let targets: Vec<String> = if self.lib.selected.contains(&id) {
            self.lib.selected.iter().cloned().collect()
        } else {
            vec![id]
        };
        self.request(move |s| {
            for id in targets {
                let mut p = s.part(&id)?;
                for c in &changes {
                    c.apply(&mut p);
                }
                s.update_part(&p)?;
            }
            Ok(Reply::Done(None))
        });
    }

    /// The filler parts shown in the manager, highest priority first.
    fn filler_rows(&self) -> Vec<&PartRow> {
        let mut rows: Vec<&PartRow> = self.lib.page.rows.iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.part.filler_priority.unwrap_or(0)));
        rows
    }

    /// Moves a part one row up or down and numbers the priorities to match.
    fn move_priority(&mut self, id: &str, up: bool) {
        let mut ids: Vec<String> = self
            .filler_rows()
            .iter()
            .map(|r| r.part.id.clone())
            .collect();
        let Some(i) = ids.iter().position(|x| x == id) else {
            return;
        };
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        let Some(j) = j.filter(|j| *j < ids.len()) else {
            return;
        };
        ids.swap(i, j);
        self.filler.forms.clear();
        self.request(move |s| {
            let n = ids.len();
            for (k, id) in ids.iter().enumerate() {
                let mut p = s.part(id)?;
                p.filler_priority = Some(i32::try_from(n - k).unwrap_or(i32::MAX));
                s.update_part(&p)?;
            }
            Ok(Reply::Done(None))
        });
    }

    pub(crate) fn filler_update(&mut self, m: FillerMsg) -> Task<Message> {
        match m {
            FillerMsg::Fill => {
                // show the preview, wherever the button was pressed
                self.side_tab = SideTab::Result;
                self.settings.layout.properties_panel = true;
                self.filler.only = None;
                self.filler.asked = false;
                self.start_fill(false);
            }
            FillerMsg::Remember(on) => self.filler.remember = on,
            FillerMsg::Apply => {
                self.remember_answer(AutoMode::Auto);
                self.apply_fill();
            }
            FillerMsg::Cancel => {
                self.remember_answer(AutoMode::Off);
                self.filler.preview = None;
                self.rebuild_scene();
            }
            FillerMsg::Remove => self.remove_fill(None),
            FillerMsg::FillSheet(n) => {
                if let Some((g, i, _)) = self.sheet_at(n) {
                    self.filler.only = Some((g, i));
                    self.filler.asked = false;
                    self.start_fill(false);
                }
            }
            FillerMsg::RemoveSheet(n) => {
                if let Some((g, i, _)) = self.sheet_at(n) {
                    self.remove_fill(Some((g, i)));
                }
            }
            FillerMsg::Tick(id, on) => {
                let mut job = self.doc.job.clone();
                job.fill.parts.entry(id).or_default().enabled = on;
                self.exec(Command::SetJob {
                    job: Box::new(job),
                    old: None,
                });
                if self.filler.preview.take().is_some() {
                    self.run_fill();
                }
            }
            FillerMsg::Mode(mode) => {
                let mut job = self.doc.job.clone();
                job.fill.mode = Some(mode);
                self.exec(Command::SetJob {
                    job: Box::new(job),
                    old: None,
                });
                if self.filler.preview.take().is_some() {
                    self.run_fill();
                }
            }
            FillerMsg::Mark(on) => {
                let ids: Vec<_> = self.lib.selected.iter().cloned().collect();
                if !ids.is_empty() {
                    let edit = BatchEdit {
                        filler: Some(on),
                        ..BatchEdit::default()
                    };
                    self.filler.forms.clear();
                    self.request(move |s| s.batch_edit(&ids, &edit).map(|()| Reply::Done(None)));
                }
            }
            FillerMsg::Select(id, on) => {
                if on {
                    self.lib.selected.insert(id);
                } else {
                    self.lib.selected.remove(&id);
                }
            }
            FillerMsg::Materials(id) => {
                let open = self.filler.materials_open.as_ref() == Some(&id);
                self.filler.materials_open = (!open).then_some(id);
            }
            FillerMsg::Active(id, on) => self.save_changes(id, vec![Change::Active(on)]),
            FillerMsg::Material(id, label, on) => {
                self.save_changes(id, vec![Change::Material(label, on)]);
            }
            FillerMsg::Form(id, field, v) => {
                if let Some(mut f) = self.form_of(&id) {
                    match field {
                        FormField::Priority => f.priority = v,
                        FormField::PerSheet => f.per_sheet = v,
                        FormField::PerJob => f.per_job = v,
                        FormField::Needed => f.needed = v,
                    }
                    self.filler.forms.insert(id, f);
                }
            }
            FillerMsg::Save(id) => self.save_form(id),
            FillerMsg::Up(id) => self.move_priority(&id, true),
            FillerMsg::Down(id) => self.move_priority(&id, false),
            FillerMsg::ImportAsFiller => {
                self.filler.mark_imports = true;
                return self.library_update(LibMsg::AddToLibrary);
            }
            FillerMsg::PickFromLibrary => {
                return self.library_update(LibMsg::View(PartView::All));
            }
            FillerMsg::OpenJob => self.open_job_dialog(),
            FillerMsg::JobOn(on) => {
                if let Some(d) = &mut self.filler.dialog {
                    d.fill.off = !on;
                }
            }
            FillerMsg::JobMode(mode) => {
                if let Some(d) = &mut self.filler.dialog {
                    d.fill.mode = Some(mode);
                }
            }
            FillerMsg::JobTick(id, on) => {
                if let Some(d) = &mut self.filler.dialog {
                    d.fill.parts.entry(id).or_default().enabled = on;
                }
            }
            FillerMsg::JobPerSheet(id, v) => {
                if let Some(d) = &mut self.filler.dialog {
                    d.limits.entry(id).or_default().0 = v;
                }
            }
            FillerMsg::JobPerJob(id, v) => {
                if let Some(d) = &mut self.filler.dialog {
                    d.limits.entry(id).or_default().1 = v;
                }
            }
            FillerMsg::JobOk => self.close_job_dialog(),
        }
        Task::none()
    }

    /// The limits of a part as shown: typed ones, else the stored ones.
    fn form_of(&self, id: &str) -> Option<Form> {
        if let Some(f) = self.filler.forms.get(id) {
            return Some(f.clone());
        }
        let p = &self.lib.page.rows.iter().find(|r| r.part.id == id)?.part;
        let num = |n: Option<u32>| n.map_or(String::new(), |n| n.to_string());
        Some(Form {
            priority: p.filler_priority.map_or(String::new(), |n| n.to_string()),
            per_sheet: num(p.filler_max_per_sheet),
            per_job: num(p.filler_max),
            needed: num(p.filler_needed),
        })
    }

    /// Saves the typed limits: only the fields that differ, so that a multi-edit keeps the rest.
    fn save_form(&mut self, id: String) {
        let (Some(f), Some(row)) = (
            self.form_of(&id),
            self.lib.page.rows.iter().find(|r| r.part.id == id),
        ) else {
            return;
        };
        let priority = match f.priority.trim() {
            "" => Ok(None),
            t => t.parse::<i32>().map(Some).map_err(|_| ()),
        };
        let (Ok(priority), Ok(per_sheet), Ok(per_job), Ok(needed)) = (
            priority,
            limit(&f.per_sheet),
            limit(&f.per_job),
            limit(&f.needed),
        ) else {
            let m = self.tr("fl-bad-number");
            self.toast(ToastKind::Warning, m, None);
            return;
        };
        let p = &row.part;
        let mut changes = Vec::new();
        if priority != p.filler_priority {
            changes.push(Change::Priority(priority));
        }
        if per_sheet != p.filler_max_per_sheet {
            changes.push(Change::PerSheet(per_sheet));
        }
        if per_job != p.filler_max {
            changes.push(Change::PerJob(per_job));
        }
        if needed != p.filler_needed {
            changes.push(Change::Needed(needed));
        }
        self.filler.forms.remove(&id);
        self.save_changes(id, changes);
    }

    /// One limit box of a part.
    fn limit_input<'a>(
        &'a self,
        c: Ctx<'a>,
        id: &str,
        value: &str,
        which: FormField,
    ) -> Element<'a, Message> {
        let (typed, saved) = (id.to_string(), id.to_string());
        text_input("", value)
            .on_input(move |v| msg(FillerMsg::Form(typed.clone(), which, v)))
            .on_submit(msg(FillerMsg::Save(saved)))
            .size(theme::FONT_M)
            .padding([5, 8])
            .width(Length::Fixed(70.0))
            .style(theme::input(c.t))
            .into()
    }

    /// Material chips of a part (none chosen = any material).
    fn material_chips<'a>(&'a self, c: Ctx<'a>, p: &'a LibraryPart) -> Element<'a, Message> {
        let chips = self.settings.materials.iter().map(|m| {
            let label = m.label();
            let on = p.filler_materials.contains(&label);
            button(text(label.clone()).size(theme::FONT_XS))
                .padding([2, 6])
                .style(theme::button(
                    c.t,
                    if on { Btn::Selected } else { Btn::Secondary },
                ))
                .on_press(msg(FillerMsg::Material(p.id.clone(), label, !on)))
                .into()
        });
        row(chips).spacing(3).wrap().into()
    }

    /// The filler manager: the library's Filler view as a table (§9.1.2).
    pub(crate) fn filler_table<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let small = |label: String, m: FillerMsg, kind: Btn| {
            button(text(label).size(theme::FONT_S))
                .padding([5, 10])
                .style(theme::button(t, kind))
                .on_press(msg(m))
        };
        let head = |label: &str, w: f32| {
            muted(c, c.tr(label)).width(Length::Fixed(w)) // i18n-ok: key
        };
        let actions = row![
            small(c.tr("fl-add-dxf"), FillerMsg::ImportAsFiller, Btn::Primary),
            small(
                c.tr("fl-add-library"),
                FillerMsg::PickFromLibrary,
                Btn::Secondary
            ),
            muted(c, c.tr("fl-multi-hint")),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);
        let header = row![
            Space::new().width(Length::Fixed(24.0)),
            Space::new().width(Length::Fixed(48.0)),
            head("fl-col-name", 150.0),
            head("fl-col-active", 56.0),
            head("fl-col-priority", 70.0),
            head("fl-col-per-sheet", 70.0),
            head("fl-col-per-job", 70.0),
            head("fl-col-needed", 70.0),
            Space::new().width(Length::Fixed(140.0)),
        ]
        .spacing(theme::S2);
        let mut table = column![header].spacing(theme::S2);
        for r in self.filler_rows() {
            let p = &r.part;
            let Some(f) = self.form_of(&p.id) else {
                continue;
            };
            let id = p.id.clone();
            let (pick, active) = (id.clone(), id.clone());
            let dirty = self.filler.forms.contains_key(&p.id);
            let line = row![
                checkbox(self.lib.selected.contains(&p.id))
                    .on_toggle(move |v| msg(FillerMsg::Select(pick.clone(), v)))
                    .size(16)
                    .width(Length::Fixed(24.0)),
                thumb(c, self.lib.shapes.get(&(p.id.clone(), p.current_rev)), 48.0),
                column![
                    body(p.name.as_str()),
                    muted(
                        c,
                        format!("{} {}", c.size(r.width, r.height), c.tr("unit-now"))
                    ),
                ]
                .width(Length::Fixed(150.0)),
                container(
                    toggler(p.filler_active)
                        .on_toggle(move |v| msg(FillerMsg::Active(active.clone(), v)))
                        .size(18)
                )
                .width(Length::Fixed(56.0)),
                self.limit_input(c, &p.id, &f.priority, FormField::Priority),
                self.limit_input(c, &p.id, &f.per_sheet, FormField::PerSheet),
                self.limit_input(c, &p.id, &f.per_job, FormField::PerJob),
                self.limit_input(c, &p.id, &f.needed, FormField::Needed),
                row![
                    small("▲".to_string(), FillerMsg::Up(id.clone()), Btn::Ghost),
                    small("▼".to_string(), FillerMsg::Down(id.clone()), Btn::Ghost),
                ]
                .push(dirty.then(|| small(
                    c.tr("fl-save"),
                    FillerMsg::Save(id.clone()),
                    Btn::Primary
                )))
                .spacing(2)
                .width(Length::Fixed(140.0)),
            ]
            .spacing(theme::S2)
            .align_y(Alignment::Center);
            let mut block = column![line].spacing(4);
            if !self.settings.materials.is_empty() {
                let chosen = if p.filler_materials.is_empty() {
                    c.tr("fl-any-material")
                } else {
                    p.filler_materials.join(" · ")
                };
                block = block.push(
                    row![
                        Space::new().width(Length::Fixed(80.0)),
                        small(
                            format!("{}: {chosen}", c.tr("fl-materials-short")),
                            FillerMsg::Materials(p.id.clone()),
                            Btn::Ghost
                        ),
                    ]
                    .spacing(theme::S2),
                );
                if self.filler.materials_open.as_ref() == Some(&p.id) {
                    block = block.push(self.material_chips(c, p));
                }
            }
            table = table.push(
                container(block)
                    .padding(theme::S2)
                    .width(Length::Fill)
                    .style(theme::card(t)),
            );
        }
        if self.lib.page.rows.is_empty() {
            table = table.push(body(c.tr("fl-none-marked")));
        } else if self.lib.page.total > self.lib.page.rows.len() {
            table = table.push(small_more(
                c,
                self.lib.page.total - self.lib.page.rows.len(),
            ));
        }
        column![actions, scrollable(table).height(Length::Fill)]
            .spacing(theme::S2)
            .into()
    }

    /// The job's filler settings (§9.1.3).
    pub(crate) fn filler_dialog<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let t = c.t;
        let Some(d) = &self.filler.dialog else {
            return column![].into();
        };
        let mode = d.fill.mode.unwrap_or(self.settings.filler.mode);
        let mut list = column![].spacing(theme::S2);
        let materials: Vec<String> = self
            .doc
            .job
            .items
            .iter()
            .map(|i| self.doc.job.item_material(i).to_string())
            .collect();
        let suits = |p: &FillerPart| {
            p.active
                && (p.materials.is_empty()
                    || materials.is_empty()
                    || p.materials.iter().any(|m| materials.contains(m)))
        };
        for p in self.filler.library.iter().filter(|p| suits(p)) {
            let on = d
                .fill
                .parts
                .get(&p.id)
                .map_or(self.ticked_by_default(), |x| x.enabled);
            let (per_sheet, per_job) = d.limits.get(&p.id).cloned().unwrap_or_default();
            let (a, b, e) = (p.id.clone(), p.id.clone(), p.id.clone());
            let hint = |n: Option<u32>| n.map_or("∞".to_string(), |n| n.to_string());
            let input = |hint: String, value: String, f: Box<dyn Fn(String) -> FillerMsg>| {
                text_input(&hint, &value)
                    .on_input(move |v| msg(f(v)))
                    .size(theme::FONT_M)
                    .padding([5, 8])
                    .width(Length::Fixed(90.0))
                    .style(theme::input(t))
            };
            list = list.push(
                row![
                    checkbox(on)
                        .label(p.name.clone())
                        .on_toggle(move |v| msg(FillerMsg::JobTick(a.clone(), v)))
                        .size(16)
                        .width(Length::Fill),
                    input(
                        hint(p.max_per_sheet),
                        per_sheet,
                        Box::new(move |v| FillerMsg::JobPerSheet(b.clone(), v))
                    ),
                    input(
                        hint(p.max_per_job),
                        per_job,
                        Box::new(move |v| FillerMsg::JobPerJob(e.clone(), v))
                    ),
                ]
                .spacing(theme::S2)
                .align_y(Alignment::Center),
            );
        }
        if !self.filler.library.iter().any(suits) {
            list = list.push(muted(c, c.tr("fl-none-material")));
        }
        column![
            strong(c.tr("fl-job-title"), theme::FONT_L),
            toggler(!d.fill.off)
                .label(c.tr("fl-job-on"))
                .on_toggle(|v| msg(FillerMsg::JobOn(v)))
                .size(18),
            segmented(
                c,
                &[
                    (FillModeChoice::DeadZones, c.tr("fl-mode-dead")),
                    (FillModeChoice::AllFreeSpace, c.tr("fl-mode-all")),
                ],
                mode,
                |m| msg(FillerMsg::JobMode(m)),
            ),
            row![
                muted(c, c.tr("fl-col-name")).width(Length::Fill),
                muted(c, c.tr("fl-col-per-sheet")).width(Length::Fixed(90.0)),
                muted(c, c.tr("fl-col-per-job")).width(Length::Fixed(90.0)),
            ]
            .spacing(theme::S2),
            scrollable(list).height(Length::Fill),
            row![
                Space::new().width(Length::Fill),
                button(text(c.tr("fl-cancel")).size(theme::FONT_S))
                    .padding([6, 14])
                    .style(theme::button(t, Btn::Secondary))
                    .on_press(Message::CloseModal),
                button(text(c.tr("fl-ok")).size(theme::FONT_S))
                    .padding([6, 14])
                    .style(theme::button(t, Btn::Primary))
                    .on_press(msg(FillerMsg::JobOk)),
            ]
            .spacing(theme::S2),
        ]
        .spacing(theme::S3)
        .padding(theme::S4)
        .into()
    }

    /// Per-sheet buttons under a row of the sheet list.
    pub(crate) fn filler_sheet_actions<'a>(
        &'a self,
        c: Ctx<'a>,
        n: usize,
    ) -> Option<Element<'a, Message>> {
        if !self.settings.features.filler || self.filler.preview.is_some() || !self.can_fill() {
            return None;
        }
        let (_, _, pieces) = self.sheet_at(n)?;
        let small = |label: String, m: FillerMsg| {
            button(text(label).size(theme::FONT_XS))
                .padding([2, 8])
                .style(theme::button(c.t, Btn::Ghost))
                .on_press(msg(m))
        };
        Some(
            row![small(c.tr("fl-fill-sheet"), FillerMsg::FillSheet(n))]
                .push((pieces > 0).then(|| small(c.tr("fl-remove"), FillerMsg::RemoveSheet(n))))
                .spacing(theme::S1)
                .into(),
        )
    }

    /// The filler section of the result panel (`None` while the feature is off).
    pub(crate) fn filler_panel<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.settings.features.filler {
            return None;
        }
        let t = c.t;
        let job_button = button(text(c.tr("fl-job-button")).size(theme::FONT_S))
            .padding([5, 12])
            .style(theme::button(t, Btn::Ghost))
            .on_press(msg(FillerMsg::OpenJob));
        let Some(r) = self.result.as_ref().filter(|r| r.finished) else {
            return Some(column![section(c, c.tr("fl-title")), job_button].into());
        };
        let mode = self.doc.job.fill.mode.unwrap_or(self.settings.filler.mode);
        let mut col = column![
            section(c, c.tr("fl-title")),
            segmented(
                c,
                &[
                    (FillModeChoice::DeadZones, c.tr("fl-mode-dead")),
                    (FillModeChoice::AllFreeSpace, c.tr("fl-mode-all")),
                ],
                mode,
                |m| msg(FillerMsg::Mode(m)),
            ),
        ]
        .spacing(theme::S2);
        let button_of = |label: String, m: Option<FillerMsg>, kind: Btn| {
            button(text(label).size(theme::FONT_S))
                .padding([5, 12])
                .style(theme::button(t, kind))
                .on_press_maybe(m.map(msg))
        };
        if let Some(p) = &self.filler.preview {
            let (before, _) = utilization(&p.base);
            let (_, after) = utilization(&p.solution);
            let (mut cut, mut pierces) = (0.0, 0);
            for g in &p.solution.groups {
                cut += g.stats.filler_cut_length;
                pierces += g.stats.filler_pierces;
            }
            col = col
                .push(strong(c.tr("fl-preview"), theme::FONT_M))
                .push(body(c.i.ta("fl-added", &[("n", p.summary.total().into())])))
                .push(muted(
                    c,
                    c.i.ta(
                        "fl-util",
                        &[
                            ("before", format!("{:.1}", before * 100.0).into()),
                            ("after", format!("{:.1}", after * 100.0).into()),
                        ],
                    ),
                ))
                .push(muted(
                    c,
                    c.i.ta(
                        "fl-cut",
                        &[
                            ("m", format!("{:.1}", cut / 1000.0).into()),
                            ("pierces", pierces.into()),
                        ],
                    ),
                ));
            if p.summary.stopped_early {
                col = col.push(muted(c, c.tr("fl-stopped")));
            }
            if let Some(reason) = p.summary.nothing {
                col = col.push(muted(c, c.tr(reason_key(reason))));
            }
            for part in self.filler.library.iter().filter(|p| p.active) {
                let id = part.id.clone();
                let ticked = self.doc.job.fill.parts.get(&part.id).map_or(
                    self.settings.filler.selection == FillSelection::AllMatching,
                    |ch| ch.enabled,
                );
                let count = p
                    .summary
                    .added
                    .iter()
                    .find(|a| a.0 == part.id)
                    .map_or(0, |a| a.2);
                col = col.push(
                    checkbox(ticked)
                        .label(format!("{}  ×{count}", part.name))
                        .on_toggle(move |on| msg(FillerMsg::Tick(id.clone(), on)))
                        .size(16)
                        .text_size(theme::FONT_S),
                );
            }
            if self.filler.asked {
                col = col.push(
                    checkbox(self.filler.remember)
                        .label(c.tr("fl-dont-ask"))
                        .on_toggle(|on| msg(FillerMsg::Remember(on)))
                        .size(16)
                        .text_size(theme::FONT_S),
                );
            }
            col = col.push(
                row![
                    button_of(
                        c.tr("fl-apply"),
                        (p.summary.total() > 0).then_some(FillerMsg::Apply),
                        Btn::Primary
                    ),
                    button_of(c.tr("fl-cancel"), Some(FillerMsg::Cancel), Btn::Secondary),
                ]
                .spacing(theme::S2),
            );
        } else if self.filler.waiting() || self.filling() {
            col = col.push(muted(c, c.tr("fl-working")));
        } else {
            let have = filler_count(&r.solution);
            if have > 0 {
                let (_, with) = utilization(&r.solution);
                col = col.push(muted(
                    c,
                    c.i.ta(
                        "fl-in-layout",
                        &[
                            ("n", have.into()),
                            ("util", format!("{:.1}", with * 100.0).into()),
                        ],
                    ),
                ));
            }
            col = col.push(
                row![
                    button_of(
                        c.tr("fl-fill"),
                        self.can_fill().then_some(FillerMsg::Fill),
                        Btn::Primary
                    ),
                    button_of(
                        c.tr("fl-remove"),
                        (have > 0 && self.can_fill()).then_some(FillerMsg::Remove),
                        Btn::Secondary
                    ),
                ]
                .spacing(theme::S2),
            );
        }
        Some(col.push(job_button).into())
    }

    /// The mark button of the library's selection bar.
    pub(crate) fn filler_mark<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.settings.features.filler {
            return None;
        }
        let all = self
            .lib
            .page
            .rows
            .iter()
            .filter(|r| self.lib.selected.contains(&r.part.id))
            .all(|r| r.part.is_filler);
        let key = if all { "fl-unmark" } else { "fl-mark" };
        Some(
            button(text(c.tr(key)).size(theme::FONT_S)) // i18n-ok: key
                .padding([5, 10])
                .style(theme::button(c.t, Btn::Secondary))
                .on_press(msg(FillerMsg::Mark(!all)))
                .into(),
        )
    }

    /// The limits of the selected filler part, in the library's details column.
    pub(crate) fn filler_details<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.settings.features.filler || !self.single_part()?.part.is_filler {
            return None;
        }
        let id = self.single_part()?.part.id.clone();
        let p = &self.lib.page.rows.iter().find(|r| r.part.id == id)?.part;
        let f = self.form_of(&id)?;
        let input = |label: &str, value: &str, which: FormField| {
            field(
                c,
                c.tr(label), // i18n-ok: key
                self.limit_input(c, &p.id, value, which),
            )
        };
        let active = id.clone();
        let col = column![
            section(c, c.tr("fl-part")),
            toggler(p.filler_active)
                .label(c.tr("fl-active"))
                .on_toggle(move |v| msg(FillerMsg::Active(active.clone(), v)))
                .size(18)
                .text_size(theme::FONT_S),
            row![
                input("fl-priority", &f.priority, FormField::Priority),
                input("fl-needed", &f.needed, FormField::Needed),
            ]
            .spacing(theme::S2),
            row![
                input("fl-per-sheet", &f.per_sheet, FormField::PerSheet),
                input("fl-per-job", &f.per_job, FormField::PerJob),
            ]
            .spacing(theme::S2),
            muted(c, c.tr("fl-materials")),
            self.material_chips(c, p),
            button(text(c.tr("fl-save")).size(theme::FONT_S))
                .padding([5, 12])
                .style(theme::button(c.t, Btn::Primary))
                .on_press(msg(FillerMsg::Save(id))),
        ]
        .spacing(theme::S2);
        Some(col.width(Length::Fill).into())
    }

    /// Keeps the answer to the question after a run, if asked to.
    fn remember_answer(&mut self, answer: AutoMode) {
        if std::mem::take(&mut self.filler.asked) && std::mem::take(&mut self.filler.remember) {
            self.settings.filler.after_nest = answer;
            self.save_settings();
        }
    }

    /// Whether to fill right after a run (`filler.after_nest`).
    pub(crate) fn fill_after_nest(&mut self) {
        match self.settings.filler.after_nest {
            AutoMode::Off => {}
            mode => {
                self.filler.asked = mode == AutoMode::Ask;
                self.filler.remember = false;
                self.start_fill(mode == AutoMode::Auto);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_ui::{LibMsg, LibTab};
    use nest_core::library::Quality;
    use nest_core::project::{Job, JobItem};
    use nest_core::settings::AppSettings;
    use nest_store::actor::StoreActor;
    use std::time::{Duration, Instant};

    #[track_caller]
    fn wait(app: &mut App, done: impl Fn(&App) -> bool) {
        let t = Instant::now();
        loop {
            let _ = app.update(Message::Tick);
            if !app.busy() && app.run.is_none() && app.lib.waiting == 0 && done(app) {
                return;
            }
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "timed out: {} {} {} {:?}",
                app.busy(),
                app.lib.waiting,
                app.import.is_some(),
                app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    fn send(app: &mut App, m: Message) {
        let _ = app.update(m);
        wait(app, |_| true);
    }

    fn pieces(app: &App) -> u64 {
        app.doc.solution.as_ref().map_or(0, filler_count)
    }

    fn square(mm: f64) -> nest_geom::PartGeometry {
        use nest_geom::{Contour, Edge, Island, P2};
        let pts = [(0.0, 0.0), (mm, 0.0), (mm, mm), (0.0, mm)].map(|(x, y)| P2 { x, y });
        nest_geom::PartGeometry {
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
            ..nest_geom::PartGeometry::default()
        }
    }

    fn corpus_file(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/dxf/synthetic")
            .join(name)
    }

    /// Mark a library part, nest, preview, apply, undo, redo, save, reopen, remove.
    #[test]
    fn filling_flows_through_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tag.dxf");
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/dxf/synthetic/plate_with_holes.dxf");
        std::fs::copy(corpus, &file).unwrap();

        let (mut app, _) = App::new();
        let (actor, _) = StoreActor::start(Some(dir.path().join("library.sqlite"))).unwrap();
        app.store = Some(actor.handle());
        app.settings = AppSettings::default();
        app.settings.features.filler = true;
        app.doc.job = Job::new(&app.settings);
        app.doc.job.quality = Quality::Fast;
        app.doc.job.time_limit_s = 1;

        // a part in the library, marked as filler with a limit
        send(&mut app, Message::Library(LibMsg::Open(LibTab::Parts)));
        let _ = app.update(Message::Dropped(file));
        wait(&mut app, |a| {
            a.import.as_ref().is_none_or(|s| s.loading == 0)
        });
        if app.import.is_some() {
            let _ = app.update(Message::Import(crate::importer::ImportMsg::Confirm));
        }
        wait(&mut app, |a| a.import.is_none());
        send(&mut app, Message::Library(LibMsg::Open(LibTab::Parts)));
        wait(&mut app, |a| a.lib.page.total == 1);
        let id = app.lib.page.rows[0].part.id.clone();
        app.lib.selected = [id].into_iter().collect();
        send(&mut app, msg(FillerMsg::Mark(true)));
        send(&mut app, Message::Library(LibMsg::Open(LibTab::Parts)));
        app.lib.selected = [app.lib.page.rows[0].part.id.clone()].into_iter().collect();
        assert!(app.lib.page.rows[0].part.is_filler);
        let part_id = app.lib.page.rows[0].part.id.clone();
        send(
            &mut app,
            msg(FillerMsg::Form(
                part_id.clone(),
                FormField::PerJob,
                "3".into(),
            )),
        );
        send(&mut app, msg(FillerMsg::Save(part_id.clone())));
        send(&mut app, Message::Library(LibMsg::Close));
        send(&mut app, Message::Library(LibMsg::Close));

        // the default asks: nesting is followed by a preview
        let uid = app.doc.job.next_uid();
        let item = JobItem::new(uid, "big", "big.dxf", &square(600.0), 2, 4, true).unwrap();
        assert!(app.exec(Command::AddItems { items: vec![item] }));
        let _ = app.update(Message::Nest);
        wait(&mut app, |a| a.filler.preview.is_some());
        let preview = app.filler.preview.as_ref().unwrap();
        assert_eq!(preview.summary.total(), 3);
        assert_eq!(pieces(&app), 0, "nothing changes before Apply");

        send(&mut app, msg(FillerMsg::Apply));
        wait(&mut app, |a| {
            a.result.as_ref().and_then(|r| r.valid()) == Some(true)
        });
        assert_eq!(pieces(&app), 3);
        assert!(!app.stale, "filler does not make the layout old");
        assert_eq!(app.doc.job.items.len(), 1);

        send(&mut app, Message::Undo);
        assert_eq!(pieces(&app), 0);
        send(&mut app, Message::Redo);
        assert_eq!(pieces(&app), 3);

        // saved and reopened layouts keep the filler
        send(&mut app, Message::Save);
        wait(&mut app, |a| a.lib.open_nest.is_some());
        let saved = app.lib.open_nest.clone().unwrap();
        send(&mut app, Message::ClearJob);
        send(
            &mut app,
            Message::Library(LibMsg::OpenNest(saved.nest_id.clone())),
        );
        wait(&mut app, |a| a.result.is_some());
        assert_eq!(pieces(&app), 3);
        wait(&mut app, |a| {
            a.result.as_ref().and_then(|r| r.valid()) == Some(true)
        });

        send(&mut app, msg(FillerMsg::Remove));
        assert_eq!(pieces(&app), 0);
        assert!(app.doc.job.filled.is_empty());

        // a limit for this job only, then one sheet at a time
        send(&mut app, msg(FillerMsg::OpenJob));
        send(
            &mut app,
            msg(FillerMsg::JobPerJob(part_id.clone(), "2".into())),
        );
        send(&mut app, msg(FillerMsg::JobOk));
        assert!(app.modal.is_none());
        assert_eq!(app.doc.job.fill.parts[&part_id].max_per_job, Some(2));
        send(&mut app, msg(FillerMsg::FillSheet(0)));
        wait(&mut app, |a| a.filler.preview.is_some());
        send(&mut app, msg(FillerMsg::Apply));
        assert_eq!(pieces(&app), 2);
        send(&mut app, msg(FillerMsg::RemoveSheet(0)));
        assert_eq!(pieces(&app), 0);
        send(&mut app, Message::Undo);
        assert_eq!(pieces(&app), 2);

        // the manager: typed limits, a change to all ticked rows, priorities by moving rows
        send(&mut app, Message::Library(LibMsg::Open(LibTab::Parts)));
        app.filler.mark_imports = true;
        let second = dir.path().join("washer.dxf");
        std::fs::copy(corpus_file("bracket_x12.dxf"), &second).unwrap();
        let _ = app.update(Message::Dropped(second));
        wait(&mut app, |a| {
            a.import.as_ref().is_none_or(|s| s.loading == 0)
        });
        if app.import.is_some() {
            let _ = app.update(Message::Import(crate::importer::ImportMsg::Confirm));
        }
        wait(&mut app, |a| a.import.is_none());
        send(&mut app, Message::Library(LibMsg::View(PartView::Filler)));
        wait(&mut app, |a| a.lib.page.rows.len() >= 2);
        assert!(app.lib.page.rows.iter().all(|r| r.part.is_filler));
        let ids: Vec<String> = app
            .filler_rows()
            .iter()
            .map(|r| r.part.id.clone())
            .collect();
        for id in &ids {
            send(&mut app, msg(FillerMsg::Select(id.clone(), true)));
        }
        send(
            &mut app,
            msg(FillerMsg::Form(
                ids[0].clone(),
                FormField::Needed,
                "9".into(),
            )),
        );
        send(&mut app, msg(FillerMsg::Save(ids[0].clone())));
        assert!(
            app.lib
                .page
                .rows
                .iter()
                .all(|r| r.part.filler_needed == Some(9))
        );
        send(&mut app, msg(FillerMsg::Up(ids[1].clone())));
        assert_eq!(app.filler_rows()[0].part.id, ids[1]);
        send(&mut app, Message::Library(LibMsg::Close));

        // off: no button, nothing runs
        app.settings.features.filler = false;
        send(&mut app, msg(FillerMsg::Fill));
        assert!(app.filler.preview.is_none());
    }
}
