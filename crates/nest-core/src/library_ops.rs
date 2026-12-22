//! Library rules that need no database (PLAN §11.10): pattern renaming, the quick add box and adding
//! a part to the open job.

use crate::layers::Overrides;
use crate::model::ItemRef;
use crate::project::GrainChoice;
use crate::project::{Job, JobItem};
use crate::settings::Rotation;

/// How "rename many" changes a name (§11.10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameRule {
    /// Find and replace (every occurrence; an empty `find` changes nothing).
    Replace {
        /// Text to find.
        find: String,
        /// Replacement.
        with: String,
    },
    /// Text before and after the name.
    Affix {
        /// Prefix.
        prefix: String,
        /// Suffix.
        suffix: String,
    },
    /// A pattern with `{name}`, `{code}`, `{category}`, `{w}`, `{h}`, `{n}`.
    Pattern(String),
}

/// What a rename rule can use about one part.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenameInput {
    /// Current name.
    pub name: String,
    /// Code.
    pub code: String,
    /// Category name.
    pub category: String,
    /// Width, mm.
    pub width: f64,
    /// Height, mm.
    pub height: f64,
}

impl RenameRule {
    /// The new name of the `n`-th selected part (1-based), or `None` when it would be empty (empty
    /// names are refused).
    pub fn apply(&self, p: &RenameInput, n: usize) -> Option<String> {
        let out = match self {
            RenameRule::Replace { find, with } if find.is_empty() => {
                let _ = with;
                p.name.clone()
            }
            RenameRule::Replace { find, with } => p.name.replace(find, with),
            RenameRule::Affix { prefix, suffix } => format!("{prefix}{}{suffix}", p.name),
            RenameRule::Pattern(pat) if pat.is_empty() => p.name.clone(),
            RenameRule::Pattern(pat) => expand(pat, p, n),
        };
        let out = out.trim().to_string();
        (!out.is_empty()).then_some(out)
    }
}

/// Replaces the placeholders in one pass (a value containing `{n}` is not expanded again).
fn expand(pat: &str, p: &RenameInput, n: usize) -> String {
    let mut out = String::new();
    let mut rest = pat;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let value = rest.find('}').and_then(|end| {
            let v = match &rest[1..end] {
                "name" => p.name.clone(),
                "code" => p.code.clone(),
                "category" => p.category.clone(),
                "w" => crate::library::fmt_num((p.width * 10.0).round() / 10.0),
                "h" => crate::library::fmt_num((p.height * 10.0).round() / 10.0),
                "n" => n.to_string(),
                _ => return None,
            };
            Some((v, end))
        });
        match value {
            Some((v, end)) => {
                out.push_str(&v);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Splits the quick add box text into the search words and the quantity: `bracket x20`, `bracket ×20`,
/// `bracket *20`. The quantity marker must touch the number, so "plate 100 x 20" stays a search.
pub fn parse_quick_add(input: &str) -> (String, Option<u32>) {
    let t = input.trim();
    if let Some((head, last)) = t.rsplit_once(char::is_whitespace)
        && let Some(num) = last.strip_prefix(['x', 'X', '×', '*'])
        && let Ok(q) = num.parse::<u32>()
        && (1..=1_000_000).contains(&q)
    {
        return (head.trim_end().to_string(), Some(q));
    }
    (t.to_string(), None)
}

/// A library part about to be added to a job.
#[derive(Clone, Debug)]
pub struct JobAdd<'a> {
    /// Part and revision.
    pub part: ItemRef,
    /// Name.
    pub name: &'a str,
    /// Geometry of the revision.
    pub geometry: &'a nest_geom::PartGeometry,
    /// Pieces.
    pub qty: u32,
    /// Rotational symmetry order.
    pub symmetry: u32,
    /// Mirror symmetry.
    pub mirror_symmetric: bool,
    /// The part's own item defaults.
    pub defaults: PartDefaults,
}

/// What a library part asks for in every job it is added to (T6.2: item-level overrides), stored in
/// the overrides of its current revision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PartDefaults {
    /// `None` = the job's rotation.
    #[serde(rename = "item.rotation", skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Rotation>,
    /// Grain lock.
    #[serde(rename = "item.grain")]
    pub grain: GrainChoice,
    /// Never mirror this part.
    #[serde(rename = "item.no_mirror")]
    pub no_mirror: bool,
    /// Higher is placed first.
    #[serde(rename = "item.priority")]
    pub priority: i32,
}

impl PartDefaults {
    /// Reads them from a stored layer; anything unreadable means "no defaults".
    pub fn read(o: &Overrides) -> PartDefaults {
        serde_json::from_str(&o.to_json()).unwrap_or_default()
    }

    /// `base` with these defaults written over it (other keys stay).
    pub fn write(&self, base: &Overrides) -> Result<Overrides, String> {
        let mut all: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&base.to_json()).map_err(|e| e.to_string())?;
        all.remove("item.rotation");
        if let serde_json::Value::Object(new) =
            serde_json::to_value(self).map_err(|e| e.to_string())?
        {
            all.extend(new);
        }
        Overrides::from_json(&serde_json::Value::Object(all).to_string())
    }
}

