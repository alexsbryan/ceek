// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/kernel-types/src/lib.rs@4b029d3d0
//! The neutral kernel slice the DR loop reaches: custody and the verdict.
//!
//! Campaign record (cec-s1-1-dr-loop; PORT_INVENTORY's reached slices,
//! "`types`, `egress`, `Custody`; `kernel-types` verdicts"): upstream this
//! file is the kernel crate root over fifteen modules. dr-core may name no
//! path crate but the protocol and the wire (quality/ROLES.toml), so the
//! slice lands here as modules, lifted whole: `custody.rs` (the loop's
//! `Custody`, re-exported by `types::custody` upstream) and `judgement.rs`
//! (the four-way `Verdict` that `deep_research::icd` re-exports). The other
//! thirteen modules and their re-export lines are the named cut — nothing
//! the loop reaches; their absence here is the record. The module and
//! re-export lines below are upstream's (the re-export lists in this
//! workspace's rustfmt order).

pub mod custody;
pub mod judgement;

pub use custody::{join_custody, Custody};
pub use judgement::{
    honesty_footer, is_absent_marker, render_rows, Freshness, Judgement, Reason, Verdict,
};
