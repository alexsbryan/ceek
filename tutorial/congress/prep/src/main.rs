// SPDX-License-Identifier: AGPL-3.0-or-later
//! The prep for the tutorial's Congress record (tutorial/congress/prep.sh): one JSON line a document, either a
//! House member's floor-speech turn (kvenanzi/congressional-record-speeches-1995-2026)
//! or one of their disclosed trades (OptimistFi/house-stock-trades), both carrying the
//! member's bioguide id and official name from unitedstates/congress-legislators, so
//! the graph can resolve a trader and a speaker to one person.
//!
//!   congress-prep <source-dir> <out.jsonl> <since YYYY-MM-DD> <top-n-traders> <congress>...
//!
//! A trade is matched to a member by its seat (state and district) and the member's
//! surname appearing in the trade's name; an unmatched trade is counted and kept out
//! (named in the report, never guessed).
//!
//! A trade line also says its company so a plain field filter finds it (2026-12-10):
//! `issuer` (the canonical name its ticker-carrying lines fold to, for options, notes,
//! cut-off and OCR-damaged names too), `issuer_ticker`, `issuer_how` (a closed set:
//! [`How`]), `security` and `security_how` ([`security_of`]), the source columns
//! asset_type, ticker_from_name, description, filing_status, exercise,
//! cap_gains_over_200 and account, and the duplicate flags `restates` and
//! `also_filed_in` ([`duplicates`]). The `content` sentence keeps the old fold in its
//! "issuer" slot, so every document's text is what it was.
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::RowAccessor;
use parquet::schema::types::Type;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;

struct Member {
    bioguide: String,
    name: String,
    /// What the member is called: nickname (or first name) and surname, "Buddy Carter"
    /// for Earl L. "Buddy" Carter, so a question's everyday name meets the record.
    common: String,
    party: String,
}

fn legislators(dir: &str) -> HashMap<(String, String), Vec<(String, Member)>> {
    // (state, district) -> [(surname lowercased, member)]
    let mut seats: HashMap<(String, String), Vec<(String, Member)>> = HashMap::new();
    for f in ["legislators-current.csv", "legislators-historical.csv"] {
        let mut r = csv::Reader::from_path(format!("{dir}/{f}")).expect(f);
        let h = r.headers().unwrap().clone();
        let col = |n: &str| h.iter().position(|x| x == n).unwrap();
        let (fi, ni) = (col("first_name"), col("nickname"));
        let (ln, full, ty, st, di, pa, bg) = (
            col("last_name"),
            col("full_name"),
            col("type"),
            col("state"),
            col("district"),
            col("party"),
            col("bioguide_id"),
        );
        for rec in r.records() {
            let rec = rec.unwrap();
            // Senators too, under district "SEN": a House member who later moved to the
            // Senate (Hern) is listed now as a senator; the same-state fallback finds them.
            let d: u32 = rec[di].parse().unwrap_or(0);
            let d = if &rec[ty] == "rep" { format!("{d:02}") } else { "SEN".to_string() };
            seats
                .entry((rec[st].to_string(), d))
                .or_default()
                .push((
                    fold(&rec[ln]),
                    Member {
                        bioguide: rec[bg].to_string(),
                        name: rec[full].to_string(),
                        common: format!("{} {}", if rec[ni].is_empty() { &rec[fi] } else { &rec[ni] }, &rec[ln]),
                        party: rec[pa].to_string(),
                    },
                ));
        }
    }
    seats
}

