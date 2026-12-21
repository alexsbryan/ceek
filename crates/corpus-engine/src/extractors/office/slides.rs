// SPDX-License-Identifier: AGPL-3.0-or-later
//! A PowerPoint file (`.pptx`) as text: a page a slide, in the order they are
//! shown, each with its text, its tables a row a line, and its speaker notes.

use std::path::Path;

use super::{one_line, Node, Package};
use crate::error::Result;

pub const MAIN: &str = "ppt/presentation.xml";

/// The slides' texts, first to last. One with no text keeps its place.
pub fn slides(path: &Path) -> Result<Vec<String>> {
    let mut package = Package::open(path)?;
    let show = package.needed(MAIN)?;
    let parts = package.relations(MAIN)?;
    let mut out = Vec::new();
    for slide in show
        .child("sldIdLst")
        .into_iter()
        .flat_map(|l| l.children("sldId"))
    {
        // `r:id` beside the slide's own `id`: both have the local name `id`,
        // and the relationship's is the one that names a part.
        let Some(part) = slide
            .attrs
            .iter()
            .filter(|(k, _)| k == "id")
            .find_map(|(_, v)| parts.get(v))
        else {
            continue;
        };
        let mut lines = Vec::new();
        if let Some(slide) = package.part(part)? {
            blocks(&slide, &mut lines);
        }
        let mut related: Vec<String> = package.relations(part)?.into_values().collect();
        related.sort();
        for notes in related.iter().filter(|p| p.contains("/notesSlide")) {
            let Some(notes) = package.part(notes)? else {
                continue;
            };
            let mut shapes = Vec::new();
            notes.all("sp", &mut shapes);
            let mut said = Vec::new();
            for shape in shapes {
                // The notes page also repeats the slide's number and date.
                let mut kind = Vec::new();
                shape.all("ph", &mut kind);
                if kind.iter().any(|k| k.attr("type") == Some("body")) {
                    blocks(shape, &mut said);
                }
            }
            if !said.is_empty() {
                lines.push(format!("Speaker notes: {}", said.join("\n")));
            }
        }
        out.push(lines.join("\n\n"));
    }
    Ok(out)
}

fn blocks(node: &Node, out: &mut Vec<String>) {
    for n in node.nodes() {
        match n.name.as_str() {
            "p" => {
                let text = line(n);
                if !text.is_empty() {
                    out.push(text);
                }
            }
            "tbl" => {
                let rows: Vec<String> = n
                    .children("tr")
                    .map(|row| {
                        row.children("tc")
                            .map(|cell| {
                                let mut said = Vec::new();
                                blocks(cell, &mut said);
                                said.join(" ")
                            })
                            .filter(|c| !c.is_empty())
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .filter(|r| !r.is_empty())
                    .collect();
                if !rows.is_empty() {
                    out.push(rows.join("\n"));
                }
            }
            "Fallback" => {}
            _ => blocks(n, out),
        }
    }
}

fn line(p: &Node) -> String {
    let mut out = String::new();
    for n in p.nodes() {
        match n.name.as_str() {
            "br" => out.push(' '),
            // A run, or a field such as the slide's date.
            "r" | "fld" => {
                for t in n.children("t") {
                    out.push_str(&t.text());
                }
            }
            _ => {}
        }
    }
    one_line(&out)
}
