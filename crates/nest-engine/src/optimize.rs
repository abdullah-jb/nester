//! Improvement loop (PLAN §8.6): parallel workers improve the constructive layout by ruin and recreate
//! (remove the parts around a random point, biased toward the last sheets, and place them again) and by
//! sequence search (mutate the instance order and decode it with the constructive placer).
//!
//! Determinism: the work is split into epochs. In each epoch every *logical* worker starts from the global
//! best and runs a fixed number of iterations with its own seed `hash(master, worker, epoch)`; the global
//! best is then the best worker result (ties → lowest worker index). The logical worker count is a
//! setting, independent of how many OS threads run them, so a fixed seed and an iteration limit give the
//! same result on every machine. Cancellation and time limits are checked before every single placement.

use crate::place::Placed;
use crate::problem::{Cost, Layout, Problem, UnplacedReason};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Iterations per logical worker and epoch.
pub const EPOCH_ITERATIONS: u64 = 24;
/// Most parts removed by one ruin.
pub const MAX_RUIN: usize = 12;
/// Largest instance count for which sequence search (full decodes) is used.
pub const SEQUENCE_MAX_INSTANCES: usize = 400;

/// Run limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// Wall-clock limit.
    pub time: Option<Duration>,
    /// Total iterations over all workers.
    pub iterations: Option<u64>,
}

/// Shared cancel flag.
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A fresh token.
    pub fn new() -> CancelToken {
        CancelToken::default()
    }
    /// Requests cancellation.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    /// True once cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Optimizer settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptConfig {
    /// Limits (no limit at all = until cancelled).
    pub limits: Limits,
    /// Logical workers (fixed for reproducible results).
    pub workers: usize,
    /// OS threads that run the logical workers.
    pub threads: usize,
    /// Master seed.
    pub seed: u64,
}

impl Default for OptConfig {
    fn default() -> Self {
        OptConfig {
            limits: Limits::default(),
            workers: 8,
            threads: 1,
            seed: 1,
        }
    }
}

/// Progress reported after every epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptProgress {
    /// Iterations so far.
    pub iterations: u64,
    /// Time so far.
    pub elapsed: Duration,
    /// Best cost so far.
    pub best: Cost,
    /// The best improved in this epoch.
    pub improved: bool,
}

/// Small deterministic generator (splitmix64).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// Seeded generator.
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (`n > 0`).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
    /// Uniform in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn mix(a: u64, b: u64, c: u64) -> u64 {
    let mut r =
        Rng::new(a ^ b.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ c.wrapping_mul(0xC2B2_AE3D_27D4_EB4F));
    r.next_u64()
}

/// The instance order that rebuilds a layout: sheet by sheet in placing order, then the unplaced ones.
pub fn order_of(layout: &Layout) -> Vec<usize> {
    let mut o: Vec<usize> = layout
        .sheets
        .iter()
        .flat_map(|s| s.state.placed.iter().filter(|p| !p.locked).map(|p| p.item))
        .collect();
    o.extend(layout.unplaced.iter().map(|&(i, _)| i));
    o
}

/// Removes the parts around a random point of a sheet (biased toward the last sheets) and places them
/// again with the unplaced ones. `None` when stopped.
pub fn ruin_and_recreate(
    p: &Problem,
    cur: &Layout,
    rng: &mut Rng,
    stop: &dyn Fn() -> bool,
) -> Option<Layout> {
    let mut l = cur.clone();
    let mut removed: Vec<usize> = Vec::new();
    let mut kept = Vec::new();
    for (item, r) in l.unplaced.drain(..) {
        match r {
            UnplacedReason::TooLargeForAnySheet | UnplacedReason::NeedsForbiddenRotation { .. } => {
                kept.push((item, r))
            }
            _ => removed.push(item),
        }
    }
    l.unplaced = kept;
    let sheets: Vec<usize> = (0..l.sheets.len())
        .filter(|&i| l.sheets[i].state.placed.iter().any(|q| !q.locked))
        .collect();
    if !sheets.is_empty() {
        let u = rng.unit();
        let k = sheets.len();
        let si = sheets[k - 1 - ((u * u * k as f64) as usize).min(k - 1)];
        let st = &mut l.sheets[si].state;
        let free: Vec<Placed> = st.placed.iter().filter(|q| !q.locked).copied().collect();
        let centre = free[rng.below(free.len())].at;
        let n = 1 + rng.below(MAX_RUIN.min(free.len()));
        let mut by_d: Vec<(i128, u64, usize)> = free
            .iter()
            .map(|q| {
                let (dx, dy) = ((q.at.x - centre.x) as i128, (q.at.y - centre.y) as i128);
                (dx * dx + dy * dy, q.key, q.item)
            })
            .collect();
        by_d.sort_unstable();
        for &(_, key, item) in by_d.iter().take(n) {
            st.remove(key);
            removed.push(item);
        }
        l.sheets.retain(|s| !s.state.placed.is_empty());
    }
    // largest first, then a few random swaps
    removed.sort_by(|&a, &b| {
        p.items[b]
            .shapes
            .net_area
            .total_cmp(&p.items[a].shapes.net_area)
            .then(a.cmp(&b))
    });
    for _ in 0..removed.len() / 2 {
        let i = rng.below(removed.len());
        let j = (i + 1).min(removed.len() - 1);
        removed.swap(i, j);
    }
    // randomized placement: mostly the best pose, sometimes the second or third
    let mut pick = |n: usize| {
        let u = rng.unit();
        if u < 0.75 || n < 2 {
            0
        } else if u < 0.93 || n < 3 {
            1
        } else {
            2
        }
    };
    for &item in &removed {
        if stop() {
            return None;
        }
        p.place_one_with(&mut l, item, 0, &mut pick);
    }
    Some(l)
}

