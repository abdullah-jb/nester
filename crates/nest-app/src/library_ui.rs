//! Library state and behaviour (PLAN §11.10): browsing, managing and quick-adding parts, the nests
//! library, saving and opening nests, backups and packages. Views are in `library_view.rs`.
//!
//! Every database request runs on the store thread; its answer comes back as a [`Reply`] through the
//! app's background channel, so the window never waits.

use crate::app::{App, CanvasMode, Message, RunCtx, ToastKind};
use crate::importer::{Dest, ImportFile, ImportSession, Match};
use crate::persist;
use crate::scene::ItemGeo;
use crate::shortcuts::Action;
use iced::Task;
use iced::keyboard::{Key, key::Named};
use nest_core::commands::{Command, ItemEdit};
use nest_core::library_ops::PartDefaults;
use nest_core::library_ops::{
    JobAdd, RenameInput, RenameRule, add_job_items, add_to_job, parse_quick_add,
};
use nest_core::model::{Category, Id, ItemRef, LibraryPart, NestStatus, PartRevision, SheetStatus};
use nest_core::project::GrainChoice;
use nest_core::project::{Job, JobItem};
use nest_core::recovery::AppPaths;
use nest_core::settings::Rotation;
use nest_core::settings::{AppSettings, AutoMode, LibraryDoubleClick, LibrarySort, LibraryView};
use nest_engine::engine::Summary;
use nest_geom::PartGeometry;
use nest_store::actor::StoreHandle;
use nest_store::library::RevisionInfo;
use nest_store::library::{BatchEdit, PartPage, PartQuery, PartSort, PartView, clean_tags};
use nest_store::nests::VersionInfo;
use nest_store::nests::{NestQuery, NestRow, NestStats, OpenedNest, SaveNest, Saved, Snapshot};
use nest_store::{Store, StoreError};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Cards loaded at a time.
pub const PAGE: usize = 60;

/// Parts or finished nests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibTab {
    #[default]
    Parts,
    Nests,
}

/// What is being renamed in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameTarget {
    Part(Id),
    Category(Id),
    Nest(Id),
    Tag(String),
}

/// What is being dragged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drag {
    Parts,
    Category(Id),
}

/// How "rename many" works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenameMode {
    #[default]
    Replace,
    Affix,
    Pattern,
}

/// Dialogs of the library screen.
#[derive(Clone, Debug)]
pub enum Dialog {
    NewCategory {
        parent: Option<Id>,
        name: String,
    },
    RenameMany {
        mode: RenameMode,
        a: String,
        b: String,
    },
    AddTags(String),
    ConfirmDeleteCategory(Id),
    ConfirmDeleteParts,
    ConfirmRestore(PathBuf),
}

/// The quick add box (`Ctrl+L`).
#[derive(Clone, Debug, Default)]
pub struct Quick {
    pub text: String,
    pub rows: PartPage,
    pub selected: usize,
    generation: u64,
}

/// The nest the open job was saved as or opened from.
#[derive(Debug, Clone)]
pub struct PartDetails {
    pub id: Id,
    pub jobs: Vec<String>,
    pub nests: Vec<String>,
    pub revisions: Vec<RevisionInfo>,
    pub defaults: PartDefaults,
}