/// Adds a part to the job (§11.10.4): a line with the same part, revision and no overrides gets a
/// higher quantity instead of a second row. Returns the line's uid (`None` without an outline).
pub fn add_to_job(job: &mut Job, a: &JobAdd<'_>) -> Option<u64> {
    let qty = a.qty.max(1);
    let uid = job.next_uid();
    let mut it = JobItem::new(
        uid,
        a.name,
        a.name,
        a.geometry,
        qty,
        a.symmetry,
        a.mirror_symmetric,
    )?;
    it.part = Some(a.part.clone());
    it.rotation = a.defaults.rotation;
    it.grain = a.defaults.grain;
    it.priority = a.defaults.priority;
    it.mirror &= !a.defaults.no_mirror;
    // a line that asks for the same thing just gets a larger quantity
    if let Some(same) = job.items.iter_mut().find(|i| {
        i.part == it.part
            && i.material.is_none()
            && i.rotation == it.rotation
            && i.grain == it.grain
            && i.mirror == it.mirror
            && i.priority == it.priority
            && !i.skip
    }) {
        same.qty = same.qty.saturating_add(qty).min(1_000_000);
        return Some(same.uid);
    }
    job.items.push(it);
    Some(uid)
}

/// Copies the items of `from` into `job`: "add this nest's parts to the current job" (PLAN
/// §11.10.5). A line that asks for the same library part in the same way just grows.
pub fn add_job_items(job: &mut Job, from: &Job) {
    for source in &from.items {
        let mut it = source.clone();
        // "the job's material" must keep meaning the material the part had
        if it.material.is_none() && from.material != job.material && !job.items.is_empty() {
            it.material = Some(from.material.clone());
        }
        let same = job.items.iter_mut().find(|i| {
            i.part.is_some()
                && i.part == it.part
                && i.material == it.material
                && i.rotation == it.rotation
                && i.grain == it.grain
                && i.mirror == it.mirror
                && i.priority == it.priority
                && i.skip == it.skip
        });
        match same {
            Some(same) => same.qty = same.qty.saturating_add(it.qty).min(1_000_000),
            None => {
                it.uid = job.next_uid();
                job.items.push(it);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_rules() {
        let p = RenameInput {
            name: "bracket".into(),
            code: "B-1".into(),
            category: "Doors".into(),
            width: 120.04,
            height: 40.0,
        };
        let r = RenameRule::Pattern("{category} {name} {w}x{h} #{n} {code} {bad}".into());
        assert_eq!(
            r.apply(&p, 3).as_deref(),
            Some("Doors bracket 120x40 #3 B-1 {bad}")
        );
        let r = RenameRule::Replace {
            find: "brack".into(),
            with: "sock".into(),
        };
        assert_eq!(r.apply(&p, 1).as_deref(), Some("socket"));
        let r = RenameRule::Replace {
            find: "bracket".into(),
            with: String::new(),
        };
        assert_eq!(r.apply(&p, 1), None, "empty names are refused");
        let r = RenameRule::Affix {
            prefix: "قطعة ".into(),
            suffix: String::new(),
        };
        assert_eq!(r.apply(&p, 1).as_deref(), Some("قطعة bracket"));
    }

    #[test]
    fn quick_add_quantity() {
        assert_eq!(
            parse_quick_add(" bracket x20 "),
            ("bracket".into(), Some(20))
        );
        assert_eq!(parse_quick_add("قطعة ×5"), ("قطعة".into(), Some(5)));
        assert_eq!(
            parse_quick_add("plate 100 x 20"),
            ("plate 100 x 20".into(), None)
        );
        assert_eq!(parse_quick_add("x20"), ("x20".into(), None));
        assert_eq!(parse_quick_add("a x0"), ("a x0".into(), None));
    }

    #[test]
    fn a_nests_items_join_the_job() {
        let part = ItemRef {
            part_id: "p1".into(),
            rev: 1,
        };
        let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];
        let at = |i: usize| {
            let (x, y) = corners[i % 4];
            nest_geom::P2 { x, y }
        };
        let geometry = nest_geom::PartGeometry {
            islands: vec![nest_geom::Island {
                outer: nest_geom::Contour::new(
                    (0..4)
                        .map(|i| nest_geom::Edge::Line {
                            a: at(i),
                            b: at(i + 1),
                        })
                        .collect(),
                ),
                holes: vec![],
            }],
            ..nest_geom::PartGeometry::default()
        };
        let add = JobAdd {
            part,
            name: "plate",
            geometry: &geometry,
            qty: 3,
            symmetry: 2,
            mirror_symmetric: true,
            defaults: PartDefaults::default(),
        };
        let settings = crate::settings::AppSettings::default();
        let mut saved = Job::new(&settings);
        saved.material = "Stainless 1 mm".into();
        add_to_job(&mut saved, &add);
        // into an empty job the lines stay as they were
        let mut job = Job::new(&settings);
        add_job_items(&mut job, &saved);
        assert_eq!(job.items.len(), 1);
        assert_eq!(job.items[0].material, None);
        // into a job of another material the part keeps its own, and repeats add up
        add_job_items(&mut job, &saved);
        add_job_items(&mut job, &saved);
        assert_eq!(job.items.len(), 2);
        assert_eq!(job.items[1].material.as_deref(), Some("Stainless 1 mm"));
        assert_eq!((job.items[0].qty, job.items[1].qty), (3, 6));
        assert_ne!(job.items[0].uid, job.items[1].uid);
    }
}
