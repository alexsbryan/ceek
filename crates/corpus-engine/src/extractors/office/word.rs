// SPDX-License-Identifier: AGPL-3.0-or-later
//! A Word file (`.docx`) as text.
//!
//! What a reader sees on the page, in order: paragraphs, a heading marked
//! with `#` signs as Markdown marks one, a list item or numbered clause with
//! the number Word shows for it (`7.2`, `(a)`; Word stores the rule, not the
//! number, so without this a contract's clause numbers are nowhere in its
//! text), a table a row a line with ` | ` between its cells. Then what stands
//! outside the page's flow: notes, comments with who wrote them, and the
//! page's headers and footers. A tracked change is read as accepted: text
//! marked inserted is read, text marked deleted is not.

use std::collections::HashMap;
use std::path::Path;

use super::{one_line, Content, Node, Package};
use crate::error::Result;

pub const MAIN: &str = "word/document.xml";

pub fn text(path: &Path) -> Result<String> {
    let mut package = Package::open(path)?;
    let document = package.needed(MAIN)?;
    let styles = package
        .part("word/styles.xml")?
        .map(|n| Styles::of(&n))
        .unwrap_or_default();
    let numbering = package
        .part("word/numbering.xml")?
        .map(|n| Numbering::of(&n))
        .unwrap_or_default();
    let mut page = Page {
        styles,
        numbering,
        out: Vec::new(),
    };
    if let Some(body) = document.child("body") {
        page.blocks(body);
    }
    let mut out = std::mem::take(&mut page.out);

    for (part, item, word) in [
        ("word/footnotes.xml", "footnote", "note"),
        ("word/endnotes.xml", "endnote", "end note"),
    ] {
        let Some(notes) = package.part(part)? else {
            continue;
        };
        for note in notes.children(item) {
            // `type` marks the separator lines Word keeps as notes.
            if note.attr("type").is_some_and(|t| t != "normal") {
                continue;
            }
            let said = page.inside(note);
            if !said.is_empty() {
                out.push(format!("[{word} {}] {said}", note.attr("id").unwrap_or("")));
            }
        }
    }
    if let Some(comments) = package.part("word/comments.xml")? {
        for comment in comments.children("comment") {
            let said = page.inside(comment);
            if said.is_empty() {
                continue;
            }
            let id = comment.attr("id").unwrap_or("");
            let by = comment.attr("author").unwrap_or("someone not named");
            let on = comment
                .attr("date")
                .and_then(|d| d.get(..10))
                .map(|d| format!(", {d}"))
                .unwrap_or_default();
            out.push(format!("[comment {id}] {by}{on}: {said}"));
        }
    }
    let mut related: Vec<String> = package.relations(MAIN)?.into_values().collect();
    related.sort();
    let mut margins: Vec<String> = Vec::new();
    for part in related {
        let file = part.rsplit('/').next().unwrap_or_default();
        if !(file.starts_with("header") || file.starts_with("footer")) {
            continue;
        }
        if let Some(margin) = package.part(&part)? {
            let said = page.inside(&margin);
            if !said.is_empty() && !margins.contains(&said) {
                margins.push(said);
            }
        }
    }
    if !margins.is_empty() {
        out.push(format!("[page header or footer] {}", margins.join(" / ")));
    }
    Ok(out.join("\n\n"))
}

struct Page {
    styles: Styles,
    numbering: Numbering,
    out: Vec<String>,
}

impl Page {
    /// The paragraphs and tables of `node`, and of the wrappers around them
    /// (content controls, tracked insertions).
    fn blocks(&mut self, node: &Node) {
        for n in node.nodes() {
            match n.name.as_str() {
                "p" => self.paragraph(n),
                "tbl" => self.table(n),
                "del" | "moveFrom" | "sectPr" | "tcPr" | "sdtPr" | "sdtEndPr" => {}
                _ => self.blocks(n),
            }
        }
    }

    /// The text of `node`'s blocks on one line: a cell, a note, a comment.
    fn inside(&mut self, node: &Node) -> String {
        let held = std::mem::take(&mut self.out);
        self.blocks(node);
        let own = std::mem::replace(&mut self.out, held);
        one_line(&own.join(" "))
    }

