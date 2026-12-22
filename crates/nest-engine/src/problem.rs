//! One material group's nesting problem (PLAN §8.1): items with their pose shapes, sheet kinds and locked
//! sheets; the multi-sheet constructive decoder (§8.5), unplaced reasons (§8.11) and the objective (§8.10).

use crate::collide::{Container, LayoutIndex};
use crate::filler::FillerSpec;
use crate::model::{ItemId, ItemSpec, NestConfig, SheetSpec, SheetSpecId};
use crate::pairs::{Member, find_pair};
use crate::place::{Frame, PoseShape, SheetState, pose_shapes};
use crate::shapes::ShapeCache;
use nest_geom::ops::GeomError;
use nest_geom::{IP, MilliDeg, Pose, Um};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A locked placement ready to insert: item index, pose shape, offset.
type LockedPlacement = (usize, PoseShape, IP);

/// Poses ranked per sheet for randomized placement.
const RANKED: usize = 3;

/// Material group id (one group per material and thickness).
pub type GroupId = u64;

/// A sheet that already holds locked placements (re-nest around them).
#[derive(Clone, Debug, PartialEq)]
pub struct FixedSheet {
    /// Sheet kind.
    pub spec: SheetSpecId,
    /// Locked placements.
    pub placements: Vec<(ItemId, Pose)>,
}

/// Everything the engine needs for one material group.
#[derive(Clone, Debug)]
pub struct GroupRequest {
    /// Group id.
    pub group: GroupId,
    /// Sheet kinds.
    pub sheets: Vec<SheetSpec>,
    /// Items.
    pub items: Vec<ItemSpec>,
    /// Sheets with locked placements.
    pub fixed: Vec<FixedSheet>,
    /// Settings.
    pub cfg: NestConfig,
    /// Parts that may fill the gaps afterwards ([`crate::filler::fill`]); nesting ignores them.
    pub fillers: Vec<FillerSpec>,
}

/// Why instances were not placed (PLAN §8.11).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum UnplacedReason {
    /// Does not fit any sheet at any angle.
    TooLargeForAnySheet,
    /// Fits only at an angle that is not allowed (the smallest such angle).
    NeedsForbiddenRotation {
        /// An angle at which it fits.
        angle: MilliDeg,
    },
    /// The sheet quantities ran out.
    NoSheetsLeft,
    /// The time ran out with items left.
    SearchEnded,
}

/// Engine errors.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum EngineError {
    /// Geometry operation failed.
    #[error("geometry: {0}")]
    Geom(#[from] GeomError),
    /// A locked sheet names an unknown sheet kind.
    #[error("unknown sheet kind {0}")]
    UnknownSheet(SheetSpecId),
    /// A locked placement names an unknown item.
    #[error("unknown item {0}")]
    UnknownItem(ItemId),
    /// No sheet kinds.
    #[error("no sheets")]
    NoSheets,
}

/// One sheet of a layout.
#[derive(Clone, Debug)]
pub struct LayoutSheet {
    /// Index into [`Problem::specs`].
    pub spec: usize,
    /// Placements and collision index.
    pub state: SheetState,
}

/// A complete (working) layout of a group.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    /// Sheets in opening order (locked sheets first).
    pub sheets: Vec<LayoutSheet>,
    /// Instances not placed (item index, reason).
    pub unplaced: Vec<(usize, UnplacedReason)>,
}

/// Objective value (PLAN §8.10), lexicographic, lower is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cost {
    /// Required instances not placed, weighted by priority.
    pub shortfall: i64,
    /// Total cost of the used sheets (cost × 1000, rounded).
    pub sheet_cost: i64,
    /// Used length of the last sheet along the fill axis.
    pub last_used: Um,
    /// Sum of the placements' near edges along the fill axis (compactness tie-breaker).
    pub compact: i128,
}

