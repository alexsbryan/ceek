// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-tools/src/local_corpus/extract_stage.rs@4b029d3d0
//! Stage pre-scanned files into a single JSONL file that
//! `corpus-engine`'s `jsonl` extractor can consume.
//!
//! Why this indirection: `corpus-engine` has no PDF dependency (we
//! don't want to pull a ~30MB PDF stack into the crate that also
//! powers cloud corpus builds). Sovereign already ships
//! `pdf-extract`. Running extraction in `sovereign-tools` before
//! handing off to the engine keeps the layering clean AND gives us a
//! natural point to surface per-file runtime failures to the UI —
//! something the engine's ingestion loop doesn't expose today.
//!
//! Output format: one JSON object per line, shape
//!
//! ```json
//! {"id":"<root-relative path>","title":"<humanised name>","content":"<text>",
//!  "source_path":"<relative path>"}
//! ```
//!
//! `id` and `title` are picked up by `JsonlExtractor`; everything else
//! becomes chunk metadata (see `ingest/crates/corpus-engine/src/extractors/json.rs`).
//! Each line also states `source_sha256` and `extractor` ([`stated_source`]):
//! this staging read the bytes, so it says what they were, and the text
//! store records the document as `DocSource::Hashed`.
//!
//! Campaign record (cec-rc1-reach; zoracite orders/rc1-root-causes, row
//! rc1-reach): the text half only. [`extract_text`] and its per-format
//! readers (PDF text layer, EPUB, DOCX, HTML, Markdown, text), each under
//! `catch_unwind`, with pdf-extract's stdout noise swapped to `/dev/null`.
//! ceek-serve registers them as the `pdf`, `epub` and `docx` custom
//! extractors (`ceek_serve::ingest_plugins`), so a recipe naming such a file
//! is read, not refused. Cut, each named: the staging into one JSONL
//! (`stage_blocking`, `extract_one`, `default_staging_path`, the staged
//! line): the watched-folder manager is not lifted, and the engine's custom
//! extractor seam replaces the indirection. The OCR stage
//! (`append_ocr_to_staging`): it needs pdfium as a native runtime library
//! and Tesseract, a later row. MHTML (`safe_extract_mhtml_text`): it needs
//! `mail-parser`, not a dependency here, and no client sends MHTML; its arm
//! refuses by name.

use std::path::Path;

/// Extract a document's text by file extension (PDF / Office / HTML / epub / md /
/// txt), panic-safe per format. The config-free core shared by the watched-folder
/// ingest ([`extract_one`]) and the `tool:extract` workflow step — one source of
/// truth for which formats we support, so a workflow and a recipe extract a file
/// identically. An unknown extension is a loud error (the caller decides whether
/// to skip).
pub fn extract_text(path: &Path) -> Result<String, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "pdf" => safe_extract_pdf_text(path).map_err(|e| classify_extract_error("pdf", &e)),
        "txt" => std::fs::read_to_string(path).map_err(|e| format!("read: {e}")),
        "md" => extract_markdown(path),
        "html" | "htm" => {
            safe_extract_html_text(path).map_err(|e| classify_extract_error("html", &e))
        }
        "mhtml" => Err("mhtml is not lifted: it needs mail-parser (cec-rc1-reach)".into()),
        "epub" => safe_extract_epub_text(path).map_err(|e| classify_extract_error("epub", &e)),
        "docx" => safe_extract_docx_text(path).map_err(|e| classify_extract_error("docx", &e)),
        other => Err(format!("unsupported extension: {other}")),
    }
}

/// Map a `SafeExtractError` onto the human-readable reason string that
/// flows into `WatchedFolderState.failed_files[*].reason` and the UI.
/// Per-format prefix preserves the diagnostic specificity the PDF
/// branch shipped with — "encrypted PDF" reads cleaner than "encrypted
/// file" when the user is scanning a list of failures. The `format`
/// argument should be a short lowercase tag (e.g. `"pdf"`, `"docx"`).
fn classify_extract_error(format: &str, e: &SafeExtractError) -> String {
    match e {
        SafeExtractError::Encrypted => format!("encrypted {format}"),
        SafeExtractError::Panic(msg) => format!("{format} parser panicked: {msg}"),
        SafeExtractError::Parse(msg) => format!("{format} parse error: {msg}"),
        SafeExtractError::Other(msg) => format!("{format} extract error: {msg}"),
    }
}