/// Mutates an order (swap, insertion or reversal of a short segment).
pub fn mutate(order: &mut [usize], rng: &mut Rng) {
    let n = order.len();
    if n < 2 {
        return;
    }
    let i = rng.below(n);
    let j = rng.below(n);
    match rng.below(3) {
        0 => order.swap(i, j),
        1 => {
            let (a, b) = (i.min(j), i.max(j));
            order[a..=b].rotate_right(1);
        }
        _ => {
            let (a, b) = (i.min(j), (i.min(j) + 1 + rng.below(6)).min(n - 1));
            order[a..=b].reverse();
        }
    }
}

/// One logical worker's epoch: `iters` iterations from `start`; returns its best layout, cost and the
/// iterations done.
fn worker_epoch(
    p: &Problem,
    start: &Layout,
    start_cost: Cost,
    seed: u64,
    iters: u64,
    sequence: bool,
    stop: &dyn Fn() -> bool,
) -> (Layout, Cost, u64) {
    let mut rng = Rng::new(seed);
    let mut cur = start.clone();
    let mut cur_cost = start_cost;
    let mut best = (start.clone(), start_cost);
    let mut order = order_of(start);
    let mut done = 0;
    while done < iters && !stop() {
        let next = if sequence && rng.below(2) == 0 {
            let mut o = order.clone();
            mutate(&mut o, &mut rng);
            let l = p.construct_until(&o, stop);
            if stop() {
                None
            } else {
                order = o;
                Some(l)
            }
        } else {
            ruin_and_recreate(p, &cur, &mut rng, stop)
        };
        let Some(next) = next else {
            break;
        };
        done += 1;
        let c = p.cost(&next);
        if c <= cur_cost {
            cur = next;
            cur_cost = c;
            if c < best.1 {
                best = (cur.clone(), c);
            }
        } else if sequence {
            order = order_of(&cur);
        }
    }
    (best.0, best.1, done)
}

/// Improves a layout until a limit or cancellation; calls `progress` after every epoch. Returns the best
/// layout and the iterations done.
pub fn improve(
    p: &Problem,
    start: Layout,
    cfg: &OptConfig,
    cancel: &CancelToken,
    mut progress: impl FnMut(&Layout, OptProgress),
) -> (Layout, u64) {
    let t0 = Instant::now();
    let deadline = cfg.limits.time.map(|d| t0 + d);
    let stop = || cancel.is_cancelled() || deadline.is_some_and(|d| Instant::now() >= d);
    let workers = cfg.workers.max(1);
    let threads = cfg.threads.clamp(1, workers);
    let instances = order_of(&start).len();
    let mut best_cost = p.cost(&start);
    let mut best = start;
    let mut total = 0u64;
    let mut epoch = 0u64;
    loop {
        if stop() {
            break;
        }
        // iterations of this epoch, split exactly over the workers (the first ones get the remainder)
        let epoch_total = match cfg.limits.iterations {
            Some(limit) => {
                let left = limit.saturating_sub(total);
                if left == 0 {
                    break;
                }
                left.min(EPOCH_ITERATIONS * workers as u64)
            }
            None => EPOCH_ITERATIONS * workers as u64,
        };
        let per = |w: usize| {
            epoch_total / workers as u64 + u64::from((w as u64) < epoch_total % workers as u64)
        };
        let results: Vec<std::sync::Mutex<Option<(Layout, Cost, u64)>>> =
            (0..workers).map(|_| std::sync::Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        std::thread::scope(|sc| {
            for _ in 0..threads {
                sc.spawn(|| {
                    loop {
                        let w = next.fetch_add(1, Ordering::Relaxed);
                        if w >= workers {
                            break;
                        }
                        let seed = mix(cfg.seed, w as u64, epoch);
                        let sequence = w % 2 == 1 && instances <= SEQUENCE_MAX_INSTANCES;
                        let r = worker_epoch(p, &best, best_cost, seed, per(w), sequence, &stop);
                        if let Ok(mut slot) = results[w].lock() {
                            *slot = Some(r);
                        }
                    }
                });
            }
        });
        let mut improved = false;
        for slot in results {
            if let Some((l, c, n)) = slot.into_inner().ok().flatten() {
                total += n;
                if c < best_cost {
                    best_cost = c;
                    best = l;
                    improved = true;
                }
            }
        }
        epoch += 1;
        progress(
            &best,
            OptProgress {
                iterations: total,
                elapsed: t0.elapsed(),
                best: best_cost,
                improved,
            },
        );
    }
    (best, total)
}
