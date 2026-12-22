//! Gap filling for a job (PLAN §9.1): which filler parts suit each material group, their limits, and the
//! run after nesting.
//!
//! Filler parts are appended to [`NestPlan::parts`] after the job items. Inside a solution their item id is
//! `FILLER_ID_BASE + k`, so adding or removing job rows never renumbers them; [`NestPlan::resolve`] turns
//! the ids into indices into `parts` for validation, rendering and export. The filler parts a layout uses
//! are kept in [`Job::filled`], so undo, saving and reloading carry their geometry.

use crate::job::JobPart;
use crate::library::Material;
use crate::project::{GrainChoice, Job, NestPlan};
use crate::settings::{AppSettings, FillModeChoice, FillSelection, Rotation};
use nest_engine::angles::{Alignment, AngleRequest, AngleSet, Grain};
use nest_engine::filler::{FillOptions, FillerSpec, NothingFilled, fill, remove_filler};
use nest_engine::model::{FILLER_ID_BASE, LastSheet};
use nest_engine::optimize::CancelToken;
use nest_engine::problem::{EngineError, GroupRequest};
use nest_engine::shapes::PartShapes;
use nest_engine::solution::Solution;
use nest_geom::{PartGeometry, Um};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A library part marked as filler, resolved for filling.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FillerPart {
    /// Library part id.
    pub id: String,
    /// Name.
    pub name: String,
    /// Geometry, centred on its outline centroid.
    pub geometry: Arc<PartGeometry>,
    /// Rotational symmetry order.
    pub symmetry: u32,
    /// Mirror image equals the part up to rotation.
    pub mirror_symmetric: bool,
    /// The part's own rotation override.
    pub rotation: Option<Rotation>,
    /// The part's grain lock (used only with `features.grain`).
    pub grain: GrainChoice,
    /// Mirroring allowed for this part.
    pub mirror: bool,
    /// Off = paused.
    pub active: bool,
    /// Higher is placed first.
    pub priority: i32,
    /// Limit on one physical sheet.
    pub max_per_sheet: Option<u32>,
    /// Limit on the whole job.
    pub max_per_job: Option<u32>,
    /// How many the shop still wants.
    pub needed: Option<u32>,
    /// Material labels or names it may be cut from; empty = any.
    pub materials: Vec<String>,
}

impl FillerPart {
    /// An active filler with no limits. `None` when the geometry has no closed outline.
    pub fn new(id: &str, name: &str, geometry: &PartGeometry) -> Option<FillerPart> {
        let p = JobPart::centred(name.to_string(), geometry, 1, 1)?;
        Some(FillerPart {
            id: id.to_string(),
            name: name.to_string(),
            geometry: Arc::new(p.geometry),
            symmetry: 1,
            mirror_symmetric: false,
            rotation: None,
            grain: GrainChoice::None,
            mirror: true,
            active: true,
            priority: 0,
            max_per_sheet: None,
            max_per_job: None,
            needed: None,
            materials: Vec::new(),
        })
    }

    /// Whether the part may be cut from a material.
    pub fn suits(&self, label: &str, material: &Material) -> bool {
        self.materials.is_empty()
            || self
                .materials
                .iter()
                .any(|m| m == label || *m == material.label() || *m == material.name)
    }
}

/// This job's choice about one filler part (`job_fillers`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct FillerChoice {
    /// Ticked for this job.
    pub enabled: bool,
    /// Replaces the part's limit per sheet.
    pub max_per_sheet: Option<u32>,
    /// Replaces the part's limit per job (never above "still needed").
    pub max_per_job: Option<u32>,
}

impl Default for FillerChoice {
    fn default() -> Self {
        FillerChoice {
            enabled: true,
            max_per_sheet: None,
            max_per_job: None,
        }
    }
}

/// The job's Filler panel (§9.1.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct JobFill {
    /// The switch is off for this job.
    pub off: bool,
    /// `filler.mode` for this job (`None` = from the settings).
    pub mode: Option<FillModeChoice>,
    /// Ticks and limits by library part id.
    pub parts: BTreeMap<String, FillerChoice>,
}

