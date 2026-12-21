//! Gap filler (PLAN §9.1.5): small parts are added into the free space of an already finished nest.
//!
//! [`fill`] is a separate step after nesting. Job parts and locked parts are fixed obstacles, so it cannot
//! change the sheet count, the job layout or the unplaced list. Sheets are filled first to last, and each
//! filler scans the fill area in bottom-left order. A position that collides for a shape stays colliding
//! (parts are only added), so every candidate is looked at once per filler.

use crate::collide::LayoutIndex;
use crate::engine::DEFAULT_CACHE_BYTES;
use crate::model::{Axis, Corner, ItemId, LastSheet, Placement, SheetSpec};
use crate::optimize::CancelToken;
use crate::place::{Frame, PoseShape, SheetState};
use crate::problem::{EngineError, GroupRequest};
use crate::shapes::{PartShapes, ShapeCache};
use crate::solution::{GroupSolution, SheetLayout};
use crate::{angles::AngleSet, collide::Container};
use nest_geom::orig::BBox;
use nest_geom::{Pose, Um};
use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Finest and coarsest step of the position scan, µm.
const MIN_STEP: Um = 1_000;
const MAX_STEP: Um = 25_000;
/// Most grid positions of one scan (the step grows on very large sheets).
const MAX_GRID: i64 = 1_500_000;
/// Items with more poses than this only try the 15° multiples and off-grid angles.
const MANY_POSES: usize = 36;
/// Candidates between two looks at the clock and the cancel flag.
const CHECK_EVERY: u32 = 64;

/// One part that may be used to fill gaps.
#[derive(Clone, Debug)]
pub struct FillerSpec {
    /// Id written to [`Placement::item`]; must differ from every job item id of the group.
    pub id: ItemId,
    /// Original geometry and collision shapes (local origin = outline centroid).
    pub shapes: Arc<PartShapes>,
    /// Allowed angles.
    pub angles: AngleSet,
    /// Higher is placed first.
    pub priority: i32,
    /// Limit on one physical sheet.
    pub max_per_sheet: Option<u32>,
    /// Limit on the whole group, counting repeated sheets ("still needed" is folded in by the caller).
    pub max_total: Option<u32>,
}

/// `filler.mode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillMode {
    /// Keep the useful remnant beyond the used length clean.
    #[default]
    DeadZones,
    /// Fit as many as possible.
    AllFreeSpace,
}

/// `filler.distribution`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Distribution {
    /// Finish the highest priority first.
    #[default]
    ByPriority,
    /// Take turns, so every filler gets a share.
    Balanced,
}

/// Settings of one filling run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FillOptions {
    /// Which free space to use.
    pub mode: FillMode,
    /// How fillers share the space.
    pub distribution: Distribution,
    /// `filler.time_limit_s`; what is placed by then is kept.
    pub time_limit: Option<Duration>,
    /// Layouts to fill (indices into [`GroupSolution::sheets`]); `None` = all.
    pub sheets: Option<Vec<usize>>,
}

impl Default for FillOptions {
    fn default() -> Self {
        FillOptions {
            mode: FillMode::default(),
            distribution: Distribution::default(),
            time_limit: Some(Duration::from_secs(10)),
            sheets: None,
        }
    }
}

/// Why nothing was added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NothingFilled {
    /// No filler part was given.
    NoFillers,
    /// Every limit is already reached.
    LimitsReached,
    /// No gap is large enough.
    NoGap,
}

/// What a filling run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FillReport {
    /// Pieces added per filler id, counting repeated sheets (in the order of the request).
    pub added: Vec<(ItemId, u64)>,
    /// The time limit or the cancel flag ended the run early.
    pub stopped_early: bool,
    /// Set when `added` is all zero.
    pub nothing: Option<NothingFilled>,
}

impl FillReport {
    /// All pieces added.
    pub fn total(&self) -> u64 {
        self.added.iter().map(|a| a.1).sum()
    }
}

/// A position in frame coordinates: near edge along the fill axis, then along the other axis.
type Pos = (Um, Um);

/// Bottom-left scan of one filler over one sheet.
struct Scan {
    filler: usize,
    poses: Vec<PoseShape>,
    /// Positions touching placed shapes, smallest first.
    near: BinaryHeap<Reverse<Pos>>,
    /// Next grid position.
    grid: (i64, i64),
    step: Um,
    fill_len: Um,
    cross_len: Um,
    done: bool,
}

impl Scan {
    fn grid_pos(&self) -> Option<Pos> {
        let f = 1 + self.grid.0 * self.step;
        let g = 1 + self.grid.1 * self.step;
        (f < self.fill_len).then_some((f, g))
    }

