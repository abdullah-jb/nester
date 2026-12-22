//! Glue between the application and the comfort tools of PLAN §4.5: settings search, presets, the
//! machine page, the first-run wizard and settings files. Each tool lives in its own module.

use crate::app::{App, Message, Modal, Tab, ToastKind, tokens_for};
use crate::settings_more::{Change, reset_row};
use crate::theme::{self, Btn};
use crate::view::{Choice, styled_pick};
use crate::widgets::{Ctx, muted, setting_row, text_button};
use crate::{machine, presets, settings_search, wizard};
use iced::widget::{column, text_input};
use iced::{Element, Length, Task};
use nest_core::comfort::{apply_to_job, job_overrides, matching_preset, settings_from_export};
use nest_core::commands::Command;
use nest_core::layers::Preset;
use nest_core::model::{builtin_presets, new_id};
use nest_core::project::Job;
use nest_core::settings::OverwriteChoice;
use nest_core::settings::{AppSettings, Language, UiMode};
use nest_dxf::write::Overwrite;

#[derive(Debug, Clone)]
pub enum Msg {
    Search(String),
    /// Open the page of a search result; `true` = the row needs Advanced mode.
    Found(Tab, bool),
    Presets(presets::Msg),
    Machine(machine::Msg),
    Wizard(wizard::Msg),
    OpenWizard,
    ResetPrompts,
    /// One of the rows of `settings_more`.
    Change(Change),
    /// Put one settings row back to its default.
    ResetRow(String),
    /// Put one value of the open job back to the App default.
    ResetJob(&'static str),
    /// The answer to "these files exist".
    Overwrite(OverwriteChoice),
    RememberOverwrite(bool),
    ExportAll,
    ImportAll,
    /// A settings or preset file was written (`Ok(false)` = cancelled).
    Written(Result<bool, String>),
    SettingsRead(Option<Result<String, String>>),
    PresetRead(Option<Result<String, String>>),
}

pub struct State {
    pub query: String,
    /// For searching in English while the interface is Arabic.
    english: crate::i18n::I18n,
    pub presets: presets::State,
    pub machine: machine::State,
    pub wizard: Option<wizard::State>,
    /// What "changed" is measured against.
    pub defaults: AppSettings,
    /// How many files the export would replace, while the user is being asked.
    pub overwrite_ask: Option<usize>,
    pub overwrite_answer: Option<Overwrite>,
    pub overwrite_remember: bool,
}

fn all_presets(s: &AppSettings) -> Vec<Preset> {
    let mut v = builtin_presets();
    v.extend(s.presets.iter().cloned());
    v
}

impl State {
    pub fn new(s: &AppSettings, first_run: bool) -> State {
        State {
            query: String::new(),
            english: crate::i18n::I18n::new(Language::En),
            presets: presets::State {
                list: all_presets(s),
                name: String::new(),
            },
            machine: machine::State::default(),
            wizard: first_run.then(|| wizard::State::new(s)),
            defaults: AppSettings::default(),
            overwrite_ask: None,
            overwrite_answer: None,
            overwrite_remember: false,
        }
    }
}

/// Saves `text` to a file the user picks.
fn write_file(name: String, ext: &'static str, text: String) -> Task<Message> {
    Task::perform(
        async move {
            let Some(f) = rfd::AsyncFileDialog::new()
                .set_file_name(name)
                .add_filter(ext, &[ext])
                .save_file()
                .await
            else {
                return Ok(false);
            };
            std::fs::write(f.path(), text)
                .map(|()| true)
                .map_err(|e| e.to_string())
        },
        |r| Message::Comfort(Msg::Written(r)),
    )
}

/// Reads a small text file the user picks.
fn read_file(ext: &'static str, to: fn(Option<Result<String, String>>) -> Msg) -> Task<Message> {
    Task::perform(
        async move {
            let f = rfd::AsyncFileDialog::new()
                .add_filter(ext, &[ext])
                .pick_file()
                .await?;
            let path = f.path();
            // a settings or preset file is a few kilobytes
            let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= 1 << 20);
            Some(if small {
                std::fs::read_to_string(path).map_err(|e| e.to_string())
            } else {
                Err(path.display().to_string())
            })
        },
        move |r| Message::Comfort(to(r)),
    )
}

impl App {
    fn file_failed(&mut self, e: String) {
        let m = self.i18n.ta("toast-file-failed", &[("e", e.into())]);
        self.toast(ToastKind::Error, m, None);
    }

    fn say(&mut self, key: &str) {
        let m = self.tr(key);
        self.toast(ToastKind::Success, m, None);
    }

    fn refresh_presets(&mut self) {
        self.comfort.presets.list = all_presets(&self.settings);
        self.save_settings();
    }

