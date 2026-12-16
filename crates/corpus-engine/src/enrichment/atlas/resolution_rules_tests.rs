// SPDX-License-Identifier: AGPL-3.0-or-later
//! The rule reader over council minutes: each meeting's minutes record how
//! the members voted in a fixed form ("Ayes: Ann, Bob and Cy. Nays: Dee.").

use serde_json::{json, Value};

use super::*;
use crate::enrichment::pipeline::document_read::{
    CLAIM_FIELDS_ATTRIBUTE, SUBJECT_FIELDS_ATTRIBUTE,
};
use crate::index::EnrichmentChunkRow;
use crate::recipe_ontology::OntologyBlock;

const DECLARATION: &str = r#"
[[types]]
name = "meeting"
kind = "entity"
attributes = [{ name = "meeting_id", type = "text" }]
identity = ["meeting_id"]
source = { metadata = ["meeting"], attributes = { meeting_id = "value" } }

[[types]]
name = "member"
kind = "entity"
attributes = [{ name = "address", type = "text" }, { name = "name", type = "text" }]
identity = ["address"]
source = { metadata = ["attendees"], attributes = { address = "address", name = "display_name" } }

[[types]]
name = "ballot"
kind = "claim"
force = "assertive"
subject = "meeting"
attributes = [
  { name = "member", type = "ref", of = "member" },
  { name = "cast", type = "text", values = ["aye", "nay"] },
]
rules = [
  { id = "ayes", pattern = 'Ayes:\s*(?P<ayes>[^.]+)\.', each = { group = "ayes", field = "member", item = '(?:Cllr\s+)?(?P<value>[A-Z][a-z]+)' }, fields = { cast = "aye" }, documents = { kind = ["minutes"] } },
  { id = "nays", pattern = 'Nays:\s*(?P<member>[A-Z][a-z]+)\.', fields = { cast = "nay" }, content = "{member} voted {cast}" },
]
"#;

fn policies(declaration: &str) -> Result<OntologyPolicies, String> {
    OntologyBlock {
        version: 1,
        body: toml::from_str(declaration).map_err(|e| e.to_string())?,
    }
    .policies()
    .map_err(|e| e.to_string())
}

fn minutes(i: u64, meeting: &str, kind: &str, text: &str) -> EnrichmentChunkRow {
    EnrichmentChunkRow {
        id: i,
        content: text.into(),
        title: None,
        url: None,
        metadata_raw: Some(
            json!({
                "meeting": meeting, "kind": kind,
                "attendees": "Ann <ann@council.org>, Bob <bob@council.org>, Cy <cy@council.org>, Dee <dee@council.org>",
            })
            .to_string(),
        ),
        source_doc_id: Some(format!("m{i}")),
    }
}

fn read(
    p: &OntologyPolicies,
    rows: &[EnrichmentChunkRow],
) -> (BTreeMap<String, Vec<ClaimSketch>>, RulesReport) {
    let ids: Vec<u64> = rows.iter().map(|r| r.id).collect();
    let docs = SectionDocuments::from_chunk_rows([("s1", &ids[..])], rows);
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, p, "c").unwrap();
    rule_sketches(p, Some(&docs), &projection.participants, &projection.atoms).unwrap()
}

fn field(s: &ClaimSketch, name: &str) -> Value {
    s.attributes[CLAIM_FIELDS_ATTRIBUTE][name]["value"].clone()
}

