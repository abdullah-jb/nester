//! Import (PLAN §7.5, S1, S2, S14): files are read in the background, the dialog shows parts, quantities,
//! problems and the importer's questions; answering a question re-imports that file.

use crate::i18n::{Arg, I18n};
use crate::icons;
use crate::scene::ItemGeo;
use crate::sheet_canvas::Thumb;
use crate::theme::{self, Btn};
use crate::widgets::{
    Ctx, body, field, icon, ltr, mini_button, muted, num_input, pill, section, strong, text_button,
    tip,
};
use iced::widget::{
    Space, button, canvas, checkbox, column, container, pick_list, row, scrollable, text,
};
use iced::{Alignment, Element, Length};
use nest_core::settings::{AutoMode, ImportSettings};
use nest_dxf::{
    FileImport, ImportOptions, Issue, LayerRule, Location, Mode, Question, Role, Severity,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One file in the import dialog.
pub struct ImportFile {
    pub path: PathBuf,
    pub name: String,
    data: Arc<Vec<u8>>,
    pub opts: ImportOptions,
    pub fi: FileImport,
    /// Questions of the first import (kept so answered questions stay visible).
    pub questions: Vec<Question>,
    pub include: Vec<bool>,
    pub qty: Vec<u32>,
    pub qty_buf: Vec<String>,
    pub geo: Vec<Arc<ItemGeo>>,
    /// The file could not be read.
    pub error: Option<String>,
    /// Names, editable before saving.
    pub names: Vec<String>,
    /// The library part with the same shape, per part.
    pub matches: Vec<Option<Match>>,
    /// Use the library part instead of a new one.
    pub link: Vec<bool>,
    /// Subfolders between the dropped folder and the file.
    pub folders: Vec<String>,
}

/// A library part that already has this shape.
#[derive(Clone)]
pub struct Match {
    pub id: String,
    pub rev: u32,
    pub name: String,
    pub geometry: nest_geom::PartGeometry,
    pub symmetry: u32,
    pub mirror_symmetric: bool,
    pub defaults: nest_core::library_ops::PartDefaults,
}

/// Where the imported parts go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dest {
    /// Into the library and the open job.
    Job,
    /// Into the library only.
    Library,
}

impl ImportFile {
    /// Reads and imports a file (runs on a background thread).
    pub fn load(path: &Path, opts: &ImportOptions) -> ImportFile {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.display().to_string());
        let (data, error) = match std::fs::read(path) {
            Ok(d) => (d, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        let mut f = ImportFile {
            path: path.to_path_buf(),
            name,
            data: Arc::new(data),
            opts: opts.clone(),
            fi: nest_dxf::import_bytes(&[], "", opts),
            questions: Vec::new(),
            include: Vec::new(),
            qty: Vec::new(),
            qty_buf: Vec::new(),
            geo: Vec::new(),
            error,
            names: Vec::new(),
            matches: Vec::new(),
            link: Vec::new(),
            folders: Vec::new(),
        };
        f.reimport();
        f.questions = f.fi.questions.clone();
        f
    }

    /// Runs the importer again with the current options.
    pub fn reimport(&mut self) {
        // the importer never panics on user input (G9); guard anyway so one file cannot close the app
        let data = self.data.clone();
        let (name, opts) = (self.name.clone(), self.opts.clone());
        let fi = std::panic::catch_unwind(move || nest_dxf::import_bytes(&data, &name, &opts));
        match fi {
            Ok(fi) => self.fi = fi,
            Err(_) => {
                self.error = Some("internal error while reading this file".into());
                self.fi.parts.clear();
            }
        }
        self.include = vec![true; self.fi.parts.len()];
        self.qty = self.fi.parts.iter().map(|p| p.quantity.max(1)).collect();
        self.qty_buf = self.qty.iter().map(u32::to_string).collect();
        self.names = self.fi.parts.iter().map(|p| p.name.clone()).collect();
        self.matches = self.fi.parts.iter().map(|_| None).collect();
        self.link = vec![false; self.fi.parts.len()];
        self.geo = self
            .fi
            .parts
            .iter()
            .map(|p| Arc::new(ItemGeo::new(&p.geometry)))
            .collect();
    }

    /// The file's bytes (kept with the library revision).
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    fn count(&self, s: Severity) -> usize {
        self.fi.issues.iter().filter(|i| i.severity == s).count()
    }

    /// Needs the user's attention: questions, errors, or nothing importable.
    pub fn needs_attention(&self) -> bool {
        self.error.is_some()
            || !self.questions.is_empty()
            || self.count(Severity::Error) > 0
            || self.fi.parts.is_empty()
    }

    /// Pieces that will be imported.
    pub fn pieces(&self) -> u64 {
        self.include
            .iter()
            .zip(&self.qty)
            .filter(|(i, _)| **i)
            .map(|(_, q)| u64::from(*q))
            .sum()
    }

    fn parts_included(&self) -> usize {
        self.include.iter().filter(|i| **i).count()
    }
}

/// The open import dialog.
pub struct ImportSession {
    pub files: Vec<ImportFile>,
    pub selected: usize,
    pub loading: usize,
    pub only_when_needed: bool,
    pub dest: Dest,
    /// Category for every new part.
    pub category: Option<String>,
    /// Category list: (id, path).
    pub categories: Vec<(String, String)>,
    /// Tags for every new part, comma separated.
    pub tags: String,
    /// One category per subfolder.
    pub folder_categories: bool,
    /// Answers to keep for later imports ("don't ask again"), at most one per question.
    pub remember: Vec<Answer>,
}

/// Messages of the dialog.
#[derive(Debug, Clone)]
pub enum ImportMsg {
    Select(usize),
    Include(usize, bool),
    IncludeAll(bool),
    Qty(usize, String),
    Answer(Answer),
    LayerRole(String, Role),
    OnlyWhenNeeded(bool),
    Remove(usize),
    Confirm,
    Cancel,
    Name(usize, String),
    Link(usize, bool),
    Category(Option<String>),
    Tags(String),
    FolderCategories(bool),
    /// "Don't ask again" on a question card: keep this answer for later imports (R4).
    Remember(Answer, bool),
}

/// An answer to one of the importer's questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Border(bool),
    Split(bool),
    OpenPathsAsMarks(bool),
    QtyFromName(bool),
    Dedupe(bool),
}

