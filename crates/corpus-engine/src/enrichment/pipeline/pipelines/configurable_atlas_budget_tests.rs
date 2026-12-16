// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Phase-1 prompt budget is measured only where that prompt is sent: a
//! declaration the general extractor reads, not one the document reader
//! reads (spike8 FRICTION row 4).

use std::io::Write;
use std::sync::{Arc, Mutex};

use super::*;
use crate::enrichment::ontology::OntologyV1;
use crate::enrichment::pipeline::pipelines::ontology_schema::MAX_ADDED_PROMPT_CHARS;

const OVER_BUDGET: &str = "declarations add more than the Phase-1 prompt budget";

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captured {
    type Writer = Captured;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// What `CustomOntology::from_policies` warns, at WARN and above.
fn warnings_building(policies: &OntologyPolicies) -> String {
    let out = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(out.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        CustomOntology::from_policies("debates", policies);
    });
    let bytes = out.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

/// spike8's shape: an `issue` subject and ten claim kinds about it, each
/// described at length, so the declarations are well past the budget.
/// `criterion` decides the reader: with an identity criterion on the subject,
/// the document reader reads it; without one, the general extractor does.
fn declaration(criterion: bool) -> OntologyPolicies {
    let mut toml = String::from(
        "[[types]]\nname = \"issue\"\nkind = \"entity\"\ndescription = \"A question positions answer differently.\"\n",
    );
    if criterion {
        toml.push_str("identity_criterion = \"Two mentions are one issue when an answer to one answers the other.\"\n");
    }
    let long = "A line of the entry that states, attributes, argues for, objects to, or replies on behalf of a position in the debate this issue names, in the entry's own words. ".repeat(3);
    for i in 0..10 {
        toml.push_str(&format!(
            "\n[[types]]\nname = \"kind_{i}\"\nkind = \"claim\"\nforce = \"assertive\"\nsubject = \"issue\"\ndescription = \"{long}\"\n"
        ));
    }
    let ontology: OntologyV1 = toml::from_str(&toml).unwrap();
    ontology.into_policies()
}

#[test]
fn the_general_extractor_is_warned_when_its_declarations_pass_the_budget() {
    let policies = declaration(false);
    assert!(!policies.reads_documents());
    let added = report_added_prompt_size(
        "debates",
        &render_declared_types(&policies),
        &phase1_schema_for(&policies),
    );
    assert!(added > MAX_ADDED_PROMPT_CHARS, "{added}");
    let warned = warnings_building(&policies);
    assert!(warned.contains(OVER_BUDGET), "{warned}");
}

#[test]
fn the_document_reader_is_not_warned_about_a_prompt_it_never_sends() {
    let policies = declaration(true);
    assert!(policies.reads_documents());
    let warned = warnings_building(&policies);
    assert!(!warned.contains(OVER_BUDGET), "{warned}");
}
