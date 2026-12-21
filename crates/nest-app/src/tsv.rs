//! Quantity paste from a spreadsheet (PLAN §11.5, T4.4 first step).
//!
//! The user copies rows from Excel (tab-separated) or a CSV-like list and
//! pastes them on the job table. Each row names a part and a quantity; the
//! row is matched to a job item by name (case-insensitive, with or without
//! the `.dxf` extension). Rows that match nothing are counted and reported,
//! never guessed.

/// One quantity update found in pasted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QtyRow {
    /// Normalized part name (lowercase, no `.dxf`).
    pub key: String,
    pub qty: u32,
}

/// Result of parsing pasted text.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub rows: Vec<QtyRow>,
    /// Non-empty lines that had no name or no positive whole quantity
    /// (header rows usually land here).
    pub skipped: usize,
}

/// Normalizes a part name for matching.
pub fn key(name: &str) -> String {
    let n = name.trim().trim_matches('"').trim().to_lowercase();
    match n.strip_suffix(".dxf") {
        Some(s) => s.trim_end().to_string(),
        None => n,
    }
}

fn split(line: &str) -> Vec<&str> {
    for sep in ['\t', ';', ','] {
        if line.contains(sep) {
            return line.split(sep).collect();
        }
    }
    vec![line]
}

fn qty_of(cell: &str) -> Option<u32> {
    let c = cell.trim().trim_matches('"').trim();
    // "12", "12.0", "12,0" from spreadsheets; anything else is not a quantity.
    let whole = c
        .strip_suffix(".0")
        .or_else(|| c.strip_suffix(",0"))
        .unwrap_or(c);
    whole
        .parse::<u32>()
        .ok()
        .filter(|q| (1..=1_000_000).contains(q))
}

/// Parses pasted rows. The quantity is the last cell that is a whole number;
/// the name is the first other non-empty cell.
pub fn parse(text: &str) -> Parsed {
    let mut out = Parsed::default();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let cells = split(line);
        let qpos = cells.iter().rposition(|c| qty_of(c).is_some());
        let name = cells
            .iter()
            .enumerate()
            .find(|(i, c)| Some(*i) != qpos && !key(c).is_empty())
            .map(|(_, c)| key(c));
        match (name, qpos.and_then(|p| qty_of(cells[p]))) {
            (Some(key), Some(qty)) => out.rows.push(QtyRow { key, qty }),
            _ => out.skipped += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excel_rows_with_header() {
        let p = parse("Part\tQty\nBracket-A.dxf\t12\nplate 3\t4\n\n");
        assert_eq!(
            p.rows,
            vec![
                QtyRow {
                    key: "bracket-a".into(),
                    qty: 12
                },
                QtyRow {
                    key: "plate 3".into(),
                    qty: 4
                },
            ]
        );
        assert_eq!(p.skipped, 1);
    }

    #[test]
    fn code_name_qty_columns_and_csv() {
        let p = parse("P-01;Flange;5\n\"Rib\",2.0\n");
        assert_eq!(
            p.rows[0],
            QtyRow {
                key: "p-01".into(),
                qty: 5
            }
        );
        assert_eq!(
            p.rows[1],
            QtyRow {
                key: "rib".into(),
                qty: 2
            }
        );
    }

    #[test]
    fn bad_rows_are_skipped_not_panicking() {
        let p = parse("only-name\n\t\t\nx\t0\ny\t-3\nz\t99999999999\n");
        assert!(p.rows.is_empty());
        assert_eq!(p.skipped, 4);
    }

    #[test]
    fn arabic_names_match() {
        let p = parse("قاعدة.DXF\t7");
        assert_eq!(p.rows[0].key, "قاعدة");
        assert_eq!(key("قاعدة"), "قاعدة");
    }
}
