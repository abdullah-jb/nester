//! The job the app works on (PLAN §5 S1, S7): items with quantities and overrides, job settings, the
//! engine request per material group, validation, and export to a folder.

use crate::job::{
    JobPart, JobSettings, ShapeStore, VALIDATION_TOL_MM, group_request_in, sheet_parts,
    validate_members,
};
use crate::library::{Material, Quality, SheetSize, fmt_num};
use crate::settings::{
    AppSettings, ContoursChoice, DxfVersionChoice, FillChoice, ObjectiveChoice, OriginChoice,
    OverwriteChoice, Rotation,
};
use nest_dxf::write::{
    ContourMode, Corner, DxfVersion, ManifestRow, Overwrite, PartOut, Placement, SheetOut, Target,
    WriteOptions, expand_pattern, manifest_csv, manifest_rows, target_path, write_combined,
    write_sheet,
};
use nest_engine::angles::Grain;
use nest_engine::engine::RunOptions;
use nest_engine::model::{Axis, Corner as EngineCorner, LastSheet};
use nest_engine::optimize::Limits;
use nest_engine::problem::GroupRequest;
use nest_engine::solution::{GroupSolution, Solution};
use nest_engine::validate::ValidationReport;
use nest_geom::PartGeometry;
use nest_render::{PlacedPart, SheetScene, Style, png, render_sheet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Grain lock choice of an item (`nest.grain_lock`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum GrainChoice {
    /// Free.
    #[default]
    None,
    /// 0° or 180°.
    ZeroOr180,
    /// 0° only.
    Fixed,
}

impl GrainChoice {
    /// All values.
    pub const ALL: [GrainChoice; 3] = [
        GrainChoice::None,
        GrainChoice::ZeroOr180,
        GrainChoice::Fixed,
    ];

    pub(crate) fn engine(self) -> Grain {
        match self {
            GrainChoice::None => Grain::None,
            GrainChoice::ZeroOr180 => Grain::ZeroOr180,
            GrainChoice::Fixed => Grain::Fixed,
        }
    }
}

/// Measurements of a part (for the table and the statistics).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ItemMetrics {
    /// Bounding box width, mm.
    pub width: f64,
    /// Bounding box height, mm.
    pub height: f64,
    /// Net area (outer − holes), mm².
    pub net_area: f64,
    /// Cut length, mm.
    pub cut_length: f64,
    /// Pierces.
    pub pierces: usize,
    /// Holes.
    pub holes: usize,
}

impl ItemMetrics {
    /// Metrics of a geometry.
    pub fn of(g: &PartGeometry) -> ItemMetrics {
        let b = g.bbox();
        ItemMetrics {
            width: if b.is_empty() { 0.0 } else { b.width() },
            height: if b.is_empty() { 0.0 } else { b.height() },
            net_area: g.net_area(),
            cut_length: g.cut_length(),
            pierces: g.pierces(),
            holes: g.islands.iter().map(|i| i.holes.len()).sum(),
        }
    }
}

/// One line of the job table.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct JobItem {
    /// Stable id inside the job.
    pub uid: u64,
    /// Name.
    pub name: String,
    /// Source file name.
    pub source: String,
    /// Geometry, centred on its outline centroid.
    pub geometry: Arc<PartGeometry>,
    /// Required quantity.
    pub qty: u32,
    /// Priority (higher goes first).
    pub priority: i32,
    /// Material label; `None` = the job's material.
    pub material: Option<String>,
    /// Rotation override; `None` = the job's rotation.
    pub rotation: Option<Rotation>,
    /// Grain lock (used only with `features.grain`).
    pub grain: GrainChoice,
    /// Mirroring allowed for this item (used only with `features.mirror` and the job's mirror switch).
    pub mirror: bool,
    /// Rotational symmetry order.
    pub symmetry: u32,
    /// Mirror image equals the part up to rotation.
    pub mirror_symmetric: bool,
    /// Measurements.
    pub metrics: ItemMetrics,
    /// Excluded from nesting without being removed.
    pub skip: bool,
    /// The library part and revision this line came from.
    #[serde(default)]
    pub part: Option<crate::model::ItemRef>,
}

