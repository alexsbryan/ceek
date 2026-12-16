//! The verdict plan: what it shows, the schema it asks under, and the answer
//! it gives the rest of the reader.

use serde_json::{json, Value};

use super::{Kind, Plan};

fn kind(name: &str) -> Kind {
    Kind {
        name: name.into(),
        subject: "case".into(),
        about: "1977-008".into(),
        fields: Vec::new(),
        required: Vec::new(),
        refs: Vec::new(),
    }
}

/// A line listed with a kind must give the kind's required fields: the schema
/// requires them beside `line` and `kind` (ledger rows 49, 50 (1): 272 lines
/// listed with a kind and no value left 266 documents with nothing kept).
#[test]
fn a_listed_line_gives_its_kinds_required_fields() {
    let mut fix = kind("fix_statement");
    fix.fields = vec![
        ("change".into(), json!({"enum": ["9581"]})),
        (
            "certainty".into(),
            json!({"enum": ["asserted", "proposed"]}),
        ),
    ];
    fix.required = vec!["change".into(), "certainty".into()];
    let plan = Plan::of(
        vec![("d1".into(), "Fixed by #9581.".into(), vec![fix])],
        |_| false,
    );
    assert_eq!(
        plan.schema()["properties"]["d1"]["items"]["required"],
        json!(["line", "kind", "change", "certainty"])
    );
    // No change listed beside the document: no fix line could give one, so
    // the kind is not offered and the document states only what it can.
    let mut unnamed = kind("fix_statement");
    unnamed.fields = vec![("certainty".into(), json!({"enum": ["asserted"]}))];
    unnamed.required = vec!["change".into(), "certainty".into()];
    let alone = Plan::of(
        vec![(
            "d1".into(),
            "It works now.".into(),
            vec![unnamed, kind("vote")],
        )],
        |_| false,
    );
    assert_eq!(
        alone.schema()["properties"]["d1"]["items"]["properties"]["kind"],
        json!({"const": "vote"}),
        "{}",
        alone.schema()
    );
    let optional = Plan::of(
        vec![("d1".into(), "I dissent.".into(), vec![kind("vote")])],
        |_| false,
    );
    assert_eq!(
        optional.schema()["properties"]["d1"]["items"]["required"],
        json!(["line", "kind"])
    );
}