    fn advance_grid(&mut self) {
        self.grid.1 += 1;
        if 1 + self.grid.1 * self.step >= self.cross_len {
            self.grid = (self.grid.0 + 1, 0);
        }
    }

    /// The next candidate position in bottom-left order.
    fn next(&mut self) -> Option<Pos> {
        let grid = self.grid_pos();
        let near = self.near.peek().map(|r| r.0);
        match (near, grid) {
            (Some(n), Some(g)) if n <= g => {
                self.near.pop();
                Some(n)
            }
            (_, Some(g)) => {
                self.advance_grid();
                Some(g)
            }
            (Some(n), None) => {
                self.near.pop();
                Some(n)
            }
            (None, None) => None,
        }
    }

    /// Adds the positions that touch a placed rectangle (beside and above, aligned with either edge).
    fn around(&mut self, frame: Frame, c: &nest_geom::IRect, r: &nest_geom::IRect) {
        let (fnear, ffar) = frame.fill_span(r, c);
        let (cnear, cfar) = frame.cross_span(r, c);
        let Some(first) = self.poses.first() else {
            return;
        };
        let sf = frame.fill_len(&first.shape.bbox);
        let sc = frame.cross_len(&first.shape.bbox);
        for (f, g) in [
            (ffar + 1, cnear),
            (ffar + 1, cfar - sc),
            (fnear, cfar + 1),
            (ffar - sf, cfar + 1),
            (fnear, cnear - sc - 1),
            (fnear - sf - 1, cnear),
        ] {
            let p = (f.max(1), g.max(1));
            if p.0 < self.fill_len && p.1 < self.cross_len {
                self.near.push(Reverse(p));
            }
        }
    }
}

/// How many more of each filler may still be placed.
struct Budget {
    /// Pieces used per filler in the whole group (with repeats).
    total: Vec<u64>,
    /// Pieces per filler on the current layout (one physical sheet).
    sheet: Vec<u32>,
}

impl Budget {
    fn allows(&self, f: &FillerSpec, i: usize, repeat: u32) -> bool {
        f.max_per_sheet.is_none_or(|m| self.sheet[i] < m)
            && f.max_total
                .is_none_or(|m| self.total[i] + u64::from(repeat) <= u64::from(m))
    }
}

fn flatten<'a>(list: &'a [Placement], out: &mut Vec<&'a Placement>) {
    for p in list {
        out.push(p);
        flatten(&p.children, out);
    }
}

fn mm(v: Um) -> f64 {
    v as f64 / 1000.0
}

/// Removes filler parts from a solution (all of them, or only the unlocked ones), keeping the job parts.
/// `sheets` limits it to some layouts.
pub fn remove_filler(
    solution: &GroupSolution,
    req: &GroupRequest,
    keep_locked: bool,
    sheets: Option<&[usize]>,
) -> GroupSolution {
    let mut out = solution.clone();
    for (i, sh) in out.sheets.iter_mut().enumerate() {
        if sheets.is_some_and(|s| !s.contains(&i)) {
            continue;
        }
        sh.placements
            .retain(|p| !p.filler || (keep_locked && p.locked));
    }
    let changed: Vec<usize> = (0..out.sheets.len())
        .filter(|&i| out.sheets[i].placements.len() != solution.sheets[i].placements.len())
        .collect();
    refresh(&mut out, solution, req, &changed);
    out
}