/// Each match is a claim quoting it, about the meeting its minutes name; a
/// list is one claim per name; constants and groups fill fields; each field
/// cites the rule; a `documents` filter keeps a rule off a document it does
/// not name; `content` fills from fields.
#[test]
fn a_fixed_form_is_read_as_claims_quoting_it_about_the_document_s_subject() {
    let p = policies(DECLARATION).unwrap();
    let (by_section, report) = read(
        &p,
        &[
            minutes(
                1,
                "2026-01",
                "minutes",
                "Motion to adopt. Ayes: Cllr Ann, Bob, (absent) and Cy. Nays: Dee.",
            ),
            minutes(2, "2026-02", "agenda", "Ayes: Ann. Nays: Bob."),
        ],
    );
    let sketches = &by_section["s1"];
    let ayes: Vec<&ClaimSketch> = sketches
        .iter()
        .filter(|s| s.attributes[RULE_ATTRIBUTE] == json!("ayes"))
        .collect();
    assert_eq!(
        ayes.iter().map(|s| field(s, "member")).collect::<Vec<_>>(),
        [json!("Ann"), json!("Bob"), json!("Cy")]
    );
    assert!(ayes.iter().all(|s| field(s, "cast") == json!("aye")));
    assert_eq!(
        ayes[0].anchor, "Ayes: Cllr Ann, Bob, (absent) and Cy.",
        "the match is the evidence"
    );
    assert_eq!(
        ayes[0].attributes[CLAIM_FIELDS_ATTRIBUTE]["member"]["by"]["source"],
        json!("rule:ayes")
    );
    assert_eq!(
        ayes[0].attributes[SUBJECT_FIELDS_ATTRIBUTE]["meeting_id"]["value"],
        json!("2026-01"),
        "about the meeting its own minutes name"
    );
    let nays: Vec<&ClaimSketch> = sketches
        .iter()
        .filter(|s| s.attributes[RULE_ATTRIBUTE] == json!("nays"))
        .collect();
    assert_eq!(
        nays.len(),
        2,
        "the nays rule reads the agenda too: it names no `documents`"
    );
    assert_eq!(nays[0].content, "Dee voted nay");
    let r = |id: &str| report.rules.iter().find(|r| r.id == id).unwrap().clone();
    assert_eq!(
        (
            r("ayes").documents,
            r("ayes").matches,
            r("ayes").claims,
            r("ayes").items_skipped
        ),
        (1, 1, 3, 1),
        "a title is not the name, and \"(absent)\" is no member"
    );
    assert_eq!((r("nays").documents, r("nays").claims), (2, 2));
}

/// A document whose fields name no meeting, or two, gets no claim from a
/// rule, and the rule counts it; a value read from the text that the kind
/// does not allow is refused by the shared validation, counted with its
/// reason.
#[test]
fn no_one_subject_or_a_disallowed_value_makes_no_claim_and_is_counted() {
    let read_cast = DECLARATION.replace(
        r#"pattern = 'Nays:\s*(?P<member>[A-Z][a-z]+)\.', fields = { cast = "nay" }"#,
        r#"pattern = '(?P<cast>Abstains):\s*(?P<member>[A-Z][a-z]+)\.'"#,
    );
    assert_ne!(read_cast, DECLARATION);
    let p = policies(&read_cast).unwrap();
    let mut two = minutes(2, "2026-02", "minutes", "Ayes: Ann.");
    two.metadata_raw = Some(
        json!({ "meeting": ["2026-02", "2026-03"], "kind": "minutes",
                "attendees": "Ann <ann@council.org>" })
        .to_string(),
    );
    let (_, report) = read(
        &p,
        &[minutes(1, "2026-01", "minutes", "Abstains: Dee."), two],
    );
    let r = |id: &str| report.rules.iter().find(|r| r.id == id).unwrap().clone();
    assert_eq!(
        (r("ayes").matches, r("ayes").claims, r("ayes").no_subject),
        (1, 0, 1)
    );
    assert_eq!(
        (r("nays").claims, r("nays").refused),
        (0, 1),
        "{:?}",
        r("nays")
    );
    let why = r("nays").first_refusal.unwrap();
    assert!(why.contains("`cast`"), "{why}");
}

/// A declared field a rule does not read (no group, no constant, an optional
/// group that did not match) is given as unknown, with the rule named as the
/// reason, and the claim stands: a court's `role` that the "X dissents." form
/// does not state must not cost the vote (the court recipe's `dissents` rule
/// lost all 23 of its votes when `role` was declared).
#[test]
fn a_field_a_rule_does_not_read_is_unknown_and_the_claim_stands() {
    let with_note = DECLARATION.replace(
        r#"{ name = "cast", type = "text", values = ["aye", "nay"] },"#,
        r#"{ name = "cast", type = "text", values = ["aye", "nay"] },
  { name = "note", type = "text" },"#,
    );
    assert_ne!(with_note, DECLARATION);
    let p = policies(&with_note).unwrap();
    let (by_section, report) = read(
        &p,
        &[minutes(
            1,
            "2026-01",
            "minutes",
            "Ayes: Ann and Bob. Nays: Dee.",
        )],
    );
    let r = |id: &str| report.rules.iter().find(|r| r.id == id).unwrap().clone();
    assert_eq!(
        (
            r("ayes").claims,
            r("ayes").refused,
            r("nays").claims,
            r("nays").refused
        ),
        (2, 0, 1, 0),
        "{:?}",
        report.rules
    );
    for s in &by_section["s1"] {
        let note = &s.attributes[CLAIM_FIELDS_ATTRIBUTE]["note"];
        assert_eq!(note["status"], json!("unknown"), "{note}");
        let rule = s.attributes[RULE_ATTRIBUTE].as_str().unwrap();
        assert!(
            note["reason"]
                .as_str()
                .is_some_and(|why| why.contains(&format!("rule `{rule}`"))),
            "{note}"
        );
    }
}

