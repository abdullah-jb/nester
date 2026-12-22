//! App-level settings and feature flags (PLAN §4), stored as one JSON file (`settings.json`, D10).
//!
//! This is the App layer of PLAN §4.2 as a typed structure. Missing keys get their defaults, unknown keys
//! are kept and written back (§4.2 "sparse storage"). Every value can be reset to its default.

use crate::library::{Material, Quality, SheetSize, default_materials, default_sheet_sizes};
use crate::units::Units;
use serde::{Deserialize, Serialize};

/// Tri-state for automatic behaviours (PLAN §4.4, R3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoMode {
    /// Do it and report.
    Auto,
    /// Ask the user.
    #[default]
    Ask,
    /// Do not do it.
    Off,
}

impl AutoMode {
    /// All values.
    pub const ALL: [AutoMode; 3] = [AutoMode::Auto, AutoMode::Ask, AutoMode::Off];

    /// Importer mode.
    pub fn dxf(self) -> nest_dxf::Mode {
        match self {
            AutoMode::Auto => nest_dxf::Mode::Auto,
            AutoMode::Ask => nest_dxf::Mode::Ask,
            AutoMode::Off => nest_dxf::Mode::Off,
        }
    }

    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            AutoMode::Auto => "auto",
            AutoMode::Ask => "ask",
            AutoMode::Off => "off",
        }
    }
}

/// `general.ui_mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiMode {
    /// Only the essential settings.
    #[default]
    Simple,
    /// Everything.
    Advanced,
}

/// `general.theme`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Light.
    Light,
    /// Dark.
    #[default]
    Dark,
    /// Follow the system.
    System,
}

/// `general.language`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// English.
    #[default]
    En,
    /// Arabic.
    Ar,
}

/// `nest.rotation` as stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rotation {
    /// 0° only.
    None,
    /// Quarter turns.
    #[default]
    Step90,
    /// Every 10°.
    Step10,
    /// Every 5°.
    Step5,
    /// Every 1°.
    Step1,
    /// `nest.rotation_custom_deg`.
    Custom,
}

impl Rotation {
    /// All values, in menu order.
    pub const ALL: [Rotation; 6] = [
        Rotation::None,
        Rotation::Step90,
        Rotation::Step10,
        Rotation::Step5,
        Rotation::Step1,
        Rotation::Custom,
    ];

    /// Engine mode; `custom_deg` is used by `Custom`.
    pub fn mode(self, custom_deg: f64) -> nest_engine::angles::RotationMode {
        use nest_engine::angles::RotationMode as R;
        match self {
            Rotation::None => R::None,
            Rotation::Step90 => R::Step90,
            Rotation::Step10 => R::Step10,
            Rotation::Step5 => R::Step5,
            Rotation::Step1 => R::Step1,
            Rotation::Custom => {
                let d = if custom_deg.is_finite() {
                    custom_deg.clamp(0.001, 360.0)
                } else {
                    15.0
                };
                R::Custom((d * 1000.0).round() as i32)
            }
        }
    }

    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            Rotation::None => "none",
            Rotation::Step90 => "step90",
            Rotation::Step10 => "step10",
            Rotation::Step5 => "step5",
            Rotation::Step1 => "step1",
            Rotation::Custom => "custom",
        }
    }
}

/// `nest.objective` as stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectiveChoice {
    /// Fewest sheets.
    #[default]
    FewestSheets,
    /// Best remnant.
    BestRemnant,
    /// Shortest length.
    ShortestLength,
}

impl ObjectiveChoice {
    /// All values.
    pub const ALL: [ObjectiveChoice; 3] = [
        ObjectiveChoice::FewestSheets,
        ObjectiveChoice::BestRemnant,
        ObjectiveChoice::ShortestLength,
    ];

    /// Engine value.
    pub fn engine(self) -> nest_engine::model::Objective {
        use nest_engine::model::Objective as O;
        match self {
            ObjectiveChoice::FewestSheets => O::FewestSheets,
            ObjectiveChoice::BestRemnant => O::BestRemnant,
            ObjectiveChoice::ShortestLength => O::ShortestLength,
        }
    }

    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            ObjectiveChoice::FewestSheets => "fewest_sheets",
            ObjectiveChoice::BestRemnant => "best_remnant",
            ObjectiveChoice::ShortestLength => "shortest_length",
        }
    }
}