    fn paragraph(&mut self, p: &Node) {
        let props = p.child("pPr");
        let style = props
            .and_then(|pr| pr.val("pStyle"))
            .and_then(|id| self.styles.0.get(id))
            .cloned()
            .unwrap_or_default();
        let mut text = String::new();
        inline(p, &mut text);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        // The paragraph's own list, else its style's. `numId` 0 is Word's
        // way to take a paragraph out of the list its style puts it in.
        let own = props.and_then(|pr| pr.child("numPr"));
        let list = own
            .and_then(|n| n.val("numId"))
            .or(style.list.as_deref())
            .filter(|id| *id != "0")
            .map(str::to_string);
        let level = own
            .and_then(|n| n.val("ilvl"))
            .and_then(|l| l.parse().ok())
            .or_else(|| {
                list.as_deref()
                    .and_then(|id| self.numbering.level_of_style(id, &style.id))
            })
            .unwrap_or(style.list_level);
        let label = list
            .and_then(|id| self.numbering.next(&id, level))
            .map(|l| format!("{l} "))
            .unwrap_or_default();
        let heading = props
            .and_then(|pr| pr.val("outlineLvl"))
            .and_then(|l| l.parse::<usize>().ok())
            .or(style.heading)
            .filter(|l| *l < 9)
            .map(|l| format!("{} ", "#".repeat(l.min(5) + 1)))
            .unwrap_or_default();
        self.out.push(format!("{heading}{label}{text}"));
    }

    fn table(&mut self, table: &Node) {
        let mut rows = Vec::new();
        table.all("tr", &mut rows);
        let mut lines = Vec::new();
        for row in rows {
            // A row deleted as a tracked change.
            if row.child("trPr").is_some_and(|p| p.child("del").is_some()) {
                continue;
            }
            let mut cells = Vec::new();
            row.all("tc", &mut cells);
            let cells: Vec<String> = cells
                .into_iter()
                .map(|c| self.inside(c))
                .filter(|c| !c.is_empty())
                .collect();
            if !cells.is_empty() {
                lines.push(cells.join(" | "));
            }
        }
        if !lines.is_empty() {
            self.out.push(lines.join("\n"));
        }
    }
}

/// The text of a paragraph's runs, and of a text box inside one.
fn inline(node: &Node, out: &mut String) {
    for c in &node.content {
        let Content::Node(n) = c else { continue };
        match n.name.as_str() {
            "t" => out.push_str(&n.text()),
            "tab" | "ptab" => out.push(' '),
            "br" | "cr" => out.push('\n'),
            "noBreakHyphen" => out.push('-'),
            "footnoteReference" => out.push_str(&mark("note", n)),
            "endnoteReference" => out.push_str(&mark("end note", n)),
            "commentReference" => out.push_str(&mark("comment", n)),
            // `Fallback` repeats `Choice` for older programs.
            "del" | "moveFrom" | "pPr" | "rPr" | "instrText" | "Fallback" => {}
            // A text box's paragraphs stand apart from the line they hang on.
            "p" => {
                out.push('\n');
                inline(n, out);
                out.push('\n');
            }
            _ => inline(n, out),
        }
    }
}

fn mark(what: &str, n: &Node) -> String {
    format!(" [{what} {}]", n.attr("id").unwrap_or(""))
}

/// Paragraph styles by id.
#[derive(Default)]
struct Styles(HashMap<String, Style>);

#[derive(Default, Clone)]
struct Style {
    id: String,
    /// The outline level, 0 for a first-level heading.
    heading: Option<usize>,
    list: Option<String>,
    list_level: usize,
}

impl Styles {
    fn of(styles: &Node) -> Self {
        let by_id: HashMap<&str, &Node> = styles
            .children("style")
            .filter_map(|s| Some((s.attr("styleId")?, s)))
            .collect();
        Self(
            by_id
                .keys()
                .map(|id| (id.to_string(), Style::of(id, &by_id)))
                .collect(),
        )
    }
}

impl Style {
    /// The style `id`, with what it takes from the styles it is based on.
    fn of(id: &str, by_id: &HashMap<&str, &Node>) -> Self {
        let mut style = Style {
            id: id.to_string(),
            ..Style::default()
        };
        let mut at = Some(id);
        // Bounded: a file can base two styles on each other.
        for _ in 0..16 {
            let Some(node) = at.and_then(|id| by_id.get(id)) else {
                break;
            };
            let props = node.child("pPr");
            if style.heading.is_none() {
                // The name is English in every language's Word; the id is not.
                let name = node.val("name").unwrap_or_default().to_lowercase();
                style.heading = props
                    .and_then(|p| p.val("outlineLvl"))
                    .and_then(|l| l.parse().ok())
                    .or_else(|| {
                        let n: usize = name.strip_prefix("heading ")?.parse().ok()?;
                        n.checked_sub(1)
                    })
                    .or((name == "title").then_some(0));
            }
            if let (None, Some(num)) = (&style.list, props.and_then(|p| p.child("numPr"))) {
                style.list = num.val("numId").map(str::to_string);
                style.list_level = num.val("ilvl").and_then(|l| l.parse().ok()).unwrap_or(0);
            }
            at = node.val("basedOn");
        }
        style
    }
}

/// The lists of `numbering.xml`, and how far each has counted.
#[derive(Default)]
struct Numbering {
    /// List id -> the abstract list whose count it shares.
    lists: HashMap<String, String>,
    levels: HashMap<String, Vec<Level>>,
    /// List id -> level -> the start it sets for itself.
    restarts: HashMap<String, HashMap<usize, u32>>,
    counts: HashMap<String, Vec<Option<u32>>>,
    /// The lists whose own starts were applied.
    begun: Vec<String>,
}

