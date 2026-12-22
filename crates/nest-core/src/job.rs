//! A nesting job without settings layers: parts and resolved settings → engine request → validated
//! solution, and the conversions to the writer, the validator and the renderer. Used by the CLI (`nest`,
//! `bench`) and by the app (through [`crate::project`]).

use nest_engine::angles::{Alignment, AngleRequest, AngleSet, Grain, RotationMode};
use nest_engine::collide::Margins;
use nest_engine::engine::{EngineEvent, RunOptions, run};
use nest_engine::model::{
    Axis, Corner, ItemSpec, LastSheet, NestConfig, Objective, Placement, SheetSpec,
};
use nest_engine::optimize::CancelToken;
use nest_engine::problem::{GroupRequest, UnplacedReason};
use nest_engine::shapes::PartShapes;
use nest_engine::solution::{GroupSolution, SheetLayout, Solution};
use nest_engine::validate::{
    ValidationParams, ValidationPlacement, ValidationReport, ValidationSheet, validate,
};
use nest_geom::{Affine2, PartGeometry, Um};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// `validate.tolerance_um` default (1 µm), in mm.
pub const VALIDATION_TOL_MM: f64 = 0.001;

/// A job could not run.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct JobError(pub String);

type JobResult<T> = std::result::Result<T, JobError>;

/// One part of a job: geometry centred on its outline centroid (the engine's local origin).
#[derive(Clone, Debug)]
pub struct JobPart {
    /// Name (file stem, or `stem-01`… for several parts in one file).
    pub name: String,
    /// Original geometry, mm, centred on the outline centroid.
    pub geometry: PartGeometry,
    /// Required quantity.
    pub qty: u32,
    /// Rotational symmetry order (0 = circle, 1 = none).
    pub symmetry: u32,
    /// The mirror image equals the part up to a rotation.
    pub mirror_symmetric: bool,
    /// Priority (higher goes on the first sheets).
    pub priority: i32,
    /// Per-part rotation override (`None` = the job's rotation).
    pub rotation: Option<RotationMode>,
    /// Grain lock (only used with `features.grain`).
    pub grain: Grain,
}

impl JobPart {
    /// A part from geometry in any position: moved so that its outline centroid is the origin. `None` when
    /// the geometry has no closed outline.
    pub fn centred(
        name: String,
        geometry: &PartGeometry,
        qty: u32,
        symmetry: u32,
    ) -> Option<JobPart> {
        if geometry.islands.is_empty() {
            return None;
        }
        let c = geometry.centroid();
        let g = geometry.transform(&Affine2::translate(-c.x, -c.y))?;
        Some(JobPart {
            name,
            geometry: g,
            qty,
            symmetry,
            mirror_symmetric: false,
            priority: 0,
            rotation: None,
            grain: Grain::None,
        })
    }
}

/// Job settings (the subset of PLAN §4.6 the CLI exposes).
#[derive(Clone, Debug)]
pub struct JobSettings {
    /// Sheet size (x, y), mm.
    pub sheet: (f64, f64),
    /// Sheets available (`None` = unlimited).
    pub sheet_qty: Option<u32>,
    /// `spacing.part` (mm).
    pub spacing: f64,
    /// `spacing.edge` (mm).
    pub edge_margin: f64,
    /// `nest.rotation`.
    pub rotation: RotationMode,
    /// `nest.smart_angles`.
    pub smart_angles: bool,
    /// `nest.mirror`.
    pub mirror: bool,
    /// `nest.objective`.
    pub objective: Objective,
    /// `nest.last_sheet`.
    pub last_sheet: LastSheet,
    /// `nest.pair_min_qty` when `nest.pair_clustering` is on.
    pub pairs: Option<u32>,
    /// `nest.start_corner`.
    pub start_corner: Corner,
    /// `nest.fill_direction`.
    pub fill_dir: Axis,
    /// `validate.tolerance_um`, in mm.
    pub tolerance: f64,
}