/// `library.view`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryView {
    /// Thumbnails.
    #[default]
    Grid,
    /// Table.
    List,
}

/// `library.sort`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySort {
    /// Newest first.
    #[default]
    Recent,
    /// By name.
    Name,
    /// By code.
    Code,
    /// Largest first.
    Size,
    /// Most used first.
    MostUsed,
}

impl LibrarySort {
    /// All values, in menu order.
    pub const ALL: [LibrarySort; 5] = [
        LibrarySort::Recent,
        LibrarySort::Name,
        LibrarySort::Code,
        LibrarySort::Size,
        LibrarySort::MostUsed,
    ];

    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            LibrarySort::Recent => "recent",
            LibrarySort::Name => "name",
            LibrarySort::Code => "code",
            LibrarySort::Size => "size",
            LibrarySort::MostUsed => "most_used",
        }
    }
}

/// `library.double_click`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryDoubleClick {
    /// Add the part to the job.
    #[default]
    AddToJob,
    /// Edit the part.
    OpenEditor,
}

/// `library.*` (§11.10).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibrarySettings {
    /// `library.view`.
    pub view: LibraryView,
    /// `library.sort`.
    pub sort: LibrarySort,
    /// `library.double_click`.
    pub double_click: LibraryDoubleClick,
    /// `library.default_qty`.
    pub default_qty: u32,
    /// `library.folders_as_categories`.
    pub folders_as_categories: AutoMode,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        LibrarySettings {
            view: LibraryView::Grid,
            sort: LibrarySort::Recent,
            double_click: LibraryDoubleClick::AddToJob,
            default_qty: 1,
            folders_as_categories: AutoMode::Ask,
        }
    }
}

/// `export.dxf_version`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DxfVersionChoice {
    /// AutoCAD R12.
    R12,
    /// AutoCAD 2000.
    #[default]
    R2000,
}

/// `export.contours`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContoursChoice {
    /// Closed polylines with bulges.
    #[default]
    ClosedPolylines,
    /// LINE / ARC / CIRCLE entities.
    LinesArcs,
}

/// `nest.fill_direction`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillChoice {
    /// Along the sheet length.
    #[default]
    X,
    /// Along the sheet width.
    Y,
}

/// `export.overwrite`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverwriteChoice {
    /// Ask when a file exists.
    #[default]
    Ask,
    /// Replace existing files.
    Overwrite,
    /// Keep both: add " (2)" to the new name.
    Rename,
}

/// One `import.layer_rules` entry: a name pattern (`*`, `?`) and what its layers hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerRuleSetting {
    /// Pattern.
    pub pattern: String,
    /// `cut` / `mark` / `ignore`.
    pub role: String,
}

fn default_layer_rule_settings() -> Vec<LayerRuleSetting> {
    nest_dxf::options::default_layer_rules()
        .into_iter()
        .map(|r| LayerRuleSetting {
            pattern: r.pattern,
            role: r.role.as_str().into(),
        })
        .collect()
}

/// `export.origin`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginChoice {
    /// Bottom-left.
    #[default]
    BottomLeft,
    /// Bottom-right.
    BottomRight,
    /// Top-left.
    TopLeft,
    /// Top-right.
    TopRight,
}

/// `view.color_by`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorBy {
    /// One colour per part.
    #[default]
    #[serde(alias = "order")] // order batching is v2
    Item,
    /// By the cut state of the sheet: cut or still pending.
    Status,
    /// Single colour.
    Mono,
}

/// `view.render_quality`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderQuality {
    /// Less detail when the layout is large.
    #[default]
    Auto,
    /// Full detail.
    High,
    /// For slow computers.
    Low,
}

/// `view.gpu`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuChoice {
    /// Use the graphics card when it works.
    #[default]
    Auto,
    /// Draw with the processor.
    Off,
}