impl JobItem {
    /// An item from imported geometry (any position; it is centred here). `None` without an outline.
    pub fn new(
        uid: u64,
        name: &str,
        source: &str,
        geometry: &PartGeometry,
        qty: u32,
        symmetry: u32,
        mirror_symmetric: bool,
    ) -> Option<JobItem> {
        let p = JobPart::centred(name.to_string(), geometry, qty.max(1), symmetry)?;
        Some(JobItem {
            uid,
            name: name.to_string(),
            source: source.to_string(),
            metrics: ItemMetrics::of(&p.geometry),
            geometry: Arc::new(p.geometry),
            qty: qty.max(1),
            priority: 0,
            material: None,
            rotation: None,
            grain: GrainChoice::None,
            mirror: true,
            symmetry,
            mirror_symmetric,
            skip: false,
            part: None,
        })
    }
}

fn yes() -> bool {
    true
}

/// The open job.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Job {
    /// Name (`{job}`).
    pub name: String,
    /// Customer (`{customer}`).
    pub customer: String,
    /// Items.
    pub items: Vec<JobItem>,
    /// Material label (items without their own material use it).
    pub material: String,
    /// Sheet size.
    pub sheet: SheetSize,
    /// Sheets available (`None` = unlimited).
    pub sheet_qty: Option<u32>,
    /// `spacing.part_mm` override (`None` = from the material).
    pub spacing: Option<f64>,
    /// `spacing.edge_mm` override (`None` = from the material).
    pub edge: Option<f64>,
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
    /// `nest.objective`.
    pub objective: ObjectiveChoice,
    /// `nest.last_sheet = compact`.
    pub compact_last_sheet: bool,
    /// `nest.pair_clustering`.
    pub pair_clustering: bool,
    /// `nest.pair_min_qty`.
    pub pair_min_qty: u32,
    /// `nest.start_corner`.
    #[serde(default)]
    pub start_corner: OriginChoice,
    /// `nest.fill_direction`.
    #[serde(default)]
    pub fill_direction: FillChoice,
    /// `nest.priority_first`.
    #[serde(default = "yes")]
    pub priority_first: bool,
    /// `nest.seed` (`None` = from the clock).
    pub seed: Option<u64>,
    /// Gap filler choices (used only with `features.filler`).
    #[serde(default)]
    pub fill: crate::filler::JobFill,
    /// The filler parts the current layout uses (limits applied), in filler-id order.
    #[serde(default)]
    pub filled: Vec<crate::filler::FillerPart>,
    #[serde(default)]
    next_uid: u64,
}

impl Job {
    /// An empty job with the App-layer defaults.
    pub fn new(s: &AppSettings) -> Job {
        let n = &s.nest;
        Job {
            name: "job".into(),
            customer: String::new(),
            items: Vec::new(),
            material: s.default_material.clone(),
            sheet: s.default_sheet,
            sheet_qty: None,
            spacing: None,
            edge: None,
            rotation: n.rotation,
            rotation_custom_deg: n.rotation_custom_deg,
            smart_angles: n.smart_angles,
            mirror: n.mirror,
            quality: n.quality,
            time_limit_s: n.time_limit_s,
            objective: n.objective,
            compact_last_sheet: n.compact_last_sheet,
            pair_clustering: n.pair_clustering,
            pair_min_qty: n.pair_min_qty,
            start_corner: n.start_corner,
            fill_direction: n.fill_direction,
            priority_first: n.priority_first,
            seed: None,
            fill: crate::filler::JobFill::default(),
            filled: Vec::new(),
            next_uid: 1,
        }
    }

    /// A fresh item id.
    pub fn next_uid(&mut self) -> u64 {
        let u = self.next_uid;
        self.next_uid += 1;
        u
    }

    /// Makes sure new item ids never collide with existing ones (after loading a saved job).
    pub fn repair_uid_counter(&mut self) {
        let max = self.items.iter().map(|i| i.uid).max().unwrap_or(0);
        self.next_uid = self.next_uid.max(max + 1);
    }

