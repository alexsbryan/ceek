use serde_json::{json, Value};

use crate::index::EnrichmentChunkRow;

use super::code_spans;

const ONTOLOGY: &str = r#"
[[types]]
name = "person"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]

[types.source]
metadata = ["people", "commit_author"]
attributes = { handle = "address", name = "display_name" }
mentions = { pattern = '\B@(?P<key>[A-Za-z0-9][A-Za-z0-9-]*)\b', key = "{key}@u.test" }

[[types.source.same_as]]
field = "commit_author"
form = '^(?:[0-9]+\+)?(?P<key>[a-z0-9-]+)@users\.noreply\.github\.com$'
key = "{key}@u.test"

[[types.source.same_as]]
field = "commit_author"
text = '\A[^\n]*\(#(?P<key>[0-9]+)\)[ \t\r]*(?:\n|\z)'
document = "change:{key}"
from = "people"
"#;

fn policies(body: &str) -> Result<crate::enrichment::ontology::OntologyPolicies, String> {
    crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(body).unwrap(),
    }
    .policies()
    .map_err(|e| e.to_string())
}

/// Documents as `(key, text, fields)`, one chunk each, in one section.
fn documents(docs: &[(&str, &str, Value)]) -> crate::enrichment::atlas::SectionDocuments {
    let rows: Vec<EnrichmentChunkRow> = docs
        .iter()
        .enumerate()
        .map(|(i, (key, text, meta))| EnrichmentChunkRow {
            id: i as u64 + 1,
            content: (*text).into(),
            title: None,
            url: None,
            metadata_raw: Some(meta.to_string()),
            source_doc_id: Some((*key).into()),
        })
        .collect();
    let ids: Vec<u64> = (1..=rows.len() as u64).collect();
    crate::enrichment::atlas::SectionDocuments::from_chunk_rows([("s1", &ids[..])], &rows)
}

fn change(n: u32, login: &str) -> (String, String, Value) {
    (
        format!("change:{n}"),
        format!("A change by {login}"),
        json!({"people": [format!("{login} <{login}@u.test>")]}),
    )
}

fn commit(sha: &str, author: &str, subject: &str) -> (String, String, Value) {
    (
        format!("commit:{sha}"),
        format!("{subject}\n\nbody"),
        json!({"commit_author": author}),
    )
}

fn project(docs: Vec<(String, String, Value)>) -> super::super::SourceProjection {
    let borrowed: Vec<(&str, &str, Value)> = docs
        .iter()
        .map(|(k, t, m)| (k.as_str(), t.as_str(), m.clone()))
        .collect();
    let p = policies(ONTOLOGY).unwrap();
    super::super::project_source_atoms(&documents(&borrowed), &p, "c").unwrap()
}

fn record<'a>(
    p: &'a super::super::SourceProjection,
    handle: &str,
) -> Option<&'a crate::enrichment::atlas::atoms::Entity> {
    p.atoms
        .iter()
        .find(|e| e.attributes.get("handle").and_then(Value::as_str) == Some(handle))
}

/// A commit author's email folds into the login its subject's pull request
/// is keyed by, carrying the email and the commit's display name as aliases;
/// no record of the email is made.
#[test]
fn a_surface_form_folds_into_the_record_its_document_names() {
    let p = project(vec![
        change(7, "alice"),
        commit("a1", "Alice Liddell <al@x.org>", "fix the thing (#7)"),
        commit("a2", "Alice Liddell <al@x.org>", "sync : ggml"),
    ]);
    let alice = record(&p, "alice@u.test").expect("alice");
    assert!(record(&p, "al@x.org").is_none(), "{:?}", p.atoms);
    assert!(
        alice.aliases.iter().any(|a| a == "al@x.org"),
        "{:?}",
        alice.aliases
    );
    assert!(
        alice.aliases.iter().any(|a| a == "Alice Liddell"),
        "{:?}",
        alice.aliases
    );
    assert_eq!(alice.canonical_name, "alice");
    let ev = &alice.attributes[super::SAME_AS_ATTRIBUTE];
    assert_eq!(ev[0]["form"], "al@x.org");
    assert_eq!(ev[0]["votes"]["alice@u.test"], 1);
    // both sightings went to alice, the one with no vote of its own too
    let folded: Vec<&Value> = p.same_as.iter().filter(|l| l["folded"] == true).collect();
    assert_eq!(folded.len(), 2, "{:?}", p.same_as);
    assert!(folded.iter().all(|l| l["record"] == "alice@u.test"));
    let r = &p.report.same_as["person"];
    assert_eq!((r.forms, r.folded, r.sightings_folded), (1, 1, 2));
}

