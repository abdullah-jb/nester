//! Domain model of the stored data (PLAN §6.6): library parts and revisions, materials, sheet sizes,
//! presets, machine profiles, jobs, nests and nest versions, plus the built-in default data (T3.2).
//!
//! These are the records `nest-store` reads and writes. IDs are UUID v7 strings for user data and
//! stable `builtin-…` strings for shipped defaults (so seeding twice never duplicates them). Times are
//! ISO-8601 UTC strings.

use crate::layers::{LayerKind, Overrides, Preset};
use crate::library::{Material, SheetSize, default_materials, default_sheet_sizes, fmt_num};
use nest_engine::solution::Solution;
use nest_geom::PartGeometry;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// A record id.
pub type Id = String;

/// A new time-ordered id (UUID v7).
pub fn new_id() -> Id {
    uuid::Uuid::now_v7().to_string()
}

/// Now as ISO-8601 UTC (`2026-12-19T10:20:30Z`).
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    iso_from_unix(secs)
}

/// Unix seconds → ISO-8601 UTC.
pub fn iso_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// ---------------------------------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------------------------------

/// A part category (tree).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    /// Id.
    pub id: Id,
    /// Name.
    pub name: String,
    /// Parent category.
    pub parent_id: Option<Id>,
}

/// A library part (its geometry lives in revisions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryPart {
    /// Id.
    pub id: Id,
    /// Code (drawing number).
    pub code: Option<String>,
    /// Name.
    pub name: String,
    /// Category.
    pub category_id: Option<Id>,
    /// Tags.
    pub tags: Vec<String>,
    /// Notes.
    pub notes: String,
    /// Current revision number (1, 2, …).
    pub current_rev: u32,
    /// Archived instead of deleted.
    pub archived: bool,
    /// Usable as a filler part (v2).
    pub is_filler: bool,
    /// Filler priority (v2).
    pub filler_priority: Option<i32>,
    /// Filler maximum (v2).
    pub filler_max: Option<u32>,
    /// Off = the filler part is paused.
    #[serde(default = "yes")]
    pub filler_active: bool,
    /// Most copies on one physical sheet.
    #[serde(default)]
    pub filler_max_per_sheet: Option<u32>,
    /// How many the shop still wants; `None` = no limit.
    #[serde(default)]
    pub filler_needed: Option<u32>,
    /// Materials it may be cut from; empty = any.
    #[serde(default)]
    pub filler_materials: Vec<String>,
    /// Created.
    pub created_at: String,
    /// Last change.
    pub updated_at: String,
}

fn yes() -> bool {
    true
}

impl LibraryPart {
    /// A new part at revision 1.
    pub fn new(name: &str) -> LibraryPart {
        let now = now_iso();
        LibraryPart {
            id: new_id(),
            code: None,
            name: name.into(),
            category_id: None,
            tags: Vec::new(),
            notes: String::new(),
            current_rev: 1,
            archived: false,
            is_filler: false,
            filler_priority: None,
            filler_max: None,
            filler_active: true,
            filler_max_per_sheet: None,
            filler_needed: None,
            filler_materials: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
        }
    }
}

/// One immutable revision of a library part (old nests keep pointing at their revision, R8).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartRevision {
    /// Part.
    pub part_id: Id,
    /// Revision number.
    pub rev: u32,
    /// Original geometry (mm).
    pub geometry: PartGeometry,
    /// Duplicate-detection signature.
    pub shape_sig: String,
    /// Rotational symmetry order (0 = circle).
    pub symmetry: u32,
    /// Mirror image equals the part.
    pub mirror_symmetric: bool,
    /// Gross area (outer only), mm².
    pub area_mm2: f64,
    /// Net area (outer − holes), mm².
    pub net_area_mm2: f64,
    /// Bounding box width, mm.
    pub bbox_w_mm: f64,
    /// Bounding box height, mm.
    pub bbox_h_mm: f64,
    /// Cut length, mm.
    pub cut_length_mm: f64,
    /// Pierces.
    pub pierces: u32,
    /// Item-level setting defaults (rotation, grain, mirror…).
    pub overrides: Overrides,
    /// PNG thumbnail.
    pub thumbnail: Option<Vec<u8>>,
    /// Source file name.
    pub source_name: Option<String>,
    /// Source file bytes (stored compressed).
    pub source_blob: Option<Vec<u8>>,
    /// Hash of the source file.
    pub source_hash: Option<String>,
    /// Created.
    pub created_at: String,
}

