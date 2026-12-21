//! Results (PLAN §6.5): sheet layouts with identical sheets merged (§8.12), unplaced counts (§8.11) and
//! statistics.

use crate::model::{Axis, ItemId, Placement, SheetSpecId};
use crate::problem::{GroupId, Layout, Problem, UnplacedReason};
use nest_geom::orig::BBox;
use nest_geom::{Pose, Um};

/// One sheet layout, cut `repeat` times.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetLayout {
    /// Sheet kind.
    pub spec: SheetSpecId,
    /// How many identical sheets.
    pub repeat: u32,
    /// Placements.
    pub placements: Vec<Placement>,
    /// Used length along the fill axis (mm, original geometry, from the sheet's start side).
    pub used_length: f64,
    /// Clean remnant beyond the used length + spacing (length along the fill axis, width), mm, when it is at
    /// least the minimum remnant size.
    pub remnant: Option<(f64, f64)>,
}

/// Instances of one item that were not placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unplaced {
    /// Item.
    pub item: ItemId,
    /// How many.
    pub count: u32,
    /// Why.
    pub reason: UnplacedReason,
}

/// Statistics of a group (PLAN §6.5). Areas in mm², lengths in mm.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stats {
    /// Sheets, counting repeats.
    pub sheet_count: u32,
    /// Total full sheet area.
    pub sheet_area: f64,
    /// Net part area (outer − holes).
    pub net_part_area: f64,
    /// Gross part area (outer only).
    pub gross_part_area: f64,
    /// Net part area / sheet area.
    pub utilization_net: f64,
    /// Gross part area / sheet area.
    pub utilization_gross: f64,
    /// Used length of the last sheet.
    pub last_sheet_used_length: f64,
    /// Area of the useful remnants.
    pub useful_remnant_area: f64,
    /// Cut length (outer + holes).
    pub cut_length: f64,
    /// Pierces (closed cut contours).
    pub pierces: u64,
    /// Instances placed (counting repeats).
    pub placed: u64,
    /// Filler pieces (counting repeats). Every field above covers job parts only.
    pub filler_placed: u64,
    /// Net area of the filler pieces.
    pub filler_area: f64,
    /// Extra cut length of the filler pieces.
    pub filler_cut_length: f64,
    /// Extra pierces of the filler pieces.
    pub filler_pierces: u64,
}

impl Stats {
    /// Net utilization counting job parts and filler parts.
    pub fn utilization_with_filler(&self) -> f64 {
        if self.sheet_area > 0.0 {
            (self.net_part_area + self.filler_area) / self.sheet_area
        } else {
            0.0
        }
    }
}

/// Result of one material group.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GroupSolution {
    /// Group id.
    pub group: GroupId,
    /// Sheets, identical layouts merged.
    pub sheets: Vec<SheetLayout>,
    /// Unplaced instances.
    pub unplaced: Vec<Unplaced>,
    /// Statistics.
    pub stats: Stats,
}

/// Result of a run.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Solution {
    /// One entry per material group.
    pub groups: Vec<GroupSolution>,
    /// Master seed.
    pub seed: u64,
}

/// Canonical content of a sheet: sorted (item, pose, locked).
type SheetKey = Vec<(ItemId, Pose, bool)>;

fn mm(v: Um) -> f64 {
    v as f64 / 1000.0
}

