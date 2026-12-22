//! The layered settings system (PLAN §4.2–§4.6): one registry of every setting, sparse JSON layers,
//! resolution with provenance, feature flags, presets and prompt memory.
//!
//! ```text
//! Built-in → App → Preset → Material → Job → Item      (most specific wins)
//! ```
//!
//! * Every key is declared once in [`REGISTRY`] with its type, default, allowed layers, level and the
//!   feature flag it depends on.
//! * A layer ([`Overrides`]) stores only the keys it overrides. Unknown keys (from newer versions) are
//!   kept and written back, but never used. Invalid values (hand-edited files) are skipped during
//!   resolution, as if the layer did not set them.
//! * [`Stack::resolve`] returns the value and where it came from ([`Source`]) so the UI can show a
//!   provenance badge and a reset button.
//! * A setting whose feature flag is off resolves to its built-in default and is marked hidden; the
//!   value stored in the layers is untouched (R1, R2).
//!
//! The typed [`crate::settings::AppSettings`] is the App layer as the app edits it; [`app_layer`] turns
//! it into sparse overrides for this system.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------------------------------
// Layers
// ---------------------------------------------------------------------------------------------------

/// A settings layer, from least to most specific.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    /// Defaults in code.
    Builtin,
    /// The user's global settings (`settings.json`).
    App,
    /// A named bundle.
    Preset,
    /// A material (only `spacing.*`).
    Material,
    /// The job.
    Job,
    /// One part inside a job.
    Item,
}

impl LayerKind {
    /// Stable key (i18n: `layer-<key>`).
    pub fn key(self) -> &'static str {
        match self {
            LayerKind::Builtin => "builtin",
            LayerKind::App => "app",
            LayerKind::Preset => "preset",
            LayerKind::Material => "material",
            LayerKind::Job => "job",
            LayerKind::Item => "item",
        }
    }

    const fn bit(self) -> u8 {
        match self {
            LayerKind::Builtin => 0,
            LayerKind::App => 1,
            LayerKind::Preset => 1 << 1,
            LayerKind::Material => 1 << 2,
            LayerKind::Job => 1 << 3,
            LayerKind::Item => 1 << 4,
        }
    }
}

/// The layers a key may be set in (PLAN §4.6 "Layers" column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers(u8);

impl Layers {
    /// App only.
    pub const A: Layers = Layers(LayerKind::App.bit());
    /// App and preset.
    pub const AP: Layers = Layers(LayerKind::App.bit() | LayerKind::Preset.bit());
    /// App, preset, job.
    pub const APJ: Layers =
        Layers(LayerKind::App.bit() | LayerKind::Preset.bit() | LayerKind::Job.bit());
    /// App, preset, job, item.
    pub const APJI: Layers = Layers(
        LayerKind::App.bit()
            | LayerKind::Preset.bit()
            | LayerKind::Job.bit()
            | LayerKind::Item.bit(),
    );
    /// Material and job.
    pub const MJ: Layers = Layers(LayerKind::Material.bit() | LayerKind::Job.bit());
    /// Material only.
    pub const M: Layers = Layers(LayerKind::Material.bit());
    /// Job only.
    pub const J: Layers = Layers(LayerKind::Job.bit());
    /// Item only.
    pub const I: Layers = Layers(LayerKind::Item.bit());

    /// Whether `layer` may set the key. The built-in layer always may.
    pub fn allows(self, layer: LayerKind) -> bool {
        layer == LayerKind::Builtin || self.0 & layer.bit() != 0
    }
}

// ---------------------------------------------------------------------------------------------------
// Feature flags
// ---------------------------------------------------------------------------------------------------

/// Phase in which a feature exists. Features of later phases are not shown until they exist (§4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// Version 1.
    V1,
    /// Version 2.
    V2,
    /// Version 3.
    V3,
}

/// Feature flags (PLAN §4.3). Each flag is also a boolean App-layer setting `features.<key>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flag {
    /// Mirroring parts.
    Mirror,
    /// Grain-direction constraints.
    Grain,
    /// Marking/engraving geometry and text.
    Marking,
    /// Revision history UI.
    Revisions,
    /// PNG per sheet.
    PngExport,
    /// CSV manifest.
    Manifest,
    /// Live statistics bar.
    LiveStats,
    /// Gap filler.
    Filler,
    /// Part-in-part.
    PartInPart,
    /// Several results.
    MultipleResults,
    /// Minimum and maximum quantity.
    FlexibleQty,
    /// Sheet stock and remnants.
    Stock,
    /// Saved clusters.
    Clusters,
    /// Parametric shapes.
    ShapeGenerator,
    /// PDF operator report.
    OperatorReport,
    /// Engraved part IDs.
    PartLabels,
    /// Forbidden zones.
    ForbiddenZones,
    /// Ctrl+K palette.
    CommandPalette,
    /// Cost and quote.
    Costing,
    /// Monthly statistics.
    Statistics,
}

impl Flag {
    /// Every flag, in the order of the Features page.
    pub const ALL: [Flag; 20] = [
        Flag::Mirror,
        Flag::Grain,
        Flag::Marking,
        Flag::Revisions,
        Flag::PngExport,
        Flag::Manifest,
        Flag::LiveStats,
        Flag::Filler,
        Flag::PartInPart,
        Flag::MultipleResults,
        Flag::FlexibleQty,
        Flag::Stock,
        Flag::Clusters,
        Flag::ShapeGenerator,
        Flag::OperatorReport,
        Flag::PartLabels,
        Flag::ForbiddenZones,
        Flag::CommandPalette,
        Flag::Costing,
        Flag::Statistics,
    ];

    /// The short key (`mirror`); the setting is `features.<key>`.
    pub fn key(self) -> &'static str {
        match self {
            Flag::Mirror => "mirror",
            Flag::Grain => "grain",
            Flag::Marking => "marking",
            Flag::Revisions => "revisions",
            Flag::PngExport => "png_export",
            Flag::Manifest => "manifest",
            Flag::LiveStats => "live_stats",
            Flag::Filler => "filler",
            Flag::PartInPart => "part_in_part",
            Flag::MultipleResults => "multiple_results",
            Flag::FlexibleQty => "flexible_qty",
            Flag::Stock => "stock",
            Flag::Clusters => "clusters",
            Flag::ShapeGenerator => "shape_generator",
            Flag::OperatorReport => "operator_report",
            Flag::PartLabels => "part_labels",
            Flag::ForbiddenZones => "forbidden_zones",
            Flag::CommandPalette => "command_palette",
            Flag::Costing => "costing",
            Flag::Statistics => "statistics",
        }
    }

    /// The setting key, `features.<key>`.
    pub fn setting(self) -> String {
        format!("features.{}", self.key())
    }

    /// Default state (§4.3).
    pub const fn default_on(self) -> bool {
        matches!(
            self,
            Flag::Marking | Flag::Revisions | Flag::PngExport | Flag::Manifest | Flag::LiveStats
        )
    }

    /// Phase the feature belongs to.
    pub fn phase(self) -> Phase {
        match self {
            Flag::Mirror
            | Flag::Grain
            | Flag::Marking
            | Flag::Revisions
            | Flag::PngExport
            | Flag::Manifest
            | Flag::LiveStats => Phase::V1,
            Flag::Costing | Flag::Statistics => Phase::V3,
            _ => Phase::V2,
        }
    }

    /// Flags shown on the Features page in this build (the feature exists).
    pub fn available() -> impl Iterator<Item = Flag> {
        Flag::ALL.into_iter().filter(|f| f.phase() == Phase::V1)
    }

    /// Flag from its short key.
    pub fn from_key(k: &str) -> Option<Flag> {
        Flag::ALL.into_iter().find(|f| f.key() == k)
    }
}