/// Lowercase with the accents this roster uses folded (Sánchez, Velázquez), so a
/// disclosure's plain spelling meets the roster's.
fn fold(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c {
        'á' | 'à' | 'ä' => 'a', 'é' | 'è' | 'ë' => 'e', 'í' | 'ï' => 'i', 'ó' | 'ö' => 'o', 'ú' | 'ü' => 'u', 'ñ' => 'n', c => c,
    }).collect()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 6 {
        eprintln!("usage: congress-prep <source-dir> <out.jsonl> <since> <top-n> <congress>...");
        std::process::exit(2);
    }
    let (dir, out, since) = (&a[1], &a[2], a[3].as_str());
    // <top-n>: a number of the most active traders, or a comma list of bioguide ids.
    let pick: Option<HashSet<String>> = a[4].parse::<usize>().err().map(|_| a[4].split(',').map(String::from).collect());
    let top_n = a[4].parse::<usize>().unwrap_or(usize::MAX);
    let seats = legislators(dir);

    // Trades since `since`, matched to members.
    let mut trades: Vec<Map<String, Value>> = Vec::new();
    let mut unmatched: BTreeMap<String, usize> = BTreeMap::new();
    let mut per_member: HashMap<String, usize> = HashMap::new();
    let mut names: HashMap<String, (String, String, String)> = HashMap::new();
    // Every line of the dataset that carries a ticker, all years and all members: the
    // names a company is filed under, the only evidence a tickerless line is resolved by.
    let mut carried: Vec<Carried> = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(format!("{dir}/trades")).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    for p in files {
        let mut r = csv::Reader::from_path(&p).unwrap();
        let h = r.headers().unwrap().clone();
        for rec in r.records() {
            let rec = rec.unwrap();
            let m: Map<String, Value> = h.iter().zip(rec.iter()).map(|(k, v)| (k.to_string(), json!(v))).collect();
            let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            if !s("ticker").is_empty() {
                carried.push(Carried { ticker: s("ticker"), asset: s("asset"), holder: s("member"), recent: s("transaction_date").as_str() >= since });
            }
            if s("transaction_date").as_str() < since {
                continue;
            }
            let seat = s("state_district");
            let (st, di) = seat.split_at(seat.len().min(2));
            let who = fold(&s("member"));
            // The seat first; then, for a member whose seat changed (redistricting, a move to
            // the Senate), the one member of that state whose surname the name holds.
            let hit = seats.get(&(st.to_string(), di.to_string())).and_then(|c| {
                c.iter().find(|(ln, _)| who.contains(ln.as_str()))
            }).or_else(|| {
                let same: Vec<_> = seats.iter().filter(|((s2, _), _)| s2 == st)
                    .flat_map(|(_, c)| c.iter()).filter(|(ln, _)| who.split_whitespace().any(|w| w == ln.as_str())).collect();
                let ids: HashSet<&str> = same.iter().map(|(_, m)| m.bioguide.as_str()).collect();
                if ids.len() == 1 { same.into_iter().next() } else { None }
            });
            let Some((_, mem)) = hit else {
                *unmatched.entry(format!("{} {}", s("member"), seat)).or_default() += 1;
                continue;
            };
            *per_member.entry(mem.bioguide.clone()).or_default() += 1;
            names.insert(mem.bioguide.clone(), (mem.name.clone(), mem.party.clone(), mem.common.clone()));
            let mut m = m;
            m.insert("member_id".into(), json!(mem.bioguide));
            m.insert("member_name".into(), json!(mem.name));
            m.insert("member_party".into(), json!(mem.party));
            m.insert("common_name".into(), json!(mem.common));
            trades.push(m);
        }
    }
    let mut ranked: Vec<_> = per_member.iter().collect();
    ranked.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
    let chosen: HashSet<String> = match &pick { Some(p) => p.clone(), None => ranked.iter().take(top_n).map(|(b, _)| (*b).clone()).collect() };

    // The issuer of each ticker: the name most of its lines fold to, so share classes and
    // renames (GOOG, GOOGL; FB, META) are one issuer. A line with no ticker folds its own
    // asset name (audit R5: 16% of lines had no ticker and so no company at all).
    let mut folds: HashMap<String, HashMap<String, usize>> = HashMap::new();
    for m in &trades {
        let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let i = issuer_of(&s("asset"));
        if !s("ticker").is_empty() && !i.is_empty() {
            *folds.entry(s("ticker")).or_default().entry(i).or_default() += 1;
        }
    }
    let issuer_of_ticker: HashMap<String, String> = folds
        .iter()
        .map(|(t, names)| (t.clone(), names.iter().max_by_key(|(n, c)| (**c, std::cmp::Reverse((*n).clone()))).unwrap().0.clone()))
        .collect();
    // Lines per ticker in the trade set: which of a company's tickers is its common one.
    let mut recent: HashMap<String, usize> = HashMap::new();
    for m in &trades {
        let t = m.get("ticker").and_then(|v| v.as_str()).unwrap_or("");
        if !t.is_empty() {
            *recent.entry(t.to_string()).or_default() += 1;
        }
    }
    let ev = Evidence::build(&carried, &issuer_of_ticker, &recent);
    eprintln!("evidence: {} ticker-carrying lines, {} tickers, {} name keys, {} issuers", carried.len(), ev.canon.len(), ev.by_key.len(), ev.common.len());
    let dups = duplicates(trades.iter().filter(|m| chosen.contains(m.get("member_id").and_then(|v| v.as_str()).unwrap_or(""))));
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut w = BufWriter::new(File::create(out).unwrap());
    let mut n_trades = 0;
    // Each line of a report is its own trade: two identical lines (one stock bought twice
    // on a day) are two trades, so the line number is in the text, which ingest dedups on.
    let mut line_of: HashMap<String, usize> = HashMap::new();
    for m in &trades {
        let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !chosen.contains(&s("member_id")) {
            continue;
        }
        let ticker = if s("ticker").is_empty() { "none".to_string() } else { s("ticker") };
        let issuer = issuer_of_ticker.get(&s("ticker")).cloned().unwrap_or_else(|| issuer_of(&s("asset")));
        let issuer_said = if issuer.is_empty() { "none".to_string() } else { issuer.clone() };
        let asset = s("asset");
        // A closed set, so a question's "spouse" meets the record's: member, spouse, joint, dependent child.
        let owner = match s("owner").as_str() { "" | "self" => "member".to_string(), o => o.to_string() };
        let industry = if s("industry").is_empty() { String::new() } else { format!(" Industry [{}].", s("industry")) };
        let line = { let n = line_of.entry(s("doc_id")).or_default(); *n += 1; *n };
        // The band as the form prints it. The dataset writes "Over $1,000,000" (the spouse
        // and dependent band) as low 1000000 with no high; its least is $1,000,001, so
        // amount_low says that, or a rule "above $1,000,000" leaves the band out (audit R6:
        // Q3 missed 18 such trades).
        let (low, high) = (s("amount_low"), s("amount_high"));
        let amount_low = match (low.parse::<f64>(), high.is_empty()) {
            (Ok(l), true) if l.fract() == 0.0 => format!("{}", l as i64 + 1),
            _ => low.clone(),
        };
        // Digits only in the text, as the rule reads them; the form's own label beside an
        // open band.
        let amount = if high.is_empty() {
            format!("${amount_low} or more (the form's band: over {})", usd(&low))
        } else {
            format!("${low} to ${high}")
        };
        // The dataset keeps a partial sale as transaction "sale" plus partial_sale "yes"
        // (3,004 of 9,365 sales in 2025-26); dropping the flag made "sold all of it" and
        // "sold some" the same trade (audit part 5, 4 of 25 lines).
        let partial = s("partial_sale") == "yes";
        let tx = if partial { format!("partial {}", s("transaction")) } else { s("transaction") };
        let article = if tx.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
        // What the dataset itself doubts, said in the text: its date_anomaly flag, and any
        // date after the filing date (a form cannot report a later trade or notice:
        // 20035776's notice dated 2029-04-29 on a form filed 2026-11-23, unflagged).
        let filed = s("filing_date");
        let mut doubts: Vec<String> = Vec::new();
        if s("date_anomaly") == "yes" {
            doubts.push("the dataset flags a date on this line as anomalous".into());
        }
        for (k, what) in [("transaction_date", "traded"), ("notification_date", "notification")] {
            let v = s(k);
            if !v.is_empty() && !filed.is_empty() && v > filed {
                doubts.push(format!("the {what} date {v} is after the filing date {filed}, so it cannot be right"));
            }
        }
        if s("scanned_form") == "yes" {
            doubts.push("this line was read by OCR from a scanned paper form".into());
        }
        let doubts = if doubts.is_empty() { String::new() } else { format!(" Note: {}.", doubts.join("; ")) };
        let content = format!(
            "Periodic transaction report {doc}, dataset entry {line} (the dataset's order, not the form's line), filed {filed} by Representative {name} ({seat}): {article} {tx} of {asset} (ticker {ticker}, issuer {issuer_said}), held by owner [{owner}], amount {amount}, traded on {td} and reported to the member on {nd}.{industry}{doubts}",
            doc = s("doc_id"), name = s("member_name"), seat = s("state_district"),
            td = s("transaction_date"),
            // A blank notification date is said, never left as an empty slot.
            nd = if s("notification_date").is_empty() { "no date given".to_string() } else { s("notification_date") },
        );
        let mut d = Map::new();
        d.insert("id".into(), json!(format!("trade-{}-{}", s("doc_id"), n_trades)));
        d.insert("title".into(), json!(format!("Trade: {} {} {} ({})", s("member_name"), tx, if s("ticker").is_empty() { s("asset") } else { s("ticker") }, s("transaction_date"))));
        d.insert("content".into(), json!(content));
        d.insert("url".into(), json!(s("url")));
        d.insert("kind".into(), json!("trade"));
        d.insert("date".into(), json!(s("transaction_date")));
        d.insert("author".into(), json!(s("member_name")));
        for k in ["member_id", "member_party", "common_name", "state_district", "ticker", "asset", "transaction", "owner", "amount_high", "transaction_date", "notification_date", "filing_date", "sector", "industry", "doc_id", "scanned_form", "date_anomaly", "account_not_read"] {
            d.insert(k.into(), json!(s(k)));
        }
        d.insert("amount_low".into(), json!(amount_low));
        // The content sentence above keeps the old fold (`issuer`), so a document's text
        // is what it was; the field is the resolved issuer, the one a filter meets.
        let res = ev.resolve(&asset, &s("ticker"), &s("member"), s("scanned_form") == "yes");
        let (security, security_how) = security_of(&s("asset_type"), &asset, !res.ticker.is_empty() || !s("ticker").is_empty());
        *tally.entry(format!("issuer_how {}", res.how.as_str())).or_default() += 1;
        *tally.entry(format!("security {security} ({security_how})")).or_default() += 1;
        if s("ticker").is_empty() && !res.ticker.is_empty() {
            *tally.entry("tickerless lines given an issuer_ticker".into()).or_default() += 1;
        }
        d.insert("issuer".into(), json!(res.issuer));
        d.insert("issuer_ticker".into(), json!(res.ticker));
        d.insert("issuer_how".into(), json!(res.how.as_str()));
        d.insert("security".into(), json!(security));
        d.insert("security_how".into(), json!(security_how));
        for k in ["asset_type", "ticker_from_name", "description", "filing_status", "exercise", "cap_gains_over_200", "account"] {
            d.insert(k.into(), json!(s(k)));
        }
        let key = (s("doc_id"), line_identity(m));
        let (restates, also) = dups.get(&key).cloned().unwrap_or_default();
        if !restates.is_empty() {
            *tally.entry("duplicate: restates".into()).or_default() += 1;
        }
        if !also.is_empty() {
            *tally.entry("duplicate: also_filed_in".into()).or_default() += 1;
        }
        d.insert("restates".into(), json!(restates));
        d.insert("also_filed_in".into(), json!(also));
        d.insert("amount_band".into(), json!(if high.is_empty() { format!("over {}", usd(&low)) } else if low == high { usd(&low) } else { format!("{} to {}", usd(&low), usd(&high)) }));
        d.insert("partial_sale".into(), json!(if partial { "yes" } else { "no" }));
        writeln!(w, "{}", Value::Object(d)).unwrap();
        n_trades += 1;
    }

    // Speech turns of the chosen members.
    let cols = ["date", "gid", "chamber", "title", "turn", "speaker", "bioguide", "text", "n_words", "included", "template", "duplicate"];
    let (mut n_turns, mut n_words) = (0usize, 0i64);
    // The heading each turn is printed under, read from the granule's page on govinfo
    // (source/crec-html, fetch-crec.sh). The dataset gives every item of a granule the
    // first item's heading (audit part 5: 2 of 12 sampled speeches under another
    // tribute's heading), and cuts long ones with "...".
    let pages = format!("{dir}/crec-html");
    let mut page_cache: HashMap<String, Option<Page>> = HashMap::new();
    if let Ok(entries) = std::fs::read_dir(&pages) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(gid) = name.strip_suffix(".htm") {
                let page = std::fs::read_to_string(e.path()).ok().map(|h| Page::parse(&h));
                page_cache.insert(gid.to_string(), page);
            }
        }
    }
    let procedures = procedural(page_cache.values().flatten());
    eprintln!("record pages: {}; recurring headings: {}", page_cache.len(), procedures.len());
    let mut heading_tally: BTreeMap<&'static str, usize> = BTreeMap::new();
    for c in &a[5..] {
        let f = File::open(format!("{dir}/turns_{c}.parquet")).unwrap();
        let r = SerializedFileReader::new(f).unwrap();
        let root = r.metadata().file_metadata().schema_descr().root_schema().clone();
        let fields: Vec<Arc<Type>> = root.get_fields().iter().filter(|f| cols.contains(&f.name())).cloned().collect();
        let proj = Type::group_type_builder("schema").with_fields(fields).build().unwrap();
        let idx: HashMap<String, usize> = proj.get_fields().iter().enumerate().map(|(i, f)| (f.name().to_string(), i)).collect();
        for row in r.get_row_iter(Some(proj)).unwrap() {
            let row = row.unwrap();
            let g = |k: &str| row.get_string(idx[k]).map(|s| s.to_string()).unwrap_or_default();
            let b = |k: &str| row.get_bool(idx[k]).unwrap_or(false);
            let bg = g("bioguide");
            if !chosen.contains(&bg) || g("chamber") != "House" || !b("included") || b("template") || b("duplicate") {
                continue;
            }
            let (name, party, common) = names[&bg].clone();
            let turn = row.get_long(idx["turn"]).unwrap_or(0);
            let words = row.get_long(idx["n_words"]).unwrap_or(0);
            let gid = g("gid");
            let page = page_cache
                .entry(gid.clone())
                .or_insert_with(|| std::fs::read_to_string(format!("{pages}/{gid}.htm")).ok().map(|h| Page::parse(&h)));
            let found = page.as_ref().map(|p| p.place_of(&g("text")).map(|at| p.heading_at(at, &procedures)));
            // The page's own heading (its first, not a procedure) and, when it differs,
            // the nearest heading above the turn: printed as the page prints them, two
            // levels, so a tribute among several shows its own title under the page's
            // ("RECOGNIZING MARTIN HOGAN" / "Honoring Linda Davis") and a debate its
            // amendment under the bill. Choosing one guessed: a sub-heading inside an
            // inserted article ("Background") is not the debate.
            let top = page.as_ref().and_then(|p| p.heading_at(usize::MAX, &procedures).and(p.first_heading(&procedures)));
            let (heading, section, how) = match found {
                None => (None, None, "no page"),
                Some(None) => (None, None, "words not found on the page"),
                // A continuation page shows only procedure ("General Leave"): it does
                // not contradict the dataset's heading, which stands, so marked.
                Some(Some(None)) => (Some(g("title")), None, "the dataset's; the page shows only procedure"),
                Some(Some(Some(near))) => {
                    let top = top.unwrap_or_else(|| near.clone());
                    let agrees = letters(&top) == letters(&g("title"));
                    let section = (letters(&near) != letters(&top)).then_some(near);
                    let how = match (agrees, section.is_some()) {
                        (true, false) => "page agrees with the dataset",
                        (true, true) => "page agrees, and a sub-heading stands over the turn",
                        (false, false) => "page's heading differs from the dataset's",
                        (false, true) => "page's heading differs, and a sub-heading stands over the turn",
                    };
                    (Some(top), section, how)
                }
            };
            *heading_tally.entry(how).or_default() += 1;
            let d = json!({
                "id": format!("speech-{gid}-{turn}"),
                "title": format!("{} — {} ({}, {})", g("title"), name, g("chamber"), g("date")),
                // The Record prints a turn under its debate's heading; the reader is shown
                // only a document's text, so the heading leads it, as on the page. Without
                // it a stand on "the bill" had no number or title to name (2026-12-08).
                // Only a heading the page confirms leads the text: a wrong one misnames
                // the bill a stand is on. Without one the reader gets the words alone.
                "content": match (&heading, &section) {
                    (Some(h), Some(sub)) => format!("{h}\n{sub}\n\n{}", g("text")),
                    (Some(h), None) => format!("{h}\n\n{}", g("text")),
                    _ => g("text"),
                },
                // The package is the day's Record, CREC-<date>; the granule's "-ptN" names a
                // part inside it, not a package (audit part 5: every -pt1 URL went to
                // govinfo's error page; CREC-<date> fetched all 12).
                "url": format!("https://www.govinfo.gov/content/pkg/{}/html/{}.htm", package_of(&gid), gid),
                "kind": "speech",
                "date": g("date"),
                "author": name,
                "member_id": bg,
                "member_party": party,
                "common_name": common,
                "speaker_printed": g("speaker"),
                "debate": heading.clone().unwrap_or_default(),
                "section": section.clone().unwrap_or_default(),
                "debate_dataset": g("title"),
                "debate_source": how,
                "gid": gid,
            });
            writeln!(w, "{d}").unwrap();
            n_turns += 1;
            n_words += words;
        }
    }
    w.flush().unwrap();

    for (how, n) in &heading_tally {
        eprintln!("speech headings: {how}: {n}");
    }
    for (what, n) in &tally {
        eprintln!("trades: {what}: {n}");
    }
    eprintln!("trades since {since}: {} matched to {} members; unmatched {} trades:", trades.len(), per_member.len(), unmatched.values().sum::<usize>());
    for (k, v) in &unmatched {
        eprintln!("  unmatched: {k} ({v})");
    }
    eprintln!("chosen {} members:", chosen.len());
    for (b, n) in ranked.iter().filter(|(b, _)| chosen.contains(*b)) {
        eprintln!("  {} {} {}: {} trades", b, names[*b].0, names[*b].1, n);
    }
    eprintln!("wrote {n_trades} trade documents and {n_turns} speech turns ({n_words} words) to {out}");
}