impl Default for JobSettings {
    fn default() -> Self {
        JobSettings {
            sheet: (3000.0, 1500.0),
            sheet_qty: None,
            spacing: 2.0,
            edge_margin: 5.0,
            rotation: RotationMode::Step90,
            smart_angles: true,
            mirror: false,
            objective: Objective::FewestSheets,
            last_sheet: LastSheet::Compact,
            pairs: Some(10),
            start_corner: Corner::default(),
            fill_dir: Axis::default(),
            tolerance: VALIDATION_TOL_MM,
        }
    }
}

/// mm → µm (engine units).
pub fn um(mm: f64) -> Um {
    (mm * 1000.0).round() as Um
}

impl JobSettings {
    /// Engine margins.
    pub fn margins(&self) -> Margins {
        Margins {
            spacing: um(self.spacing),
            edge_margin: um(self.edge_margin),
            zone_margin: um(self.edge_margin),
        }
    }

    /// Validator parameters.
    pub fn validation(&self) -> ValidationParams {
        ValidationParams {
            spacing: self.spacing,
            edge_margin: self.edge_margin,
            zone_margin: self.edge_margin,
            tol: self.tolerance,
        }
    }
}

/// The engine request: item `i` is `parts[i]` (item id = index).
pub fn group_request(parts: &[JobPart], s: &JobSettings) -> GroupRequest {
    let all: Vec<usize> = (0..parts.len()).collect();
    group_request_of(1, parts, &all, s)
}

/// Prepared part shapes kept with a plan, by part index, so that the engine run and the editor share
/// the preparation work (inflating, simplifying and filling each outline with poles). Clones share it.
#[derive(Clone, Debug, Default)]
pub struct ShapeStore(Arc<Mutex<HashMap<usize, Arc<PartShapes>>>>);

impl ShapeStore {
    /// The shapes of part `i`; built anew when nothing is stored for this geometry.
    fn get(&self, i: usize, geometry: &PartGeometry) -> Arc<PartShapes> {
        let build = || Arc::new(PartShapes::new(i as u64, geometry.clone()));
        let Ok(mut map) = self.0.lock() else {
            return build();
        };
        match map.get(&i) {
            Some(s) if s.geometry == *geometry => s.clone(),
            _ => {
                let s = build();
                map.insert(i, s.clone());
                s
            }
        }
    }
}

/// The engine request for the parts `members` (indices into `parts`; item id = index), as group `group`.
pub fn group_request_of(
    group: u64,
    parts: &[JobPart],
    members: &[usize],
    s: &JobSettings,
) -> GroupRequest {
    group_request_in(&ShapeStore::default(), group, parts, members, s)
}

/// [`group_request_of`] reusing the part shapes of `store`.
pub fn group_request_in(
    store: &ShapeStore,
    group: u64,
    parts: &[JobPart],
    members: &[usize],
    s: &JobSettings,
) -> GroupRequest {
    let items = members
        .iter()
        .filter_map(|&i| parts.get(i).map(|p| (i, p)))
        .map(|(i, p)| {
            let shapes = store.get(i, &p.geometry);
            let req = AngleRequest {
                mode: p.rotation.unwrap_or(s.rotation),
                smart: s.smart_angles,
                grain: p.grain,
                symmetry: p.symmetry,
                mirror: s.mirror,
                mirror_symmetric: p.mirror_symmetric,
            };
            ItemSpec {
                id: i as u64,
                angles: AngleSet::resolve(&req, Alignment::of(&shapes)),
                shapes,
                qty_min: p.qty,
                qty_max: p.qty,
                priority: p.priority,
            }
        })
        .collect();
    let mut sheet = SheetSpec::rectangle(1, um(s.sheet.0), um(s.sheet.1));
    sheet.qty = s.sheet_qty;
    GroupRequest {
        group,
        sheets: vec![sheet],
        items,
        fixed: Vec::new(),
        cfg: NestConfig {
            margins: s.margins(),
            objective: s.objective,
            last_sheet: s.last_sheet,
            start_corner: s.start_corner,
            fill_dir: s.fill_dir,
            pair_min_qty: s.pairs,
            ..NestConfig::default()
        },
        fillers: Vec::new(),
    }
}

