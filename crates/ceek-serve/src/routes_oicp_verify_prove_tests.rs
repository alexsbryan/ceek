// SPDX-License-Identifier: AGPL-3.0-or-later
use super::*;
use oicp_types::evidence::SourceRef;

/// `tests/fixtures/prove/calls.expected.jsonl` (zoracite's
/// `to_cec_calls.py`): each case's decision as distill.py and second.py
/// compose it, the second reading joining the ledger only where the
/// reader's attested value would flag without it.
const EXPECTED: &str = include_str!("../tests/fixtures/prove/calls.expected.jsonl");

/// Where this decides otherwise than distill.py, by design and named: a
/// step whose `gives` is outside the closed set has no term on the wire
/// (OICP v0.7's `Gives`), so P2a's `prove` refuses the claim as outside
/// the instrument's shape, never a verdict; distill.py decides without the
/// step. No recorded development run holds such a step.
const DIVERGENCES: [(&str, &str); 1] = [(
    "The well was dug a week after he moved in.",
    "outside the instrument's shape: step 2: a step gives \"bogus\"",
)];

/// Failing input (c3-proof P2b): the instrument assembled from its calls
/// in another order, or the second reading asked where second.py does not
/// ask it (or not where it does), decides otherwise than the instrument.
/// Every scripted case, the attested one confirmed by its second reading
/// among them, decides here as distill.py decides it.
#[tokio::test]
async fn the_instrument_decides_each_scripted_case_as_distill_py_does() {
    let answers = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/prove/calls.answers.jsonl");
    let zai = Zai::replay(&answers).unwrap();
    let mut lines = EXPECTED
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let text = lines.next().unwrap()["source"]
        .as_str()
        .unwrap()
        .to_string();
    let doc = Document {
        text_sha256: kernel_types::Sha256Hash::of_str(&text).to_hex(),
        extractor: "scripted/test".into(),
        source: SourceRef {
            id: "journal".into(),
            sha256: None,
        },
        metadata: None,
        record: None,
    };
    let source = Source::of("scripted", vec![(doc, text)]);
    let mut attested = 0;
    for want in lines {
        let claim = want["claim"].as_str().unwrap();
        let got = instrument(&zai, &source, claim)
            .await
            .unwrap_or_else(|e| panic!("{claim}: {e}"));
        if let Some((_, why)) = DIVERGENCES.iter().find(|(c, _)| *c == claim) {
            assert_eq!(got.verdict, Verdict::NotProved, "{claim}");
            assert_eq!(got.fail.as_deref(), Some(*why), "{claim}");
            continue;
        }
        let d = &want["decided"];
        let value = d["value"]
            .as_array()
            .map(|v| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap()));
        assert_eq!(
            (
                Some(got.verdict.as_str()),
                got.tier.map(|t| t.as_str()),
                got.value,
                got.fail.as_deref()
            ),
            (
                d["verdict"].as_str(),
                d["tier"].as_str(),
                value,
                d["fail"].as_str()
            ),
            "{claim}"
        );
        attested += usize::from(got.tier == Some(Tier::Attested));
    }
    assert_eq!(attested, 1, "the case second.py reads again");
}

/// v0.8 §2.22: a source shown with an excluded range blanked gives the
/// reader none of its words, no operand is found in it, and an operand found
/// elsewhere is cut from the stored text, its context included. Failing
/// input: the book or an operand read from the stored text where the
/// request excluded it, or an operand's context cut from the blanked one.
#[test]
fn a_blanked_source_shows_nothing_excluded_and_cuts_operands_from_the_stored_text() {
    let text = "In 1880 the ferry sank. The ledger says 1881. The ferry sank in 1880.".to_string();
    let name = kernel_types::Sha256Hash::of_str(&text);
    let doc = Document {
        text_sha256: name.to_hex(),
        extractor: "scripted/test".into(),
        source: SourceRef {
            id: "ledger".into(),
            sha256: None,
        },
        metadata: None,
        record: None,
    };
    let scope = Scope::of(
        &[],
        &[oicp_types::evidence::Excluded {
            text_sha256: name.to_hex(),
            start: 24,
            end: 45,
        }],
    )
    .unwrap();
    let shown = scope.masked(&name, &text).into_owned();
    let source = Source::shown_as("scripted", vec![(doc, text.clone())], Some(vec![shown]));
    assert!(!source.book.contains("ledger") && !source.book.contains("1881"));
    assert_eq!(source.book.chars().count(), text.chars().count());
    assert!(source
        .operand(Some(&Value::from("The ledger says 1881.")))
        .is_none());
    let found = source
        .operand(Some(&Value::from("The ferry sank in 1880.")))
        .expect("outside the excluded range");
    assert_eq!(
        (found.start, found.exact.as_str()),
        (46, "The ferry sank in 1880.")
    );
    assert_eq!(
        found.prefix, "rry sank. The ledger says 1881. ",
        "the stored text's context"
    );
    assert_eq!(
        source.by_name()[&name.to_hex()],
        text,
        "PL14 binds to the stored text"
    );
}