impl PartRevision {
    /// A revision with metrics computed from the geometry.
    pub fn new(
        part_id: &str,
        rev: u32,
        geometry: PartGeometry,
        symmetry: u32,
        mirror_symmetric: bool,
    ) -> PartRevision {
        let b = geometry.bbox();
        let (w, h) = if b.is_empty() {
            (0.0, 0.0)
        } else {
            (b.width(), b.height())
        };
        let gross: f64 = geometry.islands.iter().map(|i| i.outer.area().abs()).sum();
        PartRevision {
            part_id: part_id.into(),
            rev,
            shape_sig: shape_sig(&geometry),
            symmetry,
            mirror_symmetric,
            area_mm2: gross,
            net_area_mm2: geometry.net_area(),
            bbox_w_mm: w,
            bbox_h_mm: h,
            cut_length_mm: geometry.cut_length(),
            pierces: geometry.pierces() as u32,
            geometry,
            overrides: Overrides::new(),
            thumbnail: None,
            source_name: None,
            source_blob: None,
            source_hash: None,
            created_at: now_iso(),
        }
    }
}

/// A coarse, rotation-independent signature used to find duplicate candidates quickly (exact matching
/// is done on the geometry): net area, cut length and hole count, rounded.
pub fn shape_sig(g: &PartGeometry) -> String {
    let holes: usize = g.islands.iter().map(|i| i.holes.len()).sum();
    format!(
        "a{:.0}-l{:.0}-h{}-i{}",
        g.net_area(),
        g.cut_length(),
        holes,
        g.islands.len()
    )
}

// ---------------------------------------------------------------------------------------------------
// Materials, sheets, profiles
// ---------------------------------------------------------------------------------------------------

/// A stored material: the material plus database fields. Its `spacing` column is the Material layer of
/// the settings system (only `spacing.*`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialRecord {
    /// Id.
    pub id: Id,
    /// The material.
    pub material: Material,
    /// Price per kg (v3 costing).
    pub price_per_kg: Option<f64>,
    /// `spacing.kerf_mm` (informational, Q2).
    pub kerf_mm: Option<f64>,
    /// Archived.
    pub archived: bool,
}

impl MaterialRecord {
    /// The Material settings layer (`spacing.part_mm` only when set explicitly; the derived default
    /// max(2, thickness) stays derived).
    pub fn spacing_layer(&self) -> Overrides {
        let mut o = Overrides::new();
        let m = &self.material;
        let mut put = |k: &str, v: f64| {
            let _ = o.set(LayerKind::Material, k, json!(v));
        };
        if let Some(s) = m.spacing_mm {
            put("spacing.part_mm", s);
        }
        if m.edge_mm != 5.0 {
            put("spacing.edge_mm", m.edge_mm);
        }
        if let Some(k) = self.kerf_mm {
            put("spacing.kerf_mm", k);
        }
        o
    }

    /// Applies a stored Material layer to the material (invalid values are ignored).
    pub fn apply_spacing_layer(&mut self, o: &Overrides) {
        let f = |k: &str| {
            o.get(k)
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        self.material.spacing_mm = f("spacing.part_mm");
        self.material.edge_mm = f("spacing.edge_mm").unwrap_or(5.0);
        self.kerf_mm = f("spacing.kerf_mm");
    }
}

/// A stored sheet size.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetSizeRecord {
    /// Id.
    pub id: Id,
    /// Size.
    pub size: SheetSize,
    /// Optional label.
    pub label: Option<String>,
}

/// Machine kind (D5: laser now, router later).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineKind {
    /// Laser cutter.
    Laser,
    /// Wood CNC router (later).
    Router,
}

impl MachineKind {
    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            MachineKind::Laser => "laser",
            MachineKind::Router => "router",
        }
    }

    /// From its key.
    pub fn from_key(s: &str) -> Option<MachineKind> {
        match s {
            "laser" => Some(MachineKind::Laser),
            "router" => Some(MachineKind::Router),
            _ => None,
        }
    }
}

