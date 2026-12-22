//! The import pipeline for one file (PLAN §7.1): stages 1–17 in order.

use crate::border::{self, BorderCandidate};
use crate::chain::{self, Chained};
use crate::issue::{Issue, IssueCode, Location};
use crate::options::{ImportOptions, Mode};
use crate::parts::{self, PartCandidate, Tree};
use crate::read::{self, LayerInfo, UnitsInfo};
use nest_geom::orig::BBox;
use nest_geom::{Affine2, Contour, MarkPath, PartGeometry};

/// How a file with several part candidates is imported (PLAN §7.1 stage 12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrangedMode {
    /// One part per candidate.
    Split,
    /// One compound part holding everything.
    Block,
}

/// Questions for the import dialog (`Ask` modes and always-ask cases).
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "question", rename_all = "snake_case")]
pub enum Question {
    /// Remove the detected sheet border? (provisional answer in the result)
    SheetBorder {
        /// Ambiguous case (perforated plate): the provisional answer keeps it as a part.
        ambiguous: bool,
    },
    /// Split the arranged file or keep it as one block?
    ArrangedFile {
        /// Number of part candidates.
        candidates: usize,
    },
    /// Open paths inside parts: marking or ignore?
    OpenPaths {
        /// Number of open paths waiting.
        count: usize,
    },
    /// Tiny closed contours in a part: holes or marking?
    TinyContours {
        /// Part index.
        part: usize,
    },
    /// Take the quantity from the file name?
    QuantityFromName {
        /// Quantity found.
        quantity: u32,
    },
    /// Group identical parts as quantities?
    DedupeInFile,
}

/// A part of the file after all stages.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedPart {
    /// Generated name: the file stem, or `stem-01`, `stem-02`… for several parts.
    pub name: String,
    /// Geometry in drawing coordinates (mm), of the first instance.
    pub geometry: PartGeometry,
    /// Quantity (instances found, or from the file name).
    pub quantity: u32,
    /// Placement of every instance: maps `geometry` onto the instance in the drawing.
    pub instances: Vec<Affine2>,
    /// Layer of the outline.
    pub layer: String,
    /// Open paths waiting for the user's answer.
    pub pending_marks: Vec<MarkPath>,
    /// Index of the part that is this part's mirror image (linked, never merged).
    pub mirror_of: Option<usize>,
    /// Rotational symmetry order n (0 = circle: any angle is equivalent; 1 = none).
    pub symmetry: u32,
    /// The mirror image equals the part up to a rotation.
    pub mirror_symmetric: bool,
    /// Indices of the part candidates (drawing objects) this part was built from.
    pub candidates: Vec<usize>,
}

/// Result of importing one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileImport {
    /// File name as given.
    pub file_name: String,
    /// Units.
    pub units: UnitsInfo,
    /// Layers.
    pub layers: Vec<LayerInfo>,
    /// Binary DXF.
    pub binary: bool,
    /// `$ACADVER`.
    pub acadver: String,
    /// Number of part candidates before arranged-file handling.
    pub candidates: usize,
    /// Parts.
    pub parts: Vec<ImportedPart>,
    /// Issues (all stages).
    pub issues: Vec<Issue>,
    /// Detected sheet border.
    pub border: Option<BorderCandidate>,
    /// The border was removed (Auto, or provisional answer of Ask).
    pub border_removed: bool,
    /// Mode used for an arranged file (`None` with a single candidate).
    pub arranged: Option<ArrangedMode>,
    /// Questions for the dialog.
    pub questions: Vec<Question>,
    /// Quantity found in the file name (whether or not it was applied).
    pub qty_from_name: Option<u32>,
}

/// File stem (name without directory and extension).
pub fn file_stem(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    }
}

/// Whether a text can be used as `import.qty_pattern`.
pub fn valid_quantity_pattern(pattern: &str) -> bool {
    // the first capture group is the quantity
    regex::Regex::new(pattern).is_ok_and(|r| r.captures_len() > 1)
}

/// Quantity from a file stem with a regex (first capture group). `None` when the pattern is invalid or
/// does not match, or the number is 0 or absurd.
pub fn quantity_from_stem(stem: &str, pattern: &str) -> Option<u32> {
    let re = regex::Regex::new(pattern).ok()?;
    let caps = re.captures(stem)?;
    let n: u32 = caps.get(1)?.as_str().parse().ok()?;
    (1..=100_000).contains(&n).then_some(n)
}