    /// Copies every job-level field of `other` (settings, name, sheet…) but keeps this job's items and
    /// id counter (used by the undoable "change job settings" command).
    pub fn set_settings_from(&mut self, other: &Job) {
        let items = std::mem::take(&mut self.items);
        let next = self.next_uid.max(other.next_uid);
        *self = Job {
            items,
            next_uid: next,
            ..other.clone()
        };
    }

    /// Whether a layout nested for `other` still fits this job: same parts, quantities, rules,
    /// material, sheet and spacing. Names, quality, time limit and seed do not matter.
    pub fn same_layout_inputs(&self, other: &Job) -> bool {
        self.items.len() == other.items.len()
            && self.items.iter().zip(&other.items).all(|(a, b)| {
                (
                    a.uid, a.qty, a.priority, a.rotation, a.grain, a.mirror, a.skip,
                ) == (
                    b.uid, b.qty, b.priority, b.rotation, b.grain, b.mirror, b.skip,
                ) && a.material == b.material
            })
            && self.material == other.material
            && self.sheet == other.sheet
            && self.sheet_qty == other.sheet_qty
            && self.spacing == other.spacing
            && self.edge == other.edge
            && self.rotation == other.rotation
            && self.rotation_custom_deg == other.rotation_custom_deg
            && self.smart_angles == other.smart_angles
            && self.mirror == other.mirror
            && self.objective == other.objective
            && self.compact_last_sheet == other.compact_last_sheet
            && self.pair_clustering == other.pair_clustering
            && self.pair_min_qty == other.pair_min_qty
    }

    /// Material label of an item.
    pub fn item_material<'a>(&'a self, it: &'a JobItem) -> &'a str {
        it.material.as_deref().unwrap_or(&self.material)
    }

    /// Spacing and edge margin for a material (job overrides win).
    pub fn margins_for(&self, m: &Material) -> (f64, f64) {
        (
            self.spacing.unwrap_or_else(|| m.spacing()),
            self.edge.unwrap_or(m.edge_mm),
        )
    }

    /// Pieces required (items not skipped).
    pub fn pieces(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| !i.skip)
            .map(|i| u64::from(i.qty))
            .sum()
    }

    /// Time limit of a run.
    pub fn time_limit(&self) -> Option<Duration> {
        if self.time_limit_s > 0 {
            Some(Duration::from_secs(u64::from(self.time_limit_s)))
        } else {
            self.quality.time()
        }
    }

    /// The engine plan: one group per material, item id = item index.
    pub fn plan(&self, s: &AppSettings) -> NestPlan {
        let mirror_on = s.features.mirror && self.mirror;
        let parts: Vec<JobPart> = self
            .items
            .iter()
            .map(|it| JobPart {
                name: it.name.clone(),
                geometry: (*it.geometry).clone(),
                qty: it.qty.max(1),
                symmetry: it.symmetry,
                mirror_symmetric: it.mirror_symmetric,
                priority: if self.priority_first { it.priority } else { 0 },
                rotation: it.rotation.map(|r| r.mode(self.rotation_custom_deg)),
                grain: if s.features.grain {
                    it.grain.engine()
                } else {
                    Grain::None
                },
            })
            .collect();
        // groups in order of first appearance
        let mut groups: Vec<GroupPlan> = Vec::new();
        for (i, it) in self.items.iter().enumerate() {
            if it.skip {
                continue;
            }
            let label = self.item_material(it).to_string();
            let k = match groups.iter().position(|g| g.material_label == label) {
                Some(k) => k,
                None => {
                    let material = s.material(&label);
                    let (spacing, edge) = self.margins_for(&material);
                    groups.push(GroupPlan {
                        group: groups.len() as u64 + 1,
                        material_label: label,
                        material,
                        members: Vec::new(),
                        settings: JobSettings {
                            sheet: self.sheet.xy(),
                            sheet_qty: self.sheet_qty,
                            spacing,
                            edge_margin: edge,
                            rotation: self.rotation.mode(self.rotation_custom_deg),
                            smart_angles: self.smart_angles,
                            mirror: mirror_on,
                            objective: self.objective.engine(),
                            last_sheet: if self.compact_last_sheet {
                                LastSheet::Compact
                            } else {
                                LastSheet::None
                            },
                            pairs: self.pair_clustering.then_some(self.pair_min_qty.max(2)),
                            start_corner: match self.start_corner {
                                OriginChoice::BottomLeft => EngineCorner::BottomLeft,
                                OriginChoice::BottomRight => EngineCorner::BottomRight,
                                OriginChoice::TopLeft => EngineCorner::TopLeft,
                                OriginChoice::TopRight => EngineCorner::TopRight,
                            },
                            fill_dir: match self.fill_direction {
                                FillChoice::X => Axis::X,
                                FillChoice::Y => Axis::Y,
                            },
                            tolerance: f64::from(s.perf.tolerance_um) / 1000.0,
                        },
                    });
                    groups.len() - 1
                }
            };
            groups[k].members.push(i);
        }
        let threads = match s.nest.threads {
            0 => std::thread::available_parallelism()
                .map_or(1, |n| {
                    n.get().saturating_sub(usize::from(s.perf.keep_core_free))
                })
                .max(1),
            n => n as usize,
        };
        let mut plan = NestPlan {
            shapes: ShapeStore::default(),
            parts,
            filler: None,
            groups,
            opts: RunOptions {
                limits: Limits {
                    time: self.time_limit(),
                    iterations: None,
                },
                threads,
                seed: self.seed,
                cache_bytes: s.perf.shape_cache_mb as usize * 1024 * 1024,
                ..RunOptions::default()
            },
        };
        if !self.filled.is_empty() {
            plan.attach_fillers(self, s, self.filled.clone());
        }
        plan
    }
}

