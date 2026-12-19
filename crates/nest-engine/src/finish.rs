//! Sheet elimination and the last-sheet strategy (PLAN §8.7).
//!
//! Elimination repeatedly tries to empty the last sheet: its parts (and, after the first attempt, the parts
//! of a random region of an earlier sheet) are placed again on the earlier sheets only, with randomized
//! placement. Compaction binary-searches the shortest used length `L` of the last sheet: the container is
//! restricted to the first `L` along the fill axis and the sheet's parts are packed again.

use crate::collide::LayoutIndex;
use crate::model::LastSheet;
use crate::optimize::{MAX_RUIN, Rng};
use crate::place::{Placed, SheetState};
use crate::problem::{Layout, LayoutSheet, Problem};
use nest_geom::Um;

/// Attempts per elimination of one sheet.
pub const ELIMINATION_ATTEMPTS: usize = 12;
/// Binary-search steps of compaction.
pub const COMPACT_STEPS: usize = 8;
/// Packing tries per compaction step.
pub const COMPACT_TRIES: usize = 2;

fn randomized(rng: &mut Rng) -> impl FnMut(usize) -> usize + '_ {
    move |n| {
        let u = rng.unit();
        if u < 0.7 || n < 2 {
            0
        } else if u < 0.9 || n < 3 {
            1
        } else {
            2
        }
    }
}

/// Largest first, then `swaps` random neighbour swaps.
fn shuffled(p: &Problem, items: &mut [usize], rng: &mut Rng, swaps: usize) {
    items.sort_by(|&a, &b| {
        p.items[b]
            .shapes
            .net_area
            .total_cmp(&p.items[a].shapes.net_area)
            .then(a.cmp(&b))
    });
    for _ in 0..swaps {
        if items.len() < 2 {
            break;
        }
        let i = rng.below(items.len() - 1);
        items.swap(i, i + 1);
    }
}

/// Removes up to `MAX_RUIN` unlocked parts around a random unlocked part of `st`; returns their items.
fn ruin_region(st: &mut SheetState, rng: &mut Rng) -> Vec<usize> {
    let free: Vec<Placed> = st.placed.iter().filter(|q| !q.locked).copied().collect();
    if free.is_empty() {
        return Vec::new();
    }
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
    by_d.iter()
        .take(n)
        .map(|&(_, key, item)| {
            st.remove(key);
            item
        })
        .collect()
}

/// Tries to drop sheets from the end of the layout; never returns a worse layout.
pub fn eliminate(p: &Problem, layout: Layout, rng: &mut Rng, stop: &dyn Fn() -> bool) -> Layout {
    let mut best = layout;
    loop {
        let n = best.sheets.len();
        if n < 2 || stop() {
            break;
        }
        let last = &best.sheets[n - 1].state;
        if last.placed.iter().any(|q| q.locked) {
            break;
        }
        // quick area check: the earlier sheets must have room for the last sheet's shapes
        let need: i128 = last
            .placed
            .iter()
            .filter_map(|q| last.index.get(q.key))
            .map(|(s, _)| s.area2 / 2)
            .sum();
        let room: i128 = best.sheets[..n - 1]
            .iter()
            .map(|s| s.state.free_area.max(0))
            .sum();
        if need > room {
            break;
        }
        let mut found = None;
        for attempt in 0..ELIMINATION_ATTEMPTS {
            if stop() {
                break;
            }
            let mut l = best.clone();
            let Some(gone) = l.sheets.pop() else {
                break;
            };
            let mut items: Vec<usize> = gone.state.placed.iter().map(|q| q.item).collect();
            if attempt > 0 {
                let si = rng.below(l.sheets.len());
                items.extend(ruin_region(&mut l.sheets[si].state, rng));
            }
            let swaps = if attempt > 0 { items.len() / 2 } else { 0 };
            shuffled(p, &mut items, rng, swaps);
            let mut ok = true;
            {
                let mut pick = randomized(rng);
                for &it in &items {
                    if stop() || !p.place_on_open(&mut l, it, 0, &mut pick) {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                l.sheets.retain(|s| !s.state.placed.is_empty());
                found = Some(l);
                break;
            }
        }
        match found {
            Some(l) if p.cost(&l) < p.cost(&best) => best = l,
            _ => break,
        }
    }
    best
}

/// Packs `items` on a sheet of kind `spec` within the first `len` µm along the fill axis.
fn pack_within(
    p: &Problem,
    spec: usize,
    items: &[usize],
    len: Um,
    rng: &mut Rng,
    stop: &dyn Fn() -> bool,
) -> Option<SheetState> {
    let full = p.container(spec);
    let window = p.frame.fill_window(&full.bbox(), len);
    let cont = full.restricted(window).ok()?;
    for t in 0..COMPACT_TRIES {
        let mut order = items.to_vec();
        let swaps = if t == 0 { 0 } else { order.len() };
        shuffled(p, &mut order, rng, swaps);
        let index = LayoutIndex::with_container(cont.clone(), p.cfg.margins, Some(p.cell()));
        let mut st = SheetState::new(index, p.frame);
        let mut ok = true;
        for &it in &order {
            if stop() {
                return None;
            }
            match st.best_pose(&p.poses[it]) {
                Some(ch) => {
                    st.add(it, Some(ch.pose), &p.poses[it][ch.pose], ch.at, false);
                }
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            return Some(st);
        }
    }
    None
}

/// Applies the last-sheet strategy: `Compact` (and `Fill` until v2) shortens the used length of the last
/// sheet; `None` keeps it. Sheets with locked parts are left alone. Never returns a worse layout.
pub fn last_sheet(
    p: &Problem,
    mut layout: Layout,
    rng: &mut Rng,
    stop: &dyn Fn() -> bool,
) -> Layout {
    if p.cfg.last_sheet == LastSheet::None {
        return layout;
    }
    let Some(last) = layout.sheets.last() else {
        return layout;
    };
    if last.state.placed.is_empty() || last.state.placed.iter().any(|q| q.locked) {
        return layout;
    }
    let spec = last.spec;
    let items: Vec<usize> = last.state.placed.iter().map(|q| q.item).collect();
    let c = p.container(spec).bbox();
    let cross = p.frame.cross_len(&c).max(1);
    let area: i128 = last
        .state
        .placed
        .iter()
        .filter_map(|q| last.state.index.get(q.key))
        .map(|(s, _)| s.area2 / 2)
        .sum();
    let (mut lo, mut hi) = ((area / i128::from(cross)) as Um, last.state.used);
    let mut found: Option<SheetState> = None;
    for _ in 0..COMPACT_STEPS {
        if hi - lo <= 1_000 || stop() {
            break;
        }
        let mid = lo + (hi - lo) / 2;
        match pack_within(p, spec, &items, mid, rng, stop) {
            Some(st) => {
                hi = st.used.min(mid);
                found = Some(st);
            }
            None => lo = mid,
        }
    }
    let Some(st) = found else {
        return layout;
    };
    // move the placements onto a sheet with the full container
    let mut full = p.empty_sheet(spec);
    for q in &st.placed {
        if let Some(pi) = q.pose {
            full.add(q.item, Some(pi), &p.poses[q.item][pi], q.at, false);
        }
    }
    let before = p.cost(&layout);
    let n = layout.sheets.len();
    let old = std::mem::replace(&mut layout.sheets[n - 1], LayoutSheet { spec, state: full });
    if p.cost(&layout) > before {
        layout.sheets[n - 1] = old;
    }
    layout
}
