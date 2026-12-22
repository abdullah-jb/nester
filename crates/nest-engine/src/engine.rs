//! Run API (PLAN §6.5): nests every material group on a background thread and reports events.

use crate::finish::{COMPACT_STEPS, eliminate, last_sheet};
use crate::optimize::{CancelToken, Limits, OptConfig, Rng, improve};
use crate::problem::{EngineError, GroupRequest, Layout, LayoutSheet, Problem};
use crate::shapes::ShapeCache;
use crate::solution::{GroupSolution, Solution};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Default shape cache size (`perf.shape_cache_mb`).
pub const DEFAULT_CACHE_BYTES: usize = 256 << 20;

/// Short summary of the best solution, for progress displays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    /// Sheets (counting repeats).
    pub sheets: u32,
    /// Net utilization.
    pub utilization_net: f64,
    /// Instances not placed.
    pub unplaced: u32,
}

impl Summary {
    /// Summary of a solution.
    pub fn of(s: &Solution) -> Summary {
        let mut sheets = 0;
        let (mut net, mut area) = (0.0, 0.0);
        let mut unplaced = 0;
        for g in &s.groups {
            sheets += g.stats.sheet_count;
            net += g.stats.net_part_area;
            area += g.stats.sheet_area;
            unplaced += g.unplaced.iter().map(|u| u.count).sum::<u32>();
        }
        Summary {
            sheets,
            utilization_net: if area > 0.0 { net / area } else { 0.0 },
            unplaced,
        }
    }
}

/// Events of a run.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    /// Periodic progress.
    Progress {
        /// Time since the start.
        elapsed_ms: u64,
        /// Improvement iterations so far.
        iterations: u64,
        /// Best so far.
        best: Option<Summary>,
    },
    /// A better solution (the first one is the constructive result).
    Improved(Arc<Solution>),
    /// Final solutions, best first.
    Finished(Vec<Arc<Solution>>),
    /// The run could not start.
    Failed(EngineError),
}

/// Run settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// Time and/or iteration limits for the whole run.
    pub limits: Limits,
    /// Logical workers (results with a fixed seed and an iteration limit depend on this, not on threads).
    pub workers: usize,
    /// OS threads.
    pub threads: usize,
    /// Master seed (`None` = from the clock).
    pub seed: Option<u64>,
    /// Shape cache size in bytes.
    pub cache_bytes: usize,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions {
            limits: Limits {
                time: Some(Duration::from_secs(30)),
                iterations: None,
            },
            workers: 8,
            threads: 1,
            seed: None,
            cache_bytes: DEFAULT_CACHE_BYTES,
        }
    }
}

/// Time kept from a group's share for sheet elimination and last-sheet compaction: about the cost of
/// packing the last sheet again `COMPACT_STEPS` times, at most three tenths of the share.
fn finishing_reserve(start: &Layout, built: Duration, share: Duration) -> Duration {
    let placed = |s: &LayoutSheet| s.state.placed.len();
    let all: usize = start.sheets.iter().map(placed).sum();
    let last = start.sheets.last().map_or(0, placed);
    let estimate = built.mul_f64(COMPACT_STEPS as f64 * last as f64 / all.max(1) as f64);
    estimate.clamp(share / 50, share.mul_f64(0.3))
}

/// Starts a run on a background thread; events arrive on the returned channel, `Finished` or `Failed`
/// last.
pub fn run(
    groups: Vec<GroupRequest>,
    opts: RunOptions,
    cancel: CancelToken,
) -> Receiver<EngineEvent> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let ev = match nest(groups, opts, &cancel, &tx) {
            Ok(sol) => EngineEvent::Finished(vec![Arc::new(sol)]),
            Err(e) => EngineEvent::Failed(e),
        };
        let _ = tx.send(ev);
    });
    rx
}

