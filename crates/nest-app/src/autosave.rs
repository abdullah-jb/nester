//! Autosave, crash recovery and reopening the last job (PLAN §12).
//!
//! The open job is written to `recovery\<job_id>.json.zst` while it has changes that are not saved in
//! the library, every `general.autosave_interval_s`, after each nest run and when the window closes.
//! `session.json` remembers which saved nest was open and whether the app closed normally:
//!
//! * closed normally and `general.reopen_last` is on: the job comes back without a question;
//! * otherwise unsaved work is restored, offered or set aside, as `general.restore_work` says;
//! * nothing unsaved and `general.reopen_last` is on: the last saved nest is opened.

use crate::app::{App, Message, RunCtx};
use crate::library_ui::{LibMsg, OpenNest};
use crate::theme::{self, Btn};
use crate::widgets::{Ctx, muted, strong, text_button};
use iced::widget::{checkbox, column, row};
use iced::{Element, Task};
use nest_core::commands::{Doc, History};
use nest_core::project::NestPlan;
use nest_core::recovery::{
    AppPaths, Autosaver, Instance, InstanceLock, Recovery, RecoveryError, Session, SessionNest,
};
use nest_core::settings::{AppSettings, AutoMode};
use nest_engine::solution::Solution;
use std::sync::Arc;
use std::time::Instant;

/// Messages of this module.
#[derive(Debug, Clone)]
pub enum Msg {
    Tick,
    Restore,
    Discard,
    Remember(bool),
    /// The window is closing.
    Closing,
}

/// Autosave state.
pub struct State {
    /// `None`: nothing is read or written (tests, no data folder, or a second window).
    recovery: Option<Recovery>,
    saver: Autosaver,
    interval: u32,
    session: Session,
    /// The open job differs from what the library has.
    unsaved: bool,
    /// The job name in the "Restore / Discard" question, while it is open.
    pub prompt: Option<String>,
    remember: bool,
    failed: bool,
    _lock: Option<InstanceLock>,
}

impl State {
    pub fn new(s: &AppSettings) -> State {
        let mut state = State::off(s.general.autosave_interval_s);
        // tests never touch the user's files
        let Some(paths) = AppPaths::standard().filter(|_| !cfg!(test)) else {
            return state;
        };
        if paths.create().is_err() {
            return state;
        }
        // two windows must not write over each other's recovery files: the first one owns them
        if let Ok(Instance::First(lock)) = InstanceLock::acquire(&paths.data) {
            state.recovery = Some(Recovery::new(&paths.recovery()));
            state._lock = Some(lock);
        }
        state
    }

    fn off(interval: u32) -> State {
        State {
            recovery: None,
            saver: Autosaver::new(u64::from(interval)),
            interval,
            session: Session::default(),
            unsaved: false,
            prompt: None,
            remember: false,
            failed: false,
            _lock: None,
        }
    }

    /// Autosave into `dir` (tests).
    #[cfg(test)]
    pub fn at(dir: &std::path::Path) -> State {
        let mut s = State::off(60);
        s.recovery = Some(Recovery::new(dir));
        s
    }

    /// The timer is needed.
    pub fn pending(&self) -> bool {
        self.recovery.is_some() && self.saver.pending()
    }
}

/// Every placement points at a row of the plan (settings may have changed since the file was
/// written).
fn fits(plan: &NestPlan, s: &Solution) -> bool {
    s.groups.len() == plan.groups.len()
        && s.groups.iter().all(|g| {
            g.sheets
                .iter()
                .flat_map(|sh| &sh.placements)
                .all(|p| (p.item as usize) < plan.parts.len())
        })
}