/// The fillers of a plan.
#[derive(Clone, Debug)]
pub struct PlanFill {
    /// Index in [`NestPlan::parts`] of the first filler.
    pub first: usize,
    /// Filler parts (index `i` is plan part `first + i`), limits already resolved.
    pub parts: Vec<FillerPart>,
    /// How to fill.
    pub options: FillOptions,
    /// `filler.min_remnant_*`, µm.
    pub min_remnant: (Um, Um),
}

/// What a filling run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FillSummary {
    /// Pieces added per filler part (id, name, count), in library order, counting repeated sheets.
    pub added: Vec<(String, String, u64)>,
    /// The time limit or Stop ended the run early.
    pub stopped_early: bool,
    /// Why nothing was added.
    pub nothing: Option<NothingAdded>,
}

impl FillSummary {
    /// All pieces added.
    pub fn total(&self) -> u64 {
        self.added.iter().map(|a| a.2).sum()
    }
}

/// Why nothing was added (§9.1.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NothingAdded {
    /// No active, ticked filler part.
    NoActiveFiller,
    /// None may be cut from these materials.
    NoneForMaterial,
    /// Every limit is reached.
    LimitsReached,
    /// No gap is large enough.
    NoGap,
}

impl NestPlan {
    /// Adds the job's filler parts. Does nothing (and leaves the plan as before) when the feature or the
    /// job's switch is off (R1). Call once, right after [`Job::plan`].
    pub fn add_fillers(&mut self, job: &Job, s: &AppSettings, library: &[FillerPart]) {
        if !s.features.filler || job.fill.off {
            return;
        }
        // replace the fillers of an earlier run
        if let Some(old) = self.filler.take() {
            self.parts.truncate(old.first);
        }
        let f = &s.filler;
        let chosen_only = f.selection == FillSelection::Chosen;
        let mut parts = Vec::new();
        for p in library {
            let choice = job.fill.parts.get(&p.id);
            let ticked = choice.map_or(!chosen_only, |c| c.enabled);
            if !p.active || !ticked {
                continue;
            }
            let mut p = p.clone();
            if let Some(c) = choice {
                p.max_per_sheet = c.max_per_sheet.or(p.max_per_sheet);
                p.max_per_job = c.max_per_job.or(p.max_per_job);
            }
            if f.respect_stock
                && let Some(n) = p.needed
            {
                p.max_per_job = Some(p.max_per_job.map_or(n, |m| m.min(n)));
            }
            parts.push(p);
        }
        self.attach_fillers(job, s, parts);
    }

    /// [`NestPlan::add_fillers`] for a layout that keeps some of its filler pieces: the parts they refer
    /// to (`keep`, in the order of their ids) stay in front. A kept part that may not be placed any more
    /// gets a limit of zero.
    pub fn add_fillers_keeping(
        &mut self,
        job: &Job,
        s: &AppSettings,
        library: &[FillerPart],
        keep: &[FillerPart],
    ) {
        self.add_fillers(job, s, library);
        if keep.is_empty() {
            return;
        }
        let mut fresh = match self.filler.take() {
            Some(old) => {
                self.parts.truncate(old.first);
                old.parts
            }
            None => Vec::new(),
        };
        let mut parts: Vec<FillerPart> = keep
            .iter()
            .map(|k| {
                match fresh
                    .iter()
                    .position(|n| n.id == k.id && n.geometry == k.geometry)
                {
                    Some(i) => fresh.remove(i),
                    None => FillerPart {
                        max_per_job: Some(0),
                        ..k.clone()
                    },
                }
            })
            .collect();
        parts.append(&mut fresh);
        self.attach_fillers(job, s, parts);
    }