/// One material group of a plan.
#[derive(Clone, Debug)]
pub struct GroupPlan {
    /// Engine group id.
    pub group: u64,
    /// Material label.
    pub material_label: String,
    /// Material.
    pub material: Material,
    /// Item indices.
    pub members: Vec<usize>,
    /// Resolved settings.
    pub settings: JobSettings,
}

/// Everything a run needs, frozen at the moment the user pressed Nest (R8).
#[derive(Clone, Debug)]
pub struct NestPlan {
    /// Parts, index = item index of the job.
    pub parts: Vec<JobPart>,
    /// Material groups.
    pub groups: Vec<GroupPlan>,
    /// Run options.
    pub opts: RunOptions,
    /// Gap filling ([`NestPlan::add_fillers`]).
    pub filler: Option<crate::filler::PlanFill>,
    /// Part shapes prepared for this plan's requests.
    pub(crate) shapes: ShapeStore,
}

impl NestPlan {
    /// Engine requests.
    pub fn requests(&self) -> Vec<GroupRequest> {
        self.groups.iter().map(|g| self.request(g)).collect()
    }

    /// The engine request of one group.
    pub(crate) fn request(&self, g: &GroupPlan) -> GroupRequest {
        group_request_in(&self.shapes, g.group, &self.parts, &g.members, &g.settings)
    }

    /// The plan of an engine group.
    pub fn group(&self, id: u64) -> Option<&GroupPlan> {
        self.groups.iter().find(|g| g.group == id)
    }

    /// Exact validation of every group (same order as `sol.groups`).
    pub fn validate(&self, sol: &Solution) -> Vec<ValidationReport> {
        let sol = self.resolve(sol);
        sol.groups
            .iter()
            .map(|gs| match self.group(gs.group) {
                Some(g) => validate_members(&self.parts, &g.members, &g.settings, gs),
                None => ValidationReport::default(),
            })
            .collect()
    }

    /// Total net part area placed per group × material → weight, kg.
    pub fn weight_kg(&self, sol: &Solution) -> f64 {
        sol.groups
            .iter()
            .filter_map(|gs| {
                self.group(gs.group)
                    .map(|g| g.material.weight_kg(gs.stats.net_part_area))
            })
            .sum()
    }
}