/// A machine profile: a kind and the settings it implies (export format, layers…), applied like a
/// preset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineProfile {
    /// Id.
    pub id: Id,
    /// Name.
    pub name: String,
    /// Kind.
    pub kind: MachineKind,
    /// Settings (preset-layer keys).
    pub settings: Overrides,
}

// ---------------------------------------------------------------------------------------------------
// Jobs and nests
// ---------------------------------------------------------------------------------------------------

/// A stored job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobRecord {
    /// Id.
    pub id: Id,
    /// Name.
    pub name: String,
    /// Customer.
    pub customer: Option<String>,
    /// Due date (`YYYY-MM-DD`).
    pub due_date: Option<String>,
    /// Notes.
    pub notes: String,
    /// Job settings layer.
    pub settings: Overrides,
    /// Created.
    pub created_at: String,
    /// Last change.
    pub updated_at: String,
    /// Archived.
    pub archived: bool,
}

impl JobRecord {
    /// A new job.
    pub fn new(name: &str) -> JobRecord {
        let now = now_iso();
        JobRecord {
            id: new_id(),
            name: name.into(),
            customer: None,
            due_date: None,
            notes: String::new(),
            settings: Overrides::new(),
            created_at: now.clone(),
            updated_at: now,
            archived: false,
        }
    }
}

/// One line of a stored job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobItemRecord {
    /// Id.
    pub id: Id,
    /// Job.
    pub job_id: Id,
    /// Library part.
    pub part_id: Id,
    /// Revision used.
    pub part_rev: u32,
    /// Material (`None` = the job's).
    pub material_id: Option<Id>,
    /// Minimum quantity.
    pub qty_min: u32,
    /// Maximum quantity (= min unless flexible quantity is on).
    pub qty_max: u32,
    /// Already cut.
    pub qty_done: u32,
    /// Priority.
    pub priority: i32,
    /// Item settings layer.
    pub settings: Overrides,
    /// Row order.
    pub sort_order: i64,
}

/// Status of a nest (§6.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NestStatus {
    /// Being worked on.
    #[default]
    Draft,
    /// Sent to the machine.
    Sent,
    /// Some sheets cut.
    PartiallyCut,
    /// All cut.
    Cut,
}

impl NestStatus {
    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            NestStatus::Draft => "draft",
            NestStatus::Sent => "sent",
            NestStatus::PartiallyCut => "partially_cut",
            NestStatus::Cut => "cut",
        }
    }

    /// From its key.
    pub fn from_key(s: &str) -> Option<NestStatus> {
        match s {
            "draft" => Some(NestStatus::Draft),
            "sent" => Some(NestStatus::Sent),
            "partially_cut" => Some(NestStatus::PartiallyCut),
            "cut" => Some(NestStatus::Cut),
            _ => None,
        }
    }
}

/// A stored nest (its layouts live in versions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NestRecord {
    /// Id.
    pub id: Id,
    /// Job.
    pub job_id: Id,
    /// Name.
    pub name: String,
    /// Status.
    pub status: NestStatus,
    /// Current version (1, 2, …).
    pub current_version: u32,
    /// Created.
    pub created_at: String,
    /// Last change.
    pub updated_at: String,
    /// Archived.
    pub archived: bool,
}

/// Which library part revision an engine item is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRef {
    /// Part.
    pub part_id: Id,
    /// Revision.
    pub rev: u32,
}

/// Size and material of an engine sheet kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SheetRef {
    /// Engine group.
    pub group: u64,
    /// Engine sheet spec id.
    pub spec: u64,
    /// Size.
    pub size: SheetSize,
    /// Material label.
    pub material: String,
}

/// The `solution` blob of a nest version: the engine solution plus what its ids mean.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredSolution {
    /// Engine solution (item id = index into `items`).
    pub solution: Solution,
    /// Items.
    pub items: Vec<ItemRef>,
    /// Sheet kinds.
    pub sheets: Vec<SheetRef>,
}

