// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows as text, for a spreadsheet and a CSV file read by `[extract] type =
//! "files"` (2026-12-21).
//!
//! A table is cut into pieces of at most the chunker's size, and a piece from
//! the middle of one no longer holds its header: `PO-23010 | 25 rolls | 30 Jan`
//! does not say which date that is. So each row is a line that carries its
//! column names (`ordered: 30 Jan 2023`), when the table has a row of them.

/// The rows as lines. `header` is the row whose cells name the columns: it
/// and the rows above it are written as they are, and each row after it with
/// its column's name before each cell. An empty cell is left out, so a value
/// is never read under the wrong name.
pub fn lines(rows: &[Vec<String>], header: Option<usize>) -> String {
    let names = header.and_then(|h| rows.get(h));
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let below = header.is_some_and(|h| i > h);
        let cells: Vec<String> = row
            .iter()
            .enumerate()
            .filter(|(_, cell)| !cell.is_empty())
            .map(|(column, cell)| {
                match names.and_then(|n| n.get(column)).filter(|n| !n.is_empty()) {
                    Some(name) if below => format!("{name}: {cell}"),
                    _ => cell.clone(),
                }
            })
            .collect();
        if !cells.is_empty() {
            out.push(cells.join(" | "));
        }
    }
    out.join("\n")
}

/// The row that names a sheet's columns: the first with two cells or more
/// when every one of them is words, none said twice, and the next row that
/// is not empty has no cell in a column it does not name. `None` when that
/// row is not such a one: a sheet laid out as a form has no header, and a
/// wrong name on a value is worse than none.
pub fn header_of(rows: &[Vec<String>]) -> Option<usize> {
    let filled = |row: &Vec<String>| row.iter().filter(|c| !c.is_empty()).count();
    let at = rows.iter().position(|r| filled(r) >= 2)?;
    let names = &rows[at];
    let words = names
        .iter()
        .filter(|c| !c.is_empty())
        .all(|c| c.chars().any(char::is_alphabetic) && c.chars().count() <= 80);
    let mut seen = std::collections::HashSet::new();
    let once = names
        .iter()
        .filter(|c| !c.is_empty())
        .all(|c| seen.insert(c.to_lowercase()));
    let next = rows[at + 1..].iter().find(|r| filled(r) > 0)?;
    let named = next
        .iter()
        .enumerate()
        .all(|(i, c)| c.is_empty() || names.get(i).is_some_and(|n| !n.is_empty()));
    (words && once && named).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect()
    }

    #[test]
    fn a_row_carries_its_column_names_only_when_the_table_has_them() {
        let named = rows(&[
            &["PO", "ordered"],
            &["", ""],
            &["23010", "30 Jan"],
            &["", "2 Feb"],
        ]);
        assert_eq!(header_of(&named), Some(0));
        assert_eq!(
            lines(&named, Some(0)),
            "PO | ordered\nPO: 23010 | ordered: 30 Jan\nordered: 2 Feb"
        );
        for (why, not) in [
            (
                "a form: the next row has a cell under no name",
                rows(&[&["Name", "Ines"], &["Born", "1980", "Lima"]]),
            ),
            (
                "numbers name nothing",
                rows(&[&["2019", "2020"], &["4", "5"]]),
            ),
            (
                "one name twice",
                rows(&[&["Hz", "dB", "Hz"], &["20", "3", "25"]]),
            ),
            ("nothing under it", rows(&[&["PO", "ordered"]])),
        ] {
            assert_eq!(header_of(&not), None, "{why}");
        }
        assert_eq!(lines(&rows(&[&["2019", "", "2020"]]), None), "2019 | 2020");
    }
}
