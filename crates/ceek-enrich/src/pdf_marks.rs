// SPDX-License-Identifier: AGPL-3.0-or-later
//! What pdf-extract 0.7 does not read in a page's content, marked so the
//! `pdf` extractor's page writer can (fourth batch, 2026-11-08;
//! quality/evidence-studies/RECIPES.md). Two kinds, each found in
//! FinanceBench's filings:
//!
//! - **ActualText.** Workiva's filings (Amcor's 2022 8-Ks, Oracle's 10-Ks,
//!   American Express's) draw ligatures ("ti", "tt") and small capitals with
//!   glyphs their font's ToUnicode maps to U+0000, inside a marked-content
//!   span `/Span <</ActualText (ti)>> BDC ... EMC` that gives the letters.
//!   pdftotext and MuPDF read the ActualText; pdf-extract keeps a stack of
//!   marked content and reads nothing from it, so those glyphs were stored as
//!   NULs ("Descrip\0on", "S\0\0\0\0\0\0\0\0 P\0\0\0").
//! - **A font that maps its glyphs to no characters.** McDonald's 2022 Q4
//!   release is set in Type 3 fonts with no ToUnicode whose glyphs are named
//!   `/0`, `/1`, ...: no glyph name of them is a character, and pdf-extract
//!   read each code as if it were one (control codes and punctuation).
//!   pdftotext reads the same junk.
//! - **What pdf-extract panics on, and pdftotext reads past** (2026-11-08):
//!   a colour space it cannot build (FedEx's DeviceN, AMD's Separation whose
//!   tint transform is a type 4 function) is set as DeviceGray, its colours
//!   as one gray, since colour has no bearing on text; and a font resource
//!   that is not there (AES's `/F3 0 0 R`) is not selected, its text
//!   operators dropped and counted, as pdftotext draws nothing in it. And
//!   an image XObject is not drawn: pdf-extract reads every XObject as a
//!   form, so an image's pixels were parsed as content (2026-12-09).
//!
//! - **An inline image** (2026-12-09): lopdf's parser stops at its data and
//!   drops the rest of the content unsaid, so each is cut first
//!   ([`crate::pdf_inline`]), on every page and form, marked or not.
//!
//! pdf-extract's output device sees glyphs and painted paths but no marked
//! content and no font, so each span and each text operator in such a font
//! is bracketed here by a path of one move-to at a marker abscissa, painted
//! with `f`, which pdf-extract hands to [`OutputDev::fill`]
//! (`pdf_extract::OutputDev`). The document is rewritten in memory only; the
//! file is not changed.

use std::collections::{BTreeMap, HashSet};

use pdf_extract::content::{Content, Operation};
use pdf_extract::{Dictionary, Document, Object, ObjectId, Stream};

/// The marker abscissas: no page draws at x = -91 million.
pub const ACTUAL_BEGIN: i64 = -91_000_001;
pub const ACTUAL_END: i64 = -91_000_002;
pub const UNMAPPED_BEGIN: i64 = -91_000_003;
pub const UNMAPPED_END: i64 = -91_000_004;
pub const MISSING_SHOW: i64 = -91_000_005;
/// Where an inline image with no end cut the content short ([`crate::pdf_inline`]).
pub const INLINE_UNENDED: i64 = -91_000_006;
/// A `Do` of an XObject the resources do not hold.
pub const MISSING_DRAW: i64 = -91_000_007;

/// What the marks index: a span's ActualText, a font's reason it maps to no
/// characters.
#[derive(Default, Debug)]
pub struct Marks {
    pub actual: Vec<String>,
    pub fonts: Vec<String>,
}

