// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `pdf` extractor this host registers (recipe-format batch 3, 2026-11-07;
//! operator: "get ALL to working fully"). corpus-engine bundles no PDF reader
//! and reads `[extract] type = "custom"` through what its host registers; this
//! host registers `kind = "pdf"` with `pdf-extract` (pure Rust, over lopdf; the
//! workspace's own line, already in sovereign-core's fetch path). Each page's
//! text ends with a form feed, so corpus-engine stores one document per file
//! with its pages located (`page_starts`, and a `page` locator for every span).
//!
//! Two departures from `pdf_extract::extract_text_by_pages`, each found on the
//! FinanceBench filings (quality/evidence-studies/RECIPES.md, third batch):
//!
//! - Its plain-text writer puts a space wherever the next glyph starts more
//!   than 0.1 of the font size past the last one's advance, and a glyph whose
//!   font gives pdf-extract no width advances 0. On filings whose fonts lack
//!   widths for some letters that split words ("co mmo n sto ck": `n` and `o`
//!   read 0 wide). [`PageText`] gives such a glyph the page's mean width so
//!   far and puts a space at [`SPACE_GAP`] of the font size, and otherwise
//!   keeps pdf-extract's line rules.
//! - It stops at the first page it cannot read, so a later page error cut a
//!   filing short with no word. Here every page is read on its own, a panic
//!   caught per page; an unreadable page keeps its place as an empty page and
//!   is named in a warning, and a file with no page read is an error.
//!
//! And two it does not read at all (fourth batch, 2026-11-08), marked in the
//! content by [`crate::pdf_marks`]: a marked-content span's ActualText stands
//! for the glyphs inside it, and a glyph that maps to no character (its font
//! has no map to characters, or maps it to a control code) is never stored.
//! It is dropped and counted, and the page's note ([`UNREAD`]) says how many
//! and why, so a page of nothing but such glyphs is an empty page that says
//! so. And an inline image, whose data cut lopdf's parse short and lost the
//! rest of the page unsaid (2026-12-09), is passed over ([`crate::pdf_inline`]).
//!
//! A glyph that maps to a hyphen is read by its width ([`dash_by_width`]): The
//! Chicago Manual of Style's PDF maps its en and em dashes to U+002D, so its
//! text held 8,594 hyphens and no dash, though the glyphs measure 0.26-0.31 em
//! (hyphen), 0.41-0.44 (en dash) and 0.82 (em dash) (2026-12-09).

use std::fmt::Write as _;
use std::path::Path;

use corpus_engine::{CorpusEngine, CustomExtractorFn, Error};
use pdf_extract::{MediaBox, OutputDev, OutputError, Transform};

/// Opens a page's note, closed by the next one, before the page's text: a
/// page, or some glyphs of it, that could not be read, and why. corpus-engine
/// lists the note in the document's `unreadable_pages` (`extractors/
/// custom_file.rs`, `paged`). ASCII SUB, the character put "in place of a
/// character that is found to be invalid".
pub const UNREAD: char = '\u{1a}';

/// The gap, in units of the font size, past the last glyph's advance that
/// reads as a space between words.
pub const SPACE_GAP: f64 = 0.2;

/// The width, in units of the font size, of a glyph with none found before
/// any glyph of the page had one: about a lower-case letter's.
const DEFAULT_WIDTH: f64 = 0.5;

/// Register the `pdf` kind on `engine`.
pub fn register(engine: &CorpusEngine) {
    let extractor: CustomExtractorFn = std::sync::Arc::new(|path: &Path| pages(path));
    engine.register_extractor("pdf", extractor);
}