impl StoredSolution {
    /// Placed quantity per part (counting sheet repeats and pair members) — the `nest_parts` index.
    pub fn part_counts(&self) -> BTreeMap<Id, u64> {
        fn count(p: &nest_engine::model::Placement, rep: u64, out: &mut BTreeMap<usize, u64>) {
            if p.children.is_empty() {
                *out.entry(p.item as usize).or_default() += rep;
            } else {
                for c in &p.children {
                    count(c, rep, out);
                }
            }
        }
        let mut by_item: BTreeMap<usize, u64> = BTreeMap::new();
        for g in &self.solution.groups {
            for s in &g.sheets {
                for p in &s.placements {
                    count(p, u64::from(s.repeat), &mut by_item);
                }
            }
        }
        let mut out = BTreeMap::new();
        for (i, n) in by_item {
            if let Some(r) = self.items.get(i) {
                *out.entry(r.part_id.clone()).or_default() += n;
            }
        }
        out
    }

    /// Number of sheet layouts (one status entry each).
    pub fn layouts(&self) -> usize {
        self.solution.groups.iter().map(|g| g.sheets.len()).sum()
    }
}

/// Cutting status of one sheet layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetStatus {
    /// Not cut yet.
    #[default]
    Pending,
    /// Cut.
    Cut,
}

/// One immutable version of a nest (Ctrl+S creates a new one; autosave never does).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NestVersion {
    /// Nest.
    pub nest_id: Id,
    /// Version number.
    pub version: u32,
    /// Fully resolved settings used (R8).
    pub settings_snapshot: serde_json::Value,
    /// The layouts.
    pub solution: StoredSolution,
    /// Per sheet layout.
    pub sheet_status: Vec<SheetStatus>,
    /// Statistics (JSON for search and display).
    pub stats: serde_json::Value,
    /// PNG thumbnail.
    pub thumbnail: Option<Vec<u8>>,
    /// Note.
    pub note: String,
    /// Created.
    pub created_at: String,
}

// ---------------------------------------------------------------------------------------------------
// Default data (T3.2)
// ---------------------------------------------------------------------------------------------------

/// Everything a new, empty database is seeded with.
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultData {
    /// Steel, stainless steel and aluminium in common thicknesses (spacing per Q9).
    pub materials: Vec<MaterialRecord>,
    /// Standard sheet sizes (Q5).
    pub sheet_sizes: Vec<SheetSizeRecord>,
    /// Built-in presets: Fast, Normal, Max quality, Overnight.
    pub presets: Vec<Preset>,
    /// The laser machine profile.
    pub machine_profiles: Vec<MachineProfile>,
}