// ---------------------------------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------------------------------

/// Simple or Advanced (§4.5): Simple mode shows only `Simple` settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Shown in Simple mode.
    Simple,
    /// Shown in Advanced mode only.
    Advanced,
}

/// Type of a setting value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// `true` / `false`.
    Bool,
    /// Whole number in a range.
    Int {
        /// Smallest value.
        min: i64,
        /// Largest value.
        max: i64,
    },
    /// Number in a range.
    Float {
        /// Smallest value.
        min: f64,
        /// Largest value.
        max: f64,
    },
    /// One of a fixed list of strings.
    Choice(&'static [&'static str]),
    /// `auto` / `ask` / `off` (§4.4).
    Auto,
    /// Free text.
    Text,
    /// A JSON array (e.g. layer rules).
    List,
}

impl Kind {
    /// Whether `v` is a valid value of this kind.
    pub fn accepts(self, v: &Value) -> bool {
        match self {
            Kind::Bool => v.is_boolean(),
            Kind::Int { min, max } => v.as_i64().is_some_and(|n| (min..=max).contains(&n)),
            Kind::Float { min, max } => v
                .as_f64()
                .is_some_and(|n| n.is_finite() && n >= min && n <= max),
            Kind::Choice(opts) => v.as_str().is_some_and(|s| opts.contains(&s)),
            Kind::Auto => v.as_str().is_some_and(|s| AUTO.contains(&s)),
            Kind::Text => v.is_string(),
            Kind::List => v.is_array(),
        }
    }
}

const AUTO: &[&str] = &["auto", "ask", "off"];

/// Built-in default of a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultValue {
    /// A boolean.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number.
    Float(f64),
    /// A string (choice, auto mode or text).
    Str(&'static str),
    /// A JSON literal (lists).
    Json(&'static str),
    /// Computed by the code that uses it (e.g. `spacing.part_mm = max(2, thickness)`); resolves to
    /// `null`.
    Derived,
}

impl DefaultValue {
    /// As JSON.
    pub fn value(self) -> Value {
        match self {
            DefaultValue::Bool(b) => Value::Bool(b),
            DefaultValue::Int(n) => Value::from(n),
            DefaultValue::Float(f) => Value::from(f),
            DefaultValue::Str(s) => Value::from(s),
            DefaultValue::Json(s) => serde_json::from_str(s).unwrap_or(Value::Null),
            DefaultValue::Derived => Value::Null,
        }
    }
}

/// One declared setting.
#[derive(Clone, Copy, Debug)]
pub struct SettingDef {
    /// Dotted key, e.g. `nest.rotation`.
    pub key: &'static str,
    /// Value type.
    pub kind: Kind,
    /// Built-in default.
    pub default: DefaultValue,
    /// Layers that may set it.
    pub layers: Layers,
    /// Simple or Advanced.
    pub level: Level,
    /// Feature flag it depends on (hidden and ignored when off).
    pub flag: Option<Flag>,
}

impl SettingDef {
    /// The page (category) of the setting: the part before the first dot.
    pub fn page(&self) -> &'static str {
        self.key.split('.').next().unwrap_or(self.key)
    }

    /// i18n key of the label: `setting-nest-rotation`.
    pub fn label_key(&self) -> String {
        format!("setting-{}", self.key.replace(['.', '_'], "-"))
    }

    /// i18n key of a choice value (`setting-nest-rotation-step90`; auto modes share `auto-mode-ask`).
    pub fn value_key(&self, value: &str) -> String {
        match self.kind {
            Kind::Auto => format!("auto-mode-{value}"),
            _ => format!(
                "{}-{}",
                self.label_key(),
                value.to_lowercase().replace('_', "-")
            ),
        }
    }

    /// Possible values of a choice setting.
    pub fn choices(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Choice(c) => c,
            Kind::Auto => AUTO,
            _ => &[],
        }
    }

    /// i18n key of the help text.
    pub fn help_key(&self) -> String {
        format!("{}-help", self.label_key())
    }
}

const fn def(
    key: &'static str,
    kind: Kind,
    default: DefaultValue,
    layers: Layers,
    level: Level,
) -> SettingDef {
    SettingDef {
        key,
        kind,
        default,
        layers,
        level,
        flag: None,
    }
}

const fn flagged(
    key: &'static str,
    kind: Kind,
    default: DefaultValue,
    layers: Layers,
    level: Level,
    flag: Flag,
) -> SettingDef {
    SettingDef {
        key,
        kind,
        default,
        layers,
        level,
        flag: Some(flag),
    }
}

const fn feature(f: Flag, key: &'static str) -> SettingDef {
    SettingDef {
        key,
        kind: Kind::Bool,
        default: DefaultValue::Bool(f.default_on()),
        layers: Layers::A,
        level: Level::Simple,
        flag: None,
    }
}

use DefaultValue as D;
use Kind as K;
use Layers as L;
use Level::{Advanced as ADV, Simple as S};

const ROTATION: &[&str] = &["none", "step90", "step10", "step5", "step1", "custom"];
const CORNERS: &[&str] = &["bottom_left", "bottom_right", "top_left", "top_right"];
const KM: f64 = 100_000.0;