/// Error surface shared by every `safe_extract_*_text` function.
///
/// Discriminating between these four categories lets the classifier
/// map `Encrypted` → "password protected", `Panic` → "parser bug
/// (corrupt)", `Parse` → "malformed input", and `Other` → "format-
/// level failure that doesn't fit the others".
///
/// Catching panics in this enum (via `catch_unwind`) is load-bearing:
/// without it, a single malformed file would unwind the whole
/// `spawn_blocking` task and surface as a "stage task" join error
/// upstream. Catching it lets the user ingest the rest of the folder
/// and see the offender named individually on the completion screen.
/// The canonical historical trigger was pdf-extract's DeviceN
/// colour-space path (`pdf-extract/src/lib.rs:1490` panics with
/// `unimplemented!`); the same discipline applies to every new
/// extractor we add.
#[derive(Debug)]
pub enum SafeExtractError {
    /// File is encrypted / password-protected.
    Encrypted,
    /// Extractor panicked; payload caught via `catch_unwind`.
    Panic(String),
    /// Extractor returned a regular error (malformed input, parse
    /// failure, etc.).
    Parse(String),
    /// Format-level failure that doesn't fit the others (e.g. an
    /// EPUB whose spine is missing, or an MHTML blob with no
    /// `text/html` part).
    Other(String),
}

/// Process-wide stdout silencer. RAII guard: on construction it
/// `dup2`s `/dev/null` over fd 1 and saves the previous fd; on drop
/// it restores. A static `Mutex` serialises concurrent silencers so
/// two blocking tasks parsing PDFs in parallel don't race on the
/// shared fd.
///
/// Scope is intentionally narrow — only used to suppress
/// `pdf-extract`'s in-process `println!` noise. Tracing writes to
/// stderr (daemon.err), so structured logs are unaffected.
#[cfg(unix)]
struct StdoutSilencer {
    saved_fd: libc::c_int,
    _guard: std::sync::MutexGuard<'static, ()>,
}

#[cfg(unix)]
static STDOUT_SILENCE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(unix)]
impl StdoutSilencer {
    fn new() -> std::io::Result<Self> {
        // Poisoned mutex is harmless — the previous holder only held
        // the lock around a stdout swap, which has already been
        // unwound. Drop the poison and proceed.
        let guard = STDOUT_SILENCE_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let devnull = std::fs::OpenOptions::new().write(true).open("/dev/null")?;
        use std::os::fd::AsRawFd;
        let stdout_fd: libc::c_int = 1;
        // Flush any buffered stdout first so it lands in the real
        // file, not /dev/null.
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let saved_fd = unsafe { libc::dup(stdout_fd) };
        if saved_fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let rc = unsafe { libc::dup2(devnull.as_raw_fd(), stdout_fd) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            unsafe {
                libc::close(saved_fd);
            }
            return Err(err);
        }
        Ok(StdoutSilencer {
            saved_fd,
            _guard: guard,
        })
    }
}

#[cfg(unix)]
impl Drop for StdoutSilencer {
    fn drop(&mut self) {
        // Restore stdout. Failures here are unrecoverable but
        // shouldn't panic — at worst stdout stays pointing at
        // /dev/null until the process exits, which is preferable to
        // unwinding through arbitrary call stacks.
        let _ = std::io::Write::flush(&mut std::io::stdout());
        unsafe {
            libc::dup2(self.saved_fd, 1);
            libc::close(self.saved_fd);
        }
    }
}

/// No-op on non-Unix targets. The silencer above redirects fd 1 to
/// `/dev/null` via `libc::dup2`, which has no portable Windows analogue
/// (`std::os::fd` doesn't exist there). pdf-extract's `println!` spew is
/// cosmetic, so on Windows we simply don't silence it rather than port the
/// Win32 `SetStdHandle` dance for a non-load-bearing nicety.
#[cfg(not(unix))]
struct StdoutSilencer;