/// Mark every page's content, and each form XObject's it draws.
pub fn mark(doc: &mut Document) -> Marks {
    let mut marks = Marks::default();
    let mut font_index: BTreeMap<ObjectId, Option<usize>> = BTreeMap::new();
    let mut forms_done = HashSet::new();
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    for page in pages {
        let Ok(content) = doc.get_page_content(page) else {
            continue;
        };
        let resources = page_resources(doc, page);
        let passed = crate::pdf_inline::pass_over(&content);
        let content = passed.as_deref().unwrap_or(&content);
        if let Some(rewritten) =
            rewrite(doc, content, &resources, &mut marks, &mut font_index).or(passed.clone())
        {
            // A page's own new stream: a content stream two pages share is
            // not rewritten twice.
            let id = doc.add_object(Stream::new(Dictionary::new(), rewritten));
            if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(page) {
                dict.set("Contents", id);
            }
        }
        let mut forms = forms_of(doc, &resources);
        while let Some(form) = forms.pop() {
            if !forms_done.insert(form) {
                continue;
            }
            let Some((content, own)) = form_content(doc, form) else {
                continue;
            };
            let res = own.unwrap_or_else(|| resources.clone());
            forms.extend(forms_of(doc, &res));
            let passed = crate::pdf_inline::pass_over(&content);
            let content = passed.as_deref().unwrap_or(&content);
            if let Some(rewritten) =
                rewrite(doc, content, &res, &mut marks, &mut font_index).or(passed.clone())
            {
                if let Ok(Object::Stream(stream)) = doc.get_object_mut(form) {
                    stream.set_plain_content(rewritten);
                }
            }
        }
    }
    marks
}

/// The page's resources, inherited ones merged under its own, as one
/// dictionary.
fn page_resources(doc: &Document, page: ObjectId) -> Dictionary {
    let mut out = Dictionary::new();
    let Ok((own, inherited)) = doc.get_page_resources(page) else {
        return out;
    };
    // `get_page_resources` lists the page's own first, then its ancestors':
    // the nearest one wins a key.
    let mut dicts: Vec<&Dictionary> = own.into_iter().collect();
    dicts.extend(
        inherited
            .iter()
            .filter_map(|id| doc.get_dictionary(*id).ok()),
    );
    for dict in dicts.into_iter().rev() {
        for (k, v) in dict.iter() {
            out.set(k.clone(), v.clone());
        }
    }
    out
}