/// Every setting of PLAN §4.3–§4.6 (v1 keys and the flags of all phases).
pub static REGISTRY: &[SettingDef] = &[
    // features.* (§4.3)
    feature(Flag::Mirror, "features.mirror"),
    feature(Flag::Grain, "features.grain"),
    feature(Flag::Marking, "features.marking"),
    feature(Flag::Revisions, "features.revisions"),
    feature(Flag::PngExport, "features.png_export"),
    feature(Flag::Manifest, "features.manifest"),
    feature(Flag::LiveStats, "features.live_stats"),
    feature(Flag::Filler, "features.filler"),
    feature(Flag::PartInPart, "features.part_in_part"),
    feature(Flag::MultipleResults, "features.multiple_results"),
    feature(Flag::FlexibleQty, "features.flexible_qty"),
    feature(Flag::Stock, "features.stock"),
    feature(Flag::Clusters, "features.clusters"),
    feature(Flag::ShapeGenerator, "features.shape_generator"),
    feature(Flag::OperatorReport, "features.operator_report"),
    feature(Flag::PartLabels, "features.part_labels"),
    feature(Flag::ForbiddenZones, "features.forbidden_zones"),
    feature(Flag::CommandPalette, "features.command_palette"),
    feature(Flag::Costing, "features.costing"),
    feature(Flag::Statistics, "features.statistics"),
    // general.*
    def(
        "general.language",
        K::Choice(&["en", "ar"]),
        D::Str("en"),
        L::A,
        S,
    ),
    def(
        "general.units",
        K::Choice(&["mm", "inch"]),
        D::Str("mm"),
        L::A,
        S,
    ),
    def(
        "general.decimals",
        K::Int { min: 0, max: 4 },
        D::Int(2),
        L::A,
        ADV,
    ),
    def(
        "general.theme",
        K::Choice(&["light", "dark", "system"]),
        D::Str("system"),
        L::A,
        S,
    ),
    def(
        "general.ui_mode",
        K::Choice(&["simple", "advanced"]),
        D::Str("simple"),
        L::A,
        S,
    ),
    def("general.reopen_last", K::Bool, D::Bool(true), L::A, ADV),
    def(
        "general.autosave_interval_s",
        K::Int { min: 0, max: 3600 },
        D::Int(60),
        L::A,
        ADV,
    ),
    def("general.restore_work", K::Auto, D::Str("ask"), L::A, ADV),
    def("general.tooltips", K::Bool, D::Bool(true), L::A, S),
    def(
        "general.ui_scale",
        K::Float { min: 0.8, max: 2.0 },
        D::Float(1.0),
        L::A,
        S,
    ),
    // import.* (§4.4 and §4.6)
    def("import.arranged_file", K::Auto, D::Str("ask"), L::AP, ADV),
    def("import.auto_fix", K::Auto, D::Str("auto"), L::AP, ADV),
    def("import.dedupe_in_file", K::Auto, D::Str("auto"), L::AP, ADV),
    def("import.dedupe_library", K::Auto, D::Str("ask"), L::AP, ADV),
    def("import.sheet_border", K::Auto, D::Str("ask"), L::AP, ADV),
    def("import.open_paths", K::Auto, D::Str("ask"), L::AP, ADV),
    def(
        "import.qty_from_filename",
        K::Auto,
        D::Str("auto"),
        L::AP,
        ADV,
    ),
    def(
        "import.default_units",
        K::Choice(&["mm", "inch"]),
        D::Str("mm"),
        L::AP,
        ADV,
    ),
    def(
        "import.join_tolerance_mm",
        K::Float { min: 0.0, max: 1.0 },
        D::Float(0.01),
        L::AP,
        ADV,
    ),
    def(
        "import.gap_close_max_mm",
        K::Float {
            min: 0.0,
            max: 10.0,
        },
        D::Float(0.1),
        L::AP,
        ADV,
    ),
    def(
        "import.curve_tolerance_mm",
        K::Float {
            min: 0.001,
            max: 1.0,
        },
        D::Float(0.01),
        L::AP,
        ADV,
    ),
    def(
        "import.match_tolerance_mm",
        K::Float {
            min: 0.0,
            max: 10.0,
        },
        D::Float(0.05),
        L::AP,
        ADV,
    ),
    def(
        "import.layer_rules",
        K::List,
        D::Json(
            r#"[["*DIM*","ignore"],["DEFPOINTS","ignore"],["*TITLE*","ignore"],["*FRAME*","ignore"],["*MARK*","mark"],["*ENGRAVE*","mark"],["*BEND*","mark"],["*ETCH*","mark"],["*","cut"]]"#,
        ),
        L::AP,
        ADV,
    ),
    def(
        "import.hidden_layers",
        K::Choice(&["ignore", "include"]),
        D::Str("ignore"),
        L::AP,
        ADV,
    ),
    flagged(
        "import.text",
        K::Choice(&["mark", "ignore"]),
        D::Str("mark"),
        L::AP,
        ADV,
        Flag::Marking,
    ),
    def(
        "import.qty_pattern",
        K::Text,
        D::Str(r"(?i)[_\- ]x?(\d+)(pcs)?$"),
        L::A,
        ADV,
    ),
    def(
        "import.auto_orient_split",
        K::Bool,
        D::Bool(false),
        L::AP,
        ADV,
    ),
    def(
        "import.store_source_file",
        K::Bool,
        D::Bool(true),
        L::A,
        ADV,
    ),
    // nest.*
    def(
        "nest.rotation",
        K::Choice(ROTATION),
        D::Str("step90"),
        L::APJI,
        S,
    ),
    def(
        "nest.rotation_custom_deg",
        K::Float {
            min: 0.001,
            max: 360.0,
        },
        D::Float(15.0),
        L::APJI,
        ADV,
    ),
    def("nest.smart_angles", K::Bool, D::Bool(true), L::APJI, ADV),
    flagged(
        "nest.mirror",
        K::Bool,
        D::Bool(false),
        L::APJI,
        ADV,
        Flag::Mirror,
    ),
    flagged(
        "nest.grain_lock",
        K::Choice(&["none", "0_180", "fixed"]),
        D::Str("none"),
        L::I,
        ADV,
        Flag::Grain,
    ),
    def(
        "nest.quality",
        K::Choice(&["fast", "normal", "deep", "until_stop"]),
        D::Str("normal"),
        L::APJ,
        S,
    ),
    def(
        "nest.time_limit_s",
        K::Int {
            min: 0,
            max: 7 * 24 * 3600,
        },
        D::Derived,
        L::APJ,
        ADV,
    ),
    def(
        "nest.threads",
        K::Int { min: 0, max: 256 },
        D::Int(0),
        L::A,
        ADV,
    ),
    def(
        "nest.objective",
        K::Choice(&["fewest_sheets", "best_remnant", "shortest_length"]),
        D::Str("fewest_sheets"),
        L::APJ,
        ADV,
    ),
    def(
        "nest.start_corner",
        K::Choice(CORNERS),
        D::Str("bottom_left"),
        L::APJ,
        ADV,
    ),
    def(
        "nest.fill_direction",
        K::Choice(&["x", "y"]),
        D::Str("x"),
        L::APJ,
        ADV,
    ),
    def(
        "nest.last_sheet",
        K::Choice(&["compact", "fill", "none"]),
        D::Str("compact"),
        L::APJ,
        ADV,
    ),
    def("nest.pair_clustering", K::Bool, D::Bool(true), L::APJ, ADV),
    def(
        "nest.pair_min_qty",
        K::Int {
            min: 2,
            max: 1_000_000,
        },
        D::Int(10),
        L::APJ,
        ADV,
    ),
    def("nest.priority_first", K::Bool, D::Bool(true), L::APJ, ADV),
    def("nest.seed", K::Text, D::Str("auto"), L::J, ADV),
    flagged(
        "nest.results_count",
        K::Int { min: 1, max: 10 },
        D::Int(3),
        L::APJ,
        ADV,
        Flag::MultipleResults,
    ),
    flagged(
        "nest.pip_min_hole_mm",
        K::Float { min: 0.0, max: KM },
        D::Float(50.0),
        L::APJ,
        ADV,
        Flag::PartInPart,
    ),
    // spacing.* (Material layer is the primary source; presets cannot set them)
    def(
        "spacing.part_mm",
        K::Float {
            min: 0.0,
            max: 1000.0,
        },
        D::Derived,
        L::MJ,
        S,
    ),
    def(
        "spacing.edge_mm",
        K::Float {
            min: 0.0,
            max: 1000.0,
        },
        D::Float(5.0),
        L::MJ,
        S,
    ),
    flagged(
        "spacing.zone_mm",
        K::Float {
            min: 0.0,
            max: 1000.0,
        },
        D::Derived,
        L::MJ,
        ADV,
        Flag::ForbiddenZones,
    ),
    def(
        "spacing.kerf_mm",
        K::Float {
            min: 0.0,
            max: 10.0,
        },
        D::Float(0.2),
        L::M,
        ADV,
    ),
    // filler.*
    flagged(
        "filler.mode",
        K::Choice(&["dead_zones", "all_free_space"]),
        D::Str("dead_zones"),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.min_remnant_w_mm",
        K::Float { min: 0.0, max: KM },
        D::Float(200.0),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.min_remnant_l_mm",
        K::Float { min: 0.0, max: KM },
        D::Float(300.0),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.respect_stock",
        K::Bool,
        D::Bool(true),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.selection",
        K::Choice(&["all_matching", "chosen"]),
        D::Str("all_matching"),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.distribution",
        K::Choice(&["by_priority", "balanced"]),
        D::Str("by_priority"),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.time_limit_s",
        K::Int { min: 0, max: 600 },
        D::Int(10),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    flagged(
        "filler.after_nest",
        K::Auto,
        D::Str("ask"),
        L::APJ,
        ADV,
        Flag::Filler,
    ),
    // edit.*
    def("edit.auto_compact", K::Auto, D::Str("off"), L::A, ADV),
    def("edit.live_collision", K::Bool, D::Bool(true), L::A, ADV),
    def("edit.snap", K::Bool, D::Bool(true), L::A, ADV),
    def(
        "edit.snap_distance_px",
        K::Int { min: 0, max: 100 },
        D::Int(8),
        L::A,
        ADV,
    ),
    def("edit.magnetic_drop", K::Bool, D::Bool(true), L::A, ADV),
    def(
        "edit.nudge_mm",
        K::Float {
            min: 0.001,
            max: 1000.0,
        },
        D::Float(1.0),
        L::A,
        ADV,
    ),
    def(
        "edit.rotate_step_deg",
        K::Float {
            min: 0.001,
            max: 360.0,
        },
        D::Float(90.0),
        L::A,
        ADV,
    ),
    def(
        "edit.respect_rotation_rules",
        K::Bool,
        D::Bool(true),
        L::A,
        ADV,
    ),
    // view.*
    def(
        "view.color_by",
        K::Choice(&["item", "order", "status", "mono"]),
        D::Str("item"),
        L::A,
        ADV,
    ),
    def("view.show_ids", K::Bool, D::Bool(true), L::A, S),
    def("view.show_spacing_halo", K::Bool, D::Bool(false), L::A, ADV),
    def(
        "view.show_machine_origin",
        K::Bool,
        D::Bool(true),
        L::A,
        ADV,
    ),
    def("view.show_dead_zones", K::Bool, D::Bool(false), L::A, ADV),
    def(
        "view.render_quality",
        K::Choice(&["auto", "high", "low"]),
        D::Str("auto"),
        L::A,
        ADV,
    ),
    def(
        "view.gpu",
        K::Choice(&["auto", "off"]),
        D::Str("auto"),
        L::A,
        ADV,
    ),
    // export.*
    def("export.folder", K::Text, D::Derived, L::A, ADV),
    def(
        "export.file_pattern",
        K::Text,
        D::Str("{job}_{material}_{thk}_S{n}_x{repeat}"),
        L::AP,
        ADV,
    ),
    def(
        "export.layout",
        K::Choice(&["per_sheet", "combined"]),
        D::Str("per_sheet"),
        L::AP,
        ADV,
    ),
    def(
        "export.dxf_version",
        K::Choice(&["R12", "R2000"]),
        D::Str("R2000"),
        L::AP,
        ADV,
    ),
    def(
        "export.contours",
        K::Choice(&["closed_polylines", "lines_arcs"]),
        D::Str("closed_polylines"),
        L::AP,
        ADV,
    ),
    def(
        "export.parts_as_blocks",
        K::Bool,
        D::Bool(false),
        L::AP,
        ADV,
    ),
    def(
        "export.splines",
        K::Choice(&["to_arcs", "polylines"]),
        D::Str("to_arcs"),
        L::AP,
        ADV,
    ),
    flagged(
        "export.text",
        K::Choice(&["keep", "drop"]),
        D::Str("keep"),
        L::AP,
        ADV,
        Flag::Marking,
    ),
    def(
        "export.sheet_border",
        K::Choice(&["off", "layer"]),
        D::Str("off"),
        L::AP,
        ADV,
    ),
    def(
        "export.origin",
        K::Choice(CORNERS),
        D::Str("bottom_left"),
        L::AP,
        ADV,
    ),
    def(
        "export.rotate_output",
        K::Choice(&["0", "90", "180", "270"]),
        D::Str("0"),
        L::AP,
        ADV,
    ),
    def("export.layer_cut", K::Text, D::Str("CUT"), L::AP, ADV),
    flagged(
        "export.layer_mark",
        K::Text,
        D::Str("MARK"),
        L::AP,
        ADV,
        Flag::Marking,
    ),
    def("export.layer_sheet", K::Text, D::Str("SHEET"), L::AP, ADV),
    def(
        "export.overwrite",
        K::Choice(&["ask", "overwrite", "rename"]),
        D::Str("ask"),
        L::A,
        ADV,
    ),
    def(
        "export.open_folder_after",
        K::Bool,
        D::Bool(true),
        L::A,
        ADV,
    ),
    // validate.*
    def(
        "validate.block_export_on_error",
        K::Bool,
        D::Bool(true),
        L::A,
        ADV,
    ),
    def(
        "validate.tolerance_um",
        K::Int { min: 0, max: 100 },
        D::Int(1),
        L::A,
        ADV,
    ),
    // perf.*
    def(
        "perf.shape_cache_mb",
        K::Int {
            min: 16,
            max: 16_384,
        },
        D::Int(256),
        L::A,
        ADV,
    ),
    def("perf.thumbnails", K::Bool, D::Bool(true), L::A, ADV),
    def("perf.keep_core_free", K::Bool, D::Bool(true), L::A, ADV),
];

/// The declaration of a key.
pub fn lookup(key: &str) -> Option<&'static SettingDef> {
    REGISTRY.iter().find(|d| d.key == key)
}