/// `f(0..n)` on up to `threads` threads, results in index order.
fn par_map<R: Send>(threads: usize, n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    if threads <= 1 || n <= 1 {
        return (0..n).map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let mut done: Vec<(usize, R)> = std::thread::scope(|sc| {
        let workers: Vec<_> = (0..threads.min(n))
            .map(|_| {
                sc.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return out;
                        }
                        out.push((i, f(i)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| match w.join() {
                Ok(out) => out,
                // a panic in `f` goes on to the caller
                Err(p) => std::panic::resume_unwind(p),
            })
            .collect()
    });
    done.sort_unstable_by_key(|x| x.0);
    done.into_iter().map(|x| x.1).collect()
}

/// A material group ready to nest.
#[derive(Debug)]
pub struct Problem {
    /// Group id.
    pub group: GroupId,
    /// Items (request order).
    pub items: Vec<ItemSpec>,
    /// Collision shapes of every allowed pose, per item.
    pub poses: Vec<Vec<PoseShape>>,
    /// Sheet kinds in opening preference: priority descending, then cost ascending, then request order.
    pub specs: Vec<SheetSpec>,
    /// Settings.
    pub cfg: NestConfig,
    /// Start corner and fill axis.
    pub frame: Frame,
    /// Shape cache (shared with other groups and workers).
    pub cache: Arc<ShapeCache>,
    containers: Vec<Container>,
    cell: Um,
    /// `fits[item][spec]`: fits on an empty sheet of that kind with an allowed pose.
    fits: Vec<Vec<bool>>,
    /// Reason for items that fit no sheet kind.
    never: Vec<Option<UnplacedReason>>,
    /// Locked sheets: spec index and (item, pose shape, offset).
    locked: Vec<(usize, Vec<LockedPlacement>)>,
    /// Members of composite (paired) items, `None` for plain items.
    pub members: Vec<Option<[Member; 2]>>,
}

impl Problem {
    /// Prepares a group: shapes, containers, fit tables and locked sheets.
    pub fn new(req: GroupRequest, cache: Arc<ShapeCache>) -> Result<Problem, EngineError> {
        Problem::new_parallel(req, cache, 1)
    }

    /// [`Problem::new`] with the items prepared on up to `threads` threads (same result).
    pub fn new_parallel(
        req: GroupRequest,
        cache: Arc<ShapeCache>,
        threads: usize,
    ) -> Result<Problem, EngineError> {
        if req.sheets.is_empty() {
            return Err(EngineError::NoSheets);
        }
        let spacing = req.cfg.margins.spacing;
        let mut specs = req.sheets;
        specs.sort_by(|a, b| b.priority.cmp(&a.priority).then(a.cost.total_cmp(&b.cost)));
        let containers = specs
            .iter()
            .map(|s| Container::new(&s.outline, &s.forbidden, req.cfg.margins))
            .collect::<Result<Vec<_>, _>>()?;
        let frame = Frame {
            corner: req.cfg.start_corner,
            fill: req.cfg.fill_dir,
        };
        // pair clustering (PLAN §8.9): composites are appended after the plain items
        let mut items = req.items;
        let mut members: Vec<Option<[Member; 2]>> = vec![None; items.len()];
        // shapes of every item (and its pair) are independent: prepare them in parallel
        let prepared = par_map(threads, items.len(), |i| {
            let item = &items[i];
            let poses = pose_shapes(item, &cache, spacing)?;
            let Some(min) = req.cfg.pair_min_qty else {
                return Ok((poses, None));
            };
            let locked = req
                .fixed
                .iter()
                .flat_map(|f| f.placements.iter())
                .filter(|(it, _)| *it == item.id)
                .count() as u32;
            let free = item.qty_min.saturating_sub(locked);
            if free < min.max(2) {
                return Ok((poses, None));
            }
            let Some(pair) = find_pair(item, &cache, spacing)? else {
                return Ok((poses, None));
            };
            let n = free / 2;
            let composite = ItemSpec {
                id: item.id,
                shapes: pair.shapes,
                qty_min: n,
                qty_max: n,
                priority: item.priority,
                angles: pair.angles,
            };
            // a pair that fits no sheet kind would strand parts that fit alone
            let ps = pose_shapes(&composite, &cache, spacing)?;
            let fits = containers.iter().any(|c| {
                let index = LayoutIndex::with_container(c.clone(), req.cfg.margins, None);
                SheetState::new(index, frame).fits_somewhere(&ps)
            });
            Ok::<_, GeomError>((poses, fits.then_some((composite, ps, pair.members))))
        });
        let mut poses = Vec::with_capacity(items.len());
        let mut composites = Vec::new();
        for (i, r) in prepared.into_iter().enumerate() {
            let (ps, pair) = r?;
            poses.push(ps);
            if let Some((composite, ps, m)) = pair {
                let n = composite.qty_min;
                items[i].qty_min -= 2 * n;
                items[i].qty_max = items[i].qty_max.saturating_sub(2 * n);
                composites.push((composite, ps, m));
            }
        }
        for (composite, ps, m) in composites {
            items.push(composite);
            poses.push(ps);
            members.push(Some(m));
        }
        // grid cell ≈ median shape size
        let mut sizes: Vec<Um> = poses
            .iter()
            .filter_map(|p| p.first())
            .map(|p| p.shape.bbox.width().max(p.shape.bbox.height()))
            .collect();
        sizes.sort_unstable();
        let cell = sizes
            .get(sizes.len() / 2)
            .copied()
            .unwrap_or(100_000)
            .max(5_000);
        let mut p = Problem {
            group: req.group,
            items,
            members,
            poses,
            specs,
            cfg: req.cfg,
            frame,
            cache,
            containers,
            cell,
            fits: Vec::new(),
            never: Vec::new(),
            locked: Vec::new(),
        };
        p.fits = (0..p.items.len())
            .map(|i| {
                (0..p.specs.len())
                    .map(|s| p.empty_sheet(s).fits_somewhere(&p.poses[i]))
                    .collect()
            })
            .collect();
        p.never = (0..p.items.len())
            .map(|i| {
                if p.fits[i].iter().any(|&f| f) {
                    Ok(None)
                } else {
                    p.reason_never_fits(i).map(Some)
                }
            })
            .collect::<Result<Vec<_>, GeomError>>()?;
        for fx in &req.fixed {
            let spec = p
                .specs
                .iter()
                .position(|s| s.id == fx.spec)
                .ok_or(EngineError::UnknownSheet(fx.spec))?;
            let mut list = Vec::new();
            for &(id, pose) in &fx.placements {
                let item = p
                    .items
                    .iter()
                    .position(|it| it.id == id)
                    .ok_or(EngineError::UnknownItem(id))?;
                let shape = p
                    .cache
                    .get(&p.items[item].shapes, pose.rot, pose.mirror, spacing)?;
                list.push((
                    item,
                    PoseShape {
                        angle: pose.rot,
                        mirror: pose.mirror,
                        shape,
                    },
                    IP::new(pose.x, pose.y),
                ));
            }
            p.locked.push((spec, list));
        }
        Ok(p)
    }

    /// Parts per instance of an item (2 for a pair).
    pub fn multiplicity(&self, item: usize) -> i64 {
        if self.members.get(item).is_some_and(Option::is_some) {
            2
        } else {
            1
        }
    }

    /// An empty sheet of a kind.
    pub fn empty_sheet(&self, spec: usize) -> SheetState {
        let index = LayoutIndex::with_container(
            self.containers[spec].clone(),
            self.cfg.margins,
            Some(self.cell),
        );
        SheetState::new(index, self.frame)
    }

    /// Why an item that fits no sheet kind with its allowed poses cannot be placed: the smallest whole
    /// degree at which it would fit (unmirrored), or too large.
    fn reason_never_fits(&self, item: usize) -> Result<UnplacedReason, GeomError> {
        let it = &self.items[item];
        for deg in 0..360 {
            let angle = deg * 1000;
            let shape = it
                .shapes
                .build_shape(angle, false, self.cfg.margins.spacing)?;
            let ps = [PoseShape {
                angle,
                mirror: false,
                shape: Arc::new(shape),
            }];
            if (0..self.specs.len()).any(|s| self.empty_sheet(s).fits_somewhere(&ps)) {
                return Ok(UnplacedReason::NeedsForbiddenRotation { angle });
            }
        }
        Ok(UnplacedReason::TooLargeForAnySheet)
    }

    /// Instances still to place per item (required quantity minus locked placements).
    pub fn required(&self) -> Vec<u32> {
        let mut req: Vec<u32> = self.items.iter().map(|i| i.qty_min).collect();
        for (_, list) in &self.locked {
            for (item, _, _) in list {
                req[*item] = req[*item].saturating_sub(1);
            }
        }
        req
    }

    /// Instances (item indices) in the default order: priority descending, net area descending.
    pub fn default_order(&self) -> Vec<usize> {
        let req = self.required();
        let mut idx: Vec<usize> = (0..self.items.len()).collect();
        idx.sort_by(|&a, &b| {
            self.items[b]
                .priority
                .cmp(&self.items[a].priority)
                .then(
                    self.items[b]
                        .shapes
                        .net_area
                        .total_cmp(&self.items[a].shapes.net_area),
                )
                .then(a.cmp(&b))
        });
        idx.into_iter()
            .flat_map(|i| std::iter::repeat_n(i, req[i] as usize))
            .collect()
    }

    /// A layout holding only the locked sheets.
    pub fn locked_layout(&self) -> Layout {
        let mut layout = Layout::default();
        for (spec, list) in &self.locked {
            let mut st = self.empty_sheet(*spec);
            for (item, ps, at) in list {
                st.add(*item, None, ps, *at, true);
            }
            layout.sheets.push(LayoutSheet {
                spec: *spec,
                state: st,
            });
        }
        layout
    }

    /// Sheets of each kind in use.
    fn opened(&self, layout: &Layout) -> Vec<u32> {
        let mut n = vec![0u32; self.specs.len()];
        for s in &layout.sheets {
            n[s.spec] += 1;
        }
        n
    }

    /// Places one instance: first fit over the open sheets, then a new sheet of the first kind with
    /// quantity left that can hold it. Returns false (and records the reason) when it is not placed.
    pub fn place_one(&self, layout: &mut Layout, item: usize, from_sheet: usize) -> bool {
        self.place_one_with(layout, item, from_sheet, &mut |_| 0)
    }

    /// [`Problem::place_one`] with a choice among the best poses on a sheet: `pick(n)` returns an index
    /// below `n` (0 = best), for randomized placement.
    pub fn place_one_with(
        &self,
        layout: &mut Layout,
        item: usize,
        from_sheet: usize,
        pick: &mut dyn FnMut(usize) -> usize,
    ) -> bool {
        if let Some(r) = self.never[item] {
            layout.unplaced.push((item, r));
            return false;
        }
        let poses = &self.poses[item];
        for sh in layout.sheets.iter_mut().skip(from_sheet) {
            if !self.fits[item][sh.spec] {
                continue;
            }
            let ranked = sh.state.ranked_poses(poses, RANKED);
            if !ranked.is_empty() {
                let ch = ranked[pick(ranked.len()).min(ranked.len() - 1)];
                sh.state
                    .add(item, Some(ch.pose), &poses[ch.pose], ch.at, false);
                return true;
            }
        }
        let opened = self.opened(layout);
        for (s, spec) in self.specs.iter().enumerate() {
            if !self.fits[item][s] || spec.qty.is_some_and(|q| opened[s] >= q) {
                continue;
            }
            let mut st = self.empty_sheet(s);
            if let Some(ch) = st.best_pose(poses) {
                st.add(item, Some(ch.pose), &poses[ch.pose], ch.at, false);
                layout.sheets.push(LayoutSheet { spec: s, state: st });
                return true;
            }
        }
        layout.unplaced.push((item, UnplacedReason::NoSheetsLeft));
        false
    }

    /// Places one instance on an open sheet (first fit, from `from_sheet`), never opening a new one.
    pub fn place_on_open(
        &self,
        layout: &mut Layout,
        item: usize,
        from_sheet: usize,
        pick: &mut dyn FnMut(usize) -> usize,
    ) -> bool {
        if self.never[item].is_some() {
            return false;
        }
        let poses = &self.poses[item];
        for sh in layout.sheets.iter_mut().skip(from_sheet) {
            if !self.fits[item][sh.spec] {
                continue;
            }
            let ranked = sh.state.ranked_poses(poses, RANKED);
            if !ranked.is_empty() {
                let ch = ranked[pick(ranked.len()).min(ranked.len() - 1)];
                sh.state
                    .add(item, Some(ch.pose), &poses[ch.pose], ch.at, false);
                return true;
            }
        }
        false
    }

    /// The container of a sheet kind.
    pub fn container(&self, spec: usize) -> &Container {
        &self.containers[spec]
    }

    /// The grid cell size used for new sheets.
    pub fn cell(&self) -> Um {
        self.cell
    }

    /// Constructive placement of instances in order around the locked sheets (PLAN §8.5).
    pub fn construct(&self, order: &[usize]) -> Layout {
        self.construct_until(order, &|| false)
    }

    /// Like [`Problem::construct`], but checks `stop` before each instance; when it returns true the
    /// remaining instances are reported as [`UnplacedReason::SearchEnded`].
    pub fn construct_until(&self, order: &[usize], stop: &dyn Fn() -> bool) -> Layout {
        let mut layout = self.locked_layout();
        for (k, &item) in order.iter().enumerate() {
            if stop() {
                layout
                    .unplaced
                    .extend(order[k..].iter().map(|&i| (i, UnplacedReason::SearchEnded)));
                break;
            }
            self.place_one(&mut layout, item, 0);
        }
        layout
    }

    /// Objective value of a layout.
    pub fn cost(&self, layout: &Layout) -> Cost {
        let shortfall = layout
            .unplaced
            .iter()
            .map(|&(i, _)| (1 + i64::from(self.items[i].priority.max(0))) * self.multiplicity(i))
            .sum();
        let sheet_cost = layout
            .sheets
            .iter()
            .map(|s| (self.specs[s.spec].cost * 1000.0).round() as i64)
            .sum();
        let last_used = layout.sheets.last().map_or(0, |s| s.state.used);
        let mut compact: i128 = 0;
        for s in &layout.sheets {
            let c = s.state.index.container().bbox();
            for p in &s.state.placed {
                if let Some((shape, at)) = s.state.index.get(p.key) {
                    let bb = shape.bbox.offset(at.x, at.y);
                    compact += i128::from(self.frame.fill_span(&bb, &c).0);
                }
            }
        }
        Cost {
            shortfall,
            sheet_cost,
            last_used,
            compact,
        }
    }
}

/// Constructive nesting of every material group, one after another (groups are independent, PLAN §8.1).
pub fn construct_all(
    groups: Vec<GroupRequest>,
    cache: Arc<ShapeCache>,
) -> Result<crate::solution::Solution, EngineError> {
    let mut out = Vec::with_capacity(groups.len());
    for g in groups {
        let p = Problem::new(g, cache.clone())?;
        let layout = p.construct(&p.default_order());
        out.push(p.solution(&layout));
    }
    Ok(crate::solution::Solution {
        groups: out,
        seed: 0,
    })
}