/// Export choices (from `export.*` and the flags).
#[derive(Clone, Debug)]
pub struct ExportOptions {
    /// Output folder.
    pub folder: PathBuf,
    /// `export.file_pattern`.
    pub pattern: String,
    /// Writer options.
    pub write: WriteOptions,
    /// `export.layout = combined`.
    pub combined: bool,
    /// PNG width (0 = none).
    pub png_width: u32,
    /// Write the manifest.
    pub manifest: bool,
    /// Overwrite policy.
    pub overwrite: Overwrite,
}

impl ExportOptions {
    /// From settings.
    pub fn from_settings(s: &AppSettings, folder: PathBuf) -> ExportOptions {
        let e = &s.export;
        ExportOptions {
            folder,
            combined: e.combined,
            pattern: e.file_pattern.clone(),
            write: WriteOptions {
                version: match e.dxf_version {
                    DxfVersionChoice::R12 => DxfVersion::R12,
                    DxfVersionChoice::R2000 => DxfVersion::R2000,
                },
                contours: match e.contours {
                    ContoursChoice::ClosedPolylines => ContourMode::ClosedPolylines,
                    ContoursChoice::LinesArcs => ContourMode::LinesArcs,
                },
                text: e.text && s.features.marking,
                sheet_border: e.sheet_border,
                parts_as_blocks: e.parts_as_blocks,
                origin: match e.origin {
                    OriginChoice::BottomLeft => Corner::BottomLeft,
                    OriginChoice::BottomRight => Corner::BottomRight,
                    OriginChoice::TopLeft => Corner::TopLeft,
                    OriginChoice::TopRight => Corner::TopRight,
                },
                rotate_output: i32::from(e.rotate_output),
                layer_cut: e.layer_cut.clone(),
                layer_mark: e.layer_mark.clone(),
                layer_sheet: e.layer_sheet.clone(),
            },
            png_width: if s.features.png_export && e.png {
                2000
            } else {
                0
            },
            manifest: s.features.manifest && e.manifest,
            overwrite: match e.overwrite {
                OverwriteChoice::Ask => Overwrite::Ask,
                OverwriteChoice::Overwrite => Overwrite::Overwrite,
                OverwriteChoice::Rename => Overwrite::Rename,
            },
        }
    }
}

/// An export that could not finish.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// Validation found errors and export is blocked.
    #[error("validation found {0} error(s)")]
    Invalid(usize),
    /// File system error.
    #[error("{path}: {message}")]
    Io {
        /// Path.
        path: String,
        /// Message.
        message: String,
    },
}

fn io_err(path: &Path, e: impl std::fmt::Display) -> ExportError {
    ExportError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    }
}

/// Today's date (UTC) as `YYYY-MM-DD`.
pub fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn sheet_file_name(
    job: &Job,
    g: &GroupPlan,
    repeat: u32,
    n: usize,
    count: usize,
    date: &str,
    pattern: &str,
) -> String {
    let stem = expand_pattern(
        pattern,
        &[
            ("job", job.name.clone()),
            ("customer", job.customer.clone()),
            ("material", g.material.name.clone()),
            ("thk", fmt_num(g.material.thickness_mm)),
            ("n", n.to_string()),
            ("count", count.to_string()),
            ("repeat", repeat.to_string()),
            ("date", date.to_string()),
        ],
    );
    format!("{stem}.dxf")
}

fn combined_name(job: &Job) -> String {
    format!("{}_combined.dxf", expand_pattern(&job.name, &[]))
}

/// The DXF files of this export that already exist (to ask before replacing them).
pub fn existing_targets(
    job: &Job,
    plan: &NestPlan,
    sol: &Solution,
    o: &ExportOptions,
) -> Vec<PathBuf> {
    if o.combined {
        let p = o.folder.join(combined_name(job));
        return if p.exists() { vec![p] } else { Vec::new() };
    }
    let date = today();
    let count: usize = sol.groups.iter().map(|g| g.sheets.len()).sum();
    let mut n = 0;
    let mut found = Vec::new();
    for gs in &sol.groups {
        let Some(g) = plan.group(gs.group) else {
            continue;
        };
        for sh in &gs.sheets {
            n += 1;
            let p = o.folder.join(sheet_file_name(
                job, g, sh.repeat, n, count, &date, &o.pattern,
            ));
            if p.exists() {
                found.push(p);
            }
        }
    }
    found
}