    /// Appends already resolved filler parts (their limits applied), e.g. the ones a saved layout uses.
    pub(crate) fn attach_fillers(&mut self, job: &Job, s: &AppSettings, parts: Vec<FillerPart>) {
        let f = &s.filler;
        let first = self.parts.len();
        for p in &parts {
            self.parts.push(JobPart {
                name: p.name.clone(),
                geometry: (*p.geometry).clone(),
                qty: 0,
                symmetry: p.symmetry,
                mirror_symmetric: p.mirror_symmetric,
                priority: p.priority,
                rotation: p.rotation.map(|r| r.mode(job.rotation_custom_deg)),
                grain: if s.features.grain {
                    p.grain.engine()
                } else {
                    Grain::None
                },
            });
        }
        // while filling is on, the last sheet is compacted and then filled like the others (§8.7)
        for g in &mut self.groups {
            if g.settings.last_sheet == LastSheet::Compact {
                g.settings.last_sheet = LastSheet::Fill;
            }
        }
        let mm = |v: f64| (v.clamp(0.0, 1e6) * 1000.0).round() as Um;
        self.filler = Some(PlanFill {
            first,
            parts,
            options: FillOptions {
                mode: job.fill.mode.unwrap_or(f.mode).engine(),
                distribution: f.distribution.engine(),
                time_limit: (f.time_limit_s > 0)
                    .then(|| Duration::from_secs(u64::from(f.time_limit_s))),
                sheets: None,
            },
            min_remnant: (mm(f.min_remnant_w_mm), mm(f.min_remnant_l_mm)),
        });
    }

    /// Number of parts that are job items (the fillers come after them).
    pub fn job_part_count(&self) -> usize {
        self.filler.as_ref().map_or(self.parts.len(), |f| f.first)
    }

    /// The engine request of a group with the fillers that suit its material; `used` is what earlier
    /// groups have already taken of each job limit.
    fn fill_request(&self, k: usize, used: &[u64]) -> Option<GroupRequest> {
        let fill = self.filler.as_ref()?;
        let group = self.groups.get(k)?;
        let mut req = self.requests().into_iter().nth(k)?;
        req.cfg.min_remnant = fill.min_remnant;
        req.fillers = fill
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.suits(&group.material_label, &group.material))
            .map(|(i, p)| {
                let index = fill.first + i;
                let id = FILLER_ID_BASE + i as u64;
                let shapes = Arc::new(PartShapes::new(
                    FILLER_ID_BASE + i as u64,
                    (*p.geometry).clone(),
                ));
                let angles = AngleSet::resolve(
                    &AngleRequest {
                        mode: self.parts[index]
                            .rotation
                            .unwrap_or(group.settings.rotation),
                        smart: group.settings.smart_angles,
                        grain: self.parts[index].grain,
                        symmetry: p.symmetry,
                        mirror: group.settings.mirror && p.mirror,
                        mirror_symmetric: p.mirror_symmetric,
                    },
                    Alignment::of(&shapes),
                );
                FillerSpec {
                    id,
                    shapes,
                    angles,
                    priority: p.priority,
                    max_per_sheet: p.max_per_sheet,
                    max_total: p
                        .max_per_job
                        .map(|m| m.saturating_sub(u32::try_from(used[i]).unwrap_or(u32::MAX))),
                }
            })
            .collect();
        Some(req)
    }

    /// The solution with filler ids turned into indices into [`NestPlan::parts`].
    pub fn resolve(&self, sol: &Solution) -> Solution {
        let mut out = sol.clone();
        if let Some(f) = &self.filler {
            for g in &mut out.groups {
                for sh in &mut g.sheets {
                    for p in &mut sh.placements {
                        if let Some(i) = slot(p.item) {
                            p.item = (f.first + i) as u64;
                        }
                    }
                }
            }
        }
        out
    }

    /// Fills the gaps of a finished solution. `only` limits it to some layouts of one group. Fillers
    /// already there stay; use [`NestPlan::remove_fillers`] first to start again.
    pub fn fill(
        &self,
        sol: &Solution,
        only: Option<(u64, &[usize])>,
        cancel: &CancelToken,
    ) -> Result<(Solution, FillSummary), EngineError> {
        let mut out = sol.clone();
        let mut summary = FillSummary::default();
        let Some(fill_plan) = self.filler.as_ref().filter(|f| !f.parts.is_empty()) else {
            summary.nothing = Some(NothingAdded::NoActiveFiller);
            return Ok((out, summary));
        };
        let n = fill_plan.parts.len();
        summary.added = fill_plan
            .parts
            .iter()
            .map(|p| (p.id.clone(), p.name.clone(), 0))
            .collect();
        // pieces already in the solution count against the job limits of every group
        let mut used = vec![0u64; n];
        for g in &sol.groups {
            for sh in &g.sheets {
                for p in sh.placements.iter().filter(|p| p.filler) {
                    if let Some(u) = slot(p.item).and_then(|i| used.get_mut(i)) {
                        *u += u64::from(sh.repeat);
                    }
                }
            }
        }
        let deadline = fill_plan.options.time_limit.map(|t| Instant::now() + t);
        let (mut suited, mut room) = (false, false);
        for g in &mut out.groups {
            if only.is_some_and(|(id, _)| id != g.group) {
                continue;
            }
            let Some(k) = self.groups.iter().position(|p| p.group == g.group) else {
                continue;
            };
            // the engine counts this group's own fillers itself
            let mut elsewhere = used.clone();
            for sh in &g.sheets {
                for p in sh.placements.iter().filter(|p| p.filler) {
                    if let Some(u) = slot(p.item).and_then(|i| elsewhere.get_mut(i)) {
                        *u = u.saturating_sub(u64::from(sh.repeat));
                    }
                }
            }
            let Some(req) = self.fill_request(k, &elsewhere) else {
                continue;
            };
            if req.fillers.is_empty() {
                continue;
            }
            suited = true;
            let mut options = fill_plan.options.clone();
            options.sheets = only.map(|(_, s)| s.to_vec());
            options.time_limit = deadline.map(|d| d.saturating_duration_since(Instant::now()));
            let (filled, report) = fill(g, &req, &options, cancel)?;
            *g = filled;
            for (id, count) in report.added {
                if let Some(i) = slot(id).filter(|i| *i < n) {
                    used[i] += count;
                    summary.added[i].2 += count;
                }
            }
            room |= report.nothing != Some(NothingFilled::LimitsReached);
            summary.stopped_early |= report.stopped_early;
            if report.stopped_early {
                break;
            }
        }
        if summary.total() == 0 {
            summary.nothing = Some(if !suited {
                NothingAdded::NoneForMaterial
            } else if room {
                NothingAdded::NoGap
            } else {
                NothingAdded::LimitsReached
            });
        }
        Ok((out, summary))
    }

    /// Removes filler parts (§9.1.4 *Remove filler*, and before Improve with `keep_locked`).
    pub fn remove_fillers(
        &self,
        sol: &Solution,
        only: Option<(u64, &[usize])>,
        keep_locked: bool,
    ) -> Solution {
        let mut out = sol.clone();
        for g in &mut out.groups {
            if only.is_some_and(|(id, _)| id != g.group) {
                continue;
            }
            let Some(k) = self.groups.iter().position(|p| p.group == g.group) else {
                continue;
            };
            let none = vec![0; self.filler.as_ref().map_or(0, |f| f.parts.len())];
            if let Some(req) = self.fill_request(k, &none) {
                *g = remove_filler(g, &req, keep_locked, only.map(|o| o.1));
            }
        }
        out
    }
}

