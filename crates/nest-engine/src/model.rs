//! Engine request types (PLAN §6.5). Engine crates never read settings: `nest-core` fills these.

use crate::angles::AngleSet;
use crate::collide::Margins;
use crate::shapes::PartShapes;
use nest_geom::{IP, IPoly, IPolyHoles, Pose, Um};
use std::sync::Arc;

/// Stable item id (from the job).
pub type ItemId = u64;
/// Ids at and above this are filler parts inside a stored solution, so they never collide with job item
/// ids when rows are added or removed.
pub const FILLER_ID_BASE: ItemId = 1 << 32;
/// Stable sheet-spec id.
pub type SheetSpecId = u64;

/// Start corner (`nest.start_corner`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Corner {
    /// x min, y min.
    #[default]
    BottomLeft,
    /// x max, y min.
    BottomRight,
    /// x min, y max.
    TopLeft,
    /// x max, y max.
    TopRight,
}

/// Fill direction (`nest.fill_direction`): the axis along which a sheet fills up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Along x.
    #[default]
    X,
    /// Along y.
    Y,
}

/// One item to nest.
#[derive(Clone, Debug)]
pub struct ItemSpec {
    /// Id.
    pub id: ItemId,
    /// Original geometry and collision shapes (local origin = outline centroid).
    pub shapes: Arc<PartShapes>,
    /// Required quantity.
    pub qty_min: u32,
    /// Maximum quantity (= `qty_min` unless flexible quantity is on).
    pub qty_max: u32,
    /// Higher goes first.
    pub priority: i32,
    /// Fully resolved angles (mode, grain, symmetry, smart angles, mirror).
    pub angles: AngleSet,
}

/// One kind of sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetSpec {
    /// Id.
    pub id: SheetSpecId,
    /// Outline (a rectangle in v1).
    pub outline: IPolyHoles,
    /// Forbidden zones.
    pub forbidden: Vec<IPolyHoles>,
    /// Sheets available (`None` = unlimited).
    pub qty: Option<u32>,
    /// Cost of one sheet (default: area in mm²).
    pub cost: f64,
    /// Higher is opened first (e.g. remnants).
    pub priority: i32,
}

impl SheetSpec {
    /// A `w × h` µm rectangle with its corner at the origin, unlimited, cost = area (mm²).
    pub fn rectangle(id: SheetSpecId, w: Um, h: Um) -> SheetSpec {
        SheetSpec {
            id,
            outline: IPolyHoles {
                outer: IPoly::new(vec![
                    IP::new(0, 0),
                    IP::new(w, 0),
                    IP::new(w, h),
                    IP::new(0, h),
                ]),
                holes: Vec::new(),
            },
            forbidden: Vec::new(),
            qty: None,
            cost: (w as f64 / 1000.0) * (h as f64 / 1000.0),
            priority: 0,
        }
    }
}

/// What the optimizer minimizes after the shortfall and the sheet cost (`nest.objective`, PLAN §8.10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Objective {
    /// Fewest sheets, then the shortest last sheet.
    #[default]
    FewestSheets,
    /// Fewest sheets, then the largest clean remnant on the last sheet.
    BestRemnant,
    /// Shortest used length (strip packing).
    ShortestLength,
}

/// What to do with the last sheet (`nest.last_sheet`, PLAN §8.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LastSheet {
    /// Push the parts to the start side so the remnant is one clean rectangle.
    #[default]
    Compact,
    /// Compact; [`crate::filler::fill`] may then fill this sheet like every other one.
    Fill,
    /// Keep the sheet as constructed.
    None,
}

/// Engine settings for one material group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NestConfig {
    /// Spacing and margins.
    pub margins: Margins,
    /// Start corner.
    pub start_corner: Corner,
    /// Fill direction.
    pub fill_dir: Axis,
    /// Objective.
    pub objective: Objective,
    /// Last-sheet strategy.
    pub last_sheet: LastSheet,
    /// Pair clustering for items with at least this quantity (`nest.pair_clustering`, `nest.pair_min_qty`);
    /// `None` = off.
    pub pair_min_qty: Option<u32>,
    /// Smallest useful remnant (width, length) in µm (`filler.min_remnant_w_mm`, `filler.min_remnant_l_mm`).
    pub min_remnant: (Um, Um),
}

impl Default for NestConfig {
    fn default() -> Self {
        NestConfig {
            margins: Margins::default(),
            start_corner: Corner::default(),
            fill_dir: Axis::default(),
            objective: Objective::default(),
            last_sheet: LastSheet::default(),
            pair_min_qty: Some(10),
            min_remnant: (200_000, 300_000),
        }
    }
}

/// A placed instance.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    /// Item.
    pub item: ItemId,
    /// Pose (translation of the local origin, rotation, mirror).
    pub pose: Pose,
    /// Locked by the user (kept as is when re-nesting).
    pub locked: bool,
    /// A gap-filler part (PLAN §9.1): never counts toward job quantities.
    pub filler: bool,
    /// Guests (part-in-part, v2) or pair members.
    pub children: Vec<Placement>,
}
