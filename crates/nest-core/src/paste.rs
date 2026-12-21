//! Pasting job-table values from a spreadsheet with a column mapping (PLAN §11.5, T4.4).
//!
//! The pasted text is split into a table; each column gets a [`Role`] (guessed, then confirmed by the
//! user). Rows are matched to job items by name; a row that matches nothing or has no usable value is
//! counted and reported, never guessed.

use serde::{Deserialize, Serialize};

/// Most columns kept from a pasted row.
pub const MAX_COLUMNS: usize = 12;

/// What a pasted column holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Not used.
    Ignore,
    /// Part name, used to find the row.
    Name,
    /// Required quantity.
    Qty,
    /// Priority.
    Priority,
    /// Material label.
    Material,
}

impl Role {
    /// Every role.
    pub const ALL: [Role; 5] = [
        Role::Ignore,
        Role::Name,
        Role::Qty,
        Role::Priority,
        Role::Material,
    ];

    /// Stable key.
    pub fn key(self) -> &'static str {
        match self {
            Role::Ignore => "ignore",
            Role::Name => "name",
            Role::Qty => "qty",
            Role::Priority => "priority",
            Role::Material => "material",
        }
    }
}

/// The confirmed meaning of the columns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mapping {
    /// One role per column.
    pub columns: Vec<Role>,
    /// The first row is a header.
    pub header: bool,
}

impl Mapping {
    /// A mapping can be applied: a name column and at least one value column.
    pub fn usable(&self) -> bool {
        self.columns.contains(&Role::Name)
            && self
                .columns
                .iter()
                .any(|r| matches!(r, Role::Qty | Role::Priority | Role::Material))
    }

    /// Gives `role` to a column; a role other than Ignore belongs to one column only.
    pub fn assign(&mut self, column: usize, role: Role) {
        if column >= self.columns.len() {
            return;
        }
        if role != Role::Ignore {
            for r in &mut self.columns {
                if *r == role {
                    *r = Role::Ignore;
                }
            }
        }
        self.columns[column] = role;
    }
}

/// The values of one row. `None` = the column is not mapped or the cell is not usable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Normalized part name.
    pub key: String,
    /// Quantity.
    pub qty: Option<u32>,
    /// Priority.
    pub priority: Option<i32>,
    /// Material, as written.
    pub material: Option<String>,
}

/// Normalizes a part name for matching: lowercase, without `.dxf`.
pub fn name_key(name: &str) -> String {
    let n = cell_text(name).to_lowercase();
    match n.strip_suffix(".dxf") {
        Some(s) => s.trim_end().to_string(),
        None => n,
    }
}

fn cell_text(c: &str) -> &str {
    c.trim().trim_matches('"').trim()
}

/// Splits pasted text into rows of cells (tab, else `;`, else `,`); empty lines are dropped.
pub fn table(text: &str) -> Vec<Vec<String>> {
    let sep = ['\t', ';', ',']
        .into_iter()
        .find(|s| text.contains(*s))
        .unwrap_or('\t');
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            l.split(sep)
                .take(MAX_COLUMNS)
                .map(|c| cell_text(c).to_string())
                .collect()
        })
        .collect()
}

/// Number of columns of the widest row.
pub fn width(rows: &[Vec<String>]) -> usize {
    rows.iter().map(Vec::len).max().unwrap_or(0)
}

/// A whole quantity 1..=1 000 000; spreadsheets may write `12.0`.
pub fn qty_of(cell: &str) -> Option<u32> {
    whole(cell)
        .parse::<u32>()
        .ok()
        .filter(|q| (1..=1_000_000).contains(q))
}

fn whole(cell: &str) -> &str {
    let c = cell_text(cell);
    c.strip_suffix(".0")
        .or_else(|| c.strip_suffix(",0"))
        .unwrap_or(c)
}

