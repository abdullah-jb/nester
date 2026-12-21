//! Import issues (PLAN §7.2).
//!
//! An issue carries a stable code, a severity, structured arguments and an optional location in drawing
//! coordinates (mm). User-facing text is produced from the code and the arguments through i18n by the
//! caller (G12); [`Issue::message_en`] is an English rendering for logs and the CLI.

use nest_geom::P2;
use std::fmt;

/// Issue code (IMP001–IMP020).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IssueCode {
    /// No units in file; default used.
    Imp001,
    /// Suspicious size; probably wrong units.
    Imp002,
    /// Open contour; gap size and location.
    Imp003,
    /// Duplicate or overlapping entities removed.
    Imp004,
    /// Zero-length entities removed.
    Imp005,
    /// Self-intersecting contour.
    Imp006,
    /// Shared edges (parts touching through common lines).
    Imp007,
    /// Unsupported entities ignored.
    Imp008,
    /// Block recursion or depth > 16.
    Imp009,
    /// Sheet border detected.
    Imp010,
    /// Marking/text outside any part, ignored.
    Imp011,
    /// Tiny part (bbox < 3 mm).
    Imp012,
    /// Non-planar entity (extrusion not ±Z).
    Imp013,
    /// Arc under non-uniform scale converted via ellipse approximation.
    Imp014,
    /// Text decoded with fallback code page.
    Imp015,
    /// Many tiny closed contours inside a part.
    Imp016,
    /// No usable geometry in file.
    Imp017,
    /// File cannot be parsed.
    Imp018,
    /// Contour too small to cut.
    Imp019,
    /// Identical parts at the same location (double-drawn).
    Imp020,
}

impl IssueCode {
    /// All codes in order.
    pub const ALL: [IssueCode; 20] = [
        IssueCode::Imp001,
        IssueCode::Imp002,
        IssueCode::Imp003,
        IssueCode::Imp004,
        IssueCode::Imp005,
        IssueCode::Imp006,
        IssueCode::Imp007,
        IssueCode::Imp008,
        IssueCode::Imp009,
        IssueCode::Imp010,
        IssueCode::Imp011,
        IssueCode::Imp012,
        IssueCode::Imp013,
        IssueCode::Imp014,
        IssueCode::Imp015,
        IssueCode::Imp016,
        IssueCode::Imp017,
        IssueCode::Imp018,
        IssueCode::Imp019,
        IssueCode::Imp020,
    ];

    /// Code as text, e.g. `IMP008`.
    pub fn as_str(self) -> &'static str {
        match self {
            IssueCode::Imp001 => "IMP001",
            IssueCode::Imp002 => "IMP002",
            IssueCode::Imp003 => "IMP003",
            IssueCode::Imp004 => "IMP004",
            IssueCode::Imp005 => "IMP005",
            IssueCode::Imp006 => "IMP006",
            IssueCode::Imp007 => "IMP007",
            IssueCode::Imp008 => "IMP008",
            IssueCode::Imp009 => "IMP009",
            IssueCode::Imp010 => "IMP010",
            IssueCode::Imp011 => "IMP011",
            IssueCode::Imp012 => "IMP012",
            IssueCode::Imp013 => "IMP013",
            IssueCode::Imp014 => "IMP014",
            IssueCode::Imp015 => "IMP015",
            IssueCode::Imp016 => "IMP016",
            IssueCode::Imp017 => "IMP017",
            IssueCode::Imp018 => "IMP018",
            IssueCode::Imp019 => "IMP019",
            IssueCode::Imp020 => "IMP020",
        }
    }

    /// Default severity of the code.
    pub fn severity(self) -> Severity {
        use IssueCode::*;
        match self {
            Imp001 | Imp003 | Imp004 | Imp005 | Imp008 | Imp010 | Imp011 | Imp014 | Imp015 => {
                Severity::Info
            }
            Imp002 | Imp007 | Imp012 | Imp013 | Imp016 | Imp019 | Imp020 => Severity::Warning,
            Imp006 | Imp009 | Imp017 | Imp018 => Severity::Error,
        }
    }
}

impl fmt::Display for IssueCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Severity of an issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Informational (often an automatic fix).
    Info,
    /// Needs attention.
    Warning,
    /// The file or the part cannot be used as is.
    Error,
}

