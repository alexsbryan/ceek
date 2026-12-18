// SPDX-License-Identifier: AGPL-3.0-or-later
//! The prep for the tutorial's SEP chapter (tutorial/sep/). It reads the public
//! parquet mirror of the Stanford Encyclopedia of Philosophy
//! (AiresPucrs/stanford-encyclopedia-philosophy: one row a paragraph, with
//! `category` the entry's slug, `text` the paragraph, `metadata` its URL).
//!
//!   sep-prep <sep.parquet> list
//!       one line an entry: slug, paragraphs, characters (tab-separated)
//!   sep-prep <sep.parquet> write <out-dir> <paragraphs-a-section> <slug>...
//!       <out-dir>/<slug>.md: the entry's paragraphs in parquet order, grouped
//!       into `## Section NNN` headings (the shape of corpus-engine's
//!       enrichment/sep.rs, so the files are the per-entry sources the earlier
//!       graphs read, byte for byte)
//!   sep-prep <sep.parquet> jsonl <out.jsonl> <paragraphs-a-section> (<slug>... | --all)
//!       one JSON line an entry's section: `id` (`<slug>/section-NNN`), `title`
//!       and the section fields the markdown extractor gives a `## Section NNN`
//!       of a `write` file (`section_name`, `section_path`, `section_depth`,
//!       `heading_anchor`), `url` (the entry's, with "#section-NNN"), `entry` (the slug) and `content` (the
//!       section's paragraphs). The reader packs whole sections into windows as
//!       it does a single file's: one document an entry, read in mid-document
//!       slices, gave a quarter fewer claims on the same words (2026-12-17,
//!       the Chinese Room: 116 against 148 and 165).
//!
//! The parquet carries no section headings, so a section is a fixed count of
//! paragraphs. A slug the parquet does not hold is named and the program
//! fails; nothing is guessed.
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::RowAccessor;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::process::exit;

struct Entry {
    url: Option<String>,
    paragraphs: Vec<String>,
}

fn read(path: &str, want: Option<&[String]>) -> BTreeMap<String, Entry> {
    let file = File::open(path).unwrap_or_else(|e| die(&format!("open {path}: {e}")));
    let reader =
        SerializedFileReader::new(file).unwrap_or_else(|e| die(&format!("read {path}: {e}")));
    let schema = reader.metadata().file_metadata().schema_descr();
    let col = |name: &str| {
        (0..schema.num_columns())
            .find(|&i| schema.column(i).name() == name)
            .unwrap_or_else(|| die(&format!("{path} has no `{name}` column")))
    };
    let (cat, text, meta) = (col("category"), col("text"), col("metadata"));
    let mut out: BTreeMap<String, Entry> = BTreeMap::new();
    let rows = reader
        .get_row_iter(None)
        .unwrap_or_else(|e| die(&format!("rows of {path}: {e}")));
    for row in rows {
        let row = row.unwrap_or_else(|e| die(&format!("a row of {path}: {e}")));
        let Ok(slug) = row.get_string(cat) else {
            continue;
        };
        if want.is_some_and(|w| !w.iter().any(|s| s == slug)) {
            continue;
        }
        let e = out.entry(slug.clone()).or_insert(Entry {
            url: None,
            paragraphs: Vec::new(),
        });
        if e.url.is_none() {
            e.url = row.get_string(meta).ok().cloned();
        }
        if let Ok(t) = row.get_string(text) {
            if !t.trim().is_empty() {
                e.paragraphs.push(t.trim().to_string());
            }
        }
    }
    out
}

/// The entry as `write` gives it: a comment naming its URL, then its
/// paragraphs in sections of `per`.
fn render(e: &Entry, per: usize) -> String {
    let mut md = String::new();
    if let Some(url) = &e.url {
        md.push_str(&format!(
            "<!-- Stanford Encyclopedia of Philosophy — source: {url} -->\n\n"
        ));
    }
    for (n, group) in e.paragraphs.chunks(per).enumerate() {
        md.push_str(&format!("## Section {:03}\n\n{}\n\n", n + 1, group.join("\n\n")));
    }
    md
}

