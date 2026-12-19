//! Stages 16–17 (PLAN §7.1): part metrics and the import report.
//!
//! The report is a flat, serializable view of a [`FileImport`] for the CLI (`nest-cli import --json`), logs
//! and tests. Messages are English (`Issue::message_en`); the UI renders issues from `code` + `args` through
//! i18n instead.

use crate::import::{ArrangedMode, FileImport, ImportedPart, Question};
use crate::issue::{Issue, Location, Severity};
use serde::Serialize;
use std::collections::BTreeMap;

/// Rounds a length or area for the report (0.0001 precision).
fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// Stage 16: metrics of one part (one instance).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartMetrics {
    /// Gross area (outlines only), mm².
    pub area_mm2: f64,
    /// Net area (outlines minus holes), mm².
    pub net_area_mm2: f64,
    /// Bounding box width, mm.
    pub width_mm: f64,
    /// Bounding box height, mm.
    pub height_mm: f64,
    /// Cut length (outlines and holes), mm.
    pub cut_length_mm: f64,
    /// Pierces (closed cut contours).
    pub pierces: usize,
    /// Rotational symmetry order (0 = circle, 1 = none).
    pub symmetry: u32,
    /// Mirror image equals the part up to a rotation.
    pub mirror_symmetric: bool,
}

impl PartMetrics {
    /// Metrics of an imported part.
    pub fn of(p: &ImportedPart) -> PartMetrics {
        let g = &p.geometry;
        let b = g.bbox();
        PartMetrics {
            area_mm2: r4(g.gross_area()),
            net_area_mm2: r4(g.net_area()),
            width_mm: r4(b.width()),
            height_mm: r4(b.height()),
            cut_length_mm: r4(g.cut_length()),
            pierces: g.pierces(),
            symmetry: p.symmetry,
            mirror_symmetric: p.mirror_symmetric,
        }
    }
}

/// One part in the report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartReport {
    /// Name.
    pub name: String,
    /// Quantity.
    pub quantity: u32,
    /// Layer of the outline.
    pub layer: String,
    /// Islands (separate pieces of material in one part).
    pub islands: usize,
    /// Holes (all islands).
    pub holes: usize,
    /// Marking paths.
    pub marks: usize,
    /// Texts.
    pub texts: usize,
    /// Open paths waiting for an answer.
    pub pending_marks: usize,
    /// Index of the linked mirror-image part.
    pub mirror_of: Option<usize>,
    /// Metrics.
    pub metrics: PartMetrics,
}

/// Where an issue is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocationReport {
    /// A point in drawing coordinates (mm).
    Point {
        /// x.
        x: f64,
        /// y.
        y: f64,
    },
    /// A box in drawing coordinates (mm).
    Box {
        /// Min x.
        min_x: f64,
        /// Min y.
        min_y: f64,
        /// Max x.
        max_x: f64,
        /// Max y.
        max_y: f64,
    },
    /// A line of an ASCII DXF.
    Line {
        /// 1-based line number.
        line: u64,
    },
    /// A byte offset of a binary DXF.
    Byte {
        /// Offset.
        offset: u64,
    },
}

impl From<&Location> for LocationReport {
    fn from(l: &Location) -> Self {
        match *l {
            Location::Point(p) => LocationReport::Point {
                x: r4(p.x),
                y: r4(p.y),
            },
            Location::Box(a, b) => LocationReport::Box {
                min_x: r4(a.x),
                min_y: r4(a.y),
                max_x: r4(b.x),
                max_y: r4(b.y),
            },
            Location::Source {
                at,
                byte_offset: false,
            } => LocationReport::Line { line: at },
            Location::Source {
                at,
                byte_offset: true,
            } => LocationReport::Byte { offset: at },
        }
    }
}

/// One issue in the report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueReport {
    /// Code (`IMP001`…).
    pub code: &'static str,
    /// `info`, `warning` or `error`.
    pub severity: &'static str,
    /// English message (CLI and logs).
    pub message: String,
    /// Fixed automatically.
    pub auto_fixed: bool,
    /// Part index, when the issue belongs to one part.
    pub part: Option<usize>,
    /// Location, when known.
    pub location: Option<LocationReport>,
    /// Structured arguments (for i18n).
    pub args: BTreeMap<&'static str, String>,
}

