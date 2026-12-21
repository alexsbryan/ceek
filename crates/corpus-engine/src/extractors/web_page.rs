// SPDX-License-Identifier: AGPL-3.0-or-later
//! A saved web page as text, for `[extract] type = "files"` (2026-12-21).
//!
//! Why not [`strip_html`](super::strip_html), which the `html` extractor
//! uses: it drops the tags and nothing else, so `<td>Revenue</td><td>100</td>`
//! reads `Revenue100`, and `&mdash;` stays as written. Recipes in use are read
//! with it and keep its text. Here the page is parsed as a browser parses it:
//!
//! - a heading is marked with `#` signs, a list item with `-`;
//! - a table's row is a line with ` | ` between its cells. A table that only
//!   lays the page out (it holds another table, a cell of running text, or
//!   one column) is read as the text in it;
//! - scripts, styles, menus (`<nav>`) and the part of a financial filing no
//!   browser shows (`<ix:header>`) are left out.

use ego_tree::iter::Edge;
use ego_tree::NodeRef;
use scraper::{Html, Node};

/// A cell with more text than this is running text, not a value.
const CELL_CHARS: usize = 1000;

/// The page's `<title>`, if it says one, and its text.
pub fn read(html: &str) -> (Option<String>, String) {
    let page = Html::parse_document(html);
    let title = page
        .tree
        .nodes()
        .find(|n| named(n) == Some("title"))
        .map(|n| super::office::one_line(&words(n)))
        .filter(|t| !t.is_empty());
    let mut out = Text::default();
    // What is open and not to be read, and the tables open, each with
    // whether it is one of values.
    let mut skipping = 0usize;
    let mut tables: Vec<bool> = Vec::new();
    let mut pre = 0usize;
    for edge in page.tree.root().traverse() {
        let (node, opens) = match edge {
            Edge::Open(n) => (n, true),
            Edge::Close(n) => (n, false),
        };
        if let Node::Text(t) = node.value() {
            if opens && skipping == 0 {
                if pre > 0 {
                    out.as_written(t);
                } else {
                    out.flowing(t);
                }
            }
            continue;
        }
        let Some(name) = named(&node) else { continue };
        if matches!(
            name,
            "script"
                | "style"
                | "noscript"
                | "template"
                | "svg"
                | "head"
                | "nav"
                | "select"
                | "ix:header"
        ) {
            skipping = if opens {
                skipping + 1
            } else {
                skipping.saturating_sub(1)
            };
            continue;
        }
        if skipping > 0 {
            continue;
        }
        let of_values = tables.last().copied().unwrap_or(false);
        match name {
            "table" => {
                if opens {
                    tables.push(holds_values(node));
                } else {
                    tables.pop();
                }
                out.gap("\n\n");
            }
            "tr" if of_values => out.gap("\n"),
            "td" | "th" if of_values => {
                if opens {
                    out.gap(" | ");
                }
            }
            // Inside a cell of values nothing breaks its line.
            _ if of_values => {
                if breaks(name) {
                    out.gap(" ");
                }
            }
            // The parser closes this one too, though the page never does.
            "br" => {
                if opens {
                    out.gap("\n");
                }
            }
            "pre" => {
                pre = if opens {
                    pre + 1
                } else {
                    pre.saturating_sub(1)
                };
                out.gap("\n\n");
            }
            "li" => {
                out.mark(if opens { "- " } else { "" });
                out.gap("\n");
            }
            "dt" | "dd" => out.gap("\n"),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                out.gap("\n\n");
                let level = if opens {
                    name[1..].parse().unwrap_or(1)
                } else {
                    0
                };
                out.mark(&if level > 0 {
                    format!("{} ", "#".repeat(level))
                } else {
                    String::new()
                });
            }
            _ if breaks(name) => out.gap("\n\n"),
            _ => {}
        }
    }
    (title, out.text)
}

/// The elements that stand on lines of their own.
fn breaks(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "aside"
            | "blockquote"
            | "ul"
            | "ol"
            | "dl"
            | "figure"
            | "figcaption"
            | "form"
            | "fieldset"
            | "address"
            | "details"
            | "summary"
            | "hr"
            | "tr"
            | "td"
            | "th"
            | "caption"
            | "br"
            | "li"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

fn named<'a>(node: &NodeRef<'a, Node>) -> Option<&'a str> {
    node.value().as_element().map(|e| e.name())
}

fn words(node: NodeRef<'_, Node>) -> String {
    node.descendants()
        .filter_map(|n| n.value().as_text().map(|t| t.to_string()))
        .collect()
}

/// Whether a table holds values in rows and columns, not the page's layout.
fn holds_values(table: NodeRef<'_, Node>) -> bool {
    let mut columns = 0;
    for n in table.descendants().skip(1) {
        match named(&n) {
            Some("table") => return false,
            Some("tr") => {
                let cells = n
                    .children()
                    .filter(|c| matches!(named(c), Some("td" | "th")))
                    .count();
                columns = columns.max(cells);
            }
            Some("td" | "th") => {
                let long: usize = n
                    .descendants()
                    .filter_map(|n| n.value().as_text().map(|t| t.trim().len()))
                    .sum();
                if long > CELL_CHARS {
                    return false;
                }
            }
            _ => {}
        }
    }
    columns >= 2
}

