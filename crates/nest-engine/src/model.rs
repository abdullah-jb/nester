//! Engine request types (PLAN §6.5). Engine crates never read settings: `nest-core` fills these.

use crate::angles::AngleSet;
use crate::collide::Margins;
use crate::shapes::PartShapes;
use nest_geom::{IP, IPoly, IPolyHoles, Pose, Um};
use std::sync::Arc;

/// Stable item id (from the job).
pub type ItemId = u64;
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

/// Engine settings for one material group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NestConfig {
    /// Spacing and margins.
    pub margins: Margins,
    /// Start corner.
    pub start_corner: Corner,
    /// Fill direction.
    pub fill_dir: Axis,
}

/// A placed instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Item.
    pub item: ItemId,
    /// Pose (translation of the local origin, rotation, mirror).
    pub pose: Pose,
    /// Locked by the user (kept as is when re-nesting).
    pub locked: bool,
    /// Guests (part-in-part, v2) or pair members.
    pub children: Vec<Placement>,
}