/// Imports one file (all stages). `file_name` is used for part names and the quantity rule.
pub fn import_bytes(data: &[u8], file_name: &str, opts: &ImportOptions) -> FileImport {
    let flat = read::read_guarded(data, opts);
    let mut issues = flat.issues.clone();
    let mut fi = FileImport {
        file_name: file_name.to_string(),
        units: flat.units.clone(),
        layers: flat.layers.clone(),
        binary: flat.binary,
        acadver: flat.acadver.clone(),
        candidates: 0,
        parts: Vec::new(),
        issues: Vec::new(),
        border: None,
        border_removed: false,
        arranged: None,
        questions: Vec::new(),
        qty_from_name: None,
    };
    if flat.failed {
        fi.issues = issues;
        return fi;
    }

    // Stages 5–6.
    let ch: Chained = chain::chain(&flat, opts);
    issues.extend(ch.issues.iter().cloned());
    // Stage 10 (needs simple contours before the tree).
    let (contours, si) = parts::repair_self_intersections(ch.contours.clone(), opts);
    issues.extend(si);
    // Stage 7.
    let mut tree = Tree::build(contours);

    // Stage 8: sheet border.
    if let Some(b) = border::detect(&tree) {
        let bb = tree.bbox(b.contour);
        let mut issue = Issue::new(IssueCode::Imp010)
            .arg("size", format!("{:.1} × {:.1} mm", b.size.0, b.size.1))
            .at(Location::Box(bb.min, bb.max));
        let remove = if b.ambiguous {
            fi.questions.push(Question::SheetBorder { ambiguous: true });
            false
        } else {
            match opts.sheet_border {
                Mode::Auto => {
                    issue = issue.fixed();
                    true
                }
                Mode::Ask => {
                    fi.questions
                        .push(Question::SheetBorder { ambiguous: false });
                    true
                }
                Mode::Off => false,
            }
        };
        if remove {
            tree.remove(b.contour);
        }
        fi.border_removed = remove;
        fi.border = Some(b);
        issues.push(issue);
    }

    // Stages 9 + 11.
    let (cands, pi) = parts::extract(&tree, &ch, opts);
    issues.extend(pi);
    fi.candidates = cands.len();
    let pending: usize = cands.iter().map(|c| c.pending_marks.len()).sum();
    if pending > 0 {
        fi.questions.push(Question::OpenPaths { count: pending });
    }
    for i in &issues {
        if i.code == IssueCode::Imp016
            && let Some(p) = i.part
        {
            fi.questions.push(Question::TinyContours { part: p });
        }
    }

    // Stage 13 (part 1): double-drawn copies set aside by the cleaner.
    double_drawn_issues(&ch.double_drawn, &cands, &mut issues);

    // Stage 12: arranged file.
    let stem = file_stem(file_name).to_string();
    let mut parts_out: Vec<ImportedPart> = Vec::new();
    if cands.len() > 1 {
        let mode = match opts.arranged_file {
            Mode::Auto => ArrangedMode::Split,
            Mode::Ask => {
                fi.questions.push(Question::ArrangedFile {
                    candidates: cands.len(),
                });
                ArrangedMode::Split
            }
            Mode::Off => ArrangedMode::Block,
        };
        fi.arranged = Some(mode);
        match mode {
            ArrangedMode::Split => {
                for (k, c) in cands.iter().enumerate() {
                    parts_out.push(part_from(c, k));
                }
            }
            ArrangedMode::Block => {
                let mut g = PartGeometry::default();
                let mut pend = Vec::new();
                for c in &cands {
                    g.islands.extend(c.geometry.islands.iter().cloned());
                    g.marks.extend(c.geometry.marks.iter().cloned());
                    g.texts.extend(c.geometry.texts.iter().cloned());
                    pend.extend(c.pending_marks.iter().cloned());
                }
                let mut p = part_from(&cands[0], 0);
                p.geometry = g;
                p.pending_marks = pend;
                p.candidates = (0..cands.len()).collect();
                parts_out.push(p);
            }
        }
    } else if let Some(c) = cands.first() {
        parts_out.push(part_from(c, 0));
    }

    // Stage 13 (part 2): identical parts → quantities (T1.8 fills in the grouping).
    let mut parts_out = crate::group::group_parts(parts_out, opts, &mut fi.questions);

    // Stage 14: quantity from the file name. With several unique parts the number is ignored;
    // `qty_from_name` still tells the dialog.
    fi.qty_from_name = quantity_from_stem(&stem, &opts.qty_pattern);
    if let Some(q) = fi.qty_from_name
        && parts_out.len() == 1
    {
        match opts.qty_from_filename {
            Mode::Auto => parts_out[0].quantity = q,
            Mode::Ask => fi
                .questions
                .push(Question::QuantityFromName { quantity: q }),
            Mode::Off => {}
        }
    }

    // Issues and questions found per candidate now point at the final parts.
    let mut part_of = vec![None; cands.len()];
    for (k, p) in parts_out.iter().enumerate() {
        for &c in &p.candidates {
            if let Some(slot) = part_of.get_mut(c) {
                *slot = Some(k);
            }
        }
    }
    for i in &mut issues {
        if let Some(c) = i.part {
            i.part = part_of.get(c).copied().flatten();
        }
    }
    let mut questions = Vec::with_capacity(fi.questions.len());
    for q in fi.questions.drain(..) {
        let q = match q {
            Question::TinyContours { part } => match part_of.get(part).copied().flatten() {
                Some(part) => Question::TinyContours { part },
                None => continue,
            },
            other => other,
        };
        if !questions.contains(&q) {
            questions.push(q);
        }
    }
    fi.questions = questions;

    // Names.
    let n = parts_out.len();
    for (k, p) in parts_out.iter_mut().enumerate() {
        p.name = if n == 1 {
            stem.clone()
        } else {
            format!("{stem}-{:02}", k + 1)
        };
    }

    // Stage 15: units sanity.
    units_sanity(&parts_out, &mut issues);

    // IMP017: nothing usable.
    if parts_out.is_empty() {
        issues.push(Issue::new(IssueCode::Imp017));
    }

    fi.parts = parts_out;
    fi.issues = issues;
    fi
}