/// Writes one DXF (and PNG) per sheet layout of every group, plus the manifest. With
/// `export.layout = combined` the DXF is one file with every layout once, side by side. `reports` are the
/// validation reports of [`NestPlan::validate`]; with `block_on_error` nothing is written when one has
/// errors. Returns the files written.
pub fn export(
    job: &Job,
    plan: &NestPlan,
    sol: &Solution,
    reports: &[ValidationReport],
    block_on_error: bool,
    o: &ExportOptions,
) -> Result<Vec<PathBuf>, ExportError> {
    let errors: usize = reports.iter().map(|r| r.errors.len()).sum();
    if errors > 0 && block_on_error {
        return Err(ExportError::Invalid(errors));
    }
    std::fs::create_dir_all(&o.folder).map_err(|e| io_err(&o.folder, e))?;
    let parts_out: Vec<PartOut> = plan
        .parts
        .iter()
        .map(|p| PartOut {
            code: p.name.clone(),
            name: p.name.clone(),
            geometry: p.geometry.clone(),
        })
        .collect();
    let geoms: Vec<PartGeometry> = plan.parts.iter().map(|p| p.geometry.clone()).collect();
    let date = today();
    let style = Style::default();
    let mut written = Vec::new();
    let mut rows: Vec<ManifestRow> = Vec::new();
    let mut filler_rows: Vec<ManifestRow> = Vec::new();
    let job_parts = plan.job_part_count();
    let mut n_global = 0usize;
    let count: usize = sol.groups.iter().map(|g| g.sheets.len()).sum();
    // an unanswered "ask" never destroys a file
    let policy = match o.overwrite {
        Overwrite::Ask => Overwrite::Rename,
        p => p,
    };
    let target = |file: &str| match target_path(&o.folder, file, policy, Path::exists) {
        Target::Write(p) | Target::Ask(p) => p,
    };
    let combined_path = o.combined.then(|| target(&combined_name(job)));
    let mut combined = Vec::new();
    let sol = plan.resolve(sol);
    // fillers no sheet uses are left out of the parts list
    let used_parts: std::collections::HashSet<usize> = sol
        .groups
        .iter()
        .flat_map(|g| &g.sheets)
        .flat_map(sheet_parts)
        .map(|p| p.0)
        .collect();
    for gs in &sol.groups {
        let Some(g) = plan.group(gs.group) else {
            continue;
        };
        let (w, h) = g.settings.sheet;
        for sh in &gs.sheets {
            n_global += 1;
            let placed = sheet_parts(sh);
            let sheet = SheetOut {
                width: w,
                height: h,
                placements: placed
                    .iter()
                    .map(|&(part, transform)| Placement {
                        part,
                        transform,
                        host: None,
                    })
                    .collect(),
            };
            let file = sheet_file_name(job, g, sh.repeat, n_global, count, &date, &o.pattern);
            // the sheet's own name: of its DXF, and of its picture
            let path = match &combined_path {
                Some(_) => o.folder.join(&file),
                None => target(&file),
            };
            if combined_path.is_none() {
                let out = write_sheet(&parts_out, &sheet, &o.write);
                std::fs::write(&path, &out.bytes).map_err(|e| io_err(&path, e))?;
                written.push(path.clone());
            }
            let fname = combined_path
                .as_ref()
                .unwrap_or(&path)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or(file);
            for (list, is_filler) in [(&mut rows, false), (&mut filler_rows, true)] {
                let part_of_list = SheetOut {
                    placements: sheet
                        .placements
                        .iter()
                        .filter(|p| (p.part >= job_parts) == is_filler)
                        .cloned()
                        .collect(),
                    ..sheet
                };
                list.extend(manifest_rows(
                    &fname,
                    sh.repeat,
                    &parts_out,
                    &part_of_list,
                    &g.material.name,
                    g.material.thickness_mm,
                ));
            }
            if o.png_width > 0 {
                let labels: Vec<PlacedPart> = placed
                    .iter()
                    .map(|&(part, transform)| PlacedPart {
                        part,
                        transform,
                        label: (part + 1).to_string(),
                    })
                    .collect();
                let scene = SheetScene {
                    width: w,
                    height: h,
                    parts: &geoms,
                    placed: &labels,
                };
                let pp = path.with_extension("png");
                let bytes = render_sheet(&scene, o.png_width, &style)
                    .and_then(|pm| png(&pm))
                    .map_err(|e| io_err(&pp, e))?;
                std::fs::write(&pp, bytes).map_err(|e| io_err(&pp, e))?;
                written.push(pp);
            }
            if combined_path.is_some() {
                combined.push(sheet);
            }
        }
    }
    if let Some(path) = &combined_path {
        let out = write_combined(&parts_out, &combined, &o.write);
        std::fs::write(path, &out.bytes).map_err(|e| io_err(path, e))?;
        written.insert(0, path.clone());
    }
    if o.manifest {
        let mp = o
            .folder
            .join(format!("{}_manifest.csv", expand_pattern(&job.name, &[])));
        let mut csv = manifest_csv(&rows);
        if !filler_rows.is_empty() {
            let section = manifest_csv(&filler_rows);
            csv.push_str("\r\nFiller\r\n");
            csv.push_str(section.trim_start_matches('\u{FEFF}'));
        }
        std::fs::write(&mp, csv).map_err(|e| io_err(&mp, e))?;
        written.push(mp);
        let legend: String = plan
            .parts
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < job_parts || used_parts.contains(i))
            .map(|(i, p)| {
                let qty = if i < job_parts {
                    p.qty.to_string()
                } else {
                    "filler".to_string()
                };
                format!("{}\t{}\t{qty}\r\n", i + 1, p.name)
            })
            .collect();
        let lp = o.folder.join("parts.txt");
        std::fs::write(&lp, format!("number\tpart\tquantity\r\n{legend}"))
            .map_err(|e| io_err(&lp, e))?;
        written.push(lp);
    }
    Ok(written)
}