impl From<&Issue> for IssueReport {
    fn from(i: &Issue) -> Self {
        IssueReport {
            code: i.code.as_str(),
            severity: severity_str(i.severity),
            message: i.message_en(),
            auto_fixed: i.auto_fixed,
            part: i.part,
            location: i.location.as_ref().map(LocationReport::from),
            args: i.args.iter().cloned().collect(),
        }
    }
}

/// Lower-case severity name.
pub fn severity_str(s: Severity) -> &'static str {
    match s {
        Severity::Info => "info",
        Severity::Warning => "warning",
        Severity::Error => "error",
    }
}

/// One layer in the report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LayerReport {
    /// Name.
    pub name: String,
    /// `cut`, `mark` or `ignore`.
    pub role: &'static str,
    /// Off or frozen.
    pub hidden: bool,
    /// Entities (after block expansion).
    pub entities: usize,
}

/// File statistics.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Stats {
    /// Part candidates found in the drawing.
    pub candidates: usize,
    /// Unique parts after grouping.
    pub unique_parts: usize,
    /// Total pieces (sum of quantities).
    pub pieces: u64,
    /// Detected sheet border size (mm).
    pub border_mm: Option<[f64; 2]>,
    /// The border was removed.
    pub border_removed: bool,
    /// `split` or `block` for an arranged file.
    pub arranged: Option<&'static str>,
    /// Quantity found in the file name.
    pub qty_from_name: Option<u32>,
    /// Issues by severity.
    pub errors: usize,
    /// Issues by severity.
    pub warnings: usize,
    /// Issues by severity.
    pub infos: usize,
}

/// Stage 17: the import report of one file.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ImportReport {
    /// File name as given.
    pub file: String,
    /// `$ACADVER`.
    pub dxf_version: String,
    /// Binary DXF.
    pub binary: bool,
    /// Units used.
    pub units: &'static str,
    /// The units were assumed (none in the file).
    pub units_assumed: bool,
    /// Layers.
    pub layers: Vec<LayerReport>,
    /// Parts.
    pub parts: Vec<PartReport>,
    /// Issues.
    pub issues: Vec<IssueReport>,
    /// Questions for the import dialog (with their provisional answers applied).
    pub questions: Vec<Question>,
    /// Statistics.
    pub stats: Stats,
}

impl ImportReport {
    /// Builds the report of an imported file.
    pub fn new(fi: &FileImport) -> ImportReport {
        let count = |s: Severity| fi.issues.iter().filter(|i| i.severity == s).count();
        ImportReport {
            file: fi.file_name.clone(),
            dxf_version: fi.acadver.clone(),
            binary: fi.binary,
            units: fi.units.name,
            units_assumed: fi.units.assumed,
            layers: fi
                .layers
                .iter()
                .map(|l| LayerReport {
                    name: l.name.clone(),
                    role: l.role.as_str(),
                    hidden: l.hidden,
                    entities: l.entities,
                })
                .collect(),
            parts: fi
                .parts
                .iter()
                .map(|p| PartReport {
                    name: p.name.clone(),
                    quantity: p.quantity,
                    layer: p.layer.clone(),
                    islands: p.geometry.islands.len(),
                    holes: p.geometry.islands.iter().map(|i| i.holes.len()).sum(),
                    marks: p.geometry.marks.len(),
                    texts: p.geometry.texts.len(),
                    pending_marks: p.pending_marks.len(),
                    mirror_of: p.mirror_of,
                    metrics: PartMetrics::of(p),
                })
                .collect(),
            issues: fi.issues.iter().map(IssueReport::from).collect(),
            questions: fi.questions.clone(),
            stats: Stats {
                candidates: fi.candidates,
                unique_parts: fi.parts.len(),
                pieces: fi.parts.iter().map(|p| u64::from(p.quantity)).sum(),
                border_mm: fi.border.as_ref().map(|b| [r4(b.size.0), r4(b.size.1)]),
                border_removed: fi.border_removed,
                arranged: fi.arranged.map(|a| match a {
                    ArrangedMode::Split => "split",
                    ArrangedMode::Block => "block",
                }),
                qty_from_name: fi.qty_from_name,
                errors: count(Severity::Error),
                warnings: count(Severity::Warning),
                infos: count(Severity::Info),
            },
        }
    }
}