/// A group filling a quantity field gives the number it spells, an integer
/// kept whole; text that spells no number is refused by the shared
/// validation and counted, never guessed. Failing input, named: the
/// llama-cpp-findings miniature (2026-11-28), where every rule claim with a
/// quantity field ("Default: `1.1`") was refused as an unsupported value.
#[test]
fn a_group_filling_a_quantity_field_gives_its_number() {
    let with_count = DECLARATION.to_string()
        + r#"
[[types]]
name = "tally"
kind = "claim"
force = "assertive"
subject = "meeting"
attributes = [{ name = "count", type = "quantity" }]
rules = [{ id = "tally", pattern = 'Tally:\s*(?P<count>\S+)\.' }]
"#;
    let p = policies(&with_count).unwrap();
    let (by_section, report) = read(
        &p,
        &[
            minutes(1, "2026-01", "minutes", "Tally: 3."),
            minutes(2, "2026-02", "minutes", "Tally: -0.80."),
            minutes(3, "2026-03", "minutes", "Tally: 0.80f."),
        ],
    );
    let tallies: Vec<Value> = by_section["s1"]
        .iter()
        .filter(|s| s.attributes[RULE_ATTRIBUTE] == json!("tally"))
        .map(|s| field(s, "count"))
        .collect();
    assert_eq!(tallies, [json!(3), json!(-0.8)]);
    let r = report.rules.iter().find(|r| r.id == "tally").unwrap();
    assert_eq!((r.matches, r.claims, r.refused), (3, 2, 1), "{r:?}");
    assert!(r.first_refusal.as_deref().unwrap().contains("`count`"));
}

/// A rule that cannot read is refused when the declaration is read, naming
/// the rule: a group that is no field of its kind, a pattern that does not
/// compile, a fixed value the field does not allow.
#[test]
fn a_rule_naming_no_field_or_not_compiling_is_refused_by_name() {
    let bad_group = DECLARATION.replace("(?P<member>", "(?P<voter>");
    let err = compile(&policies(&bad_group).unwrap()).err().unwrap();
    assert!(
        err.contains("rule `nays`") && err.contains("`voter`"),
        "{err}"
    );
    let bad_pattern = DECLARATION.replace(r"Nays:\s*(", r"Nays:\s*((");
    let err = compile(&policies(&bad_pattern).unwrap()).err().unwrap();
    assert!(err.contains("does not compile"), "{err}");
    let bad_value = DECLARATION.replace("cast = \"nay\"", "cast = \"abstain\"");
    let err = compile(&policies(&bad_value).unwrap()).err().unwrap();
    assert!(
        err.contains("rule `nays`") && err.contains("\"abstain\""),
        "{err}"
    );
}

