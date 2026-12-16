// A Judgement is not a mutable accumulator: its verdict cannot be
// reassigned after the fact. nc-10-judgement red #5.
use kernel_types::{Judgement, Reason, Verdict};

fn main() {
    let mut j = Judgement::failed("drift", Reason::literal("two claims contradicted"));
    j.verdict = Verdict::Passed;
}
// ported from commonwealth-ai shared/crates/kernel-types/tests/ui/judgement_verdict_is_not_assignable.rs@4b029d3d0
