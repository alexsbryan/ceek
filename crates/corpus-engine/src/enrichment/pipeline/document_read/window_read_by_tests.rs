//! A kind read only by its rules (`read_by = "rules"`, spec/ONTOLOGY.md 4.4)
//! is not offered to the window reader: its prompt does not list it, and a
//! kind the reader reads is listed as before. Failing input, named: the court
//! floor's `vote`, read exactly by its rules from an opinion's heading, read
//! again by the reader with no member named (floor-p3-v1: 60 such readings).

use serde_json::json;

use super::super::tests::{input_chapter, row, scripted};
use super::read;
use crate::recipe_ontology::OntologyBlock;

const MINUTES: &str = r#"
[[types]]
name = "meeting"
kind = "entity"
attributes = [{ name = "meeting_id", type = "text" }]
identity = ["meeting_id"]
source = { metadata = ["meeting"], attributes = { meeting_id = "value" } }

[[types]]
name = "roll_call"
kind = "claim"
force = "assertive"
subject = "meeting"
description = "How the members voted, as the minutes' roll call records it."
read_by = "rules"
attributes = [{ name = "cast", type = "text", values = ["aye", "nay"] }]
rules = [{ id = "ayes", pattern = 'Ayes:\s*[^.]+\.', fields = { cast = "aye" } }]

[[types]]
name = "remark"
kind = "claim"
force = "assertive"
subject = "meeting"
description = "Something a member said."
"#;

fn policies(body: &str) -> crate::enrichment::ontology::OntologyPolicies {
    OntologyBlock {
        version: 1,
        body: toml::from_str(body).unwrap(),
    }
    .policies()
    .unwrap()
}

async fn prompt(body: &str) -> String {
    let policies = policies(body);
    let chapter = input_chapter(&[row(
        1,
        "m1",
        "Motion to adopt. Ayes: Ann, Bob and Cy.",
        r#"{"meeting":"2026-01"}"#,
    )]);
    let (infer, seen) = scripted(vec![json!({"particulars": [], "claims": []})]);
    read(&chapter, &policies, &Default::default(), &infer)
        .await
        .unwrap();
    let p = &seen.lock().unwrap()[0];
    format!("{}\n{}", p.system, p.user)
}

#[tokio::test]
async fn a_kind_read_only_by_its_rules_is_not_offered_to_the_window_reader() {
    let shown = prompt(MINUTES).await;
    assert!(!shown.contains("roll_call"), "{shown}");
    assert!(shown.contains("remark"), "{shown}");
    // Without the key the reader is offered it, as before.
    let open = prompt(&MINUTES.replace("read_by = \"rules\"\n", "")).await;
    assert!(open.contains("roll_call"), "{open}");
}
