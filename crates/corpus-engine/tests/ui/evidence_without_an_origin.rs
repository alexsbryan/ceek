// An Evidence with no Origin. `nc-thesis` illegal construction #1.
use corpus_engine::{Custody, Evidence};

fn main() {
    let _ = Evidence {
        content: "the text".to_string(),
        custody: Custody::Personal,
        score: 0.9,
    };
}
// ported from commonwealth-ai ingest/crates/corpus-engine/tests/ui/evidence_without_an_origin.rs@4b029d3d0