/// Text being written: a gap asked for is written only once words follow it,
/// and of several asked for together the widest is.
#[derive(Default)]
struct Text {
    text: String,
    gap: &'static str,
    mark: String,
}

impl Text {
    fn gap(&mut self, gap: &'static str) {
        let width = |g: &str| match g {
            "\n\n" => 4,
            "\n" => 3,
            " | " => 2,
            " " => 1,
            _ => 0,
        };
        if width(gap) > width(self.gap) {
            self.gap = gap;
        }
    }

    /// What the next words are led by: a heading's `#`, a list item's `-`.
    fn mark(&mut self, mark: &str) {
        self.mark = mark.to_string();
    }

    fn lead(&mut self) {
        if !self.text.is_empty() {
            self.text.push_str(self.gap);
        }
        self.gap = "";
        self.text.push_str(&self.mark);
        self.mark.clear();
    }

    fn flowing(&mut self, t: &str) {
        for (i, word) in t.split_whitespace().enumerate() {
            if i > 0 || t.starts_with(char::is_whitespace) {
                self.gap(" ");
            }
            self.lead();
            self.text.push_str(word);
        }
        if t.ends_with(char::is_whitespace) {
            self.gap(" ");
        }
    }

    fn as_written(&mut self, t: &str) {
        if t.trim().is_empty() {
            return;
        }
        self.lead();
        self.text.push_str(t.trim_end());
        if t.ends_with('\n') {
            self.gap("\n");
        }
    }
}

/// A file's text and, when it is not Unicode, the encoding it was read as.
/// UTF-8 or UTF-16 when it is that; else Windows-1252, which is how a browser
/// reads a page that names no encoding, and how Excel saves a CSV in Western
/// Europe and the Americas. A page naming another encoding is read as it says.
pub fn decoded(bytes: &[u8]) -> (String, Option<&'static str>) {
    if let Some((encoding, mark)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_without_bom_handling(&bytes[mark..]);
        return (text.into_owned(), None);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (text.to_string(), None);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_lowercase();
    let encoding = head
        .split_once("charset=")
        .map(|(_, rest)| {
            rest.trim_start_matches(['"', '\''])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
                .collect::<String>()
        })
        .and_then(|name| encoding_rs::Encoding::for_label(name.as_bytes()))
        // Its own label is wrong when it says UTF-8: it is not.
        .filter(|e| *e != encoding_rs::UTF_8)
        .unwrap_or(encoding_rs::WINDOWS_1252);
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    (text.into_owned(), Some(encoding.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reads_as_it_is_seen() {
        let (title, text) = read(
            "<html><head><title>Rates\n 2024</title><style>p{}</style></head><body>\
             <nav><a>Home</a></nav><script>var a = '<p>no</p>';</script>\
             <h2>Water <b>rates</b></h2><p>Up&nbsp;5%&mdash;from   May.</p>\
             <ul><li>Homes</li><li><p>Farms</p></li><li></li></ul>\
             <pre>a  b\n  c</pre><p>Last<br>line, AT&T.</p></body></html>",
        );
        assert_eq!(title.as_deref(), Some("Rates 2024"));
        assert_eq!(
            text,
            "## Water rates\n\nUp 5%\u{2014}from May.\n\n- Homes\n\n- Farms\n\n\
             a  b\n  c\n\nLast\nline, AT&T."
        );
    }

    #[test]
    fn a_table_of_values_keeps_its_cells_apart_and_one_of_layout_is_read_through() {
        let (_, text) = read(
            "<table><tr><td><p>Menu</p></td><td>\
             <table><tr><th>Year</th><th>Revenue</th></tr>\
             <tr><td><p>2023</p></td><td></td><td>$</td><td><div>100</div></td></tr></table>\
             <p>As filed.</p></td></tr></table>",
        );
        assert_eq!(text, "Menu\n\nYear | Revenue\n2023 | $ | 100\n\nAs filed.");
    }

    /// 5,000 and no more: the parser looks back through every open element at
    /// each tag, so its time grows with the square of the depth (200,000 ran
    /// for six minutes in a debug build, 2026-12-21).
    #[test]
    fn a_page_deeper_than_the_stack_is_read() {
        let html = format!("{}deep{}", "<div>".repeat(5_000), "</div>".repeat(5_000));
        assert_eq!(read(&html).1, "deep");
    }

    #[test]
    fn a_file_that_is_not_unicode_is_read_as_a_browser_reads_it_and_says_so() {
        assert_eq!(decoded(b"caf\xe9"), ("café".into(), Some("windows-1252")));
        assert_eq!(decoded("café".as_bytes()), ("café".into(), None));
        assert_eq!(decoded(b"\xff\xfea\0b\0"), ("ab".into(), None));
        let (text, said) = decoded(b"<meta charset=\"iso-8859-2\">\xb3");
        assert!(text.ends_with('ł'), "{text}");
        assert_eq!(said, Some("ISO-8859-2"));
    }
}