/// Settings of one page (e.g. `nest`), in registry order.
pub fn page(name: &str) -> impl Iterator<Item = &'static SettingDef> + '_ {
    REGISTRY.iter().filter(move |d| d.page() == name)
}

/// A setting could not be stored.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SettingError {
    /// The key is not in the registry.
    #[error("unknown setting `{0}`")]
    UnknownKey(String),
    /// The layer may not set this key.
    #[error("`{key}` cannot be set in the {layer:?} layer")]
    WrongLayer {
        /// Key.
        key: String,
        /// Layer.
        layer: LayerKind,
    },
    /// The value has the wrong type or is out of range.
    #[error("invalid value for `{key}`: {value}")]
    InvalidValue {
        /// Key.
        key: String,
        /// Offending value.
        value: String,
    },
}

// ---------------------------------------------------------------------------------------------------
// Overrides (one sparse layer)
// ---------------------------------------------------------------------------------------------------

/// The keys one layer overrides, stored as a flat JSON object `{"nest.rotation": "step5", ...}`.
/// Unknown keys are kept as they are (they may come from a newer version).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Overrides(BTreeMap<String, Value>);

impl Overrides {
    /// No overrides.
    pub fn new() -> Overrides {
        Overrides::default()
    }

    /// Parses a stored layer. Anything that is not a JSON object gives an error.
    pub fn from_json(s: &str) -> Result<Overrides, String> {
        let v: Value = serde_json::from_str(s).map_err(|e| e.to_string())?;
        match v {
            Value::Object(m) => Ok(Overrides(m.into_iter().collect())),
            _ => Err("a settings layer must be a JSON object".into()),
        }
    }

    /// Compact JSON for storage.
    pub fn to_json(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_else(|_| "{}".into())
    }

    /// Raw stored value (also for unknown keys).
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    /// Sets a value after checking key, layer and type.
    pub fn set(&mut self, layer: LayerKind, key: &str, value: Value) -> Result<(), SettingError> {
        let d = lookup(key).ok_or_else(|| SettingError::UnknownKey(key.into()))?;
        if !d.layers.allows(layer) || layer == LayerKind::Builtin {
            return Err(SettingError::WrongLayer {
                key: key.into(),
                layer,
            });
        }
        if !d.kind.accepts(&value) {
            return Err(SettingError::InvalidValue {
                key: key.into(),
                value: value.to_string(),
            });
        }
        self.0.insert(key.into(), value);
        Ok(())
    }

