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
//!   sep-prep <sep.parquet> jsonl <out.jsonl> <paragraphs-a-section> [--titles <contents.html>] (<slug>... | --all)
//!       with `--titles`, SEP's table of contents (`curl -o contents.html
//!       https://plato.stanford.edu/contents.html`): each line also carries
//!       `entry_title`, the entry's own title there, which the JSONL extractor
//!       keeps as document metadata and `ceek-enrich claims-map --group
//!       entry_title` labels the map with (the parquet carries no titles);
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
            // `--titles <contents.html>`: SEP's table of contents, for each
            // entry's own title (`entry_title`); without it the lines are as
            // they were, byte for byte.
            let (titles, rest): (Option<BTreeMap<String, String>>, Vec<String>) =
                match args[4..].iter().position(|a| a == "--titles") {
                    Some(i) => {
                        let file = args.get(4 + i + 1).unwrap_or_else(|| die("--titles needs a file"));
                        let html = std::fs::read_to_string(file)
                            .unwrap_or_else(|e| die(&format!("read {file}: {e}")));
                        let mut rest = args[4..].to_vec();
                        rest.drain(i..i + 2);
                        (Some(titles(&html)), rest)
                    }
                    None => (None, args[4..].to_vec()),
                };
            let all = rest == ["--all"];
            let slugs = &rest[..];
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
            if let Some(t) = &titles {
                let missing: Vec<&String> = entries.keys().filter(|s| !t.contains_key(*s)).collect();
                if !missing.is_empty() {
                    eprintln!(
                        "sep-prep: {} of {} entries have no title in the contents (first: {}); they carry none",
                        missing.len(),
                        entries.len(),
                        missing[0]
                    );
                }
            }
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
                    let entry_title = titles
                        .as_ref()
                        .and_then(|t| t.get(slug))
                        .map(|t| format!(",\"entry_title\":{}", json_str(t)))
                        .unwrap_or_default();
                    writeln!(
                        w,
                        "{{\"id\":{},\"title\":{},\"url\":{url},\"entry\":{}{entry_title},\"section_name\":{},\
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
             | jsonl <out.jsonl> <paragraphs-a-section> [--titles <contents.html>] (<slug>... | --all)",
        ),
    }
}

/// Each entry's title in SEP's table of contents
/// (https://plato.stanford.edu/contents.html). The page lists an entry by a
/// link set in bold ("<strong>Strawson, Peter Frederick</strong>"); an entry
/// nested in another's list is named there by its part alone ("Spinoza,
/// Baruch" then "physical theory", "mathematics" then "non-deductive methods
/// in"), and its title is its parents' and its own, joined by ": " as the
/// page's own cross-references write them ("Wittgenstein, Ludwig:
/// aesthetics", "modality: medieval theories of"). A link not in bold (a
/// cross-reference) names an entry only when no bold one does. Tags are
/// dropped and character references read; nothing else changed.
fn titles(html: &str) -> BTreeMap<String, String> {
    /// An open list item: its own words before any list inside it, and its
    /// bold entry link's words.
    #[derive(Default)]
    struct Item {
        own: String,
        bold: Option<String>,
        has_list: bool,
    }
    impl Item {
        fn title(&self) -> String {
            let t = self.bold.clone().unwrap_or_else(|| self.own.clone());
            t.split_whitespace().collect::<Vec<_>>().join(" ")
        }
    }
    let (mut bold, mut plain) = (BTreeMap::new(), BTreeMap::new());
    let mut items: Vec<Item> = Vec::new();
    // The open link: its entry's slug, whether it is in bold, its words.
    let mut link: Option<(String, bool, String)> = None;
    let mut rest = html;
    while !rest.is_empty() {
        let (text, tag) = match rest.find('<') {
            Some(at) => {
                let end = rest[at..].find('>').map_or(rest.len(), |e| at + e + 1);
                let r = (&rest[..at], &rest[at..end]);
                rest = &rest[end..];
                r
            }
            None => {
                let r = (rest, "");
                rest = "";
                r
            }
        };
        let text = decode(text);
        if let Some((_, _, words)) = link.as_mut() {
            words.push_str(&text);
        }
        if let Some(item) = items.last_mut().filter(|i| !i.has_list) {
            item.own.push_str(&text);
        }
        let name = tag.trim_start_matches('<').trim_end_matches('>').split_whitespace().next().unwrap_or("");
        match name.to_ascii_lowercase().as_str() {
            "li" => items.push(Item::default()),
            "/li" => {
                items.pop();
            }
            "ul" => {
                if let Some(item) = items.last_mut() {
                    item.has_list = true;
                }
            }
            "/ul" => {
                // Items left open inside the list end with it.
                while items.last().is_some_and(|i| !i.has_list) {
                    items.pop();
                }
            }
            "a" => {
                link = tag
                    .split("href=\"entries/")
                    .nth(1)
                    .and_then(|h| h.split('/').next())
                    .filter(|s| !s.is_empty())
                    .map(|s| (s.to_string(), false, String::new()));
            }
            "strong" => {
                if let Some((_, strong, _)) = link.as_mut() {
                    *strong = true;
                }
            }
            "/a" => {
                if let Some((slug, strong, words)) = link.take() {
                    let own: String = words.split_whitespace().collect::<Vec<_>>().join(" ");
                    if own.is_empty() {
                        continue;
                    }
                    if strong {
                        let mut parts: Vec<String> = items
                            .iter()
                            .rev()
                            .skip(1)
                            .filter(|i| i.has_list)
                            .map(Item::title)
                            .filter(|t| !t.is_empty())
                            .collect();
                        parts.reverse();
                        parts.push(own.clone());
                        bold.entry(slug).or_insert(parts.join(": "));
                        if let Some(item) = items.last_mut() {
                            item.bold.get_or_insert(own);
                        }
                    } else {
                        plain.entry(slug).or_insert(own);
                    }
                }
            }
            _ => {}
        }
    }
    for (slug, t) in plain {
        bold.entry(slug).or_insert(t);
    }
    bold
}