/// A finished run.
pub struct RunResult {
    /// Best solution.
    pub solution: Arc<Solution>,
    /// Improvement iterations.
    pub iterations: u64,
    /// Wall time, seconds.
    pub seconds: f64,
}

/// Runs the engine to the end; `on_improved` sees every better solution (the first is the constructive
/// one) with the time since the start.
pub fn run_job(
    parts: &[JobPart],
    s: &JobSettings,
    opts: RunOptions,
    mut on_improved: impl FnMut(&Solution, f64),
) -> JobResult<RunResult> {
    let t0 = Instant::now();
    let rx = run(vec![group_request(parts, s)], opts, CancelToken::new());
    let mut iterations = 0;
    for ev in rx {
        match ev {
            EngineEvent::Progress { iterations: n, .. } => iterations = n,
            EngineEvent::Improved(sol) => on_improved(&sol, t0.elapsed().as_secs_f64()),
            EngineEvent::Finished(mut sols) => {
                if sols.is_empty() {
                    return Err(JobError("the engine returned no solution".into()));
                }
                return Ok(RunResult {
                    solution: sols.swap_remove(0),
                    iterations,
                    seconds: t0.elapsed().as_secs_f64(),
                });
            }
            EngineEvent::Failed(e) => return Err(JobError(format!("nesting failed: {e}"))),
        }
    }
    Err(JobError("the engine stopped without a result".into()))
}

fn flatten(p: &Placement, out: &mut Vec<(usize, Affine2)>) {
    out.push((p.item as usize, p.pose.affine()));
    for c in &p.children {
        flatten(c, out);
    }
}

/// Every placed part of a sheet as (part index, part → sheet transform in mm).
pub fn sheet_parts(sheet: &SheetLayout) -> Vec<(usize, Affine2)> {
    let mut out = Vec::with_capacity(sheet.placements.len());
    for p in &sheet.placements {
        flatten(p, &mut out);
    }
    out
}

/// Exact validation of a group's sheets with the original geometry (PLAN §10.1). Every part of `parts`
/// counts as required; see [`validate_members`] for one group of a multi-group job.
pub fn validate_group(parts: &[JobPart], s: &JobSettings, g: &GroupSolution) -> ValidationReport {
    let all: Vec<usize> = (0..parts.len()).collect();
    validate_members(parts, &all, s, g)
}

/// Exact validation of a group's sheets; only the parts in `members` are required.
pub fn validate_members(
    parts: &[JobPart],
    members: &[usize],
    s: &JobSettings,
    g: &GroupSolution,
) -> ValidationReport {
    let geoms: Vec<PartGeometry> = parts.iter().map(|p| p.geometry.clone()).collect();
    let sheets: Vec<ValidationSheet> = g
        .sheets
        .iter()
        .map(|sh| {
            let mut vs = ValidationSheet::rectangle(s.sheet.0, s.sheet.1);
            vs.repeat = sh.repeat;
            vs.placements = sheet_parts(sh)
                .into_iter()
                .map(|(item, transform)| ValidationPlacement {
                    item,
                    transform,
                    host: None,
                })
                .collect();
            vs
        })
        .collect();
    let mut required = vec![0u64; parts.len()];
    for &m in members {
        if let (Some(r), Some(p)) = (required.get_mut(m), parts.get(m)) {
            *r = u64::from(p.qty);
        }
    }
    validate(&geoms, &sheets, &required, &s.validation())
}