/// Fills the gaps of a finished group (PLAN §9.1.5). Filler parts already in the solution stay and count
/// against the limits; call [`remove_filler`] first to start again. The same input gives the same result
/// unless the time limit is reached.
pub fn fill(
    solution: &GroupSolution,
    req: &GroupRequest,
    opts: &FillOptions,
    cancel: &CancelToken,
) -> Result<(GroupSolution, FillReport), EngineError> {
    let t0 = Instant::now();
    // a cache of its own: keys are only unique within one request
    let cache = ShapeCache::new(DEFAULT_CACHE_BYTES);
    let deadline = opts.time_limit.map(|d| t0 + d);
    let stop = || cancel.is_cancelled() || deadline.is_some_and(|d| Instant::now() >= d);
    let spacing = req.cfg.margins.spacing;
    let frame = Frame {
        corner: req.cfg.start_corner,
        fill: req.cfg.fill_dir,
    };
    let fillers = &req.fillers;
    let mut report = FillReport {
        added: fillers.iter().map(|f| (f.id, 0)).collect(),
        ..FillReport::default()
    };
    if fillers.is_empty() {
        report.nothing = Some(NothingFilled::NoFillers);
        return Ok((solution.clone(), report));
    }
    // priority, then area, then id
    let mut order: Vec<usize> = (0..fillers.len()).collect();
    order.sort_by(|&a, &b| {
        let (x, y) = (&fillers[a], &fillers[b]);
        y.priority
            .cmp(&x.priority)
            .then(y.shapes.net_area.total_cmp(&x.shapes.net_area))
            .then(x.id.cmp(&y.id))
    });
    // collision shapes of every pose, once
    let mut poses: Vec<Vec<PoseShape>> = Vec::with_capacity(fillers.len());
    for f in fillers {
        let many = f.angles.len() > MANY_POSES;
        let list = f
            .angles
            .poses()
            .filter(|(a, _)| !many || a % 15_000 == 0 || a % 1_000 != 0)
            .map(|(angle, mirror)| {
                Ok(PoseShape {
                    angle,
                    mirror,
                    shape: cache.get(&f.shapes, angle, mirror, spacing)?,
                })
            })
            .collect::<Result<Vec<_>, EngineError>>()?;
        poses.push(list);
    }
    let mut budget = Budget {
        total: vec![0; fillers.len()],
        sheet: vec![0; fillers.len()],
    };
    for sh in &solution.sheets {
        let mut all = Vec::new();
        flatten(&sh.placements, &mut all);
        for p in all.iter().filter(|p| p.filler) {
            if let Some(i) = fillers.iter().position(|f| f.id == p.item) {
                budget.total[i] += u64::from(sh.repeat);
            }
        }
    }
    let mut out = solution.clone();
    let mut changed = Vec::new();
    let mut had_room = false;
    let n = out.sheets.len();
    'sheets: for si in 0..n {
        if opts.sheets.as_ref().is_some_and(|s| !s.contains(&si)) {
            continue;
        }
        // `compact` and `none` keep the last sheet free of filler (§8.7)
        if req.cfg.last_sheet != LastSheet::Fill && si + 1 == n && out.sheets[si].repeat == 1 {
            continue;
        }
        let repeat = out.sheets[si].repeat;
        budget.sheet.iter_mut().for_each(|c| *c = 0);
        let mut all = Vec::new();
        flatten(&out.sheets[si].placements, &mut all);
        for p in all.iter().filter(|p| p.filler) {
            if let Some(i) = fillers.iter().position(|f| f.id == p.item) {
                budget.sheet[i] += 1;
            }
        }
        if !(0..fillers.len()).any(|i| budget.allows(&fillers[i], i, repeat)) {
            continue;
        }
        had_room = true;
        let Some(spec) = req.sheets.iter().find(|s| s.id == out.sheets[si].spec) else {
            return Err(EngineError::UnknownSheet(out.sheets[si].spec));
        };
        let mut state = sheet_state(&all, spec, req, opts.mode, frame, &cache)?;
        let c = state.index.container().bbox();
        if c.is_empty() {
            continue;
        }
        let placed_boxes: Vec<nest_geom::IRect> = state
            .index
            .keys()
            .filter_map(|k| state.index.get(k).map(|(s, at)| s.bbox.offset(at.x, at.y)))
            .collect();
        let mut scans: Vec<Scan> = order
            .iter()
            .map(|&i| {
                let fill_len = frame.fill_len(&c);
                let cross_len = frame.cross_len(&c);
                let mut s = Scan {
                    filler: i,
                    poses: poses[i]
                        .iter()
                        .filter(|p| {
                            p.shape.bbox.width() < c.width() && p.shape.bbox.height() < c.height()
                        })
                        .cloned()
                        .collect(),
                    near: BinaryHeap::new(),
                    grid: (0, 0),
                    step: scan_step(&poses[i], fill_len, cross_len),
                    fill_len,
                    cross_len,
                    done: false,
                };
                for r in &placed_boxes {
                    s.around(frame, &c, r);
                }
                s.done = s.poses.is_empty();
                s
            })
            .collect();
        let mut added: Vec<Placement> = Vec::new();
        let mut ticks = 0u32;
        loop {
            let mut progressed = false;
            for k in 0..scans.len() {
                loop {
                    let i = scans[k].filler;
                    if scans[k].done || !budget.allows(&fillers[i], i, repeat) {
                        break;
                    }
                    let mut tried = BTreeSet::new();
                    let found = loop {
                        ticks = ticks.wrapping_add(1);
                        if ticks % CHECK_EVERY == 1 && stop() {
                            report.stopped_early = true;
                            break None;
                        }
                        let Some(pos) = scans[k].next() else {
                            scans[k].done = true;
                            break None;
                        };
                        if !tried.insert(pos) {
                            continue;
                        }
                        if let Some(hit) = try_at(&state, &scans[k].poses, frame, &c, pos) {
                            break Some((pos, hit));
                        }
                    };
                    if report.stopped_early {
                        break;
                    }
                    let Some((pos, (pi, at))) = found else {
                        break;
                    };
                    let ps = scans[k].poses[pi].clone();
                    let at = state.gravity(&ps.shape, at);
                    state.add(i, None, &ps, at, false);
                    // the same position may still hold another one after gravity moved this one
                    scans[k].near.push(Reverse(pos));
                    let r = ps.shape.bbox.offset(at.x, at.y);
                    for s in &mut scans {
                        s.around(frame, &c, &r);
                    }
                    added.push(Placement {
                        item: fillers[i].id,
                        pose: Pose::new(at.x, at.y, i64::from(ps.angle), ps.mirror),
                        locked: false,
                        filler: true,
                        children: Vec::new(),
                    });
                    budget.sheet[i] += 1;
                    budget.total[i] += u64::from(repeat);
                    report.added[i].1 += u64::from(repeat);
                    progressed = true;
                    if opts.distribution == Distribution::Balanced {
                        break;
                    }
                }
                if report.stopped_early {
                    break;
                }
            }
            if report.stopped_early || !progressed || opts.distribution == Distribution::ByPriority
            {
                break;
            }
        }
        if !added.is_empty() {
            added.sort_by_key(|p| (p.item, p.pose.x, p.pose.y, p.pose.rot, p.pose.mirror));
            out.sheets[si].placements.extend(added);
            changed.push(si);
        }
        if report.stopped_early {
            break 'sheets;
        }
    }
    if report.total() == 0 {
        report.nothing = Some(if had_room || out.sheets.is_empty() {
            NothingFilled::NoGap
        } else {
            NothingFilled::LimitsReached
        });
    }
    refresh(&mut out, solution, req, &changed);
    Ok((out, report))
}