impl Problem {
    /// Converts a working layout into a result: merges identical sheets, counts unplaced instances and
    /// computes the statistics.
    pub fn solution(&self, layout: &Layout) -> GroupSolution {
        let spacing = mm(self.cfg.margins.spacing);
        let (min_w, min_l) = (mm(self.cfg.min_remnant.0), mm(self.cfg.min_remnant.1));
        let mut sheets: Vec<SheetLayout> = Vec::new();
        let mut keys: Vec<(usize, SheetKey)> = Vec::new();
        // merged entry that holds the layout's last sheet
        let mut last = None;
        for s in &layout.sheets {
            let spec = &self.specs[s.spec];
            let mut placements: Vec<Placement> = Vec::with_capacity(s.state.placed.len());
            for p in &s.state.placed {
                let pose = Pose::new(p.at.x, p.at.y, i64::from(p.angle), p.mirror);
                let item = self.items[p.item].id;
                match self.members.get(p.item).copied().flatten() {
                    // a pair: one placement per member
                    Some(ms) => placements.extend(ms.iter().map(|m| Placement {
                        item,
                        pose: m.world(pose),
                        locked: p.locked,
                        filler: false,
                        children: Vec::new(),
                    })),
                    None => placements.push(Placement {
                        item,
                        pose,
                        locked: p.locked,
                        filler: false,
                        children: Vec::new(),
                    }),
                }
            }
            let mut key: SheetKey = placements
                .iter()
                .map(|p| (p.item, p.pose, p.locked))
                .collect();
            key.sort_by_key(|k| (k.0, k.1.x, k.1.y, k.1.rot, k.1.mirror, k.2));
            if let Some(i) = keys.iter().position(|k| k.0 == s.spec && k.1 == key) {
                sheets[i].repeat += 1;
                last = Some(i);
                continue;
            }
            // used length on original geometry, from the sheet outline's start side
            let sb = spec.outline.outer.bbox();
            let mut bb = BBox::EMPTY;
            for pl in &placements {
                let g = self
                    .items
                    .iter()
                    .find(|i| i.id == pl.item)
                    .and_then(|i| i.shapes.geometry.transform(&pl.pose.affine()));
                if let Some(g) = g {
                    bb = bb.union(g.bbox());
                }
            }
            let (start_max, sheet_len, cross_len) = match self.frame.fill {
                Axis::X => (
                    matches!(
                        self.frame.corner,
                        crate::model::Corner::BottomRight | crate::model::Corner::TopRight
                    ),
                    mm(sb.width()),
                    mm(sb.height()),
                ),
                Axis::Y => (
                    matches!(
                        self.frame.corner,
                        crate::model::Corner::TopLeft | crate::model::Corner::TopRight
                    ),
                    mm(sb.height()),
                    mm(sb.width()),
                ),
            };
            let used = if bb.is_empty() {
                0.0
            } else {
                let (lo, hi, smin, smax) = match self.frame.fill {
                    Axis::X => (bb.min.x, bb.max.x, mm(sb.min.x), mm(sb.max.x)),
                    Axis::Y => (bb.min.y, bb.max.y, mm(sb.min.y), mm(sb.max.y)),
                };
                if start_max { smax - lo } else { hi - smin }
            };
            let rest = sheet_len - used - if used > 0.0 { spacing } else { 0.0 };
            let remnant = (rest.min(cross_len) >= min_w
                && rest.max(cross_len) >= min_l
                && spec.forbidden.is_empty()
                && spec.outline.holes.is_empty())
            .then_some((rest, cross_len));
            placements.sort_by_key(|p| (p.item, p.pose.x, p.pose.y, p.pose.rot, p.pose.mirror));
            keys.push((s.spec, key));
            last = Some(sheets.len());
            sheets.push(SheetLayout {
                spec: spec.id,
                repeat: 1,
                placements,
                used_length: used,
                remnant,
            });
        }
        // unplaced counts by (item, reason), first occurrence order
        let mut unplaced: Vec<Unplaced> = Vec::new();
        for &(i, reason) in &layout.unplaced {
            let id = self.items[i].id;
            let n = self.multiplicity(i) as u32;
            match unplaced
                .iter_mut()
                .find(|u| u.item == id && u.reason == reason)
            {
                Some(u) => u.count += n,
                None => unplaced.push(Unplaced {
                    item: id,
                    count: n,
                    reason,
                }),
            }
        }
        let stats = self.stats(&sheets, last);
        GroupSolution {
            group: self.group,
            sheets,
            unplaced,
            stats,
        }
    }

    /// Statistics of merged sheets; `last` is the entry holding the last sheet.
    pub fn stats(&self, sheets: &[SheetLayout], last: Option<usize>) -> Stats {
        let mut st = Stats::default();
        for sh in sheets {
            let r = f64::from(sh.repeat);
            st.sheet_count += sh.repeat;
            if let Some(spec) = self.specs.iter().find(|s| s.id == sh.spec) {
                st.sheet_area += r * spec.outline.area2() as f64 / 2.0 / 1e6;
            }
            for p in &sh.placements {
                if let Some(it) = self.items.iter().find(|i| i.id == p.item) {
                    let g = &it.shapes.geometry;
                    st.net_part_area += r * g.net_area();
                    st.gross_part_area += r * g.gross_area();
                    st.cut_length += r * g.cut_length();
                    st.pierces += u64::from(sh.repeat) * g.pierces() as u64;
                    st.placed += u64::from(sh.repeat);
                }
            }
            if let Some((l, w)) = sh.remnant {
                st.useful_remnant_area += r * l * w;
            }
        }
        if st.sheet_area > 0.0 {
            st.utilization_net = st.net_part_area / st.sheet_area;
            st.utilization_gross = st.gross_part_area / st.sheet_area;
        }
        st.last_sheet_used_length = last
            .and_then(|i| sheets.get(i))
            .map_or(0.0, |s| s.used_length);
        st
    }
}