/// One field of the part defaults being changed.
#[derive(Debug, Clone, Copy)]
pub enum DefaultEdit {
    Rotation(Option<Rotation>),
    Grain(GrainChoice),
    Mirror(bool),
    Priority(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenNest {
    /// An older version is on screen: its cut marks cannot be changed.
    pub old: bool,
    /// Parts in it have a newer drawing in the library.
    pub newer: bool,
    pub job_id: Id,
    pub nest_id: Id,
    pub name: String,
}

/// What the browse request returns.
pub struct Browse {
    page: PartPage,
    categories: Vec<Category>,
    counts: BTreeMap<Id, usize>,
    tags: Vec<(String, usize)>,
    shapes: Vec<(Id, u32, PartGeometry)>,
}

/// A part fetched to be added to the job.
pub struct Fetched {
    part: LibraryPart,
    rev: PartRevision,
    qty: u32,
}

/// Answers from the store thread.
pub enum Reply {
    Browse(u64, Box<Browse>),
    Nests(Vec<NestRow>),
    Details(Box<PartDetails>),
    Versions(Id, Vec<VersionInfo>),
    Quick(u64, PartPage),
    ForJob(Vec<Fetched>),
    Opened(Box<OpenedNest>, u32),
    /// The job of a saved nest, to be added to the open one.
    NestParts(Box<Job>),
    /// Code and notes of parts, for the parts table.
    PartInfo(Vec<(Id, String, String)>),
    Remaining(Box<Snapshot>),
    Saved(Saved, String),
    /// A change finished: the toast text key with a number, if any.
    Done(Option<(&'static str, usize)>),
    Error(String),
}

/// Messages of the library.
#[derive(Debug, Clone)]
pub enum LibMsg {
    Open(LibTab),
    /// Open the library on one part (its id and the name to search for).
    Reveal(Id, String),
    Close,
    Search(String),
    View(PartView),
    Category(Id),
    Tag(String),
    Sort(LibrarySort),
    Layout(LibraryView),
    DoubleClick(LibraryDoubleClick),
    DefaultQty(String),
    MinSize(String),
    MaxSize(String),
    Used(Option<bool>),
    More,
    Press(Id),
    Activate(Id),
    Release,
    DropOnJob,
    DropOnCategory(Option<Id>),
    DragCategory(Id),
    SelectAll,
    AddSelected,
    PlaceOnSheet,
    AddToLibrary,
    AddFolderToLibrary,
    PickedForLibrary(Vec<PathBuf>),
    // rename
    Rename(RenameTarget, String),
    RenameText(String),
    RenameDone,
    RenameCancel,
    CodeText(String),
    NotesText(String),
    SaveDetails,
    // management
    Show(Box<Dialog>),
    DialogA(String),
    DialogB(String),
    DialogMode(RenameMode),
    DialogCancel,
    DialogOk,
    Reorder(Id, bool),
    MoveSelected(Option<Id>),
    MergeCategory(Id, Id),
    RemoveTag(String),
    Archive(bool),
    Duplicate,
    ReplaceDrawing,
    DrawingPicked(Id, Option<PathBuf>),
    ExportParts,
    ExportFolder(Option<PathBuf>),
    // quick add
    Quick,
    QuickText(String),
    QuickPick(usize),
    QuickAdd,
    // nests
    NestSearch(String),
    NestArchived(bool),
    NestStatus(Option<NestStatus>),
    OpenNest(Id),
    /// Copy the parts and quantities of a saved nest into the open job.
    AddNestParts(Id),
    RepeatText(String),
    SelectNest(Id),
    DuplicateNest(Id),
    ArchiveNest(Id, bool),
    MarkSheet(usize, bool),
    OpenVersion(Id, u32),
    SetSent(Id, bool),
    UpdateRevisions(Id),
    RestoreRevision(Id, u32),
    Default(DefaultEdit),
    Remaining(Id),
    SaveNew,
    // moving data
    Backup,
    PickRestore,
    RestorePicked(Option<PathBuf>),
    PickPackageExport,
    PackageExport(Option<PathBuf>),
    PickPackageImport,
    PackageImport(Option<PathBuf>),
    PickSettingsExport,
    SettingsExport(Option<PathBuf>),
    PickSettingsImport,
    SettingsImport(Option<PathBuf>),
}

/// Where the store thread sends its answers.
pub struct Inbox {
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

impl Default for Inbox {
    fn default() -> Self {
        let (tx, rx) = channel();
        Inbox { tx, rx }
    }
}

/// State of the library screen and the open nest.
#[derive(Default)]
pub struct LibraryState {
    pub open: bool,
    pub tab: LibTab,
    pub text: String,
    pub view: PartView,
    pub category: Option<Id>,
    pub tag: Option<String>,
    pub min_size: String,
    pub max_size: String,
    pub used: Option<bool>,
    pub limit: usize,
    pub page: PartPage,
    pub categories: Vec<Category>,
    pub counts: BTreeMap<Id, usize>,
    pub tags: Vec<(String, usize)>,
    pub shapes: HashMap<(Id, u32), Arc<ItemGeo>>,
    pub selected: BTreeSet<Id>,
    /// A part to show details for once the page arrives.
    reveal: Option<Id>,
    anchor: Option<Id>,
    pub rename: Option<(RenameTarget, String)>,
    pub code: String,
    pub notes: String,
    pub usage: Option<PartDetails>,
    pub dialog: Option<Dialog>,
    pub drag: Option<Drag>,
    pub quick: Option<Quick>,
    pub nests: Vec<NestRow>,
    pub nest_text: String,
    pub nest_archived: bool,
    pub nest_status: Option<NestStatus>,
    pub nest_selected: Option<Id>,
    pub repeat: String,
    pub open_nest: Option<OpenNest>,
    /// Saved versions of the selected nest.
    pub versions: Option<(Id, Vec<VersionInfo>)>,
    /// The next add goes on to be placed by hand.
    place_next: bool,
    /// Job line whose pieces the next clicks on a sheet place.
    pub place: Option<u64>,
    /// Cut state of the open nest's sheet layouts.
    pub sheet_status: Vec<SheetStatus>,
    generation: u64,
    inbox: Inbox,
    /// Requests not answered yet.
    pub waiting: usize,
}

impl LibraryState {
    /// The job no longer belongs to a saved nest.
    pub fn forget_open_nest(&mut self) {
        self.open_nest = None;
        self.sheet_status.clear();
    }
}

fn sort_of(s: LibrarySort) -> PartSort {
    match s {
        LibrarySort::Recent => PartSort::Recent,
        LibrarySort::Name => PartSort::Name,
        LibrarySort::Code => PartSort::Code,
        LibrarySort::Size => PartSort::Size,
        LibrarySort::MostUsed => PartSort::MostUsed,
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn fetch(s: &mut Store, ids: &[(Id, u32)]) -> Result<Vec<Fetched>, StoreError> {
    ids.iter()
        .map(|(id, qty)| {
            let part = s.part(id)?;
            let rev = s.revision(id, part.current_rev)?;
            Ok(Fetched {
                part,
                rev,
                qty: *qty,
            })
        })
        .collect()
}

impl App {
    /// Runs `f` on the store thread; its reply arrives later.
    pub(crate) fn request<F>(&mut self, f: F)
    where
        F: FnOnce(&mut Store) -> Result<Reply, StoreError> + Send + 'static,
    {
        let Some(store) = &self.store else {
            let m = self.tr("lib-unavailable");
            self.toast(ToastKind::Error, m, None);
            return;
        };
        let tx = self.lib.inbox.tx.clone();
        self.lib.waiting += 1;
        // the receiver is dropped on purpose: the reply travels through the inbox
        let _ = store.call(move |s| {
            let reply = f(s).unwrap_or_else(|e| Reply::Error(e.to_string()));
            let _ = tx.send(reply);
            Ok(())
        });
    }

    /// Handles the answers that have arrived.
    pub(crate) fn poll_library(&mut self) {
        while let Ok(reply) = self.lib.inbox.rx.try_recv() {
            self.lib.waiting = self.lib.waiting.saturating_sub(1);
            self.library_reply(reply);
        }
    }

    /// Takes over the job as `after` has it (items added or with a new quantity), as one undo step.
    fn apply_job_additions(&mut self, after: &Job) {
        let mut commands = Vec::new();
        let mut items = Vec::new();
        for it in &after.items {
            match self.doc.job.items.iter().find(|i| i.uid == it.uid) {
                Some(old) if old.qty != it.qty => commands.push(Command::SetItem {
                    uid: it.uid,
                    edit: ItemEdit::Qty(it.qty),
                    old: None,
                }),
                Some(_) => {}
                None => {
                    let mut it = it.clone();
                    it.uid = self.doc.job.next_uid();
                    items.push(it);
                }
            }
        }
        if !items.is_empty() {
            commands.push(Command::AddItems { items });
        }
        if !commands.is_empty() {
            self.fit_pending = true;
            if self.doc.solution.is_none() {
                self.canvas_mode = CanvasMode::Parts;
            }
            self.exec(Command::Batch { commands });
            self.rebuild_scene();
        }
    }

    /// A change that only needs a refresh afterwards.
    fn change<F>(&mut self, done: Option<(&'static str, usize)>, f: F)
    where
        F: FnOnce(&mut Store) -> Result<(), StoreError> + Send + 'static,
    {
        self.request(move |s| f(s).map(|()| Reply::Done(done)));
    }

    fn query(&self) -> PartQuery {
        let l = &self.lib;
        PartQuery {
            text: l.text.clone(),
            view: l.view,
            category: l.category.clone(),
            tag: l.tag.clone(),
            min_size: number(&l.min_size),
            max_size: number(&l.max_size),
            used: l.used,
            sort: sort_of(self.settings.library.sort),
            limit: l.limit.max(PAGE),
            offset: 0,
        }
    }

    pub(crate) fn refresh_library(&mut self) {
        if !self.lib.open || self.store.is_none() {
            return;
        }
        self.lib.generation += 1;
        let generation = self.lib.generation;
        match self.lib.tab {
            LibTab::Parts => {
                let q = self.query();
                let known: BTreeSet<(Id, u32)> = self.lib.shapes.keys().cloned().collect();
                self.request(move |s| {
                    let page = s.query_parts(&q)?;
                    let mut shapes = Vec::new();
                    for r in &page.rows {
                        let key = (r.part.id.clone(), r.part.current_rev);
                        if !known.contains(&key) {
                            shapes.push((key.0, key.1, s.revision(&r.part.id, key.1)?.geometry));
                        }
                    }
                    Ok(Reply::Browse(
                        generation,
                        Box::new(Browse {
                            page,
                            categories: s.category_tree()?,
                            counts: s.category_counts()?,
                            tags: s.all_tags()?,
                            shapes,
                        }),
                    ))
                });
                // the details of the selected part may have changed since it was picked
                if let Some(id) = self.single_part().map(|r| r.part.id.clone()) {
                    self.request_details(id);
                }
            }
            LibTab::Nests => {
                let q = NestQuery {
                    text: self.lib.nest_text.clone(),
                    status: self.lib.nest_status,
                    archived: self.lib.nest_archived,
                };
                self.request(move |s| Ok(Reply::Nests(s.list_nests(&q)?)));
                self.request_versions();
            }
        }
    }

    /// The only selected part.
    pub(crate) fn single_part(&self) -> Option<&nest_store::library::PartRow> {
        if self.lib.selected.len() != 1 {
            return None;
        }
        let id = self.lib.selected.iter().next()?;
        self.lib.page.rows.iter().find(|r| &r.part.id == id)
    }

    fn selection_changed(&mut self) {
        let Some(r) = self.single_part() else {
            return;
        };
        let (id, code, notes) = (
            r.part.id.clone(),
            r.part.code.clone().unwrap_or_default(),
            r.part.notes.clone(),
        );
        self.lib.code = code;
        self.lib.notes = notes;
        self.request_details(id);
    }

    fn request_details(&mut self, id: Id) {
        self.request(move |s| {
            let (jobs, nests) = s.part_usage(&id)?;
            Ok(Reply::Details(Box::new(PartDetails {
                revisions: s.revision_list(&id)?,
                defaults: s.part_defaults(&id)?,
                id,
                jobs,
                nests,
            })))
        });
    }

    fn request_versions(&mut self) {
        if let Some(id) = self.lib.nest_selected.clone() {
            self.request(move |s| {
                let list = s.nest_versions(&id)?;
                Ok(Reply::Versions(id, list))
            });
        }
    }

    fn selected_ids(&self) -> Vec<Id> {
        // in the order shown, so "{n}" numbers follow the screen
        self.lib
            .page
            .rows
            .iter()
            .map(|r| r.part.id.clone())
            .filter(|i| self.lib.selected.contains(i))
            .collect()
    }

    fn batch(&mut self, e: BatchEdit) {
        let ids = self.selected_ids();
        if ids.is_empty() {
            return;
        }
        self.change(None, move |s| s.batch_edit(&ids, &e));
    }

    /// Adds parts to the job by id; quantities default to `library.default_qty`.
    fn add_parts(&mut self, parts: Vec<(Id, u32)>) {
        if parts.is_empty() {
            return;
        }
        self.request(move |s| Ok(Reply::ForJob(fetch(s, &parts)?)));
    }

    fn selected_with_qty(&self) -> Vec<(Id, u32)> {
        let q = self.settings.library.default_qty;
        self.selected_ids().into_iter().map(|i| (i, q)).collect()
    }

    /// The names that "rename many" would give, before → after.
    pub(crate) fn rename_preview(&self) -> Vec<(Id, String, Option<String>)> {
        let Some(Dialog::RenameMany { mode, a, b }) = &self.lib.dialog else {
            return Vec::new();
        };
        let rule = match mode {
            RenameMode::Replace => RenameRule::Replace {
                find: a.clone(),
                with: b.clone(),
            },
            RenameMode::Affix => RenameRule::Affix {
                prefix: a.clone(),
                suffix: b.clone(),
            },
            RenameMode::Pattern => RenameRule::Pattern(a.clone()),
        };
        self.lib
            .page
            .rows
            .iter()
            .filter(|r| self.lib.selected.contains(&r.part.id))
            .enumerate()
            .map(|(n, r)| {
                let category = r
                    .part
                    .category_id
                    .as_ref()
                    .and_then(|c| self.lib.categories.iter().find(|x| &x.id == c))
                    .map(|x| x.name.clone())
                    .unwrap_or_default();
                let new = rule.apply(
                    &RenameInput {
                        name: r.part.name.clone(),
                        code: r.part.code.clone().unwrap_or_default(),
                        category,
                        width: r.width,
                        height: r.height,
                    },
                    n + 1,
                );
                (r.part.id.clone(), r.part.name.clone(), new)
            })
            .collect()
    }

    // ---------- saving and opening nests ----------

    /// `Ctrl+S`: the job and a new nest version. `new` keeps the original nest apart.
    pub(crate) fn save_nest(&mut self, new: bool) {
        let Some(r) = &self.result else {
            let m = self.tr("lib-nothing-to-save");
            self.toast(ToastKind::Warning, m, None);
            return;
        };
        if !r.finished || self.stale || self.run.is_some() {
            let m = self.tr("lib-nest-first");
            self.toast(ToastKind::Warning, m, None);
            return;
        }
        let ctx = r.ctx.clone();
        let sol = r.solution.clone();
        // the layout's item numbers are the rows the job has now
        let job = self.doc.job.clone();
        let open = self.lib.open_nest.clone().filter(|_| !new);
        let name = open
            .as_ref()
            .map_or_else(|| job.name.clone(), |o| o.name.clone());
        let summary = Summary::of(&sol);
        let stats = NestStats {
            sheets: summary.sheets as u64,
            utilization: summary.utilization_net,
            pieces: r.placed.iter().sum(),
            materials: ctx
                .plan
                .groups
                .iter()
                .map(|g| g.material_label.clone())
                .collect(),
        };
        let snapshot = Snapshot {
            materials: ctx.plan.groups.iter().map(|g| g.material.clone()).collect(),
            mirror: self.settings.features.mirror,
            grain: self.settings.features.grain,
            job,
        };
        let size = ctx.plan.groups.first().map(|g| g.settings.sheet);
        let parts: Vec<PartGeometry> = ctx.plan.parts.iter().map(|p| p.geometry.clone()).collect();
        let shown = ctx.plan.resolve(&sol);
        self.request(move |s| {
            let thumbnail = size.and_then(|sz| thumbnail(sz, &parts, &shown));
            let saved = s.save_nest(&SaveNest {
                target: open.map(|o| (o.job_id, o.nest_id)),
                name: name.clone(),
                snapshot,
                solution: (*sol).clone(),
                stats,
                thumbnail,
            })?;
            Ok(Reply::Saved(saved, name))
        });
    }

    /// Puts an opened nest on screen exactly as it was saved, optionally repeated `repeat` times.
    fn show_nest(&mut self, o: OpenedNest, repeat: u32) {
        let OpenedNest {
            version,
            nest,
            snapshot,
            mut solution,
            sheet_status,
            newer,
            ..
        } = o;
        let mut job = snapshot.job.clone();
        if repeat > 1 {
            for it in &mut job.items {
                it.qty = it.qty.saturating_mul(repeat).min(1_000_000);
            }
            for g in &mut solution.groups {
                for sh in &mut g.sheets {
                    sh.repeat = sh.repeat.saturating_mul(repeat);
                }
                g.stats.sheet_count = g.stats.sheet_count.saturating_mul(repeat as _);
            }
        }
        let mut settings = self.settings.clone();
        settings.features.mirror = snapshot.mirror;
        settings.features.grain = snapshot.grain;
        for m in &snapshot.materials {
            let label = m.label();
            settings.materials.retain(|x| x.label() != label);
            settings.materials.push(m.clone());
        }
        let plan = job.plan(&settings);
        self.load_job(job);
        let ctx = Arc::new(RunCtx::of(plan, &self.doc.job, &self.geo));
        self.show_layout(ctx, solution);
        // a repeated order is a new nest; the original stays as it was
        let old = version != nest.current_version;
        self.lib.open_nest = (repeat <= 1).then_some(OpenNest {
            old,
            newer: !newer.is_empty(),
            job_id: nest.job_id,
            nest_id: nest.id,
            name: nest.name,
        });
        self.lib.sheet_status = if repeat <= 1 {
            sheet_status
        } else {
            Vec::new()
        };
        self.lib.open = false;
        if repeat <= 1 {
            self.autosave_saved();
        }
        if !newer.is_empty() && self.settings.features.revisions {
            let m = self
                .i18n
                .ta("lib-newer-revision", &[("n", newer.len().into())]);
            self.toast(ToastKind::Warning, m, None);
        }
    }

    /// Replaces the open job (one undo step); the result is cleared.
    pub(crate) fn load_job(&mut self, job: Job) {
        let uids = self.doc.job.items.iter().map(|i| i.uid).collect();
        self.selected = None;
        self.bufs.clear();
        self.thumbs.clear();
        self.canvas_mode = CanvasMode::Parts;
        self.fit_pending = true;
        self.exec(Command::Batch {
            commands: vec![
                Command::RemoveItems {
                    uids,
                    old_items: Vec::new(),
                    old_solution: None,
                },
                Command::ApplyResult {
                    solution: None,
                    run: 0,
                    old: None,
                },
                Command::SetJob {
                    job: Box::new(job.clone()),
                    old: None,
                },
                Command::AddItems { items: job.items },
            ],
        });
        self.doc.job.repair_uid_counter();
        self.rebuild_scene();
    }

    // ---------- replies ----------

    pub(crate) fn library_reply(&mut self, r: Reply) {
        match r {
            Reply::Browse(generation, b) => {
                if generation != self.lib.generation {
                    return;
                }
                for (id, rev, g) in b.shapes {
                    self.lib
                        .shapes
                        .insert((id, rev), Arc::new(ItemGeo::new(&g)));
                }
                self.lib.page = b.page;
                self.lib.categories = b.categories;
                self.lib.counts = b.counts;
                self.lib.tags = b.tags;
                let shown: BTreeSet<&Id> = self.lib.page.rows.iter().map(|r| &r.part.id).collect();
                self.lib.selected.retain(|i| shown.contains(i));
                if self.lib.reveal.take().is_some() {
                    self.selection_changed();
                }
            }
            Reply::Nests(rows) => self.lib.nests = rows,
            Reply::Details(d) => self.lib.usage = Some(*d),
            Reply::Versions(id, list) => self.lib.versions = Some((id, list)),
            Reply::Quick(generation, page) => {
                if let Some(q) = &mut self.lib.quick
                    && q.generation == generation
                {
                    q.selected = q.selected.min(page.rows.len().saturating_sub(1));
                    q.rows = page;
                }
            }
            Reply::ForJob(parts) => {
                let mut after = self.doc.job.clone();
                let mut pieces = 0u64;
                let mut placing = None;
                for f in &parts {
                    let added = add_to_job(
                        &mut after,
                        &JobAdd {
                            part: ItemRef {
                                part_id: f.part.id.clone(),
                                rev: f.rev.rev,
                            },
                            name: &f.part.name,
                            geometry: &f.rev.geometry,
                            qty: f.qty,
                            symmetry: f.rev.symmetry,
                            mirror_symmetric: f.rev.mirror_symmetric,
                            defaults: PartDefaults::read(&f.rev.overrides),
                        },
                    );
                    placing = placing.or(added);
                    if added.is_some() {
                        pieces += u64::from(f.qty);
                    }
                }
                // new lines get fresh ids when they are added: find the line by its place
                let row = placing.and_then(|u| after.items.iter().position(|i| i.uid == u));
                self.apply_job_additions(&after);
                if std::mem::take(&mut self.lib.place_next)
                    && let Some(uid) = row.and_then(|r| self.doc.job.items.get(r)).map(|i| i.uid)
                {
                    self.lib.place = Some(uid);
                    self.lib.open = false;
                    self.canvas_mode = CanvasMode::Sheets;
                    self.fit_pending = true;
                    self.rebuild_scene();
                    let m = self.tr("lib-place-hint");
                    self.toast(ToastKind::Success, m, None);
                    return;
                }
                if pieces > 0 {
                    let m = self.i18n.ta("lib-added-to-job", &[("n", pieces.into())]);
                    self.toast(ToastKind::Success, m, None);
                }
            }
            Reply::Opened(o, repeat) => self.show_nest(*o, repeat),
            Reply::NestParts(from) => {
                let mut after = self.doc.job.clone();
                add_job_items(&mut after, &from);
                let pieces = from.pieces();
                self.apply_job_additions(&after);
                let m = self.i18n.ta("lib-added-to-job", &[("n", pieces.into())]);
                self.toast(ToastKind::Success, m, None);
            }
            Reply::Remaining(s) => {
                self.lib.open = false;
                self.lib.open_nest = None;
                self.lib.sheet_status = Vec::new();
                if s.job.items.is_empty() {
                    let m = self.tr("lib-nothing-left");
                    self.toast(ToastKind::Success, m, None);
                    return;
                }
                self.load_job(s.job);
                self.start_nest(false);
            }
            Reply::Saved(saved, name) => {
                // job lines now know their library part
                if let Some(r) = &self.result {
                    for (uid, part) in r.ctx.uids.clone().iter().zip(&saved.parts) {
                        if let Some(it) = self.doc.job.items.iter_mut().find(|i| i.uid == *uid) {
                            it.part = Some(part.clone());
                        }
                    }
                }
                self.lib.open_nest = Some(OpenNest {
                    old: false,
                    newer: false,
                    job_id: saved.job_id,
                    nest_id: saved.nest_id,
                    name,
                });
                self.lib.sheet_status = Vec::new();
                self.autosave_saved();
                let m = self
                    .i18n
                    .ta("lib-saved", &[("v", u64::from(saved.version).into())]);
                self.toast(ToastKind::Success, m, None);
                self.refresh_library();
            }
            Reply::PartInfo(rows) => self.table.set_info(rows),
            Reply::Done(msg) => {
                self.table.forget_parts();
                if let Some((key, n)) = msg {
                    let m = self.i18n.ta(key, &[("n", n.into())]);
                    self.toast(ToastKind::Success, m, None);
                }
                self.refresh_library();
                self.selection_changed();
            }
            Reply::Error(e) => {
                let m = self.i18n.ta("lib-error", &[("e", e.into())]);
                self.toast(ToastKind::Error, m, None);
                self.refresh_library();
            }
        }
    }

    // ---------- update ----------

    pub(crate) fn library_update(&mut self, m: LibMsg) -> Task<Message> {
        use LibMsg as L;
        match m {
            L::Open(tab) => {
                self.lib.open = true;
                self.lib.tab = tab;
                self.lib.limit = PAGE;
                self.lib.dialog = None;
                self.lib.quick = None;
                self.refresh_library();
            }
            L::Reveal(id, name) => {
                self.lib.view = PartView::All;
                self.lib.category = None;
                self.lib.tag = None;
                self.lib.text = name;
                self.lib.selected = BTreeSet::from([id.clone()]);
                self.lib.reveal = Some(id);
                return self.library_update(L::Open(LibTab::Parts));
            }
            L::Close if self.lib.quick.is_some() => self.lib.quick = None,
            L::Close => {
                self.lib.open = false;
                self.lib.rename = None;
                self.lib.dialog = None;
                self.lib.drag = None;
            }
            L::Search(s) => {
                self.lib.text = s;
                self.lib.limit = PAGE;
                self.refresh_library();
            }
            L::View(v) => {
                self.lib.view = v;
                self.lib.category = None;
                self.lib.tag = None;
                self.lib.selected.clear();
                self.lib.limit = PAGE;
                self.refresh_library();
            }
            L::Category(id) => {
                self.lib.category = Some(id);
                self.lib.view = PartView::All;
                self.lib.selected.clear();
                self.lib.limit = PAGE;
                self.refresh_library();
            }
            L::Tag(t) => {
                self.lib.tag = (self.lib.tag.as_ref() != Some(&t)).then_some(t);
                self.lib.selected.clear();
                self.refresh_library();
            }
            L::Sort(s) => {
                self.settings.library.sort = s;
                self.save_settings();
                self.refresh_library();
            }
            L::Layout(v) => {
                self.settings.library.view = v;
                self.save_settings();
            }
            L::DoubleClick(v) => {
                self.settings.library.double_click = v;
                self.save_settings();
            }
            L::DefaultQty(s) => {
                if let Ok(q) = s.trim().parse::<u32>()
                    && (1..=1_000_000).contains(&q)
                {
                    self.settings.library.default_qty = q;
                    self.save_settings();
                }
            }
            L::MinSize(s) => {
                self.lib.min_size = s;
                self.refresh_library();
            }
            L::MaxSize(s) => {
                self.lib.max_size = s;
                self.refresh_library();
            }
            L::Used(u) => {
                self.lib.used = u;
                self.refresh_library();
            }
            L::More => {
                self.lib.limit = self.lib.limit.max(PAGE) + PAGE;
                self.refresh_library();
            }
            L::Press(id) => self.press(id),
            L::Activate(id) => {
                self.lib.drag = None;
                match self.settings.library.double_click {
                    LibraryDoubleClick::AddToJob => {
                        let q = self.settings.library.default_qty;
                        self.add_parts(vec![(id, q)]);
                    }
                    LibraryDoubleClick::OpenEditor => {
                        let name = self
                            .lib
                            .page
                            .rows
                            .iter()
                            .find(|r| r.part.id == id)
                            .map(|r| r.part.name.clone())
                            .unwrap_or_default();
                        self.lib.rename = Some((RenameTarget::Part(id), name));
                    }
                }
            }
            L::Release => self.lib.drag = None,
            L::DropOnJob => {
                if self.lib.drag.take() == Some(Drag::Parts) {
                    let p = self.selected_with_qty();
                    self.add_parts(p);
                }
            }
            L::DropOnCategory(target) => match self.lib.drag.take() {
                Some(Drag::Parts) => self.batch(BatchEdit {
                    category: Some(target),
                    ..BatchEdit::default()
                }),
                Some(Drag::Category(id)) if Some(&id) != target.as_ref() => {
                    self.change(None, move |s| s.move_category(&id, target.as_deref()));
                }
                // a plain click on a category
                _ => {
                    if let Some(id) = target {
                        return self.library_update(L::Category(id));
                    }
                    return self.library_update(L::View(PartView::Uncategorized));
                }
            },
            L::DragCategory(id) => self.lib.drag = Some(Drag::Category(id)),
            L::SelectAll => {
                self.lib.selected = self
                    .lib
                    .page
                    .rows
                    .iter()
                    .map(|r| r.part.id.clone())
                    .collect();
            }
            L::PlaceOnSheet => {
                if self.doc.solution.is_some() {
                    self.lib.place_next = true;
                    let p = self.selected_with_qty();
                    self.add_parts(p);
                }
            }
            L::AddSelected => {
                let p = self.selected_with_qty();
                self.add_parts(p);
            }
            L::AddToLibrary => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("DXF", &["dxf", "DXF"])
                        .pick_files(),
                    |r| {
                        Message::Library(L::PickedForLibrary(
                            r.unwrap_or_default()
                                .into_iter()
                                .map(|h| h.path().to_path_buf())
                                .collect(),
                        ))
                    },
                );
            }
            L::AddFolderToLibrary => {
                return Task::perform(rfd::AsyncFileDialog::new().pick_folder(), |r| {
                    Message::Library(L::PickedForLibrary(
                        r.map(|h| h.path().to_path_buf()).into_iter().collect(),
                    ))
                });
            }
            L::PickedForLibrary(paths) => {
                if !paths.is_empty() {
                    self.start_import(paths);
                }
            }
            L::Rename(target, name) => {
                self.lib.rename = Some((target, name));
                return iced::widget::operation::focus(crate::library_view::RENAME_ID);
            }
            L::RenameText(s) => {
                if let Some((_, t)) = &mut self.lib.rename {
                    *t = s;
                }
            }
            L::RenameCancel => self.lib.rename = None,
            L::RenameDone => {
                let Some((target, name)) = self.lib.rename.take() else {
                    return Task::none();
                };
                if name.trim().is_empty() {
                    let m = self.tr("lib-empty-name");
                    self.toast(ToastKind::Warning, m, None);
                    return Task::none();
                }
                match target {
                    RenameTarget::Part(id) => {
                        self.change(None, move |s| s.rename_parts(&[(id, name)]));
                    }
                    RenameTarget::Category(id) => {
                        self.change(None, move |s| s.rename_category(&id, &name));
                    }
                    RenameTarget::Nest(id) => {
                        if let Some(o) = &mut self.lib.open_nest
                            && o.nest_id == id
                        {
                            o.name = name.trim().to_string();
                        }
                        self.change(None, move |s| s.rename_nest(&id, &name));
                    }
                    RenameTarget::Tag(old) => {
                        self.lib.tag = None;
                        self.change(None, move |s| {
                            s.rename_tag(&old, Some(name.trim())).map(|_| ())
                        });
                    }
                }
            }
            L::CodeText(s) => self.lib.code = s,
            L::NotesText(s) => self.lib.notes = s,
            L::SaveDetails => {
                if let Some(r) = self.single_part() {
                    let mut p = r.part.clone();
                    let code = self.lib.code.trim();
                    p.code = (!code.is_empty()).then(|| code.to_string());
                    p.notes = self.lib.notes.clone();
                    self.request(move |s| {
                        let same = match &p.code {
                            Some(c) => s.parts_with_code(c, &p.id)?,
                            None => 0,
                        };
                        s.update_part(&p)?;
                        Ok(Reply::Done((same > 0).then_some(("lib-code-taken", same))))
                    });
                }
            }
            L::Show(d) => self.lib.dialog = Some(*d),
            L::DialogA(v) => match &mut self.lib.dialog {
                Some(Dialog::NewCategory { name, .. }) => *name = v,
                Some(Dialog::RenameMany { a, .. }) => *a = v,
                Some(Dialog::AddTags(t)) => *t = v,
                _ => {}
            },
            L::DialogB(v) => {
                if let Some(Dialog::RenameMany { b, .. }) = &mut self.lib.dialog {
                    *b = v;
                }
            }
            L::DialogMode(m) => {
                if let Some(Dialog::RenameMany { mode, a, b }) = &mut self.lib.dialog {
                    *mode = m;
                    a.clear();
                    b.clear();
                }
            }
            L::DialogCancel => self.lib.dialog = None,
            L::DialogOk => self.dialog_ok(),
            L::Reorder(id, down) => self.change(None, move |s| s.reorder_category(&id, down)),
            L::MoveSelected(c) => self.batch(BatchEdit {
                category: Some(c),
                ..BatchEdit::default()
            }),
            L::MergeCategory(from, into) => {
                self.lib.category = Some(into.clone());
                self.change(None, move |s| s.merge_category(&from, &into).map(|_| ()));
            }
            L::RemoveTag(t) => {
                self.lib.tag = None;
                self.change(None, move |s| s.rename_tag(&t, None).map(|_| ()));
            }
            L::Archive(on) => self.batch(BatchEdit {
                archived: Some(on),
                ..BatchEdit::default()
            }),
            L::Duplicate => {
                let rows: Vec<(Id, String)> = self
                    .lib
                    .page
                    .rows
                    .iter()
                    .filter(|r| self.lib.selected.contains(&r.part.id))
                    .map(|r| {
                        (
                            r.part.id.clone(),
                            self.i18n
                                .ta("lib-copy-name", &[("name", r.part.name.clone().into())]),
                        )
                    })
                    .collect();
                self.change(None, move |s| {
                    for (id, name) in rows {
                        s.duplicate_part(&id, &name)?;
                    }
                    Ok(())
                });
            }
            L::ReplaceDrawing => {
                if let Some(id) = self.single_part().map(|r| r.part.id.clone()) {
                    return Task::perform(
                        rfd::AsyncFileDialog::new()
                            .add_filter("DXF", &["dxf", "DXF"])
                            .pick_file(),
                        move |h| {
                            Message::Library(L::DrawingPicked(
                                id.clone(),
                                h.map(|h| h.path().to_path_buf()),
                            ))
                        },
                    );
                }
            }
            L::DrawingPicked(id, Some(path)) => {
                let opts = self.settings.import_options();
                self.request(move |s| {
                    let data = std::fs::read(&path).map_err(|e| StoreError::Io(e.to_string()))?;
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string());
                    let name = name.unwrap_or_default();
                    let fi = nest_dxf::import_bytes(&data, &name, &opts);
                    let [p] = fi.parts.as_slice() else {
                        return Ok(Reply::Done(Some(("lib-replace-one", fi.parts.len()))));
                    };
                    let mut rev = PartRevision::new(
                        &id,
                        1,
                        p.geometry.clone(),
                        p.symmetry,
                        p.mirror_symmetric,
                    );
                    rev.source_name = Some(name);
                    rev.source_blob = Some(data);
                    let n = s.add_revision(&id, &rev)?;
                    Ok(Reply::Done(Some(("lib-new-revision", n as usize))))
                });
            }
            L::ExportParts => {
                return Task::perform(rfd::AsyncFileDialog::new().pick_folder(), |r| {
                    Message::Library(L::ExportFolder(r.map(|h| h.path().to_path_buf())))
                });
            }
            L::ExportFolder(Some(folder)) => {
                let ids = self.selected_ids();
                let version = self.settings.export.dxf_version;
                let contours = self.settings.export.contours;
                let mut o = nest_core::project::ExportOptions::from_settings(
                    &self.settings,
                    folder.clone(),
                );
                let _ = (version, contours);
                o.write.sheet_border = false;
                self.request(move |s| {
                    let n = export_parts(s, &ids, &folder, &o.write)?;
                    Ok(Reply::Done(Some(("lib-exported-parts", n))))
                });
            }
            L::Quick => {
                self.lib.quick = Some(Quick::default());
                self.quick_search();
                return iced::widget::operation::focus(crate::library_view::QUICK_ID);
            }
            L::QuickText(t) => {
                if let Some(q) = &mut self.lib.quick {
                    q.text = t;
                    q.selected = 0;
                }
                self.quick_search();
            }
            L::QuickPick(i) => {
                if let Some(q) = &mut self.lib.quick {
                    q.selected = i;
                }
                return self.library_update(L::QuickAdd);
            }
            L::QuickAdd => {
                let default = self.settings.library.default_qty;
                if let Some(q) = &mut self.lib.quick
                    && let Some(row) = q.rows.rows.get(q.selected)
                {
                    let qty = parse_quick_add(&q.text).1.unwrap_or(default);
                    let id = row.part.id.clone();
                    // the box stays open for the next part
                    q.text.clear();
                    q.selected = 0;
                    self.add_parts(vec![(id, qty)]);
                    self.quick_search();
                }
            }
            L::NestSearch(t) => {
                self.lib.nest_text = t;
                self.refresh_library();
            }
            L::NestArchived(a) => {
                self.lib.nest_archived = a;
                self.lib.nest_selected = None;
                self.refresh_library();
            }
            L::NestStatus(s) => {
                self.lib.nest_status = s;
                self.refresh_library();
            }
            L::SelectNest(id) => {
                self.lib.nest_selected = Some(id);
                self.lib.repeat.clear();
                self.request_versions();
            }
            L::AddNestParts(id) => {
                self.request(move |s| {
                    Ok(Reply::NestParts(Box::new(
                        s.open_nest(&id, None)?.snapshot.job,
                    )))
                });
            }
            L::RepeatText(s) => self.lib.repeat = s,
            L::OpenNest(id) => {
                let repeat = self
                    .lib
                    .repeat
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(1)
                    .clamp(1, 10_000);
                self.lib.repeat.clear();
                self.request(move |s| Ok(Reply::Opened(Box::new(s.open_nest(&id, None)?), repeat)));
            }
            L::DuplicateNest(id) => {
                let name = self
                    .lib
                    .nests
                    .iter()
                    .find(|n| n.nest.id == id)
                    .map(|n| {
                        self.i18n
                            .ta("lib-copy-name", &[("name", n.nest.name.clone().into())])
                    })
                    .unwrap_or_default();
                self.change(None, move |s| s.duplicate_nest(&id, &name).map(|_| ()));
            }
            L::ArchiveNest(id, on) => {
                self.lib.nest_selected = None;
                self.change(None, move |s| s.set_nest_archived(&id, on));
            }
            L::OpenVersion(id, v) => {
                self.request(move |s| Ok(Reply::Opened(Box::new(s.open_nest(&id, Some(v))?), 1)));
            }
            L::UpdateRevisions(id) => {
                self.request(move |s| Ok(Reply::Opened(Box::new(s.open_nest_latest(&id)?), 1)));
            }
            L::SetSent(id, sent) => {
                let status = if sent {
                    NestStatus::Sent
                } else {
                    NestStatus::Draft
                };
                self.change(None, move |s| s.set_nest_status(&id, status));
            }
            L::RestoreRevision(id, rev) => {
                self.change(None, move |s| s.restore_revision(&id, rev).map(|_| ()));
            }
            L::Default(edit) => {
                let ids = self.selected_ids();
                self.change(None, move |s| {
                    s.edit_part_defaults(&ids, |d| match edit {
                        DefaultEdit::Rotation(r) => d.rotation = r,
                        DefaultEdit::Grain(g) => d.grain = g,
                        DefaultEdit::Mirror(on) => d.no_mirror = !on,
                        DefaultEdit::Priority(p) => d.priority = p,
                    })
                });
            }
            L::MarkSheet(sheet, cut) => {
                if let Some(o) = self.lib.open_nest.clone().filter(|o| !o.old) {
                    let status = if cut {
                        SheetStatus::Cut
                    } else {
                        SheetStatus::Pending
                    };
                    let n = self.result.as_ref().map_or(0, |r| {
                        r.solution.groups.iter().map(|g| g.sheets.len()).sum()
                    });
                    self.lib.sheet_status.resize(n, SheetStatus::Pending);
                    if let Some(s) = self.lib.sheet_status.get_mut(sheet) {
                        *s = status;
                    }
                    self.change(None, move |s| {
                        s.mark_sheet(&o.nest_id, sheet, status).map(|_| ())
                    });
                }
            }
            L::Remaining(id) => {
                self.request(move |s| Ok(Reply::Remaining(Box::new(s.remaining_job(&id)?))));
            }
            L::SaveNew => self.save_nest(true),
            L::Backup => self.request(|s| {
                nest_store::backup::backup_now(s)?;
                Ok(Reply::Done(Some(("lib-backup-done", 1))))
            }),
            L::PickRestore => {
                let dir = AppPaths::standard().map(|p| p.backups());
                let mut d = rfd::AsyncFileDialog::new().add_filter("SQLite", &["sqlite"]);
                if let Some(dir) = dir {
                    d = d.set_directory(dir);
                }
                return Task::perform(d.pick_file(), |h| {
                    Message::Library(L::RestorePicked(h.map(|h| h.path().to_path_buf())))
                });
            }
            L::RestorePicked(Some(p)) => self.lib.dialog = Some(Dialog::ConfirmRestore(p)),
            L::PickPackageExport => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Nest", &["nestpkg"])
                        .set_file_name("nest.nestpkg")
                        .save_file(),
                    |h| Message::Library(L::PackageExport(h.map(|h| h.path().to_path_buf()))),
                );
            }
            L::PackageExport(Some(path)) => {
                let (nests, parts) = match self.lib.tab {
                    LibTab::Parts => (Vec::new(), self.selected_ids()),
                    LibTab::Nests => (
                        self.lib.nest_selected.clone().into_iter().collect(),
                        Vec::new(),
                    ),
                };
                let n = nests.len() + parts.len();
                self.request(move |s| {
                    s.export_package(&nests, &parts, &path)?;
                    Ok(Reply::Done(Some(("lib-package-written", n))))
                });
            }
            L::PickPackageImport => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("Nest", &["nestpkg"])
                        .pick_file(),
                    |h| Message::Library(L::PackageImport(h.map(|h| h.path().to_path_buf()))),
                );
            }
            L::PackageImport(Some(path)) => self.request(move |s| {
                let got = s.import_package(&path)?;
                Ok(Reply::Done(Some((
                    "lib-package-read",
                    got.parts + got.nests,
                ))))
            }),
            L::PickSettingsExport => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON", &["json"])
                        .set_file_name("nest-settings.json")
                        .save_file(),
                    |h| Message::Library(L::SettingsExport(h.map(|h| h.path().to_path_buf()))),
                );
            }
            L::SettingsExport(Some(path)) => match std::fs::write(&path, self.settings.to_json()) {
                Ok(()) => {
                    let m = self.tr("lib-settings-written");
                    self.toast(ToastKind::Success, m, None);
                }
                Err(e) => {
                    let m = self.i18n.ta("lib-error", &[("e", e.to_string().into())]);
                    self.toast(ToastKind::Error, m, None);
                }
            },
            L::PickSettingsImport => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("JSON", &["json"])
                        .pick_file(),
                    |h| Message::Library(L::SettingsImport(h.map(|h| h.path().to_path_buf()))),
                );
            }
            L::SettingsImport(Some(path)) => {
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|s| AppSettings::from_json(&s));
                match read {
                    Ok(s) => {
                        self.apply_settings(s);
                        if let Err(e) = persist::save(&self.settings) {
                            let m = self.i18n.ta("toast-settings-save", &[("e", e.into())]);
                            self.toast(ToastKind::Error, m, None);
                        }
                        let m = self.tr("lib-settings-read");
                        self.toast(ToastKind::Success, m, None);
                    }
                    Err(e) => {
                        let m = self.i18n.ta("lib-error", &[("e", e.into())]);
                        self.toast(ToastKind::Error, m, None);
                    }
                }
            }
            L::DrawingPicked(_, None)
            | L::ExportFolder(None)
            | L::RestorePicked(None)
            | L::PackageExport(None)
            | L::PackageImport(None)
            | L::SettingsExport(None)
            | L::SettingsImport(None) => {}
        }
        Task::none()
    }

    fn press(&mut self, id: Id) {
        let m = self.mods;
        if m.command() {
            if !self.lib.selected.remove(&id) {
                self.lib.selected.insert(id.clone());
            }
            self.lib.anchor = Some(id);
        } else if m.shift() {
            let ids: Vec<&Id> = self.lib.page.rows.iter().map(|r| &r.part.id).collect();
            let at = |x: &Id| ids.iter().position(|i| *i == x);
            if let (Some(a), Some(b)) = (self.lib.anchor.as_ref().and_then(at), at(&id)) {
                self.lib.selected = ids[a.min(b)..=a.max(b)]
                    .iter()
                    .map(|i| (*i).clone())
                    .collect();
            }
        } else {
            if !self.lib.selected.contains(&id) {
                self.lib.selected = BTreeSet::from([id.clone()]);
            }
            self.lib.anchor = Some(id);
        }
        self.lib.drag = Some(Drag::Parts);
        self.lib.rename = None;
        self.selection_changed();
    }

    fn quick_search(&mut self) {
        let Some(q) = &mut self.lib.quick else {
            return;
        };
        q.generation += 1;
        let generation = q.generation;
        let query = PartQuery {
            text: parse_quick_add(&q.text).0,
            sort: PartSort::MostUsed,
            limit: 8,
            ..PartQuery::default()
        };
        self.request(move |s| Ok(Reply::Quick(generation, s.query_parts(&query)?)));
    }

    fn dialog_ok(&mut self) {
        let preview = self.rename_preview();
        let Some(d) = self.lib.dialog.take() else {
            return;
        };
        match d {
            Dialog::NewCategory { parent, name } => {
                if !name.trim().is_empty() {
                    self.change(None, move |s| {
                        s.create_category(&name, parent.as_deref()).map(|_| ())
                    });
                }
            }
            Dialog::RenameMany { .. } => {
                let names: Vec<(Id, String)> = preview
                    .into_iter()
                    .filter_map(|(id, old, new)| new.filter(|n| *n != old).map(|n| (id, n)))
                    .collect();
                if !names.is_empty() {
                    let done = Some(("lib-renamed", names.len()));
                    self.change(done, move |s| s.rename_parts(&names));
                }
            }
            Dialog::AddTags(t) => {
                let tags: Vec<String> = t.split([',', '،']).map(str::to_string).collect();
                self.batch(BatchEdit {
                    add_tags: tags,
                    ..BatchEdit::default()
                });
            }
            Dialog::ConfirmDeleteCategory(id) => {
                if self.lib.category.as_ref() == Some(&id) {
                    self.lib.category = None;
                }
                self.change(None, move |s| s.delete_category(&id).map(|_| ()));
            }
            Dialog::ConfirmDeleteParts => {
                let ids = self.selected_ids();
                self.request(move |s| {
                    let mut n = 0;
                    let mut kept = 0;
                    for id in &ids {
                        match s.delete_part(id) {
                            Ok(()) => n += 1,
                            Err(StoreError::Invalid(_)) => kept += 1,
                            Err(e) => return Err(e),
                        }
                    }
                    Ok(Reply::Done(Some(if kept > 0 {
                        ("lib-kept-used", kept)
                    } else {
                        ("lib-deleted", n)
                    })))
                });
            }
            Dialog::ConfirmRestore(path) => {
                self.lib.open_nest = None;
                self.lib.shapes.clear();
                self.lib.selected.clear();
                self.request(move |s| {
                    s.restore_from(&path)?;
                    Ok(Reply::Done(Some(("lib-restored", 1))))
                });
            }
        }
    }

    /// Keys of the library; `None` when the key is not for it.
    pub(crate) fn library_key(&self, key: &Key, action: Option<Action>) -> Option<Message> {
        use LibMsg as L;
        if self.import.is_some() {
            return None;
        }
        let msg = if let Some(q) = &self.lib.quick {
            match key.as_ref() {
                Key::Named(Named::Escape) => L::Close,
                Key::Named(Named::ArrowDown) => {
                    return Some(Message::QuickMove(q.selected.saturating_add(1)));
                }
                Key::Named(Named::ArrowUp) => {
                    return Some(Message::QuickMove(q.selected.saturating_sub(1)));
                }
                _ => return None,
            }
        } else {
            match action {
                Some(Action::QuickAdd) => L::Quick,
                Some(Action::Save) => return Some(Message::Save),
                _ if !self.lib.open => return None,
                _ if matches!(key, Key::Named(Named::Escape)) => {
                    if self.lib.rename.is_some() {
                        L::RenameCancel
                    } else if self.lib.dialog.is_some() {
                        L::DialogCancel
                    } else {
                        L::Close
                    }
                }
                Some(Action::Rename) => {
                    let r = self.single_part()?;
                    L::Rename(RenameTarget::Part(r.part.id.clone()), r.part.name.clone())
                }
                Some(Action::Delete) if !self.lib.selected.is_empty() => L::Archive(true),
                Some(Action::SelectAll) => L::SelectAll,
                _ => return None,
            }
        };
        Some(Message::Library(msg))
    }

    /// `import.dedupe_library` decides what a known shape does by default.
    pub(crate) fn link_known_shapes(&self) -> bool {
        self.settings.import.dedupe_library != AutoMode::Off
    }
}

