// `acquired` is pub(crate): a door outside the defining crate does not exist.
use corpus_index::index::Evidence;
use kernel_types::Custody;

fn main() {
    let _ = Evidence::acquired("the text", Custody::Personal, 0.9);
}
// ported from commonwealth-ai shared/crates/corpus-index/tests/ui/evidence_acquired_is_crate_private.rs@4b029d3d0