/// One page's text, pdf-extract's plain-text rules with a wider word gap,
/// the ActualText of a span for its glyphs, and no glyph that maps to no
/// character.
#[derive(Default)]
struct PageText {
    text: String,
    page_height: f64,
    first_char: bool,
    last_end: f64,
    last_y: f64,
    /// The sum and count of the page's glyph widths pdf-extract found.
    widths: (f64, u32),
    marks: std::sync::Arc<crate::pdf_marks::Marks>,
    /// The open span's ActualText index, and whether it is written yet.
    span: Option<(usize, bool)>,
    /// The unmapped font the glyphs being shown are in.
    unmapped_font: Option<usize>,
    /// Glyphs dropped: in each unmapped font, and mapped to control codes.
    dropped_by_font: std::collections::BTreeMap<usize, usize>,
    dropped_control: usize,
    /// Text operators dropped, shown in each font that is not there.
    dropped_shows: std::collections::BTreeMap<usize, usize>,
    /// Inline images with no end, where the content was cut short.
    unended_images: usize,
    /// Forms drawn that the file does not hold.
    missing_drawings: usize,
    /// The last glyph shown and its width, to tell a monospaced font's hyphen.
    prev: Option<(char, f64)>,
}

/// A glyph mapped to a hyphen, read by its width in units of the font size:
/// a hyphen is about a third of an em, an en dash half, an em dash one, and
/// the 2- and 3-em dashes two and three. In a monospaced font every glyph is
/// as wide, so a hyphen as wide as the letter before it stays a hyphen.
pub fn dash_by_width(width: f64, prev: Option<(char, f64)>) -> &'static str {
    let monospaced = prev.is_some_and(|(c, w)| c.is_alphabetic() && (w - width).abs() < 0.005);
    match width {
        w if w <= 0.0 || w < 0.37 || monospaced => "-",
        w if w < 0.62 => "\u{2013}",
        w if w < 1.2 => "\u{2014}",
        w if w < 2.0 => "\u{2E3A}",
        _ => "\u{2E3B}",
    }
}

impl PageText {
    fn new(marks: std::sync::Arc<crate::pdf_marks::Marks>) -> Self {
        PageText {
            marks,
            ..Default::default()
        }
    }

    /// The page's note: how many glyphs, and text operators in a font that
    /// is not there, were dropped and why, if any were.
    fn note(&self) -> Option<String> {
        let mut notes = Vec::new();
        let total = self.dropped_control + self.dropped_by_font.values().sum::<usize>();
        if total > 0 {
            let mut why: Vec<String> = self
                .dropped_by_font
                .iter()
                .map(|(f, n)| format!("{n} in {}", self.marks.fonts[*f]))
                .collect();
            if self.dropped_control > 0 {
                why.push(format!(
                    "{} that show only control codes (a ToUnicode entry or an ActualText)",
                    self.dropped_control
                ));
            }
            let glyphs = if total == 1 {
                "glyph maps"
            } else {
                "glyphs map"
            };
            notes.push(format!(
                "{total} {glyphs} to no character: {}",
                why.join("; ")
            ));
        }
        for (f, n) in &self.dropped_shows {
            let ops = if *n == 1 { "operator" } else { "operators" };
            notes.push(format!(
                "{n} text {ops} shown in no font, dropped: {}",
                self.marks.fonts[*f]
            ));
        }
        if self.unended_images > 0 {
            notes.push(
                "an inline image's data has no end (no EI after it); the content after it is not read"
                    .to_string(),
            );
        }
        if self.missing_drawings > 0 {
            notes.push(format!(
                "{} drawing(s) the page names are not in the file; any text in them is not read",
                self.missing_drawings
            ));
        }
        (!notes.is_empty()).then(|| notes.join(". "))
    }
}