fn slug(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

fn layer(layer: LayerKind, pairs: &[(&str, serde_json::Value)]) -> Overrides {
    let mut o = Overrides::new();
    for (k, v) in pairs {
        // the keys below are checked by the tests; a typo would only drop the key
        let _ = o.set(layer, k, v.clone());
    }
    o
}

/// The built-in presets (§4.5).
pub fn builtin_presets() -> Vec<Preset> {
    let p = |id: &str, name: &str, pairs: &[(&str, serde_json::Value)]| Preset {
        id: format!("builtin-preset-{id}"),
        name: name.into(),
        builtin: true,
        settings: layer(LayerKind::Preset, pairs),
    };
    vec![
        p("fast", "Fast", &[("nest.quality", json!("fast"))]),
        p("normal", "Normal", &[("nest.quality", json!("normal"))]),
        p(
            "max-quality",
            "Max quality",
            &[
                ("nest.quality", json!("deep")),
                ("nest.smart_angles", json!(true)),
                ("nest.pair_clustering", json!(true)),
            ],
        ),
        p(
            "overnight",
            "Overnight",
            &[
                ("nest.quality", json!("deep")),
                ("nest.time_limit_s", json!(8 * 3600)),
                ("nest.smart_angles", json!(true)),
            ],
        ),
    ]
}

/// The laser machine profile (Q1 working defaults: R2000, closed polylines, layers CUT/MARK, origin
/// bottom-left, no sheet border).
pub fn laser_profile() -> MachineProfile {
    MachineProfile {
        id: "builtin-machine-laser".into(),
        name: "Laser".into(),
        kind: MachineKind::Laser,
        settings: layer(
            LayerKind::Preset,
            &[
                ("export.dxf_version", json!("R2000")),
                ("export.contours", json!("closed_polylines")),
                ("export.layer_cut", json!("CUT")),
                ("export.layer_mark", json!("MARK")),
                ("export.origin", json!("bottom_left")),
                ("export.sheet_border", json!("off")),
            ],
        ),
    }
}

impl DefaultData {
    /// The built-in data.
    pub fn builtin() -> DefaultData {
        DefaultData {
            materials: default_materials()
                .into_iter()
                .map(|m| MaterialRecord {
                    id: format!(
                        "builtin-material-{}-{}",
                        slug(&m.name),
                        slug(&fmt_num(m.thickness_mm))
                    ),
                    material: m,
                    price_per_kg: None,
                    kerf_mm: None,
                    archived: false,
                })
                .collect(),
            sheet_sizes: default_sheet_sizes()
                .into_iter()
                .map(|s| SheetSizeRecord {
                    id: format!(
                        "builtin-sheet-{}x{}",
                        fmt_num(s.length_mm),
                        fmt_num(s.width_mm)
                    ),
                    size: s,
                    label: None,
                })
                .collect(),
            presets: builtin_presets(),
            machine_profiles: vec![laser_profile()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::Stack;

    #[test]
    fn iso_times() {
        assert_eq!(iso_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix(1_797_677_400), "2026-12-19T10:50:00Z");
        assert_eq!(now_iso().len(), 20);
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
    }

    #[test]
    fn defaults_are_complete_and_unique() {
        let d = DefaultData::builtin();
        for name in ["Steel", "Stainless", "Aluminium"] {
            assert!(d.materials.iter().any(|m| m.material.name == name));
        }
        let mut ids: Vec<&str> = d
            .materials
            .iter()
            .map(|m| m.id.as_str())
            .chain(d.sheet_sizes.iter().map(|s| s.id.as_str()))
            .chain(d.presets.iter().map(|p| p.id.as_str()))
            .chain(d.machine_profiles.iter().map(|p| p.id.as_str()))
            .collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "ids are unique");
        assert_eq!(d.sheet_sizes.len(), 5);
        assert!(
            d.sheet_sizes
                .iter()
                .any(|s| s.id == "builtin-sheet-3000x1500")
        );
        let names: Vec<_> = d.presets.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Fast", "Normal", "Max quality", "Overnight"]);
        // every built-in key survived the registry checks
        assert_eq!(d.presets[3].settings.len(), 3);
        assert_eq!(d.machine_profiles[0].settings.len(), 6);
        assert_eq!(d.machine_profiles[0].kind, MachineKind::Laser);
    }

    #[test]
    fn spacing_follows_q9_through_the_material_layer() {
        let d = DefaultData::builtin();
        let thin = d
            .materials
            .iter()
            .find(|m| m.id == "builtin-material-steel-1")
            .unwrap();
        let thick = d
            .materials
            .iter()
            .find(|m| m.id == "builtin-material-steel-6")
            .unwrap();
        assert_eq!(thin.material.spacing(), 2.0);
        assert_eq!(thick.material.spacing(), 6.0);
        // derived spacing stays derived (null) in the layer; the edge margin is the built-in 5 mm
        let l = thick.spacing_layer();
        assert!(l.is_empty());
        let s = Stack::new().with(LayerKind::Material, "Steel 6 mm", &l);
        assert!(s.resolve("spacing.part_mm").unwrap().value.is_null());
        assert_eq!(s.resolve("spacing.edge_mm").unwrap().as_f64(), Some(5.0));
        // an explicit value round-trips
        let mut m = thick.clone();
        m.material.spacing_mm = Some(4.5);
        m.material.edge_mm = 8.0;
        m.kerf_mm = Some(0.3);
        let l = m.spacing_layer();
        let mut back = thick.clone();
        back.apply_spacing_layer(&l);
        assert_eq!(back, m);
    }

    #[test]
    fn records_serialize() {
        let g = nest_geom::PartGeometry::default();
        let r = PartRevision::new("p", 1, g, 1, false);
        let s = serde_json::to_string(&r).unwrap();
        let back: PartRevision = serde_json::from_str(&s).unwrap();
        assert_eq!(back, r);
        for st in [
            NestStatus::Draft,
            NestStatus::Sent,
            NestStatus::PartiallyCut,
            NestStatus::Cut,
        ] {
            assert_eq!(NestStatus::from_key(st.key()), Some(st));
        }
        assert_eq!(MachineKind::from_key("router"), Some(MachineKind::Router));
    }
}