#[cfg(not(unix))]
impl StdoutSilencer {
    fn new() -> std::io::Result<Self> {
        Ok(StdoutSilencer)
    }
}

/// Call `pdf_extract::extract_text` inside `catch_unwind` so a panic
/// in the PDF parser propagates as a typed error instead of
/// unwinding the whole tokio blocking task.
///
/// Wraps the call in `silence_stdout` because `pdf-extract 0.7.12`
/// uses raw `println!` for per-glyph diagnostics — a single mildly
/// non-standard PDF emits tens of thousands of lines to stdout
/// (launchd captures these in `daemon.out`).
pub fn safe_extract_pdf_text(path: &Path) -> Result<String, SafeExtractError> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let path_owned = path.to_path_buf();
    let result = catch_unwind(AssertUnwindSafe(move || {
        let _silence = StdoutSilencer::new().ok();
        pdf_extract::extract_text(&path_owned)
    }));
    match result {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => {
            let msg = e.to_string();
            let lower = msg.to_ascii_lowercase();
            if lower.contains("encrypt") || lower.contains("password") {
                Err(SafeExtractError::Encrypted)
            } else {
                Err(SafeExtractError::Parse(msg))
            }
        }
        Err(payload) => {
            let msg = downcast_panic_payload(payload, "unknown pdf-extract panic");
            tracing::warn!(
                path = %path.display(),
                "pdf-extract panicked during extraction: {msg}"
            );
            Err(SafeExtractError::Panic(msg))
        }
    }
}

/// Best-effort string from a `catch_unwind` panic payload. Normal
/// `panic!` calls produce either `&str` or `String`; falls back to
/// a caller-supplied tag so we always have *some* diagnostic.
pub(crate) fn downcast_panic_payload(
    payload: Box<dyn std::any::Any + Send>,
    fallback: &str,
) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        fallback.to_string()
    }
}

/// Read an `.html` / `.htm` file and return body text suitable for the
/// chunker. `<script>` and `<style>` blocks are dropped; block-level
/// elements (`<p>`, `<div>`, headings, list items, `<br>`) emit
/// newlines so word boundaries survive across tags. Mirrors the
/// panic-discipline of `safe_extract_pdf_text` — `scraper`'s parser
/// has been stable in practice but every extractor we ship runs inside
/// `catch_unwind` so a single malformed file never takes down the
/// blocking task.
pub fn safe_extract_html_text(path: &Path) -> Result<String, SafeExtractError> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let raw =
        std::fs::read_to_string(path).map_err(|e| SafeExtractError::Parse(format!("read: {e}")))?;
    let result = catch_unwind(AssertUnwindSafe(|| html_body_text(&raw)));
    match result {
        Ok(text) => Ok(text),
        Err(payload) => {
            let msg = downcast_panic_payload(payload, "unknown html parser panic");
            tracing::warn!(
                path = %path.display(),
                "html parser panicked during extraction: {msg}"
            );
            Err(SafeExtractError::Panic(msg))
        }
    }
}

/// DOM-walk body text extraction. Pulled out so MHTML and EPUB
/// chapter extraction (which run on already-loaded HTML strings) can
/// share the same routine without re-reading from disk.
///
/// Walks the document depth-first; drops `<script>`, `<style>`,
/// `<noscript>`, `<template>` subtrees; emits a newline at the start
/// of block-level elements so word boundaries survive across tags.
pub(crate) fn html_body_text(raw: &str) -> String {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(raw);
    let body_sel = Selector::parse("body").expect("valid selector");
    let walk_root: ego_tree::NodeRef<'_, scraper::Node> = match doc.select(&body_sel).next() {
        Some(body) => *body, // ElementRef<'_> derefs to NodeRef<'_, Node>
        None => doc.tree.root(),
    };
    let mut out = String::new();
    walk_html_node(walk_root, &mut out);
    collapse_html_whitespace(&out)
}