    /// Takes over settings that changed as a whole (wizard, import).
    fn reload_settings(&mut self) {
        self.bufs.clear();
        self.i18n.lang = self.settings.general.language;
        self.tokens = tokens_for(&self.settings);
        self.comfort.machine.clear();
        self.comfort.presets.list = all_presets(&self.settings);
        self.settings_changed();
    }

    pub fn comfort_update(&mut self, m: Msg) -> Task<Message> {
        match m {
            Msg::Search(q) => self.comfort.query = q,
            Msg::Found(tab, advanced) => {
                self.comfort.query.clear();
                if advanced && !self.advanced() {
                    self.settings.general.ui_mode = UiMode::Advanced;
                    self.settings_changed();
                }
                self.modal = Some(Modal::Settings(tab));
            }
            Msg::Machine(m) => {
                if self.comfort.machine.update(m, &mut self.settings) {
                    self.save_settings();
                }
            }
            Msg::Presets(m) => return self.preset_effect(m),
            Msg::Change(m) => self.apply_change(m),
            Msg::ResetRow(label) => {
                let d = self.comfort.defaults.clone();
                if reset_row(&label, &mut self.settings, &d) {
                    self.comfort.machine.clear();
                    self.reload_settings();
                }
            }
            Msg::ResetJob(key) => {
                let n = &self.settings.nest;
                let mut job = self.doc.job.clone();
                match key {
                    "rotation" => job.rotation = n.rotation,
                    "quality" => job.quality = n.quality,
                    "objective" => job.objective = n.objective,
                    _ => {}
                }
                if job != self.doc.job {
                    self.bufs.clear();
                    self.exec(Command::SetJob {
                        job: Box::new(job),
                        old: None,
                    });
                }
            }
            Msg::RememberOverwrite(v) => self.comfort.overwrite_remember = v,
            Msg::Overwrite(o) => {
                if self.comfort.overwrite_remember {
                    self.settings.export.overwrite = o;
                    self.save_settings();
                }
                self.comfort.overwrite_ask = None;
                self.comfort.overwrite_answer = Some(match o {
                    OverwriteChoice::Overwrite => Overwrite::Overwrite,
                    _ => Overwrite::Rename,
                });
                return self.update(Message::DoExport);
            }
            Msg::OpenWizard => {
                self.modal = None;
                self.comfort.wizard = Some(wizard::State::new(&self.settings));
            }
            Msg::Wizard(m) => self.wizard_message(m),
            Msg::ResetPrompts => {
                self.settings.import.dialog_only_when_needed = false;
                self.settings.paste_mapping = None;
                self.settings.export.overwrite = OverwriteChoice::Ask;
                self.settings.general.restore_work = nest_core::settings::AutoMode::Ask;
                self.save_settings();
                self.say("toast-prompts-reset");
            }
            Msg::ExportAll => {
                return write_file("nest-settings.json".into(), "json", self.settings.to_json());
            }
            Msg::ImportAll => return read_file("json", Msg::SettingsRead),
            Msg::Written(Ok(true)) => self.say("toast-settings-exported"),
            Msg::Written(Ok(false)) | Msg::SettingsRead(None) | Msg::PresetRead(None) => {}
            Msg::Written(Err(e))
            | Msg::SettingsRead(Some(Err(e)))
            | Msg::PresetRead(Some(Err(e))) => self.file_failed(e),
            Msg::SettingsRead(Some(Ok(text))) => match settings_from_export(&text) {
                Ok(mut s) => {
                    // the window and the recent files belong to this PC
                    s.layout = self.settings.layout.clone();
                    s.recent = std::mem::take(&mut self.settings.recent);
                    self.settings = s;
                    self.reload_settings();
                    self.say("toast-settings-imported");
                }
                Err(e) => self.file_failed(e),
            },
            Msg::PresetRead(Some(Ok(text))) => match Preset::from_file(&text) {
                Ok(mut p) => {
                    p.id = new_id();
                    p.name = self.comfort.presets.free_name(&p.name);
                    let m = self
                        .i18n
                        .ta("toast-preset-imported", &[("name", p.name.clone().into())]);
                    self.settings.presets.push(p);
                    self.refresh_presets();
                    self.toast(ToastKind::Success, m, None);
                }
                Err(e) => self.file_failed(e),
            },
        }
        Task::none()
    }