/// The issuer an asset name folds to: its name without the ticker in parentheses,
/// share class, stock type or corporate suffix, upper-cased ("Alphabet Inc. - Class A
/// Common Stock (GOOGL)" and "ALPHABET INC-CL C" are both ALPHABET). Empty for a name
/// that is an option or a note on another security.
pub fn issuer_of(asset: &str) -> String {
    let up = asset.to_uppercase();
    if up.starts_with("PUT ") || up.starts_with("CALL ") || up.contains(" OPTION") {
        return String::new();
    }
    let mut t: String = up.split(" (").next().unwrap_or(&up).to_string();
    for cut in [" - ", " -CL", "-CL ", " CL ", " CLASS ", " CMN", " COMMON", " CAP STK", " ORD", " ADR", " SPONSORED", " SHS", " COM", " NEW"] {
        if let Some(i) = t.find(cut) {
            t.truncate(i);
        }
    }
    let words: Vec<&str> = t
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '&')
        .filter(|w| !w.is_empty())
        .collect();
    let mut keep: Vec<&str> = words.clone();
    while let Some(last) = keep.last() {
        if ["INC", "CORP", "CORPORATION", "CO", "COMPANY", "LTD", "PLC", "LP", "LLC", "HOLDINGS", "HLDGS", "GROUP", "SA", "NV", "AG", "THE"].contains(last) && keep.len() > 1 {
            keep.pop();
        } else {
            break;
        }
    }
    keep.join(" ")
}

/// One line of the dataset (any year, any member) that carries a ticker: the evidence a
/// tickerless line's issuer is resolved by. Nothing outside the dataset is consulted.
pub struct Carried {
    pub ticker: String,
    pub asset: String,
    /// The filer as the dataset names them ("Rohit Khanna"): whose holdings these are.
    pub holder: String,
    /// The line is in the trade set (traded on or after <since>).
    pub recent: bool,
}

/// The issuers a name key (or stem) is carried under: by the trade set's own lines, and
/// by every year's. The trade set's outrank the rest: a ticker of another year (a
/// retired listing, a mis-keyed ticker: "Ally Financial Inc. (ALYF)" in 2021) does not
/// compete with the company's current one for a name the current one carries.
#[derive(Debug, Default)]
pub struct Seen {
    pub recent: BTreeSet<String>,
    pub all: BTreeSet<String>,
}

impl Seen {
    pub fn issuers(&self) -> &BTreeSet<String> {
        if self.recent.is_empty() { &self.all } else { &self.recent }
    }
    fn add(&mut self, issuer: &str, recent: bool) {
        if recent {
            self.recent.insert(issuer.to_string());
        }
        self.all.insert(issuer.to_string());
    }
}

/// How a line's issuer was established; a closed set, said on every trade line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// The line's own ticker: the issuer its ticker-carrying lines already fold to.
    Ticker,
    /// A ticker printed in the name ("Global X Funds Defense - SHLD", "... (GOOGL)") that
    /// other lines of the dataset carry as their ticker.
    TickerInName,
    /// An option whose underlying's ticker is printed in it ("PUT (GOOGL) ...",
    /// "CALL/AAPL FLEX ...", "SPY Option") and is a ticker the dataset carries. An option
    /// that prints only a name is resolved by the name rules below and says which.
    OptionUnderlying,
    /// The name's key is exactly the key of names carried with a ticker, all of one issuer.
    Name,
    /// The name is cut off (the 30-column field of some brokers' statements:
    /// "SENSATA TECHNOLOGIES HOLDING P") and is the start of names of exactly one issuer.
    TruncatedName,
    /// A scanned form's name within a small edit distance of exactly one issuer's carried
    /// name and of no other ([`Evidence::near`] has the thresholds and why).
    OcrNearMatch,
    /// A rule found the name under two or more issuers: not resolved; the issuer is the
    /// line's own folded name.
    Ambiguous,
    /// No rule found it: the issuer is the line's own folded name (municipal bonds,
    /// private funds, names no line carries with a ticker).
    OwnName,
    /// No name to fold.
    None,
}

