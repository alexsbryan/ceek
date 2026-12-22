//! Typed statement checking only. Free prose has no judge in this workspace.
#![forbid(unsafe_code)]
#![no_std]
extern crate alloc;

use alloc::string::ToString;
use corpus_protocol::{
    Citation, CitationCheck, Fact, Passage, Read, SemanticSupport, Verification,
};

pub mod sentences;

pub fn check(snapshot: &impl Read, claim: &Fact, pin: &Citation, assess: bool) -> Verification {
    let passage = match snapshot.reopen(pin) {
        Ok(p) => p,
        Err(e) => {
            return Verification {
                citation: CitationCheck::Invalid(e.to_string()),
                support: SemanticSupport::Unassessed,
            };
        }
    };
    Verification {
        citation: CitationCheck::Reopened,
        support: if assess {
            support(&passage, claim)
        } else {
            SemanticSupport::Unassessed
        },
    }
}

pub fn support(passage: &Passage, claim: &Fact) -> SemanticSupport {
    // The model picked both the field and its value. Reopening that pair
    // verifies the citation, but supplies no independent semantic judgment.
    if passage.model_reader.is_some() {
        SemanticSupport::Unknown
    } else if passage.facts.contains(claim) {
        SemanticSupport::Supported
    } else if passage.single_valued.contains(&claim.field)
        && passage
            .facts
            .iter()
            .any(|f| f.field == claim.field && f.subject == claim.subject)
    {
        SemanticSupport::Contradicted
    } else {
        SemanticSupport::Unknown
    }
}