/// The first pose that is free at a position.
fn try_at(
    state: &SheetState,
    poses: &[PoseShape],
    frame: Frame,
    c: &nest_geom::IRect,
    pos: Pos,
) -> Option<(usize, nest_geom::IP)> {
    poses.iter().enumerate().find_map(|(pi, ps)| {
        let at = frame.offset_for(&ps.shape.bbox, c, pos.0, pos.1);
        (!state.index.collides(&ps.shape, at, &[])).then_some((pi, at))
    })
}

/// A sixteenth of the smallest side of the shape, within limits (a quarter fitted 9 % fewer small discs).
fn scan_step(poses: &[PoseShape], fill_len: Um, cross_len: Um) -> Um {
    let side = poses.first().map_or(MIN_STEP, |p| {
        p.shape.bbox.width().min(p.shape.bbox.height())
    });
    let mut step = (side / 16).clamp(MIN_STEP, MAX_STEP);
    while (fill_len / step + 1) * (cross_len / step + 1) > MAX_GRID {
        step += step / 4 + 1;
    }
    step
}

/// The collision index of one finished layout, with the container restricted to the area that may be
/// filled.
fn sheet_state(
    placed: &[&Placement],
    spec: &SheetSpec,
    req: &GroupRequest,
    mode: FillMode,
    frame: Frame,
    cache: &ShapeCache,
) -> Result<SheetState, EngineError> {
    let m = req.cfg.margins;
    let full = Container::new(&spec.outline, &spec.forbidden, m)?;
    let fc = full.bbox();
    let mut shapes = Vec::with_capacity(placed.len());
    // far edge of the job and locked parts along the fill axis
    let mut used: Um = 0;
    for p in placed {
        let part = if p.filler {
            req.fillers
                .iter()
                .find(|f| f.id == p.item)
                .map(|f| &f.shapes)
        } else {
            None
        }
        .or_else(|| req.items.iter().find(|i| i.id == p.item).map(|i| &i.shapes))
        .ok_or(EngineError::UnknownItem(p.item))?;
        let shape = cache.get(part, p.pose.rot, p.pose.mirror, m.spacing)?;
        let at = nest_geom::IP::new(p.pose.x, p.pose.y);
        if !p.filler || p.locked {
            used = used.max(frame.fill_span(&shape.bbox.offset(at.x, at.y), &fc).1);
        }
        shapes.push((shape, at));
    }
    let keep_remnant = mode == FillMode::DeadZones && {
        let rest = frame.fill_len(&fc) - used;
        let cross = frame.cross_len(&fc);
        let (min_w, min_l) = req.cfg.min_remnant;
        rest.min(cross) >= min_w && rest.max(cross) >= min_l
    };
    let container = if keep_remnant {
        full.restricted(frame.fill_window(&fc, used))?
    } else {
        full
    };
    let mut state = SheetState::new(LayoutIndex::with_container(container, m, None), frame);
    for (k, (shape, at)) in shapes.into_iter().enumerate() {
        let ps = PoseShape {
            angle: 0,
            mirror: false,
            shape,
        };
        state.add(k, None, &ps, at, true);
    }
    // areas outside the window make the placed-area estimate meaningless
    state.free_area = i128::MAX;
    Ok(state)
}