impl How {
    pub fn as_str(self) -> &'static str {
        match self {
            How::Ticker => "ticker",
            How::TickerInName => "ticker in name",
            How::OptionUnderlying => "option underlying",
            How::Name => "name",
            How::TruncatedName => "truncated name",
            How::OcrNearMatch => "ocr near match",
            How::Ambiguous => "ambiguous",
            How::OwnName => "own name",
            How::None => "none",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Resolved {
    pub issuer: String,
    /// The issuer's common ticker; blank when the issuer is not one carried with a ticker.
    pub ticker: String,
    pub how: How,
}

/// Words that end an issuer's name: the share class or stock kind that follows it
/// ("ALPHABET INC CMN CLASS A", "ACCENTURE PLC CL A", "HSBC HOLDINGS PLC SPONSORED ADR").
const MARKERS: &[&str] = &[
    "CMN", "COMN", "COM", "COMMON", "STK", "STOCK", "SHS", "SHARES", "ORD", "ORDINARY", "ADR", "ADRS", "ADS",
    "SPONSORED", "UNSPONSORED", "SPON", "UNSPON", "UNSP", "UNSPONSORD", "CL", "CLASS", "CLA", "CLB", "CLC", "REG",
    "DEPOSITARY", "PFD", "SHRS", "VTG", "NON", "ISIN",
];
/// Words that end the issuer's name on a bond or note ("ALPHABET INC NOTE 4.7% MAT ...").
const BOND_WORDS: &[&str] = &[
    "NOTE", "NOTES", "BOND", "BONDS", "BD", "BDS", "MTN", "HYBRID", "DEB", "DEBS", "DEBENTURE", "DEBENTURES",
    "PERPETUAL", "CPN", "COUPON", "MAT", "MATURING", "MATURES", "DUE", "FXD", "FRN", "BILL", "BILLS",
];
/// A fund's name: its bond words are part of the name, not the end of it.
const FUND_WORDS: &[&str] = &["ETF", "ETFS", "ETN", "FUND", "FUNDS", "FD", "FDS", "INDEX", "IDX", "ADMIRAL", "ADM", "SPDR", "ISHARES", "PORTFOLIO"];
/// A government's security: the Treasury, and a state's or city's bond.
const GOVT_WORDS: &[&str] = &[
    "TREASURY", "TREAS", "TSY", "GO", "REV", "REVENUE", "ISD", "SCH", "SCHOOL", "DIST", "MUNI", "MUN", "MUNICIPAL",
    "UTIL", "HSG", "CNTY", "COUNTY", "TPK", "UTX", "AUTH", "AUTHORITY",
];
/// Corporate words dropped from the end of a key ("MEDTRONIC PUBLIC LIMITED COMPANY" is
/// MEDTRONIC), so one company's spellings meet.
const CORP_WORDS: &[&str] = &[
    "INC", "INCORPORATED", "CORP", "CORPORATION", "CO", "COS", "COMPANY", "COMPANIES", "LTD", "LIMITED", "PLC",
    "PUBLIC", "LP", "LLC", "HOLDINGS", "HOLDING", "HLDGS", "HLDG", "GROUP", "GRP", "SA", "NV", "AG", "SE", "THE",
    "NEW", "DEL", "&",
    // Where a company is incorporated or listed, printed after its name: "ASML HOLDING NV
    // NY", "FEDEX CORP DELAWARE", "FISERV INC WISC".
    "NY", "EURO", "DELAWARE", "WISC", "GEORGIA",
];
const MONTHS: &[&str] = &["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];

/// A name's words, upper-cased: punctuation is a space, an apostrophe is dropped
/// ("DOMINO'S" is DOMINOS), a run of single letters is one word ("U.S." and "U S" are
/// US, "N.V." is NV) and a lone S joins the word before it ("CASEY S" is CASEYS).
pub fn words_of(s: &str) -> Vec<String> {
    let clean: String = s
        .to_uppercase()
        .chars()
        .filter(|c| *c != '\'' && *c != '’')
        .map(|c| if c.is_alphanumeric() || c == '&' { c } else { ' ' })
        .collect();
    let mut out: Vec<String> = Vec::new();
    let mut run = String::new();
    for w in clean.split_whitespace() {
        if w.chars().count() == 1 && w.chars().all(|c| c.is_alphabetic()) {
            run.push_str(w);
            continue;
        }
        flush_run(&mut out, &mut run);
        out.push(w.to_string());
    }
    flush_run(&mut out, &mut run);
    out
}

fn flush_run(out: &mut Vec<String>, run: &mut String) {
    if run.is_empty() {
        return;
    }
    match (run.as_str(), out.last_mut()) {
        ("S", Some(prev)) => prev.push('S'),
        _ => out.push(run.clone()),
    }
    run.clear();
}

/// A coupon, a price or a date: "5.75%", "4.912", "11/15/2035", "2032-02-15".
fn coupon_like(raw: &str) -> bool {
    let digits = raw.chars().any(|c| c.is_ascii_digit());
    raw.contains('%')
        || (digits && raw.contains('/'))
        || (digits && raw.contains('.') && raw.trim_matches(|c: char| !c.is_ascii_digit()).chars().all(|c| c.is_ascii_digit() || c == '.'))
        || (raw.len() >= 8 && raw.matches('-').count() == 2 && raw.chars().all(|c| c.is_ascii_digit() || c == '-'))
}

/// A security name read for its issuer: `words` up to the share class, the bond terms or
/// a parenthesis; `stem` those words as printed (for the cut-off test); `key` the words
/// with the corporate suffix dropped (for the exact test).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub words: Vec<String>,
    pub stem: String,
    pub key: String,
}

impl Name {
    pub fn of(asset: &str) -> Name {
        let up = asset.to_uppercase();
        let up = up.split(" (").next().unwrap_or("");
        let up = up.split(" - ").next().unwrap_or("");
        let fund = words_of(up).iter().any(|w| FUND_WORDS.contains(&w.as_str()));
        // A coupon or a date ends a bond's name; then the share-class or bond words do.
        let mut raw: Vec<&str> = Vec::new();
        for r in up.split_whitespace() {
            if !raw.is_empty() && !fund && coupon_like(r) {
                break;
            }
            raw.push(r);
        }
        let mut words: Vec<String> = Vec::new();
        for w in words_of(&raw.join(" ")) {
            if !words.is_empty() && (MARKERS.contains(&w.as_str()) || (!fund && BOND_WORDS.contains(&w.as_str()))) {
                if w == "STK" && words.last().is_some_and(|l| l == "CAP") && words.len() > 1 {
                    words.pop();
                }
                break;
            }
            words.push(w);
        }
        // "TOPGOLF CALLAWAY BRANDS CORP CM": the CMN marker itself cut off.
        if words.len() >= 3 && words.last().is_some_and(|l| l == "CM" || l == "CN") {
            words.pop();
        }
        let stem = words.join(" ");
        let key = key_of(&words);
        Name { words, stem, key }
    }
}

/// The key of a name's words: INTL is INTERNATIONAL, AND is &, a leading THE and the
/// trailing corporate words dropped.
pub fn key_of(words: &[String]) -> String {
    let mut k: Vec<&str> = words
        .iter()
        .map(|w| match w.as_str() {
            "INTL" => "INTERNATIONAL",
            "AND" => "&",
            w => w,
        })
        .collect();
    if k.len() > 1 && k[0] == "THE" {
        k.remove(0);
    }
    while k.len() > 1 && k.last().is_some_and(|l| CORP_WORDS.contains(l)) {
        k.pop();
    }
    if k.len() == 1 && CORP_WORDS.contains(&k[0]) {
        return String::new();
    }
    k.join(" ")
}

/// A ticker's letters and digits only: BRK.B, BRK-B, BRK/B and BRKB are one.
fn bare(t: &str) -> String {
    t.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase()
}

fn ticker_shaped(t: &str) -> bool {
    let n = t.chars().count();
    (1..=6).contains(&n) && t.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || ".-/".contains(c))
}

/// An option: PUT or CALL first, or the word OPTION after the underlying ("SPY Option";
/// "Option Care Health" is a company).
pub fn is_option(asset: &str) -> bool {
    let up = asset.trim().to_uppercase();
    let w = words_of(&up);
    ["PUT ", "CALL ", "PUT/", "CALL/", "PUT(", "CALL("].iter().any(|p| up.starts_with(p))
        || w.iter().skip(1).any(|x| x == "OPTION" || x == "OPTIONS")
        || up.contains("FLEX EURO")
}

/// An option's underlying: the ticker it prints, if any ("PUT (GOOGL) ...",
/// "CALL/AAPL ...", "BRKB Option"), and the underlying's name, if any, up to the expiry
/// ("PUT (PLTR) PALANTIR SEP 18 26 $130" names PALANTIR; "CALL BERKSHIRE CL B" names
/// BERKSHIRE CL B).
pub fn option_parts(asset: &str) -> (Option<String>, String) {
    let up = asset.trim().to_uppercase();
    let mut rest: &str = &up;
    let mut token: Option<String> = None;
    for p in ["PUT", "CALL"] {
        if let Some(r) = up.strip_prefix(p).filter(|r| r.starts_with([' ', '/', '('])) {
            let r = r.trim_start();
            if let Some((t, after)) = r.strip_prefix('(').and_then(|i| i.split_once(')')) {
                token = Some(t.trim().to_string());
                rest = after;
            } else if let Some(after) = r.strip_prefix('/') {
                token = after.split_whitespace().next().map(String::from);
                rest = "";
            } else {
                rest = r;
            }
            break;
        }
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    let words: &[&str] = match words.iter().position(|w| *w == "OPTION" || *w == "OPTIONS") {
        // "SPY Option", "BRKB Option": the one word before OPTION is a ticker.
        Some(1) if token.is_none() => {
            token = Some(words[0].to_string());
            &[]
        }
        Some(i) => &words[..i],
        None => &words,
    };
    let mut name: Vec<&str> = Vec::new();
    for w in words {
        if MONTHS.contains(w) || w.starts_with('$') || *w == "EXP" || *w == "FLEX" || *w == "@" {
            break;
        }
        name.push(w);
    }
    (token.filter(|t| ticker_shaped(t)), name.join(" "))
}

/// A ticker printed in a non-option name as a ticker: in parentheses at its end
/// ("Untted Health Group Inc Com (UNH)") or after a closing " - " ("Global X Funds
/// Defense - SHLD"). A bare word is not taken here: "Apollo Debt Solutions BDC Class S"
/// and "Berks Cnty PA GO UTX" end in words that are tickers of other companies
/// ([`Evidence::ticker_word`] takes a bare word only with the name's support).
pub fn ticker_in_name(asset: &str) -> Option<String> {
    let a = asset.trim();
    if let Some(open) = a.rfind('(') {
        if a.ends_with(')') {
            let t = a[open + 1..a.len() - 1].trim();
            if ticker_shaped(t) {
                return Some(t.to_string());
            }
        }
    }
    if let Some((_, t)) = a.rsplit_once(" - ") {
        let t = t.trim();
        if ticker_shaped(t) {
            return Some(t.to_string());
        }
    }
    None
}

/// Words too common in security names to say two names are one company's.
fn generic(w: &str) -> bool {
    w.chars().count() < 4
        || [MARKERS, BOND_WORDS, FUND_WORDS, GOVT_WORDS, CORP_WORDS].iter().any(|set| set.contains(&w))
        || ["TRUST", "SERIES", "SELECT", "SECTOR", "USD", "EUR"].contains(&w)
}

/// Levenshtein distance by characters.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The shortest stem the cut-off test reads: a shorter start is any number of names.
pub const TRUNCATED_MIN: usize = 12;
/// A stem this long may be cut at a word's end: the statements that cut names cut them
/// at 30 columns (every cut name in the 2025-26 lines is 29 or 30 long); a shorter
/// name ending on a whole word is taken as complete.
pub const TRUNCATED_FIELD: usize = 28;

/// The names the dataset carries with tickers, indexed for resolving a tickerless line.
pub struct Evidence {
    /// The canonical issuer of each ticker as filed.
    pub canon: HashMap<String, String>,
    /// The same by the ticker's bare letters, for a ticker read out of a name; a bare
    /// spelling two issuers share is left out.
    by_bare: HashMap<String, String>,
    /// The issuers each name key is carried under.
    pub by_key: HashMap<String, Seen>,
    /// Each carried stem and its issuers, in order, for the cut-off test.
    stems: BTreeMap<String, Seen>,
    /// The keys each filer carried with a ticker.
    held: HashMap<String, BTreeSet<String>>,
    /// Each issuer's common ticker.
    pub common: HashMap<String, String>,
}

impl Evidence {
    /// `recent_canon` is the issuer each ticker of the trade set already folds to (kept,
    /// so a ticker-carrying line's issuer does not change); a ticker seen only in other
    /// years folds by the same rule over its own lines. `recent` counts the trade set's
    /// lines per ticker: an issuer's common ticker is its most-filed one there (GOOGL
    /// for ALPHABET, META not FB), else over all years.
    pub fn build(carried: &[Carried], recent_canon: &HashMap<String, String>, recent: &HashMap<String, usize>) -> Evidence {
        let mut folds: HashMap<&str, HashMap<String, usize>> = HashMap::new();
        let mut all: HashMap<&str, usize> = HashMap::new();
        for c in carried {
            *all.entry(c.ticker.as_str()).or_default() += 1;
            let i = issuer_of(&c.asset);
            if !i.is_empty() {
                *folds.entry(c.ticker.as_str()).or_default().entry(i).or_default() += 1;
            }
        }
        let mut canon: HashMap<String, String> = folds
            .iter()
            .map(|(t, names)| (t.to_string(), names.iter().max_by_key(|(n, c)| (**c, std::cmp::Reverse((*n).clone()))).unwrap().0.clone()))
            .collect();
        for (t, i) in recent_canon {
            canon.insert(t.clone(), i.clone());
        }
        let mut by_bare: HashMap<String, String> = HashMap::new();
        let mut clash: HashSet<String> = HashSet::new();
        for (t, i) in &canon {
            let b = bare(t);
            if let Some(prev) = by_bare.insert(b.clone(), i.clone()) {
                if &prev != i {
                    clash.insert(b);
                }
            }
        }
        for b in clash {
            by_bare.remove(&b);
        }
        let mut common: HashMap<String, String> = HashMap::new();
        let mut best: HashMap<&str, (usize, usize, std::cmp::Reverse<&str>)> = HashMap::new();
        for (t, i) in &canon {
            let score = (recent.get(t).copied().unwrap_or(0), all.get(t.as_str()).copied().unwrap_or(0), std::cmp::Reverse(t.as_str()));
            if best.get(i.as_str()).is_none_or(|b| score > *b) {
                best.insert(i.as_str(), score);
                common.insert(i.clone(), t.clone());
            }
        }
        let mut by_key: HashMap<String, Seen> = HashMap::new();
        let mut stems: BTreeMap<String, Seen> = BTreeMap::new();
        let mut held: HashMap<String, BTreeSet<String>> = HashMap::new();
        for c in carried {
            let Some(i) = canon.get(&c.ticker) else { continue };
            if is_option(&c.asset) {
                continue;
            }
            let n = Name::of(&c.asset);
            if n.key.is_empty() {
                continue;
            }
            by_key.entry(n.key.clone()).or_default().add(i, c.recent);
            stems.entry(n.stem.clone()).or_default().add(i, c.recent);
            held.entry(c.holder.clone()).or_default().insert(n.key);
        }
        Evidence { canon, by_bare, by_key, stems, held, common }
    }

    fn found(&self, issuer: &str, how: How) -> Resolved {
        Resolved { issuer: issuer.to_string(), ticker: self.common.get(issuer).cloned().unwrap_or_default(), how }
    }

    fn own(name: &str, how: How) -> Resolved {
        if name.is_empty() {
            return Resolved { issuer: String::new(), ticker: String::new(), how: How::None };
        }
        Resolved { issuer: name.to_string(), ticker: String::new(), how }
    }

    /// The issuer of one trade line. `holder` is the filer as the dataset names them;
    /// `scanned` says the line was read by OCR (only those are near-matched).
    pub fn resolve(&self, asset: &str, ticker: &str, holder: &str, scanned: bool) -> Resolved {
        if let Some(i) = self.canon.get(ticker) {
            return self.found(i, How::Ticker);
        }
        if is_option(asset) {
            let (token, name) = option_parts(asset);
            if let Some(i) = token.as_deref().and_then(|t| self.by_bare.get(&bare(t))) {
                return self.found(i, How::OptionUnderlying);
            }
            let n = Name::of(&name);
            return match self.by_name(&n, holder, scanned) {
                Some(r) => r,
                None if !n.key.is_empty() => Self::own(&n.key, How::OwnName),
                None => Self::own(&token.unwrap_or_default(), How::OwnName),
            };
        }
        if let Some(i) = ticker_in_name(asset).and_then(|t| self.by_bare.get(&bare(&t))) {
            return self.found(i, How::TickerInName);
        }
        if let Some(i) = self.ticker_word(asset) {
            return self.found(&i, How::TickerInName);
        }
        let n = Name::of(asset);
        self.by_name(&n, holder, scanned).unwrap_or_else(|| Self::own(&n.key, How::OwnName))
    }

    /// A bare word of the name that is a carried ticker, taken as the line's ticker when
    /// the name supports it: the whole name is the ticker ("NVDA", "QQQ ETF"), or its
    /// first or last word is the ticker and another word of four letters or more, not a
    /// generic one, is in that ticker's issuer's name ("Vaneck ETF Tr Gold Miners GDX":
    /// GDX is VANECK VECTORS GOLD MINERS ETF; "Urban SKY" is not CHAMPION HOMES).
    pub fn ticker_word(&self, asset: &str) -> Option<String> {
        let raw: Vec<&str> = asset.split_whitespace().collect();
        let w = words_of(asset);
        // A word of the name's own vocabulary (INC, CL, ETF, GO, USD) is never read as a ticker.
        let vocabulary = |t: &str| [MARKERS, BOND_WORDS, FUND_WORDS, GOVT_WORDS, CORP_WORDS].iter().any(|set| set.contains(&t)) || ["USD", "EUR"].contains(&t);
        let known = |t: &str| (ticker_shaped(t) && !vocabulary(t)).then(|| self.by_bare.get(&bare(t))).flatten();
        match raw.as_slice() {
            [t] | [t, "ETF"] => return known(t).cloned(),
            _ => {}
        }
        for t in [raw.last()?, raw.first()?] {
            let Some(i) = known(t) else { continue };
            let theirs: HashSet<String> = words_of(i).into_iter().collect();
            if w.iter().any(|x| x != t && !generic(x) && theirs.contains(x)) {
                return Some(i.clone());
            }
        }
        None
    }

    /// The name rules in order: exact key, cut-off name, OCR near match. `None` when no
    /// rule finds the name; an ambiguous finding stops the search and is said.
    pub fn by_name(&self, n: &Name, holder: &str, scanned: bool) -> Option<Resolved> {
        if n.key.is_empty() {
            return None;
        }
        let one = |set: &BTreeSet<String>, how: How| -> Resolved {
            if set.len() == 1 {
                self.found(set.iter().next().unwrap(), how)
            } else {
                Self::own(&n.key, How::Ambiguous)
            }
        };
        if let Some(seen) = self.by_key.get(&n.key) {
            return Some(one(seen.issuers(), How::Name));
        }
        let cut = self.truncated(n);
        if !cut.is_empty() {
            return Some(one(&cut, How::TruncatedName));
        }
        if scanned {
            if let Some(found) = self.near(n, holder) {
                return Some(match found {
                    Ok(i) => self.found(&i, How::OcrNearMatch),
                    Err(()) => Self::own(&n.key, How::Ambiguous),
                });
            }
        }
        None
    }

    /// The issuers a cut-off name may be: the stem is the start of a longer carried stem,
    /// cut inside a word ("...HOLDING P" of "...HOLDING PLC") or, at the field's width,
    /// at a word's end; or, at the field's width, the name without its last (cut) word
    /// has a carried key ("TRANE TECHNOLOGIES PUBLIC LMI").
    pub fn truncated(&self, n: &Name) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let s = n.stem.as_str();
        if s.len() < TRUNCATED_MIN {
            return out;
        }
        for (e, issuers) in self.stems.range::<str, _>((std::ops::Bound::Excluded(s), std::ops::Bound::Unbounded)) {
            if !e.starts_with(s) {
                break;
            }
            if e.as_bytes()[s.len()] != b' ' || s.len() >= TRUNCATED_FIELD {
                out.extend(issuers.issuers().iter().cloned());
            }
        }
        if s.len() >= TRUNCATED_FIELD && n.words.len() >= 3 {
            if let Some(seen) = self.by_key.get(&key_of(&n.words[..n.words.len() - 1])) {
                out.extend(seen.issuers().iter().cloned());
            }
        }
        out
    }

    /// A scanned name's OCR near match: `Ok(issuer)` when exactly one issuer is near and
    /// no other is within one more edit; `Err` when two are; `None` when none is.
    ///
    /// The thresholds, on the key's letters L (spaces not counted):
    /// - L >= 20: two edits; L >= 10: one edit; against every carried key. One misread
    ///   letter in ten is the OCR damage seen in these forms (AMETEX, FEDCX, LUNDEN);
    ///   the margin (no second issuer within one more edit) keeps two real companies
    ///   whose names differ by a letter from being taken for each other.
    /// - 5 <= L < 10: one edit, only against keys the same filer carried with a ticker
    ///   (their own holdings, any year), and no other issuer in the whole dataset within
    ///   one edit. A short name has many near neighbours among all companies; among one
    ///   filer's holdings the one that differs by a letter is the one misread. No margin
    ///   of a second edit here: at six letters it would refuse AMETEX (one edit from
    ///   AMETEK, which the same filer carries) for AMEREN, two edits off, which one
    ///   misread letter cannot reach.
    /// - L < 5: never.
    ///
    /// Measured on the 2026-12-10 dataset (`cargo run --example resolve -- ../source
    /// 2025-01-03 X --pairs`): of the carried keys, 16 of 1,160 with L >= 20 have another
    /// issuer within two edits, 13 of 1,784 with 10 <= L < 20 within one, and 22 of 1,025
    /// with 5 <= L < 10 within one; a name near such a pair is refused, not guessed.
    pub fn near(&self, n: &Name, holder: &str) -> Option<Result<String, ()>> {
        let k = n.key.as_str();
        let l = k.chars().filter(|c| *c != ' ').count();
        let within = |keys: &mut dyn Iterator<Item = &String>, d: usize| -> BTreeSet<String> {
            let mut out = BTreeSet::new();
            for e in keys {
                if e.len().abs_diff(k.len()) <= d && distance(k, e) <= d {
                    out.extend(self.by_key[e].issuers().iter().cloned());
                }
            }
            out
        };
        if l >= 10 {
            let d = if l >= 20 { 2 } else { 1 };
            let close = within(&mut self.by_key.keys(), d);
            if close.is_empty() {
                return None;
            }
            let margin = within(&mut self.by_key.keys(), d + 1);
            return Some(if close.len() == 1 && margin.len() == 1 { Ok(close.into_iter().next().unwrap()) } else { Err(()) });
        }
        if l >= 5 {
            let own = self.held.get(holder)?;
            let close = within(&mut own.iter(), 1);
            if close.is_empty() {
                return None;
            }
            let anywhere = within(&mut self.by_key.keys(), 1);
            return Some(if close.len() == 1 && anywhere == close { Ok(close.into_iter().next().unwrap()) } else { Err(()) });
        }
        None
    }
}

/// The kind of security a line is, and how that was read: `asset type` (the form's own
/// code), `name` (a word in the name: PUT/CALL/OPTION, ETF/FUND, TREASURY/GO/REV, NOTE/BOND
/// or a coupon or maturity date, CMN/INC/CORP), `ticker` (no word says, but the line or
/// its issuer carries an exchange ticker: taken as stock), `none` (nothing says).
/// A blank code and OT ("other", which "SPY Option" is filed as) are read from the name.
pub fn security_of(asset_type: &str, asset: &str, has_ticker: bool) -> (&'static str, &'static str) {
    let coded = match asset_type {
        "ST" | "PS" | "RS" | "SA" => Some("stock"),
        "OP" => Some("option"),
        "CS" | "AB" | "ET" => Some("bond or note"),
        "GS" => Some("government security"),
        "EF" | "MF" | "HE" | "HN" => Some("fund"),
        "" | "OT" => None,
        _ => Some("other"),
    };
    if let Some(c) = coded {
        return (c, "asset type");
    }
    let w = words_of(asset);
    let has = |set: &[&str]| w.iter().any(|x| set.contains(&x.as_str()));
    let up = asset.to_uppercase();
    let by_name = if is_option(asset) {
        Some("option")
    } else if has(FUND_WORDS) {
        Some("fund")
    } else if has(GOVT_WORDS) || up.contains("T-BILL") {
        Some("government security")
    } else if has(BOND_WORDS) || asset.split_whitespace().skip(1).any(|r| r.contains('%') || coupon_like(r) && r.contains(['/', '-'])) {
        Some("bond or note")
    } else if has(MARKERS) || w.iter().skip(1).any(|x| CORP_WORDS.contains(&x.as_str()) && !["LP", "LLC", "THE", "&", "NEW", "DEL"].contains(&x.as_str())) {
        Some("stock")
    } else {
        None
    };
    match (by_name, has_ticker, asset_type) {
        (Some(s), _, _) => (s, "name"),
        (None, true, _) => ("stock", "ticker"),
        (None, false, "OT") => ("other", "asset type"),
        (None, false, _) => ("other", "none"),
    }
}

/// What makes two lines one trade: the same member, the same security (the ticker when
/// the line carries one, else the asset name upper-cased with its spacing collapsed),
/// the same transaction as the dataset writes it (purchase, sale, exchange; the
/// partial flag is not compared), the same trade date, the same owner (blank and self
/// are the member) and the same amount band (low and high as the dataset gives them).
/// Two such lines on one form are two trades (one stock bought twice on a day); on two
/// forms they are one trade filed twice, or two the forms cannot tell apart.
pub fn line_identity(m: &Map<String, Value>) -> String {
    let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let security = if s("ticker").is_empty() { s("asset").to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ") } else { s("ticker") };
    let owner = match s("owner").as_str() { "" | "self" => "member".to_string(), o => o.to_string() };
    [s("member_id"), security, s("transaction"), s("transaction_date"), owner, s("amount_low"), s("amount_high")].join("\u{1f}")
}

/// Over the trade set's lines (forms of other years are not seen), for each (form, line
/// identity): `restates`, the earlier forms holding an identical
/// line when this form is an amendment (filed before it, or the same day and not
/// themselves amendments); `also_filed_in`, every other form holding one. Comma lists,
/// blank when none. No line is dropped.
pub fn duplicates<'a>(lines: impl Iterator<Item = &'a Map<String, Value>>) -> HashMap<(String, String), (String, String)> {
    let s = |m: &Map<String, Value>, k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut groups: HashMap<String, BTreeMap<String, (String, bool)>> = HashMap::new();
    for m in lines {
        groups.entry(line_identity(m)).or_default().insert(s(m, "doc_id"), (s(m, "filing_date"), s(m, "filing_status") == "amended"));
    }
    let mut out = HashMap::new();
    for (id, docs) in groups {
        if docs.len() < 2 {
            continue;
        }
        for (doc, (filed, amended)) in &docs {
            let others: Vec<&str> = docs.keys().filter(|d| *d != doc).map(|d| d.as_str()).collect();
            let earlier: Vec<&str> = if *amended {
                docs.iter().filter(|(d, (f, a))| *d != doc && (f < filed || (f == filed && !a))).map(|(d, _)| d.as_str()).collect()
            } else {
                Vec::new()
            };
            out.insert((doc.clone(), id.clone()), (earlier.join(","), others.join(",")));
        }
    }
    out
}

/// A Record granule page: its item headings, each with the place in the page's words
/// where it stands.
pub struct Page {
    /// The page's letters and digits, lower-cased, in order.
    words: String,
    /// Each heading and the offset in `words` where it starts.
    headings: Vec<(usize, String)>,
}

impl Page {
    /// Read a govinfo granule page (`content/pkg/.../html/<granule>.htm`): a heading is
    /// a run of centred lines (indented six or more) between blank lines, after the
    /// page's masthead; a `{time}` stamp or a rule of underscores is not one.
    pub fn parse(html: &str) -> Page {
        let text = unescape(&strip_tags(html));
        let lines: Vec<&str> = text.lines().collect();
        let start = lines
            .iter()
            .position(|l| l.contains("From the Congressional Record Online"))
            .map_or(0, |i| i + 1);
        // Centred on the page's 72 columns ("RECOGNIZING MARTIN HOGAN": 24 spaces, 24
        // letters): an indented paragraph of bill text is not.
        let centred = |l: &str| {
            let t = l.trim();
            let indent = l.len() - l.trim_start().len();
            let middle = (72usize.saturating_sub(t.chars().count())) / 2;
            indent >= 1
                && indent.abs_diff(middle) <= 2
                && !t.is_empty()
                && !bill_text(t)
                && !t.starts_with('{')
                && !t.starts_with('[')
                && !t.starts_with("___")
                && t.chars().any(|c| c.is_alphabetic())
        };
        // A `{time}  1645` stamp stands where a blank line would: a heading may follow it.
        let blank = |i: usize| {
            lines.get(i).is_none_or(|l| l.trim().is_empty() || l.trim().starts_with("{time}"))
        };
        let mut words = String::new();
        let mut headings = Vec::new();
        let mut i = start;
        // The page's first line after its masthead opens its heading, however wide:
        // a heading of 70 letters has no indent left to centre it.
        let first = (start..lines.len()).find(|&k| !blank(k));
        while i < lines.len() {
            if Some(i) == first || (blank(i.wrapping_sub(1)) && centred(lines[i])) {
                let mut j = i;
                let mut parts = Vec::new();
                if Some(i) == first {
                    parts.push(lines[j].trim());
                    j += 1;
                }
                while j < lines.len() && centred(lines[j]) {
                    parts.push(lines[j].trim());
                    j += 1;
                }
                if blank(j) {
                    headings.push((words.len(), parts.join(" ").replace("``", "\"").replace("''", "\"")));
                    for p in &parts {
                        words.push_str(&letters(p));
                    }
                    i = j;
                    continue;
                }
            }
            words.push_str(&letters(lines[i]));
            i += 1;
        }
        Page { words, headings }
    }