/// Feature flags (PLAN §4.3). Off = absent (R1); turning a flag off never deletes data (R2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Features {
    /// `features.mirror`.
    pub mirror: bool,
    /// `features.grain`.
    pub grain: bool,
    /// `features.marking`.
    pub marking: bool,
    /// `features.png_export`.
    pub png_export: bool,
    /// `features.manifest`.
    pub manifest: bool,
    /// `features.live_stats`.
    pub live_stats: bool,
    /// `features.filler`.
    pub filler: bool,
    /// `features.revisions`: drawing history and newer-drawing notices.
    pub revisions: bool,
}

/// `filler.mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillModeChoice {
    /// Keep the useful remnant clean.
    #[default]
    DeadZones,
    /// Fit as many as possible.
    AllFreeSpace,
}

impl FillModeChoice {
    /// Engine value.
    pub fn engine(self) -> nest_engine::filler::FillMode {
        use nest_engine::filler::FillMode as M;
        match self {
            FillModeChoice::DeadZones => M::DeadZones,
            FillModeChoice::AllFreeSpace => M::AllFreeSpace,
        }
    }
}

/// `filler.distribution`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillDistribution {
    /// Finish the highest priority first.
    #[default]
    ByPriority,
    /// Take turns.
    Balanced,
}

impl FillDistribution {
    /// Engine value.
    pub fn engine(self) -> nest_engine::filler::Distribution {
        use nest_engine::filler::Distribution as D;
        match self {
            FillDistribution::ByPriority => D::ByPriority,
            FillDistribution::Balanced => D::Balanced,
        }
    }
}

/// `filler.selection`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillSelection {
    /// Every active filler part that suits the material.
    #[default]
    AllMatching,
    /// Only the parts ticked for the job.
    Chosen,
}

/// `filler.*` (App layer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FillerSettings {
    /// `filler.mode`.
    pub mode: FillModeChoice,
    /// `filler.distribution`.
    pub distribution: FillDistribution,
    /// `filler.selection`.
    pub selection: FillSelection,
    /// `filler.min_remnant_w_mm`.
    pub min_remnant_w_mm: f64,
    /// `filler.min_remnant_l_mm`.
    pub min_remnant_l_mm: f64,
    /// `filler.respect_stock`.
    pub respect_stock: bool,
    /// `filler.time_limit_s` (0 = no limit).
    pub time_limit_s: u32,
    /// `filler.after_nest`.
    pub after_nest: AutoMode,
}

impl Default for FillerSettings {
    fn default() -> Self {
        FillerSettings {
            mode: FillModeChoice::default(),
            distribution: FillDistribution::default(),
            selection: FillSelection::default(),
            min_remnant_w_mm: 200.0,
            min_remnant_l_mm: 300.0,
            respect_stock: true,
            time_limit_s: 10,
            after_nest: AutoMode::Ask,
        }
    }
}

impl Default for Features {
    fn default() -> Self {
        Features {
            mirror: false,
            grain: false,
            marking: true,
            png_export: true,
            manifest: true,
            live_stats: true,
            filler: false,
            revisions: true,
        }
    }
}

/// `general.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// Language.
    pub language: Language,
    /// Theme.
    pub theme: ThemeChoice,
    /// Simple / Advanced.
    pub ui_mode: UiMode,
    /// UI scale 0.8–2.0.
    pub ui_scale: f64,
    /// Tooltips.
    pub tooltips: bool,
    /// Display decimals.
    pub decimals: u8,
    /// `general.units` (display and typed input only; files and geometry stay in mm).
    pub units: Units,
    /// `general.reopen_last`: open the last job again on start.
    pub reopen_last: bool,
    /// `general.autosave_interval_s` (0 = no autosave).
    pub autosave_interval_s: u32,
    /// `general.restore_work`: what to do with work that was not saved when the app stopped
    /// unexpectedly: restore it (`Auto`), ask, or start without it (`Off`).
    pub restore_work: AutoMode,
}

impl Default for General {
    fn default() -> Self {
        General {
            language: Language::En,
            theme: ThemeChoice::Dark,
            ui_mode: UiMode::Simple,
            ui_scale: 1.0,
            tooltips: true,
            decimals: 2,
            units: Units::Mm,
            reopen_last: true,
            autosave_interval_s: 60,
            restore_work: AutoMode::Ask,
        }
    }
}

