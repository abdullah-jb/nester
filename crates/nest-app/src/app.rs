//! Application state, messages and update logic.

use crate::batch::BatchMsg;
use crate::filler_ui::{FillerMsg, FillerState, Preview};
use crate::i18n::I18n;
use crate::importer::{ImportFile, ImportMsg, ImportSession};
use crate::library_ui::{LibMsg, LibraryState};
use crate::menu::{Menu, MenuMsg};
use crate::paste_dialog::{PasteMsg, PasteState};
use crate::persist;
use crate::scene::{Camera, ItemGeo, Scene};
use crate::sheet_canvas::{CanvasCache, CanvasMsg};
use crate::shortcuts::{self, Action};
use crate::table::{TableMsg, TableState};
use crate::theme::{self, Tokens};
use crate::view::STATUS_H;
use iced::keyboard::{self, Key, key::Named};
use iced::{Size, Subscription, Task};
use nest_core::commands::{Command, Doc, History, ItemEdit, align_solution};
use nest_core::library::{Material, Quality, SheetSize};
use nest_core::project::{ExportOptions, GrainChoice, Job, NestPlan, placed_counts};
use nest_core::recovery::AppPaths;
use nest_core::settings::{
    AppSettings, AutoMode, Language, ObjectiveChoice, Rotation, ThemeChoice, UiMode,
};
use nest_core::tasks::{TaskCtx, TaskId, TaskManager, TaskResult};
use nest_dxf::write::Overwrite;
use nest_engine::engine::{EngineEvent, Summary};
use nest_engine::optimize::CancelToken;
use nest_engine::problem::UnplacedReason;
use nest_engine::solution::Solution;
use nest_engine::validate::ValidationReport;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Numeric and text fields that keep what the user typed until it parses.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Field {
    ItemQty(u64),
    ItemPriority(u64),
    ItemName(u64),
    SheetLen,
    SheetWid,
    SheetQty,
    CustomDeg,
    Spacing,
    Edge,
    TimeLimit,
    Seed,
    PairMin,
    Threads,
    JobName,
    Customer,
    Filter,
    BatchQty,
    BatchPriority,
    MatName(usize),
    MatThk(usize),
    MatDensity(usize),
    MatSpacing(usize),
    MatEdge(usize),
    SizeLen(usize),
    SizeWid(usize),
    JoinTol,
    GapClose,
    CurveTol,
    MatchTol,
    QtyPattern,
    RulePattern(usize),
    CacheMb,
    Tolerance,
    UiScale,
    ExportFolder,
    ExportPattern,
}

/// Settings window pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Nesting,
    Import,
    Export,
    Machine,
    Presets,
    View,
    Features,
    Materials,
    Sheets,
    QuickBar,
    Shortcuts,
}

impl Tab {
    pub const ALL: [Tab; 12] = [
        Tab::General,
        Tab::Nesting,
        Tab::Import,
        Tab::Export,
        Tab::Machine,
        Tab::Presets,
        Tab::View,
        Tab::Features,
        Tab::Materials,
        Tab::Sheets,
        Tab::QuickBar,
        Tab::Shortcuts,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Tab::General => "tab-general",
            Tab::Nesting => "tab-nesting",
            Tab::Import => "tab-import",
            Tab::Export => "tab-export",
            Tab::Machine => "tab-machine",
            Tab::Presets => "tab-presets",
            Tab::View => "tab-view",
            Tab::Features => "tab-features",
            Tab::Materials => "tab-materials",
            Tab::Sheets => "tab-sheets",
            Tab::QuickBar => "tab-quickbar",
            Tab::Shortcuts => "tab-shortcuts",
        }
    }
}

/// Modal dialogs.
#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    Settings(Tab),
    Export,
    Shortcuts,
    Paste,
    About,
    FillerJob,
}

/// What the canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasMode {
    Parts,
    Sheets,
}

/// Fixes offered next to unplaced parts (PLAN §8.11).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fix {
    LargerSheet,
    AllowRotation(u64),
    RemoveSheetLimit,
    Deeper,
}

/// Setting a value through a field accessor (keeps the message list short).
pub type BoolRef = fn(&mut AppSettings) -> &mut bool;
pub type AutoRef = fn(&mut AppSettings) -> &mut AutoMode;
pub type JobBoolRef = fn(&mut Job) -> &mut bool;

/// Which part of the right panel is shown when the sheets can be edited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideTab {
    #[default]
    Result,
    Edit,
}

/// The edge being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Parts,
    Properties,
    Table,
}

/// A key press as Iced reports it.
#[derive(Clone, Debug)]
pub struct KeyPress {
    pub key: Key,
    pub modified: Key,
    pub physical: keyboard::key::Physical,
    pub mods: keyboard::Modifiers,
}

/// Changing the keyboard shortcuts.
#[derive(Clone, Copy, Debug)]
pub enum ShortcutMsg {
    /// Wait for the new key of an action.
    Capture(Action),
    Reset(Action),
    ResetAll,
}

#[derive(Debug, Clone)]
pub enum Message {
    // files
    PickFiles,
    PickFolder,
    Picked(Vec<PathBuf>),
    Dropped(PathBuf),
    DropHover(bool),
    OpenRecent(String),
    Import(ImportMsg),
    // library
    Autosave(crate::autosave::Msg),
    Library(LibMsg),
    Save,
    QuickMove(usize),
    Modifiers(keyboard::Modifiers),
    Shortcut(ShortcutMsg),
    SideTab(SideTab),
    // job table
    SelectItem(Option<u64>),
    QtyStep(u64, i64),
    RemoveItem(u64),
    DuplicateItem(u64),
    SkipItem(u64, bool),
    ItemRotation(u64, Option<Rotation>),
    ItemMaterial(u64, Option<String>),
    ItemGrain(u64, GrainChoice),
    ClearJob,
    Paste(PasteMsg),
    Batch(BatchMsg),
    Table(TableMsg),
    Menu(MenuMsg),
    /// A line of a menu was chosen: close the menu, then do it.
    MenuPick(Box<Message>),
    Filler(FillerMsg),
    // fields
    Edit(Field, String),
    // quick bar / job settings
    Material(String),
    Sheet(SheetSize),
    Rotation(Rotation),
    Quality(Quality),
    Objective(ObjectiveChoice),
    JobBool(JobBoolRef, bool),
    ResetSpacing,
    ResetEdge,
    // run
    Nest,
    Stop,
    Improve,
    Tick,
    ApplyFix(Fix),
    // canvas
    Canvas(CanvasMsg),
    Editing(crate::editing_ui::EditMsg),
    CanvasMode(CanvasMode),
    FitAll,
    ShowSheet(usize),
    StepSheet(i32),
    ZoomBy(f64),
    ShowProblem(usize, usize),
    // dialogs
    Open(Modal),
    CloseModal,
    BrowseExportFolder,
    ExportFolderPicked(Option<PathBuf>),
    ExportOverride(bool),
    DoExport,
    OpenFolder(PathBuf),
    DismissToast(u64),
    // settings
    SetBool(BoolRef, bool),
    SetAuto(AutoRef, AutoMode),
    SetUiMode(UiMode),
    SetLang(Language),
    SetTheme(ThemeChoice),
    SetDefaultRotation(Rotation),
    SetDefaultQuality(Quality),
    SetDefaultObjective(ObjectiveChoice),
    SetDxfVersion(nest_core::settings::DxfVersionChoice),
    SetContours(nest_core::settings::ContoursChoice),
    SetColorBy(nest_core::settings::ColorBy),
    SetDefaultMaterial(String),
    SetDefaultSheet(SheetSize),
    AddMaterial,
    RemoveMaterial(usize),
    AddSheetSize,
    RemoveSheetSize(usize),
    PinQuick(String, bool),
    ResetPage(Tab),
    ResetAll,
    /// Search, presets, machine, wizard and settings files (see `comfort_ui`).
    Comfort(crate::comfort_ui::Msg),
    // general
    ToggleMode,
    ToggleLang,
    ToggleTheme,
    TogglePanel(bool),
    /// The edge of a panel was grabbed.
    ResizeStart(Grip),
    /// The pointer moved here while a panel is being resized.
    ResizeMove(iced::Point),
    ResizeEnd,
    Undo,
    Redo,
    Key(KeyPress),
    WindowResized(Size),
}

/// Background results.
pub enum Bg {
    Filled(Box<Preview>),
    Imported(Vec<ImportFile>, Vec<(String, String)>),
    Validated(u64, Vec<ValidationReport>),
    Exported(Result<Vec<PathBuf>, String>, PathBuf),
}

/// What a background task is doing (to clean up if it fails).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BgKind {
    Import(usize),
    Validate,
    Export,
    Fill,
}

struct BgTask {
    id: TaskId,
    kind: BgKind,
    rx: crossbeam_channel::Receiver<TaskResult<Bg>>,
}

/// The nesting run in progress.
pub struct Running {
    pub rx: Receiver<EngineEvent>,
    pub cancel: CancelToken,
    pub started: Instant,
    pub limit: Option<Duration>,
    pub iterations: u64,
    pub best: Option<Summary>,
    /// Improve: the result to beat.
    pub base: Option<Arc<Solution>>,
    pub improve: bool,
    pub last_scene: Instant,
    pub pending: Option<Arc<Solution>>,
    pub ctx: Arc<RunCtx>,
    /// Partial re-nest: the layout whose kept and locked parts must survive.
    pub keep: Option<(Arc<nest_core::edit::Editor>, Arc<Solution>)>,
}

/// Frozen inputs of a run (R8): plan, item ids, names and outlines at the time Nest was pressed.
pub struct RunCtx {
    pub plan: NestPlan,
    pub uids: Vec<u64>,
    pub names: Vec<String>,
    pub geo: Vec<Arc<ItemGeo>>,
    pub job: Job,
}

impl RunCtx {
    /// The inputs of a run of today's job (for a partial re-nest).
    pub fn current(&self, job: &Job, settings: &AppSettings, geo: &[Arc<ItemGeo>]) -> RunCtx {
        RunCtx::of(job.plan(settings), job, geo)
    }

    /// Frozen inputs: the job rows, then the plan's filler parts.
    pub(crate) fn of(plan: NestPlan, job: &Job, geo: &[Arc<ItemGeo>]) -> RunCtx {
        let rows = job.items.len();
        let extra: Vec<_> = plan.parts.iter().skip(rows).collect();
        let mut names: Vec<String> = job.items.iter().map(|i| i.name.clone()).collect();
        names.extend(extra.iter().map(|p| p.name.clone()));
        let mut geo = geo.to_vec();
        geo.extend(extra.iter().map(|p| Arc::new(ItemGeo::new(&p.geometry))));
        RunCtx {
            uids: job.items.iter().map(|i| i.uid).collect(),
            names,
            geo,
            job: job.clone(),
            plan,
        }
    }