    /// Removes one override (the value is inherited again). Returns whether it was set.
    pub fn reset(&mut self, key: &str) -> bool {
        self.0.remove(key).is_some()
    }

    /// Removes the overrides of one page (`nest` resets every `nest.*` key). Unknown keys of that page
    /// are removed too.
    pub fn reset_page(&mut self, page: &str) -> usize {
        let prefix = format!("{page}.");
        let before = self.0.len();
        self.0.retain(|k, _| !k.starts_with(&prefix));
        before - self.0.len()
    }

    /// Removes every override.
    pub fn reset_all(&mut self) {
        self.0.clear();
    }

    /// Keys stored (known and unknown).
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// Stored keys the registry does not know.
    pub fn unknown_keys(&self) -> impl Iterator<Item = &str> {
        self.keys().filter(|k| lookup(k).is_none())
    }

    /// Number of stored keys.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// No keys stored.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Copies every valid known key of `other` that `layer` may hold into `self` (used by "save current
    /// as preset" and imports). Returns the keys that were skipped.
    pub fn merge_from(&mut self, layer: LayerKind, other: &Overrides) -> Vec<String> {
        let mut skipped = Vec::new();
        for (k, v) in &other.0 {
            if self.set(layer, k, v.clone()).is_err() {
                skipped.push(k.clone());
            }
        }
        skipped
    }

    /// Usable value for `layer`: known key, allowed in the layer and valid.
    fn usable(&self, layer: LayerKind, d: &SettingDef) -> Option<&Value> {
        let v = self.0.get(d.key)?;
        (d.layers.allows(layer) && d.kind.accepts(v)).then_some(v)
    }
}

// ---------------------------------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------------------------------

/// Where a resolved value comes from (the provenance badge).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// Layer.
    pub layer: LayerKind,
    /// Name of the layer instance ("Laser – Fast", "Steel 3 mm", the job or part name); empty for the
    /// built-in and App layers.
    pub name: String,
}

/// A resolved setting.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// Key.
    pub key: &'static str,
    /// Effective value (`null` for a derived default the caller computes).
    pub value: Value,
    /// Where it comes from.
    pub source: Source,
    /// The feature flag of the setting is off: the UI hides it and the value is the built-in default.
    pub hidden: bool,
}

impl Resolved {
    /// As a boolean (false if it is not one).
    pub fn as_bool(&self) -> bool {
        self.value.as_bool().unwrap_or(false)
    }

    /// As a number (`None` for derived defaults).
    pub fn as_f64(&self) -> Option<f64> {
        self.value.as_f64()
    }

    /// As a whole number.
    pub fn as_i64(&self) -> Option<i64> {
        self.value.as_i64()
    }

    /// As a string (`""` if it is not one).
    pub fn as_str(&self) -> &str {
        self.value.as_str().unwrap_or("")
    }

    /// As an automatic-behaviour mode.
    pub fn as_auto(&self) -> crate::settings::AutoMode {
        use crate::settings::AutoMode;
        match self.as_str() {
            "auto" => AutoMode::Auto,
            "off" => AutoMode::Off,
            _ => AutoMode::Ask,
        }
    }

    /// Whether it is set in the given layer (the UI shows "set here" and the reset button).
    pub fn set_in(&self, layer: LayerKind) -> bool {
        self.source.layer == layer
    }
}

/// One layer of a stack.
#[derive(Clone, Debug)]
pub struct LayerRef<'a> {
    /// Layer kind.
    pub kind: LayerKind,
    /// Instance name (for provenance).
    pub name: String,
    /// Its overrides.
    pub overrides: &'a Overrides,
}

/// The layers that apply in one context (e.g. one item of a job), least specific first. Layers may be
/// missing (no preset chosen, no item).
#[derive(Clone, Debug, Default)]
pub struct Stack<'a> {
    layers: Vec<LayerRef<'a>>,
}

impl<'a> Stack<'a> {
    /// An empty stack (built-in defaults only).
    pub fn new() -> Stack<'a> {
        Stack::default()
    }

    /// Adds a layer. Layers are kept sorted by specificity; adding a second layer of the same kind
    /// replaces the first.
    pub fn with(mut self, kind: LayerKind, name: &str, overrides: &'a Overrides) -> Stack<'a> {
        self.layers.retain(|l| l.kind != kind);
        self.layers.push(LayerRef {
            kind,
            name: name.to_string(),
            overrides,
        });
        self.layers.sort_by_key(|l| l.kind);
        self
    }

    /// The layers, least specific first.
    pub fn layers(&self) -> &[LayerRef<'a>] {
        &self.layers
    }

    /// Whether a feature flag is on (flags live in the App layer).
    pub fn flag(&self, f: Flag) -> bool {
        let key = f.setting();
        let Some(d) = lookup(&key) else {
            return f.default_on();
        };
        self.raw(d).0.as_bool().unwrap_or(f.default_on())
    }

    /// Resolves a key. `None` if the registry does not know it.
    pub fn resolve(&self, key: &str) -> Option<Resolved> {
        let d = lookup(key)?;
        if let Some(f) = d.flag
            && !self.flag(f)
        {
            return Some(Resolved {
                key: d.key,
                value: d.default.value(),
                source: Source {
                    layer: LayerKind::Builtin,
                    name: String::new(),
                },
                hidden: true,
            });
        }
        let (value, source) = self.raw(d);
        Some(Resolved {
            key: d.key,
            value,
            source,
            hidden: false,
        })
    }

    /// The value the given layer would inherit if it did not set the key (shown next to ↺).
    pub fn inherited(&self, key: &str, layer: LayerKind) -> Option<Resolved> {
        lookup(key)?;
        let below = Stack {
            layers: self
                .layers
                .iter()
                .filter(|l| l.kind < layer)
                .cloned()
                .collect(),
        };
        below.resolve(key)
    }

    /// Every setting visible in a UI mode (flag on, level allowed), resolved.
    pub fn visible(&self, advanced: bool) -> Vec<Resolved> {
        REGISTRY
            .iter()
            .filter(|d| advanced || d.level == Level::Simple)
            .filter_map(|d| self.resolve(d.key))
            .filter(|r| !r.hidden)
            .collect()
    }

    fn raw(&self, d: &SettingDef) -> (Value, Source) {
        for l in self.layers.iter().rev() {
            if let Some(v) = l.overrides.usable(l.kind, d) {
                return (
                    v.clone(),
                    Source {
                        layer: l.kind,
                        name: l.name.clone(),
                    },
                );
            }
        }
        (
            d.default.value(),
            Source {
                layer: LayerKind::Builtin,
                name: String::new(),
            },
        )
    }
}

// ---------------------------------------------------------------------------------------------------
// Presets and prompt memory
// ---------------------------------------------------------------------------------------------------

/// A named bundle of settings (§4.5). Presets never hold `spacing.*` (those belong to materials).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Shipped with the app (cannot be deleted; can be copied).
    #[serde(default)]
    pub builtin: bool,
    /// The overrides.
    pub settings: Overrides,
}

/// File format marker of `.nestpreset` files.
pub const PRESET_FORMAT: &str = "nestpreset";