impl Answer {
    fn same_question(self, other: Answer) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// Writes the answer to its `import.*` setting, so the question stops coming.
    pub fn store(self, s: &mut ImportSettings) {
        let (field, yes) = match self {
            Answer::Border(y) => (&mut s.sheet_border, y),
            Answer::Split(y) => (&mut s.arranged_file, y),
            Answer::OpenPathsAsMarks(y) => (&mut s.open_paths, y),
            Answer::QtyFromName(y) => (&mut s.qty_from_filename, y),
            Answer::Dedupe(y) => (&mut s.dedupe_in_file, y),
        };
        *field = if yes { AutoMode::Auto } else { AutoMode::Off };
    }
}

/// Expands folders into their DXF files (recursive), keeps files, sorted, unique.
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(p: &Path, out: &mut Vec<PathBuf>, depth: u32) {
        if p.is_dir() {
            if depth > 8 {
                return;
            }
            if let Ok(rd) = std::fs::read_dir(p) {
                let mut v: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
                v.sort();
                for q in v {
                    walk(&q, out, depth + 1);
                }
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) {
            out.push(p.to_path_buf());
        }
    }
    let mut out = Vec::new();
    for p in paths {
        walk(p, &mut out, 0);
    }
    out.dedup();
    out
}

/// Imports files in parallel (call on a background thread).
pub fn load_all(paths: &[PathBuf], opts: &ImportOptions) -> Vec<ImportFile> {
    let n = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, 8);
    let chunk = paths.len().div_ceil(n).max(1);
    let mut out: Vec<(usize, ImportFile)> = std::thread::scope(|s| {
        let handles: Vec<_> = paths
            .chunks(chunk)
            .enumerate()
            .map(|(k, ch)| {
                s.spawn(move || {
                    ch.iter()
                        .enumerate()
                        .map(|(j, p)| (k * chunk + j, ImportFile::load(p, opts)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, f)| f).collect()
}

impl ImportSession {
    /// Handles a dialog message; returns true when the dialog wants to close with `confirm`.
    pub fn update(&mut self, m: ImportMsg) {
        match m {
            ImportMsg::Select(i) => self.selected = i.min(self.files.len().saturating_sub(1)),
            ImportMsg::Include(p, on) => {
                if let Some(f) = self.files.get_mut(self.selected)
                    && let Some(x) = f.include.get_mut(p)
                {
                    *x = on;
                }
            }
            ImportMsg::IncludeAll(on) => {
                if let Some(f) = self.files.get_mut(self.selected) {
                    f.include.iter_mut().for_each(|x| *x = on);
                }
            }
            ImportMsg::Qty(p, s) => {
                if let Some(f) = self.files.get_mut(self.selected) {
                    if let Some(b) = f.qty_buf.get_mut(p) {
                        *b = s.clone();
                    }
                    if let (Ok(q), Some(x)) = (s.trim().parse::<u32>(), f.qty.get_mut(p))
                        && (1..=1_000_000).contains(&q)
                    {
                        *x = q;
                    }
                }
            }
            ImportMsg::Remember(a, on) => {
                self.remember.retain(|r| !r.same_question(a));
                if on {
                    self.remember.push(a);
                }
            }
            ImportMsg::Answer(a) => {
                // a remembered question follows the latest answer
                for r in self.remember.iter_mut().filter(|r| r.same_question(a)) {
                    *r = a;
                }
                if let Some(f) = self.files.get_mut(self.selected) {
                    let set =
                        |m: &mut Mode, yes: bool| *m = if yes { Mode::Auto } else { Mode::Off };
                    match a {
                        Answer::Border(y) => set(&mut f.opts.sheet_border, y),
                        Answer::Split(y) => set(&mut f.opts.arranged_file, y),
                        Answer::OpenPathsAsMarks(y) => set(&mut f.opts.open_paths, y),
                        Answer::QtyFromName(y) => set(&mut f.opts.qty_from_filename, y),
                        Answer::Dedupe(y) => set(&mut f.opts.dedupe_in_file, y),
                    }
                    f.reimport();
                }
            }
            ImportMsg::LayerRole(layer, role) => {
                if let Some(f) = self.files.get_mut(self.selected) {
                    f.opts.layer_rules.retain(|r| r.pattern != layer);
                    f.opts.layer_rules.insert(0, LayerRule::new(&layer, role));
                    f.reimport();
                }
            }
            ImportMsg::OnlyWhenNeeded(on) => self.only_when_needed = on,
            ImportMsg::Remove(i) => {
                if i < self.files.len() {
                    self.files.remove(i);
                }
                self.selected = self.selected.min(self.files.len().saturating_sub(1));
            }
            ImportMsg::Name(p, s) => {
                if let Some(n) = self
                    .files
                    .get_mut(self.selected)
                    .and_then(|f| f.names.get_mut(p))
                {
                    *n = s;
                }
            }
            ImportMsg::Link(p, on) => {
                if let Some(l) = self
                    .files
                    .get_mut(self.selected)
                    .and_then(|f| f.link.get_mut(p))
                {
                    *l = on;
                }
            }
            ImportMsg::Category(c) => self.category = c,
            ImportMsg::Tags(t) => self.tags = t,
            ImportMsg::FolderCategories(on) => self.folder_categories = on,
            ImportMsg::Confirm | ImportMsg::Cancel => {}
        }
    }

    fn totals(&self) -> (usize, u64) {
        (
            self.files.iter().map(ImportFile::parts_included).sum(),
            self.files.iter().map(ImportFile::pieces).sum(),
        )
    }

    /// The dialog.
    pub fn view<'a>(&'a self, c: Ctx<'a>) -> Element<'a, ImportMsg> {
        let t = c.t;
        let (parts, pieces) = self.totals();
        let header = row![
            icon(icons::FILE_PLUS, 20.0, t.accent),
            column![
                strong(c.tr("import-title"), theme::FONT_XL),
                muted(
                    c,
                    c.i.ta(
                        "import-summary",
                        &[
                            ("files", self.files.len().into()),
                            ("parts", parts.into()),
                            ("pieces", pieces.into())
                        ]
                    )
                ),
            ]
            .spacing(2),
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center);

        // file list
        let mut list = column![].spacing(2);
        for (i, f) in self.files.iter().enumerate() {
            let (ic, col) =
                if f.error.is_some() || f.count(Severity::Error) > 0 || f.fi.parts.is_empty() {
                    (icons::CIRCLE_X, t.danger)
                } else if !f.questions.is_empty() || f.count(Severity::Warning) > 0 {
                    (icons::TRIANGLE_ALERT, t.warning)
                } else {
                    (icons::CIRCLE_CHECK, t.success)
                };
            let content = row![
                icon(ic, 14.0, col),
                column![
                    text(&f.name).size(theme::FONT_M),
                    muted(
                        c,
                        c.i.ta(
                            "import-file-line",
                            &[
                                ("parts", f.fi.parts.len().into()),
                                ("pieces", f.pieces().into())
                            ]
                        )
                    ),
                ]
                .spacing(1)
                .width(Length::Fill),
                mini_button(
                    c,
                    icons::X,
                    ImportMsg::Remove(i),
                    t.muted,
                    c.tr("import-remove-file")
                ),
            ]
            .spacing(theme::S2)
            .align_y(Alignment::Center);
            list = list.push(tip(
                c,
                button(content)
                    .width(Length::Fill)
                    .padding([6, 8])
                    .style(theme::row_button(t, i == self.selected))
                    .on_press(ImportMsg::Select(i)),
                f.path.display().to_string(),
            ));
        }
        if self.loading > 0 {
            list = list.push(muted(
                c,
                c.i.ta("import-loading", &[("n", self.loading.into())]),
            ));
        }
        let left = container(scrollable(list).height(Length::Fill))
            .width(260)
            .height(Length::Fill)
            .padding(theme::S2)
            .style(theme::card(t));

        let detail: Element<'a, ImportMsg> = match self.files.get(self.selected) {
            Some(f) => self.file_view(c, f),
            None => container(muted(c, c.tr("import-empty")))
                .center(Length::Fill)
                .into(),
        };

        let footer = row![
            checkbox(self.only_when_needed)
                .label(c.tr("import-only-when-needed"))
                .on_toggle(ImportMsg::OnlyWhenNeeded)
                .size(16)
                .text_size(theme::FONT_S),
            Space::new().width(Length::Fill),
            text_button(c, c.tr("cancel"), Some(ImportMsg::Cancel), Btn::Secondary),
            text_button(
                c,
                c.i.ta("import-confirm", &[("parts", parts.into())]),
                (parts > 0 && self.loading == 0).then_some(ImportMsg::Confirm),
                Btn::Primary
            ),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);

        let mut cats = vec![CategoryItem(None, c.tr("lib-uncategorized"))];
        cats.extend(
            self.categories
                .iter()
                .map(|(id, path)| CategoryItem(Some(id.clone()), path.clone())),
        );
        let current = cats.iter().find(|x| x.0 == self.category).cloned();
        let style = theme::pick(t, current.as_ref());
        let mut batch = row![
            muted(c, c.tr("lib-category")),
            pick_list(cats, current, |x: CategoryItem| ImportMsg::Category(x.0))
                .text_size(theme::FONT_S)
                .padding([4, 8])
                .style(style)
                .menu_style(theme::menu(t)),
            muted(c, c.tr("lib-tags")),
            iced::widget::text_input(&c.tr("lib-tags-hint"), &self.tags)
                .on_input(ImportMsg::Tags)
                .size(theme::FONT_S)
                .padding([4, 8])
                .width(220)
                .style(theme::input(t)),
        ]
        .spacing(theme::S2)
        .align_y(Alignment::Center);
        if self.files.iter().any(|f| !f.folders.is_empty()) {
            batch = batch.push(
                checkbox(self.folder_categories)
                    .label(c.tr("lib-folder-categories"))
                    .on_toggle(ImportMsg::FolderCategories)
                    .size(16)
                    .text_size(theme::FONT_S),
            );
        }

        column![
            header,
            batch,
            row![
                left,
                container(detail).width(Length::Fill).height(Length::Fill)
            ]
            .spacing(theme::S3)
            .height(Length::Fill),
            footer
        ]
        .spacing(theme::S4)
        .padding(theme::S6)
        .into()
    }

    fn file_view<'a>(&'a self, c: Ctx<'a>, f: &'a ImportFile) -> Element<'a, ImportMsg> {
        let t = c.t;
        let mut col = column![].spacing(theme::S2);
        let units = if f.fi.units.assumed {
            c.i.ta("import-units-assumed", &[("u", f.fi.units.name.into())])
        } else {
            c.i.ta("import-units", &[("u", f.fi.units.name.into())])
        };
        col = col.push(
            row![
                strong(&f.name, theme::FONT_L),
                Space::new().width(Length::Fill),
                muted(
                    c,
                    format!(
                        "DXF {}{} · {} · {}",
                        f.fi.acadver,
                        if f.fi.binary { " (binary)" } else { "" },
                        units,
                        c.i.ta("import-layers", &[("n", f.fi.layers.len().into())])
                    )
                ),
            ]
            .align_y(Alignment::Center),
        );
        if let Some(e) = &f.error {
            col = col.push(
                container(body(
                    c.i.ta("import-read-error", &[("e", e.clone().into())]),
                ))
                .padding(theme::S3)
                .width(Length::Fill)
                .style(theme::tinted(t, t.danger)),
            );
        }
        // questions
        for q in &f.questions {
            if let Some(card) = question_card(c, f, q, &self.remember) {
                col = col.push(card);
            }
        }
        // parts
        col = col.push(
            row![
                section(c, c.i.ta("import-parts", &[("n", f.fi.parts.len().into())])),
                Space::new().width(Length::Fill),
                button(text(c.tr("import-all")).size(theme::FONT_S))
                    .style(theme::button(t, Btn::Ghost))
                    .on_press(ImportMsg::IncludeAll(true)),
                button(text(c.tr("import-none")).size(theme::FONT_S))
                    .style(theme::button(t, Btn::Ghost))
                    .on_press(ImportMsg::IncludeAll(false)),
            ]
            .align_y(Alignment::End),
        );
        if f.fi.parts.is_empty() && f.error.is_none() {
            col = col.push(
                container(body(c.tr("import-no-parts")))
                    .padding(theme::S3)
                    .width(Length::Fill)
                    .style(theme::tinted(t, t.warning)),
            );
        }
        let mut grid = column![].spacing(4);
        for (k, p) in f.fi.parts.iter().enumerate() {
            let g = f.geo.get(k).cloned();
            let thumb: Element<'a, ImportMsg> = match g {
                Some(g) => canvas(Thumb {
                    color: theme::part_color(k),
                    bg: t.bg,
                    geo: g,
                })
                .width(48)
                .height(48)
                .into(),
                None => Space::new().width(48).height(48).into(),
            };
            let m = nest_dxf::PartMetrics::of(p);
            let size = c.size(m.width_mm, m.height_mm);
            let mut info = format!("{size} {}", c.tr("unit-now"));
            let holes: usize = p.geometry.islands.iter().map(|i| i.holes.len()).sum();
            if holes > 0 {
                info.push_str(&format!(" · {}", c.i.ta("holes", &[("n", holes.into())])));
            }
            if p.geometry.islands.len() > 1 {
                info.push_str(&format!(" · {}", c.tr("import-block-part")));
            }
            let included = f.include.get(k).copied().unwrap_or(true);
            grid = grid.push(
                container(
                    row![
                        checkbox(included)
                            .on_toggle(move |on| ImportMsg::Include(k, on))
                            .size(16),
                        thumb,
                        column![
                            iced::widget::text_input("", f.names.get(k).map_or("", String::as_str))
                                .on_input(move |s| ImportMsg::Name(k, s))
                                .size(theme::FONT_M)
                                .padding([3, 6])
                                .style(theme::input(t)),
                            muted(c, info),
                            match f.matches.get(k).and_then(Option::as_ref) {
                                Some(m) => Element::from(
                                    checkbox(f.link.get(k).copied().unwrap_or(false))
                                        .label(c.i.ta(
                                            "lib-link-existing",
                                            &[("name", m.name.clone().into())]
                                        ))
                                        .on_toggle(move |on| ImportMsg::Link(k, on))
                                        .size(14)
                                        .text_size(theme::FONT_S)
                                ),
                                None => Space::new().into(),
                            }
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        field(
                            c,
                            c.tr("qty"),
                            num_input(
                                c,
                                f.qty_buf.get(k).map_or("", String::as_str),
                                72.0,
                                move |s| { ImportMsg::Qty(k, s) }
                            )
                        ),
                    ]
                    .spacing(theme::S3)
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .style(move |th| {
                    if included {
                        theme::card(t)(th)
                    } else {
                        theme::panel(t)(th)
                    }
                }),
            );
        }
        col = col.push(grid);
        // issues
        if !f.fi.issues.is_empty() {
            col = col.push(section(
                c,
                c.i.ta("import-issues", &[("n", f.fi.issues.len().into())]),
            ));
            for is in f.fi.issues.iter().take(200) {
                let (ic, colr) = match is.severity {
                    Severity::Error => (icons::CIRCLE_X, t.danger),
                    Severity::Warning => (icons::TRIANGLE_ALERT, t.warning),
                    Severity::Info => (icons::INFO, t.info),
                };
                let mut r = row![
                    icon(ic, 13.0, colr),
                    text(is.code.as_str())
                        .size(theme::FONT_S)
                        .color(t.muted)
                        .width(56),
                    text(issue_text(c.i, is))
                        .size(theme::FONT_S)
                        .width(Length::Fill),
                ]
                .spacing(theme::S2)
                .align_y(Alignment::Center);
                if is.auto_fixed {
                    r = r.push(pill(
                        c.tr("import-fixed"),
                        theme::with_alpha(t.success, 0.2),
                        t.success,
                    ));
                }
                col = col.push(r);
            }
        }
        // layers (advanced)
        if c.advanced && !f.fi.layers.is_empty() {
            col = col.push(section(c, c.tr("import-layer-table")));
            let roles = [Role::Cut, Role::Mark, Role::Ignore];
            for l in &f.fi.layers {
                let name = l.name.clone();
                col = col.push(
                    row![
                        text(&l.name).size(theme::FONT_S).width(Length::Fill),
                        muted(c, c.i.ta("import-entities", &[("n", l.entities.into())])),
                        pick_list(
                            roles.map(|r| RoleItem(r, c.tr(&format!("role-{}", r.as_str())))), // i18n-ok: key
                            Some(RoleItem(l.role, c.tr(&format!("role-{}", l.role.as_str())))), // i18n-ok: key
                            move |r: RoleItem| ImportMsg::LayerRole(name.clone(), r.0)
                        )
                        .text_size(theme::FONT_S)
                        .padding([3, 8])
                        .style(theme::pick(
                            t,
                            Some(&c.tr(&format!("role-{}", l.role.as_str())))
                        )) // i18n-ok: key
                        .menu_style(theme::menu(t)),
                    ]
                    .spacing(theme::S3)
                    .align_y(Alignment::Center),
                );
            }
        }
        scrollable(col.padding([0.0, theme::S3]))
            .height(Length::Fill)
            .into()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CategoryItem(Option<String>, String);

impl std::fmt::Display for CategoryItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct RoleItem(Role, String);

impl std::fmt::Display for RoleItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn question_card<'a>(
    c: Ctx<'a>,
    f: &'a ImportFile,
    q: &Question,
    remember: &[Answer],
) -> Option<Element<'a, ImportMsg>> {
    let t = c.t;
    let (title, yes_label, no_label, yes_on, mk): (
        String,
        String,
        String,
        bool,
        fn(bool) -> Answer,
    ) = match q {
        Question::SheetBorder { ambiguous } => (
            if *ambiguous {
                c.tr("q-border-ambiguous")
            } else {
                c.tr("q-border")
            },
            c.tr("q-border-remove"),
            c.tr("q-border-keep"),
            f.fi.border_removed,
            Answer::Border,
        ),
        Question::ArrangedFile { candidates } => (
            c.i.ta("q-arranged", &[("n", (*candidates).into())]),
            c.tr("q-arranged-split"),
            c.tr("q-arranged-block"),
            f.fi.arranged != Some(nest_dxf::ArrangedMode::Block),
            Answer::Split,
        ),
        Question::OpenPaths { count } => (
            c.i.ta("q-open-paths", &[("n", (*count).into())]),
            c.tr("q-open-paths-mark"),
            c.tr("q-open-paths-ignore"),
            f.opts.open_paths == Mode::Auto,
            Answer::OpenPathsAsMarks,
        ),
        Question::QuantityFromName { quantity } => (
            c.i.ta("q-qty-name", &[("n", (*quantity).into())]),
            c.tr("q-qty-name-use"),
            c.tr("q-qty-name-ignore"),
            f.opts.qty_from_filename != Mode::Off,
            Answer::QtyFromName,
        ),
        Question::DedupeInFile => (
            c.tr("q-dedupe"),
            c.tr("q-dedupe-group"),
            c.tr("q-dedupe-separate"),
            f.opts.dedupe_in_file != Mode::Off,
            Answer::Dedupe,
        ),
        Question::TinyContours { .. } => return None,
    };
    let kind = |on: bool| if on { Btn::Selected } else { Btn::Secondary };
    let current = mk(yes_on);
    // an ambiguous border is asked every time, so there is nothing to remember
    let can_remember = !matches!(q, Question::SheetBorder { ambiguous: true });
    let mut card = column![
        row![
            icon(icons::CIRCLE_HELP, 16.0, t.warning),
            body(title).width(Length::Fill),
            text_button(
                c,
                yes_label,
                Some(ImportMsg::Answer(mk(true))),
                kind(yes_on)
            ),
            text_button(
                c,
                no_label,
                Some(ImportMsg::Answer(mk(false))),
                kind(!yes_on)
            ),
        ]
        .spacing(theme::S3)
        .align_y(Alignment::Center)
    ]
    .spacing(theme::S2);
    if can_remember {
        card = card.push(
            checkbox(remember.iter().any(|r| r.same_question(current)))
                .label(c.tr("dont-ask-again"))
                .on_toggle(move |on| ImportMsg::Remember(current, on))
                .size(14)
                .text_size(theme::FONT_S),
        );
    }
    Some(
        container(card)
            .padding([8, 12])
            .width(Length::Fill)
            .style(theme::tinted(t, t.warning))
            .into(),
    )
}

/// The text of an import problem in the interface language (PLAN G12): the message of its code with
/// the structured arguments, then where it is.
fn issue_text(i: &I18n, is: &Issue) -> String {
    let args: Vec<(&str, Arg)> = is
        .args
        .iter()
        .map(|(name, v)| {
            // counts pick the plural form; everything else is shown as it is, left to right
            let arg = match v.parse::<u32>() {
                Ok(n) if *name == "count" => Arg::from(n),
                _ => Arg::from(ltr(v)),
            };
            (*name, arg)
        })
        .collect();
    let message = i.ta(&format!("issue-{}", is.code.as_str()), &args);
    let at = match is.location {
        None => return message,
        Some(Location::Point(p)) => i.ta(
            "issue-at-point",
            &[("point", ltr(&format!("({:.3}, {:.3})", p.x, p.y)).into())],
        ),
        Some(Location::Box(a, b)) => i.ta(
            "issue-at-box",
            &[(
                "box",
                ltr(&format!(
                    "({:.3}, {:.3})–({:.3}, {:.3})",
                    a.x, a.y, b.x, b.y
                ))
                .into(),
            )],
        ),
        Some(Location::Source {
            at,
            byte_offset: false,
        }) => i.ta("issue-at-line", &[("line", at.to_string().into())]),
        Some(Location::Source {
            at,
            byte_offset: true,
        }) => i.ta("issue-at-byte", &[("byte", at.to_string().into())]),
    };
    format!("{message} {at}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::settings::Language;
    use nest_dxf::IssueCode;

    #[test]
    fn dont_ask_again_keeps_the_latest_answer_of_that_question() {
        let mut s = ImportSession {
            files: Vec::new(),
            selected: 0,
            loading: 0,
            only_when_needed: false,
            dest: Dest::Job,
            category: None,
            categories: Vec::new(),
            tags: String::new(),
            folder_categories: false,
            remember: Vec::new(),
        };
        s.update(ImportMsg::Remember(Answer::Border(true), true));
        s.update(ImportMsg::Remember(Answer::Split(true), true));
        s.update(ImportMsg::Answer(Answer::Border(false)));
        s.update(ImportMsg::Remember(Answer::Split(true), false));
        assert_eq!(s.remember, [Answer::Border(false)]);

        let mut settings = ImportSettings::default();
        for a in &s.remember {
            a.store(&mut settings);
        }
        assert_eq!(settings.sheet_border, AutoMode::Off);
        assert_eq!(settings.arranged_file, AutoMode::Ask);
    }

    #[test]
    fn every_import_problem_reads_in_both_languages() {
        for lang in [Language::En, Language::Ar] {
            let i = I18n::new(lang);
            for code in IssueCode::ALL {
                let mut is = Issue::new(code).at(Location::Point(nest_geom::P2::new(1.0, 2.0)));
                for name in [
                    "block", "codepage", "gap", "reason", "scale", "size", "types", "units",
                ] {
                    is = is.arg(name, "x");
                }
                let s = issue_text(&i, &is.arg("count", 3));
                assert!(!s.contains('{') && !s.contains("issue-"), "{code}: {s}");
                let arabic = s.chars().any(|ch| ('\u{0600}'..='\u{06FF}').contains(&ch));
                assert_eq!(arabic, lang == Language::Ar, "{code}: {s}");
            }
        }
    }
}