/// HTML character references: numeric ones, and the named ones the contents
/// page uses (each named one it holds is here; an unknown one is left as written).
fn decode(s: &str) -> String {
    const NAMED: [(&str, char); 48] = [
        ("amp", '&'), ("lt", '<'), ("gt", '>'), ("quot", '"'), ("apos", '\''), ("nbsp", ' '),
        ("mdash", '—'), ("ndash", '–'), ("lsquo", '‘'), ("rsquo", '’'), ("ldquo", '“'), ("rdquo", '”'),
        ("copy", '©'), ("szlig", 'ß'), ("ccedil", 'ç'), ("ntilde", 'ñ'), ("scaron", 'š'), ("Scaron", 'Š'),
        ("aacute", 'á'), ("Aacute", 'Á'), ("acirc", 'â'), ("aring", 'å'), ("Aring", 'Å'), ("atilde", 'ã'),
        ("auml", 'ä'), ("agrave", 'à'), ("eacute", 'é'), ("Eacute", 'É'), ("ecirc", 'ê'), ("egrave", 'è'),
        ("euml", 'ë'), ("iacute", 'í'), ("icirc", 'î'), ("iuml", 'ï'), ("oacute", 'ó'), ("ocirc", 'ô'),
        ("ograve", 'ò'), ("oslash", 'ø'), ("Oslash", 'Ø'), ("ouml", 'ö'), ("Ouml", 'Ö'), ("otilde", 'õ'),
        ("uacute", 'ú'), ("ucirc", 'û'), ("ugrave", 'ù'), ("uuml", 'ü'), ("Uuml", 'Ü'), ("yacute", 'ý'),
    ];
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let ch = end.and_then(|e| {
            let name = &rest[1..e];
            if let Some(n) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(n, 16).ok().and_then(char::from_u32)
            } else if let Some(n) = name.strip_prefix('#') {
                n.parse::<u32>().ok().and_then(char::from_u32)
            } else {
                NAMED.iter().find(|(k, _)| *k == name).map(|(_, c)| *c)
            }
        });
        match (ch, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{decode, titles};

    /// The shapes of SEP's contents page (2026-12-18): top-level entries, an
    /// entry with its parts listed under it, parts listed under a plain word,
    /// two parts of one name under different words, cross-references.
    const PAGE: &str = r#"<ul>
<li> modality &mdash; see <a href="entries/modality-medieval/">modality: medieval theories of</a> </li>
<li> <a href="entries/strawson/"><strong>Strawson, Peter Frederick</strong></a> (Paul Snowdon) </li>
<li> <a href="entries/spinoza/"><strong>Spinoza, Baruch</strong></a> (Steven Nadler)
   <ul>
   <li> <a href="entries/spinoza-physics/"><strong>physical theory</strong></a> (Richard Manning) </li>
   </ul>
</li>
<li> mathematics
   <ul>
   <li> <a href="entries/mathematics-nondeductive/"><strong>non-deductive methods in</strong></a> (Alan Baker) </li>
   </ul>
</li>
<li> modality
   <ul>
   <li> <a href="entries/modality-medieval/"><strong>medieval theories of</strong></a> (Simo Knuuttila) </li>
   </ul>
</li>
<li> terms, properties of
   <ul>
   <li> <a href="entries/medieval-terms/"><strong>medieval theories of</strong></a> (Stephen Read) </li>
   </ul>
</li>
<li> <a href="entries/newton-principia/"><strong><em>Philosophiae Naturalis Principia Mathematica</em></strong></a> (George Smith) </li>
<li> <a href="entries/paradox-simpson/"><strong>Simpson&rsquo;s paradox</strong></a> </li>
<li> <a href="entries/bhartrhari/"><strong>Bhart&#7771;hari</strong></a> </li>
<li> see <a href="entries/only-cross/">ethics &amp; law</a> </li>
</ul>"#;

    #[test]
    fn an_entry_is_titled_by_its_bold_link_and_the_entries_it_is_listed_under() {
        let t = titles(PAGE);
        assert_eq!(t["strawson"], "Strawson, Peter Frederick");
        assert_eq!(t["spinoza"], "Spinoza, Baruch");
        assert_eq!(t["spinoza-physics"], "Spinoza, Baruch: physical theory");
        assert_eq!(t["mathematics-nondeductive"], "mathematics: non-deductive methods in");
        assert_eq!(t["modality-medieval"], "modality: medieval theories of");
        assert_eq!(t["medieval-terms"], "terms, properties of: medieval theories of");
        assert_eq!(t["newton-principia"], "Philosophiae Naturalis Principia Mathematica");
        assert_eq!(t["paradox-simpson"], "Simpson’s paradox");
        assert_eq!(t["bhartrhari"], "Bhartṛhari");
        assert_eq!(t["only-cross"], "ethics & law");
    }

    #[test]
    fn references_are_read_and_an_unknown_one_is_left() {
        assert_eq!(decode("Kum&#257;rila &mdash; &#x101; &bogus; a & b"), "Kumārila — ā &bogus; a & b");
    }
}