/// The same as [`run`], on the calling thread; `events` gets everything but the final event.
pub fn nest(
    groups: Vec<GroupRequest>,
    opts: RunOptions,
    cancel: &CancelToken,
    events: &Sender<EngineEvent>,
) -> Result<Solution, EngineError> {
    let t0 = Instant::now();
    let seed = opts.seed.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64)
    });
    let cache = Arc::new(ShapeCache::new(opts.cache_bytes));
    let problems = groups
        .into_iter()
        .map(|g| Problem::new_parallel(g, cache.clone(), opts.threads))
        .collect::<Result<Vec<_>, _>>()?;
    let (mut layouts, built): (Vec<_>, Vec<_>) = problems
        .iter()
        .map(|p| {
            let t = Instant::now();
            (p.construct(&p.default_order()), t.elapsed())
        })
        .unzip();
    let snapshot = |sols: &[GroupSolution]| {
        Arc::new(Solution {
            groups: sols.to_vec(),
            seed,
        })
    };
    let mut sols: Vec<GroupSolution> = problems
        .iter()
        .zip(&layouts)
        .map(|(p, l)| p.solution(l))
        .collect();
    let _ = events.send(EngineEvent::Improved(snapshot(&sols)));
    // the budget is shared by the groups in proportion to their instance counts
    let counts: Vec<usize> = problems.iter().map(|p| p.default_order().len()).collect();
    let all = counts.iter().sum::<usize>().max(1);
    // iteration limit split as integers so that the shares add up exactly
    let iter_share: Vec<Option<u64>> = match opts.limits.iterations {
        None => vec![None; counts.len()],
        Some(n) => {
            let mut v: Vec<u64> = counts.iter().map(|&c| n * c as u64 / all as u64).collect();
            let rest = n - v.iter().sum::<u64>();
            for k in 0..rest as usize {
                let i = k % v.len().max(1);
                if let Some(x) = v.get_mut(i) {
                    *x += 1;
                }
            }
            v.into_iter().map(Some).collect()
        }
    };
    let mut iterations = 0u64;
    for (g, p) in problems.iter().enumerate() {
        // this group's share of the time left; part of it is kept for the finishing passes
        let share = opts.limits.time.map(|t| {
            let left = t.saturating_sub(t0.elapsed());
            let rest: usize = counts[g..].iter().sum::<usize>().max(1);
            left.mul_f64(counts[g] as f64 / rest as f64)
        });
        let keep = share.map(|s| finishing_reserve(&layouts[g], built[g], s));
        let limits = Limits {
            time: share.zip(keep).map(|(s, k)| s.saturating_sub(k)),
            iterations: iter_share[g],
        };
        let cfg = OptConfig {
            limits,
            workers: opts.workers,
            threads: opts.threads,
            seed: seed.wrapping_add(g as u64),
        };
        let start = std::mem::take(&mut layouts[g]);
        let searched = Instant::now();
        let base = iterations;
        let (best, n) = improve(p, start, &cfg, cancel, |l, pr| {
            if pr.improved {
                sols[g] = p.solution(l);
                let _ = events.send(EngineEvent::Improved(snapshot(&sols)));
            }
            let _ = events.send(EngineEvent::Progress {
                elapsed_ms: t0.elapsed().as_millis() as u64,
                iterations: base + pr.iterations,
                best: Some(Summary::of(&snapshot(&sols))),
            });
        });
        iterations += n;
        // sheet elimination and the last-sheet strategy (PLAN §8.7). With a time limit they stop when
        // the group's share is used up, but always get their reserve, also after a slow construction.
        let deadline = share.zip(keep).and_then(|(s, k)| {
            // `None` (no deadline) only for a limit too large to add to the clock
            Some(searched.checked_add(s)?.max(Instant::now().checked_add(k)?))
        });
        let stop = || cancel.is_cancelled() || deadline.is_some_and(|d| Instant::now() >= d);
        let mut rng = Rng::new(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(g as u64),
        );
        let best = eliminate(p, best, &mut rng, &stop);
        let best = last_sheet(p, best, &mut rng, &stop);
        sols[g] = p.solution(&best);
    }
    Ok(Solution { groups: sols, seed })
}