    /// The heading a turn is printed under: the last heading before the turn's opening
    /// words (or, when those differ, words a little further in). `None` when the words
    /// are not on the page or no heading stands before them.
    pub fn heading_of(&self, turn: &str, procedural: &HashSet<String>) -> Option<String> {
        self.heading_at(self.place_of(turn)?, procedural)
    }

    /// Where a turn's words start in the page's words, `None` when they are not on it.
    pub fn place_of(&self, turn: &str) -> Option<usize> {
        let needle = letters(turn);
        [0usize, 60, 200].iter().find_map(|&from| {
            let piece: String = needle.chars().skip(from).take(60).collect();
            (piece.len() >= 40).then(|| self.words.find(&piece)).flatten()
        })
    }

    /// The page's own heading: its first that is not a procedure.
    pub fn first_heading(&self, procedural: &HashSet<String>) -> Option<String> {
        self.headings.iter().find(|(_, h)| !procedural.contains(&shape(h))).map(|(_, h)| h.clone())
    }

    /// The last heading, not a procedure, standing before `at`.
    pub fn heading_at(&self, at: usize, procedural: &HashSet<String>) -> Option<String> {
        self.headings
            .iter()
            .rev()
            .filter(|(_, h)| !procedural.contains(&shape(h)))
            .find(|(o, _)| *o <= at)
            .map(|(_, h)| h.clone())
    }
}

/// A centred line of a bill's own text, not an item's heading: a section, title or
/// division mark ("SEC. 4. RESCISSION ...", "TITLE II--..."), a line starting in lower
/// case ("state and local organizations") or ending a sentence ("This Act may be cited
/// as ...").
fn bill_text(t: &str) -> bool {
    let up = t.to_uppercase();
    ["SEC. ", "SECTION ", "TITLE ", "SUBTITLE ", "DIVISION ", "CHAPTER ", "PART "].iter().any(|p| up.starts_with(p))
        || t.chars().next().is_some_and(|c| c.is_lowercase())
        || t.ends_with(['.', ',', ';', ':', '?'])
        || t.starts_with('(')
        || up.starts_with("THIS ACT MAY BE CITED")
}

/// A heading's shape: lower-cased, its numbers as N ("NOT VOTING--50" and
/// "Not Voting--12" are one shape).
pub fn shape(h: &str) -> String {
    let mut out = String::new();
    let mut digit = false;
    for c in h.to_lowercase().chars() {
        if c.is_ascii_digit() {
            if !digit {
                out.push('N');
            }
            digit = true;
        } else {
            out.push(c);
            digit = false;
        }
    }
    out
}

/// The headings that recur across pages: a shape on [`PROCEDURAL_PAGES`] or more
/// granules is a procedure of the House ("General Leave", "YEAS--N", "H.R. N",
/// "Amendment No. N Offered by ..."), not the item a turn is under.
pub fn procedural<'a>(pages: impl Iterator<Item = &'a Page>) -> HashSet<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for p in pages {
        let shapes: HashSet<String> = p.headings.iter().map(|(_, h)| shape(h)).collect();
        for sh in shapes {
            *seen.entry(sh).or_default() += 1;
        }
    }
    seen.into_iter().filter(|(_, n)| *n >= PROCEDURAL_PAGES).map(|(s, _)| s).collect()
}