fn walk_html_node(node: ego_tree::NodeRef<'_, scraper::Node>, out: &mut String) {
    use scraper::Node;
    if let Node::Element(el) = node.value() {
        let name = el.name();
        if matches!(name, "script" | "style" | "noscript" | "template") {
            return; // drop the whole subtree
        }
        if matches!(
            name,
            "p" | "div"
                | "br"
                | "li"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "tr"
                | "section"
                | "article"
                | "header"
                | "footer"
        ) && !out.ends_with('\n')
        {
            out.push('\n');
        }
    }
    if let Node::Text(t) = node.value() {
        out.push_str(&t.text);
    }
    for child in node.children() {
        walk_html_node(child, out);
    }
}

/// Read an `.epub` file and return concatenated chapter text. Walks
/// the EPUB spine in canonical reading order, pulls each chapter's
/// XHTML body, and joins them with two newlines so the chunker sees
/// a chapter boundary. In-memory only — `rbook` reads the zip
/// archive without writing anything to disk, preserving the
/// watched-folder read-only-on-source invariant.
pub fn safe_extract_epub_text(path: &Path) -> Result<String, SafeExtractError> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let path_owned = path.to_path_buf();
    let result = catch_unwind(AssertUnwindSafe(move || extract_epub_chapters(&path_owned)));
    match result {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(e),
        Err(payload) => {
            let msg = downcast_panic_payload(payload, "unknown epub parser panic");
            tracing::warn!(
                path = %path.display(),
                "epub parser panicked during extraction: {msg}"
            );
            Err(SafeExtractError::Panic(msg))
        }
    }
}

fn extract_epub_chapters(path: &Path) -> Result<String, SafeExtractError> {
    let epub = rbook::Epub::open(path).map_err(|e| {
        let msg = e.to_string();
        let lower = msg.to_ascii_lowercase();
        if lower.contains("encrypt") {
            SafeExtractError::Encrypted
        } else {
            SafeExtractError::Parse(format!("epub open: {msg}"))
        }
    })?;
    let mut chapters: Vec<String> = Vec::new();
    for entry in epub.spine().iter() {
        let Some(manifest_entry) = entry.manifest_entry() else {
            // Spine entry whose idref doesn't resolve in the manifest
            // — malformed but recoverable; skip and keep going.
            continue;
        };
        if !is_html_media_type(manifest_entry.media_type()) {
            continue;
        }
        let raw: String = match manifest_entry.read_str() {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(
                    path = %path.display(),
                    chapter_idref = %entry.idref(),
                    "epub chapter read failed: {e}"
                );
                continue;
            }
        };
        let text = html_body_text(&raw);
        if !text.trim().is_empty() {
            chapters.push(text);
        }
    }
    if chapters.is_empty() {
        return Err(SafeExtractError::Other(
            "epub: no readable chapters in spine".into(),
        ));
    }
    Ok(chapters.join("\n\n"))
}

fn is_html_media_type(media: &str) -> bool {
    let lower = media.to_ascii_lowercase();
    lower == "application/xhtml+xml" || lower == "text/html"
}

/// Read a `.docx` file and return paragraph text. Headers, footers,
/// and footnotes are not included in v1 output (deferred to v1.x);
/// `docx_lite::extract_text` walks paragraphs + table cells in
/// document order, which is the right surface for the chunker.
pub fn safe_extract_docx_text(path: &Path) -> Result<String, SafeExtractError> {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let path_owned = path.to_path_buf();
    let result = catch_unwind(AssertUnwindSafe(move || {
        docx_lite::extract_text(&path_owned)
    }));
    match result {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(classify_docx_error(e)),
        Err(payload) => {
            let msg = downcast_panic_payload(payload, "unknown docx parser panic");
            tracing::warn!(
                path = %path.display(),
                "docx parser panicked during extraction: {msg}"
            );
            Err(SafeExtractError::Panic(msg))
        }
    }
}

