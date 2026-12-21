// SPDX-License-Identifier: AGPL-3.0-or-later
//! Word, PowerPoint and Excel files (`.docx`, `.pptx`, `.xlsx`) as text, for
//! `[extract] type = "files"` (2026-12-21).
//!
//! Each is a zip of XML parts. A part is parsed into a small tree
//! ([`Node`]) and the three readers walk it: [`word`], [`slides`],
//! [`sheet`]. No crate was added: `zip` and `quick-xml` were here already.
//!
//! Two limits, each an error that names itself: a part larger than
//! [`MAX_PART_BYTES`] once unpacked (a small zip can unpack to any size), and
//! elements nested deeper than [`MAX_DEPTH`] (the walks recurse).

pub mod sheet;
pub mod slides;
pub mod word;

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read as _};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::error::{Error, Result};

const MAX_PART_BYTES: u64 = 128 * 1024 * 1024;
const MAX_DEPTH: usize = 200;

/// The first bytes of an OLE file: the older `.doc`, `.xls` and `.ppt`, and
/// any newer Office file saved with a password.
const OLE: [u8; 4] = [0xd0, 0xcf, 0x11, 0xe0];

fn fault(why: impl std::fmt::Display) -> Error {
    Error::Extraction(why.to_string())
}

/// An Office file, open.
pub struct Package {
    zip: zip::ZipArchive<BufReader<File>>,
}

impl Package {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).map_err(fault)?;
        let mut head = [0u8; 4];
        let read = file.read(&mut head).map_err(fault)?;
        if read == 4 && head == OLE {
            return Err(fault(
                "protected with a password, or in the format Office used before 2007",
            ));
        }
        let file = File::open(path).map_err(fault)?;
        let zip = zip::ZipArchive::new(BufReader::new(file))
            .map_err(|_| fault("not an Office file, or one that is damaged"))?;
        Ok(Self { zip })
    }

    /// The part named `name`, or `None` when the file has none.
    pub fn part(&mut self, name: &str) -> Result<Option<Node>> {
        let member = match self.zip.by_name(name) {
            Ok(m) => m,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(fault(format!("{name}: {e}"))),
        };
        let mut bytes = Vec::new();
        member
            .take(MAX_PART_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| fault(format!("{name}: {e}")))?;
        if bytes.len() as u64 > MAX_PART_BYTES {
            return Err(fault(format!(
                "{name} is larger than {} MB unpacked",
                MAX_PART_BYTES / (1024 * 1024)
            )));
        }
        parse(&bytes)
            .map(Some)
            .map_err(|e| fault(format!("{name}: {e}")))
    }

    /// The part `name`, without which the file is not of its kind.
    pub fn needed(&mut self, name: &str) -> Result<Node> {
        self.part(name)?
            .ok_or_else(|| fault(format!("not a whole Office file: it holds no {name}")))
    }

    /// Relationship id -> the part it names, for the part `of`.
    pub fn relations(&mut self, of: &str) -> Result<HashMap<String, String>> {
        let (dir, file) = of.rsplit_once('/').unwrap_or(("", of));
        let Some(rels) = self.part(&format!("{dir}/_rels/{file}.rels"))? else {
            return Ok(HashMap::new());
        };
        Ok(rels
            .children("Relationship")
            .filter(|r| r.attr("TargetMode") != Some("External"))
            .filter_map(|r| Some((r.attr("Id")?.to_string(), resolved(dir, r.attr("Target")?))))
            .collect())
    }
}

/// A relationship's target as a part's name: from the root when it starts
/// with `/`, else from the folder of the part that names it.
fn resolved(dir: &str, target: &str) -> String {
    if let Some(from_root) = target.strip_prefix('/') {
        return from_root.to_string();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            step => parts.push(step),
        }
    }
    parts.join("/")
}

/// An element: its local name (`w:p` is `p`), attributes and content.
#[derive(Debug, Default)]
pub struct Node {
    pub name: String,
    attrs: Vec<(String, String)>,
    pub content: Vec<Content>,
}

#[derive(Debug)]
pub enum Content {
    Node(Node),
    Text(String),
}

impl Node {
    /// An attribute by its local name (`w:val` is `val`).
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.content.iter().filter_map(|c| match c {
            Content::Node(n) => Some(n),
            Content::Text(_) => None,
        })
    }

    pub fn children<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.nodes().filter(move |n| n.name == name)
    }

    pub fn child(&self, name: &str) -> Option<&Node> {
        self.nodes().find(|n| n.name == name)
    }

    /// The child `name`'s `val`, as most Word properties are written.
    pub fn val(&self, name: &str) -> Option<&str> {
        self.child(name)?.attr("val")
    }

    /// Every element under this one called `name`, in document order, not
    /// looking inside one that matches.
    pub fn all<'a>(&'a self, name: &str, out: &mut Vec<&'a Node>) {
        for n in self.nodes() {
            if n.name == name {
                out.push(n);
            } else {
                n.all(name, out);
            }
        }
    }

    /// The text directly inside this element.
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter_map(|c| match c {
                Content::Text(t) => Some(t.as_str()),
                Content::Node(_) => None,
            })
            .collect()
    }
}

fn parse(bytes: &[u8]) -> Result<Node> {
    let mut reader = Reader::from_reader(bytes);
    let mut open: Vec<Node> = vec![Node::default()];
    loop {
        match reader.read_event().map_err(fault)? {
            Event::Start(e) => {
                if open.len() > MAX_DEPTH {
                    return Err(fault(format!(
                        "elements nested deeper than {MAX_DEPTH}; not read"
                    )));
                }
                open.push(element(&e)?);
            }
            Event::Empty(e) => push(&mut open, Content::Node(element(&e)?)),
            Event::End(_) => {
                if open.len() > 1 {
                    if let Some(done) = open.pop() {
                        push(&mut open, Content::Node(done));
                    }
                }
            }
            Event::Text(t) => {
                let text = t.unescape().map_err(fault)?.into_owned();
                push(&mut open, Content::Text(text));
            }
            Event::CData(t) => {
                let text = String::from_utf8_lossy(&t).into_owned();
                push(&mut open, Content::Text(text));
            }
            Event::Eof => break,
            Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    if open.len() > 1 {
        return Err(fault("the XML ends before its elements do"));
    }
    // The root element, out of the holder it was gathered in.
    open.pop()
        .and_then(|holder| {
            holder.content.into_iter().find_map(|c| match c {
                Content::Node(n) => Some(n),
                Content::Text(_) => None,
            })
        })
        .ok_or_else(|| fault("no XML element in it"))
}

fn push(open: &mut [Node], content: Content) {
    if let Some(parent) = open.last_mut() {
        parent.content.push(content);
    }
}

fn element(e: &BytesStart<'_>) -> Result<Node> {
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(fault)?;
        attrs.push((
            String::from_utf8_lossy(a.key.local_name().as_ref()).into_owned(),
            a.unescape_value().map_err(fault)?.into_owned(),
        ));
    }
    Ok(Node {
        name: String::from_utf8_lossy(e.local_name().as_ref()).into_owned(),
        attrs,
        content: Vec::new(),
    })
}

/// `text` on one line, its runs of white space one space.
pub(super) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the file at `path` opens as an Office file holding `part`.
pub fn holds(path: &Path, part: &str) -> Result<()> {
    let package = Package::open(path)?;
    if package.zip.index_for_name(part).is_some() {
        return Ok(());
    }
    Err(fault(format!(
        "not a whole Office file: it holds no {part}"
    )))
}

#[cfg(test)]
#[path = "tests.rs"]
pub(crate) mod tests;