/// Guesses the meaning of each column: the quantity is the column with most whole numbers (the last
/// one on a tie), the name the first other column with text.
pub fn guess(rows: &[Vec<String>]) -> Mapping {
    let n = width(rows);
    let count = |col: usize, f: &dyn Fn(&str) -> bool| {
        rows.iter()
            .filter(|r| r.get(col).is_some_and(|c| f(c)))
            .count()
    };
    let mut columns = vec![Role::Ignore; n];
    let qty = (0..n)
        .map(|c| (count(c, &|s| qty_of(s).is_some()), c))
        .filter(|(k, _)| *k > 0)
        .max();
    if let Some((_, q)) = qty {
        columns[q] = Role::Qty;
    }
    let name = (0..n)
        .filter(|c| columns[*c] == Role::Ignore)
        .find(|c| count(*c, &|s| !name_key(s).is_empty()) > 0);
    if let Some(c) = name {
        columns[c] = Role::Name;
    }
    // a first row without a number in the quantity column is a header
    let header = rows.len() > 1
        && qty.is_some_and(|(_, q)| rows[0].get(q).is_none_or(|c| qty_of(c).is_none()));
    Mapping { columns, header }
}

/// Reads the rows with a mapping. Returns the usable rows and how many were skipped.
pub fn rows(table: &[Vec<String>], m: &Mapping) -> (Vec<Row>, usize) {
    let col = |role| m.columns.iter().position(|r| *r == role);
    let (name, qty, priority, material) = (
        col(Role::Name),
        col(Role::Qty),
        col(Role::Priority),
        col(Role::Material),
    );
    let mut out = Vec::new();
    let mut skipped = 0;
    for r in table.iter().skip(usize::from(m.header)) {
        let cell = |c: Option<usize>| c.and_then(|c| r.get(c)).map(String::as_str);
        let row = Row {
            key: cell(name).map(name_key).unwrap_or_default(),
            qty: cell(qty).and_then(qty_of),
            priority: cell(priority)
                .and_then(|c| whole(c).parse::<i32>().ok())
                .filter(|p| p.abs() <= 1000),
            material: cell(material).map(str::to_string).filter(|s| !s.is_empty()),
        };
        if row.key.is_empty()
            || (row.qty.is_none() && row.priority.is_none() && row.material.is_none())
        {
            skipped += 1;
        } else {
            out.push(row);
        }
    }
    (out, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_columns_are_guessed() {
        let t = table("Part\tNote\tQty\nBracket-A.dxf\tleft\t12\nplate 3\t\t4\n\n");
        let m = guess(&t);
        assert_eq!(m.columns, [Role::Name, Role::Ignore, Role::Qty]);
        assert!(m.header && m.usable());
        let (r, skipped) = rows(&t, &m);
        assert_eq!(skipped, 0);
        assert_eq!(r[0].key, "bracket-a");
        assert_eq!(r[0].qty, Some(12));
        assert_eq!(r[1].key, "plate 3");
    }

    #[test]
    fn quantity_before_name() {
        let m = guess(&table("5;Flange\n2;Rib"));
        assert_eq!(m.columns, [Role::Qty, Role::Name]);
        assert!(!m.header);
    }

    #[test]
    fn priority_and_material_after_the_user_maps_them() {
        let t = table("Flange\t5\t2\tSteel 3 mm\nRib\tx\t-1\t\n");
        let mut m = guess(&t);
        m.columns = vec![Role::Ignore; 4];
        m.assign(0, Role::Name);
        m.assign(1, Role::Qty);
        m.assign(2, Role::Priority);
        m.assign(3, Role::Material);
        m.header = false;
        let (r, _) = rows(&t, &m);
        assert_eq!(r[0].priority, Some(2));
        assert_eq!(r[0].material.as_deref(), Some("Steel 3 mm"));
        assert_eq!(r[1].qty, None);
        assert_eq!(r[1].priority, Some(-1));
    }

    #[test]
    fn a_role_belongs_to_one_column() {
        let mut m = Mapping {
            columns: vec![Role::Name, Role::Qty],
            header: false,
        };
        m.assign(0, Role::Qty);
        assert_eq!(m.columns, [Role::Qty, Role::Ignore]);
        assert!(!m.usable());
        m.assign(9, Role::Name);
    }

    #[test]
    fn bad_input_is_skipped_not_panicking() {
        for text in ["", "only-name", "\t\t\n", "x\t0\ny\t-3\nz\t99999999999\n"] {
            let t = table(text);
            let m = guess(&t);
            let (r, _) = rows(&t, &m);
            assert!(r.iter().all(|r| r.qty.is_none_or(|q| q > 0)));
        }
        assert_eq!(name_key("قاعدة.DXF"), "قاعدة");
    }
}