    /// The same frozen inputs, re-indexed to the rows the job has now (the layout's item numbers
    /// are row numbers, and rows can be added, removed or moved after the run).
    fn aligned(&self, job: &Job, settings: &AppSettings, geo: &[Arc<ItemGeo>]) -> RunCtx {
        let old_row: Vec<Option<usize>> = job
            .items
            .iter()
            .map(|it| self.uids.iter().position(|u| *u == it.uid))
            .collect();
        let mut plan = self.plan.clone();
        // parts the run did not know get today's inputs; they have no placements
        let now = old_row
            .iter()
            .any(Option::is_none)
            .then(|| job.plan(settings));
        plan.parts = old_row
            .iter()
            .enumerate()
            .filter_map(|(i, k)| match k {
                Some(k) => self.plan.parts.get(*k).cloned(),
                None => now.as_ref().and_then(|p| p.parts.get(i).cloned()),
            })
            .collect();
        // the filler parts stay after the rows
        let fillers = self.plan.job_part_count();
        if let Some(f) = &mut plan.filler {
            f.first = plan.parts.len();
            plan.parts
                .extend(self.plan.parts.iter().skip(fillers).cloned());
        }
        for g in &mut plan.groups {
            g.members = g
                .members
                .iter()
                .filter_map(|m| old_row.iter().position(|k| *k == Some(*m)))
                .collect();
        }
        RunCtx {
            job: self.job.clone(),
            ..RunCtx::of(plan, job, geo)
        }
    }
}

/// A nesting result.
pub struct NestResult {
    pub ctx: Arc<RunCtx>,
    pub solution: Arc<Solution>,
    pub reports: Option<Vec<ValidationReport>>,
    pub placed: Vec<u64>,
    pub seconds: f64,
    pub iterations: u64,
    pub finished: bool,
    pub weight: f64,
    pub generation: u64,
    /// [`Doc::run`] of this layout.
    pub run: u64,
}

impl NestResult {
    pub fn valid(&self) -> Option<bool> {
        self.reports
            .as_ref()
            .map(|r| r.iter().all(ValidationReport::is_valid))
    }

    pub fn errors(&self) -> usize {
        self.reports
            .as_ref()
            .map_or(0, |r| r.iter().map(|x| x.errors.len()).sum())
    }
}

pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub text: String,
    pub folder: Option<PathBuf>,
    /// `None`: stays until the user closes it.
    pub until: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Warning,
    Error,
}

pub struct App {
    pub settings: AppSettings,
    pub i18n: I18n,
    pub tokens: Tokens,
    /// The open job and its layout. Change it through [`App::exec`], so that undo sees the change.
    pub doc: Doc,
    pub history: History,
    /// Frozen inputs and run figures (seconds, iterations) of every run, by [`Doc::run`].
    runs: HashMap<u64, (Arc<RunCtx>, f64, u64)>,
    next_run: u64,
    /// The library database (`None` if it could not be opened; the app works without it).
    pub store: Option<nest_store::actor::StoreHandle>,
    _store_actor: Option<nest_store::actor::StoreActor>,
    pub lib: LibraryState,
    pub tasks: TaskManager,
    bg: Vec<BgTask>,
    pub job_dir: Option<PathBuf>,
    last_edit: Option<(Field, Instant)>,
    pub geo: Vec<Arc<ItemGeo>>,
    pub bufs: HashMap<Field, String>,
    pub selected: Option<u64>,
    /// Parts selected together for batch edit (Ctrl/Shift click).
    pub multi: BTreeSet<u64>,
    /// Keyboard modifiers held right now.
    pub mods: keyboard::Modifiers,
    pub paste: Option<PasteState>,
    pub filler: FillerState,
    pub result: Option<NestResult>,
    pub stale: bool,
    pub run: Option<Running>,
    pub scene: Arc<Scene>,
    pub scene_gen: u64,
    pub canvas_mode: CanvasMode,
    pub camera: Camera,
    pub canvas_size: Size,
    pub canvas_cache: CanvasCache,
    pub thumbs: HashMap<u64, Arc<ItemGeo>>,
    pub import: Option<ImportSession>,
    pub modal: Option<Modal>,
    pub export_override: bool,
    pub exporting: bool,
    pub toasts: Vec<Toast>,
    toast_id: u64,
    pub drop_hover: bool,
    pub validating: bool,
    pub window: Size,
    pub fit_pending: bool,
    pub comfort: crate::comfort_ui::State,
    /// Autosave and crash recovery.
    pub recover: crate::autosave::State,
    /// The side panel being resized (`true`: parts).
    pub resizing: Option<Grip>,
    /// The open menu of the menu bar.
    pub menu: Option<Menu>,
    /// The wide parts table.
    pub table: TableState,
    /// The right panel's tab.
    pub side_tab: SideTab,
    /// The canvas part under the pointer (scene index).
    pub hover_part: Option<usize>,
    /// The action waiting for its new key in Settings → Shortcuts.
    pub shortcut_capture: Option<Action>,
    /// Manual editing of the sheets.
    pub edit: crate::editing_ui::EditUi,
}

pub const SCENE_INTERVAL: Duration = Duration::from_millis(250);

impl App {
    pub fn new() -> (App, Task<Message>) {
        let first_run = persist::path().is_some_and(|p| !p.exists());
        let (settings, problem) = persist::load();
        let units = settings.general.units;
        let tokens = tokens_for(&settings);
        let job = Job::new(&settings);
        let (store_actor, store_problem) = open_library();
        let mut app = App {
            i18n: {
                let mut i = I18n::new(settings.general.language);
                i.units = units;
                i
            },
            tokens,
            doc: Doc {
                job,
                solution: None,
                run: 0,
            },
            history: History::default(),
            runs: HashMap::new(),
            next_run: 0,
            store: store_actor.as_ref().map(|a| a.handle()),
            _store_actor: store_actor,
            lib: LibraryState::default(),
            tasks: TaskManager::new(),
            bg: Vec::new(),
            job_dir: None,
            last_edit: None,
            geo: Vec::new(),
            bufs: HashMap::new(),
            selected: None,
            multi: BTreeSet::new(),
            mods: keyboard::Modifiers::default(),
            paste: None,
            filler: FillerState::default(),
            result: None,
            stale: false,
            run: None,
            scene: Arc::new(Scene::default()),
            scene_gen: 1,
            canvas_mode: CanvasMode::Parts,
            camera: Camera::default(),
            canvas_size: Size::new(900.0, 600.0),
            canvas_cache: CanvasCache::default(),
            thumbs: HashMap::new(),
            import: None,
            modal: None,
            export_override: false,
            exporting: false,
            toasts: Vec::new(),
            toast_id: 0,
            drop_hover: false,
            validating: false,
            window: Size::new(settings.layout.window.0, settings.layout.window.1),
            fit_pending: true,
            comfort: crate::comfort_ui::State::new(&settings, first_run),
            recover: crate::autosave::State::new(&settings),
            resizing: None,
            menu: None,
            table: TableState::default(),
            side_tab: SideTab::Result,
            hover_part: None,
            shortcut_capture: None,
            edit: crate::editing_ui::EditUi::default(),
            settings,
        };
        if let Some(p) = problem {
            let msg = app.i18n.ta("toast-settings-broken", &[("e", p.into())]);
            app.toast(ToastKind::Warning, msg, None);
        }
        if let Some(e) = store_problem {
            let msg = app.i18n.ta("toast-library", &[("e", e.into())]);
            app.toast(ToastKind::Error, msg, None);
        }
        // files given on the command line (PLAN §11.8)
        let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let task = app.recover_on_start(!args.is_empty());
        if !args.is_empty() {
            app.start_import(args);
        }
        (app, task)
    }

    pub fn title(&self) -> String {
        let mut t = String::from("Nester"); // i18n-ok: product name
        if !self.doc.job.items.is_empty() {
            t.push_str(&format!(" — {}", self.doc.job.name));
        }
        t
    }

    pub fn advanced(&self) -> bool {
        self.settings.general.ui_mode == UiMode::Advanced
    }

    pub fn tr(&self, k: &str) -> String {
        self.i18n.t(k)
    }

    pub(crate) fn save_settings(&mut self) {
        if let Err(e) = persist::save(&self.settings) {
            let m = self.i18n.ta("toast-settings-save", &[("e", e.into())]);
            self.toast(ToastKind::Error, m, None);
        }
    }