/// A form folds by a strict majority of its votes; a tie, and a form whose
/// evidence names no keyed record, stay records of their own.
#[test]
fn a_form_folds_by_strict_majority_and_never_on_a_tie() {
    let p = project(vec![
        change(1, "bob"),
        change(2, "bob"),
        change(3, "bob"),
        change(4, "alice"),
        commit("b1", "B <b@x.org>", "one (#1)"),
        commit("b2", "B <b@x.org>", "two (#2)"),
        commit("b3", "B <b@x.org>", "three (#3)"),
        commit("b4", "B <b@x.org>", "four (#4)"),
        commit("c1", "C <c@x.org>", "one (#1)"),
        commit("c2", "C <c@x.org>", "four (#4)"),
        // pull request 99 is no document: no vote
        commit("d1", "D <d@x.org>", "lost (#99)"),
    ]);
    assert!(record(&p, "b@x.org").is_none());
    assert!(record(&p, "bob@u.test")
        .unwrap()
        .aliases
        .iter()
        .any(|a| a == "b@x.org"));
    let c = record(&p, "c@x.org").expect("a tie stays its own record");
    assert_eq!(c.attributes[super::SAME_AS_ATTRIBUTE][0]["folded"], false);
    assert!(record(&p, "d@x.org").is_some());
    assert!(!record(&p, "alice@u.test")
        .unwrap()
        .aliases
        .iter()
        .any(|a| a == "c@x.org"));
    let r = &p.report.same_as["person"];
    assert_eq!((r.forms, r.folded, r.split, r.no_evidence), (3, 1, 1, 1));
}

/// A noreply address names its login by its form, when the login keys a
/// record; one naming no record gives no vote.
#[test]
fn a_form_names_its_record_only_when_a_key_field_keys_it() {
    let p = project(vec![
        change(1, "carol"),
        commit(
            "e1",
            "Carol <5+carol@users.noreply.github.com>",
            "no number",
        ),
        commit("e2", "Dave <9+dave@users.noreply.github.com>", "no number"),
    ]);
    assert!(record(&p, "carol@u.test")
        .unwrap()
        .aliases
        .iter()
        .any(|a| a == "5+carol@users.noreply.github.com"));
    assert!(
        record(&p, "dave@u.test").is_none(),
        "a form never makes a record"
    );
    assert!(record(&p, "9+dave@users.noreply.github.com").is_some());
}

/// A mention names a keyed record outside code only, makes none, and is no
/// participant: `@alice` in prose counts, in a fence or a span does not,
/// `@zed` names nothing, an email's `@` is no mention.
#[test]
fn a_mention_names_a_keyed_record_outside_code_and_makes_none() {
    let p = project(vec![
        change(1, "alice"),
        (
            "issue:1".into(),
            "Thanks @alice, see mail me@alice.org.\n```\n@alice in code\n```\nand `@alice` and @zed".into(),
            json!({}),
        ),
        ("issue:2".into(), "cc @Alice".into(), json!({})),
    ]);
    let alice = record(&p, "alice@u.test").unwrap();
    assert_eq!(alice.attributes[super::MENTIONED_ATTRIBUTE], 2);
    assert!(record(&p, "zed@u.test").is_none());
    let r = &p.report.same_as["person"];
    assert_eq!(
        (r.mentions, r.mentions_unknown, r.mentions_in_code),
        (2, 1, 2)
    );
    assert!(
        !p.participants.contains_key("issue:1"),
        "{:?}",
        p.participants
    );
}

#[test]
fn code_spans_are_fences_and_inline_runs() {
    let t = "a `b` c\n```\nd\n```\ne ``f`g`` h `open";
    let spans: Vec<&str> = code_spans(t).iter().map(|(b, e)| &t[*b..*e]).collect();
    assert_eq!(spans, vec!["`b`", "```\nd\n```\n", "``f`g``"]);
}

/// The errors `recipe validate` gives an ontology body.
fn refused(body: &str) -> String {
    let block = crate::recipe_ontology::OntologyBlock {
        version: 1,
        body: toml::from_str(body).unwrap(),
    };
    crate::enrichment::ontology::validate_block(&block)
        .errors
        .join("; ")
}

/// A declaration that cannot be read is refused, naming what is wrong.
#[test]
fn a_bad_same_as_is_refused() {
    assert_eq!(refused(ONTOLOGY), "");
    let both = ONTOLOGY.replacen(
        "key = \"{key}@u.test\"\n",
        "key = \"{key}@u.test\"\ntext = 'x(?P<key>y)'\n",
        1,
    );
    assert!(refused(&both).contains("exactly one of `form` and `text`"));
    let nokey = ONTOLOGY.replace("(?P<key>[0-9]+)", "([0-9]+)");
    assert!(refused(&nokey).contains("has no `key` group"));
    let field = ONTOLOGY.replacen("field = \"commit_author\"", "field = \"author\"", 1);
    assert!(refused(&field).contains("is not one of `metadata`"));
}