impl Severity {
    /// Lower-case name.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// Where an issue is (drawing coordinates, mm, after unit conversion).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Location {
    /// A point.
    Point(P2),
    /// A box (min, max).
    Box(P2, P2),
    /// A line in the source file (ASCII DXF) or a byte offset (binary DXF).
    Source {
        /// Line number (1-based) or byte offset.
        at: u64,
        /// True when `at` is a byte offset (binary DXF).
        byte_offset: bool,
    },
}

/// One import issue.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// Code.
    pub code: IssueCode,
    /// Severity (normally the code's default; IMP003 is info when closed automatically).
    pub severity: Severity,
    /// Location, when known.
    pub location: Option<Location>,
    /// Index of the part the issue belongs to (set by the later stages).
    pub part: Option<usize>,
    /// True when the importer fixed the problem automatically.
    pub auto_fixed: bool,
    /// Structured arguments (name, value), used for i18n messages.
    pub args: Vec<(&'static str, String)>,
}

impl Issue {
    /// New issue with the code's default severity.
    pub fn new(code: IssueCode) -> Self {
        Issue {
            code,
            severity: code.severity(),
            location: None,
            part: None,
            auto_fixed: false,
            args: Vec::new(),
        }
    }
    /// Adds an argument.
    pub fn arg(mut self, name: &'static str, value: impl ToString) -> Self {
        self.args.push((name, value.to_string()));
        self
    }
    /// Sets the location.
    pub fn at(mut self, loc: Location) -> Self {
        self.location = Some(loc);
        self
    }
    /// Sets the severity.
    pub fn severity(mut self, s: Severity) -> Self {
        self.severity = s;
        self
    }
    /// Marks the issue as fixed automatically.
    pub fn fixed(mut self) -> Self {
        self.auto_fixed = true;
        self
    }
    /// Value of an argument.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }

    /// English message for logs and the command line (the UI uses i18n keys `issue-<code>`).
    pub fn message_en(&self) -> String {
        let a = |n: &str| self.get(n).unwrap_or("?").to_string();
        use IssueCode::*;
        let base = match self.code {
            Imp001 => format!("No units in file; using {}", a("units")),
            Imp002 => format!(
                "Suspicious part size ({}); probably wrong units, suggested scale {}",
                a("size"),
                a("scale")
            ),
            Imp003 => format!("Open contour: gap of {} mm", a("gap")),
            Imp004 => format!("{} duplicate or overlapping entities removed", a("count")),
            Imp005 => format!("{} zero-length entities removed", a("count")),
            Imp006 => "Self-intersecting contour".to_string(),
            Imp007 => "Parts touch through shared edges".to_string(),
            Imp008 => format!("Unsupported entities ignored: {}", a("types")),
            Imp009 => format!("Block recursion or nesting too deep: {}", a("block")),
            Imp010 => "Sheet border detected".to_string(),
            Imp011 => format!("{} marking items outside any part ignored", a("count")),
            Imp012 => format!("Tiny part ({}): probably drawing debris", a("size")),
            Imp013 => format!(
                "{} non-planar entities skipped (extrusion not ±Z)",
                a("count")
            ),
            Imp014 => format!(
                "{} arcs under non-uniform scale converted to arcs within tolerance",
                a("count")
            ),
            Imp015 => format!("Text decoded with fallback code page {}", a("codepage")),
            Imp016 => format!(
                "{} tiny closed contours inside a part: holes or exploded text?",
                a("count")
            ),
            Imp017 => "No usable geometry in file".to_string(),
            Imp018 => format!("File cannot be parsed: {}", a("reason")),
            Imp019 => format!("Contour too small to cut ({})", a("size")),
            Imp020 => format!("{} identical parts at the same location", a("count")),
        };
        match self.location {
            Some(Location::Source {
                at,
                byte_offset: false,
            }) => format!("{base} (line {at})"),
            Some(Location::Source {
                at,
                byte_offset: true,
            }) => format!("{base} (byte {at})"),
            Some(Location::Point(p)) => format!("{base} at ({:.3}, {:.3})", p.x, p.y),
            Some(Location::Box(a, b)) => format!(
                "{base} in ({:.3}, {:.3})–({:.3}, {:.3})",
                a.x, a.y, b.x, b.y
            ),
            None => base,
        }
    }
}