#[derive(Default, Clone)]
struct Level {
    start: u32,
    format: String,
    /// `%1.%2` : the counts of levels 1 and 2.
    text: String,
    style: Option<String>,
}

impl Numbering {
    fn of(numbering: &Node) -> Self {
        let mut out = Self::default();
        for list in numbering.children("abstractNum") {
            let Some(id) = list.attr("abstractNumId") else {
                continue;
            };
            let mut levels = vec![Level::default(); 9];
            for level in list.children("lvl") {
                let at = level.attr("ilvl").and_then(|l| l.parse::<usize>().ok());
                if let Some(slot) = at.and_then(|at| levels.get_mut(at)) {
                    *slot = Level {
                        start: level.val("start").and_then(|s| s.parse().ok()).unwrap_or(1),
                        format: level.val("numFmt").unwrap_or("decimal").to_string(),
                        text: level.val("lvlText").unwrap_or_default().to_string(),
                        style: level.val("pStyle").map(str::to_string),
                    };
                }
            }
            out.levels.insert(id.to_string(), levels);
        }
        for list in numbering.children("num") {
            let (Some(id), Some(of)) = (list.attr("numId"), list.val("abstractNumId")) else {
                continue;
            };
            out.lists.insert(id.to_string(), of.to_string());
            for own in list.children("lvlOverride") {
                let level = own.attr("ilvl").and_then(|l| l.parse().ok());
                let start = own.val("startOverride").and_then(|s| s.parse().ok());
                if let (Some(level), Some(start)) = (level, start) {
                    out.restarts
                        .entry(id.to_string())
                        .or_default()
                        .insert(level, start);
                }
            }
        }
        out
    }

    /// The level of list `id` that belongs to the style `style`: how a
    /// heading style is tied to its level of a numbered outline.
    fn level_of_style(&self, id: &str, style: &str) -> Option<usize> {
        self.levels
            .get(self.lists.get(id)?)?
            .iter()
            .position(|l| l.style.as_deref() == Some(style))
    }

    /// The next label of list `id` at `level`: its number as Word shows it,
    /// `-` for a bullet, `None` for a list the file does not define or a
    /// level that shows nothing.
    fn next(&mut self, id: &str, level: usize) -> Option<String> {
        let list = self.lists.get(id)?.clone();
        let levels = self.levels.get(&list)?;
        let own = levels.get(level)?;
        let counts = self.counts.entry(list).or_insert_with(|| vec![None; 9]);
        if !self.begun.iter().any(|b| b == id) {
            self.begun.push(id.to_string());
            for (at, start) in self.restarts.get(id).into_iter().flatten() {
                if let Some(count) = counts.get_mut(*at) {
                    *count = start.checked_sub(1);
                }
            }
        }
        let now = counts
            .get(level)
            .copied()
            .flatten()
            .map_or(own.start, |c| c.saturating_add(1));
        if let Some(count) = counts.get_mut(level) {
            *count = Some(now);
        }
        for deeper in counts.iter_mut().skip(level + 1) {
            *deeper = None;
        }
        if own.format == "bullet" {
            return Some("-".to_string());
        }
        if own.format == "none" {
            return None;
        }
        let mut label = own.text.clone();
        for (at, l) in levels.iter().enumerate().take(level + 1) {
            let n = counts.get(at).copied().flatten().unwrap_or(l.start);
            label = label.replace(&format!("%{}", at + 1), &numeral(n, &l.format));
        }
        let label = label.trim().to_string();
        (!label.is_empty()).then_some(label)
    }
}

/// `n` in a numbering format. One this does not know is written in digits.
fn numeral(n: u32, format: &str) -> String {
    match format {
        "lowerLetter" => letters(n),
        "upperLetter" => letters(n).to_uppercase(),
        "lowerRoman" => roman(n),
        "upperRoman" => roman(n).to_uppercase(),
        "decimalZero" => format!("{n:02}"),
        _ => n.to_string(),
    }
}

/// `a` to `z`, then `aa`, `bb`: a letter repeated, as Word counts.
fn letters(n: u32) -> String {
    let Some(i) = n.checked_sub(1) else {
        return "0".to_string();
    };
    let letter = char::from(b'a' + (i % 26) as u8);
    std::iter::repeat_n(letter, (i / 26 + 1).min(8) as usize).collect()
}

fn roman(n: u32) -> String {
    if n == 0 || n > 3999 {
        return n.to_string();
    }
    let mut left = n;
    let mut out = String::new();
    for (value, numeral) in [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ] {
        while left >= value {
            out.push_str(numeral);
            left -= value;
        }
    }
    out
}