/// A kind with a required reference is offered on a line only with the
/// values the line names; lines naming the same values share one item, a
/// line naming none is offered no such item, and a kind no line can state is
/// not offered (rung 8 attempt 6's miniature, 2026-12-01: every line was
/// offered every change, and a fix statement whose line named none was
/// refused).
#[test]
fn a_required_reference_is_offered_only_where_its_line_names_it() {
    let fix = || {
        let mut fix = kind("fix_statement");
        let listed = json!({"enum": ["9581@changes.test", "9600@changes.test"]});
        fix.fields = vec![("change".into(), listed)];
        fix.required = vec!["change".into()];
        fix.refs = vec![(
            "change".into(),
            vec![
                (
                    "9581@changes.test".into(),
                    "9581 <9581@changes.test>".into(),
                ),
                (
                    "9600@changes.test".into(),
                    "9600 <9600@changes.test>".into(),
                ),
            ],
        )];
        fix
    };
    let body = "Gone with #9581 applied.\nThanks, it works now.\n\
                Both 9581 and 9600 touch it.\nSee 9600.\nAlso #9581 here.";
    let plan = Plan::of(
        vec![("d1".into(), body.into(), vec![fix(), kind("vote")])],
        |_| false,
    );
    let d1 = &plan.schema()["properties"]["d1"];
    assert_eq!(d1["maxItems"], 5);
    let items = d1["items"]["anyOf"].as_array().unwrap();
    let offered: Vec<(Value, Value)> = items
        .iter()
        .filter(|i| i["properties"]["kind"]["const"] == "fix_statement")
        .map(|i| {
            (
                i["properties"]["line"]["enum"].clone(),
                i["properties"]["change"]["enum"].clone(),
            )
        })
        .collect();
    assert_eq!(
        offered,
        vec![
            (
                json!(["[1] Gone with #9581 applied.", "[5] Also #9581 here."]),
                json!(["9581@changes.test"])
            ),
            (
                json!(["[3] Both 9581 and 9600 touch it."]),
                json!(["9581@changes.test", "9600@changes.test"])
            ),
            (json!(["[4] See 9600."]), json!(["9600@changes.test"])),
        ],
        "{d1}"
    );
    // A kind with no required reference is offered on every line.
    assert_eq!(
        items.last().unwrap()["properties"]["line"]["enum"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    // No line names a change: the kind is not offered, and a document that
    // admits only it is not judged.
    let none = Plan::of(
        vec![("d1".into(), "Thanks, it works now.".into(), vec![fix()])],
        |_| false,
    );
    assert_eq!(none.lines(), 0);
    assert_eq!(none.shown(0), "Thanks, it works now.");
    assert!(none.schema()["properties"].get("d1").is_none());
}

/// Three documents: counsel's turn of two lines, a turn that admits no kind,
/// and counsel's turn that quotes the first.
fn plan() -> Plan {
    Plan::of(
        vec![
            (
                "d1".into(),
                "We submit it is void.\n\nYes, sir.".into(),
                vec![kind("argument")],
            ),
            ("d2".into(), "Is it not?".into(), Vec::new()),
            (
                "d3".into(),
                "[quoted from d1]\nIt is not so thin.".into(),
                vec![kind("argument")],
            ),
        ],
        |line| line.starts_with("[quoted from "),
    )
}

/// A document's own lines are numbered; a blank line, a pointer and a
/// document that admits no kind are shown as they were.
#[test]
fn own_lines_of_a_judged_document_are_numbered() {
    let plan = plan();
    assert_eq!(plan.shown(0), "[1] We submit it is void.\n\n[2] Yes, sir.");
    assert_eq!(plan.shown(1), "Is it not?");
    assert_eq!(plan.shown(2), "[quoted from d1]\n[1] It is not so thin.");
    assert_eq!(plan.lines(), 3);
}

/// The schema holds the judged labels in order, each a list of its lines
/// that make a statement, a line given by one of the document's own keys, and
/// only the kinds the document admits.
#[test]
fn the_schema_is_the_windows_own() {
    let schema = plan().schema();
    assert_eq!(schema["required"], json!(["d1", "d3"]));
    assert_eq!(schema["additionalProperties"], json!(false));
    let d1 = &schema["properties"]["d1"];
    assert_eq!(d1["type"], "array");
    assert_eq!(d1["maxItems"], 2);
    assert_eq!(
        d1["items"]["properties"]["line"]["enum"],
        json!(["[1] We submit it is void.", "[2] Yes, sir."])
    );
    assert_eq!(
        d1["items"]["properties"]["kind"],
        json!({"const": "argument"})
    );
    assert_eq!(d1["items"]["required"], json!(["line", "kind"]));
    assert!(schema["properties"].get("d2").is_none(), "{schema}");
}

/// A kind's fields are written beside its line.
#[test]
fn a_kind_with_fields_states_them_beside_its_line() {
    let mut vote = kind("vote");
    vote.fields = vec![("stance".into(), json!({"enum": ["majority", "dissent"]}))];
    let plan = Plan::of(
        vec![(
            "d1".into(),
            "I dissent.".into(),
            vec![vote, kind("argument")],
        )],
        |_| false,
    );
    let items = &plan.schema()["properties"]["d1"]["items"]["anyOf"];
    assert_eq!(items[0]["properties"]["kind"], json!({"const": "vote"}));
    assert_eq!(
        items[0]["properties"]["stance"],
        json!({"enum": ["majority", "dissent"]})
    );
    let standard = plan
        .standard(&json!({"d1": [{"line": "[1] I dissent.", "kind": "vote", "stance": "dissent"}]}))
        .unwrap();
    assert_eq!(
        standard["claims"][0]["fields"],
        json!({"stance": "dissent"})
    );
}

/// Verdicts become the free read's answer: one particular, a claim for each
/// listed line, quoting the line; an empty list writes nothing, and a line
/// listed twice is one statement.
#[test]
fn verdicts_become_the_free_reads_answer() {
    let standard = plan()
        .standard(&json!({
            "d1": [{"line": "[1] We submit it is void.", "kind": "argument"},
                   {"line": "[1] We submit it is void.", "kind": "argument"}],
            "d3": [{"line": "[1] It is not so thin.", "kind": "argument"}]}))
        .unwrap();
    assert_eq!(
        standard["particulars"],
        json!([{"ref": "p1", "type": "case", "name": "1977-008", "other_names": [], "fields": {}}])
    );
    let claims = standard["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 2, "{standard}");
    assert_eq!(claims[0]["document"], "d1");
    assert_eq!(claims[0]["quote"], "We submit it is void.");
    assert_eq!(claims[1]["document"], "d3");
    assert_eq!(claims[1]["quote"], "It is not so thin.");
    assert_eq!(claims[1]["about"], "p1");
    let nothing = plan().standard(&json!({"d1": [], "d3": []})).unwrap();
    assert_eq!(nothing["claims"], json!([]));
}

/// A judged document the answer leaves out fails the read: a document with
/// no list is not judged to state nothing. So does a line that is not one of
/// the document's, and a kind the document does not admit.
#[test]
fn a_document_with_no_verdicts_is_an_error_not_a_none() {
    let plan = plan();
    let d1 = json!([{"line": "[1] We submit it is void.", "kind": "argument"}]);
    let missing = plan.standard(&json!({"d1": d1})).unwrap_err();
    assert!(missing.contains("no verdicts for document d3"), "{missing}");
    let elsewhere = plan
        .standard(
            &json!({"d1": [{"line": "[1] It is not so thin.", "kind": "argument"}],
                          "d3": []}),
        )
        .unwrap_err();
    assert!(
        elsewhere.contains("is not a line of document d1"),
        "{elsewhere}"
    );
    let other = plan
        .standard(&json!({"d1": [{"line": "[2] Yes, sir.", "kind": "holding"}], "d3": []}))
        .unwrap_err();
    assert!(
        other.contains("does not admit the kind `holding`"),
        "{other}"
    );
}

/// A line's key is its number and its first eight words.
#[test]
fn a_verdict_is_keyed_by_its_lines_number_and_opening_words() {
    assert_eq!(
        super::key(3, "one two  three four five six seven eight nine ten"),
        "[3] one two three four five six seven eight"
    );
}