impl App {
    pub(crate) fn autosave_update(&mut self, m: Msg) -> Task<Message> {
        match m {
            Msg::Tick => {
                if self.recover.saver.due(Instant::now()) {
                    self.autosave_write();
                }
            }
            Msg::Remember(v) => self.recover.remember = v,
            Msg::Restore => {
                self.recover.prompt = None;
                if self.recover.remember {
                    self.settings.general.restore_work = AutoMode::Auto;
                    self.save_settings();
                }
                self.restore_work();
            }
            Msg::Discard => {
                self.recover.prompt = None;
                if self.recover.remember {
                    self.settings.general.restore_work = AutoMode::Off;
                    self.save_settings();
                }
                self.set_work_aside();
                if self.settings.general.reopen_last {
                    return self.reopen_nest();
                }
            }
            Msg::Closing => {
                // an unanswered question is asked again next time
                if self.recover.prompt.is_none() {
                    if self.recover.unsaved && self.recover.saver.enabled() {
                        self.autosave_write();
                    }
                    self.recover.session.clean = true;
                    self.write_session();
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    /// Brings back what was open last time. `files`: files were given on the command line.
    pub(crate) fn recover_on_start(&mut self, files: bool) -> Task<Message> {
        let Some(recovery) = self.recover.recovery.clone() else {
            return Task::none();
        };
        let last = recovery.read_session().unwrap_or_default();
        let closed = last.clean;
        self.recover.session = Session {
            clean: false,
            nest: last.nest,
        };
        self.write_session();
        let reopen = self.settings.general.reopen_last && !files;
        let key = self.recover.session.key().to_string();
        match recovery.load(&key) {
            Ok((_, info)) => match self.settings.general.restore_work {
                _ if closed && reopen => self.restore_work(),
                AutoMode::Auto => self.restore_work(),
                AutoMode::Ask => self.recover.prompt = Some(info.job_name),
                AutoMode::Off => {
                    self.set_work_aside();
                    if reopen {
                        return self.reopen_nest();
                    }
                }
            },
            Err(RecoveryError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                if reopen {
                    return self.reopen_nest();
                }
            }
            Err(e) => {
                self.autosave_failed("toast-recovery-damaged", e.to_string());
                self.set_work_aside();
            }
        }
        Task::none()
    }

    fn reopen_nest(&mut self) -> Task<Message> {
        match &self.recover.session.nest {
            Some(n) if self.store.is_some() => {
                let id = n.nest_id.clone();
                self.library_update(LibMsg::OpenNest(id))
            }
            _ => Task::none(),
        }
    }

    fn set_work_aside(&mut self) {
        if let Some(r) = &self.recover.recovery
            && let Err(e) = r.set_aside(self.recover.session.key())
        {
            self.autosave_failed("toast-autosave-failed", e.to_string());
        }
    }

    /// Puts the recovery file of the session on screen.
    fn restore_work(&mut self) {
        let Some(r) = &self.recover.recovery else {
            return;
        };
        let doc = match r.load(self.recover.session.key()) {
            Ok((doc, _)) => doc,
            Err(e) => {
                self.autosave_failed("toast-recovery-damaged", e.to_string());
                return;
            }
        };
        self.lib.open_nest = self.recover.session.nest.as_ref().map(|n| OpenNest {
            old: false,
            newer: false,
            job_id: n.job_id.clone(),
            nest_id: n.nest_id.clone(),
            name: n.name.clone(),
        });
        self.load_job(doc.job);
        if let Some(solution) = doc.solution {
            let plan = self.doc.job.plan(&self.settings);
            if fits(&plan, &solution) {
                let ctx = Arc::new(RunCtx {
                    plan,
                    uids: self.doc.job.items.iter().map(|i| i.uid).collect(),
                    names: self.doc.job.items.iter().map(|i| i.name.clone()).collect(),
                    geo: self.geo.clone(),
                    job: self.doc.job.clone(),
                });
                self.show_layout(ctx, solution);
            }
        }
        // the restored job is the starting point: undo must not empty it
        self.history = History::default();
        self.recover.unsaved = true;
        self.recover.saver.saved(Instant::now());
    }

    /// The job or its layout changed.
    pub(crate) fn autosave_changed(&mut self) {
        if self.recover.recovery.is_some() && self.recover.prompt.is_none() {
            self.recover.unsaved = true;
            self.recover.saver.mark_dirty();
        }
    }

    /// A nest run finished.
    pub(crate) fn autosave_after_run(&mut self) {
        if self.recover.saver.after_run(Instant::now()) {
            self.autosave_write();
        }
    }

    /// The library holds the job as it is now (saved, or just opened from it).
    pub(crate) fn autosave_saved(&mut self) {
        if self.recover.prompt.is_some() {
            return;
        }
        self.follow_open_nest();
        if let Some(r) = &self.recover.recovery
            && let Err(e) = r.discard(self.recover.session.key())
        {
            self.autosave_failed("toast-autosave-failed", e.to_string());
        }
        self.recover.unsaved = false;
        self.recover.saver.saved(Instant::now());
    }

    /// `general.autosave_interval_s` may have changed.
    pub(crate) fn autosave_settings_changed(&mut self) {
        let interval = self.settings.general.autosave_interval_s;
        if interval != self.recover.interval {
            self.recover.interval = interval;
            self.recover.saver = Autosaver::new(u64::from(interval));
            if self.recover.unsaved {
                self.recover.saver.mark_dirty();
            }
        }
    }

    /// Records which saved nest is open. Work kept under the old key was replaced by the user.
    fn follow_open_nest(&mut self) {
        let nest = self.lib.open_nest.as_ref().map(|n| SessionNest {
            job_id: n.job_id.clone(),
            nest_id: n.nest_id.clone(),
            name: n.name.clone(),
        });
        if nest == self.recover.session.nest {
            return;
        }
        let old = self.recover.session.key().to_string();
        self.recover.session.nest = nest;
        if old != self.recover.session.key()
            && let Some(r) = &self.recover.recovery
            && let Err(e) = r.set_aside(&old)
        {
            self.autosave_failed("toast-autosave-failed", e.to_string());
        }
        self.write_session();
    }

    fn write_session(&mut self) {
        if let Some(r) = &self.recover.recovery
            && let Err(e) = r.write_session(&self.recover.session)
        {
            self.autosave_failed("toast-autosave-failed", e.to_string());
        }
    }

    fn autosave_write(&mut self) {
        if self.recover.prompt.is_some() || self.recover.recovery.is_none() {
            return;
        }
        self.follow_open_nest();
        let Some(r) = &self.recover.recovery else {
            return;
        };
        let key = self.recover.session.key();
        let result = if self.doc.job.items.is_empty() {
            r.discard(key).map_err(RecoveryError::from)
        } else {
            // an outdated or unfinished layout is not worth keeping: the job is
            let keep_layout = !self.stale && self.run.is_none();
            r.save(
                key,
                &Doc {
                    job: self.doc.job.clone(),
                    solution: self.doc.solution.clone().filter(|_| keep_layout),
                    run: 0,
                },
            )
            .map(|_| ())
        };
        match result {
            Ok(()) => self.recover.failed = false,
            Err(e) => self.autosave_failed("toast-autosave-failed", e.to_string()),
        }
    }

    /// Reports a problem once, not at every timer tick.
    fn autosave_failed(&mut self, key: &str, e: String) {
        if !std::mem::replace(&mut self.recover.failed, true) {
            let m = self.i18n.ta(key, &[("e", e.into())]);
            self.toast(crate::app::ToastKind::Warning, m, None);
        }
    }

    /// The "Restore / Discard" dialog.
    pub(crate) fn restore_question<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        let name = self.recover.prompt.clone()?;
        let answer = |key: &str, m: Msg, kind: Btn| {
            text_button(c, c.tr(key), Some(Message::Autosave(m)), kind)
        };
        Some(
            column![
                strong(c.tr("restore-title"), theme::FONT_L),
                muted(c, c.i.ta("restore-question", &[("name", name.into())])),
                row![
                    answer("restore-yes", Msg::Restore, Btn::Primary),
                    answer("restore-no", Msg::Discard, Btn::Secondary),
                ]
                .spacing(theme::S2),
                checkbox(self.recover.remember)
                    .label(c.tr("dont-ask-again"))
                    .on_toggle(|v| Message::Autosave(Msg::Remember(v)))
                    .size(16)
                    .text_size(theme::FONT_M),
            ]
            .spacing(theme::S3)
            .padding(theme::S6)
            .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::project::JobItem;
    use nest_geom::{Contour, Island, P2, PartGeometry};

    fn app(dir: &std::path::Path) -> App {
        let mut a = App::new().0;
        a.recover = State::at(dir);
        a
    }

    fn add(a: &mut App) {
        let square = PartGeometry {
            islands: vec![Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(100.0, 0.0),
                    P2::new(100.0, 100.0),
                    P2::new(0.0, 100.0),
                ]),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        };
        let uid = a.doc.job.next_uid();
        let items = JobItem::new(uid, "sq", "sq.dxf", &square, 1, 4, true)
            .into_iter()
            .collect();
        assert!(a.exec(nest_core::commands::Command::AddItems { items }));
    }

    #[test]
    fn crash_is_offered_and_clean_close_is_silent() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app(dir.path());
        let _ = a.recover_on_start(false);
        add(&mut a);
        a.autosave_after_run(); // written, but the app never closes: a crash

        let mut b = app(dir.path());
        let _ = b.recover_on_start(false);
        assert!(b.recover.prompt.is_some() && b.doc.job.items.is_empty());
        let _ = b.autosave_update(Msg::Restore);
        assert_eq!(b.doc.job.items.len(), 1);
        assert!(!b.history.can_undo());
        let _ = b.autosave_update(Msg::Closing);

        let mut c = app(dir.path());
        let _ = c.recover_on_start(false);
        assert!(c.recover.prompt.is_none());
        assert_eq!(c.doc.job.items.len(), 1);
    }

    #[test]
    fn off_and_discard_keep_a_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app(dir.path());
        let _ = a.recover_on_start(false);
        add(&mut a);
        a.autosave_after_run();

        let mut b = app(dir.path());
        b.settings.general.restore_work = AutoMode::Off;
        let _ = b.recover_on_start(false);
        assert!(b.recover.prompt.is_none() && b.doc.job.items.is_empty());
        assert!(dir.path().join("unsaved.json.old").exists());
        assert!(!dir.path().join("unsaved.json.zst").exists());
    }

    #[test]
    fn a_cleared_job_leaves_nothing_to_restore() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app(dir.path());
        let _ = a.recover_on_start(false);
        add(&mut a);
        a.autosave_after_run();
        let _ = a.update(Message::ClearJob);
        let _ = a.autosave_update(Msg::Closing);
        assert!(!dir.path().join("unsaved.json.zst").exists());
    }
}