/// A resource category (`Font`, `XObject`, `Properties`) as a dictionary.
fn category<'a>(
    doc: &'a Document,
    resources: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Dictionary> {
    match resources.get(key).ok()? {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn forms_of(doc: &Document, resources: &Dictionary) -> Vec<ObjectId> {
    let Some(xobjects) = category(doc, resources, b"XObject") else {
        return Vec::new();
    };
    xobjects
        .iter()
        .filter_map(|(_, v)| v.as_reference().ok())
        .filter(|id| {
            doc.get_object(*id)
                .and_then(Object::as_stream)
                .is_ok_and(|s| {
                    s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form")
                })
        })
        .collect()
}

/// The names of the XObjects in `resources` that are not forms: images, and
/// PostScript, which pdf-extract would read as content.
fn images_of(doc: &Document, resources: &Dictionary) -> HashSet<Vec<u8>> {
    let Some(xobjects) = category(doc, resources, b"XObject") else {
        return HashSet::new();
    };
    xobjects
        .iter()
        .filter(|(_, v)| {
            let stream = match v {
                Object::Reference(id) => doc.get_object(*id).and_then(Object::as_stream).ok(),
                Object::Stream(s) => Some(s),
                _ => None,
            };
            stream.is_some_and(|s| {
                s.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form")
            })
        })
        .map(|(n, _)| n.clone())
        .collect()
}

/// Whether `name` is a stream among `xobjects`.
fn xobject_there(doc: &Document, xobjects: Option<&Dictionary>, name: &[u8]) -> bool {
    match xobjects.and_then(|x| x.get(name).ok()) {
        Some(Object::Reference(id)) => doc.get_object(*id).and_then(Object::as_stream).is_ok(),
        Some(Object::Stream(_)) => true,
        _ => false,
    }
}

fn form_content(doc: &Document, form: ObjectId) -> Option<(Vec<u8>, Option<Dictionary>)> {
    let stream = doc.get_object(form).and_then(Object::as_stream).ok()?;
    let content = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    let own = match stream.dict.get(b"Resources").ok() {
        Some(Object::Dictionary(d)) => Some(d.clone()),
        Some(Object::Reference(id)) => doc.get_dictionary(*id).ok().cloned(),
        _ => None,
    };
    Some((content, own))
}

fn marker(x: i64, index: usize) -> [Operation; 2] {
    [
        Operation::new("m", vec![x.into(), (index as i64).into()]),
        Operation::new("f", vec![]),
    ]
}

/// `content` with its marks, or `None` when it has none to make (or cannot
/// be parsed, which pdf-extract then reports itself).
fn rewrite(
    doc: &Document,
    content: &[u8],
    resources: &Dictionary,
    marks: &mut Marks,
    font_index: &mut BTreeMap<ObjectId, Option<usize>>,
) -> Option<Vec<u8>> {
    let fonts = category(doc, resources, b"Font");
    // The fonts this content names that need marking, by resource name.
    let mut marked: BTreeMap<Vec<u8>, Shown> = BTreeMap::new();
    if let Some(fonts) = fonts {
        for (name, v) in fonts.iter() {
            let (id, dict) = match v {
                Object::Reference(id) => (Some(*id), doc.get_dictionary(*id).ok()),
                Object::Dictionary(d) => (None, Some(d)),
                _ => (None, None),
            };
            let shown_name = String::from_utf8_lossy(name);
            let Some(dict) = dict else {
                // AES's 2019 10-K: `/F3 0 0 R`, a font that is not there,
                // which pdftotext reports and draws nothing in.
                marks.fonts.push(format!(
                    "font /{shown_name} is missing (its resource names no font dictionary)"
                ));
                marked.insert(name.clone(), Shown::Missing(marks.fonts.len() - 1));
                continue;
            };
            let index = match id.and_then(|id| font_index.get(&id).copied()) {
                Some(known) => known,
                None => {
                    let index = no_characters(doc, dict).map(|why| {
                        marks.fonts.push(format!("font /{shown_name} {why}"));
                        marks.fonts.len() - 1
                    });
                    if let Some(id) = id {
                        font_index.insert(id, index);
                    }
                    index
                }
            };
            if let Some(index) = index {
                marked.insert(name.clone(), Shown::Unmapped(index));
            }
        }
    }
    let spaces = category(doc, resources, b"ColorSpace");
    let colour = spaces.is_some_and(|cs| cs.iter().any(|(n, _)| !colour_read(doc, spaces, n)));
    let spans = memchr_find(content, b"ActualText");
    let images = images_of(doc, resources);
    let xobjects = category(doc, resources, b"XObject");
    let drawn = memchr_find(content, b"Do");
    if marked.is_empty() && !spans && !colour && !drawn {
        return None;
    }
    let parsed = Content::decode(content).ok()?;
    let properties = category(doc, resources, b"Properties");
    let mut ops = Vec::with_capacity(parsed.operations.len());
    // One entry per open BMC/BDC: whether it opened a marked span.
    let mut open: Vec<bool> = Vec::new();
    // The current font's mark, and whether the fill and stroke colour
    // spaces were set to gray here; each saved by q and restored by Q.
    let mut state: (Option<Shown>, bool, bool) = (None, false, false);
    let mut saved = Vec::new();
    let mut changed = false;
    for mut op in parsed.operations {
        match op.operator.as_str() {
            "q" => saved.push(state),
            "Q" => state = saved.pop().unwrap_or(state),
            "Tf" => {
                state.0 = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| marked.get(n).copied());
                if let Some(Shown::Missing(_)) = state.0 {
                    changed = true;
                    continue; // pdf-extract panics selecting a font not there
                }
            }
            // FedEx's 2023 annual report (DeviceN) and AMD's 2022 (a
            // Separation whose tint transform is a type 4 function): pdf-
            // extract panics building a colour space it cannot, and colour
            // has no bearing on text. Such a space is read as DeviceGray,
            // its colours as one gray.
            "cs" | "CS" => {
                let read = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .is_some_and(|n| colour_read(doc, spaces, n));
                let gray = if op.operator == "cs" {
                    &mut state.1
                } else {
                    &mut state.2
                };
                *gray = !read;
                if !read {
                    op.operands = vec![Object::Name(b"DeviceGray".to_vec())];
                    changed = true;
                }
            }
            "sc" | "scn" | "SC" | "SCN" => {
                let gray = if op.operator.starts_with('s') {
                    state.1
                } else {
                    state.2
                };
                if gray {
                    op.operands = vec![Object::Integer(0)];
                    changed = true;
                }
            }
            "BMC" => open.push(false),
            "BDC" => {
                let text = if open.contains(&true) {
                    None // an outer span's ActualText stands for this one's
                } else {
                    actual_text(doc, op.operands.get(1), properties)
                };
                ops.push(op);
                match text {
                    Some(text) => {
                        marks.actual.push(text);
                        ops.extend(marker(ACTUAL_BEGIN, marks.actual.len() - 1));
                        open.push(true);
                        changed = true;
                    }
                    None => open.push(false),
                }
                continue;
            }
            "EMC" => {
                if open.pop() == Some(true) {
                    ops.extend(marker(ACTUAL_END, 0));
                }
            }
            // The Chicago Manual's 17th edition: pdf-extract draws every
            // XObject as a form, so it read an image's pixels as content and
            // panicked on five pages. An image bears no text.
            "Do" if op
                .operands
                .first()
                .and_then(|o| o.as_name().ok())
                .is_some_and(|n| images.contains(n)) =>
            {
                changed = true;
                continue;
            }
            // A report whose pages draw a form their resources do not hold:
            // pdf-extract panicked on every page and the file was lost.
            // pdftotext names the form, draws nothing and reads the text.
            "Do" if op
                .operands
                .first()
                .and_then(|o| o.as_name().ok())
                .is_none_or(|n| !xobject_there(doc, xobjects, n)) =>
            {
                ops.extend(marker(MISSING_DRAW, 0));
                changed = true;
                continue;
            }
            "Tj" | "TJ" | "'" | "\"" => match state.0 {
                Some(Shown::Unmapped(index)) => {
                    ops.extend(marker(UNMAPPED_BEGIN, index));
                    ops.push(op);
                    ops.extend(marker(UNMAPPED_END, index));
                    changed = true;
                    continue;
                }
                Some(Shown::Missing(index)) => {
                    // Shown in no font: counted, and a line move kept.
                    ops.extend(marker(MISSING_SHOW, index));
                    if op.operator != "Tj" && op.operator != "TJ" {
                        ops.push(Operation::new("T*", vec![]));
                    }
                    changed = true;
                    continue;
                }
                None => {}
            },
            _ => {}
        }
        ops.push(op);
    }
    // A span left open at the end of its stream ends there.
    for _ in open.iter().filter(|o| **o) {
        ops.extend(marker(ACTUAL_END, 0));
    }
    if !changed {
        return None;
    }
    Content { operations: ops }.encode().ok()
}

/// What a font resource needs marked: its glyphs map to no characters, or
/// it is not there. Each indexes [`Marks::fonts`].
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shown {
    Unmapped(usize),
    Missing(usize),
}

/// Whether pdf-extract builds colour space `name` without panicking: a
/// device space, Pattern, or a resource it reads (ICCBased, CalGray, CalRGB,
/// Lab, Pattern, a device space, by array or by name). It panics on DeviceN,
/// Indexed, NChannel, a missing resource, and a Separation whose tint
/// transform is a function type it lacks; a Separation is gray here.
fn colour_read(doc: &Document, spaces: Option<&Dictionary>, name: &[u8]) -> bool {
    if matches!(
        name,
        b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"Pattern"
    ) {
        return true;
    }
    let Some(value) = spaces.and_then(|cs| cs.get(name).ok()) else {
        return false;
    };
    let value = match value {
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(v) => v,
            Err(_) => return false,
        },
        v => v,
    };
    match value {
        Object::Array(a) => a.first().and_then(|o| o.as_name().ok()).is_some_and(|f| {
            matches!(
                f,
                b"ICCBased"
                    | b"CalGray"
                    | b"CalRGB"
                    | b"Lab"
                    | b"Pattern"
                    | b"DeviceGray"
                    | b"DeviceRGB"
                    | b"DeviceCMYK"
            )
        }),
        Object::Name(n) => matches!(n.as_slice(), b"DeviceGray" | b"DeviceRGB"),
        _ => false,
    }
}