fn part_from(c: &PartCandidate, index: usize) -> ImportedPart {
    ImportedPart {
        name: String::new(),
        geometry: c.geometry.clone(),
        quantity: 1,
        instances: vec![Affine2::IDENTITY],
        layer: c.layer.clone(),
        pending_marks: c.pending_marks.clone(),
        mirror_of: None,
        symmetry: 1,
        mirror_symmetric: false,
        candidates: vec![index],
    }
}

fn same_contour(a: &Contour, b: &Contour) -> bool {
    let (ba, bb) = (a.bbox(), b.bbox());
    let tol = 1e-6;
    (ba.min.x - bb.min.x).abs() < tol
        && (ba.min.y - bb.min.y).abs() < tol
        && (ba.max.x - bb.max.x).abs() < tol
        && (ba.max.y - bb.max.y).abs() < tol
        && (a.area() - b.area()).abs() < 1e-6 * a.area().max(1.0)
}

/// IMP020 for double-drawn part outlines; IMP004 for double-drawn holes.
fn double_drawn_issues(dd: &[Contour], cands: &[PartCandidate], issues: &mut Vec<Issue>) {
    let mut parts_hit = 0usize;
    let mut other = 0usize;
    let mut at = None;
    for c in dd {
        let outline = cands.iter().any(|p| {
            p.geometry
                .islands
                .first()
                .is_some_and(|isl| same_contour(&isl.outer, c))
        });
        if outline {
            parts_hit += 1;
            at.get_or_insert(c.bbox());
        } else {
            other += 1;
        }
    }
    if parts_hit > 0 {
        let mut i = Issue::new(IssueCode::Imp020)
            .arg("count", parts_hit)
            .fixed();
        if let Some(b) = at {
            i = i.at(Location::Box(b.min, b.max));
        }
        issues.push(i);
    }
    if other > 0 {
        issues.push(Issue::new(IssueCode::Imp004).arg("count", other).fixed());
    }
}

/// IMP002: all parts below 2 mm (probably inches drawn as mm → ×25.4) or a part above 20 m (÷25.4).
fn units_sanity(parts: &[ImportedPart], issues: &mut Vec<Issue>) {
    if parts.is_empty() {
        return;
    }
    let sizes: Vec<f64> = parts
        .iter()
        .map(|p| {
            let b = p.geometry.bbox();
            b.width().max(b.height())
        })
        .collect();
    let max = sizes.iter().copied().fold(0.0, f64::max);
    if max < 2.0 {
        issues.push(
            Issue::new(IssueCode::Imp002)
                .arg("size", format!("{max:.3} mm"))
                .arg("scale", "×25.4"),
        );
    } else if max > 20_000.0 {
        issues.push(
            Issue::new(IssueCode::Imp002)
                .arg("size", format!("{max:.0} mm"))
                .arg("scale", "÷25.4"),
        );
    }
}

/// Bounding box of all parts of a file.
pub fn parts_bbox(fi: &FileImport) -> BBox {
    fi.parts
        .iter()
        .fold(BBox::EMPTY, |b, p| b.union(p.geometry.bbox()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_and_quantities() {
        assert_eq!(file_stem("C:\\dxf\\bracket_x12.dxf"), "bracket_x12");
        assert_eq!(file_stem("a/b/plate.v2.DXF"), "plate.v2");
        let pat = crate::options::DEFAULT_QTY_PATTERN;
        assert_eq!(quantity_from_stem("bracket_x12", pat), Some(12));
        assert_eq!(quantity_from_stem("bracket-5pcs", pat), Some(5));
        assert_eq!(quantity_from_stem("bracket 3", pat), Some(3));
        assert_eq!(quantity_from_stem("bracket", pat), None);
        assert_eq!(quantity_from_stem("bracket_x0", pat), None);
        assert_eq!(quantity_from_stem("x", "(["), None);
    }
}