/// `import.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    /// `import.arranged_file`.
    pub arranged_file: AutoMode,
    /// `import.auto_fix`.
    pub auto_fix: AutoMode,
    /// `import.dedupe_in_file`.
    pub dedupe_in_file: AutoMode,
    /// `import.dedupe_library`.
    pub dedupe_library: AutoMode,
    /// `import.sheet_border`.
    pub sheet_border: AutoMode,
    /// `import.open_paths`.
    pub open_paths: AutoMode,
    /// `import.qty_from_filename`.
    pub qty_from_filename: AutoMode,
    /// `import.join_tolerance_mm`.
    pub join_tolerance_mm: f64,
    /// `import.gap_close_max_mm`.
    pub gap_close_max_mm: f64,
    /// Show the import dialog only when a file has questions or errors (a "don't ask again" choice, R4).
    pub dialog_only_when_needed: bool,
    /// `import.default_units`: for files that declare none.
    pub default_units: Units,
    /// `import.curve_tolerance_mm`.
    pub curve_tolerance_mm: f64,
    /// `import.match_tolerance_mm`.
    pub match_tolerance_mm: f64,
    /// `import.hidden_layers = include`.
    pub include_hidden_layers: bool,
    /// `import.text = mark`.
    pub text_as_mark: bool,
    /// `import.auto_orient_split`.
    pub auto_orient_split: bool,
    /// `import.qty_pattern`.
    pub qty_pattern: String,
    /// `import.layer_rules` (first match wins; other layers are cut).
    pub layer_rules: Vec<LayerRuleSetting>,
}

impl Default for ImportSettings {
    fn default() -> Self {
        ImportSettings {
            arranged_file: AutoMode::Ask,
            auto_fix: AutoMode::Auto,
            dedupe_in_file: AutoMode::Auto,
            dedupe_library: AutoMode::Ask,
            sheet_border: AutoMode::Ask,
            open_paths: AutoMode::Ask,
            qty_from_filename: AutoMode::Auto,
            join_tolerance_mm: 0.01,
            gap_close_max_mm: 0.1,
            dialog_only_when_needed: false,
            default_units: Units::Mm,
            curve_tolerance_mm: 0.01,
            match_tolerance_mm: 0.05,
            include_hidden_layers: false,
            text_as_mark: true,
            auto_orient_split: false,
            qty_pattern: nest_dxf::options::DEFAULT_QTY_PATTERN.into(),
            layer_rules: default_layer_rule_settings(),
        }
    }
}

/// `nest.*` (App layer defaults; the job copies them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NestSettings {
    /// `nest.rotation`.
    pub rotation: Rotation,
    /// `nest.rotation_custom_deg`.
    pub rotation_custom_deg: f64,
    /// `nest.smart_angles`.
    pub smart_angles: bool,
    /// `nest.mirror`.
    pub mirror: bool,
    /// `nest.quality`.
    pub quality: Quality,
    /// `nest.time_limit_s` (0 = from quality).
    pub time_limit_s: u32,
    /// `nest.threads` (0 = auto).
    pub threads: u32,
    /// `nest.objective`.
    pub objective: ObjectiveChoice,
    /// `nest.last_sheet` = compact.
    pub compact_last_sheet: bool,
    /// `nest.pair_clustering`.
    pub pair_clustering: bool,
    /// `nest.pair_min_qty`.
    pub pair_min_qty: u32,
    /// `nest.start_corner`.
    pub start_corner: OriginChoice,
    /// `nest.fill_direction`.
    pub fill_direction: FillChoice,
    /// `nest.priority_first`.
    pub priority_first: bool,
}

impl Default for NestSettings {
    fn default() -> Self {
        NestSettings {
            rotation: Rotation::Step90,
            rotation_custom_deg: 15.0,
            smart_angles: true,
            mirror: false,
            quality: Quality::Normal,
            time_limit_s: 0,
            threads: 0,
            objective: ObjectiveChoice::FewestSheets,
            compact_last_sheet: true,
            pair_clustering: true,
            pair_min_qty: 10,
            start_corner: OriginChoice::BottomLeft,
            fill_direction: FillChoice::X,
            priority_first: true,
        }
    }
}