fn memchr_find(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A BDC's ActualText, from its inline dictionary or the named entry of the
/// resources' `Properties`.
fn actual_text(
    doc: &Document,
    operand: Option<&Object>,
    properties: Option<&Dictionary>,
) -> Option<String> {
    let dict = match operand? {
        Object::Dictionary(d) => d,
        Object::Name(n) => match properties?.get(n).ok()? {
            Object::Dictionary(d) => d,
            Object::Reference(id) => doc.get_dictionary(*id).ok()?,
            _ => return None,
        },
        _ => return None,
    };
    let value = match dict.get(b"ActualText").ok()? {
        Object::Reference(id) => doc.get_object(*id).ok()?,
        v => v,
    };
    match value {
        Object::String(bytes, _) => Some(text_string(bytes)),
        _ => None,
    }
}

/// A PDF text string: UTF-16BE after its byte-order mark, UTF-8 after its
/// (PDF 2.0), else PDFDocEncoding, read as Latin-1, which it equals for
/// every printable code below 0x80 and from 0xA1.
fn text_string(bytes: &[u8]) -> String {
    if let Some(be) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = be
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(utf8) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(utf8).into_owned();
    }
    bytes.iter().map(|b| *b as char).collect()
}

/// Why a font maps its glyphs to no characters, or `None` when it maps
/// them: a simple font with no ToUnicode whose encoding's `Differences`
/// name no glyph by a character's name. A glyph name is a character's when
/// it starts with a letter and is not a producer's index (`g12`, `glyph12`,
/// `cid12`, `index12`, `i12`); `/0` and `/12` are indices.
fn no_characters(doc: &Document, font: &Dictionary) -> Option<String> {
    if font.has(b"ToUnicode") {
        return None;
    }
    let subtype = font.get(b"Subtype").and_then(Object::as_name).ok()?;
    if !matches!(subtype, b"Type1" | b"MMType1" | b"TrueType" | b"Type3") {
        return None;
    }
    let encoding = match font.get(b"Encoding").ok()? {
        Object::Dictionary(d) => d,
        Object::Reference(id) => doc.get_dictionary(*id).ok()?,
        _ => return None,
    };
    let differences = match encoding.get(b"Differences").ok()? {
        Object::Array(a) => a,
        Object::Reference(id) => doc.get_object(*id).and_then(Object::as_array).ok()?,
        _ => return None,
    };
    let names: Vec<&[u8]> = differences
        .iter()
        .filter_map(|o| o.as_name().ok())
        .collect();
    if names.is_empty() || names.iter().any(|n| is_character_name(n)) {
        return None;
    }
    let shown: Vec<String> = names
        .iter()
        .take(3)
        .map(|n| format!("/{}", String::from_utf8_lossy(n)))
        .collect();
    Some(format!(
        "({}) has no ToUnicode and its glyph names ({}, ...) are not characters",
        String::from_utf8_lossy(subtype),
        shown.join(", ")
    ))
}