/// Pieces placed per item (with sheet repeats), indexed like the job's items.
pub fn placed_counts(sol: &Solution, n_items: usize) -> Vec<u64> {
    let mut out = vec![0u64; n_items];
    for g in &sol.groups {
        for sh in &g.sheets {
            for (item, _) in sheet_parts(sh) {
                if let Some(c) = out.get_mut(item) {
                    *c += u64::from(sh.repeat);
                }
            }
        }
    }
    out
}

/// A group's validation tolerance, mm (shown in the UI).
pub const TOLERANCE_MM: f64 = VALIDATION_TOL_MM;

/// Group of a solution by engine id.
pub fn group_of(sol: &Solution, id: u64) -> Option<&GroupSolution> {
    sol.groups.iter().find(|g| g.group == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_engine::engine::{EngineEvent, run};
    use nest_engine::optimize::CancelToken;
    use nest_geom::{Contour, Edge, Island, P2};

    fn rect(w: f64, h: f64) -> PartGeometry {
        let p = [
            P2::new(0.0, 0.0),
            P2::new(w, 0.0),
            P2::new(w, h),
            P2::new(0.0, h),
        ];
        let edges = (0..4)
            .map(|i| Edge::Line {
                a: p[i],
                b: p[(i + 1) % 4],
            })
            .collect();
        PartGeometry {
            islands: vec![Island {
                outer: Contour { edges },
                holes: Vec::new(),
            }],
            marks: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn job() -> (AppSettings, Job) {
        let s = AppSettings::default();
        let mut j = Job::new(&s);
        j.sheet = SheetSize {
            length_mm: 500.0,
            width_mm: 300.0,
        };
        let u = j.next_uid();
        j.items
            .push(JobItem::new(u, "a", "a.dxf", &rect(100.0, 50.0), 6, 2, true).unwrap());
        let u = j.next_uid();
        let mut b = JobItem::new(u, "b", "b.dxf", &rect(80.0, 80.0), 3, 4, true).unwrap();
        b.material = Some("Aluminium 2 mm".into());
        j.items.push(b);
        j.seed = Some(7);
        (s, j)
    }

    fn solve(plan: &NestPlan) -> Arc<Solution> {
        let mut opts = plan.opts;
        opts.limits = Limits {
            time: None,
            iterations: Some(20),
        };
        opts.threads = 1;
        let rx = run(plan.requests(), opts, CancelToken::new());
        for ev in rx {
            if let EngineEvent::Finished(mut s) = ev {
                return s.swap_remove(0);
            }
        }
        panic!("no result");
    }

    #[test]
    fn materials_become_groups_and_export_validates() {
        let (s, j) = job();
        let plan = j.plan(&s);
        assert_eq!(plan.groups.len(), 2);
        assert_eq!(plan.groups[0].members, vec![0]);
        assert_eq!(plan.groups[1].members, vec![1]);
        assert_eq!(plan.groups[1].material.thickness_mm, 2.0);
        let sol = solve(&plan);
        let reports = plan.validate(&sol);
        assert!(reports.iter().all(ValidationReport::is_valid));
        assert_eq!(placed_counts(&sol, 2), vec![6, 3]);
        assert!(plan.weight_kg(&sol) > 0.0);
        let dir = std::env::temp_dir().join(format!("nest-core-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let o = ExportOptions::from_settings(&s, dir.clone());
        assert!(existing_targets(&j, &plan, &sol, &o).is_empty());
        let files = export(&j, &plan, &sol, &reports, true, &o).unwrap();
        assert!(!existing_targets(&j, &plan, &sol, &o).is_empty());
        assert!(
            files
                .iter()
                .any(|f| f.extension().is_some_and(|e| e == "dxf"))
        );
        assert!(
            files
                .iter()
                .any(|f| f.extension().is_some_and(|e| e == "png"))
        );
        assert!(dir.join("job_manifest.csv").exists());
        // one file with every layout
        let one = ExportOptions {
            combined: true,
            png_width: 0,
            ..o.clone()
        };
        let files_one = export(&j, &plan, &sol, &reports, true, &one).unwrap();
        let dxf: Vec<_> = files_one
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "dxf"))
            .collect();
        assert_eq!(dxf, [&dir.join("job_combined.dxf")]);
        assert_eq!(
            existing_targets(&j, &plan, &sol, &one),
            [dir.join("job_combined.dxf")]
        );
        // a second export never overwrites
        let again = export(&j, &plan, &sol, &reports, true, &o).unwrap();
        assert!(again.iter().all(|f| !files.contains(f)
            || f.ends_with("parts.txt")
            || f.ends_with("job_manifest.csv")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skipped_items_are_not_nested_and_flags_gate_options() {
        let (mut s, mut j) = job();
        j.items[1].skip = true;
        j.mirror = true;
        let plan = j.plan(&s);
        assert_eq!(plan.groups.len(), 1);
        assert!(
            !plan.groups[0].settings.mirror,
            "mirror needs features.mirror"
        );
        s.features.mirror = true;
        assert!(j.plan(&s).groups[0].settings.mirror);
        assert_eq!(j.pieces(), 6);
        j.spacing = Some(7.0);
        assert_eq!(j.plan(&s).groups[0].settings.spacing, 7.0);
    }

    #[test]
    fn blocked_export_writes_nothing() {
        let (s, j) = job();
        let plan = j.plan(&s);
        let sol = solve(&plan);
        let mut reports = plan.validate(&sol);
        reports[0].errors.push(nest_engine::validate::Violation {
            kind: nest_engine::validate::ViolationKind::Overlap,
            sheet: 0,
            placements: vec![0, 1],
            zone: None,
            location: None,
            measured: None,
            required: None,
        });
        let dir = std::env::temp_dir().join(format!("nest-core-block-{}", std::process::id()));
        let o = ExportOptions::from_settings(&s, dir.clone());
        assert!(matches!(
            export(&j, &plan, &sol, &reports, true, &o),
            Err(ExportError::Invalid(1))
        ));
        assert!(!dir.exists());
    }
}
