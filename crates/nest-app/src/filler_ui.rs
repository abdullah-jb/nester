//! Gap filler screens (PLAN §9.1): the panel beside a result with its preview, *Fill gaps* and *Remove
//! filler*, and the filler mark and limits in the library.

use crate::app::{App, Bg, BgKind, CanvasMode, Message, RunCtx, ToastKind};
use crate::library_ui::Reply;
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, body, field, muted, num_input, section, segmented, strong};
use iced::widget::{button, checkbox, column, row, text, toggler};
use iced::{Element, Length};
use nest_core::commands::Command;
use nest_core::filler::{FillSummary, FillerPart, NothingAdded};
use nest_core::settings::{AutoMode, FillModeChoice};
use nest_engine::solution::Solution;
use nest_store::library::{BatchEdit, PartQuery, PartView};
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
    // library
    Mark(bool),
    Active(bool),
    Form(FormField, String),
    Material(String, bool),
    Save,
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
    id: String,
    active: bool,
    priority: String,
    per_sheet: String,
    per_job: String,
    needed: String,
    materials: Vec<String>,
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
    /// Apply the result without a preview (`filler.after_nest = auto`).
    auto: bool,
    pub preview: Option<Preview>,
    /// The preview answers `filler.after_nest = ask`.
    asked: bool,
    remember: bool,
    form: Option<Form>,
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

fn msg(m: FillerMsg) -> Message {
    Message::Filler(m)
}

impl App {
    /// The result can be filled: a finished, current layout and the feature on for this job.
    fn can_fill(&self) -> bool {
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
        self.filler.auto = auto;
        self.filler.preview = None;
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
                self.run_fill();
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
        // fillers already there are replaced
        let clean = ctx.plan.remove_fillers(&base, None, true);
        let mut plan = ctx.plan.clone();
        plan.add_fillers(&job, &self.settings, &self.filler.library);
        let geo = self.geo.clone();
        self.spawn_bg("task-fill", BgKind::Fill, move |task| {
            let (solution, summary) = plan
                .fill(&clean, None, &task.cancel_token())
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

    fn remove_fill(&mut self) {
        let (Some(r), Some(doc)) = (&self.result, &self.doc.solution) else {
            return;
        };
        let solution = r.ctx.plan.remove_fillers(doc, None, true);
        let mut plan = r.ctx.plan.clone();
        plan.parts.truncate(plan.job_part_count());
        plan.filler = None;
        let ctx = Arc::new(RunCtx::of(plan, &self.doc.job, &self.geo));
        self.commit_fill(solution, ctx);
    }

    pub(crate) fn filler_update(&mut self, m: FillerMsg) {
        match m {
            FillerMsg::Fill => {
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
            FillerMsg::Remove => self.remove_fill(),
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
                    self.filler.form = None;
                    self.request(move |s| s.batch_edit(&ids, &edit).map(|()| Reply::Done(None)));
                }
            }
            FillerMsg::Active(on) => {
                if let Some(f) = self.form_mut() {
                    f.active = on;
                }
            }
            FillerMsg::Form(field, v) => {
                if let Some(f) = self.form_mut() {
                    match field {
                        FormField::Priority => f.priority = v,
                        FormField::PerSheet => f.per_sheet = v,
                        FormField::PerJob => f.per_job = v,
                        FormField::Needed => f.needed = v,
                    }
                }
            }
            FillerMsg::Material(label, on) => {
                if let Some(f) = self.form_mut() {
                    f.materials.retain(|m| *m != label);
                    if on {
                        f.materials.push(label);
                    }
                }
            }
            FillerMsg::Save => self.save_limits(),
        }
    }

    /// The stored limits of the selected library part, unless they are being edited.
    fn current_form(&self) -> Option<Form> {
        let p = &self.single_part()?.part;
        if let Some(f) = &self.filler.form
            && f.id == p.id
        {
            return Some(f.clone());
        }
        let num = |n: Option<u32>| n.map_or(String::new(), |n| n.to_string());
        Some(Form {
            id: p.id.clone(),
            active: p.filler_active,
            priority: p.filler_priority.map_or(String::new(), |n| n.to_string()),
            per_sheet: num(p.filler_max_per_sheet),
            per_job: num(p.filler_max),
            needed: num(p.filler_needed),
            materials: p.filler_materials.clone(),
        })
    }

    fn form_mut(&mut self) -> Option<&mut Form> {
        let f = self.current_form()?;
        self.filler.form = Some(f);
        self.filler.form.as_mut()
    }

    fn save_limits(&mut self) {
        let Some(f) = self.current_form() else {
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
        self.filler.form = None;
        self.request(move |s| {
            let mut p = s.part(&f.id)?;
            p.filler_active = f.active;
            p.filler_priority = priority;
            p.filler_max_per_sheet = per_sheet;
            p.filler_max = per_job;
            p.filler_needed = needed;
            p.filler_materials = f.materials;
            s.update_part(&p)?;
            Ok(Reply::Done(None))
        });
    }

    /// The filler section of the result panel (`None` while the feature is off).
    pub(crate) fn filler_panel<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if !self.settings.features.filler {
            return None;
        }
        let t = c.t;
        let r = self.result.as_ref().filter(|r| r.finished)?;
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
                    self.settings.filler.selection
                        == nest_core::settings::FillSelection::AllMatching,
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
                col = col.push(muted(c, c.i.ta("fl-in-layout", &[("n", have.into())])));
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
        Some(col.into())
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
        let f = self.current_form()?;
        let input = |label: &str, value: &str, field_id: FormField| {
            field(
                c,
                c.tr(label), // i18n-ok: key
                num_input(c, value, 90.0, move |v| msg(FillerMsg::Form(field_id, v))),
            )
        };
        let mut col = column![
            section(c, c.tr("fl-part")),
            toggler(f.active)
                .label(c.tr("fl-active"))
                .on_toggle(|v| msg(FillerMsg::Active(v)))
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
        ]
        .spacing(theme::S2);
        for m in &self.settings.materials {
            let label = m.label();
            let on = f.materials.contains(&label);
            col = col.push(
                checkbox(on)
                    .label(label.clone())
                    .on_toggle(move |v| msg(FillerMsg::Material(label.clone(), v)))
                    .size(16)
                    .text_size(theme::FONT_S),
            );
        }
        col = col.push(
            button(text(c.tr("fl-save")).size(theme::FONT_S))
                .padding([5, 12])
                .style(theme::button(c.t, Btn::Primary))
                .on_press(msg(FillerMsg::Save)),
        );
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
        send(
            &mut app,
            msg(FillerMsg::Form(FormField::PerJob, "3".into())),
        );
        send(&mut app, msg(FillerMsg::Save));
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

        // off: no button, nothing runs
        app.settings.features.filler = false;
        send(&mut app, msg(FillerMsg::Fill));
        assert!(app.filler.preview.is_none());
    }
}