/// `export.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    /// `export.folder` (last used; empty = next to the first imported file).
    pub folder: String,
    /// `export.file_pattern`.
    pub file_pattern: String,
    /// `export.dxf_version`.
    pub dxf_version: DxfVersionChoice,
    /// `export.contours`.
    pub contours: ContoursChoice,
    /// `export.text = keep`.
    pub text: bool,
    /// `export.sheet_border = layer`.
    pub sheet_border: bool,
    /// Write a PNG per sheet (requires `features.png_export`).
    pub png: bool,
    /// Write the manifest (requires `features.manifest`).
    pub manifest: bool,
    /// `export.open_folder_after`.
    pub open_folder_after: bool,
    /// `validate.block_export_on_error`.
    pub block_on_error: bool,
    /// `export.origin`.
    pub origin: OriginChoice,
    /// `export.rotate_output`: 0, 90, 180 or 270 degrees.
    pub rotate_output: u16,
    /// `export.parts_as_blocks`.
    pub parts_as_blocks: bool,
    /// `export.layer_cut`.
    pub layer_cut: String,
    /// `export.layer_mark`.
    pub layer_mark: String,
    /// `export.layer_sheet`.
    pub layer_sheet: String,
    /// `export.layout = combined`: all layouts side by side in one DXF.
    pub combined: bool,
    /// `export.overwrite`.
    pub overwrite: OverwriteChoice,
}

impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            folder: String::new(),
            file_pattern: "{job}_{material}_{thk}_S{n}_x{repeat}".into(),
            dxf_version: DxfVersionChoice::R2000,
            contours: ContoursChoice::ClosedPolylines,
            text: true,
            sheet_border: false,
            png: true,
            manifest: true,
            open_folder_after: true,
            block_on_error: true,
            origin: OriginChoice::BottomLeft,
            rotate_output: 0,
            parts_as_blocks: false,
            layer_cut: "CUT".into(),
            layer_mark: "MARK".into(),
            layer_sheet: "SHEET".into(),
            combined: false,
            overwrite: OverwriteChoice::Ask,
        }
    }
}

/// `edit.*` (manual editing on the sheets).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditSettings {
    /// `edit.auto_compact`.
    pub auto_compact: AutoMode,
    /// `edit.live_collision`.
    pub live_collision: bool,
    /// `edit.snap`.
    pub snap: bool,
    /// `edit.snap_distance_px`.
    pub snap_distance_px: u32,
    /// `edit.magnetic_drop`.
    pub magnetic_drop: bool,
    /// `edit.nudge_mm`.
    pub nudge_mm: f64,
    /// `edit.rotate_step_deg`.
    pub rotate_step_deg: f64,
    /// `edit.respect_rotation_rules`.
    pub respect_rotation_rules: bool,
}

impl Default for EditSettings {
    fn default() -> Self {
        EditSettings {
            auto_compact: AutoMode::Off,
            live_collision: true,
            snap: true,
            snap_distance_px: 8,
            magnetic_drop: true,
            nudge_mm: 1.0,
            rotate_step_deg: 90.0,
            respect_rotation_rules: true,
        }
    }
}

/// `view.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    /// `view.color_by`.
    pub color_by: ColorBy,
    /// `view.show_ids`.
    pub show_ids: bool,
    /// `view.show_machine_origin`.
    pub show_machine_origin: bool,
    /// Draw the edge margin inside each sheet.
    pub show_margins: bool,
    /// `view.show_spacing_halo`.
    pub show_spacing_halo: bool,
    /// `view.show_dead_zones`: colour the dead zones and the useful remnant of each sheet.
    pub show_dead_zones: bool,
    /// `view.render_quality`.
    pub render_quality: RenderQuality,
    /// `view.gpu`.
    pub gpu: GpuChoice,
}

impl Default for ViewSettings {
    fn default() -> Self {
        ViewSettings {
            color_by: ColorBy::Item,
            show_ids: true,
            show_machine_origin: true,
            show_margins: true,
            show_spacing_halo: false,
            show_dead_zones: false,
            render_quality: RenderQuality::Auto,
            gpu: GpuChoice::Auto,
        }
    }
}

