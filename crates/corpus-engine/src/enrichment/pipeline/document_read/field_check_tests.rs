use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use super::*;
use crate::enrichment::ontology::OntologyV1;
use crate::enrichment::pipeline::atlas::ClaimSketch;

fn policies() -> OntologyPolicies {
    let ontology: OntologyV1 = toml::from_str(
        r#"
[[types]]
name = "person"
kind = "entity"
description = "A philosopher."

[[types]]
name = "theory"
kind = "entity"
description = "A theory."

[[types]]
name = "view"
kind = "claim"
force = "assertive"
subject = "person"
description = "A view a person holds."

[[types.attributes]]
name = "theory"
type = "ref"
of = "theory"

[[types.attributes]]
name = "stance"
type = "text"
description = "What the person does with the theory."
values = ["holds", "argues for", "rejects"]
"#,
    )
    .expect("fixture ontology parses");
    ontology.into_policies()
}

fn field(value: &str, evidence: &str) -> Value {
    json!({"status": "supported", "value": value, "evidence": evidence})
}

fn claim(subject: &str, quote: &str, stance: &str, theory: Option<&str>) -> ClaimSketch {
    let mut fields = serde_json::Map::new();
    fields.insert("stance".into(), field(stance, quote));
    if let Some(t) = theory {
        fields.insert("theory".into(), field(t, t));
    }
    let mut attributes = serde_json::Map::new();
    attributes.insert("stance".into(), json!(stance));
    attributes.insert(CLAIM_FIELDS_ATTRIBUTE.into(), Value::Object(fields));
    attributes.insert(SUBJECT_NAME.into(), json!(subject));
    serde_json::from_value(json!({
        "content": quote,
        "discourse_act": "assert",
        "epistemic_status": "attributed",
        "anchor": quote,
        "claim_kind": "view",
        "subject": subject,
        "attributes": attributes,
    }))
    .expect("a claim sketch")
}

fn section(claims: Vec<ClaimSketch>) -> SectionExtraction {
    let mut s: SectionExtraction =
        serde_json::from_value(json!({"section_id": "sec_00001"})).expect("an empty section");
    s.claims = claims;
    s
}

fn scripted(answers: Vec<Value>) -> (InferenceFn, Arc<Mutex<Vec<ChatPrompt>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::new(Mutex::new(answers.into_iter()));
    let kept = seen.clone();
    let f: InferenceFn = Arc::new(move |p: &ChatPrompt, _| {
        kept.lock().unwrap().push(p.clone());
        let next = queue.lock().unwrap().next().map(|v| v.to_string());
        Box::pin(async move {
            next.ok_or_else(|| crate::Error::Extraction("no scripted answer left".into()))
        })
    });
    (f, seen)
}

const NEODUALISTS: &str = "On the other hand some neodualists have tried to use the existence of \
the gap to refute physicalism (Foster 1996, Chalmers 1996).";
const FUNCTIONALISM: &str = "Critics of functionalism often deny that consciousness can be \
adequately explicated in functional terms (Block 1980a, Levine 1983, Chalmers 1996).";
const BALOG_IF: &str =
    "She further argues — to oversimplify — that if the conceivability argument \
were sound in actual philosophers’ mouths, then it would be sound in the mouths of zombie \
philosophers too.";
const BALOG_THEREFORE: &str =
    "Therefore the conceivability argument used by actual philosophers is not sound either.";

/// The values' directions, as the first call answers them.
fn directions() -> Value {
    json!({"fields": [{"n": 1, "runs": SUBJECT_TO_RECORD, "values": [
        {"value": "holds", "direction": FOR},
        {"value": "argues for", "direction": FOR},
        {"value": "rejects", "direction": AGAINST},
    ]}]})
}

/// The items of a statements call, as shown.
fn shown(p: &ChatPrompt) -> Value {
    let list = p
        .user
        .strip_prefix("Items:\n")
        .and_then(|r| r.split("\n\n").next())
        .expect("the items lead the prompt");
    serde_json::from_str(list).expect("the items are JSON")
}

