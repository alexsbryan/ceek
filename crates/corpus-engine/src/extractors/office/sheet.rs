// SPDX-License-Identifier: AGPL-3.0-or-later
//! An Excel file (`.xlsx`, `.xlsm`) as text: a sheet a part, its rows as
//! [`tables`](crate::extractors::tables) writes them.
//!
//! A cell is written as the sheet shows it where that changes what it says:
//! a date is stored as a count of days (`45020`) and is written
//! `2023-04-04`, a percentage is stored as a fraction and is written `15%`.
//! A formula is its last computed value; one never computed is written as
//! the formula, never passed over.

use std::path::Path;

use chrono::{Duration, NaiveDate};

use super::{one_line, Node, Package};
use crate::error::Result;
use crate::extractors::tables;

pub const MAIN: &str = "xl/workbook.xml";

/// No sheet has more columns: a cell naming one past it is not a cell.
const MAX_COLUMNS: usize = 16_384;

/// Each sheet's name and text, in the workbook's order. A sheet with
/// nothing in it is left out.
pub fn sheets(path: &Path) -> Result<Vec<(String, String)>> {
    let mut package = Package::open(path)?;
    let book = package.needed(MAIN)?;
    let parts = package.relations(MAIN)?;
    let shared: Vec<String> = package
        .part("xl/sharedStrings.xml")?
        .map(|n| n.children("si").map(string).collect())
        .unwrap_or_default();
    let formats = package
        .part("xl/styles.xml")?
        .map(|n| formats(&n))
        .unwrap_or_default();
    let from_1904 = book
        .child("workbookPr")
        .and_then(|p| p.attr("date1904"))
        .is_some_and(|v| v == "1" || v == "true");
    let mut out = Vec::new();
    for sheet in book
        .child("sheets")
        .into_iter()
        .flat_map(|s| s.children("sheet"))
    {
        let Some(part) = sheet.attr("id").and_then(|id| parts.get(id)) else {
            continue;
        };
        let Some(data) = package.part(part)? else {
            continue;
        };
        let rows: Vec<Vec<String>> = data
            .child("sheetData")
            .into_iter()
            .flat_map(|d| d.children("row"))
            .map(|row| cells(row, &shared, &formats, from_1904))
            .collect();
        let text = tables::lines(&rows, tables::header_of(&rows));
        if !text.is_empty() {
            out.push((sheet.attr("name").unwrap_or("Sheet").to_string(), text));
        }
    }
    Ok(out)
}

fn cells(row: &Node, shared: &[String], formats: &[Format], from_1904: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for cell in row.children("c") {
        // An empty cell is often not written, so a cell says its column.
        let at = cell.attr("r").and_then(column).unwrap_or(out.len());
        if at >= MAX_COLUMNS {
            continue;
        }
        if out.len() <= at {
            out.resize(at + 1, String::new());
        }
        let value = cell.child("v").map(Node::text);
        let format = cell
            .attr("s")
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|s| formats.get(s))
            .copied()
            .unwrap_or(Format::Plain);
        let text = match (cell.attr("t").unwrap_or("n"), value) {
            ("s", Some(v)) => v
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|i| shared.get(i))
                .cloned()
                .unwrap_or_default(),
            ("inlineStr", _) => cell.child("is").map(string).unwrap_or_default(),
            ("b", Some(v)) => if v.trim() == "1" { "TRUE" } else { "FALSE" }.to_string(),
            ("n", Some(v)) => number(v.trim(), format, from_1904),
            (_, Some(v)) => v,
            (_, None) => cell
                .child("f")
                .map(|f| format!("={}", f.text()))
                .filter(|f| f.len() > 1)
                .unwrap_or_default(),
        };
        out[at] = one_line(&text);
    }
    out
}

/// A string's text: its own, or its runs'. The reading aid some East Asian
/// strings carry (`rPh`) is not part of it.
fn string(si: &Node) -> String {
    let mut out = String::new();
    for n in si.nodes() {
        match n.name.as_str() {
            "t" => out.push_str(&n.text()),
            "r" => n.children("t").for_each(|t| out.push_str(&t.text())),
            _ => {}
        }
    }
    out
}