/// A rule's claim is said by its document's declared author, as the document's
/// fields give it, so the voice pass can attribute it; a document with no
/// author value leaves it unvoiced, and a corpus that declares no author
/// voices none.
#[test]
fn a_rule_claim_is_said_by_its_document_s_declared_author() {
    let declared = format!("{DECLARATION}\n[change]\ndocument = {{ author = \"clerk\" }}\n");
    let p = policies(&declared).unwrap();
    let mut signed = minutes(1, "2026-01", "minutes", "Nays: Dee.");
    let mut meta: Value = serde_json::from_str(signed.metadata_raw.as_deref().unwrap()).unwrap();
    meta["clerk"] = json!("Ann <ann@council.org>");
    signed.metadata_raw = Some(meta.to_string());
    let unsigned = minutes(2, "2026-02", "minutes", "Nays: Bob.");
    let (by_section, _) = read(&p, &[signed.clone(), unsigned.clone()]);
    let said: Vec<(Value, Option<String>)> = by_section["s1"]
        .iter()
        .map(|s| (field(s, "member"), s.attributed_to.clone()))
        .collect();
    assert_eq!(
        said,
        [
            (json!("Dee"), Some("Ann <ann@council.org>".into())),
            (json!("Bob"), None),
        ]
    );
    assert_eq!(
        by_section["s1"][0].attributes
            [crate::enrichment::pipeline::document_read::SAID_BY_ATTRIBUTE],
        json!("Ann <ann@council.org>")
    );

    let undeclared = policies(DECLARATION).unwrap();
    let (by_section, _) = read(&undeclared, &[signed, unsigned]);
    assert!(by_section["s1"].iter().all(|s| s.attributed_to.is_none()));
}

/// Two forms of one kind can overlap: "Recorded vote. Nays: Dee." holds the
/// plain "Nays: Dee." form inside the longer one. The longer match is the
/// sentence's reading; the inner match is a fragment of it, counted and not
/// read, so one sentence is not two claims. A plain "Nays: Bob." elsewhere is
/// still read by the plain form.
#[test]
fn a_match_inside_another_rule_s_longer_match_of_its_kind_is_not_read_again() {
    let declared = DECLARATION.replace(
        "  { id = \"nays\",",
        "  { id = \"recorded\", pattern = 'Recorded vote\\. Nays:\\s*(?P<member>[A-Z][a-z]+)\\.', fields = { cast = \"nay\" }, content = \"{member} voted {cast} on a recorded vote\" },\n  { id = \"nays\",",
    );
    assert_ne!(declared, DECLARATION, "the recorded form was added");
    let p = policies(&declared).unwrap();
    let (by_section, report) = read(
        &p,
        &[
            minutes(1, "2026-01", "minutes", "Recorded vote. Nays: Dee."),
            minutes(2, "2026-02", "minutes", "Nays: Bob."),
        ],
    );
    let said: Vec<String> = by_section["s1"].iter().map(|s| s.content.clone()).collect();
    assert_eq!(
        said,
        ["Dee voted nay on a recorded vote", "Bob voted nay"],
        "{said:?}"
    );
    let nays = report.rules.iter().find(|r| r.id == "nays").unwrap();
    assert_eq!(
        (nays.matches, nays.contained, nays.claims),
        (2, 1, 1),
        "{nays:?}"
    );
    assert!(report
        .summary_lines()
        .iter()
        .any(|l| l.contains("1 match(es) inside another rule's longer match")));
}