    pub fn toast(&mut self, kind: ToastKind, text: String, folder: Option<PathBuf>) {
        self.toast_id += 1;
        // errors stay until the user has read them
        let secs = match kind {
            ToastKind::Error => None,
            ToastKind::Warning => Some(7),
            ToastKind::Success => Some(4),
        };
        self.toasts.push(Toast {
            id: self.toast_id,
            kind,
            text,
            folder,
            until: secs.map(|s| Instant::now() + Duration::from_secs(s)),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    // ---------- job editing with undo ----------

    /// Applies a command to the job and its layout and records it for undo.
    pub fn exec(&mut self, cmd: Command) -> bool {
        self.last_edit = None;
        let ok = self.history.execute(&mut self.doc, cmd).is_ok();
        if ok {
            self.after_change();
        }
        ok
    }

    /// Like [`App::exec`] for typed values: keystrokes in one field within a second are one step.
    fn exec_typed(&mut self, field: &Field, cmd: Command) {
        let now = Instant::now();
        if let Some((f, at)) = &self.last_edit
            && f == field
            && now.duration_since(*at) < Duration::from_secs(1)
        {
            // the step being typed is replaced, not stacked
            let _ = self.history.undo(&mut self.doc);
        }
        if self.exec(cmd) {
            self.last_edit = Some((field.clone(), now));
        }
    }

    /// The command that changes one field of an item, if it changes anything.
    fn item_cmd(&self, uid: u64, edit: ItemEdit) -> Option<Command> {
        let it = self.doc.job.items.iter().find(|i| i.uid == uid)?;
        edit.changes(it).then_some(Command::SetItem {
            uid,
            edit,
            old: None,
        })
    }

    fn edit_item(&mut self, uid: u64, edit: ItemEdit) {
        if let Some(c) = self.item_cmd(uid, edit) {
            self.exec(c);
        }
    }

    /// The command that changes job-level settings, if `f` changes anything.
    fn job_cmd(&self, f: impl FnOnce(&mut Job)) -> Option<Command> {
        let mut job = self.doc.job.clone();
        f(&mut job);
        (job != self.doc.job).then(|| Command::SetJob {
            job: Box::new(job),
            old: None,
        })
    }

    fn edit_job(&mut self, f: impl FnOnce(&mut Job)) {
        if let Some(c) = self.job_cmd(f) {
            self.exec(c);
        }
    }

    /// Brings the views up to date after `doc` changed (command, undo or redo).
    pub fn after_change(&mut self) {
        // a preview made from another layout is stale
        if self
            .filler
            .preview
            .as_ref()
            .is_some_and(|p| self.doc.solution.as_ref() != Some(&p.base))
        {
            self.filler.preview = None;
        }
        let items = &self.doc.job.items;
        self.multi.retain(|u| items.iter().any(|i| i.uid == *u));
        self.sync_geo();
        self.sync_result();
        self.autosave_changed();
        if self.canvas_mode == CanvasMode::Parts || self.result.is_none() {
            self.rebuild_scene();
        }
    }

    /// Makes the shown result follow `doc.solution`. While a run is going the canvas shows the run.
    fn sync_result(&mut self) {
        if self.run.is_some() {
            self.stale = false;
            return;
        }
        let Some(solution) = &self.doc.solution else {
            self.result = None;
            self.stale = false;
            self.canvas_mode = CanvasMode::Parts;
            return;
        };
        let Some((ctx, seconds, iterations)) = self.runs.get(&self.doc.run).cloned() else {
            return;
        };
        self.stale = !self.doc.job.same_layout_inputs(&ctx.job);
        let same = self.result.as_ref().is_some_and(|r| {
            r.finished
                && r.run == self.doc.run
                && *r.solution == *solution
                && r.ctx.uids.len() == self.doc.job.items.len()
                && r.ctx
                    .uids
                    .iter()
                    .zip(&self.doc.job.items)
                    .all(|(u, i)| *u == i.uid)
                && r.ctx
                    .names
                    .iter()
                    .zip(&self.doc.job.items)
                    .all(|(n, i)| *n == i.name)
        });
        if same {
            return;
        }
        let solution = Arc::new(solution.clone());
        let ctx = Arc::new(ctx.aligned(&self.doc.job, &self.settings, &self.geo));
        self.set_solution(ctx, solution, true, iterations, seconds);
        if let Some(r) = &mut self.result {
            r.run = self.doc.run;
        }
        if self.canvas_mode == CanvasMode::Sheets {
            self.rebuild_scene();
        }
        self.start_validation();
    }

    fn sync_geo(&mut self) {
        let mut v = Vec::with_capacity(self.doc.job.items.len());
        for it in &self.doc.job.items {
            let g = self
                .thumbs
                .entry(it.uid)
                .or_insert_with(|| Arc::new(ItemGeo::new(&it.geometry)))
                .clone();
            v.push(g);
        }
        let live: std::collections::HashSet<u64> =
            self.doc.job.items.iter().map(|i| i.uid).collect();
        self.thumbs.retain(|k, _| live.contains(k));
        self.geo = v;
    }

    pub fn rebuild_scene(&mut self) {
        let scene = match (self.canvas_mode, &self.result) {
            (CanvasMode::Sheets, Some(r)) => match &self.filler.preview {
                Some(p) => Scene::from_solution(&p.solution, &p.ctx.plan, &p.ctx.geo),
                None => Scene::from_solution(&r.solution, &r.ctx.plan, &r.ctx.geo),
            },
            _ => Scene::preview(&self.doc.job, &self.geo),
        };
        self.scene = Arc::new(scene);
        self.scene_gen += 1;
        if self.fit_pending {
            self.fit_all();
        }
    }

    pub fn fit_all(&mut self) {
        self.camera = Camera::fit(
            self.scene.bounds,
            self.canvas_size.width,
            self.canvas_size.height,
        );
        self.fit_pending = false;
    }

    /// The inputs of the layout on screen (a filler preview has more parts).
    fn shown_ctx<'a>(&'a self, r: &'a NestResult) -> &'a RunCtx {
        self.filler.preview.as_ref().map_or(&r.ctx, |p| &p.ctx)
    }

    /// Item names / outlines / selection as the canvas sees them.
    pub fn canvas_names(&self) -> Vec<String> {
        match (self.canvas_mode, &self.result) {
            (CanvasMode::Sheets, Some(r)) => self.shown_ctx(r).names.clone(),
            _ => self.doc.job.items.iter().map(|i| i.name.clone()).collect(),
        }
    }

    pub fn canvas_geo(&self) -> &[Arc<ItemGeo>] {
        match (self.canvas_mode, &self.result) {
            (CanvasMode::Sheets, Some(r)) => &self.shown_ctx(r).geo,
            _ => &self.geo,
        }
    }

    pub fn canvas_selected(&self) -> Option<usize> {
        let uid = self.selected?;
        match (self.canvas_mode, &self.result) {
            (CanvasMode::Sheets, Some(r)) => r.ctx.uids.iter().position(|u| *u == uid),
            _ => self.doc.job.items.iter().position(|i| i.uid == uid),
        }
    }

    fn canvas_uid(&self, item: usize) -> Option<u64> {
        match (self.canvas_mode, &self.result) {
            (CanvasMode::Sheets, Some(r)) => r.ctx.uids.get(item).copied(),
            _ => self.doc.job.items.get(item).map(|i| i.uid),
        }
    }

    // ---------- import ----------

    pub(crate) fn start_import(&mut self, paths: Vec<PathBuf>) {
        let files = crate::importer::collect(&paths);
        if files.is_empty() {
            let m = self.tr("toast-no-dxf");
            self.toast(ToastKind::Warning, m, None);
            return;
        }
        for p in &paths {
            self.settings.push_recent(&p.display().to_string());
        }
        self.save_settings();
        if !self.lib.open && self.job_dir.is_none() {
            self.job_dir = files[0].parent().map(PathBuf::from);
            let name = paths
                .first()
                .and_then(|p| {
                    if p.is_dir() {
                        p.file_name()
                    } else {
                        p.file_stem()
                    }
                })
                .map(|s| s.to_string_lossy().to_string());
            if self.doc.job.items.is_empty()
                && let Some(n) = name
            {
                self.doc.job.name = n;
            }
        }
        let opts = self.settings.import_options();
        let n = files.len();
        let dest = if self.lib.open {
            crate::importer::Dest::Library
        } else {
            crate::importer::Dest::Job
        };
        let lookup = self.store.clone();
        let link = self.link_known_shapes();
        let category = self.lib.category.clone().filter(|_| self.lib.open);
        let folder_mode = self.settings.library.folders_as_categories;
        match &mut self.import {
            Some(s) => s.loading += n,
            None => {
                self.import = Some(ImportSession {
                    files: Vec::new(),
                    selected: 0,
                    loading: n,
                    only_when_needed: self.settings.import.dialog_only_when_needed,
                    dest,
                    category,
                    categories: Vec::new(),
                    tags: String::new(),
                    folder_categories: folder_mode != AutoMode::Off,
                    remember: Vec::new(),
                })
            }
        }
        self.spawn_bg("task-import", BgKind::Import(n), move |task| {
            let mut out = Vec::with_capacity(files.len());
            for chunk in files.chunks(8) {
                if task.is_cancelled() {
                    break;
                }
                out.extend(crate::importer::load_all(chunk, &opts));
                task.set_progress(out.len() as f32 / files.len() as f32);
            }
            for f in &mut out {
                f.folders = crate::library_ui::subfolders(&paths, &f.path);
            }
            let categories = lookup.map_or_else(Vec::new, |store| {
                crate::library_ui::match_library(&store, &mut out, link)
            });
            Ok(Bg::Imported(out, categories))
        });
    }

    pub(crate) fn spawn_bg(
        &mut self,
        label: &str,
        kind: BgKind,
        body: impl FnOnce(&TaskCtx) -> Result<Bg, String> + Send + 'static,
    ) {
        let (id, rx) = self.tasks.spawn(label, body);
        self.bg.push(BgTask { id, kind, rx });
    }

    /// Stops reading files (the import dialog was cancelled).
    fn cancel_import(&mut self) {
        self.import = None;
        self.filler.mark_imports = false;
        let tasks = &self.tasks;
        self.bg.retain(|t| {
            let import = matches!(t.kind, BgKind::Import(_));
            if import {
                tasks.cancel(t.id);
            }
            !import
        });
    }

    /// Background tasks not finished yet.
    pub fn busy(&self) -> bool {
        !self.bg.is_empty() || self.filler.waiting()
    }

    /// A filling run is in progress.
    pub(crate) fn filling(&self) -> bool {
        self.bg.iter().any(|t| t.kind == BgKind::Fill)
    }

    fn confirm_import(&mut self) {
        let Some(s) = self.import.take() else {
            return;
        };
        for a in &s.remember {
            a.store(&mut self.settings.import);
        }
        if !s.remember.is_empty()
            || self.settings.import.dialog_only_when_needed != s.only_when_needed
        {
            self.settings.import.dialog_only_when_needed = s.only_when_needed;
            self.save_settings();
        }
        self.import_confirmed(&s);
    }

    // ---------- nesting ----------

    pub(crate) fn start_nest(&mut self, improve: bool) {
        if self.run.is_some() {
            return;
        }
        self.side_tab = SideTab::Result;
        self.edit.reset_gestures();
        // Improve never moves a locked part
        if improve && self.has_locked() {
            self.start_renest(nest_core::edit::Renest::Unlocked, true);
            return;
        }
        if self.doc.job.items.iter().all(|i| i.skip) {
            let m = self.tr("toast-nothing-to-nest");
            self.toast(ToastKind::Warning, m, None);
            return;
        }
        let (ctx, base) = if improve {
            match &self.result {
                Some(r) => (r.ctx.clone(), Some(r.solution.clone())),
                None => return,
            }
        } else {
            let mut job = self.doc.job.clone();
            job.filled.clear();
            let plan = job.plan(&self.settings);
            (Arc::new(RunCtx::of(plan, &job, &self.geo)), None)
        };
        let mut opts = ctx.plan.opts;
        if improve {
            // continue from where we were: a new seed, the same time budget again
            opts.seed = Some(
                base.as_ref()
                    .map_or(1, |b| b.seed.wrapping_add(0x9E37_79B9)),
            );
        }
        let cancel = CancelToken::new();
        let rx = nest_engine::engine::run(ctx.plan.requests(), opts, cancel.clone());
        self.run = Some(Running {
            rx,
            cancel,
            started: Instant::now(),
            limit: opts.limits.time,
            iterations: 0,
            best: None,
            base,
            improve,
            last_scene: Instant::now() - SCENE_INTERVAL,
            pending: None,
            ctx,
            keep: None,
        });
        self.filler.preview = None;
        self.last_edit = None;
        if !improve {
            self.stale = false;
            self.canvas_mode = CanvasMode::Sheets;
            self.fit_pending = true;
        }
    }

    fn better(a: &Solution, b: &Solution) -> bool {
        let sa = Summary::of(a);
        let sb = Summary::of(b);
        let la: f64 = a
            .groups
            .iter()
            .map(|g| g.stats.last_sheet_used_length)
            .sum();
        let lb: f64 = b
            .groups
            .iter()
            .map(|g| g.stats.last_sheet_used_length)
            .sum();
        (sa.unplaced, sa.sheets) < (sb.unplaced, sb.sheets)
            || ((sa.unplaced, sa.sheets) == (sb.unplaced, sb.sheets) && la < lb - 1e-6)
    }

    pub(crate) fn set_solution(
        &mut self,
        ctx: Arc<RunCtx>,
        sol: Arc<Solution>,
        finished: bool,
        iterations: u64,
        seconds: f64,
    ) {
        let placed = placed_counts(&sol, ctx.uids.len());
        let weight = ctx.plan.weight_kg(&sol);
        let generation = self.result.as_ref().map_or(1, |r| r.generation + 1);
        self.result = Some(NestResult {
            ctx,
            solution: sol,
            reports: None,
            placed,
            seconds,
            iterations,
            finished,
            weight,
            generation,
            run: 0,
        });
        if self.canvas_mode == CanvasMode::Sheets {
            self.rebuild_scene();
        }
    }

    fn poll_run(&mut self) {
        let Some(run) = &mut self.run else {
            return;
        };
        let mut finished: Option<Option<Arc<Solution>>> = None;
        let mut failed: Option<String> = None;
        loop {
            match run.rx.try_recv() {
                Ok(EngineEvent::Progress {
                    iterations, best, ..
                }) => {
                    run.iterations = iterations;
                    if best.is_some() {
                        run.best = best;
                    }
                }
                Ok(EngineEvent::Improved(s)) => {
                    run.best = Some(Summary::of(&s));
                    let beats = run.base.as_ref().is_none_or(|b| Self::better(&s, b));
                    if beats {
                        run.pending = Some(s);
                    }
                }
                Ok(EngineEvent::Finished(mut sols)) => {
                    finished = Some((!sols.is_empty()).then(|| sols.swap_remove(0)));
                    break;
                }
                Ok(EngineEvent::Failed(e)) => {
                    failed = Some(e.to_string());
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = Some(None);
                    break;
                }
            }
        }
        let seconds = run.started.elapsed().as_secs_f64();
        let iterations = run.iterations;
        let ctx = run.ctx.clone();
        // live result, at most 4 times a second (PLAN §6.7)
        let live = if run.last_scene.elapsed() >= SCENE_INTERVAL || finished.is_some() {
            run.last_scene = Instant::now();
            run.pending.take()
        } else {
            None
        };
        if let Some(s) = live {
            self.set_solution(ctx.clone(), s, false, iterations, seconds);
        }
        if let Some(e) = failed {
            self.run = None;
            self.result = None;
            self.after_change();
            let m = self.i18n.ta("toast-nest-failed", &[("e", e.into())]);
            self.toast(ToastKind::Error, m, None);
            return;
        }
        if let Some(fin) = finished {
            let run = self.run.take();
            let base = run.as_ref().and_then(|r| r.base.clone());
            let keep = run.as_ref().and_then(|r| r.keep.clone());
            // a partial re-nest gives back the user's own lock flags
            let fin = match (&keep, fin) {
                (Some((editor, before)), Some(s)) => {
                    Some(Arc::new(editor.merge_renest(before, (*s).clone())))
                }
                (_, fin) => fin,
            };
            let improve = run.as_ref().is_some_and(|r| r.improve);
            let best = match (fin, base) {
                (Some(s), Some(b)) => Some(if Self::better(&s, &b) { s } else { b }),
                (Some(s), None) => Some(s),
                (None, b) => b,
            };
            let Some(s) = best else {
                self.result = None;
                self.after_change();
                return;
            };
            let unchanged = improve && self.doc.solution.as_ref() == Some(&*s);
            let sum = Summary::of(&s);
            if !unchanged {
                // the job may have changed while the run was going
                let mut solution = (*s).clone();
                let rows: Vec<u64> = self.doc.job.items.iter().map(|i| i.uid).collect();
                align_solution(&mut solution, &ctx.uids, &rows);
                let new = self.new_run(ctx.clone(), seconds, iterations);
                self.result = None;
                self.exec(Command::ApplyResult {
                    solution: Some(Box::new(solution)),
                    run: new,
                    old: None,
                });
            } else {
                self.result = None;
                self.after_change();
            }
            let m = if unchanged {
                self.tr("toast-improve-none")
            } else {
                self.i18n.ta(
                    "toast-nest-done",
                    &[
                        ("sheets", sum.sheets.into()),
                        ("util", format!("{:.1}", sum.utilization_net * 100.0).into()),
                    ],
                )
            };
            self.toast(ToastKind::Success, m, None);
            self.autosave_after_run();
            if !unchanged {
                self.fill_after_nest();
            }
        }
    }

    /// Remembers the inputs and figures of a new layout; returns its run number.
    pub(crate) fn new_run(&mut self, ctx: Arc<RunCtx>, seconds: f64, iterations: u64) -> u64 {
        self.next_run += 1;
        self.runs.insert(self.next_run, (ctx, seconds, iterations));
        self.next_run
    }

    pub(crate) fn start_validation(&mut self) {
        // one check at a time; a layout that changes meanwhile is checked when it ends
        if self.validating {
            return;
        }
        let Some(r) = &self.result else {
            return;
        };
        let ctx = r.ctx.clone();
        let sol = r.solution.clone();
        let generation = r.generation;
        self.validating = true;
        self.spawn_bg("task-validate", BgKind::Validate, move |_| {
            Ok(Bg::Validated(generation, ctx.plan.validate(&sol)))
        });
    }

    fn poll_bg(&mut self) {
        let mut done = Vec::new();
        let mut failed = Vec::new();
        self.bg.retain(|t| match t.rx.try_recv() {
            Ok(TaskResult::Done(v) | TaskResult::Cancelled(Some(v))) => {
                done.push(v);
                false
            }
            Ok(TaskResult::Failed(e)) => {
                failed.push((t.kind, e));
                false
            }
            Ok(TaskResult::Cancelled(None))
            | Err(crossbeam_channel::TryRecvError::Disconnected) => {
                failed.push((t.kind, String::new()));
                false
            }
            Err(crossbeam_channel::TryRecvError::Empty) => true,
        });
        self.tasks.clear_finished();
        for (kind, e) in failed {
            match kind {
                BgKind::Import(n) => {
                    if let Some(s) = &mut self.import {
                        s.loading = s.loading.saturating_sub(n);
                    }
                }
                BgKind::Validate => self.validating = false,
                BgKind::Export => self.exporting = false,
                BgKind::Fill => {}
            }
            let m = self.i18n.ta("toast-task-failed", &[("e", e.into())]);
            self.toast(ToastKind::Error, m, None);
        }
        for ev in done {
            match ev {
                Bg::Filled(p) => self.filled(*p),
                Bg::Imported(files, categories) => {
                    let n = files.len();
                    let ask = self.settings.import.dedupe_library == AutoMode::Ask;
                    let auto = if let Some(s) = &mut self.import {
                        s.categories = categories;
                        s.loading = s.loading.saturating_sub(n);
                        s.files.extend(files);
                        s.loading == 0
                            && s.only_when_needed
                            && s.dest == crate::importer::Dest::Job
                            && !(ask
                                && s.files
                                    .iter()
                                    .any(|f| f.matches.iter().any(Option::is_some)))
                            && !s.files.iter().any(ImportFile::needs_attention)
                    } else {
                        false
                    };
                    if auto {
                        self.confirm_import();
                    }
                }
                Bg::Validated(generation, reports) => {
                    self.validating = false;
                    if let Some(r) = &mut self.result
                        && r.generation == generation
                    {
                        let errors: usize = reports.iter().map(|x| x.errors.len()).sum();
                        r.reports = Some(reports);
                        if errors > 0 {
                            let m = self.i18n.ta("toast-invalid", &[("n", errors.into())]);
                            self.toast(ToastKind::Error, m, None);
                        }
                    } else if self.run.is_none()
                        && self.result.as_ref().is_some_and(|r| r.reports.is_none())
                    {
                        self.start_validation();
                    }
                }
                Bg::Exported(res, folder) => {
                    self.exporting = false;
                    match res {
                        Ok(files) => {
                            let n = files
                                .iter()
                                .filter(|f| f.extension().is_some_and(|e| e == "dxf"))
                                .count();
                            let m = self.i18n.ta(
                                "toast-exported",
                                &[
                                    ("n", n.into()),
                                    ("folder", folder.display().to_string().into()),
                                ],
                            );
                            self.toast(ToastKind::Success, m, Some(folder.clone()));
                            self.modal = None;
                            if self.settings.export.open_folder_after {
                                open_folder(&folder);
                            }
                        }
                        Err(e) => {
                            let m = self.i18n.ta("toast-export-failed", &[("e", e.into())]);
                            self.toast(ToastKind::Error, m, None);
                        }
                    }
                }
            }
        }
    }

    pub fn export_folder(&self) -> PathBuf {
        if let Some(b) = self.bufs.get(&Field::ExportFolder) {
            return PathBuf::from(b);
        }
        if !self.settings.export.folder.is_empty() {
            return PathBuf::from(&self.settings.export.folder);
        }
        self.job_dir
            .clone()
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
            .join("nest-output")
    }

    fn do_export(&mut self) {
        let Some(r) = &self.result else {
            return;
        };
        let Some(reports) = r.reports.clone() else {
            return;
        };
        let folder = self.export_folder();
        let mut o = ExportOptions::from_settings(&self.settings, folder.clone());
        if let Some(p) = self.bufs.get(&Field::ExportPattern) {
            o.pattern = p.clone();
        }
        if let Some(answer) = self.comfort.overwrite_answer.take() {
            o.overwrite = answer;
        }
        let block = self.settings.export.block_on_error && !self.export_override;
        let ctx = r.ctx.clone();
        let sol = r.solution.clone();
        let mut job = ctx.job.clone();
        job.name = self.doc.job.name.clone();
        job.customer = self.doc.job.customer.clone();
        if o.overwrite == Overwrite::Ask {
            let found = nest_core::project::existing_targets(&job, &ctx.plan, &sol, &o);
            if !found.is_empty() {
                self.comfort.overwrite_ask = Some(found.len());
                return;
            }
        }
        self.comfort.overwrite_ask = None;
        self.exporting = true;
        self.settings.export.folder = folder.display().to_string();
        self.save_settings();
        self.spawn_bg("task-export", BgKind::Export, move |_| {
            let res = nest_core::project::export(&job, &ctx.plan, &sol, &reports, block, &o)
                .map_err(|e| e.to_string());
            Ok(Bg::Exported(res, folder))
        });
    }

    // ---------- update ----------

    pub fn update(&mut self, m: Message) -> Task<Message> {
        let task = self.handle(m);
        self.load_part_info();
        task
    }

    fn handle(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::PickFiles => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .add_filter("DXF", &["dxf", "DXF"])
                        .pick_files(),
                    |r| {
                        Message::Picked(
                            r.unwrap_or_default()
                                .into_iter()
                                .map(|h| h.path().to_path_buf())
                                .collect(),
                        )
                    },
                );
            }
            Message::PickFolder => {
                return Task::perform(rfd::AsyncFileDialog::new().pick_folder(), |r| {
                    Message::Picked(r.map(|h| h.path().to_path_buf()).into_iter().collect())
                });
            }
            Message::Picked(paths) => {
                if !paths.is_empty() {
                    self.start_import(paths);
                }
            }
            Message::Dropped(p) => {
                self.drop_hover = false;
                self.start_import(vec![p]);
            }
            Message::DropHover(on) => self.drop_hover = on,
            Message::OpenRecent(p) => self.start_import(vec![PathBuf::from(p)]),
            Message::Import(im) => match im {
                ImportMsg::Confirm => self.confirm_import(),
                ImportMsg::Cancel => self.cancel_import(),
                other => {
                    if let Some(s) = &mut self.import {
                        s.update(other);
                    }
                }
            },
            Message::SelectItem(u) => match u {
                Some(u) => self.click_item(u),
                None => {
                    self.selected = None;
                    self.clear_multi();
                }
            },
            Message::Batch(m) => self.update_batch(m),
            Message::Paste(m) => return self.update_paste(m),
            Message::Modifiers(m) => self.mods = m,
            Message::QtyStep(uid, d) => {
                let field = Field::ItemQty(uid);
                if let Some(it) = self.doc.job.items.iter().find(|i| i.uid == uid) {
                    let q = (i64::from(it.qty) + d).clamp(1, 1_000_000) as u32;
                    if let Some(c) = self.item_cmd(uid, ItemEdit::Qty(q)) {
                        self.exec_typed(&field, c);
                    }
                }
                self.bufs.remove(&field);
            }
            Message::RemoveItem(uid) => {
                if self.selected == Some(uid) {
                    self.selected = None;
                }
                self.exec(Command::RemoveItems {
                    uids: vec![uid],
                    old_items: Vec::new(),
                    old_solution: None,
                });
            }
            Message::DuplicateItem(uid) => {
                if let Some(pos) = self.doc.job.items.iter().position(|i| i.uid == uid) {
                    let mut c = self.doc.job.items[pos].clone();
                    c.uid = self.doc.job.next_uid();
                    c.name = format!("{} (2)", c.name);
                    self.exec(Command::Batch {
                        commands: vec![
                            Command::AddItems {
                                items: vec![c.clone()],
                            },
                            Command::MoveItem {
                                uid: c.uid,
                                to: pos + 1,
                                old: None,
                            },
                        ],
                    });
                }
            }
            Message::SkipItem(uid, skip) => self.edit_item(uid, ItemEdit::Skip(skip)),
            Message::ItemRotation(uid, r) => self.edit_item(uid, ItemEdit::Rotation(r)),
            Message::ItemMaterial(uid, mat) => self.edit_item(uid, ItemEdit::Material(mat)),
            Message::ItemGrain(uid, g) => self.edit_item(uid, ItemEdit::Grain(g)),
            Message::ClearJob => {
                self.job_dir = None;
                self.lib.forget_open_nest();
                let uids: Vec<u64> = self.doc.job.items.iter().map(|i| i.uid).collect();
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
                    ],
                });
            }
            Message::Edit(field, s) => self.edit(field, s),
            Message::Material(label) => self.edit_job(|j| j.material = label),
            Message::Sheet(sz) => {
                self.bufs.remove(&Field::SheetLen);
                self.bufs.remove(&Field::SheetWid);
                self.edit_job(|j| j.sheet = sz);
            }
            Message::Rotation(r) => self.edit_job(|j| j.rotation = r),
            Message::Quality(q) => self.edit_job(|j| j.quality = q),
            Message::Objective(o) => self.edit_job(|j| j.objective = o),
            Message::JobBool(f, v) => self.edit_job(|j| *f(j) = v),
            Message::ResetSpacing => {
                self.bufs.remove(&Field::Spacing);
                self.edit_job(|j| j.spacing = None);
            }
            Message::ResetEdge => {
                self.bufs.remove(&Field::Edge);
                self.edit_job(|j| j.edge = None);
            }
            Message::Nest => self.start_nest(false),
            Message::Improve => self.start_nest(true),
            Message::Stop => {
                if let Some(r) = &self.run {
                    r.cancel.cancel();
                }
            }
            Message::Tick => {
                self.poll_run();
                self.poll_bg();
                self.poll_library();
                self.poll_filler();
                let now = Instant::now();
                self.toasts.retain(|t| t.until.is_none_or(|u| u > now));
            }
            Message::ApplyFix(fix) => self.apply_fix(fix),
            Message::Library(m) => return self.library_update(m),
            Message::Autosave(m) => return self.autosave_update(m),
            Message::Save => self.save_nest(false),
            Message::QuickMove(i) => {
                if let Some(q) = &mut self.lib.quick {
                    q.selected = i.min(q.rows.rows.len().saturating_sub(1));
                }
            }
            Message::Canvas(cm) => match cm {
                CanvasMsg::Pan(dx, dy) => self.camera.pan(dx, dy),
                CanvasMsg::Zoom(f, p) => {
                    self.camera
                        .zoom_at(f, p, self.canvas_size.width, self.canvas_size.height);
                }
                CanvasMsg::Resized(sz) => {
                    let first = self.canvas_size != sz;
                    self.canvas_size = sz;
                    if first {
                        self.fit_all();
                    }
                }
                CanvasMsg::Hover(part) => self.hover_part = part,
                CanvasMsg::Click(hit) => {
                    let uid = hit
                        .and_then(|i| self.scene.parts.get(i).map(|p| p.item))
                        .and_then(|item| self.canvas_uid(item));
                    self.selected = uid;
                }
                m @ (CanvasMsg::Press { .. }
                | CanvasMsg::DragTo { .. }
                | CanvasMsg::DragEnd { .. }
                | CanvasMsg::BoxSelect { .. }
                | CanvasMsg::Rotated { .. }
                | CanvasMsg::Measure { .. }) => self.on_edit_canvas(m),
            },
            Message::Editing(m) => self.on_edit(m),
            Message::CanvasMode(mode) => {
                self.canvas_mode = mode;
                self.fit_pending = true;
                self.rebuild_scene();
            }
            Message::FitAll => self.fit_all(),
            Message::ShowSheet(i) => {
                if let Some(sh) = self.scene.sheets.get(i) {
                    self.camera = Camera::fit(
                        sh.rect().grow(sh.size.1 * 0.05),
                        self.canvas_size.width,
                        self.canvas_size.height,
                    );
                }
            }
            Message::StepSheet(d) => {
                let n = self.scene.sheets.len();
                if n > 0 {
                    let cur = self.scene.sheet_at(self.camera.center).unwrap_or(0) as i64;
                    let next = (cur + i64::from(d)).rem_euclid(n as i64) as usize;
                    return self.update(Message::ShowSheet(next));
                }
            }
            Message::ZoomBy(f) => {
                let c =
                    iced::Point::new(self.canvas_size.width / 2.0, self.canvas_size.height / 2.0);
                self.camera
                    .zoom_at(f, c, self.canvas_size.width, self.canvas_size.height);
            }
            Message::ShowProblem(sheet, k) => {
                // zoom to a validation problem
                if let Some(r) = &self.result
                    && let Some(reports) = &r.reports
                {
                    let mut flat = 0usize;
                    let mut target = None;
                    for (gi, rep) in reports.iter().enumerate() {
                        let n_sheets = r.solution.groups.get(gi).map_or(0, |g| g.sheets.len());
                        if let Some(v) = rep.errors.get(k).filter(|v| flat + v.sheet == sheet) {
                            target = v.location.map(|p| (flat + v.sheet, p));
                        }
                        flat += n_sheets;
                    }
                    if let Some((si, p)) = target
                        && let Some(sh) = self.scene.sheets.get(si)
                    {
                        self.camera.center =
                            nest_geom::P2::new(sh.origin.x + p.x, sh.origin.y + p.y);
                        self.camera.zoom =
                            (self.canvas_size.width as f64 / 200.0).max(self.camera.zoom);
                    }
                }
            }
            Message::Open(m) => {
                if m == Modal::Export {
                    self.export_override = false;
                    self.bufs.remove(&Field::ExportFolder);
                    self.bufs.remove(&Field::ExportPattern);
                    self.comfort.overwrite_ask = None;
                }
                self.modal = Some(m);
            }
            Message::CloseModal => {
                self.shortcut_capture = None;
                self.filler.dialog = None;
                self.modal = None;
                self.paste = None;
            }
            Message::BrowseExportFolder => {
                return Task::perform(rfd::AsyncFileDialog::new().pick_folder(), |r| {
                    Message::ExportFolderPicked(r.map(|h| h.path().to_path_buf()))
                });
            }
            Message::ExportFolderPicked(p) => {
                if let Some(p) = p {
                    self.bufs
                        .insert(Field::ExportFolder, p.display().to_string());
                }
            }
            Message::ExportOverride(on) => self.export_override = on,
            Message::DoExport => self.do_export(),
            Message::OpenFolder(p) => open_folder(&p),
            Message::DismissToast(id) => self.toasts.retain(|t| t.id != id),
            Message::SetBool(f, v) => {
                *f(&mut self.settings) = v;
                self.settings_changed();
            }
            Message::SetAuto(f, v) => {
                *f(&mut self.settings) = v;
                self.settings_changed();
            }
            Message::SetUiMode(m) => {
                self.settings.general.ui_mode = m;
                self.settings_changed();
            }
            Message::SetLang(l) => {
                self.settings.general.language = l;
                self.i18n.lang = l;
                self.settings_changed();
            }
            Message::SetTheme(th) => {
                self.settings.general.theme = th;
                self.tokens = tokens_for(&self.settings);
                self.settings_changed();
            }
            Message::SetDefaultRotation(r) => {
                self.settings.nest.rotation = r;
                self.settings_changed();
            }
            Message::SetDefaultQuality(q) => {
                self.settings.nest.quality = q;
                self.settings_changed();
            }
            Message::SetDefaultObjective(o) => {
                self.settings.nest.objective = o;
                self.settings_changed();
            }
            Message::SetDxfVersion(v) => {
                self.settings.export.dxf_version = v;
                self.settings_changed();
            }
            Message::SetContours(v) => {
                self.settings.export.contours = v;
                self.settings_changed();
            }
            Message::SetColorBy(v) => {
                self.settings.view.color_by = v;
                self.settings_changed();
            }
            Message::SetDefaultMaterial(l) => {
                self.settings.default_material = l;
                self.settings_changed();
            }
            Message::SetDefaultSheet(s) => {
                self.settings.default_sheet = s;
                self.settings_changed();
            }
            Message::AddMaterial => {
                let mut m = Material::default();
                let mut k = 1;
                while self
                    .settings
                    .materials
                    .iter()
                    .any(|x| x.label() == m.label())
                {
                    k += 1;
                    m.thickness_mm = f64::from(k);
                }
                self.settings.materials.push(m);
                self.bufs.retain(|f, _| {
                    !matches!(
                        f,
                        Field::MatName(_)
                            | Field::MatThk(_)
                            | Field::MatDensity(_)
                            | Field::MatSpacing(_)
                            | Field::MatEdge(_)
                    )
                });
                self.settings_changed();
            }
            Message::RemoveMaterial(i) => {
                if self.settings.materials.len() > 1 && i < self.settings.materials.len() {
                    self.settings.materials.remove(i);
                    self.bufs.retain(|f, _| {
                        !matches!(
                            f,
                            Field::MatName(_)
                                | Field::MatThk(_)
                                | Field::MatDensity(_)
                                | Field::MatSpacing(_)
                                | Field::MatEdge(_)
                        )
                    });
                    self.settings.sanitize();
                    self.settings_changed();
                }
            }
            Message::AddSheetSize => {
                self.settings.sheet_sizes.push(SheetSize {
                    length_mm: 3000.0,
                    width_mm: 1500.0,
                });
                self.settings_changed();
            }
            Message::RemoveSheetSize(i) => {
                if self.settings.sheet_sizes.len() > 1 && i < self.settings.sheet_sizes.len() {
                    self.settings.sheet_sizes.remove(i);
                    self.bufs
                        .retain(|f, _| !matches!(f, Field::SizeLen(_) | Field::SizeWid(_)));
                    self.settings_changed();
                }
            }
            Message::PinQuick(k, on) => {
                self.settings.quick_bar.retain(|x| *x != k);
                if on {
                    self.settings.quick_bar.push(k);
                }
                self.settings_changed();
            }
            Message::ResetPage(tab) => {
                let d = AppSettings::default();
                let s = &mut self.settings;
                match tab {
                    Tab::General => s.general = d.general,
                    Tab::Nesting => s.nest = d.nest,
                    Tab::Import => s.import = d.import,
                    Tab::Export => s.export = d.export,
                    Tab::View => s.view = d.view,
                    Tab::Features => s.features = d.features,
                    Tab::Materials => {
                        s.materials = d.materials;
                        s.default_material = d.default_material;
                    }
                    Tab::Sheets => {
                        s.sheet_sizes = d.sheet_sizes;
                        s.default_sheet = d.default_sheet;
                    }
                    Tab::QuickBar => s.quick_bar = d.quick_bar,
                    Tab::Shortcuts => s.shortcuts = d.shortcuts,
                    Tab::Machine => {
                        self.comfort.machine.update(crate::machine::Msg::Reset, s);
                    }
                    Tab::Presets => {}
                }
                self.bufs.clear();
                self.i18n.lang = self.settings.general.language;
                self.tokens = tokens_for(&self.settings);
                self.settings_changed();
            }
            Message::ResetAll => {
                let recent = std::mem::take(&mut self.settings.recent);
                // saved presets are the user's work, not settings to reset (R2)
                let presets = std::mem::take(&mut self.settings.presets);
                self.settings = AppSettings::default();
                self.settings.recent = recent;
                self.settings.presets = presets;
                self.comfort.machine.clear();
                self.bufs.clear();
                self.i18n.lang = self.settings.general.language;
                self.tokens = tokens_for(&self.settings);
                self.settings_changed();
            }
            Message::Comfort(m) => return self.comfort_update(m),
            Message::ToggleMode => {
                self.settings.general.ui_mode = match self.settings.general.ui_mode {
                    UiMode::Simple => UiMode::Advanced,
                    UiMode::Advanced => UiMode::Simple,
                };
                self.settings_changed();
            }
            Message::ToggleLang => {
                let l = match self.settings.general.language {
                    Language::En => Language::Ar,
                    Language::Ar => Language::En,
                };
                return self.update(Message::SetLang(l));
            }
            Message::ToggleTheme => {
                let th = if self.tokens.dark {
                    ThemeChoice::Light
                } else {
                    ThemeChoice::Dark
                };
                return self.update(Message::SetTheme(th));
            }
            Message::ResizeStart(grip) => self.resizing = Some(grip),
            Message::ResizeMove(at) => {
                let (width, height) = self.settings.layout.window;
                let l = &mut self.settings.layout;
                match self.resizing {
                    Some(Grip::Parts) => l.parts_width = panel_width(at.x, width),
                    Some(Grip::Properties) => {
                        l.properties_width = panel_width(width - at.x, width);
                    }
                    Some(Grip::Table) => {
                        l.table_height = table_height(height - STATUS_H - at.y, height);
                    }
                    None => {}
                }
            }
            Message::ResizeEnd => {
                if self.resizing.take().is_some() {
                    self.save_settings();
                }
            }
            Message::TogglePanel(left) => {
                let l = &mut self.settings.layout;
                if left {
                    l.parts_panel = !l.parts_panel;
                } else {
                    l.properties_panel = !l.properties_panel;
                }
                self.save_settings();
            }
            Message::Menu(m) => self.update_menu(m),
            Message::MenuPick(m) => {
                self.menu = None;
                self.table.close_popups();
                return self.update(*m);
            }
            Message::Table(m) => self.update_table(m),
            Message::Undo => {
                if self.history.undo(&mut self.doc).is_ok() {
                    self.edit.state.clear();
                    self.bufs.clear();
                    self.last_edit = None;
                    self.after_change();
                }
            }
            Message::Redo => {
                if self.history.redo(&mut self.doc).is_ok() {
                    self.edit.state.clear();
                    self.bufs.clear();
                    self.last_edit = None;
                    self.after_change();
                }
            }
            Message::Filler(m) => return self.filler_update(m),
            Message::Key(k) => return self.on_key(k),
            Message::SideTab(t) => self.side_tab = t,
            Message::Shortcut(m) => match m {
                ShortcutMsg::Capture(a) => self.shortcut_capture = Some(a),
                ShortcutMsg::Reset(a) => {
                    shortcuts::reset(&mut self.settings.shortcuts, a);
                    self.shortcut_capture = None;
                    self.save_settings();
                }
                ShortcutMsg::ResetAll => {
                    self.settings.shortcuts.clear();
                    self.shortcut_capture = None;
                    self.save_settings();
                }
            },
            Message::WindowResized(sz) => {
                self.window = sz;
                self.settings.layout.window = (sz.width, sz.height);
            }
        }
        Task::none()
    }

    /// Keeps the default material and the job pointing at a material that was renamed.
    fn material_renamed(&mut self, old: &str, new: &str) {
        if self.settings.default_material == old {
            self.settings.default_material = new.to_string();
        }
        if self.doc.job.material == old {
            self.doc.job.material = new.to_string();
        }
        for it in &mut self.doc.job.items {
            if it.material.as_deref() == Some(old) {
                it.material = Some(new.to_string());
            }
        }
    }

    /// Replaces every setting (settings import).
    pub(crate) fn apply_settings(&mut self, s: AppSettings) {
        self.settings = s;
        self.bufs.clear();
        self.i18n.lang = self.settings.general.language;
        self.tokens = tokens_for(&self.settings);
        self.settings_changed();
    }

    /// Records a layout that did not come from a run here (a saved nest) and shows it.
    pub(crate) fn show_layout(&mut self, ctx: Arc<RunCtx>, solution: Solution) {
        self.next_run += 1;
        self.runs.insert(self.next_run, (ctx, 0.0, 0));
        self.result = None;
        self.canvas_mode = CanvasMode::Sheets;
        self.fit_pending = true;
        self.exec(Command::ApplyResult {
            solution: Some(Box::new(solution)),
            run: self.next_run,
            old: None,
        });
    }

    pub(crate) fn settings_changed(&mut self) {
        self.i18n.units = self.settings.general.units;
        self.autosave_settings_changed();
        self.save_settings();
        if self.canvas_mode == CanvasMode::Parts {
            self.rebuild_scene();
        }
        self.scene_gen += 1;
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    fn apply_fix(&mut self, fix: Fix) {
        match fix {
            Fix::LargerSheet => {
                let cur = self.doc.job.sheet.length_mm * self.doc.job.sheet.width_mm;
                if let Some(s) = self
                    .settings
                    .sheet_sizes
                    .iter()
                    .filter(|s| s.length_mm * s.width_mm > cur)
                    .min_by(|a, b| {
                        (a.length_mm * a.width_mm).total_cmp(&(b.length_mm * b.width_mm))
                    })
                    .copied()
                {
                    self.edit_job(|j| j.sheet = s);
                }
            }
            Fix::AllowRotation(uid) => {
                self.edit_item(uid, ItemEdit::Rotation(Some(Rotation::Step1)));
            }
            Fix::RemoveSheetLimit => self.edit_job(|j| j.sheet_qty = None),
            Fix::Deeper => self.edit_job(|j| j.quality = Quality::Deep),
        }
        self.start_nest(false);
    }

    fn edit(&mut self, field: Field, s: String) {
        let num = |s: &str| {
            s.trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        // lengths are typed in the display unit and stored in mm
        let units = self.settings.general.units;
        let length = matches!(
            field,
            Field::SheetLen
                | Field::SheetWid
                | Field::Spacing
                | Field::Edge
                | Field::MatSpacing(_)
                | Field::MatEdge(_)
                | Field::SizeLen(_)
                | Field::SizeWid(_)
                | Field::JoinTol
                | Field::GapClose
                | Field::CurveTol
                | Field::MatchTol
        );
        let v = num(&s).map(|x| if length { units.to_mm(x) } else { x });
        self.bufs.insert(field.clone(), s.clone());
        let mut settings_change = false;
        let mut cmd: Option<Command> = None;
        match &field {
            Field::ItemQty(uid) => {
                if let Some(q) = v.filter(|q| *q >= 1.0 && *q <= 1e6) {
                    cmd = self.item_cmd(*uid, ItemEdit::Qty(q as u32));
                }
            }
            Field::ItemPriority(uid) => {
                if let Some(p) = v.filter(|p| p.abs() <= 1000.0) {
                    cmd = self.item_cmd(*uid, ItemEdit::Priority(p as i32));
                }
            }
            Field::ItemName(uid) => {
                let name = s.trim();
                if !name.is_empty() {
                    cmd = self.item_cmd(*uid, ItemEdit::Name(name.to_string()));
                }
            }
            Field::SheetLen | Field::SheetWid => {
                if let Some(x) = v.filter(|x| *x >= 10.0 && *x <= 100_000.0) {
                    let length = field == Field::SheetLen;
                    cmd = self.job_cmd(|j| {
                        if length {
                            j.sheet.length_mm = x;
                        } else {
                            j.sheet.width_mm = x;
                        }
                    });
                }
            }
            Field::SheetQty => {
                let q = v.filter(|q| *q >= 1.0).map(|q| q.min(1e6) as u32);
                cmd = self.job_cmd(|j| j.sheet_qty = q);
            }
            Field::CustomDeg => {
                if let Some(d) = v.filter(|d| *d >= 0.001 && *d <= 360.0) {
                    cmd = self.job_cmd(|j| j.rotation_custom_deg = d);
                }
            }
            Field::Spacing => {
                if let Some(d) = v.filter(|d| *d >= 0.0 && *d <= 1000.0) {
                    cmd = self.job_cmd(|j| j.spacing = Some(d));
                }
            }
            Field::Edge => {
                if let Some(d) = v.filter(|d| *d >= 0.0 && *d <= 1000.0) {
                    cmd = self.job_cmd(|j| j.edge = Some(d));
                }
            }
            Field::TimeLimit => {
                let t = v
                    .filter(|t| *t >= 0.0)
                    .map_or(0, |t| t.min(86_400.0) as u32);
                cmd = self.job_cmd(|j| j.time_limit_s = t);
            }
            Field::Seed => {
                let seed = s.trim().parse::<u64>().ok();
                cmd = self.job_cmd(|j| j.seed = seed);
            }
            Field::PairMin => {
                if let Some(q) = v.filter(|q| *q >= 2.0 && *q <= 1e6) {
                    cmd = self.job_cmd(|j| j.pair_min_qty = q as u32);
                }
            }
            Field::Threads => {
                if let Some(n) = v.filter(|n| *n >= 0.0 && *n <= 256.0) {
                    self.settings.nest.threads = n as u32;
                    settings_change = true;
                }
            }
            Field::JobName => cmd = self.job_cmd(|j| j.name = s.clone()),
            Field::Customer => cmd = self.job_cmd(|j| j.customer = s.clone()),
            Field::Filter | Field::BatchQty | Field::BatchPriority => {}
            Field::MatName(i) => {
                if !s.trim().is_empty()
                    && let Some(m) = self.settings.materials.get_mut(*i)
                {
                    let old = m.label();
                    m.name = s.trim().to_string();
                    let new = m.label();
                    self.material_renamed(&old, &new);
                    settings_change = true;
                }
            }
            Field::MatThk(i) => {
                if let (Some(x), Some(m)) = (
                    v.filter(|x| *x > 0.0 && *x <= 500.0),
                    self.settings.materials.get_mut(*i),
                ) {
                    let old = m.label();
                    m.thickness_mm = x;
                    let new = m.label();
                    self.material_renamed(&old, &new);
                    settings_change = true;
                }
            }
            Field::MatDensity(i) => {
                if let (Some(x), Some(m)) =
                    (v.filter(|x| *x > 0.0), self.settings.materials.get_mut(*i))
                {
                    m.density_kg_m3 = x;
                    settings_change = true;
                }
            }
            Field::MatSpacing(i) => {
                if let Some(m) = self.settings.materials.get_mut(*i) {
                    m.spacing_mm = v.filter(|x| *x >= 0.0);
                    settings_change = true;
                }
            }
            Field::MatEdge(i) => {
                if let (Some(x), Some(m)) =
                    (v.filter(|x| *x >= 0.0), self.settings.materials.get_mut(*i))
                {
                    m.edge_mm = x;
                    settings_change = true;
                }
            }
            Field::SizeLen(i) | Field::SizeWid(i) => {
                if let (Some(x), Some(sz)) = (
                    v.filter(|x| *x >= 10.0 && *x <= 100_000.0),
                    self.settings.sheet_sizes.get_mut(*i),
                ) {
                    if matches!(field, Field::SizeLen(_)) {
                        sz.length_mm = x;
                    } else {
                        sz.width_mm = x;
                    }
                    settings_change = true;
                }
            }
            Field::JoinTol => {
                if let Some(x) = v.filter(|x| *x > 0.0 && *x <= 1.0) {
                    self.settings.import.join_tolerance_mm = x;
                    settings_change = true;
                }
            }
            Field::GapClose => {
                if let Some(x) = v.filter(|x| *x >= 0.0 && *x <= 10.0) {
                    self.settings.import.gap_close_max_mm = x;
                    settings_change = true;
                }
            }
            Field::CurveTol => {
                if let Some(x) = v.filter(|x| *x >= 0.001 && *x <= 1.0) {
                    self.settings.import.curve_tolerance_mm = x;
                    settings_change = true;
                }
            }
            Field::MatchTol => {
                if let Some(x) = v.filter(|x| *x >= 0.0 && *x <= 10.0) {
                    self.settings.import.match_tolerance_mm = x;
                    settings_change = true;
                }
            }
            Field::QtyPattern => {
                if nest_dxf::import::valid_quantity_pattern(&s) {
                    self.settings.import.qty_pattern = s.clone();
                    settings_change = true;
                }
            }
            Field::RulePattern(i) => {
                if let Some(r) = self.settings.import.layer_rules.get_mut(*i) {
                    r.pattern = s.clone();
                    settings_change = true;
                }
            }
            Field::CacheMb => {
                if let Some(x) = v.filter(|x| *x >= 16.0 && *x <= 16_384.0) {
                    self.settings.perf.shape_cache_mb = x as u32;
                    settings_change = true;
                }
            }
            Field::Tolerance => {
                if let Some(x) = v.filter(|x| *x >= 0.0 && *x <= 100.0) {
                    self.settings.perf.tolerance_um = x as u32;
                    settings_change = true;
                }
            }
            Field::UiScale => {
                if let Some(x) = v.filter(|x| (0.8..=2.0).contains(x)) {
                    self.settings.general.ui_scale = x;
                    settings_change = true;
                }
            }
            Field::ExportFolder => {}
            Field::ExportPattern => {
                if !s.trim().is_empty() {
                    self.settings.export.file_pattern = s.clone();
                    settings_change = true;
                }
            }
        }
        if let Some(c) = cmd {
            self.exec_typed(&field, c);
        }
        if settings_change {
            self.save_settings();
        }
    }

    fn on_key(&mut self, k: KeyPress) -> Task<Message> {
        let KeyPress {
            key,
            modified,
            physical,
            mods,
        } = k;
        if self.recover.prompt.is_some() {
            return Task::none();
        }
        if self.shortcut_capture.is_none() {
            let escape = matches!(key.as_ref(), Key::Named(Named::Escape));
            // an open menu takes Escape; any other key closes it and still does its job
            if self.menu.take().is_some() | self.table.close_popups() && escape {
                return Task::none();
            }
        }
        if let Some(a) = self.shortcut_capture {
            let k = KeyPress {
                key,
                modified,
                physical,
                mods,
            };
            self.capture_shortcut(a, &k);
            return Task::none();
        }
        if self.comfort.wizard.is_some() && self.import.is_none() {
            return match key.as_ref() {
                Key::Named(Named::Escape) => {
                    self.comfort_update(crate::comfort_ui::Msg::Wizard(crate::wizard::Msg::Skip))
                }
                _ => Task::none(),
            };
        }
        let action = shortcuts::pressed(&key, &modified, physical, mods)
            .and_then(|c| shortcuts::action(&self.settings.shortcuts, &c));
        if let Some(m) = self.library_key(&key, action) {
            return self.update(m);
        }
        // the library screen covers the job: its shortcuts must not reach the job behind it
        if self.lib.open && self.import.is_none() {
            return Task::none();
        }
        if let Some(m) = self.edit_key(&key, mods, action) {
            return self.update(m);
        }
        let plain = self.modal.is_none() && self.import.is_none();
        let msg = match key.as_ref() {
            Key::Named(Named::Escape) => {
                if self.import.is_some() {
                    Some(Message::Import(ImportMsg::Cancel))
                } else if self.modal.is_some() {
                    Some(Message::CloseModal)
                } else if self.run.is_some() {
                    Some(Message::Stop)
                } else {
                    self.selected = None;
                    self.clear_multi();
                    None
                }
            }
            _ => match action {
                Some(Action::Nest) => Some(Message::Nest),
                Some(Action::SheetNext) => Some(Message::StepSheet(1)),
                Some(Action::SheetPrev) => Some(Message::StepSheet(-1)),
                Some(Action::Delete) => self.selected.map(Message::RemoveItem),
                Some(Action::Import) => Some(Message::PickFiles),
                Some(Action::ImportFolder) => Some(Message::PickFolder),
                Some(Action::Export) => self
                    .result
                    .is_some()
                    .then_some(Message::Open(Modal::Export)),
                Some(Action::Undo) => Some(Message::Undo),
                Some(Action::Redo) => Some(Message::Redo),
                Some(Action::Paste) => (self.modal.is_none() && !self.doc.job.items.is_empty())
                    .then_some(Message::Paste(PasteMsg::Start)),
                Some(Action::Settings) => Some(Message::Open(Modal::Settings(Tab::General))),
                Some(Action::Mode) => Some(Message::ToggleMode),
                Some(Action::Fit) if plain => Some(Message::FitAll),
                Some(Action::ZoomIn) if plain => Some(Message::ZoomBy(1.25)),
                Some(Action::ZoomOut) if plain => Some(Message::ZoomBy(0.8)),
                Some(Action::Help) if plain => Some(Message::Open(Modal::Shortcuts)),
                _ => None,
            },
        };
        match msg {
            Some(m) => self.update(m),
            None => Task::none(),
        }
    }

    /// The next key becomes the shortcut of the waiting action. Escape cancels, Backspace removes.
    fn capture_shortcut(&mut self, a: Action, k: &KeyPress) {
        match k.key.as_ref() {
            Key::Named(Named::Escape) => {
                self.shortcut_capture = None;
                return;
            }
            Key::Named(Named::Backspace) => {
                self.settings
                    .shortcuts
                    .insert(shortcuts::def(a).id.to_string(), String::new());
            }
            _ => {
                let Some(c) = shortcuts::pressed(&k.key, &k.modified, k.physical, k.mods) else {
                    return; // a modifier on its own, or a key that cannot be used
                };
                if let Some(lost) = shortcuts::assign(&mut self.settings.shortcuts, a, &c) {
                    let what = self.tr(shortcuts::def(lost).label);
                    let m = self.i18n.ta(
                        "sc-moved",
                        &[
                            ("keys", format!("\u{2066}{}\u{2069}", c.text()).into()),
                            ("action", what.into()),
                        ],
                    );
                    self.toast(ToastKind::Warning, m, None);
                }
            }
        }
        self.shortcut_capture = None;
        self.save_settings();
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            iced::window::close_requests()
                .map(|_| Message::Autosave(crate::autosave::Msg::Closing)),
        ];
        if self.recover.pending() {
            subs.push(
                iced::time::every(Duration::from_secs(1))
                    .map(|_| Message::Autosave(crate::autosave::Msg::Tick)),
            );
        }
        subs.push(iced::event::listen_with(|ev, status, _| match ev {
            iced::Event::Window(iced::window::Event::FileDropped(p)) => Some(Message::Dropped(p)),
            iced::Event::Window(iced::window::Event::FileHovered(_)) => {
                Some(Message::DropHover(true))
            }
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => {
                Some(Message::DropHover(false))
            }
            iced::Event::Window(iced::window::Event::Resized(sz)) => {
                Some(Message::WindowResized(sz))
            }
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                Some(Message::Modifiers(m))
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modified_key,
                physical_key,
                modifiers,
                ..
            }) => {
                // keys typed into a text field stay there, except the global shortcuts; copying,
                // pasting and selecting all belong to the field
                let in_field = status == iced::event::Status::Captured
                    && matches!(key.to_latin(physical_key), Some('a' | 'c' | 'v' | 'x'));
                let global = (modifiers.command() && !in_field)
                    || matches!(
                        key.as_ref(),
                        Key::Named(
                            Named::Escape
                                | Named::F1
                                | Named::F2
                                | Named::F3
                                | Named::F4
                                | Named::F5
                                | Named::F6
                                | Named::F7
                                | Named::F8
                                | Named::F9
                                | Named::F10
                                | Named::F11
                                | Named::F12
                                | Named::PageDown
                                | Named::PageUp
                                | Named::ArrowUp
                                | Named::ArrowDown
                        )
                    );
                (status == iced::event::Status::Ignored || global).then_some(Message::Key(
                    KeyPress {
                        key,
                        modified: modified_key,
                        physical: physical_key,
                        mods: modifiers,
                    },
                ))
            }
            _ => None,
        }));
        if self.resizing.is_some() {
            subs.push(iced::event::listen_with(|ev, _, _| match ev {
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                    Some(Message::ResizeMove(position))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::ResizeEnd),
                _ => None,
            }));
        }
        let timed_toast = self.toasts.iter().any(|t| t.until.is_some());
        if self.run.is_some() || self.busy() || self.lib.waiting > 0 || timed_toast {
            subs.push(iced::time::every(Duration::from_millis(50)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    pub fn theme(&self) -> iced::Theme {
        theme::iced_theme(&self.tokens)
    }

    pub fn scale(&self) -> f32 {
        self.settings.general.ui_scale as f32
    }

    /// Text and fix for an unplaced reason.
    pub fn reason(&self, r: &UnplacedReason, uid: Option<u64>) -> (String, Option<(String, Fix)>) {
        let i = &self.i18n;
        match r {
            UnplacedReason::TooLargeForAnySheet => (
                i.t("reason-too-large"),
                Some((i.t("fix-larger-sheet"), Fix::LargerSheet)),
            ),
            UnplacedReason::NeedsForbiddenRotation { angle } => (
                i.ta(
                    "reason-rotation",
                    &[("angle", format!("{:.0}", f64::from(*angle) / 1000.0).into())],
                ),
                uid.map(|u| (i.t("fix-allow-rotation"), Fix::AllowRotation(u))),
            ),
            UnplacedReason::NoSheetsLeft => (
                i.t("reason-no-sheets"),
                Some((i.t("fix-no-limit"), Fix::RemoveSheetLimit)),
            ),
            UnplacedReason::SearchEnded => (
                i.t("reason-search-ended"),
                Some((i.t("fix-deeper"), Fix::Deeper)),
            ),
        }
    }
}

/// Height of the parts table for a dragged edge: room for a few rows, leaving room for the canvas.
fn table_height(wanted: f32, window: f32) -> f32 {
    wanted.clamp(160.0, (window * 0.6).max(160.0))
}

/// A side panel's width after a drag: wide enough to use, narrow enough to leave the canvas room.
fn panel_width(wanted: f32, window: f32) -> f32 {
    wanted.clamp(260.0, (window * 0.4).max(260.0))
}

pub(crate) fn tokens_for(s: &AppSettings) -> Tokens {
    match s.general.theme {
        ThemeChoice::Light => theme::LIGHT,
        ThemeChoice::Dark => theme::DARK,
        ThemeChoice::System => match dark_light_guess() {
            true => theme::DARK,
            false => theme::LIGHT,
        },
    }
}

/// No system theme lookup yet: dark, the CAD-tool convention.
fn dark_light_guess() -> bool {
    true
}

/// Opens the library database. The app also runs without it.
fn open_library() -> (Option<nest_store::actor::StoreActor>, Option<String>) {
    // tests never touch the user's library
    let Some(paths) = AppPaths::standard().filter(|_| !cfg!(test)) else {
        return (None, None);
    };
    if let Err(e) = paths.create() {
        return (None, Some(e.to_string()));
    }
    match nest_store::actor::StoreActor::start(Some(paths.library())) {
        Ok((actor, _)) => {
            // the daily backup and weekly check run on the store thread; nothing waits for them
            let _ = actor.handle().call(|s| nest_store::backup::on_start(s));
            (Some(actor), None)
        }
        Err(e) => (None, Some(e.to_string())),
    }
}

/// Shows a folder in the file manager.
pub fn open_folder(dir: &std::path::Path) {
    let cmd = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    // the file manager's exit code is not meaningful; a failure only means no window
    let _ = std::process::Command::new(cmd).arg(dir).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::project::JobItem;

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

    fn wait(app: &mut App) {
        let start = Instant::now();
        while app.run.is_some() || app.busy() {
            assert!(start.elapsed() < Duration::from_secs(120), "stuck");
            std::thread::sleep(Duration::from_millis(5));
            let _ = app.update(Message::Tick);
        }
    }

    fn placed(app: &App) -> Vec<u64> {
        app.result.as_ref().map_or_else(Vec::new, |r| {
            placed_counts(&r.solution, app.doc.job.items.len())
        })
    }

    fn valid(app: &App) -> bool {
        app.result.as_ref().and_then(NestResult::valid) == Some(true)
    }

    /// Nest, remove a part, undo, redo, clear: the layout and its check follow every step.
    #[test]
    fn the_result_follows_undo_and_redo() {
        let (mut app, _) = App::new();
        app.settings = AppSettings::default();
        app.doc.job = Job::new(&app.settings);
        app.doc.job.quality = Quality::Fast;
        app.doc.job.time_limit_s = 1;
        let items: Vec<JobItem> = [(100.0, 3), (150.0, 2), (200.0, 1)]
            .iter()
            .map(|(mm, qty)| {
                let uid = app.doc.job.next_uid();
                JobItem::new(uid, "sq", "sq.dxf", &square(*mm), *qty, 4, true).unwrap()
            })
            .collect();
        let uids: Vec<u64> = items.iter().map(|i| i.uid).collect();
        assert!(app.exec(Command::AddItems { items }));
        let _ = app.update(Message::Nest);
        wait(&mut app);
        assert_eq!(placed(&app), [3, 2, 1]);
        assert!(valid(&app) && !app.stale);

        // quantity changes mark the result as old, and undoing them clears the mark
        let _ = app.update(Message::QtyStep(uids[1], 1));
        assert!(app.stale);
        let _ = app.update(Message::Undo);
        wait(&mut app);
        assert!(!app.stale);

        // removing the first row renumbers the layout and keeps it valid
        let _ = app.update(Message::RemoveItem(uids[0]));
        wait(&mut app);
        assert_eq!(placed(&app), [2, 1]);
        assert!(valid(&app) && app.stale);

        let _ = app.update(Message::Undo);
        wait(&mut app);
        assert_eq!(placed(&app), [3, 2, 1]);
        assert!(valid(&app) && !app.stale, "back to what was nested");

        let _ = app.update(Message::Redo);
        wait(&mut app);
        assert_eq!(placed(&app), [2, 1]);

        let _ = app.update(Message::ClearJob);
        assert!(app.result.is_none() && app.doc.job.items.is_empty());
        let _ = app.update(Message::Undo);
        wait(&mut app);
        assert_eq!(placed(&app), [2, 1]);

        // undoing the nest itself removes the layout
        let _ = app.update(Message::Undo); // the removal
        let _ = app.update(Message::Undo); // the nest
        wait(&mut app);
        assert!(app.result.is_none());
        let _ = app.update(Message::Redo);
        wait(&mut app);
        assert_eq!(placed(&app), [3, 2, 1]);
        assert!(valid(&app));
    }

    /// Parts added or removed while a run is going do not shift its placements onto other rows.
    #[test]
    fn editing_the_table_during_a_run_keeps_rows_matched() {
        let (mut app, _) = App::new();
        app.settings = AppSettings::default();
        app.doc.job = Job::new(&app.settings);
        app.doc.job.time_limit_s = 1;
        let items: Vec<JobItem> = [(100.0, 3), (150.0, 2)]
            .iter()
            .map(|(mm, qty)| {
                let uid = app.doc.job.next_uid();
                JobItem::new(uid, "sq", "sq.dxf", &square(*mm), *qty, 4, true).unwrap()
            })
            .collect();
        let first = items[0].uid;
        app.exec(Command::AddItems { items });
        let _ = app.update(Message::Nest);
        let _ = app.update(Message::RemoveItem(first));
        wait(&mut app);
        assert_eq!(placed(&app), [2]);
        assert!(valid(&app) && app.stale);
    }

    /// A whole paste from the spreadsheet is one undo step.
    #[test]
    fn pasted_quantities_undo_at_once() {
        let (mut app, _) = App::new();
        app.settings = AppSettings::default();
        app.doc.job = Job::new(&app.settings);
        let items: Vec<JobItem> = ["a", "b"]
            .iter()
            .map(|name| {
                let uid = app.doc.job.next_uid();
                JobItem::new(uid, name, "f.dxf", &square(100.0), 1, 4, true).unwrap()
            })
            .collect();
        app.exec(Command::AddItems { items });
        let _ = app.update(Message::Paste(PasteMsg::Text(Some("a\t5\nb\t7".into()))));
        let qty = |app: &App| app.doc.job.items.iter().map(|i| i.qty).collect::<Vec<_>>();
        // the columns are confirmed first
        assert_eq!(qty(&app), [1, 1]);
        let _ = app.update(Message::Paste(PasteMsg::Apply));
        assert_eq!(qty(&app), [5, 7]);
        let _ = app.update(Message::Undo);
        assert_eq!(qty(&app), [1, 1]);
    }

    /// Ctrl/Shift clicks select several parts; one batch edit is one undo step.
    #[test]
    fn batch_edit_changes_every_selected_part_at_once() {
        let (mut app, _) = App::new();
        app.settings = AppSettings::default();
        app.doc.job = Job::new(&app.settings);
        let items: Vec<JobItem> = ["a", "b", "c"]
            .iter()
            .map(|name| {
                let uid = app.doc.job.next_uid();
                JobItem::new(uid, name, "f.dxf", &square(100.0), 1, 4, true).unwrap()
            })
            .collect();
        let uids: Vec<u64> = items.iter().map(|i| i.uid).collect();
        app.exec(Command::AddItems { items });
        let qty = |app: &App| app.doc.job.items.iter().map(|i| i.qty).collect::<Vec<_>>();

        let _ = app.update(Message::SelectItem(Some(uids[0])));
        let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
        let _ = app.update(Message::SelectItem(Some(uids[2])));
        assert_eq!(app.multi.len(), 3);
        let _ = app.update(Message::Modifiers(keyboard::Modifiers::COMMAND));
        let _ = app.update(Message::SelectItem(Some(uids[1])));
        assert_eq!(app.multi.len(), 2);

        let _ = app.update(Message::Edit(Field::BatchQty, "8".into()));
        let _ = app.update(Message::Batch(BatchMsg::ApplyQty));
        assert_eq!(qty(&app), [8, 1, 8]);
        let _ = app.update(Message::Undo);
        assert_eq!(qty(&app), [1, 1, 1]);

        let _ = app.update(Message::Batch(BatchMsg::Remove));
        assert_eq!(app.doc.job.items.len(), 1);
        assert!(app.multi.is_empty());
    }
}