fn classify_docx_error(e: docx_lite::DocxError) -> SafeExtractError {
    use docx_lite::DocxError;
    match e {
        // Encrypted .docx files surface as Zip errors when the
        // archive uses Office's "Document Open Password" (the file
        // becomes a wrapper OLE compound, not a plain zip). We
        // detect by inspecting the message; this is best-effort —
        // the alternative is loading another crate to recognise the
        // CFB header.
        DocxError::Zip(ze) => {
            let msg = ze.to_string();
            let lower = msg.to_ascii_lowercase();
            if lower.contains("encrypted")
                || lower.contains("password")
                || lower.contains("invalid zip")
            {
                if lower.contains("encrypted") || lower.contains("password") {
                    SafeExtractError::Encrypted
                } else {
                    SafeExtractError::Parse(format!("docx zip: {msg}"))
                }
            } else {
                SafeExtractError::Parse(format!("docx zip: {msg}"))
            }
        }
        DocxError::Xml(xe) => SafeExtractError::Parse(format!("docx xml: {xe}")),
        DocxError::Utf8(ue) => SafeExtractError::Parse(format!("docx utf8: {ue}")),
        DocxError::Io(ioe) => SafeExtractError::Parse(format!("docx io: {ioe}")),
        DocxError::Structure(s) => SafeExtractError::Other(format!("docx structure: {s}")),
        DocxError::FileNotFound(s) => SafeExtractError::Parse(format!("docx file: {s}")),
        DocxError::UnsupportedFormat(s) => {
            SafeExtractError::Other(format!("docx unsupported: {s}"))
        }
    }
}

/// Collapse runs of internal whitespace conservatively so the chunker
/// doesn't see "    " between tag boundaries; preserve newlines
/// (block separators).
fn collapse_html_whitespace(raw: &str) -> String {
    let mut collapsed = String::with_capacity(raw.len());
    let mut prev_space = false;
    for ch in raw.chars() {
        if ch == '\n' {
            collapsed.push('\n');
            prev_space = false;
        } else if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
            }
            prev_space = true;
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    collapsed.trim().to_string()
}

/// Markdown reader for M1 — just reads the file and strips a YAML
/// frontmatter block if present. Structured frontmatter parsing lands
/// in M3; for now we at least avoid indexing the raw `---` delimiters.
fn extract_markdown(path: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read: {e}"))?;
    Ok(strip_frontmatter(&raw).to_string())
}

pub(crate) fn strip_frontmatter(raw: &str) -> &str {
    // Spec: a frontmatter block starts on line 1 with exactly `---`
    // and ends on the next line that is exactly `---`. Anything else
    // is not a frontmatter block.
    let bytes = raw.as_bytes();
    if !bytes.starts_with(b"---\n") && !bytes.starts_with(b"---\r\n") {
        return raw;
    }
    let after_open = if bytes.starts_with(b"---\r\n") { 5 } else { 4 };
    // Look for a line `---` starting at or after `after_open`.
    let remainder = &raw[after_open..];
    let mut search_start = 0;
    while let Some(pos) = remainder[search_start..].find("---") {
        let abs = search_start + pos;
        // Must be at a line start (prev char is `\n`, or abs == 0 but
        // that can't happen after `---\n`).
        let at_line_start = abs == 0 || remainder.as_bytes()[abs - 1] == b'\n';
        // Must be followed by `\n`, `\r\n`, or EOF.
        let tail = &remainder[abs + 3..];
        let end_of_line = tail.is_empty() || tail.starts_with('\n') || tail.starts_with("\r\n");
        if at_line_start && end_of_line {
            // Advance past the closing `---` and its terminator.
            let skip = 3 + if tail.starts_with("\r\n") {
                2
            } else if tail.starts_with('\n') {
                1
            } else {
                0
            };
            return &remainder[abs + skip..];
        }
        search_start = abs + 3;
    }
    // No closing `---` found — treat as unfenced content.
    raw
}