fn is_character_name(name: &[u8]) -> bool {
    let Some(first) = name.first() else {
        return false;
    };
    if !first.is_ascii_alphabetic() && *first != b'_' && name != b".notdef" {
        return false;
    }
    let digits_at = name
        .iter()
        .position(u8::is_ascii_digit)
        .unwrap_or(name.len());
    let (stem, tail) = name.split_at(digits_at);
    let index = !tail.is_empty()
        && tail.iter().all(u8::is_ascii_digit)
        && matches!(stem, b"g" | b"glyph" | b"cid" | b"index" | b"i" | b"G");
    !index && name != b".notdef"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_names_are_not_characters() {
        for n in [
            &b"0"[..],
            b"12",
            b"g12",
            b"glyph3",
            b"cid7",
            b"i255",
            b".notdef",
        ] {
            assert!(!is_character_name(n), "{}", String::from_utf8_lossy(n));
        }
        for n in [&b"A"[..], b"one", b"uni0041", b"fi", b"a12", b"Euro", b"g"] {
            assert!(is_character_name(n), "{}", String::from_utf8_lossy(n));
        }
    }

    #[test]
    fn a_text_string_is_read_by_its_byte_order_mark() {
        assert_eq!(text_string(&[0xFE, 0xFF, 0, b't', 0, b'i']), "ti");
        assert_eq!(text_string(b"ti"), "ti");
    }
}