#[derive(Serialize, Deserialize)]
struct PresetFile {
    format: String,
    version: u32,
    preset: Preset,
}

impl Preset {
    /// A preset from any overrides: keys a preset may not hold are dropped and returned.
    pub fn new(id: &str, name: &str, from: &Overrides) -> (Preset, Vec<String>) {
        let mut settings = Overrides::new();
        let skipped = settings.merge_from(LayerKind::Preset, from);
        (
            Preset {
                id: id.into(),
                name: name.into(),
                builtin: false,
                settings,
            },
            skipped,
        )
    }

    /// Contents of a `.nestpreset` file.
    pub fn to_file(&self) -> String {
        let f = PresetFile {
            format: PRESET_FORMAT.into(),
            version: 1,
            preset: Preset {
                builtin: false,
                ..self.clone()
            },
        };
        serde_json::to_string_pretty(&f).unwrap_or_default()
    }

    /// Reads a `.nestpreset` file. Keys a preset may not hold are dropped; unknown keys are kept.
    pub fn from_file(s: &str) -> Result<Preset, String> {
        let f: PresetFile = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if f.format != PRESET_FORMAT {
            return Err(format!("not a preset file (format `{}`)", f.format));
        }
        let mut p = f.preset;
        p.builtin = false;
        let keep: Vec<(String, Value)> = p
            .settings
            .0
            .iter()
            .filter(|(k, v)| match lookup(k) {
                Some(d) => d.layers.allows(LayerKind::Preset) && d.kind.accepts(v),
                None => true,
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        p.settings = Overrides(keep.into_iter().collect());
        Ok(p)
    }
}

/// "Don't ask again" choices (R4), by prompt id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PromptMemory(BTreeMap<String, String>);

impl PromptMemory {
    /// Empty.
    pub fn new() -> PromptMemory {
        PromptMemory::default()
    }

    /// The remembered choice of a prompt (`None` = ask).
    pub fn choice(&self, prompt: &str) -> Option<&str> {
        self.0.get(prompt).map(String::as_str)
    }

    /// Remembers a choice.
    pub fn remember(&mut self, prompt: &str, choice: &str) {
        self.0.insert(prompt.into(), choice.into());
    }

    /// Forgets one prompt.
    pub fn forget(&mut self, prompt: &str) -> bool {
        self.0.remove(prompt).is_some()
    }

    /// "Reset all prompts".
    pub fn reset_all(&mut self) {
        self.0.clear();
    }

    /// All remembered prompts.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }
}

/// What an automatic behaviour should do now: its mode, with an `Ask` turned into the remembered
/// choice if the user said "don't ask again" (`Some(choice)`).
pub fn decide<'m>(
    mode: crate::settings::AutoMode,
    prompt: &str,
    memory: &'m PromptMemory,
) -> Decision<'m> {
    use crate::settings::AutoMode;
    match mode {
        AutoMode::Auto => Decision::Auto,
        AutoMode::Off => Decision::Off,
        AutoMode::Ask => match memory.choice(prompt) {
            Some(c) => Decision::Remembered(c),
            None => Decision::Ask,
        },
    }
}

/// Result of [`decide`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision<'m> {
    /// Do it.
    Auto,
    /// Do not do it.
    Off,
    /// Show the prompt.
    Ask,
    /// The user answered before and asked not to be asked again.
    Remembered(&'m str),
}

// ---------------------------------------------------------------------------------------------------
// Bridge from the typed App settings
// ---------------------------------------------------------------------------------------------------

/// The typed App settings as sparse overrides: only values that differ from the registry defaults.
/// Unknown keys of the typed settings that look like dotted setting keys are carried over too.
pub fn app_layer(a: &crate::settings::AppSettings) -> Overrides {
    let mut o = Overrides::new();
    let mut put = |key: &str, v: Value| {
        if let Some(d) = lookup(key)
            && d.default.value() != v
            && d.kind.accepts(&v)
        {
            o.0.insert(key.into(), v);
        }
    };
    let f = &a.features;
    put("features.mirror", f.mirror.into());
    put("features.grain", f.grain.into());
    put("features.marking", f.marking.into());
    put("features.png_export", f.png_export.into());
    put("features.manifest", f.manifest.into());
    put("features.live_stats", f.live_stats.into());
    let g = &a.general;
    put("general.language", json_str(&g.language));
    put("general.theme", json_str(&g.theme));
    put("general.ui_mode", json_str(&g.ui_mode));
    put("general.ui_scale", g.ui_scale.into());
    put("general.tooltips", g.tooltips.into());
    put("general.decimals", i64::from(g.decimals).into());
    put("general.units", g.units.key().into());
    put("general.reopen_last", g.reopen_last.into());
    put(
        "general.autosave_interval_s",
        i64::from(g.autosave_interval_s).into(),
    );
    put("general.restore_work", g.restore_work.key().into());
    let i = &a.import;
    put("import.arranged_file", i.arranged_file.key().into());
    put("import.auto_fix", i.auto_fix.key().into());
    put("import.dedupe_in_file", i.dedupe_in_file.key().into());
    put("import.sheet_border", i.sheet_border.key().into());
    put("import.open_paths", i.open_paths.key().into());
    put("import.qty_from_filename", i.qty_from_filename.key().into());
    put("import.join_tolerance_mm", i.join_tolerance_mm.into());
    put("import.gap_close_max_mm", i.gap_close_max_mm.into());
    let n = &a.nest;
    put("nest.rotation", n.rotation.key().into());
    put("nest.rotation_custom_deg", n.rotation_custom_deg.into());
    put("nest.smart_angles", n.smart_angles.into());
    put("nest.mirror", n.mirror.into());
    put("nest.quality", n.quality.key().into());
    if n.time_limit_s > 0 {
        put("nest.time_limit_s", i64::from(n.time_limit_s).into());
    }
    put("nest.threads", i64::from(n.threads).into());
    put("nest.objective", n.objective.key().into());
    put(
        "nest.last_sheet",
        if n.compact_last_sheet {
            "compact"
        } else {
            "none"
        }
        .into(),
    );
    put("nest.pair_clustering", n.pair_clustering.into());
    put("nest.pair_min_qty", i64::from(n.pair_min_qty).into());
    put("nest.start_corner", json_str(&n.start_corner));
    put("nest.fill_direction", json_str(&n.fill_direction));
    put("nest.priority_first", n.priority_first.into());
    put("import.default_units", i.default_units.key().into());
    put("import.curve_tolerance_mm", i.curve_tolerance_mm.into());
    put("import.match_tolerance_mm", i.match_tolerance_mm.into());
    put(
        "import.hidden_layers",
        if i.include_hidden_layers {
            "include"
        } else {
            "ignore"
        }
        .into(),
    );
    put(
        "import.text",
        if i.text_as_mark { "mark" } else { "ignore" }.into(),
    );
    put("import.auto_orient_split", i.auto_orient_split.into());
    put("import.qty_pattern", i.qty_pattern.clone().into());
    let p = &a.perf;
    put("perf.shape_cache_mb", i64::from(p.shape_cache_mb).into());
    put("perf.thumbnails", p.thumbnails.into());
    put("perf.keep_core_free", p.keep_core_free.into());
    put("validate.tolerance_um", i64::from(p.tolerance_um).into());
    let e = &a.export;
    if !e.folder.is_empty() {
        put("export.folder", e.folder.clone().into());
    }
    put("export.file_pattern", e.file_pattern.clone().into());
    put("export.dxf_version", json_str(&e.dxf_version));
    put("export.contours", json_str(&e.contours));
    put("export.text", if e.text { "keep" } else { "drop" }.into());
    put(
        "export.sheet_border",
        if e.sheet_border { "layer" } else { "off" }.into(),
    );
    put(
        "export.layout",
        if e.combined { "combined" } else { "per_sheet" }.into(),
    );
    put("export.open_folder_after", e.open_folder_after.into());
    put("validate.block_export_on_error", e.block_on_error.into());
    put("export.origin", json_str(&e.origin));
    put("export.rotate_output", e.rotate_output.to_string().into());
    put("export.parts_as_blocks", e.parts_as_blocks.into());
    put("export.layer_cut", e.layer_cut.clone().into());
    put("export.layer_mark", e.layer_mark.clone().into());
    put("export.layer_sheet", e.layer_sheet.clone().into());
    let v = &a.view;
    let ed = &a.edit;
    put("edit.auto_compact", ed.auto_compact.key().into());
    put("edit.live_collision", ed.live_collision.into());
    put("edit.snap", ed.snap.into());
    put(
        "edit.snap_distance_px",
        i64::from(ed.snap_distance_px).into(),
    );
    put("edit.magnetic_drop", ed.magnetic_drop.into());
    put("edit.nudge_mm", ed.nudge_mm.into());
    put("edit.rotate_step_deg", ed.rotate_step_deg.into());
    put(
        "edit.respect_rotation_rules",
        ed.respect_rotation_rules.into(),
    );
    put("view.color_by", json_str(&v.color_by));
    put("view.show_ids", v.show_ids.into());
    put("view.show_machine_origin", v.show_machine_origin.into());
    put("view.show_spacing_halo", v.show_spacing_halo.into());
    put("view.show_dead_zones", v.show_dead_zones.into());
    put("view.render_quality", json_str(&v.render_quality));
    put("view.gpu", json_str(&v.gpu));
    for (k, v) in &a.unknown {
        if k.contains('.') {
            o.0.insert(k.clone(), v.clone());
        }
    }
    o
}