/// `perf.*` and `validate.tolerance_um`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerfSettings {
    /// `perf.shape_cache_mb`.
    pub shape_cache_mb: u32,
    /// `perf.thumbnails`.
    pub thumbnails: bool,
    /// `perf.keep_core_free`.
    pub keep_core_free: bool,
    /// `validate.tolerance_um`.
    pub tolerance_um: u32,
}

impl Default for PerfSettings {
    fn default() -> Self {
        PerfSettings {
            shape_cache_mb: 256,
            thumbnails: true,
            keep_core_free: true,
            tolerance_um: 1,
        }
    }
}

/// All app settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// `general.*`.
    pub general: General,
    /// `features.*`.
    pub features: Features,
    /// `import.*`.
    pub import: ImportSettings,
    /// `nest.*`.
    pub nest: NestSettings,
    /// `export.*`.
    pub export: ExportSettings,
    /// `filler.*`.
    pub filler: FillerSettings,
    /// `view.*`.
    pub view: ViewSettings,
    /// `edit.*`.
    pub edit: EditSettings,
    /// `perf.*` and `validate.tolerance_um`.
    pub perf: PerfSettings,
    /// `library.*`.
    pub library: LibrarySettings,
    /// Materials (editable list).
    pub materials: Vec<Material>,
    /// Label of the default material.
    pub default_material: String,
    /// Sheet sizes (editable list).
    pub sheet_sizes: Vec<SheetSize>,
    /// Default sheet size.
    pub default_sheet: SheetSize,
    /// Settings pinned to the quick bar (keys), in order.
    pub quick_bar: Vec<String>,
    /// Keyboard shortcuts the user changed: action id → keys (empty = none).
    pub shortcuts: std::collections::BTreeMap<String, String>,
    /// Presets the user saved or imported (built-in ones are in the code).
    pub presets: Vec<crate::layers::Preset>,
    /// Recent files and folders (newest first).
    pub recent: Vec<String>,
    /// Column mapping to reuse when pasting from a spreadsheet ("don't ask again", R4).
    pub paste_mapping: Option<crate::paste::Mapping>,
    /// Remembered window and panel layout.
    pub layout: Layout,
    /// Keys this version does not know (kept, R2 / §4.2).
    #[serde(flatten)]
    pub unknown: serde_json::Map<String, serde_json::Value>,
}

/// Remembered layout (PLAN §11.1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    /// Parts panel visible.
    pub parts_panel: bool,
    /// Properties panel visible.
    pub properties_panel: bool,
    /// Parts panel width, px.
    pub parts_width: f32,
    /// Properties panel width, px.
    pub properties_width: f32,
    /// The wide parts table under the canvas (PLAN §11.5).
    pub parts_table: bool,
    /// Its height, px.
    pub table_height: f32,
    /// Columns of the table the user hid.
    pub table_hidden: Vec<String>,
    /// Window size.
    pub window: (f32, f32),
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            parts_panel: true,
            properties_panel: true,
            parts_width: 380.0,
            properties_width: 300.0,
            parts_table: false,
            table_height: 280.0,
            table_hidden: Vec::new(),
            window: (1440.0, 900.0),
        }
    }
}

/// Quick-bar keys that can be pinned (PLAN §4.5).
pub const QUICK_KEYS: [&str; 9] = [
    "preset",
    "material",
    "sheet",
    "rotation",
    "quality",
    "spacing",
    "edge",
    "smart_angles",
    "objective",
];

impl Default for AppSettings {
    fn default() -> Self {
        let materials = default_materials();
        let default_material = Material::default().label();
        let sheet_sizes = default_sheet_sizes();
        AppSettings {
            general: General::default(),
            features: Features::default(),
            import: ImportSettings::default(),
            nest: NestSettings::default(),
            export: ExportSettings::default(),
            filler: FillerSettings::default(),
            view: ViewSettings::default(),
            edit: EditSettings::default(),
            perf: PerfSettings::default(),
            library: LibrarySettings::default(),
            materials,
            default_material,
            sheet_sizes,
            default_sheet: SheetSize {
                length_mm: 3000.0,
                width_mm: 1500.0,
            },
            shortcuts: Default::default(),
            quick_bar: ["preset", "material", "sheet", "rotation", "quality"]
                .into_iter()
                .map(String::from)
                .collect(),
            presets: Vec::new(),
            recent: Vec::new(),
            paste_mapping: None,
            layout: Layout::default(),
            unknown: serde_json::Map::new(),
        }
    }
}