/// How many pages a heading's shape is on before it is a procedure: a judgement set
/// on the 2026-12-09 pages, where item titles were on one or two pages, "General
/// Leave" on 812 and "Point of Order" on fewer than ten.
pub const PROCEDURAL_PAGES: usize = 5;

/// Letters and digits only, lower-cased: page and dataset text compared past their
/// spacing, quote marks and line breaks.
fn letters(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut inside = false;
    for c in html.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'").replace("&nbsp;", " ").replace("&amp;", "&")
}

/// A dollar figure as the form prints it: "1001" is "$1,001"; cents are kept.
fn usd(v: &str) -> String {
    let (whole, cents) = v.split_once('.').map_or((v, None), |(w, c)| (w, Some(c)));
    let digits: Vec<char> = whole.chars().collect();
    let mut out = String::new();
    for (i, ch) in digits.iter().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(*ch);
    }
    match cents {
        Some(c) => format!("${out}.{c}"),
        None => format!("${out}"),
    }
}

/// The govinfo package of a Record granule: CREC-2025-09-17-pt1-PgH4375-5 is in
/// CREC-2025-09-17.
fn package_of(gid: &str) -> String {
    let head = gid.split("-Pg").next().unwrap_or(gid);
    match head.rsplit_once("-pt") {
        Some((p, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => p.to_string(),
        _ => head.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_classes_fold_to_their_issuer() {
        for a in ["Alphabet Inc. - Class A Common Stock (GOOGL)", "ALPHABET INC. CMN CLASS C", "ALPHABET INC-CL C", "ALPHABET INC CAP STK CL A", "ALPHABET INC"] {
            assert_eq!(issuer_of(a), "ALPHABET", "{a}");
        }
        assert_eq!(issuer_of("PUT (GOOGL) ALPHABET INC CAP STK JUL 18 25 $120 (100 SHS)"), "");
    }

    /// A small dataset of ticker-carrying lines, as `Evidence::build` is given them in
    /// main: the trade set's tickers fold by majority, other years' by the same rule.
    fn evidence(lines: &[(&str, &str, &str, bool)]) -> Evidence {
        let carried: Vec<Carried> = lines
            .iter()
            .map(|(t, a, h, r)| Carried { ticker: t.to_string(), asset: a.to_string(), holder: h.to_string(), recent: *r })
            .collect();
        let mut folds: HashMap<String, HashMap<String, usize>> = HashMap::new();
        let mut recent: HashMap<String, usize> = HashMap::new();
        for c in carried.iter().filter(|c| c.recent) {
            *recent.entry(c.ticker.clone()).or_default() += 1;
            *folds.entry(c.ticker.clone()).or_default().entry(issuer_of(&c.asset)).or_default() += 1;
        }
        let canon = folds.iter().map(|(t, n)| (t.clone(), n.iter().max_by_key(|(n, c)| (**c, std::cmp::Reverse((*n).clone()))).unwrap().0.clone())).collect();
        Evidence::build(&carried, &canon, &recent)
    }

    fn sample() -> Evidence {
        const K: &str = "Rohit Khanna";
        evidence(&[
            ("GOOGL", "Alphabet Inc. - Class A Common Stock (GOOGL)", "A", true),
            ("GOOGL", "ALPHABET INC CMN CLASS A", K, true),
            ("GOOG", "ALPHABET INC-CL C", "B", true),
            ("ST", "Sensata Technologies Holding plc Ordinary Shares (ST)", "C", true),
            ("ELAN", "Elanco Animal Health Incorporated Common Stock (ELAN)", "C", true),
            ("MDT", "Medtronic plc. Ordinary Shares (MDT)", "C", true),
            ("AME", "AMETEK INC (NEW) CMN", K, true),
            ("AEE", "AMEREN CORPORATION CMN", K, true),
            ("FDX", "FEDEX CORPORATION CMN", K, true),
            ("EQR", "Equity Residential Common Stock (EQR)", "D", true),
            ("CCL", "Carnival Corporation (CCL)", "E", true),
            ("CUK", "Carnival Plc AdS AdS (CuK)", "E", true),
            ("GD", "General Dynamics Corporation Common Stock (GD)", "F", true),
            ("GDYN", "General Dynamo Systems Inc (GDYN)", "F", true),
            ("ALLY", "ALLY FINL INC", "G", true),
            ("ALLY", "ALLY FINL, INC", "G", true),
            ("ALLY", "Ally Financial Inc. Common Stock (ALLY)", "G", true),
            ("ALYF", "Ally Financial Inc. (ALYF)", "G", false),
            ("SPY", "SPDR S&P 500 ETF Trust (SPY)", "H", true),
            ("BRK-B", "Berkshire Hathaway Inc. New Common Stock (BRK.B)", "H", true),
        ])
    }

    fn r(issuer: &str, ticker: &str, how: How) -> Resolved {
        Resolved { issuer: issuer.into(), ticker: ticker.into(), how }
    }

    #[test]
    fn a_ticker_line_keeps_its_issuer_and_gets_the_common_ticker() {
        let ev = sample();
        assert_eq!(ev.resolve("ALPHABET INC-CL C", "GOOG", "B", false), r("ALPHABET", "GOOGL", How::Ticker));
    }

    #[test]
    fn options_resolve_by_their_underlying() {
        let ev = sample();
        assert_eq!(option_parts("PUT (GOOGL) ALPHABET INC CAP STK JUL 18 25 $120 (100 SHS)"), (Some("GOOGL".into()), "ALPHABET INC CAP STK".into()));
        assert_eq!(option_parts("CALL/AAPL FLEX EURO PM 260 EXP"), (Some("AAPL".into()), String::new()));
        assert_eq!(option_parts("BRKB Option"), (Some("BRKB".into()), String::new()));
        assert_eq!(option_parts("CALL BERKSHIRE CL B"), (None, "BERKSHIRE CL B".into()));
        assert!(!is_option("Option Care Health, Inc. - Common Stock (OPCH)"));
        assert_eq!(ev.resolve("PUT (GOOGL) ALPHABET INC CAP STK JUL 18 25 $120 (100 SHS)", "", "X", true), r("ALPHABET", "GOOGL", How::OptionUnderlying));
        assert_eq!(ev.resolve("CALL/GOOG FLEX EURO PM 275 EXP 12/05/2025", "", "X", true), r("ALPHABET", "GOOGL", How::OptionUnderlying));
        // BRKB is BRK-B by its letters.
        assert_eq!(ev.resolve("BRKB Option", "", "X", false), r("BERKSHIRE HATHAWAY", "BRK-B", How::OptionUnderlying));
        // An underlying no line carries: the option's own underlying, said as own name.
        assert_eq!(ev.resolve("PUT/XSP @ 649 EXP 02/27/2026", "", "X", true), r("XSP", "", How::OwnName));
    }

    #[test]
    fn notes_and_bonds_resolve_by_their_issuers_name() {
        let ev = sample();
        assert_eq!(Name::of("ALPHABET INC NOTE 4 70000 MAT 11 15 2035").key, "ALPHABET");
        assert_eq!(Name::of("Alphabet Inc Note 4.70000% MAT 11/15/2035").key, "ALPHABET");
        assert_eq!(ev.resolve("ALPHABET INC NOTE CALL MAKE WHOLE 4.70000% 11/15/2035", "", "X", false), r("ALPHABET", "GOOGL", How::Name));
        // A municipal bond no line carries is its own name, the bond terms cut off.
        assert_eq!(ev.resolve("TAMPA FLA HOSP REV BDS H", "", "X", true), r("TAMPA FLA HOSP REV", "", How::OwnName));
    }

    #[test]
    fn spellings_of_one_name_share_a_key() {
        assert_eq!(Name::of("BLACKROCK FUNDING, INC. CMN").key, Name::of("BLACKROCK FUNDING INC CMN").key);
        assert_eq!(Name::of("U.S. TREASURY BILL").key, "US TREASURY");
        assert_eq!(Name::of("U S TREASURY NOTE").key, "US TREASURY");
        assert_eq!(Name::of("CASEY S GENERAL STORES INC CMN").key, Name::of("Casey's General Stores, Inc. (CASY)").key);
    }

    #[test]
    fn a_cut_off_name_resolves_when_one_issuer_starts_with_it() {
        let ev = sample();
        assert_eq!(ev.resolve("SENSATA TECHNOLOGIES HOLDING P CMN", "", "X", true), r("SENSATA TECHNOLOGIES HOLDING", "ST", How::TruncatedName));
        assert_eq!(ev.resolve("ELANCO ANIMAL HEALTH INCORPORA CMN", "", "X", true), r("ELANCO ANIMAL HEALTH INCORPORATED", "ELAN", How::TruncatedName));
        assert_eq!(ev.resolve("MEDTRONIC PUBLIC LIMITED COMPA CMN", "", "X", true), r("MEDTRONIC", "MDT", How::TruncatedName));
    }

    #[test]
    fn an_ambiguous_name_is_refused_and_said() {
        let ev = sample();
        // Cut inside a word that two issuers' names continue.
        assert_eq!(ev.truncated(&Name::of("GENERAL DYNAM")).len(), 2);
        assert_eq!(ev.resolve("GENERAL DYNAM", "", "X", false), r("GENERAL DYNAM", "", How::Ambiguous));
        // One key carried under two issuers (Carnival Corp and Carnival plc).
        assert_eq!(ev.resolve("CARNIVAL CORPORATION COMN", "", "X", true), r("CARNIVAL", "", How::Ambiguous));
        // A whole word is not a cut: BERKSHIRE alone is no one's.
        assert_eq!(ev.resolve("CALL BERKSHIRE CL B", "", "X", false), r("BERKSHIRE", "", How::OwnName));
    }

    #[test]
    fn the_trade_sets_ticker_outranks_another_years() {
        let ev = sample();
        // ALYF (2021, a mis-keyed ticker) carries the same key as ALLY.
        assert_eq!(ev.resolve("ALLY FINANCIAL INC. HYBRID PERPETUAL USD", "", "X", true), r("ALLY FINL", "ALLY", How::Name));
    }

    #[test]
    fn ocr_damage_is_near_matched_only_when_unique() {
        let ev = sample();
        // Long name: one edit, against every carried key.
        assert_eq!(ev.resolve("EQUITY RESIDENTAL CMN", "", "X", true), r("EQUITY RESIDENTIAL", "EQR", How::OcrNearMatch));
        // Not read by OCR: no near match.
        assert_eq!(ev.resolve("EQUITY RESIDENTAL CMN", "", "X", false), r("EQUITY RESIDENTAL", "", How::OwnName));
        // Short names: one edit from a holding of the same filer, and from no other issuer.
        // AMEREN, also held, is two edits from AMETEX.
        assert_eq!(ev.resolve("AMETEX INC (NEW) CMN", "", "Rohit Khanna", true), r("AMETEK", "AME", How::OcrNearMatch));
        assert_eq!(ev.resolve("FEDCX CORPORATION CMN", "", "Rohit Khanna", true), r("FEDEX", "FDX", How::OcrNearMatch));
        // Another filer, who never held AMETEK: not resolved.
        assert_eq!(ev.resolve("AMETEX INC (NEW) CMN", "", "X", true), r("AMETEX", "", How::OwnName));
        // A short name one edit from two of the filer's holdings is refused.
        let two = evidence(&[("AME", "AMETEK INC", "K", true), ("AMEX", "AMETEZ INC", "K", true)]);
        assert_eq!(two.resolve("AMETEX INC", "", "K", true), r("AMETEX", "", How::Ambiguous));
    }

    #[test]
    fn a_ticker_in_the_name_needs_the_names_support() {
        let ev = evidence(&[
            ("GDX", "VanEck Vectors Gold Miners ETF (GDX)", "A", true),
            ("S", "Sprint Corporation (S)", "A", true),
            ("SHLD", "Global X Defense Tech ETF (SHLD)", "A", true),
        ]);
        assert_eq!(ev.resolve("Vaneck ETF Tr Gold Miners GDX", "", "X", false), r("VANECK VECTORS GOLD MINERS ETF", "GDX", How::TickerInName));
        assert_eq!(ev.resolve("Global X Funds Defense - SHLD", "", "X", false), r("GLOBAL X DEFENSE TECH ETF", "SHLD", How::TickerInName));
        assert_eq!(ev.resolve("Apollo Debt Solutions BDC Class S", "", "X", false).how, How::OwnName);
    }

    #[test]
    fn a_security_kind_comes_from_the_code_then_the_name() {
        assert_eq!(security_of("ST", "Apple Inc. (AAPL)", true), ("stock", "asset type"));
        assert_eq!(security_of("", "PUT (GOOGL) ALPHABET INC CAP STK JUL 18 25 $120 (100 SHS)", false), ("option", "name"));
        assert_eq!(security_of("OT", "SPY Option", false), ("option", "name"));
        assert_eq!(security_of("", "Alphabet Inc Note 4.70000% MAT 11/15/2035", false), ("bond or note", "name"));
        assert_eq!(security_of("", "U.S. TREASURY BILL", false), ("government security", "name"));
        assert_eq!(security_of("", "VANGUARD MUNI BD TAX-EXEMPT ETF", false), ("fund", "name"));
        assert_eq!(security_of("", "AMETEX INC (NEW) CMN", false), ("stock", "name"));
        assert_eq!(security_of("", "NVIDIA", true), ("stock", "ticker"));
        assert_eq!(security_of("", "Mays Allocate 2025 LP", false), ("other", "none"));
    }

    #[test]
    fn a_line_filed_twice_is_flagged_never_dropped() {
        let line = |doc: &str, filed: &str, status: &str, amount: &str| -> Map<String, Value> {
            json!({"member_id": "K1", "ticker": "AAPL", "asset": "Apple", "transaction": "sale", "transaction_date": "2025-03-01",
                   "owner": "spouse", "amount_low": amount, "amount_high": "15000", "doc_id": doc, "filing_date": filed, "filing_status": status})
                .as_object().unwrap().clone()
        };
        let lines = [line("1", "2025-03-10", "new", "1001"), line("2", "2025-04-01", "amended", "1001"), line("3", "2025-04-01", "new", "15001")];
        let d = duplicates(lines.iter());
        assert_eq!(d[&("2".to_string(), line_identity(&lines[1]))], ("1".to_string(), "1".to_string()));
        assert_eq!(d[&("1".to_string(), line_identity(&lines[0]))], (String::new(), "2".to_string()));
        // Another amount band is another trade.
        assert!(!d.contains_key(&("3".to_string(), line_identity(&lines[2]))));
    }

    #[test]
    fn a_turn_takes_the_heading_it_is_printed_under() {
        let html = std::fs::read_to_string("../source/crec-html/CREC-2026-03-04-pt1-PgH2414.htm")
            .expect("the Hogan page fetched for this test");
        let page = Page::parse(&html);
        let none = HashSet::new();
        assert_eq!(
            page.heading_of("Mr. Speaker, I rise today to honor Dr. Linda Davis, the beloved special education teacher", &none),
            Some("Honoring Linda Davis".to_string())
        );
        assert_eq!(
            page.heading_of("Mr. Speaker, I rise today to recognize Martin Hogan for being named the grand marshal", &none),
            Some("RECOGNIZING MARTIN HOGAN".to_string())
        );
        assert_eq!(page.heading_of("Words that are on no page of the Record at all, anywhere, ever.", &none), None);
        // A recurring heading is passed over for the item heading before it.
        let skip: HashSet<String> = [shape("Honoring Linda Davis")].into();
        assert_eq!(
            page.heading_of("Mr. Speaker, I rise today to honor Dr. Linda Davis, the beloved special education teacher", &skip),
            Some("RECOGNIZING MARTIN HOGAN".to_string())
        );
    }

    #[test]
    fn a_band_prints_as_on_the_form() {
        assert_eq!(usd("1001"), "$1,001");
        assert_eq!(usd("1000000"), "$1,000,000");
        assert_eq!(usd("94.91"), "$94.91");
        assert_eq!(usd("250"), "$250");
    }

    #[test]
    fn a_granule_is_in_its_days_package() {
        assert_eq!(package_of("CREC-2025-09-17-pt1-PgH4375-5"), "CREC-2025-09-17");
        assert_eq!(package_of("CREC-2025-09-17-PgH4375-5"), "CREC-2025-09-17");
    }
}