    fn preset_effect(&mut self, m: presets::Msg) -> Task<Message> {
        match self.comfort.presets.update(m) {
            presets::Effect::None => {}
            presets::Effect::Apply(p) => {
                let mut job = self.doc.job.clone();
                apply_to_job(&self.settings, &p, &mut job);
                if job != self.doc.job {
                    self.bufs.clear();
                    self.exec(Command::SetJob {
                        job: Box::new(job),
                        old: None,
                    });
                }
            }
            presets::Effect::SaveCurrent(name) => {
                let (p, _) = Preset::new(&new_id(), &name, &job_overrides(&self.doc.job));
                self.settings.presets.push(p);
                self.refresh_presets();
                self.say("toast-preset-saved");
            }
            presets::Effect::Delete(id) => {
                self.settings.presets.retain(|p| p.id != id);
                self.refresh_presets();
            }
            presets::Effect::Export(p) => {
                let safe: String = p
                    .name
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '-' })
                    .collect();
                return write_file(format!("{safe}.nestpreset"), "nestpreset", p.to_file());
            }
            presets::Effect::Import => return read_file("nestpreset", Msg::PresetRead),
        }
        Task::none()
    }

    fn wizard_message(&mut self, m: wizard::Msg) {
        let Some(w) = &mut self.comfort.wizard else {
            return;
        };
        match w.update(m) {
            wizard::Effect::Stay => {}
            wizard::Effect::Language(l) => self.i18n.lang = l,
            wizard::Effect::Finish => {
                w.apply(&mut self.settings);
                self.comfort.wizard = None;
                // an untouched job takes the answers; a job with parts is left alone
                if self.doc.job.items.is_empty() {
                    self.doc.job = Job::new(&self.settings);
                }
                self.reload_settings();
            }
            wizard::Effect::Skip => {
                self.comfort.wizard = None;
                self.i18n.lang = self.settings.general.language;
                // writing the file stops the wizard from coming back
                self.save_settings();
            }
        }
    }

    /// The preset pick list of the quick bar; empty when the job was changed by hand.
    pub fn preset_picker<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let list = &self.comfort.presets.list;
        let choice = |p: &Preset| Choice(p.id.clone(), presets::display_name(c, p));
        let current = matching_preset(&self.settings, list, &self.doc.job).map(choice);
        styled_pick(
            c,
            list.iter().map(choice).collect(),
            current,
            |x: Choice<String>| Message::Comfort(Msg::Presets(presets::Msg::Apply(x.0))),
        )
        .placeholder(c.tr("preset-pick"))
        .width(150)
        .into()
    }

    pub fn presets_page<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let active = matching_preset(&self.settings, &self.comfort.presets.list, &self.doc.job);
        presets::page(&self.comfort.presets, c, active.map(|p| p.id.as_str()))
            .map(|m| Message::Comfort(Msg::Presets(m)))
    }

    pub fn search_box<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        text_input(&c.tr("search-settings"), &self.comfort.query)
            .on_input(|q| Message::Comfort(Msg::Search(q)))
            .size(theme::FONT_M)
            .padding([5, 8])
            .style(theme::input(c.t))
            .into()
    }

    /// The list that replaces the settings page while something is typed in the search box.
    pub fn search_results<'a>(&'a self, c: Ctx<'a>) -> Option<Element<'a, Message>> {
        if self.comfort.query.trim().is_empty() {
            return None;
        }
        let found = settings_search::find(
            &self.comfort.query,
            &self.i18n,
            &self.comfort.english,
            &self.settings,
        );
        let mut col = column![].spacing(2);
        if found.is_empty() {
            col = col.push(muted(c, c.tr("search-none")));
        }
        for x in found {
            let mut help = c.tr(x.tab.key());
            if x.advanced && !c.advanced {
                help = format!("{help} · {}", c.tr("search-advanced"));
            }
            col = col.push(setting_row(
                c,
                c.tr(x.label),
                help,
                text_button(
                    c,
                    c.tr("search-open"),
                    Some(Message::Comfort(Msg::Found(x.tab, x.advanced))),
                    Btn::Secondary,
                ),
            ));
        }
        Some(col.into())
    }

    /// Buttons at the bottom of the General page.
    pub fn general_extras<'a>(&'a self, c: Ctx<'a>) -> Element<'a, Message> {
        let button = |key: &str, m: Msg| {
            text_button(c, c.tr(key), Some(Message::Comfort(m)), Btn::Secondary)
                .width(Length::Fixed(260.0))
        };
        let mut col = column![
            button("set-wizard", Msg::OpenWizard),
            button("set-prompts", Msg::ResetPrompts),
            button("set-export-all", Msg::ExportAll),
            button("set-import-all", Msg::ImportAll),
        ]
        .spacing(theme::S2)
        .padding([theme::S3, 0.0]);
        if let Some(p) = crate::persist::path() {
            let path = p.display().to_string();
            col = col.push(muted(c, c.i.ta("set-file", &[("path", path.into())])));
        }
        col.into()
    }
}