/// The failing input: sep-consciousness-doc's `Chalmers argues for
/// physicalism` over a quote that says he uses the gap to refute it. The
/// statement is asked with its value hidden; the quote goes against, the
/// value is for, and the stance is refused: the statement stays, stance
/// `unknown`, its reason naming the value and the words. The true reading
/// beside it is kept.
#[tokio::test]
async fn a_stance_its_own_quote_reverses_is_refused_and_a_true_one_kept() {
    let mut sections = vec![section(vec![
        claim("Chalmers", NEODUALISTS, "argues for", Some("physicalism")),
        claim("Levine", FUNCTIONALISM, "rejects", Some("functionalism")),
    ])];
    let (infer, seen) = scripted(vec![
        directions(),
        json!({"checks": [
            {"n": 1, "words": "refute physicalism", "who": "Chalmers", "toward": "physicalism", "direction": AGAINST},
            {"n": 2, "words": "deny that consciousness can be adequately explicated", "who": "Levine", "toward": "functionalism", "direction": AGAINST},
        ]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!(report.statements, 2);
    // Directions, the statements, and the disputed one's tiebreak
    // (2026-12-09), which the script leaves unanswered: refused, as before.
    assert_eq!(report.calls, 3);
    assert_eq!(report.says, 1);
    assert_eq!(report.reversed.len(), 1);
    {
        let seen = seen.lock().unwrap();
        assert!(
            seen[0].user.contains("argues for") && seen[0].user.contains("rejects"),
            "the first call reads the declared values: {}",
            seen[0].user
        );
        let items = shown(&seen[1]);
        assert_eq!(
            items[0]["question"],
            "Where does Chalmers stand on physicalism?"
        );
        assert!(
            items[0].get("field").is_none(),
            "a view's field is not shown: its description is the reporting act"
        );
        let text = items.to_string();
        assert!(
            !text.contains("argues for") && !text.contains("rejects"),
            "a statement's value is hidden from the reading that judges it: {text}"
        );
    }

    let refused = &sections[0].claims[0];
    assert!(
        refused.attributes.get("stance").is_none(),
        "the flat value goes"
    );
    let stance = &refused.attributes[CLAIM_FIELDS_ATTRIBUTE]["stance"];
    assert_eq!(stance["status"], "unknown");
    let reason = stance["reason"].as_str().unwrap();
    assert!(
        reason.contains("argues for") && reason.contains("refute physicalism"),
        "{reason}"
    );
    assert_eq!(
        refused.attributes[CLAIM_FIELDS_ATTRIBUTE]["theory"]["status"], "supported",
        "the record it names stays"
    );

    let kept = &sections[0].claims[1];
    assert_eq!(kept.attributes["stance"], "rejects");
    assert_eq!(
        kept.attributes[CLAIM_FIELDS_ATTRIBUTE]["stance"]["status"],
        "supported"
    );
}

/// A direction whose words are not the quote's is no verdict: the reading
/// stands, counted unjudged. So is `neither`, counted apart.
#[tokio::test]
async fn an_ungrounded_reverse_and_a_neither_leave_the_reading() {
    let mut sections = vec![section(vec![
        claim("Chalmers", NEODUALISTS, "argues for", Some("physicalism")),
        claim("Levine", FUNCTIONALISM, "rejects", Some("functionalism")),
    ])];
    let (infer, _) = scripted(vec![
        directions(),
        json!({"checks": [
            {"n": 1, "words": "Chalmers is a dualist", "who": "Chalmers", "toward": "physicalism", "direction": AGAINST},
            {"n": 2, "words": "Critics of functionalism", "direction": NEITHER},
        ]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!(
        (report.unjudged, report.not_said, report.reversed.len()),
        (1, 1, 0)
    );
    assert_eq!(sections[0].claims[0].attributes["stance"], "argues for");
}

/// A listed value with no record named beside it is not asked: it has no
/// direction to hold. Nothing to ask is no call.
#[tokio::test]
async fn a_stance_toward_no_record_is_not_asked() {
    let mut sections = vec![section(vec![claim(
        "Perry",
        FUNCTIONALISM,
        "rejects",
        None,
    )])];
    let (infer, seen) = scripted(vec![]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!((report.statements, report.calls), (0, 0));
    assert!(seen.lock().unwrap().is_empty());
}

/// A value with no direction has no reverse: `explains` and `predicts`
/// were refused by the first check (2026-12-07) as the reverse of what
/// their quotes said. Read as `neither`, a statement holding one is not
/// asked, and a value the directions answer left out is not asked either.
#[tokio::test]
async fn a_value_of_no_direction_is_not_asked() {
    let mut sections = vec![section(vec![
        claim("Chalmers", NEODUALISTS, "holds", Some("physicalism")),
        claim("Levine", FUNCTIONALISM, "rejects", Some("functionalism")),
    ])];
    let (infer, seen) = scripted(vec![
        json!({"fields": [{"n": 1, "runs": SUBJECT_TO_RECORD, "values": [
            {"value": "holds", "direction": NEITHER},
            {"value": "argues for", "direction": FOR},
        ]}]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!(
        (report.statements, report.undirected, report.calls),
        (2, 2, 1)
    );
    assert_eq!(seen.lock().unwrap().len(), 1, "no statement is asked");
    assert_eq!(sections[0].claims[0].attributes["stance"], "holds");
    assert_eq!(sections[0].claims[1].attributes["stance"], "rejects");
}

/// sep-zombies-doc's Balog: her conditional takes no side alone, and the
/// first check said `does not say`; her next sentence, read as its own
/// statement on the same record, says "not sound". Each quote is asked alone
/// first; one that takes no side is asked again with the same subject's
/// other quotes on the same record beside it, and words from them decide. A
/// quote that took a side alone is not asked again; another subject's quote
/// is never shown.
#[tokio::test]
async fn a_quote_of_no_side_is_asked_again_beside_its_neighbours() {
    let mut sections = vec![section(vec![
        claim(
            "Katalin Balog",
            BALOG_IF,
            "argues for",
            Some("the conceivability argument"),
        ),
        claim(
            "Levine",
            FUNCTIONALISM,
            "rejects",
            Some("the conceivability argument"),
        ),
        claim(
            "Katalin Balog",
            BALOG_THEREFORE,
            "rejects",
            Some("the conceivability argument"),
        ),
    ])];
    let (infer, seen) = scripted(vec![
        directions(),
        json!({"checks": [
            {"n": 1, "words": "if the conceivability argument were sound", "direction": NEITHER},
            {"n": 2, "words": "deny", "who": "Levine", "toward": "the conceivability argument", "direction": AGAINST},
            {"n": 3, "words": "not sound either", "who": "Balog", "toward": "the conceivability argument", "direction": AGAINST},
        ]}),
        json!({"checks": [
            {"n": 1, "words": "is not sound either", "who": "Katalin Balog", "toward": "conceivability argument", "direction": AGAINST},
        ]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    let (alone, again) = {
        let seen = seen.lock().unwrap();
        (shown(&seen[1]), shown(&seen[2]))
    };
    assert!(
        alone
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.get("nearby").is_none()),
        "{alone}"
    );
    assert_eq!(again.as_array().unwrap().len(), 1, "{again}");
    assert_eq!(again[0]["quote"], BALOG_IF);
    assert_eq!(again[0]["nearby"], json!([BALOG_THEREFORE]), "{again}");
    assert_eq!(
        (
            report.calls,
            report.reversed.len(),
            report.says,
            report.not_said
        ),
        // One more call than before 2026-12-09: the disputed statement's
        // tiebreak, unanswered here, so it is refused as before.
        (4, 1, 2, 0)
    );
    assert_eq!(
        sections[0].claims[0].attributes[CLAIM_FIELDS_ATTRIBUTE]["stance"]["status"],
        "unknown"
    );
}

/// Where the field runs from the text toward the subject (a verdict on a
/// body), the question asks the text's standing on the subject, not the
/// subject's on the record. A field whose answer names no `runs` has no
/// direction read: its statements are not asked.
#[tokio::test]
async fn the_question_follows_who_stands_toward_whom() {
    let mut sections = vec![section(vec![claim(
        "Chalmers",
        NEODUALISTS,
        "argues for",
        Some("physicalism"),
    )])];
    let (infer, seen) = scripted(vec![
        json!({"fields": [{"n": 1, "runs": TEXT_TO_SUBJECT, "values": [
            {"value": "argues for", "direction": FOR},
        ]}]}),
        json!({"checks": [{"n": 1, "words": "neodualists", "direction": NEITHER}]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!((report.calls, report.not_said), (2, 1));
    let item = shown(&seen.lock().unwrap()[1])[0].clone();
    assert_eq!(
        item["question"],
        "How does the text treat Chalmers concerning physicalism: for Chalmers or against Chalmers?"
    );
    assert_eq!(
        item["field"], "What the person does with the theory.",
        "the field's own description says what is asked: {item}"
    );

    let (infer, seen) = scripted(vec![json!({"fields": [{"n": 1, "values": [
        {"value": "argues for", "direction": FOR},
    ]}]})]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!((report.undirected, report.calls), (1, 1));
    assert_eq!(seen.lock().unwrap().len(), 1);
}

const SECTS: &str = "And that we are to hope better of all these supposed sects and schisms, and \
that we shall not need that solicitude, honest perhaps, though over-timorous, of them that vex in \
this behalf.";

/// areopagitica-doc's Milton on sects and schisms (2026-12-08): the deciding
/// words are against the worriers, a third party, and were taken as Milton
/// against sects. A side counts only when its words join this subject to
/// this record; words that join another pair are no verdict, and the
/// reading stands. The same words with the asked pair are a verdict.
#[tokio::test]
async fn words_about_another_pair_decide_nothing() {
    let mut sections = vec![section(vec![claim(
        "Milton",
        SECTS,
        "argues for",
        Some("sects and schisms"),
    )])];
    let words =
        "we shall not need that solicitude, honest perhaps, though over-timorous, of them that vex";
    let (infer, _) = scripted(vec![
        directions(),
        json!({"checks": [{"n": 1, "words": words, "who": "Milton", "toward": "them that vex in this behalf", "direction": AGAINST}]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!((report.unjudged, report.reversed.len()), (1, 0));
    assert_eq!(sections[0].claims[0].attributes["stance"], "argues for");

    let (infer, _) = scripted(vec![
        directions(),
        json!({"checks": [{"n": 1, "words": words, "who": "the author", "toward": "sects and schisms", "direction": AGAINST}]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!(
        (report.unjudged, report.reversed.len()),
        (1, 0),
        "who must be the subject"
    );

    let (infer, _) = scripted(vec![
        directions(),
        json!({"checks": [{"n": 1, "words": words, "who": "Milton", "toward": "sects and schisms", "direction": AGAINST}]}),
    ]);
    let report = check_listed_fields(&policies(), &mut sections, &infer).await;
    assert_eq!(report.reversed.len(), 1);
}

fn bodies() -> OntologyPolicies {
    let ontology: OntologyV1 = toml::from_str(
        r#"
[[types]]
name = "body"
kind = "entity"
description = "A group or institution."

[[types]]
name = "relationship"
kind = "claim"
force = "assertive"
subject = "body"
description = "A relation between two bodies."

[[types.attributes]]
name = "other"
type = "ref"
of = "body"

[[types.attributes]]
name = "relation"
type = "text"
description = "How the subject stands to the other: opposes it or acts with it."
values = ["opposes", "allied with"]
"#,
    )
    .expect("fixture ontology parses");
    ontology.into_policies()
}

/// A relation between two bodies is two parties' tie, not a view held:
/// read from the declarations (the record is of the subject's type), it is
/// asked "does S act with R or against R?", with the field's description.
/// civil-disobedience-doc's merchants and farmers -> the South, asked as a
/// stance, took Thoreau's quarrel with them as their tie (2026-12-08).
#[tokio::test]
async fn a_relation_between_two_bodies_has_its_own_question() {
    let quote =
        "I quarrel not with far-off foes, but with those who, near at home, co-operate with, \
and do the bidding of those far away.";
    let mut c = claim("the merchants", quote, "allied with", None);
    let fields = c
        .attributes
        .get_mut(CLAIM_FIELDS_ATTRIBUTE)
        .and_then(Value::as_object_mut)
        .unwrap();
    let relation = fields.remove("stance").unwrap();
    fields.insert("relation".into(), relation);
    fields.insert("other".into(), field("the South", "the South"));
    c.attributes.remove("stance");
    c.attributes.insert("relation".into(), json!("allied with"));
    c.claim_kind = Some("relationship".into());
    let mut sections = vec![section(vec![c])];
    let (infer, seen) = scripted(vec![
        json!({"fields": [{"n": 1, "runs": SUBJECT_TO_RECORD, "values": [
            {"value": "opposes", "direction": AGAINST},
            {"value": "allied with", "direction": FOR},
        ]}]}),
        json!({"checks": [{"n": 1, "words": "I quarrel not with far-off foes", "who": "I", "toward": "the merchants", "direction": AGAINST}]}),
    ]);
    let report = check_listed_fields(&bodies(), &mut sections, &infer).await;
    let item = shown(&seen.lock().unwrap()[1])[0].clone();
    assert_eq!(
        item["question"],
        "Does the merchants act with the South or against the South?"
    );
    assert_eq!(
        item["field"],
        "How the subject stands to the other: opposes it or acts with it."
    );
    assert_eq!((report.unjudged, report.reversed.len()), (1, 0));
}

#[test]
fn an_answer_names_a_record_by_all_its_words_and_a_party_by_one() {
    assert!(names_all("holding slaves", "slavery"));
    assert!(names_all(
        "the Conceivability Argument",
        "the conceivability argument"
    ));
    assert!(!names_all("zombies", "anti-zombies"));
    assert!(!names_all("associationism", "phenomenal consciousness"));
    assert!(!names_all("", "slavery"));
    assert!(names_any("Thoreau", "Henry David Thoreau"));
    assert!(!names_any("the State", "Massachusetts"));
}

#[test]
fn words_across_an_ellipsis_are_grounded_piece_by_piece() {
    assert!(grounded(
        NEODUALISTS,
        "tried to use ... to refute physicalism"
    ));
    assert!(grounded(
        "evolution poses no special problem",
        "Evolution  poses no special problem."
    ));
    assert!(!grounded(NEODUALISTS, "argues for physicalism"));
    assert!(!grounded(NEODUALISTS, ""));
}

fn issue_policies() -> OntologyPolicies {
    let ontology: OntologyV1 = toml::from_str(
        r#"
[[types]]
name = "issue"
kind = "entity"
description = "A policy issue or program."

[[types]]
name = "issue_position"
kind = "claim"
force = "assertive"
subject = "issue"
description = "A member's position on an issue."

[[types.attributes]]
name = "stance"
type = "text"
description = "The member's side on the issue itself."
values = ["supports", "opposes", "describes"]
"#,
    )
    .expect("fixture ontology parses");
    ontology.into_policies()
}

fn position(subject: &str, quote: &str, stance: &str) -> ClaimSketch {
    let mut c = claim(subject, quote, stance, None);
    c.claim_kind = Some("issue_position".into());
    c
}

const MEDICAID_CUTS: &str = "There is only one way to get to $3 trillion in cuts, and that is to \
slash lifeline programs, including nearly $1 trillion in cuts to Medicaid.";
const MEDICAID_FIGHT: &str = "We will always fight for Medicaid.";

/// The failing input: congress-trades-119's issue_position `opposes Medicaid`
/// for a member against cuts to it (window sec_00223). With no record named
/// beside the stance, the one speaking is asked where they stand on the
/// subject itself; the quote goes the other way and the stance is refused.
/// A true `supports` is kept, and a verdict on something other than the
/// subject ("the cuts") does not count.
#[tokio::test]
async fn a_stance_toward_the_subject_is_checked_toward_the_subject_itself() {
    let mut sections = vec![section(vec![
        position("Medicaid", MEDICAID_CUTS, "opposes"),
        position("Medicaid", MEDICAID_FIGHT, "supports"),
        position("Medicaid", MEDICAID_CUTS, "supports"),
    ])];
    let (infer, seen) = scripted(vec![
        json!({"fields": [{"n": 1, "runs": TEXT_TO_SUBJECT, "values": [
            {"value": "supports", "direction": FOR},
            {"value": "opposes", "direction": AGAINST},
            {"value": "describes", "direction": NEITHER},
        ]}]}),
        json!({"checks": [
            {"n": 1, "words": "slash lifeline programs, including nearly $1 trillion in cuts to Medicaid", "who": "the speaker", "toward": "Medicaid", "direction": FOR},
            {"n": 2, "words": "We will always fight for Medicaid", "who": "the speaker", "toward": "Medicaid", "direction": FOR},
            {"n": 3, "words": "nearly $1 trillion in cuts", "who": "the speaker", "toward": "the cuts", "direction": AGAINST},
        ]}),
    ]);
    let report = check_listed_fields(&issue_policies(), &mut sections, &infer).await;
    assert_eq!(report.statements, 3, "{report:?}");
    assert_eq!(report.reversed.len(), 1, "{report:?}");
    assert_eq!(report.says, 1, "{report:?}");
    assert_eq!(
        report.unjudged, 1,
        "a side on the cuts is not a side on Medicaid: {report:?}"
    );
    let asked = shown(&seen.lock().unwrap()[1]);
    assert_eq!(
        asked[0]["question"],
        json!("Where does the one speaking stand on Medicaid itself?")
    );
    assert!(sections[0].claims[0].attributes.get("stance").is_none());
    assert_eq!(
        sections[0].claims[1].attributes["stance"],
        json!("supports")
    );
}

/// A disputed statement goes to a reasoned tiebreak, its value never shown:
/// read the check's way, the value is corrected to the field's one value
/// that way; read the reader's way, the reading stands.
#[tokio::test]
async fn a_tiebreak_corrects_a_value_the_check_reverses_or_keeps_the_reading() {
    let mut sections = vec![section(vec![
        position("Medicaid", MEDICAID_CUTS, "opposes"),
        position("Medicaid", MEDICAID_FIGHT, "opposes"),
    ])];
    let (infer, seen) = scripted(vec![
        json!({"fields": [{"n": 1, "runs": TEXT_TO_SUBJECT, "values": [
            {"value": "supports", "direction": FOR},
            {"value": "opposes", "direction": AGAINST},
            {"value": "describes", "direction": NEITHER},
        ]}]}),
        json!({"checks": [
            {"n": 1, "words": "nearly $1 trillion in cuts to Medicaid", "who": "the speaker", "toward": "Medicaid", "direction": FOR},
            {"n": 2, "words": "We will always fight for Medicaid", "who": "the speaker", "toward": "Medicaid", "direction": FOR},
        ]}),
        // The first: the tiebreak sides with the check.
        json!("The speaker wants Medicaid kept and attacks the cuts to it.\nF"),
        // The second: it sides with the reader.
        json!("The quote fights for Medicaid.\n\nA"),
    ]);
    let report = check_listed_fields(&issue_policies(), &mut sections, &infer).await;
    assert_eq!(report.corrected.len(), 1, "{report:?}");
    assert_eq!(report.disputed_kept, 1, "{report:?}");
    assert!(report.reversed.is_empty(), "{report:?}");
    assert_eq!(
        sections[0].claims[0].attributes["stance"],
        json!("supports")
    );
    assert_eq!(sections[0].claims[1].attributes["stance"], json!("opposes"));
    let seen = seen.lock().unwrap();
    assert!(
        !seen[2].user.contains("opposes"),
        "the value is never shown: {}",
        seen[2].user
    );
}

#[test]
fn a_call_holds_one_sections_items_so_a_section_read_again_changes_only_its_own() {
    let item = |section: usize| Item {
        section,
        claim: 0,
        kind: String::new(),
        field: String::new(),
        value: String::new(),
        quote: String::new(),
        nearby: Vec::new(),
        statement: String::new(),
        subject: String::new(),
        records: String::new(),
        record_names: Vec::new(),
        peer: false,
        meaning: String::new(),
        runs: String::new(),
        toward_subject: false,
    };
    // Section 0 has 3 items, section 1 has 12, section 2 has 1.
    let items: Vec<Item> = [0; 3]
        .into_iter()
        .chain([1; 12])
        .chain([2; 1])
        .map(item)
        .collect();
    let sizes: Vec<(usize, usize)> = super::batches(&items)
        .iter()
        .map(|b| (b[0].section, b.len()))
        .collect();
    assert_eq!(sizes, vec![(0, 3), (1, super::PER_CALL), (1, 2), (2, 1)]);
    // Section 0 read again with one item more: the later sections' calls are the same.
    let again: Vec<Item> = [0; 4]
        .into_iter()
        .chain([1; 12])
        .chain([2; 1])
        .map(item)
        .collect();
    let later: Vec<(usize, usize)> = super::batches(&again)
        .iter()
        .skip(1)
        .map(|b| (b[0].section, b.len()))
        .collect();
    assert_eq!(later, sizes[1..].to_vec());
}