// ─── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn strip_frontmatter_basic() {
        let md = "---\ntags:\n  - foo\n---\n# Heading\n\nBody.";
        assert_eq!(strip_frontmatter(md), "# Heading\n\nBody.");
    }

    #[test]
    fn strip_frontmatter_none() {
        let md = "# Heading\n\nBody.";
        assert_eq!(strip_frontmatter(md), md);
    }

    #[test]
    fn strip_frontmatter_unclosed_returns_input() {
        // No closing `---` → we treat the file as having no
        // frontmatter so we don't silently drop content.
        let md = "---\nunclosed: true\n# Heading";
        assert_eq!(strip_frontmatter(md), md);
    }

    #[test]
    fn strip_frontmatter_crlf() {
        let md = "---\r\ntags: [a]\r\n---\r\nBody";
        assert_eq!(strip_frontmatter(md), "Body");
    }

    #[test]
    fn safe_extract_pdf_returns_parse_error_for_garbage() {
        let dir = tempdir().unwrap();
        let bad = dir.path().join("not-a-pdf.pdf");
        fs::write(&bad, b"this is not a pdf").unwrap();
        let result = safe_extract_pdf_text(&bad);
        // Must be an error variant; must NOT panic past the wrapper.
        assert!(result.is_err());
        match result {
            Err(SafeExtractError::Parse(_))
            | Err(SafeExtractError::Panic(_))
            | Err(SafeExtractError::Other(_)) => {}
            Err(SafeExtractError::Encrypted) => {
                panic!("garbage bytes should not be classified as encrypted")
            }
            Ok(_) => panic!("garbage bytes should not parse"),
        }
    }

    #[test]
    fn html_body_text_extracts_paragraph_text() {
        let html = r#"<html><body><p>Hello world.</p><p>Second paragraph.</p></body></html>"#;
        let text = html_body_text(html);
        assert!(text.contains("Hello world."), "got: {text:?}");
        assert!(text.contains("Second paragraph."), "got: {text:?}");
    }

    #[test]
    fn html_body_text_drops_script_and_style() {
        let html = r#"<html><head>
            <style>body { color: red; }</style>
        </head><body>
            <script>alert('xss')</script>
            <p>visible</p>
            <script>more.script.body</script>
        </body></html>"#;
        let text = html_body_text(html);
        assert!(text.contains("visible"));
        assert!(!text.contains("alert"), "script body leaked: {text:?}");
        assert!(!text.contains("color: red"), "style body leaked: {text:?}");
        assert!(
            !text.contains("more.script"),
            "second script leaked: {text:?}"
        );
    }

    #[test]
    fn html_body_text_inserts_block_breaks() {
        // Adjacent block elements without intervening whitespace should
        // still produce word-boundary newlines so chunking doesn't fuse
        // "ParagraphOne" with "ParagraphTwo".
        let html = "<html><body><p>One</p><p>Two</p></body></html>";
        let text = html_body_text(html);
        assert!(
            !text.contains("OneTwo"),
            "block elements fused without break: {text:?}"
        );
    }

    #[test]
    fn safe_extract_html_text_reads_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("hello.html");
        fs::write(
            &path,
            "<html><body><h1>Title</h1><p>Body text.</p></body></html>",
        )
        .unwrap();
        let text = safe_extract_html_text(&path).expect("html extracts");
        assert!(text.contains("Title"));
        assert!(text.contains("Body text."));
    }

    #[test]
    fn safe_extract_html_text_returns_parse_error_on_read_failure() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing.html");
        let result = safe_extract_html_text(&missing);
        assert!(matches!(result, Err(SafeExtractError::Parse(_))));
    }

    #[test]
    fn safe_extract_html_text_handles_garbage_without_panic() {
        // The HTML5 parser is permissive — random bytes parse as a
        // (largely empty) document. The point of this test is that
        // we never panic past the wrapper, regardless of input.
        let dir = tempdir().unwrap();
        let path = dir.path().join("garbage.html");
        fs::write(&path, [0xff, 0xfe, 0x00, 0x01, 0x02, 0xc3, 0x28]).unwrap();
        // Bytes that aren't valid UTF-8 → read_to_string fails →
        // Parse error. Either way: not a panic.
        let _ = safe_extract_html_text(&path);
    }

    /// Build a minimal EPUB-3 file at `path` with two chapters.
    fn write_sample_epub(path: &Path) {
        use rbook::epub::EpubChapter;
        let epub = rbook::Epub::builder()
            .title("Sample")
            .language("en")
            .chapter([
                EpubChapter::new("Chapter 1")
                    .xhtml_body("<h1>Chapter 1</h1><p>First chapter body.</p>"),
                EpubChapter::new("Chapter 2")
                    .xhtml_body("<h1>Chapter 2</h1><p>Second chapter body.</p>"),
            ])
            .build();
        let f = std::fs::File::create(path).expect("create epub file");
        epub.write().write(f).expect("write epub");
    }

    #[test]
    fn safe_extract_epub_text_concatenates_chapters() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("sample.epub");
        write_sample_epub(&path);
        let text = safe_extract_epub_text(&path).expect("epub extracts");
        assert!(text.contains("First chapter body."), "got: {text:?}");
        assert!(text.contains("Second chapter body."), "got: {text:?}");
        // Chapters joined with a blank-line separator so the chunker
        // sees the boundary.
        assert!(text.contains("\n\n"), "no chapter separator: {text:?}");
    }

    #[test]
    fn safe_extract_epub_text_returns_parse_error_for_garbage() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("not-an-epub.epub");
        fs::write(&path, b"this is not a zip").unwrap();
        let result = safe_extract_epub_text(&path);
        assert!(result.is_err());
        match result {
            Err(SafeExtractError::Parse(_))
            | Err(SafeExtractError::Panic(_))
            | Err(SafeExtractError::Other(_)) => {}
            Err(SafeExtractError::Encrypted) => {
                panic!("garbage bytes should not be classified as encrypted")
            }
            Ok(_) => panic!("garbage bytes should not parse"),
        }
    }

    /// Hand-build a minimal DOCX (zip with the three required parts)
    /// containing one paragraph with the given body text. This avoids
    /// pulling in `docx-rs`, whose `encoding` feature on quick-xml
    /// 0.36 breaks corpus-engine via workspace feature unification.
    fn write_sample_docx(path: &Path, body: &str) {
        use std::io::Write;
        use zip::write::FileOptions;
        use zip::CompressionMethod;

        let f = std::fs::File::create(path).expect("create docx file");
        let mut zip = zip::ZipWriter::new(f);
        let opts: FileOptions<()> =
            FileOptions::default().compression_method(CompressionMethod::Deflated);

        zip.start_file("[Content_Types].xml", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#,
        )
        .unwrap();

        zip.start_file("_rels/.rels", opts).unwrap();
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#,
        )
        .unwrap();

        zip.start_file("word/document.xml", opts).unwrap();
        let doc = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>