/// The filler number of a solution item id.
fn slot(item: u64) -> Option<usize> {
    item.checked_sub(FILLER_ID_BASE).map(|i| i as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::SheetSize;
    use crate::project::{ExportOptions, JobItem, export, placed_counts};
    use nest_engine::engine::{EngineEvent, run};
    use nest_engine::optimize::Limits;
    use nest_geom::{Contour, Island, P2};

    fn rect(w: f64, h: f64) -> PartGeometry {
        PartGeometry {
            islands: vec![Island {
                outer: Contour::polygon(&[
                    P2::new(0.0, 0.0),
                    P2::new(w, 0.0),
                    P2::new(w, h),
                    P2::new(0.0, h),
                ]),
                holes: Vec::new(),
            }],
            ..PartGeometry::default()
        }
    }

    fn setup() -> (AppSettings, Job) {
        let mut s = AppSettings::default();
        s.features.filler = true;
        let mut j = Job::new(&s);
        j.sheet = SheetSize {
            length_mm: 1000.0,
            width_mm: 500.0,
        };
        let u = j.next_uid();
        j.items
            .push(JobItem::new(u, "plate", "a.dxf", &rect(300.0, 200.0), 3, 2, true).unwrap());
        let u = j.next_uid();
        let mut b = JobItem::new(u, "side", "b.dxf", &rect(200.0, 200.0), 1, 4, true).unwrap();
        b.material = Some("Aluminium 2 mm".into());
        j.items.push(b);
        j.seed = Some(7);
        (s, j)
    }

    fn solve(plan: &NestPlan) -> Solution {
        let mut opts = plan.opts;
        opts.limits = Limits {
            time: None,
            iterations: Some(20),
        };
        opts.threads = 1;
        for ev in run(plan.requests(), opts, CancelToken::new()) {
            if let EngineEvent::Finished(mut s) = ev {
                return (*s.swap_remove(0)).clone();
            }
        }
        panic!("no result");
    }

    fn washer() -> FillerPart {
        FillerPart::new("w", "washer", &rect(40.0, 40.0)).unwrap()
    }

    #[test]
    fn flag_off_changes_nothing() {
        let (mut s, j) = setup();
        s.features.filler = false;
        let mut plan = j.plan(&s);
        plan.add_fillers(&j, &s, &[washer()]);
        assert!(plan.filler.is_none());
        assert_eq!(plan.parts.len(), 2);
        assert_eq!(plan.groups[0].settings.last_sheet, LastSheet::Compact);
    }

    #[test]
    fn limits_span_materials_and_export_lists_fillers_apart() {
        let (s, j) = setup();
        let mut w = washer();
        w.max_per_job = Some(30);
        w.needed = Some(12);
        let mut plan = j.plan(&s);
        plan.add_fillers(&j, &s, &[w]);
        assert_eq!(plan.job_part_count(), 2);
        let sol = solve(&plan);
        let (full, sum) = plan.fill(&sol, None, &CancelToken::new()).unwrap();
        // "still needed" wins over the job limit, across both materials
        assert_eq!(sum.total(), 12);
        assert_eq!(placed_counts(&full, 2), vec![3, 1]);
        let reports = plan.validate(&full);
        assert!(reports.iter().all(|r| r.is_valid()), "{reports:?}");
        let (again, sum) = plan.fill(&full, None, &CancelToken::new()).unwrap();
        assert_eq!(sum.nothing, Some(NothingAdded::LimitsReached));
        assert_eq!(again, full);
        assert_eq!(plan.remove_fillers(&full, None, true), sol);

        let dir = std::env::temp_dir().join(format!("nest-core-filler-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let o = ExportOptions::from_settings(&s, dir.clone());
        export(&j, &plan, &full, &reports, true, &o).unwrap();
        let csv = std::fs::read_to_string(dir.join("job_manifest.csv")).unwrap();
        let (jobs, fillers) = csv.split_once("Filler").unwrap();
        assert!(
            !jobs.contains("washer") && fillers.contains("washer"),
            "{csv}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn materials_ticks_and_selection() {
        let (mut s, mut j) = setup();
        let fill_with = |s: &AppSettings, j: &Job, parts: &[FillerPart]| {
            let mut plan = j.plan(s);
            plan.add_fillers(j, s, parts);
            let sol = solve(&plan);
            plan.fill(&sol, None, &CancelToken::new()).unwrap()
        };
        let mut w = washer();
        w.materials = vec!["Aluminium 2 mm".into()];
        let (sol, sum) = fill_with(&s, &j, &[w.clone()]);
        assert!(sum.total() > 0);
        assert_eq!(sol.groups[0].stats.filler_placed, 0);
        assert_eq!(sol.groups[1].stats.filler_placed, sum.total());

        w.materials = vec!["Brass".into()];
        assert_eq!(
            fill_with(&s, &j, &[w]).1.nothing,
            Some(NothingAdded::NoneForMaterial)
        );

        s.filler.selection = FillSelection::Chosen;
        assert_eq!(
            fill_with(&s, &j, &[washer()]).1.nothing,
            Some(NothingAdded::NoActiveFiller)
        );
        j.fill.parts.insert("w".into(), FillerChoice::default());
        assert!(fill_with(&s, &j, &[washer()]).1.total() > 0);
        j.fill.off = true;
        assert_eq!(
            fill_with(&s, &j, &[washer()]).1.nothing,
            Some(NothingAdded::NoActiveFiller)
        );
    }
}