fn json_str<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{AppSettings, AutoMode};
    use serde_json::json;

    fn o(pairs: &[(&str, Value)], layer: LayerKind) -> Overrides {
        let mut x = Overrides::new();
        for (k, v) in pairs {
            x.set(layer, k, v.clone()).unwrap();
        }
        x
    }

    #[test]
    fn registry_is_consistent() {
        let mut keys: Vec<_> = REGISTRY.iter().map(|d| d.key).collect();
        let n = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), n, "keys are unique");
        for d in REGISTRY {
            let v = d.default.value();
            assert!(
                d.default == DefaultValue::Derived || d.kind.accepts(&v),
                "default of {} is valid",
                d.key
            );
            assert!(d.key.contains('.'), "{} has a page", d.key);
        }
        for f in Flag::ALL {
            let d = lookup(&f.setting()).unwrap();
            assert_eq!(d.default, DefaultValue::Bool(f.default_on()));
            assert_eq!(Flag::from_key(f.key()), Some(f));
        }
        assert_eq!(Flag::available().count(), 7);
        assert_eq!(
            lookup("nest.rotation").unwrap().label_key(),
            "setting-nest-rotation"
        );
        assert!(page("spacing").count() == 4);
    }

    #[test]
    fn most_specific_layer_wins() {
        let app = o(&[("nest.rotation", json!("step10"))], LayerKind::App);
        let preset = o(
            &[
                ("nest.rotation", json!("step5")),
                ("nest.quality", json!("deep")),
            ],
            LayerKind::Preset,
        );
        let mat = o(&[("spacing.part_mm", json!(3.0))], LayerKind::Material);
        let job = o(&[("nest.rotation", json!("step1"))], LayerKind::Job);
        let item = o(&[("nest.rotation", json!("none"))], LayerKind::Item);

        let s = Stack::new()
            .with(LayerKind::Item, "bracket", &item)
            .with(LayerKind::App, "", &app)
            .with(LayerKind::Job, "order 17", &job)
            .with(LayerKind::Preset, "Laser – Fast", &preset)
            .with(LayerKind::Material, "Steel 3 mm", &mat);
        let r = s.resolve("nest.rotation").unwrap();
        assert_eq!(r.as_str(), "none");
        assert_eq!(r.source.layer, LayerKind::Item);
        assert_eq!(r.source.name, "bracket");
        let q = s.resolve("nest.quality").unwrap();
        assert_eq!(
            (q.as_str(), q.source.name.as_str()),
            ("deep", "Laser – Fast")
        );
        let sp = s.resolve("spacing.part_mm").unwrap();
        assert_eq!(sp.as_f64(), Some(3.0));
        assert_eq!(sp.source.layer, LayerKind::Material);
        // built-in when nobody sets it
        let c = s.resolve("nest.start_corner").unwrap();
        assert_eq!(c.as_str(), "bottom_left");
        assert_eq!(c.source.layer, LayerKind::Builtin);
        // derived default resolves to null
        assert!(
            Stack::new()
                .resolve("spacing.part_mm")
                .unwrap()
                .value
                .is_null()
        );
        // inherited value for the reset button
        let inh = s.inherited("nest.rotation", LayerKind::Item).unwrap();
        assert_eq!((inh.as_str(), inh.source.layer), ("step1", LayerKind::Job));
        assert!(s.resolve("no.such.key").is_none());
    }

    #[test]
    fn layers_are_enforced() {
        let mut p = Overrides::new();
        assert!(matches!(
            p.set(LayerKind::Preset, "spacing.part_mm", json!(2.0)),
            Err(SettingError::WrongLayer { .. })
        ));
        assert!(matches!(
            p.set(LayerKind::Material, "nest.rotation", json!("step5")),
            Err(SettingError::WrongLayer { .. })
        ));
        assert!(matches!(
            p.set(LayerKind::App, "nest.rotation", json!("step7")),
            Err(SettingError::InvalidValue { .. })
        ));
        assert!(matches!(
            p.set(LayerKind::App, "general.ui_scale", json!(5.0)),
            Err(SettingError::InvalidValue { .. })
        ));
        assert!(matches!(
            p.set(LayerKind::App, "x.y", json!(1)),
            Err(SettingError::UnknownKey(_))
        ));
        // a hand-edited layer with a forbidden or invalid key is ignored during resolution
        let bad = Overrides::from_json(
            r#"{"spacing.part_mm": 9.0, "nest.rotation": "sideways", "nest.quality": "deep"}"#,
        )
        .unwrap();
        let s = Stack::new().with(LayerKind::Preset, "p", &bad);
        assert!(s.resolve("spacing.part_mm").unwrap().value.is_null());
        assert_eq!(s.resolve("nest.rotation").unwrap().as_str(), "step90");
        assert_eq!(s.resolve("nest.quality").unwrap().as_str(), "deep");
        assert!(Overrides::from_json("[1,2]").is_err());
    }

    #[test]
    fn flag_off_hides_and_ignores_without_deleting() {
        let mut app = Overrides::new();
        app.set(LayerKind::App, "nest.mirror", json!(true)).unwrap();
        let job = o(&[("nest.mirror", json!(true))], LayerKind::Job);
        {
            let s = Stack::new()
                .with(LayerKind::App, "", &app)
                .with(LayerKind::Job, "j", &job);
            let r = s.resolve("nest.mirror").unwrap();
            assert!(r.hidden, "features.mirror is off by default");
            assert!(!r.as_bool(), "value ignored");
            assert!(!s.visible(true).iter().any(|r| r.key == "nest.mirror"));
            assert!(!s.visible(true).iter().any(|r| r.key.starts_with("filler.")));
        }
        app.set(LayerKind::App, "features.mirror", json!(true))
            .unwrap();
        let s = Stack::new()
            .with(LayerKind::App, "", &app)
            .with(LayerKind::Job, "j", &job);
        let r = s.resolve("nest.mirror").unwrap();
        assert!(
            !r.hidden && r.as_bool(),
            "turning the flag on restores the value (R2)"
        );
        assert!(s.visible(true).iter().any(|r| r.key == "nest.mirror"));
        // marking is on by default; turning it off hides import.text and export.layer_mark
        let mut off = Overrides::new();
        off.set(LayerKind::App, "features.marking", json!(false))
            .unwrap();
        let s = Stack::new().with(LayerKind::App, "", &off);
        assert!(s.resolve("import.text").unwrap().hidden);
        assert!(s.resolve("export.layer_mark").unwrap().hidden);
        assert!(!s.flag(Flag::Marking));
    }

    #[test]
    fn simple_mode_shows_only_simple_settings() {
        let s = Stack::new();
        let simple = s.visible(false);
        assert!(simple.iter().any(|r| r.key == "nest.rotation"));
        assert!(simple.iter().any(|r| r.key == "nest.quality"));
        assert!(!simple.iter().any(|r| r.key == "nest.objective"));
        assert!(s.visible(true).len() > simple.len());
    }

    #[test]
    fn unknown_keys_survive_a_round_trip() {
        let mut x = Overrides::from_json(
            r#"{"nest.rotation": "step5", "future.setting": {"a": [1, 2]}, "nest.new_thing": 3}"#,
        )
        .unwrap();
        x.set(LayerKind::App, "nest.quality", json!("fast"))
            .unwrap();
        let back = Overrides::from_json(&x.to_json()).unwrap();
        assert_eq!(back.get("future.setting"), Some(&json!({"a": [1, 2]})));
        assert_eq!(back.get("nest.new_thing"), Some(&json!(3)));
        let mut unknown: Vec<_> = back.unknown_keys().collect();
        unknown.sort_unstable();
        assert_eq!(unknown, ["future.setting", "nest.new_thing"]);
        // the resolver ignores them
        let s = Stack::new().with(LayerKind::App, "", &back);
        assert_eq!(s.resolve("nest.rotation").unwrap().as_str(), "step5");
        // and the typed app settings keep their own unknown keys
        let a = AppSettings::from_json(r#"{"later.key": 7}"#).unwrap();
        assert_eq!(app_layer(&a).get("later.key"), Some(&json!(7)));
    }

    #[test]
    fn reset_at_every_level() {
        let app = o(
            &[
                ("nest.rotation", json!("step10")),
                ("view.show_ids", json!(false)),
            ],
            LayerKind::App,
        );
        let mut job = o(
            &[
                ("nest.rotation", json!("step5")),
                ("nest.quality", json!("deep")),
                ("spacing.edge_mm", json!(8.0)),
            ],
            LayerKind::Job,
        );
        let mut item = o(&[("nest.rotation", json!("none"))], LayerKind::Item);

        // one setting at the item level → inherits the job value
        assert!(item.reset("nest.rotation"));
        assert!(!item.reset("nest.rotation"));
        let s = Stack::new()
            .with(LayerKind::App, "", &app)
            .with(LayerKind::Job, "j", &job)
            .with(LayerKind::Item, "i", &item);
        assert_eq!(s.resolve("nest.rotation").unwrap().as_str(), "step5");

        // one page at the job level → the nest.* keys inherit from the app, spacing stays
        assert_eq!(job.reset_page("nest"), 2);
        let s = Stack::new()
            .with(LayerKind::App, "", &app)
            .with(LayerKind::Job, "j", &job);
        assert_eq!(s.resolve("nest.rotation").unwrap().as_str(), "step10");
        assert_eq!(s.resolve("nest.quality").unwrap().as_str(), "normal");
        assert_eq!(s.resolve("spacing.edge_mm").unwrap().as_f64(), Some(8.0));

        // everything at the app level → built-in defaults
        let mut app = app;
        app.reset_all();
        job.reset_all();
        let s = Stack::new()
            .with(LayerKind::App, "", &app)
            .with(LayerKind::Job, "j", &job);
        for d in REGISTRY {
            let r = s.resolve(d.key).unwrap();
            assert_eq!(r.source.layer, LayerKind::Builtin, "{}", d.key);
        }
    }

    #[test]
    fn presets_drop_spacing_and_round_trip_as_files() {
        let mut cur = Overrides::new();
        cur.set(LayerKind::Job, "nest.quality", json!("deep"))
            .unwrap();
        cur.set(LayerKind::Job, "spacing.part_mm", json!(4.0))
            .unwrap();
        let (p, skipped) = Preset::new("p1", "Overnight copy", &cur);
        assert_eq!(skipped, vec!["spacing.part_mm".to_string()]);
        assert_eq!(p.settings.len(), 1);
        let file = p.to_file();
        assert!(file.contains("nestpreset"));
        let back = Preset::from_file(&file).unwrap();
        assert_eq!(back, p);
        let forged = r#"{"format":"nestpreset","version":1,"preset":{"id":"x","name":"x","builtin":true,
            "settings":{"spacing.edge_mm":1.0,"nest.quality":"fast","later.key":1}}}"#;
        let f = Preset::from_file(forged).unwrap();
        assert!(!f.builtin);
        assert!(f.settings.get("spacing.edge_mm").is_none());
        assert!(f.settings.get("later.key").is_some());
        assert!(
            Preset::from_file(
                r#"{"format":"other","version":1,"preset":{"id":"x","name":"x","settings":{}}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn prompt_memory_and_decisions() {
        let mut m = PromptMemory::new();
        assert_eq!(
            decide(AutoMode::Ask, "import.sheet_border", &m),
            Decision::Ask
        );
        m.remember("import.sheet_border", "drop");
        assert_eq!(
            decide(AutoMode::Ask, "import.sheet_border", &m),
            Decision::Remembered("drop")
        );
        assert_eq!(
            decide(AutoMode::Auto, "import.sheet_border", &m),
            Decision::Auto
        );
        assert_eq!(
            decide(AutoMode::Off, "import.sheet_border", &m),
            Decision::Off
        );
        let json = serde_json::to_string(&m).unwrap();
        let back: PromptMemory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        m.reset_all();
        assert_eq!(m.iter().count(), 0);
    }

    #[test]
    fn typed_app_settings_map_to_valid_keys() {
        let mut a = AppSettings::default();
        a.nest.rotation = crate::settings::Rotation::Step5;
        a.features.mirror = true;
        a.import.sheet_border = AutoMode::Auto;
        let l = app_layer(&a);
        for k in l.keys() {
            let d = lookup(k).unwrap();
            assert!(d.kind.accepts(l.get(k).unwrap()), "{k}");
        }
        let s = Stack::new().with(LayerKind::App, "", &l);
        assert_eq!(s.resolve("nest.rotation").unwrap().as_str(), "step5");
        assert!(s.flag(Flag::Mirror));
        assert_eq!(
            s.resolve("import.sheet_border").unwrap().as_auto(),
            AutoMode::Auto
        );
        // an untouched typed field equal to the registry default is not stored (sparse)
        assert!(l.get("nest.smart_angles").is_none());
    }
}