/// A JSON string as RFC 8259 escapes it.
fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn die(msg: &str) -> ! {
    eprintln!("sep-prep: {msg}");
    exit(1)
}

fn per_section(arg: &str) -> usize {
    match arg.parse::<usize>() {
        Ok(n) if n > 0 => n,
        _ => die("paragraphs-a-section must be a positive number"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.get(1).map(String::as_str) {
        Some("list") => {
            for (slug, e) in read(&args[0], None) {
                let chars: usize = e.paragraphs.iter().map(|p| p.chars().count()).sum();
                println!("{slug}\t{}\t{chars}", e.paragraphs.len());
            }
        }
        Some("write") if args.len() >= 5 => {
            let (dir, per) = (&args[2], per_section(&args[3]));
            let slugs = &args[4..];
            let entries = read(&args[0], Some(slugs));
            std::fs::create_dir_all(dir).unwrap_or_else(|e| die(&format!("make {dir}: {e}")));
            for slug in slugs {
                let Some(e) = entries.get(slug) else {
                    die(&format!("no entry `{slug}` in {}", args[0]))
                };
                let path = format!("{dir}/{slug}.md");
                File::create(&path)
                    .and_then(|mut f| f.write_all(render(e, per).as_bytes()))
                    .unwrap_or_else(|e| die(&format!("write {path}: {e}")));
                println!(
                    "{path}\t{} paragraphs\t{} sections",
                    e.paragraphs.len(),
                    e.paragraphs.len().div_ceil(per)
                );
            }
        }
        Some("jsonl") if args.len() >= 5 => {
            let (path, per) = (&args[2], per_section(&args[3]));
            let all = args[4..] == ["--all"];
            let slugs = &args[4..];
            let entries = read(&args[0], (!all).then_some(slugs));
            if !all {
                for slug in slugs {
                    if !entries.contains_key(slug) {
                        die(&format!("no entry `{slug}` in {}", args[0]));
                    }
                }
            }
            let file = File::create(path).unwrap_or_else(|e| die(&format!("create {path}: {e}")));
            let mut w = BufWriter::new(file);
            let (mut chars, mut lines) = (0usize, 0usize);
            // Each section its own url (the entry's, with the section's anchor):
            // the window planner keys documents by url, and with one url an
            // entry it saw one entry-long document, cut where its chunks fell,
            // so `window_alone` could not give a section its own window
            // (2026-12-17, 20 held-out entries).
            for (slug, e) in &entries {
                for (n, group) in e.paragraphs.chunks(per).enumerate() {
                    let url = match &e.url {
                        Some(u) => json_str(&format!("{u}#section-{:03}", n + 1)),
                        None => "null".into(),
                    };
                    let content = group.join("\n\n");
                    chars += content.chars().count();
                    lines += 1;
                    let name = format!("Section {:03}", n + 1);
                    writeln!(
                        w,
                        "{{\"id\":{},\"title\":{},\"url\":{url},\"entry\":{},\"section_name\":{},\
                         \"section_path\":[{}],\"section_depth\":2,\"heading_anchor\":{},\"content\":{}}}",
                        json_str(&format!("{slug}/section-{:03}", n + 1)),
                        json_str(&name),
                        json_str(slug),
                        json_str(&name),
                        json_str(&name),
                        json_str(&format!("section-{:03}", n + 1)),
                        json_str(&content)
                    )
                    .unwrap_or_else(|e| die(&format!("write {path}: {e}")));
                }
            }
            w.flush().unwrap_or_else(|e| die(&format!("write {path}: {e}")));
            println!("{path}\t{} entries\t{lines} sections\t{chars} characters", entries.len());
        }
        _ => die(
            "usage: sep-prep <sep.parquet> list | write <out-dir> <paragraphs-a-section> <slug>... \
             | jsonl <out.jsonl> <paragraphs-a-section> (<slug>... | --all)",
        ),
    }
}