/// Subfolder names between a dropped folder and a file inside it.
pub fn subfolders(roots: &[PathBuf], file: &std::path::Path) -> Vec<String> {
    roots
        .iter()
        .filter(|r| r.is_dir())
        .find_map(|r| file.strip_prefix(r).ok())
        .and_then(|rel| rel.parent())
        .map(|p| {
            p.components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Looks up known shapes for the parts being imported (runs on the import thread) and returns the
/// categories as (id, path).
pub fn match_library(
    store: &StoreHandle,
    files: &mut [ImportFile],
    link: bool,
) -> Vec<(Id, String)> {
    let geometries: Vec<Vec<PartGeometry>> = files
        .iter()
        .map(|f| f.fi.parts.iter().map(|p| p.geometry.clone()).collect())
        .collect();
    let reply = store.call_wait(move |s| {
        let mut matches = Vec::new();
        for file in &geometries {
            let mut m = Vec::new();
            for g in file {
                m.push(match s.find_same_shape(g)? {
                    Some(id) => {
                        let part = s.part(&id)?;
                        let rev = s.revision(&id, part.current_rev)?;
                        Some(Match {
                            id,
                            rev: rev.rev,
                            name: part.name,
                            geometry: rev.geometry,
                            symmetry: rev.symmetry,
                            mirror_symmetric: rev.mirror_symmetric,
                            defaults: PartDefaults::read(&rev.overrides),
                        })
                    }
                    None => None,
                });
            }
            matches.push(m);
        }
        Ok((matches, category_paths(&s.category_tree()?)))
    });
    // a failed lookup only means nothing is offered for linking
    let Ok((matches, categories)) = reply else {
        return Vec::new();
    };
    for (f, m) in files.iter_mut().zip(matches) {
        f.link = m.iter().map(|x| link && x.is_some()).collect();
        f.matches = m;
    }
    categories
}

/// Categories as (id, "Parent / Child"), in tree order.
pub fn category_paths(all: &[Category]) -> Vec<(Id, String)> {
    fn walk(
        all: &[Category],
        parent: Option<&Id>,
        prefix: &str,
        depth: usize,
        out: &mut Vec<(Id, String)>,
    ) {
        for c in all.iter().filter(|c| c.parent_id.as_ref() == parent) {
            let path = format!("{prefix}{}", c.name);
            out.push((c.id.clone(), path.clone()));
            if depth < 32 {
                walk(all, Some(&c.id), &format!("{path} / "), depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(all, None, "", 0, &mut out);
    out
}

/// A part to be written to the library.
struct NewPart {
    part: LibraryPart,
    rev: PartRevision,
    folders: Vec<String>,
}

/// Creates the missing categories of `folders` below `parent` and returns the last one.
fn folder_category(
    s: &mut Store,
    parent: Option<Id>,
    folders: &[String],
) -> Result<Option<Id>, StoreError> {
    let mut at = parent;
    for name in folders {
        let existing = s
            .category_tree()?
            .into_iter()
            .find(|c| c.parent_id == at && c.name.to_lowercase() == name.trim().to_lowercase());
        at = Some(match existing {
            Some(c) => c.id,
            None => s.create_category(name, at.as_deref())?,
        });
    }
    Ok(at)
}

impl App {
    /// The import dialog was confirmed: new shapes go to the library; for a job import the lines are
    /// added to the open job as well.
    pub(crate) fn import_confirmed(&mut self, session: &ImportSession) {
        let to_job = session.dest == Dest::Job;
        let mut after = self.doc.job.clone();
        let tags = clean_tags(&session.tags.split([',', '،']).collect::<Vec<_>>());
        let mut new = Vec::new();
        // "Add filler parts" in the filler manager marks what it imports
        let mark = std::mem::take(&mut self.filler.mark_imports) && !to_job;
        let mut known_ids = Vec::new();
        let (mut added, mut pieces, mut linked) = (0usize, 0u64, 0usize);
        for f in &session.files {
            for (k, p) in f.fi.parts.iter().enumerate() {
                if !f.include.get(k).copied().unwrap_or(true) {
                    continue;
                }
                let qty = f.qty.get(k).copied().unwrap_or(1);
                let name = f
                    .names
                    .get(k)
                    .map(|n| n.trim())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(&p.name)
                    .to_string();
                let known = f
                    .matches
                    .get(k)
                    .and_then(Option::as_ref)
                    .filter(|_| f.link.get(k).copied().unwrap_or(false));
                if let Some(m) = known {
                    linked += 1;
                    if mark {
                        known_ids.push(m.id.clone());
                    }
                    if to_job
                        && add_to_job(
                            &mut after,
                            &JobAdd {
                                part: ItemRef {
                                    part_id: m.id.clone(),
                                    rev: m.rev,
                                },
                                name: &m.name,
                                geometry: &m.geometry,
                                qty,
                                symmetry: m.symmetry,
                                mirror_symmetric: m.mirror_symmetric,
                                defaults: m.defaults,
                            },
                        )
                        .is_some()
                    {
                        added += 1;
                        pieces += u64::from(qty);
                    }
                    continue;
                }
                let mut part = LibraryPart::new(&name);
                part.is_filler = mark;
                part.tags.clone_from(&tags);
                part.category_id.clone_from(&session.category);
                let mut rev = PartRevision::new(
                    &part.id,
                    1,
                    p.geometry.clone(),
                    p.symmetry,
                    p.mirror_symmetric,
                );
                rev.source_name = Some(f.name.clone());
                rev.source_blob = Some(f.data().to_vec());
                if to_job {
                    let uid = after.next_uid();
                    if let Some(mut it) = JobItem::new(
                        uid,
                        &name,
                        &f.name,
                        &p.geometry,
                        qty,
                        p.symmetry,
                        p.mirror_symmetric,
                    ) {
                        it.part = self.store.as_ref().map(|_| ItemRef {
                            part_id: part.id.clone(),
                            rev: 1,
                        });
                        added += 1;
                        pieces += u64::from(qty);
                        after.items.push(it);
                    } else {
                        continue;
                    }
                }
                new.push(NewPart {
                    part,
                    rev,
                    folders: if session.folder_categories {
                        f.folders.clone()
                    } else {
                        Vec::new()
                    },
                });
            }
        }
        if to_job {
            self.apply_job_additions(&after);
            let m = self.i18n.ta(
                "toast-imported",
                &[("parts", added.into()), ("pieces", pieces.into())],
            );
            self.toast(ToastKind::Success, m, None);
        } else if linked > 0 {
            let m = self.i18n.ta("lib-already-there", &[("n", linked.into())]);
            self.toast(ToastKind::Warning, m, None);
        }
        if !known_ids.is_empty() {
            let edit = nest_store::library::BatchEdit {
                filler: Some(true),
                ..nest_store::library::BatchEdit::default()
            };
            self.request(move |s| s.batch_edit(&known_ids, &edit).map(|()| Reply::Done(None)));
        }
        if !new.is_empty() && self.store.is_some() {
            let done = (!to_job).then_some(("lib-saved-parts", new.len()));
            self.request(move |s| {
                for n in new {
                    let mut part = n.part;
                    part.category_id = folder_category(s, part.category_id, &n.folders)?;
                    s.insert_part(&part, &n.rev)?;
                }
                Ok(Reply::Done(done))
            });
        }
    }
}

/// PNG of the first sheet, for the nest list.
fn thumbnail(
    size: (f64, f64),
    parts: &[PartGeometry],
    sol: &nest_engine::solution::Solution,
) -> Option<Vec<u8>> {
    let sheet = sol.groups.first()?.sheets.first()?;
    let placed: Vec<nest_render::PlacedPart> = nest_core::job::sheet_parts(sheet)
        .into_iter()
        .map(|(part, transform)| nest_render::PlacedPart {
            part,
            transform,
            label: String::new(),
        })
        .collect();
    let scene = nest_render::SheetScene {
        width: size.0,
        height: size.1,
        parts,
        placed: &placed,
    };
    nest_render::render_sheet(&scene, 320, &nest_render::Style::default())
        .and_then(|p| nest_render::png(&p))
        .ok()
}

/// One DXF per part (current revision) into `folder`.
fn export_parts(
    s: &mut Store,
    ids: &[Id],
    folder: &std::path::Path,
    opts: &nest_dxf::write::WriteOptions,
) -> Result<usize, StoreError> {
    use nest_dxf::write::{
        Overwrite, PartOut, Placement, SheetOut, Target, target_path, write_sheet,
    };
    let mut n = 0;
    for id in ids {
        let part = s.part(id)?;
        let g = s.revision(id, part.current_rev)?.geometry;
        let b = g.bbox();
        if b.is_empty() {
            continue;
        }
        let sheet = SheetOut {
            width: b.width(),
            height: b.height(),
            placements: vec![Placement {
                part: 0,
                transform: nest_geom::Affine2::translate(-b.min.x, -b.min.y),
                host: None,
            }],
        };
        let out = write_sheet(
            &[PartOut {
                code: part.code.clone().unwrap_or_else(|| part.name.clone()),
                name: part.name.clone(),
                geometry: g,
            }],
            &sheet,
            opts,
        );
        let file: String = part
            .name
            .chars()
            .map(|c| {
                if "\\/:*?\"<>|".contains(c) || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let path = match target_path(
            folder,
            &format!("{file}.dxf"),
            Overwrite::Rename,
            std::path::Path::exists,
        ) {
            Target::Write(p) | Target::Ask(p) => p,
        };
        std::fs::write(path, out.bytes).map_err(|e| StoreError::Io(e.to_string()))?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::importer::ImportMsg;
    use nest_store::actor::StoreActor;
    use std::time::{Duration, Instant};

    fn wait(app: &mut App, done: impl Fn(&App) -> bool) {
        let t = Instant::now();
        loop {
            let _ = app.update(Message::Tick);
            if !app.busy() && app.lib.waiting == 0 && done(app) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn lib(app: &mut App, m: LibMsg) {
        let _ = app.update(Message::Library(m));
        wait(app, |_| true);
    }

    fn import(app: &mut App, path: &std::path::Path) {
        let _ = app.update(Message::Dropped(path.to_path_buf()));
        wait(app, |a| a.import.as_ref().is_none_or(|s| s.loading == 0));
        if app.import.is_some() {
            let _ = app.update(Message::Import(ImportMsg::Confirm));
        }
        wait(app, |a| a.import.is_none());
    }

    /// S18 and S3: files into the library, quick add, save, reopen, undo.
    #[test]
    fn library_flows_through_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("parts");
        std::fs::create_dir_all(folder.join("doors")).unwrap();
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/dxf/synthetic/plate_with_holes.dxf");
        std::fs::copy(corpus, folder.join("doors/plate.dxf")).unwrap();

        let (mut app, _) = App::new();
        let (actor, _) = StoreActor::start(Some(dir.path().join("library.sqlite"))).unwrap();
        app.store = Some(actor.handle());
        app.settings = AppSettings::default();

        // into the library only: the job stays empty, the subfolder becomes a category
        lib(&mut app, LibMsg::Open(LibTab::Parts));
        import(&mut app, &folder);
        wait(&mut app, |a| a.lib.page.total == 1);
        assert!(app.doc.job.items.is_empty());
        assert_eq!(app.lib.categories[0].name, "doors");
        // the same file again is linked, not duplicated
        import(&mut app, &folder);
        lib(&mut app, LibMsg::Open(LibTab::Parts));
        assert_eq!(app.lib.page.total, 1);

        // quick add twice: one line with the summed quantity, one undo step each
        let _ = app.update(Message::Library(LibMsg::Quick));
        lib(&mut app, LibMsg::QuickText("plate x3".into()));
        lib(&mut app, LibMsg::QuickAdd);
        lib(&mut app, LibMsg::QuickText("pla".into()));
        lib(&mut app, LibMsg::QuickAdd);
        assert_eq!(app.doc.job.items.len(), 1);
        assert_eq!(app.doc.job.items[0].qty, 4);
        let _ = app.update(Message::Undo);
        assert_eq!(app.doc.job.items[0].qty, 3);
        lib(&mut app, LibMsg::Close);
        lib(&mut app, LibMsg::Close);

        // nest, save, clear, open again
        app.doc.job.quality = nest_core::library::Quality::Fast;
        app.doc.job.time_limit_s = 1;
        let _ = app.update(Message::Nest);
        wait(&mut app, |a| {
            a.run.is_none() && a.result.as_ref().is_some_and(|r| r.reports.is_some())
        });
        let _ = app.update(Message::Save);
        wait(&mut app, |a| a.lib.open_nest.is_some());
        let saved = app.lib.open_nest.clone().unwrap();
        let solution = app.doc.solution.clone().unwrap();
        let _ = app.update(Message::ClearJob);
        assert!(app.doc.job.items.is_empty() && app.lib.open_nest.is_none());

        lib(&mut app, LibMsg::Open(LibTab::Nests));
        assert_eq!(app.lib.nests.len(), 1);
        lib(&mut app, LibMsg::OpenNest(saved.nest_id.clone()));
        wait(&mut app, |a| {
            a.result.as_ref().is_some_and(|r| r.reports.is_some())
        });
        assert!(!app.lib.open);
        assert_eq!(app.doc.solution.as_ref(), Some(&solution));
        assert_eq!(app.doc.job.items[0].qty, 3);
        assert_eq!(app.result.as_ref().and_then(|r| r.valid()), Some(true));
        assert_eq!(app.lib.open_nest, Some(saved.clone()));

        // "sent" and back
        lib(&mut app, LibMsg::Open(LibTab::Nests));
        lib(&mut app, LibMsg::SelectNest(saved.nest_id.clone()));
        lib(&mut app, LibMsg::SetSent(saved.nest_id.clone(), true));
        assert_eq!(app.lib.nests[0].nest.status, NestStatus::Sent);

        // an older version stays openable after saving over it
        let _ = app.update(Message::Save);
        wait(&mut app, |a| {
            a.lib.versions.as_ref().is_some_and(|v| v.1.len() == 2)
        });
        lib(&mut app, LibMsg::OpenVersion(saved.nest_id.clone(), 1));
        wait(&mut app, |a| {
            a.result.as_ref().is_some_and(|r| r.reports.is_some())
        });
        assert!(app.lib.open_nest.as_ref().is_some_and(|o| o.old));
        assert_eq!(app.doc.job.items.len(), 1);
        lib(&mut app, LibMsg::OpenNest(saved.nest_id.clone()));

        // a part default reaches the next job line, not the one already there
        lib(&mut app, LibMsg::Open(LibTab::Parts));
        let id = app.lib.page.rows[0].part.id.clone();
        lib(&mut app, LibMsg::Press(id.clone()));
        lib(&mut app, LibMsg::Release);
        lib(&mut app, LibMsg::Default(DefaultEdit::Priority(5)));
        assert_eq!(app.lib.usage.as_ref().map(|d| d.defaults.priority), Some(5));
        lib(&mut app, LibMsg::AddSelected);
        let priorities: Vec<i32> = app.doc.job.items.iter().map(|i| i.priority).collect();
        assert_eq!(priorities, [0, 5]);

        // mark the only sheet as cut: nothing is left
        lib(&mut app, LibMsg::MarkSheet(0, true));
        lib(&mut app, LibMsg::Remaining(saved.nest_id));
    }

    /// S4: lock what is good, add from the library, re-nest the rest; and put a part on a sheet by hand.
    #[test]
    fn library_parts_join_a_shown_layout() {
        use crate::editing::EditCmd;
        use crate::editing_ui::{EditMsg, RenestScope};
        use crate::sheet_canvas::CanvasMsg;
        use nest_geom::P2;

        let dir = tempfile::tempdir().unwrap();
        let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/dxf/synthetic/plate_with_holes.dxf");
        let (mut app, _) = App::new();
        let (actor, _) = StoreActor::start(Some(dir.path().join("library.sqlite"))).unwrap();
        app.store = Some(actor.handle());
        app.settings = AppSettings::default();
        app.doc.job.quality = nest_core::library::Quality::Fast;
        app.doc.job.time_limit_s = 1;
        let done =
            |a: &App| a.run.is_none() && a.result.as_ref().is_some_and(|r| r.reports.is_some());

        import(&mut app, &corpus);
        let _ = app.update(Message::Nest);
        wait(&mut app, done);
        let _ = app.update(Message::Editing(EditMsg::Cmd(EditCmd::LockSheet(0, true))));
        let locked = app.doc.solution.as_ref().unwrap().groups[0].sheets[0].placements[0].pose;

        lib(&mut app, LibMsg::Open(LibTab::Parts));
        let id = app.lib.page.rows[0].part.id.clone();
        lib(&mut app, LibMsg::Press(id.clone()));
        lib(&mut app, LibMsg::Release);
        lib(&mut app, LibMsg::AddSelected);
        assert_eq!(app.doc.job.items[0].qty, 2);
        // the layout stays on screen, ready to be completed
        assert!(app.doc.solution.is_some() && app.canvas_mode == CanvasMode::Sheets);
        lib(&mut app, LibMsg::Close);
        let _ = app.update(Message::Editing(EditMsg::Renest(RenestScope::Unlocked)));
        wait(&mut app, done);
        let all: Vec<_> = app.doc.solution.as_ref().unwrap().groups[0]
            .sheets
            .iter()
            .flat_map(|s| &s.placements)
            .collect();
        assert_eq!(all.len(), 2);
        assert!(all.iter().any(|p| p.locked && p.pose == locked));
        assert_eq!(app.result.as_ref().and_then(|r| r.valid()), Some(true));

        // one more, placed where the user clicks
        lib(&mut app, LibMsg::Open(LibTab::Parts));
        lib(&mut app, LibMsg::Press(id));
        lib(&mut app, LibMsg::Release);
        lib(&mut app, LibMsg::PlaceOnSheet);
        assert!(!app.lib.open && app.lib.place.is_some());
        wait(&mut app, done);
        let o = app.scene.sheets[0].origin;
        let _ = app.update(Message::Canvas(CanvasMsg::Press {
            at: P2::new(o.x + 1000.0, o.y + 700.0),
            hit: None,
            extend: false,
        }));
        wait(&mut app, done);
        let sheet = &app.doc.solution.as_ref().unwrap().groups[0].sheets[0];
        assert_eq!(sheet.placements.len(), 3);
        assert!(app.lib.place.is_none());
        assert_eq!(app.result.as_ref().and_then(|r| r.valid()), Some(true));
        let _ = app.update(Message::Undo);
        assert_eq!(
            app.doc.solution.as_ref().unwrap().groups[0].sheets[0]
                .placements
                .len(),
            2
        );
    }
}