impl OutputDev for PageText {
    fn begin_page(
        &mut self,
        _page_num: u32,
        media_box: &MediaBox,
        _art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.page_height = media_box.ury - media_box.lly;
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn fill(
        &mut self,
        _ctm: &Transform,
        _colorspace: &pdf_extract::ColorSpace,
        _color: &[f64],
        path: &pdf_extract::Path,
    ) -> Result<(), OutputError> {
        use crate::pdf_marks::{
            ACTUAL_BEGIN, ACTUAL_END, INLINE_UNENDED, MISSING_DRAW, MISSING_SHOW, UNMAPPED_BEGIN,
            UNMAPPED_END,
        };
        if let [pdf_extract::PathOp::MoveTo(x, index)] = path.ops[..] {
            let index = index as usize;
            match x as i64 {
                ACTUAL_BEGIN if index < self.marks.actual.len() => self.span = Some((index, false)),
                ACTUAL_END => self.span = None,
                UNMAPPED_BEGIN if index < self.marks.fonts.len() => {
                    self.unmapped_font = Some(index)
                }
                UNMAPPED_END => self.unmapped_font = None,
                MISSING_SHOW if index < self.marks.fonts.len() => {
                    *self.dropped_shows.entry(index).or_default() += 1
                }
                INLINE_UNENDED => self.unended_images += 1,
                MISSING_DRAW => self.missing_drawings += 1,
                _ => {}
            }
        }
        Ok(())
    }

    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        ch: &str,
    ) -> Result<(), OutputError> {
        // pdf-extract's own reading of the glyph's place and size: the page
        // flipped so y grows down, and the font size as the side of a square
        // of the transformed size's area.
        let (x, y) = (trm.m31, self.page_height - trm.m32);
        let (sx, sy) = (
            font_size * (trm.m11 + trm.m21),
            font_size * (trm.m12 + trm.m22),
        );
        let size = (sx * sy).abs().sqrt();
        // What the glyph shows: a span's ActualText at its first glyph and
        // nothing at the rest; nothing for a glyph in an unmapped font; and
        // no control code (a ToUnicode entry of U+0000 is no character).
        let raw: Option<String> = if let Some((index, written)) = self.span.as_mut() {
            (!*written).then(|| {
                *written = true;
                self.marks.actual[*index].clone()
            })
        } else if let Some(font) = self.unmapped_font {
            *self.dropped_by_font.entry(font).or_default() += 1;
            None
        } else if ch == "-" {
            Some(dash_by_width(width, self.prev).to_string())
        } else {
            Some(ch.to_string())
        };
        // A glyph's text or a span's ActualText, either, holds no control code.
        let shown = raw.and_then(|raw| {
            let kept: String = raw.chars().filter(|c| !is_control_code(*c)).collect();
            if kept.is_empty() && !raw.is_empty() {
                self.dropped_control += 1;
                None
            } else {
                Some(kept)
            }
        });
        if let Some(shown) = shown {
            if self.first_char {
                if (y - self.last_y).abs() > size * 1.5 {
                    self.text.push('\n');
                }
                if x < self.last_end && (y - self.last_y).abs() > size * 0.5 {
                    self.text.push('\n');
                }
                if x > self.last_end + size * SPACE_GAP {
                    self.text.push(' ');
                }
            }
            let _ = write!(self.text, "{shown}");
            self.first_char = false;
            if let Some(c) = shown.chars().last() {
                self.prev = Some((c, width));
            }
        }
        self.last_y = y;
        // A glyph pdf-extract finds no width for reads as 0 wide, so the next
        // glyph seemed a word away ("co mmo n"): it takes the page's mean
        // width so far instead.
        let width = if width > 0.0 {
            self.widths.0 += width;
            self.widths.1 += 1;
            width
        } else if self.widths.1 > 0 {
            self.widths.0 / self.widths.1 as f64
        } else {
            DEFAULT_WIDTH
        };
        self.last_end = x + width * size;
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.first_char = true;
        Ok(())
    }

    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// A page's text with any form feed of its own read as a space: the form
/// feed is the page break this host marks, so one inside a page would open
/// a page that is not there.
fn page_body(text: &str) -> String {
    text.replace('\u{c}', " ")
}

/// A control code that is not white space: what a glyph mapped to no
/// character decodes to (U+0000 from a ToUnicode entry, a code read as
/// itself), never text.
fn is_control_code(c: char) -> bool {
    c.is_control() && !c.is_whitespace()
}

fn panic_text(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&'static str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".to_string())
}

/// `path`'s pages, each ended by a form feed.
fn pages(path: &Path) -> corpus_engine::Result<String> {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let named = |why: String| Error::Extraction(format!("pdf: {}: {why}", path.display()));
    // AES-256 and a table cut short are opened by pdf_open (fourth batch).
    let (mut doc, opened) = catch_unwind(AssertUnwindSafe(|| crate::pdf_open::open(path)))
        .map_err(|p| {
            named(format!(
                "pdf-extract panicked opening it: {}",
                panic_text(p)
            ))
        })?
        .map_err(named)?;
    match opened {
        crate::pdf_open::Opened::Plain => {}
        crate::pdf_open::Opened::Aes256 => {
            tracing::info!(file = %path.display(), "pdf: AES-256, decrypted with the empty user password");
        }
        crate::pdf_open::Opened::Rebuilt { objects } => {
            tracing::warn!(file = %path.display(), objects, "pdf: cut inside its cross-reference table; the table was rebuilt from its objects");
            eprintln!(
                "  pdf: {}: the file ends inside its cross-reference table (no trailer, no %%EOF); \
                 the table was rebuilt from the {objects} objects it holds",
                path.display()
            );
        }
    }
    let numbers: Vec<u32> = doc.get_pages().keys().copied().collect();
    if numbers.is_empty() {
        return Err(named("it has no pages".into()));
    }
    let marks = catch_unwind(AssertUnwindSafe(|| crate::pdf_marks::mark(&mut doc)))
        .map_err(|p| named(format!("panicked marking its content: {}", panic_text(p))))?;
    let marks = std::sync::Arc::new(marks);
    let mut out = String::new();
    // Pages with a note, and pages pdf-extract could not read at all.
    let (mut noted, mut failed) = (Vec::new(), 0usize);
    for n in &numbers {
        let read = catch_unwind(AssertUnwindSafe(|| {
            let mut page = PageText::new(marks.clone());
            pdf_extract::output_doc_page(&doc, &mut page, *n).map(|()| page)
        }));
        let (note, text) = match read {
            Ok(Ok(page)) => (page.note(), page.text),
            Ok(Err(e)) => {
                failed += 1;
                (
                    Some(format!("pdf-extract could not read it: {e}")),
                    String::new(),
                )
            }
            Err(p) => {
                failed += 1;
                (
                    Some(format!("pdf-extract panicked: {}", panic_text(p))),
                    String::new(),
                )
            }
        };
        if let Some(note) = note {
            out.push(UNREAD);
            out.push_str(&page_body(&note).replace(UNREAD, " "));
            out.push(UNREAD);
            noted.push(format!("page {n}: {note}"));
        }
        out.push_str(&page_body(&text));
        out.push('\u{c}');
    }
    if failed == numbers.len() {
        return Err(named(format!(
            "no page could be read ({})",
            noted.first().cloned().unwrap_or_default()
        )));
    }
    if !noted.is_empty() {
        tracing::warn!(
            file = %path.display(),
            noted = noted.len(),
            pages = numbers.len(),
            first = %noted[0],
            "pdf: pages not read whole, each named in unreadable_pages"
        );
        eprintln!(
            "  pdf: {}: {} of {} pages not read whole, each named in its unreadable_pages; first: {}",
            path.display(),
            noted.len(),
            numbers.len(),
            noted[0]
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(dev: &mut dyn OutputDev, run: &[(&str, f64, f64)]) {
        let mb = MediaBox {
            llx: 0.0,
            lly: 0.0,
            urx: 600.0,
            ury: 800.0,
        };
        dev.begin_page(1, &mb, None).unwrap();
        for (ch, x, width) in run {
            dev.begin_word().unwrap();
            let trm = Transform::row_major(1.0, 0.0, 0.0, 1.0, *x, 700.0);
            dev.output_character(&trm, *width, 0.0, 8.0, ch).unwrap();
        }
    }

    fn read(run: &[(&str, f64, f64)]) -> String {
        let mut dev = PageText::new(Default::default());
        glyphs(&mut dev, run);
        dev.text.trim().to_string()
    }

    /// Widths measured in the Chicago Manual of Style's PDF (6.78): "The years 1993-2000", "a hyphen-correct",
    /// "democracy-the", where the en and em dashes map to U+002D.
    #[test]
    fn a_glyph_mapped_to_a_hyphen_is_read_as_the_dash_its_width_is() {
        let at = |w: f64| read(&[("3", 0.0, 0.5), ("-", 4.0, w), ("2", 4.0 + w * 8.0, 0.5)]);
        assert_eq!(at(0.304), "3-2");
        assert_eq!(at(0.438), "3\u{2013}2");
        assert_eq!(at(0.826), "3\u{2014}2");
        assert_eq!(at(1.56), "3\u{2E3A}2");
        assert_eq!(at(2.4), "3\u{2E3B}2");
        assert_eq!(
            at(0.0),
            "3-2",
            "a glyph with no width keeps what its map says"
        );
    }

    #[test]
    fn a_monospaced_hyphen_stays_a_hyphen() {
        let text = read(&[("a", 0.0, 0.6), ("-", 4.8, 0.6), ("b", 9.6, 0.6)]);
        assert_eq!(text, "a-b");
    }

    /// AMD's 2022 10-K as pdf-extract read it: `o` has no width in its font,
    /// so the next glyph looked a word away.
    #[test]
    fn a_glyph_with_no_width_does_not_split_its_word() {
        let run = [
            ("c", 0.0, 0.5),
            ("o", 4.0, 0.0),
            ("m", 8.45, 0.833),
            (" ", 15.1, 0.278),
            ("s", 17.4, 0.5),
        ];
        let mut theirs = String::new();
        glyphs(&mut pdf_extract::PlainTextOutput::new(&mut theirs), &run);
        assert_eq!(
            theirs.trim(),
            "co m s",
            "pdf-extract's own writer splits the word"
        );
        let mut ours = PageText::default();
        glyphs(&mut ours, &run);
        assert_eq!(ours.text.trim(), "com s");
    }

    /// McDonald's 2022 Q4 release: a page's text held form feeds of its own,
    /// which read as 33 pages of a 9-page file.
    #[test]
    fn a_form_feed_inside_a_page_is_not_a_page_break() {
        assert_eq!(page_body("Revenue\u{c}rose"), "Revenue rose");
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// FinanceBench's four Adobe filings are AES-256 (V 5, R 6) with an empty
    /// user password, which lopdf 0.34 refuses ("unsupported key length").
    /// The fixture is made by quality/evidence-studies/reruns/batch4/tools/
    /// make_pdf_fixtures.py and read by pdftotext there.
    #[test]
    fn an_aes256_file_with_an_empty_password_is_read() {
        let text = pages(&fixture("aes256-empty-password.pdf")).unwrap();
        let read: Vec<&str> = text.split('\u{c}').map(str::trim).collect();
        assert_eq!(
            read,
            [
                "Revenue rose in fiscal 2022.",
                "Adobe Digital Media segment.",
                ""
            ]
        );
    }

    /// An AES-256 file the empty password does not open is refused, not read
    /// as garbage: the fixture with one byte of `/U`'s hash changed.
    #[test]
    fn an_aes256_file_the_empty_password_does_not_open_is_refused() {
        let bytes = std::fs::read(fixture("aes256-empty-password.pdf")).unwrap();
        let at = bytes.windows(4).position(|w| w == b"/U <").unwrap() + 4;
        let mut bad = bytes.clone();
        bad[at] = if bad[at] == b'0' { b'1' } else { b'0' };
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("locked.pdf");
        std::fs::write(&p, bad).unwrap();
        let err = pages(&p).unwrap_err().to_string();
        assert!(
            err.contains("empty user password does not open it"),
            "{err}"
        );
    }

    /// FinanceBench's two Intel 8-Ks end inside their cross-reference table,
    /// no trailer and no %%EOF, in the source itself; their objects are all
    /// there. The table is rebuilt from the objects.
    #[test]
    fn a_file_cut_inside_its_xref_table_is_read_by_its_objects() {
        let text = pages(&fixture("truncated-xref.pdf")).unwrap();
        let read: Vec<&str> = text.split('\u{c}').map(str::trim).collect();
        assert_eq!(
            read,
            [
                "Intel reported first quarter revenue.",
                "Gross margin fell.",
                "Exhibit 99.1 follows.",
                ""
            ]
        );
    }

    /// A one-font-per-page PDF, made here: F1 is Helvetica whose ToUnicode
    /// maps codes 1 and 2 to U+0000, as Workiva's ligature and small-cap
    /// glyphs are in the Amcor and Oracle filings; F2 is a Type 3 font with
    /// no ToUnicode whose glyph names are numbers, as McDonald's are.
    fn built(pages: &[&[u8]]) -> (tempfile::TempDir, std::path::PathBuf) {
        use pdf_extract::{Document, Object, Stream, dictionary};
        let mut doc = Document::with_version("1.5");
        let cmap = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
            1 begincodespacerange <00> <FF> endcodespacerange\n\
            2 beginbfchar <01> <0000> <02> <0000> endbfchar\n\
            1 beginbfrange <20> <7E> <0020> endbfrange\n\
            endcmap CMapName currentdict /CMap defineresource pop end end\n";
        let to_unicode = doc.add_object(Stream::new(dictionary! {}, cmap.to_vec()));
        let f1 = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding", "FirstChar" => 0, "LastChar" => 255,
            "Widths" => vec![Object::Integer(500); 256], "ToUnicode" => to_unicode,
        });
        let glyph = doc.add_object(Stream::new(dictionary! {}, b"500 0 d0".to_vec()));
        let f2 = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type3",
            "FontBBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
            "FontMatrix" => vec![0.001.into(), 0.into(), 0.into(), 0.001.into(), 0.into(), 0.into()],
            "CharProcs" => dictionary! { "0" => glyph, "1" => glyph, "2" => glyph },
            "Encoding" => dictionary! {
                "Type" => "Encoding",
                "Differences" => vec![0.into(), Object::Name(b"0".to_vec()),
                    Object::Name(b"1".to_vec()), Object::Name(b"2".to_vec())],
            },
            "FirstChar" => 0, "LastChar" => 2,
            "Widths" => vec![500.into(), 500.into(), 500.into()],
            "Resources" => dictionary! {},
        });
        // A type 4 (PostScript calculator) tint transform, which pdf-extract
        // lacks, as AMD's Separation has; DeviceN, as FedEx's has; and a
        // font resource naming object 0, as AES's `/F3 0 0 R` does.
        let tint = doc.add_object(Stream::new(
            dictionary! {
                "FunctionType" => 4,
                "Domain" => vec![0.into(), 1.into()],
                "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
            },
            b"{ 0 0 0 }".to_vec(),
        ));
        let device_n: Vec<Object> = vec![
            Object::Name(b"DeviceN".to_vec()),
            vec![Object::Name(b"Black".to_vec())].into(),
            Object::Name(b"DeviceCMYK".to_vec()),
            tint.into(),
        ];
        let separation: Vec<Object> = vec![
            Object::Name(b"Separation".to_vec()),
            Object::Name(b"Spot".to_vec()),
            Object::Name(b"DeviceCMYK".to_vec()),
            tint.into(),
        ];
        // An image whose bytes read as content are `m` with no operands, as
        // the Chicago Manual's 17th edition's on pp183, 303, 595, 635, 645.
        let image = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
                "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray",
            },
            b"m".to_vec(),
        ));
        let resources = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => f1, "F2" => f2, "F3" => Object::Reference((0, 0)) },
            "XObject" => dictionary! { "Im0" => image },
            "ColorSpace" => dictionary! { "CS0" => device_n, "CS1" => separation },
        });
        let tree = doc.new_object_id();
        let kids: Vec<Object> = pages
            .iter()
            .map(|content| {
                let c = doc.add_object(Stream::new(dictionary! {}, content.to_vec()));
                doc.add_object(dictionary! {
                    "Type" => "Page", "Parent" => tree, "Contents" => c,
                    "Resources" => resources,
                    "MediaBox" => vec![0.into(), 0.into(), 600.into(), 800.into()],
                })
                .into()
            })
            .collect();
        let count = kids.len() as i64;
        doc.objects.insert(
            tree,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        doc.trailer.set("Root", catalog);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("built.pdf");
        doc.save(&p).unwrap();
        (dir, p)
    }

    /// Amcor's 2022 8-K (page 104, "Signature Page to Amcor ...") and
    /// Oracle's 10-Ks ("Descrip\0on"): the font's ToUnicode maps a glyph to
    /// U+0000 and a marked-content span's ActualText gives its letters, as
    /// pdftotext reads them. pdf-extract reads no ActualText.
    #[test]
    fn a_span_s_actual_text_replaces_glyphs_its_font_maps_to_nothing() {
        let (_dir, p) = built(&[
            b"BT /F1 12 Tf 72 700 Td (S) Tj /Span <</ActualText <FEFF0069>>> BDC <01> Tj EMC \
              /Span <</ActualText <FEFF0067>>> BDC <02> Tj EMC (n) Tj ET",
            b"BT /F1 12 Tf 72 700 Td (Descrip) Tj /Span <</ActualText <FEFF00740069>>> BDC \
              <01> Tj EMC (on) Tj ET",
        ]);
        let text = pages(&p).unwrap();
        let read: Vec<&str> = text.split('\u{c}').map(str::trim).collect();
        assert_eq!(read, ["Sign", "Description", ""]);
    }

    /// The four pages pdf-extract panicked on, each read by pdftotext: FedEx's
    /// 2023 annual report pp55-56 (a DeviceN colour space), AMD's 2022 p122
    /// (a Separation whose tint transform is a type 4 function) and AES's
    /// 2019 10-K p1 (a font resource `0 0 R`). Colour has no bearing on text;
    /// a show in a font that is not there draws nothing, as in pdftotext, and
    /// is named.
    #[test]
    fn a_colour_space_or_a_missing_font_pdf_extract_cannot_build_does_not_lose_the_page() {
        let (_dir, p) = built(&[
            b"/CS0 cs 1 scn /CS0 CS 1 SCN BT /F1 12 Tf 72 700 Td (Volume) Tj ET",
            b"q /CS1 cs 0.5 sc Q /CS1 CS 0.5 SC BT /F1 12 Tf 72 700 Td (Margin) Tj ET",
            b"BT /F3 9 Tf ET BT /F3 9 Tf 72 720 Td (x) Tj ET BT /F1 12 Tf 72 700 Td (Annual) Tj ET",
        ]);
        let text = pages(&p).unwrap();
        let read: Vec<&str> = text.split('\u{c}').collect();
        assert_eq!(read[0].trim(), "Volume", "{text:?}");
        assert_eq!(read[1].trim(), "Margin", "{text:?}");
        let (note, rest) = read[2]
            .strip_prefix(UNREAD)
            .and_then(|r| r.split_once(UNREAD))
            .unwrap_or_else(|| panic!("page 3 has no note: {:?}", read[2]));
        assert!(
            note.contains("1 text operator") && note.contains("/F3"),
            "{note}"
        );
        assert_eq!(rest.trim(), "Annual");
    }

    /// Walmart's 2023 annual report, page 99: a span whose ActualText is a
    /// control code (BEL) was stored as one ("*\x07Assumes"). An ActualText
    /// is held to the same rule as a glyph's own text.
    #[test]
    fn a_span_s_actual_text_of_a_control_code_is_not_stored() {
        let (_dir, p) = built(&[
            b"BT /F1 12 Tf 72 700 Td (*) Tj /Span <</ActualText <FEFF0007>>> BDC (x) Tj EMC \
              (Assumes) Tj ET",
        ]);
        let text = pages(&p).unwrap();
        assert!(
            !text.chars().any(|c| is_control_code(c) && c != UNREAD),
            "{text:?}"
        );
        assert!(text.trim_end().ends_with("*Assumes"), "{text:?}");
    }

    /// McDonald's 2022 Q4 release: Type 3 fonts with no ToUnicode and glyphs
    /// named `/0`, `/1`, ..., which pdf-extract read as control codes and
    /// punctuation. Such a page is kept empty and named, never stored; a
    /// glyph mapped to U+0000 outside any span is dropped and counted.
    #[test]
    fn a_page_whose_glyphs_map_to_no_characters_is_named_not_stored() {
        let (_dir, p) = built(&[
            b"BT /F2 12 Tf 72 700 Td <000102> Tj 0 -20 Td <0201> Tj ET",
            b"BT /F1 12 Tf 72 700 Td (Revenue) Tj ET",
            b"BT /F1 12 Tf 72 700 Td (a) Tj <01> Tj (b) Tj ET",
        ]);
        let text = pages(&p).unwrap();
        assert!(
            !text
                .chars()
                .any(|c| c.is_control() && !c.is_whitespace() && c != UNREAD),
            "{text:?}"
        );
        let read: Vec<&str> = text.split('\u{c}').collect();
        let (note, rest) = read[0]
            .strip_prefix(UNREAD)
            .and_then(|r| r.split_once(UNREAD))
            .unwrap_or_else(|| panic!("page 1 is not named unreadable: {:?}", read[0]));
        assert!(note.contains("5 glyphs") && note.contains("F2"), "{note}");
        assert_eq!(rest.trim(), "");
        assert_eq!(read[1].trim(), "Revenue");
        let (note, rest) = read[2]
            .strip_prefix(UNREAD)
            .unwrap()
            .split_once(UNREAD)
            .unwrap();
        assert!(note.contains("1 glyph"), "{note}");
        assert_eq!(rest.trim(), "ab");
    }

    /// The MLA Handbook's 7th edition (an OCR'd scan): 68 pages draw a one-
    /// pixel inline image before their text, and lopdf's content parser
    /// stops at its data and drops the rest unsaid, so each page was stored
    /// empty. An image bears no text: it is passed over. Its data is found
    /// by its size where it has no filter, so a data byte run " EI " does
    /// not end it.
    #[test]
    fn text_after_an_inline_image_is_read() {
        let (_dir, p) = built(&[
            b"q BI /W 1 /H 1 /IM true /BPC 1 ID \x00 EI Q BT /F1 12 Tf 72 700 Td (Revenue) Tj ET",
            b"BI /W 5 /H 1 /BPC 8 /CS /G ID  EI \xff EI BT /F1 12 Tf 72 700 Td (Margin) Tj ET",
            b"BI /W 2 /H 2 /BPC 8 /CS /RGB /F /AHx ID 00ff00ff00ff00ff00ff00ff> EI \
              BT /F1 12 Tf 72 700 Td (Volume) Tj ET",
        ]);
        let text = pages(&p).unwrap();
        let read: Vec<&str> = text.split('\u{c}').map(str::trim).collect();
        assert_eq!(read, ["Revenue", "Margin", "Volume", ""], "{text:?}");
    }

    /// An inline image whose end is not found: what came before it is kept,
    /// and the page is named, never stored as if read whole.
    #[test]
    fn a_page_cut_by_an_inline_image_with_no_end_is_named() {
        let (_dir, p) =
            built(&[b"BT /F1 12 Tf 72 700 Td (Before) Tj ET BI /W 9 /H 9 /F /DCT ID xyz"]);
        let text = pages(&p).unwrap();
        let page = text.split('\u{c}').next().unwrap();
        let (note, rest) = page
            .strip_prefix(UNREAD)
            .and_then(|r| r.split_once(UNREAD))
            .unwrap_or_else(|| panic!("the page is not named: {page:?}"));
        assert!(note.contains("inline image"), "{note}");
        assert_eq!(rest.trim(), "Before");
    }

    /// The Chicago Manual's 17th edition, pp183, 303, 595, 635 and 645:
    /// pdf-extract draws every XObject as a form, so it parsed an image's
    /// pixels as content, read an `m` with no operands, and panicked; the
    /// page was stored empty. An image bears no text: it is not drawn.
    #[test]
    fn an_image_xobject_is_not_read_as_content() {
        let (_dir, p) =
            built(&[b"q 9 0 0 9 0 0 cm /Im0 Do Q BT /F1 12 Tf 72 700 Td (Figure) Tj ET"]);
        let text = pages(&p).unwrap();
        assert!(!text.contains(UNREAD), "{text:?}");
        assert_eq!(text.trim(), "Figure\u{c}".trim(), "{text:?}");
    }

    /// A 2005 report whose every page draws a form its resources do not hold:
    /// pdf-extract panicked on each, and the file was not read at all.
    #[test]
    fn a_form_that_is_not_in_the_file_does_not_lose_the_page() {
        let (_dir, p) = built(&[b"q /Fm9 Do Q BT /F1 12 Tf 72 700 Td (Reclamation) Tj ET"]);
        let text = pages(&p).unwrap();
        let (note, rest) = text
            .strip_prefix(UNREAD)
            .and_then(|r| r.split_once(UNREAD))
            .unwrap_or_else(|| panic!("no note: {text:?}"));
        assert!(note.contains("1 drawing(s)"), "{note}");
        assert_eq!(rest.trim(), "Reclamation");
    }

    #[test]
    fn a_file_that_is_no_pdf_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("bad.pdf");
        std::fs::write(&p, b"not a pdf").unwrap();
        let err = pages(&p).unwrap_err().to_string();
        assert!(err.contains("bad.pdf"), "{err}");
    }
}