impl AppSettings {
    /// Parses settings; a broken file gives the defaults and the error (the app reports it and keeps a
    /// copy of the broken file).
    pub fn from_json(s: &str) -> Result<AppSettings, String> {
        let mut a: AppSettings = serde_json::from_str(s).map_err(|e| e.to_string())?;
        a.sanitize();
        Ok(a)
    }

    /// Pretty JSON.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    /// Clamps values that would break the app (hand-edited files).
    pub fn sanitize(&mut self) {
        let g = &mut self.general;
        if !g.ui_scale.is_finite() {
            g.ui_scale = 1.0;
        }
        g.ui_scale = g.ui_scale.clamp(0.8, 2.0);
        g.decimals = g.decimals.min(4);
        let e = &mut self.edit;
        if !(0.001..=1000.0).contains(&e.nudge_mm) {
            e.nudge_mm = 1.0;
        }
        if !(0.001..=360.0).contains(&e.rotate_step_deg) {
            e.rotate_step_deg = 90.0;
        }
        e.snap_distance_px = e.snap_distance_px.min(100);
        g.autosave_interval_s = g.autosave_interval_s.min(3600);
        let i = &mut self.import;
        for (v, lo, hi, d) in [
            (&mut i.curve_tolerance_mm, 0.001, 1.0, 0.01),
            (&mut i.match_tolerance_mm, 0.0, 10.0, 0.05),
        ] {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        }
        i.layer_rules
            .retain(|r| matches!(r.role.as_str(), "cut" | "mark" | "ignore"));
        self.perf.shape_cache_mb = self.perf.shape_cache_mb.clamp(16, 16_384);
        self.perf.tolerance_um = self.perf.tolerance_um.min(100);
        if self.materials.is_empty() {
            self.materials = default_materials();
        }
        self.materials.retain(|m| {
            m.thickness_mm.is_finite() && m.thickness_mm > 0.0 && m.edge_mm.is_finite()
        });
        if self.materials.is_empty() {
            self.materials = default_materials();
        }
        if !self
            .materials
            .iter()
            .any(|m| m.label() == self.default_material)
        {
            self.default_material = self.materials[0].label();
        }
        self.sheet_sizes.retain(|s| valid_sheet(*s));
        if self.sheet_sizes.is_empty() {
            self.sheet_sizes = default_sheet_sizes();
        }
        if !valid_sheet(self.default_sheet) {
            self.default_sheet = self.sheet_sizes[0];
        }
        let e = &mut self.export;
        e.rotate_output = e.rotate_output / 90 % 4 * 90;
        for (name, default) in [
            (&mut e.layer_cut, "CUT"),
            (&mut e.layer_mark, "MARK"),
            (&mut e.layer_sheet, "SHEET"),
        ] {
            if !valid_layer_name(name) {
                *name = default.into();
            }
        }
        for p in &mut self.presets {
            p.builtin = false;
        }
        self.quick_bar.retain(|k| QUICK_KEYS.contains(&k.as_str()));
        self.recent.truncate(10);
        self.library.default_qty = self.library.default_qty.clamp(1, 1_000_000);
        let l = &mut self.layout;
        l.parts_width = l.parts_width.clamp(240.0, 900.0);
        l.table_height = l.table_height.clamp(160.0, 900.0);
        l.properties_width = l.properties_width.clamp(220.0, 700.0);
    }

    /// The material with this label, else the default material, else the first one.
    pub fn material(&self, label: &str) -> Material {
        self.materials
            .iter()
            .find(|m| m.label() == label)
            .or_else(|| {
                self.materials
                    .iter()
                    .find(|m| m.label() == self.default_material)
            })
            .or_else(|| self.materials.first())
            .cloned()
            .unwrap_or_default()
    }

