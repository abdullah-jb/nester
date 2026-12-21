//! Import options: a plain, fully resolved copy of the `import.*` settings (PLAN §4). `nest-core` builds
//! it from settings and flags; this crate never reads settings itself (G11).

/// Tri-state for automatic behaviours (PLAN §4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Do it and report.
    #[default]
    Auto,
    /// Ask the user (the importer records the question; the UI asks).
    Ask,
    /// Do not do it.
    Off,
}

/// Role of a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// Cutting geometry.
    Cut,
    /// Marking geometry and text.
    Mark,
    /// Ignored.
    Ignore,
}

impl Role {
    /// Lower-case name.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Cut => "cut",
            Role::Mark => "mark",
            Role::Ignore => "ignore",
        }
    }
}

/// Drawing units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    /// Millimetres.
    Mm,
    /// Centimetres.
    Cm,
    /// Metres.
    M,
    /// Inches.
    Inch,
    /// Feet.
    Foot,
}

impl Units {
    /// Millimetres per unit.
    pub fn mm(self) -> f64 {
        match self {
            Units::Mm => 1.0,
            Units::Cm => 10.0,
            Units::M => 1000.0,
            Units::Inch => 25.4,
            Units::Foot => 304.8,
        }
    }
    /// Short name.
    pub fn as_str(self) -> &'static str {
        match self {
            Units::Mm => "mm",
            Units::Cm => "cm",
            Units::M => "m",
            Units::Inch => "inch",
            Units::Foot => "ft",
        }
    }
}

/// One layer rule: glob (`*` and `?`, case-insensitive) → role. First match wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerRule {
    /// Glob pattern.
    pub pattern: String,
    /// Role for matching layers.
    pub role: Role,
}

impl LayerRule {
    /// New rule.
    pub fn new(pattern: &str, role: Role) -> Self {
        LayerRule {
            pattern: pattern.to_string(),
            role,
        }
    }
}

/// The default layer rules (PLAN §4: `import.layer_rules`).
pub fn default_layer_rules() -> Vec<LayerRule> {
    vec![
        LayerRule::new("*DIM*", Role::Ignore),
        LayerRule::new("DEFPOINTS", Role::Ignore),
        LayerRule::new("*TITLE*", Role::Ignore),
        LayerRule::new("*FRAME*", Role::Ignore),
        LayerRule::new("*MARK*", Role::Mark),
        LayerRule::new("*ENGRAVE*", Role::Mark),
        LayerRule::new("*BEND*", Role::Mark),
        LayerRule::new("*ETCH*", Role::Mark),
    ]
}

/// Case-insensitive glob match with `*` (any run) and `?` (one character).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().flat_map(char::to_uppercase).collect();
    let t: Vec<char> = text.chars().flat_map(char::to_uppercase).collect();
    // Iterative wildcard matching with backtracking to the last '*'.
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Fully resolved import options.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportOptions {
    /// Units when the file declares none (`import.default_units`).
    pub default_units: Units,
    /// Endpoints closer than this are merged (`import.join_tolerance_mm`).
    pub join_tolerance_mm: f64,
    /// Largest gap closed automatically (`import.gap_close_max_mm`).
    pub gap_close_max_mm: f64,
    /// Max deviation when converting SPLINE/ELLIPSE to arcs (`import.curve_tolerance_mm`).
    pub curve_tolerance_mm: f64,
    /// Max shape difference for two parts to count as identical (`import.match_tolerance_mm`).
    pub match_tolerance_mm: f64,
    /// Layer rules (`import.layer_rules`); layers matching no rule are cut layers.
    pub layer_rules: Vec<LayerRule>,
    /// Include entities on off/frozen layers (`import.hidden_layers = include`).
    pub include_hidden_layers: bool,
    /// Marking is enabled (`features.marking`); when false, mark layers and texts are ignored.
    pub marking: bool,
    /// Import texts as marking (`import.text = mark`).
    pub text_as_mark: bool,
    /// `import.auto_fix`.
    pub auto_fix: Mode,
    /// `import.arranged_file`.
    pub arranged_file: Mode,
    /// `import.dedupe_in_file`.
    pub dedupe_in_file: Mode,
    /// `import.sheet_border`.
    pub sheet_border: Mode,
    /// `import.open_paths`.
    pub open_paths: Mode,
    /// `import.qty_from_filename`.
    pub qty_from_filename: Mode,
    /// `import.auto_orient_split`.
    pub auto_orient_split: bool,
    /// `import.qty_pattern`: regex on the file stem; the first group is the quantity.
    pub qty_pattern: String,
}

/// Default `import.qty_pattern`.
pub const DEFAULT_QTY_PATTERN: &str = r"(?i)[_\- ]x?(\d+)(pcs)?$";

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions {
            default_units: Units::Mm,
            join_tolerance_mm: 0.01,
            gap_close_max_mm: 0.1,
            curve_tolerance_mm: 0.01,
            match_tolerance_mm: 0.05,
            layer_rules: default_layer_rules(),
            include_hidden_layers: false,
            marking: true,
            text_as_mark: true,
            auto_fix: Mode::Auto,
            arranged_file: Mode::Ask,
            dedupe_in_file: Mode::Auto,
            sheet_border: Mode::Ask,
            open_paths: Mode::Ask,
            qty_from_filename: Mode::Auto,
            auto_orient_split: false,
            qty_pattern: DEFAULT_QTY_PATTERN.to_string(),
        }
    }
}

impl ImportOptions {
    /// Options with every tri-state set to `Auto` (the setting the corpus expectations assume).
    pub fn all_auto() -> Self {
        ImportOptions {
            arranged_file: Mode::Auto,
            sheet_border: Mode::Auto,
            open_paths: Mode::Auto,
            ..ImportOptions::default()
        }
    }

    /// Role of a layer by the rules (first match wins; default cut). Mark becomes ignore when marking is
    /// disabled.
    pub fn layer_role(&self, layer: &str) -> Role {
        let r = self
            .layer_rules
            .iter()
            .find(|r| glob_match(&r.pattern, layer))
            .map_or(Role::Cut, |r| r.role);
        if r == Role::Mark && !self.marking {
            Role::Ignore
        } else {
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*DIM*", "dimensions"));
        assert!(glob_match("DEFPOINTS", "Defpoints"));
        assert!(!glob_match("DEFPOINTS", "DEFPOINTS2"));
        assert!(glob_match("A?C", "abc"));
        assert!(glob_match("*", ""));
        assert!(glob_match("*mark*", "ENGRAVE-MARKING"));
        assert!(!glob_match("*mark", "markx"));
        assert!(glob_match("**a**", "xxaxx"));
    }

    #[test]
    fn default_roles() {
        let o = ImportOptions::default();
        assert_eq!(o.layer_role("OUTER"), Role::Cut);
        assert_eq!(o.layer_role("ENGRAVE-TXT"), Role::Mark);
        assert_eq!(o.layer_role("DEFPOINTS"), Role::Ignore);
        assert_eq!(o.layer_role("FRAME"), Role::Ignore);
        assert_eq!(o.layer_role("0"), Role::Cut);
        let off = ImportOptions {
            marking: false,
            ..ImportOptions::default()
        };
        assert_eq!(off.layer_role("MARK"), Role::Ignore);
    }
}
