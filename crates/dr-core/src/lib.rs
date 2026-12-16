// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/lib.rs@4b029d3d0
//! The DR core: the loop, the gate, the report and the run directory. It
//! links no U crate; its corpus reads are the protocol client's.
//!
//! Campaign record (cec-s1-1-dr-loop): upstream lib.rs is a ~60-module
//! record over the whole daemon core; this file is the record of the
//! modules the row has landed, with their upstream declaration lines. The
//! slices the loop reaches from other upstream crates (the host kit's
//! RunLock, the kernel's custody and verdict) land as modules here, not as
//! crates: dr-core may name no path crate but the protocol and the wire
//! (quality/ROLES.toml). Each such module carries its upstream crate root
//! as its record.

pub use corpus_protocol::{Layer, NotBuilt};

// The DR loop — `sovereign-core/src/deep_research/`, the controller and its
// submodules (`launch` and `port`, the live port, are cut; see mod.rs).
//
// Campaign seam: the controller keeps upstream's lint regime (its
// submodules name theirs at their declarations in mod.rs). mod.rs continues
// doc list items unindented, discards its best-effort cleanups, builds a
// few `vec!` literals it only iterates, and carries one private helper
// (`Controller::journal_path`) upstream never calls. As attributes here
// they reach the submodules too.
#[allow(
    dead_code,
    clippy::doc_lazy_continuation,
    clippy::let_underscore_must_use,
    clippy::useless_vec
)]
pub mod deep_research;

// The reached slices of other upstream crates, as modules.
//
// Campaign seam: the lifted files keep upstream's lint regime (see the
// note in `deep_research`'s record). `host_kit` discards a best-effort
// unlink; `judgement.rs`'s `label` matches one variant and folds the rest.
#[allow(clippy::let_underscore_must_use)]
pub mod host_kit;
#[allow(clippy::wildcard_enum_match_arm)]
pub mod kernel_types;

pub mod runtime;

// The gate's judge reaches two upstream sovereign-core root modules: the
// claim-class classifier (the specifics scan's factual test) and the router
// axis maths it scores with. Both land whole.
pub mod claim_class_classifier;
pub mod router_axis;

// Campaign seam: the gate's judge names the contract crate by its upstream
// path (`sovereign_contracts::types::GateCallMechanism`, in product code and
// in fn-local test imports). Here the contract slice is this crate's own
// `types`/`error`/... modules, so the crate answers to that name; the lifted
// files keep their paths.
extern crate self as sovereign_contracts;

// The contract slice the loop reaches (PORT_INVENTORY's landing order).
// Upstream sovereign-core re-exports these from sovereign-contracts
// (`pub use sovereign_contracts::{error, slot_policy, traits, types, ..}`,
// `pub use sovereign_contracts::egress`) and the OICP vocabulary from
// oicp-types (`pub use oicp_types as oicp`); here each is a module, carved
// to the reached slice with the cut named in the file. `time` is upstream
// sovereign-core's own module over the `sovereign-time` leaf.
//
// Lint seams, as above: `egress`'s module doc continues a list item
// unindented; the contract `Error`'s narrowing to `InferenceError` folds the
// daemon-only variants in one arm (upstream says why, at the arm); the slot
// policy's table test spells its row type inline. Upstream's workspace warns
// or allows these; this one denies them.
#[allow(clippy::doc_lazy_continuation)]
pub mod egress;
#[allow(clippy::wildcard_enum_match_arm)]
pub mod error;
pub mod oicp;
#[allow(clippy::type_complexity)]
pub mod slot_policy;
pub mod sovereign_time;
pub mod time;
pub mod traits;
pub mod types;

pub use error::{Error, Result};

// The daemon's wire shapes, at `daemon_wire` (upstream sovereign-core
// lib.rs: `pub use sovereign_contracts::daemon_wire;`). The run dir's live
// view names `sovereign_contracts::daemon_wire::Research*`; here the
// research family is the dr-wire crate, re-exported at the same path.
pub use dr_wire as daemon_wire;