/// Recomputes the filler statistics, and the used length and remnant of the changed layouts.
fn refresh(out: &mut GroupSolution, before: &GroupSolution, req: &GroupRequest, changed: &[usize]) {
    let (mut placed, mut area, mut cut, mut pierces) = (0u64, 0.0, 0.0, 0u64);
    for sh in &out.sheets {
        let r = f64::from(sh.repeat);
        let mut all = Vec::new();
        flatten(&sh.placements, &mut all);
        for p in all.iter().filter(|p| p.filler) {
            placed += u64::from(sh.repeat);
            let part = req
                .fillers
                .iter()
                .find(|f| f.id == p.item)
                .map(|f| &f.shapes)
                .or_else(|| req.items.iter().find(|i| i.id == p.item).map(|i| &i.shapes));
            if let Some(s) = part {
                area += r * s.geometry.net_area();
                cut += r * s.geometry.cut_length();
                pierces += u64::from(sh.repeat) * s.geometry.pierces() as u64;
            }
        }
    }
    out.stats.filler_placed = placed;
    out.stats.filler_area = area;
    out.stats.filler_cut_length = cut;
    out.stats.filler_pierces = pierces;
    for &i in changed {
        let spec_id = out.sheets[i].spec;
        let Some(spec) = req.sheets.iter().find(|s| s.id == spec_id) else {
            continue;
        };
        let (used, remnant) = extent(&out.sheets[i], spec, req);
        // the statistic of the last sheet follows its layout
        if i + 1 == before.sheets.len() {
            out.stats.last_sheet_used_length = used;
        }
        out.sheets[i].used_length = used;
        out.sheets[i].remnant = remnant;
    }
    out.stats.useful_remnant_area = out
        .sheets
        .iter()
        .filter_map(|s| s.remnant.map(|(l, w)| f64::from(s.repeat) * l * w))
        .sum();
}

/// Used length and remnant of a layout on the original geometry, counting every part on it.
fn extent(sh: &SheetLayout, spec: &SheetSpec, req: &GroupRequest) -> (f64, Option<(f64, f64)>) {
    let mut all = Vec::new();
    flatten(&sh.placements, &mut all);
    let mut bb = BBox::EMPTY;
    for p in all {
        let part = req
            .fillers
            .iter()
            .filter(|_| p.filler)
            .find(|f| f.id == p.item)
            .map(|f| &f.shapes)
            .or_else(|| req.items.iter().find(|i| i.id == p.item).map(|i| &i.shapes));
        if let Some(g) = part.and_then(|s| s.geometry.transform(&p.pose.affine())) {
            bb = bb.union(g.bbox());
        }
    }
    let sb = spec.outline.outer.bbox();
    let c = req.cfg.start_corner;
    let (start_max, lo, hi, smin, smax, cross) = match req.cfg.fill_dir {
        Axis::X => (
            matches!(c, Corner::BottomRight | Corner::TopRight),
            bb.min.x,
            bb.max.x,
            mm(sb.min.x),
            mm(sb.max.x),
            mm(sb.height()),
        ),
        Axis::Y => (
            matches!(c, Corner::TopLeft | Corner::TopRight),
            bb.min.y,
            bb.max.y,
            mm(sb.min.y),
            mm(sb.max.y),
            mm(sb.width()),
        ),
    };
    let used = if bb.is_empty() {
        0.0
    } else if start_max {
        smax - lo
    } else {
        hi - smin
    };
    let spacing = mm(req.cfg.margins.spacing);
    let rest = smax - smin - used - if used > 0.0 { spacing } else { 0.0 };
    let (min_w, min_l) = (mm(req.cfg.min_remnant.0), mm(req.cfg.min_remnant.1));
    let remnant = (rest.min(cross) >= min_w
        && rest.max(cross) >= min_l
        && spec.forbidden.is_empty()
        && spec.outline.holes.is_empty())
    .then_some((rest, cross));
    (used, remnant)
}