/// `C7` is column 2.
fn column(reference: &str) -> Option<usize> {
    let mut n = 0usize;
    for c in reference.chars().take_while(char::is_ascii_alphabetic) {
        n = n
            .checked_mul(26)?
            .checked_add(c.to_ascii_uppercase() as usize - 'A' as usize + 1)?;
    }
    n.checked_sub(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Plain,
    Date,
    Time,
    DateTime,
    Percent,
}

/// Each cell style's format, in the order cells name them.
fn formats(styles: &Node) -> Vec<Format> {
    let custom: std::collections::HashMap<&str, &str> = styles
        .child("numFmts")
        .into_iter()
        .flat_map(|f| f.children("numFmt"))
        .filter_map(|f| Some((f.attr("numFmtId")?, f.attr("formatCode")?)))
        .collect();
    styles
        .child("cellXfs")
        .into_iter()
        .flat_map(|x| x.children("xf"))
        .map(|xf| {
            let id = xf.attr("numFmtId").unwrap_or("0");
            if let Some(code) = custom.get(id) {
                return of_code(code);
            }
            // The formats every workbook has without writing them.
            match id.parse().unwrap_or(0u32) {
                9 | 10 => Format::Percent,
                14..=17 | 27..=31 | 36 | 50..=58 => Format::Date,
                18..=21 | 32..=35 | 45..=47 => Format::Time,
                22 => Format::DateTime,
                _ => Format::Plain,
            }
        })
        .collect()
}

/// What a format code shows, by its letters outside quoted words, brackets
/// (`[Red]`, `[$-409]`) and escapes. Only the first section, for positive
/// numbers, is looked at.
fn of_code(code: &str) -> Format {
    let mut bare = String::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                chars.by_ref().find(|c| *c == '"');
            }
            '[' => {
                chars.by_ref().find(|c| *c == ']');
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            ';' => break,
            c => bare.push(c.to_ascii_lowercase()),
        }
    }
    if bare.contains("general") {
        return Format::Plain;
    }
    let time = bare.contains(['h', 's']);
    let date = bare.contains(['y', 'd']) || (bare.contains('m') && !time);
    match (date, time) {
        (true, true) => Format::DateTime,
        (true, false) => Format::Date,
        (false, true) => Format::Time,
        (false, false) if bare.contains('%') => Format::Percent,
        (false, false) => Format::Plain,
    }
}

fn number(stored: &str, format: Format, from_1904: bool) -> String {
    let Ok(n) = stored.parse::<f64>() else {
        return stored.to_string();
    };
    let shown = match format {
        Format::Plain => None,
        Format::Percent => Some(format!("{}%", plain(n * 100.0))),
        Format::Date => when(n, from_1904).map(|w| w.format("%Y-%m-%d").to_string()),
        Format::DateTime => when(n, from_1904).map(|w| w.format("%Y-%m-%d %H:%M").to_string()),
        // A length of time past a day keeps its hours.
        Format::Time if n >= 1.0 => Some(format!(
            "{}:{:02}",
            (n * 24.0 + 1e-6).floor(),
            ((n * 1440.0).round() as i64).rem_euclid(60)
        )),
        Format::Time => when(n, from_1904).map(|w| w.format("%H:%M:%S").to_string()),
    };
    shown.unwrap_or_else(|| plain(n))
}

/// The day and time a count of days stands for. Excel counts a 29 February
/// 1900 that was not, so its counts are right from 1 March 1900 on, and the
/// 59 days before it are one day off here.
fn when(days: f64, from_1904: bool) -> Option<chrono::NaiveDateTime> {
    let first = if from_1904 {
        NaiveDate::from_ymd_opt(1904, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
    };
    // Year 9999 is Excel's last.
    if !(0.0..2_958_466.0).contains(&days) {
        return None;
    }
    let seconds = Duration::try_seconds((days * 86_400.0).round() as i64)?;
    first.and_hms_opt(0, 0, 0)?.checked_add_signed(seconds)
}

/// A number to the 15 digits Excel keeps: `0.1 + 0.2` is stored
/// `0.30000000000000004`, and shown `0.3`.
fn plain(n: f64) -> String {
    format!("{n:.14e}")
        .parse::<f64>()
        .map_or_else(|_| n.to_string(), |n| n.to_string())
}