    /// Adds a path to the recent list.
    pub fn push_recent(&mut self, path: &str) {
        self.recent.retain(|r| r != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(10);
    }

    /// Importer options from the `import.*` settings and flags.
    pub fn import_options(&self) -> nest_dxf::ImportOptions {
        let i = &self.import;
        nest_dxf::ImportOptions {
            join_tolerance_mm: i.join_tolerance_mm,
            gap_close_max_mm: i.gap_close_max_mm,
            marking: self.features.marking,
            auto_fix: i.auto_fix.dxf(),
            arranged_file: i.arranged_file.dxf(),
            default_units: match i.default_units {
                Units::Mm => nest_dxf::options::Units::Mm,
                Units::Inch => nest_dxf::options::Units::Inch,
            },
            curve_tolerance_mm: i.curve_tolerance_mm,
            match_tolerance_mm: i.match_tolerance_mm,
            include_hidden_layers: i.include_hidden_layers,
            text_as_mark: i.text_as_mark,
            auto_orient_split: i.auto_orient_split,
            qty_pattern: i.qty_pattern.clone(),
            layer_rules: i
                .layer_rules
                .iter()
                .filter(|r| !r.pattern.trim().is_empty())
                .map(|r| {
                    use nest_dxf::options::Role;
                    let role = match r.role.as_str() {
                        "mark" => Role::Mark,
                        "ignore" => Role::Ignore,
                        _ => Role::Cut,
                    };
                    nest_dxf::options::LayerRule::new(r.pattern.trim(), role)
                })
                .collect(),
            dedupe_in_file: i.dedupe_in_file.dxf(),
            sheet_border: i.sheet_border.dxf(),
            open_paths: i.open_paths.dxf(),
            qty_from_filename: i.qty_from_filename.dxf(),
        }
    }
}

/// A DXF layer name that every CAD program accepts.
pub fn valid_layer_name(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 255
        && !s
            .chars()
            .any(|c| c.is_control() || "<>/\\\":;?*|=`,".contains(c))
}

fn valid_sheet(s: SheetSize) -> bool {
    s.length_mm.is_finite()
        && s.width_mm.is_finite()
        && s.length_mm > 0.0
        && s.width_mm > 0.0
        && s.length_mm <= 100_000.0
        && s.width_mm <= 100_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_get_defaults_and_unknown_keys_survive() {
        let a = AppSettings::from_json(
            r#"{"general": {"language": "ar"}, "future_key": {"x": 1}, "nest": {"rotation": "step5"}}"#,
        )
        .unwrap();
        assert_eq!(a.general.language, Language::Ar);
        assert_eq!(a.general.theme, ThemeChoice::Dark);
        assert_eq!(a.nest.rotation, Rotation::Step5);
        assert_eq!(a.nest.quality, Quality::Normal);
        assert!(!a.materials.is_empty());
        let back = a.to_json();
        assert!(back.contains("future_key"));
        let again = AppSettings::from_json(&back).unwrap();
        assert_eq!(again, a);
    }

    #[test]
    fn broken_values_are_repaired() {
        let a = AppSettings::from_json(
            r#"{"general": {"ui_scale": 9.0}, "materials": [], "sheet_sizes": [{"length_mm": -1, "width_mm": 5}], "quick_bar": ["bogus", "sheet"]}"#,
        )
        .unwrap();
        assert_eq!(a.general.ui_scale, 2.0);
        assert!(!a.materials.is_empty());
        assert!(!a.sheet_sizes.is_empty());
        assert_eq!(a.quick_bar, vec!["sheet".to_string()]);
        assert!(AppSettings::from_json("{not json").is_err());
    }

    #[test]
    fn material_lookup_falls_back() {
        let a = AppSettings::default();
        assert_eq!(a.material("Steel 3 mm").thickness_mm, 3.0);
        assert_eq!(a.material("nope").label(), a.default_material);
    }

    #[test]
    fn recent_list_is_bounded_and_unique() {
        let mut a = AppSettings::default();
        for i in 0..15 {
            a.push_recent(&format!("f{i}"));
        }
        a.push_recent("f14");
        assert_eq!(a.recent.len(), 10);
        assert_eq!(a.recent[0], "f14");
    }
}
