//! DXF reader (to part candidates and an import report) and DXF writer (PLAN §7, §10.2).
//!
//! The reader is our own (ADR-001): ASCII and binary DXF, code pages, OCS, blocks with MINSERT, splines and
//! ellipses converted to arcs. It never panics on user input; problems become [`Issue`]s.

#![warn(missing_docs)]

pub mod border;
pub mod chain;
pub mod curves;
pub mod group;
pub mod import;
pub mod issue;
pub mod options;
pub mod parts;
pub mod read;
pub mod report;
pub mod structure;
pub mod tags;
pub mod text;
pub mod write;

pub use chain::{Chained, CutContour, Mark, OpenChain, chain};
pub use import::{ArrangedMode, FileImport, ImportedPart, Question, import_bytes};
pub use issue::{Issue, IssueCode, Location, Severity};
pub use options::{ImportOptions, LayerRule, Mode, Role, Units};
pub use parts::{PartCandidate, Tree};
pub use read::{Flat, Geom, Item, LayerInfo, Source, UnitsInfo, read, read_guarded};
pub use report::{ImportReport, IssueReport, PartMetrics, PartReport};
pub use write::{
    ContourMode, Corner, DxfVersion, PartOut, Placement, SheetOut, WriteOptions, WriteWarning,
    Written, write_combined, write_sheet,
};

/// Crate version, for diagnostics.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