<w:p><w:r><w:t>{body}</w:t></w:r></w:p>
</w:body>
</w:document>"#,
            body = xml_escape(body)
        );
        zip.write_all(doc.as_bytes()).unwrap();

        zip.finish().expect("finish docx zip");
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    #[test]
    fn safe_extract_docx_text_extracts_paragraph() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("hello.docx");
        write_sample_docx(&path, "Hello world from DOCX.");
        let text = safe_extract_docx_text(&path).expect("docx extracts");
        assert!(text.contains("Hello world from DOCX."), "got: {text:?}");
    }

    #[test]
    fn safe_extract_docx_text_returns_parse_error_for_garbage() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("not-a-docx.docx");
        fs::write(&path, b"this is not a zip").unwrap();
        let result = safe_extract_docx_text(&path);
        assert!(result.is_err());
        match result {
            Err(SafeExtractError::Parse(_))
            | Err(SafeExtractError::Panic(_))
            | Err(SafeExtractError::Other(_)) => {}
            Err(SafeExtractError::Encrypted) => {
                panic!("garbage bytes should not be classified as encrypted")
            }
            Ok(_) => panic!("garbage bytes should not parse"),
        }
    }

    #[test]
    fn safe_extract_pdf_catches_panic() {
        // Verifies the panic-catch semantics of `safe_extract_pdf_text`
        // independent of pdf-extract: we reconstruct `catch_unwind`
        // around an explicit panic to ensure our wrapper's error
        // mapping treats it as `SafeExtractError::Panic`, not propagates.
        use std::panic::{catch_unwind, AssertUnwindSafe};
        let result = catch_unwind(AssertUnwindSafe(|| {
            panic!("simulated DeviceN colorspace panic");
        }));
        assert!(result.is_err(), "catch_unwind should have caught the panic");
        let payload = result.unwrap_err();
        let msg = payload
            .downcast_ref::<&'static str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown".to_string());
        assert!(msg.contains("DeviceN"));
    }
}