/// A window whose read failed holds no extraction, and its rule claims stand
/// all the same: in a section of their own, in the documents' order, which
/// no reader judged (spec/ONTOLOGY.md 4.3 T3: the rules read its text). The
/// miss in miniature: court/p5-chain's base, whose sec_00151 failed twice and
/// lost Marshall's, Stewart's, Rehnquist's and Stevens's dissents. Watched
/// red on a plant (the leftover sections dropped, as before: s2's claims
/// were gone).
#[test]
fn a_section_no_reader_read_keeps_its_rule_claims_and_is_judged_by_no_reader() {
    use crate::enrichment::atlas::resolution_attest::{reader_verdicts, ReadDocuments, NO_READ};
    let p = policies(DECLARATION).unwrap();
    let rows = [
        minutes(1, "2026-01", "minutes", "Ayes: Ann. Nays: Bob."),
        minutes(2, "2026-02", "minutes", "Ayes: Cy. Nays: Dee."),
        minutes(3, "2026-03", "minutes", "Ayes: Bob. Nays: Ann."),
    ];
    let docs = SectionDocuments::from_chunk_rows(
        [
            ("s1", &[1u64][..]),
            ("s2", &[2u64][..]),
            ("s3", &[3u64][..]),
        ],
        &rows,
    );
    let projection = crate::enrichment::atlas::project_source_atoms(&docs, &p, "c").unwrap();
    let (ruled, _) =
        rule_sketches(&p, Some(&docs), &projection.participants, &projection.atoms).unwrap();
    // The reader read s1 and s3 whole; s2's read failed.
    let held: Vec<SectionExtraction> = ["s1", "s3"]
        .iter()
        .map(|id| SectionExtraction {
            section_id: id.to_string(),
            ..Default::default()
        })
        .collect();
    let placed = place_rule_claims(&held, ruled, docs.sections());
    assert_eq!(
        placed
            .iter()
            .map(|s| s.section_id.as_str())
            .collect::<Vec<_>>(),
        ["s1", "s2", "s3"],
        "in the documents' order"
    );
    let members = |s: &SectionExtraction| {
        s.claims
            .iter()
            .map(|c| c.attributes[CLAIM_FIELDS_ATTRIBUTE]["member"]["value"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        members(&placed[1]),
        [json!("Cy"), json!("Dee")],
        "s2's rule claims stand"
    );
    assert_eq!(members(&placed[0]), [json!("Ann"), json!("Bob")]);
    assert_eq!(placed[1].enrichment_depth, EnrichmentDepth::Extracted);
    // No reader judged s2's minutes; the others were read whole.
    let read = ReadDocuments::from_sections(&placed);
    let v = reader_verdicts(&docs, &read);
    assert_eq!((v["m1"], v["m2"], v["m3"]), ("read", NO_READ, "read"));
}

/// oc-eaagai's slice (2026-11-22): a quote is placed verbatim first, then with
/// only its whitespace folded; the range is in code points of the canonical
/// text and its excerpt is the text's own bytes; an ambiguous quote is not placed.
mod quote_range_tests {
    use super::super::quote_range;

    const CODE: &str = "// réglage — délai\nint serve(void) {\n    int timeout = 5;\n    return listen_with(timeout);\n}\n";

    #[test]
    fn a_verbatim_quote_is_placed_in_code_points() {
        let r = quote_range(CODE, "int timeout = 5;").unwrap();
        assert_eq!(r.matching, "verbatim");
        let start = CODE.find("int timeout").unwrap();
        assert_eq!(
            r.start,
            CODE[..start].chars().count(),
            "code points, not bytes"
        );
        assert_ne!(
            r.start, start,
            "the text before the span holds multi-byte characters"
        );
        assert_eq!(r.excerpt, "int timeout = 5;");
        assert_eq!(r.end - r.start, "int timeout = 5;".chars().count());
    }

    #[test]
    fn a_folded_multiline_quote_is_placed_and_keeps_the_original_bytes() {
        let r = quote_range(CODE, "int serve(void) { int timeout = 5;").unwrap();
        assert_eq!(r.matching, "whitespace");
        assert_eq!(
            r.excerpt, "int serve(void) {\n    int timeout = 5;",
            "the text's own bytes"
        );
        let chars: Vec<char> = CODE.chars().collect();
        assert_eq!(chars[r.start..r.end].iter().collect::<String>(), r.excerpt);
    }

    // Changed 2026-11-29 (spec/ONTOLOGY.md 4.7's row): a text that repeats the
    // quoted characters exactly is one text, placed at the first with its count;
    // only places whose characters differ are ambiguous.
    #[test]
    fn a_quote_repeated_exactly_is_placed_at_the_first_and_counted() {
        let twice = format!("{CODE}{CODE}");
        let r = quote_range(&twice, "int timeout = 5;").unwrap();
        assert_eq!((r.matching, r.occurrences), ("verbatim", 2));
        assert_eq!(
            r.start,
            CODE[..CODE.find("int timeout").unwrap()].chars().count()
        );
        let r = quote_range(&twice, "int serve(void) { int timeout = 5;").unwrap();
        assert_eq!((r.matching, r.occurrences), ("whitespace", 2));
    }

    #[test]
    fn an_ambiguous_quote_is_not_placed() {
        let text = "int\ntimeout = 5;\nint  timeout = 5;\n";
        let e = quote_range(text, "int timeout = 5;").unwrap_err();
        assert!(e.contains("2 places"), "{e}");
        assert!(e.contains("not all the same"), "{e}");
    }

    #[test]
    fn a_quote_the_text_does_not_hold_is_not_placed() {
        let e = quote_range(CODE, "int timeout = 9;").unwrap_err();
        assert!(e.contains("does not stand"), "{e}");
        assert!(quote_range(CODE, "   ").is_err());
    }
}