/// Plain-language reason for unplaced parts.
pub fn reason_text(r: &UnplacedReason) -> String {
    match r {
        UnplacedReason::TooLargeForAnySheet => "too large for the sheet".into(),
        UnplacedReason::NeedsForbiddenRotation { angle } => format!(
            "fits only at {:.0}°, which the rotation setting does not allow",
            f64::from(*angle) / 1000.0
        ),
        UnplacedReason::NoSheetsLeft => "no sheets left".into(),
        UnplacedReason::SearchEnded => "no room found before the search ended".into(),
    }
}

/// Parses a sheet size such as `3000x1500` (x by y, mm).
pub fn parse_size(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s
        .split_once(['x', 'X', '*', '×'])
        .ok_or_else(|| format!("expected WIDTHxHEIGHT in mm, e.g. 3000x1500, got {s:?}"))?;
    let w: f64 = a.trim().parse().map_err(|_| format!("bad width {a:?}"))?;
    let h: f64 = b.trim().parse().map_err(|_| format!("bad height {b:?}"))?;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w <= 100_000.0 && h <= 100_000.0) {
        return Err(format!("sheet size out of range: {s:?}"));
    }
    Ok((w, h))
}

/// Parses `nest.rotation`: `none`, `step90`, `step10`, `step5`, `step1` or `custom:<degrees>`.
pub fn parse_rotation(s: &str) -> Result<RotationMode, String> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "none" | "0" => RotationMode::None,
        "step90" | "90" => RotationMode::Step90,
        "step10" | "10" => RotationMode::Step10,
        "step5" | "5" => RotationMode::Step5,
        "step1" | "1" => RotationMode::Step1,
        other => {
            let deg = other
                .strip_prefix("custom:")
                .and_then(|d| d.parse::<f64>().ok())
                .filter(|d| d.is_finite() && *d >= 0.001 && *d <= 360.0)
                .ok_or_else(|| {
                    format!(
                        "rotation must be none, step90, step10, step5, step1 or custom:<degrees>, got {s:?}"
                    )
                })?;
            RotationMode::Custom((deg * 1000.0).round() as i32)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_geom::{Contour, Island, P2};

    #[test]
    fn requests_of_one_store_share_their_part_shapes() {
        let geometry = |side: f64| PartGeometry {
            islands: vec![Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(side, 0.0),
                    P2::new(side, side),
                    P2::new(0.0, side),
                ]),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        };
        let mut parts: Vec<JobPart> = JobPart::centred("a".into(), &geometry(100.0), 1, 4)
            .into_iter()
            .collect();
        let store = ShapeStore::default();
        let s = JobSettings::default();
        let shapes = |parts: &[JobPart]| {
            group_request_in(&store, 1, parts, &[0], &s).items[0]
                .shapes
                .clone()
        };
        let first = shapes(&parts);
        assert!(Arc::ptr_eq(&first, &shapes(&parts)));
        // another part at the same index gets shapes of its own
        parts[0].geometry = geometry(50.0);
        let other = shapes(&parts);
        assert!(!Arc::ptr_eq(&first, &other));
        assert_eq!(other.geometry, parts[0].geometry);
    }

    #[test]
    fn parses_sizes_and_rotations() {
        assert_eq!(parse_size("3000x1500"), Ok((3000.0, 1500.0)));
        assert_eq!(parse_size("1250 × 2500"), Ok((1250.0, 2500.0)));
        assert!(parse_size("3000").is_err());
        assert!(parse_size("-1x5").is_err());
        assert!(parse_size("nanx5").is_err());
        assert_eq!(parse_rotation("step90"), Ok(RotationMode::Step90));
        assert_eq!(parse_rotation("NONE"), Ok(RotationMode::None));
        assert_eq!(
            parse_rotation("custom:15"),
            Ok(RotationMode::Custom(15_000))
        );
        assert!(parse_rotation("custom:0").is_err());
        assert!(parse_rotation("sideways").is_err());
    }
}
