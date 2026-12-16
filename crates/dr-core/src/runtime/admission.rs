// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/runtime/admission.rs@4b029d3d0
//! The turn's ADMISSION — "this host already accepted this turn".
//!
//! # The measurement this exists for
//!
//! `sovereign-inference`'s model-slot queue sheds a caller whose predicted
//! wait exceeds the bound, and the decision was priority-blind: it could not
//! tell a fresh request from the fourth judge call of a turn the daemon had
//! already admitted, routed, retrieved for, drafted, and was now verifying.
//! Measured on this host 2026-09-04/05 (note `d6e13797`), 32 chat turns under
//! one concurrent `chat ask`: **every `judge_failed_open` exit (5 of 5) was
//! `queue_shed` with zero judging calls answered**, and five further turns
//! died whole at the DRAFT with `host busy: ~30000 ms predicted wait at queue
//! position 1`.
//!
//! Refusing the tail of already-accepted work sheds no load — the retrieval,
//! the prefill and the draft are already paid for. It converts a slow turn
//! into a failed one. Retrying at the gate is not a fix either: the
//! `grounding-footguns` worker measured an immediate retry shed again, and a
//! hint-honouring one adds 30 s per call to a 40-70 s turn.
//!
//! # The token is the turn's foreground lease
//!
//! `1426177dd` already established the noun: a turn is FOREGROUND for its
//! whole life, and holds a `corpus_engine_yield::ForegroundLease` so background
//! work parks for the entire turn. That lease IS the admission fact — the
//! daemon saying "a person is waiting on this, I accepted it". No second
//! priority concept is minted here; in particular this is NOT
//! `sovereign_inference::selector::BackendEntry::priority`, which ranks which
//! BACKEND to prefer and says nothing about whether a request is new load
//! (ARCH §10.6, checked before writing this).
//!
//! [`AdmittedTurn`] is that lease plus an id, in one object with one
//! lifetime: the token cannot outlive the turn that earned it, because
//! dropping it drops the lease.
//!
//! # Why ambient rather than threaded
//!
//! The same argument `stage_ledger.rs` makes in this directory, and for the
//! same call path: an admission parameter threaded through the router, the
//! handlers, `gate_answer` → `gate_answer_inner` → the ladder is a signature
//! change on dozens of functions for a value none of them read. It is
//! installed once per turn by the code that owns the turn, and read at the
//! two funnels that BUILD the calls the measurement showed shedding.
//!
//! **The honest limit on it, stated rather than discovered.** A task-local
//! does not cross `tokio::spawn`, so `streaming.rs` re-installs it inside the
//! spawned turn body exactly as it re-installs the stage ledger. And the
//! ambient value is only ever read at:
//!
//!  * [`stamp`] in `grounding::call_census::gate_call` — the gate's own
//!    documented single funnel, so every judge, extraction, scan, citation,
//!    retry, rewrite and surgery call the ladder makes carries it; and
//!  * the draft in `streaming.rs`, which is the other class that died.
//!
//! A model call built anywhere else is UNSTAMPED and keeps today's shed
//! behaviour. That is a named coverage boundary, not an oversight: those
//! calls were not the ones the measurement showed dying, and a stamp added
//! without a measurement behind it is a policy change nobody priced.
//!
//! # What it is allowed to do
//!
//! Exactly one thing: let the queue park a continuation instead of refusing
//! it. It changes no verdict, no threshold, no route and no prompt.
//!
//! Campaign record, carved (cec-s1-1-dr-loop; PORT_INVENTORY's "The gate's
//! judge"): the judge's call funnel (`grounding::call_census::gate_call`)
//! stamps each request with the ambient admission, so the task-local, `scope`,
//! `current`, `stamp`, `stamped` and the three tests land verbatim. Cut:
//! `AdmittedTurn` (its struct and `open`/`token`), which opens a turn from the
//! daemon corpus engine's foreground lease (`corpus_index::source::
//! CorpusReadPort`, `corpus_engine_yield::ForegroundLease` — the U's store and
//! its yield signal) and the `std::sync::Arc` import only it used. The loop's
//! host installs a token through `scope`.

use std::future::Future;

use crate::types::{CompletionRequest, TurnAdmission};

tokio::task_local! {
    /// The turn's admission token, installed by [`scope`].
    static ADMITTED_TURN: TurnAdmission;
}

/// Run `fut` with `token` installed as the ambient admission.
///
/// `None` is a plain passthrough, so an unadmitted turn costs nothing and
/// behaves exactly as it did before.
pub(crate) async fn scope<F: Future>(token: Option<TurnAdmission>, fut: F) -> F::Output {
    match token {
        Some(t) => ADMITTED_TURN.scope(t, fut).await,
        None => fut.await,
    }
}

/// The ambient admission, if this task is running inside an admitted turn.
pub(crate) fn current() -> Option<TurnAdmission> {
    ADMITTED_TURN.try_with(Clone::clone).ok()
}

/// Stamp a request with the ambient admission, in place.
///
/// A request that already carries one is left alone: the caller knows
/// something this function does not.
pub(crate) fn stamp(req: &mut CompletionRequest) {
    if req.admission.is_none() {
        req.admission = current();
    }
}

/// Stamp a BORROWED request, returning an owned copy only when there is
/// something to stamp.
///
/// The clone is why this returns an `Option` rather than a `Cow`-shaped
/// convenience: on an unadmitted call — every background call, every test —
/// the funnel must not copy a 30 KB prompt to add nothing.
pub(crate) fn stamped(req: &CompletionRequest) -> Option<CompletionRequest> {
    if req.admission.is_some() {
        return None;
    }
    let token = current()?;
    let mut owned = req.clone();
    owned.admission = Some(token);
    Some(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn outside_a_turn_there_is_no_admission() {
        assert!(current().is_none());
        let mut r = CompletionRequest::new("x");
        stamp(&mut r);
        assert!(r.admission.is_none(), "a bare request is fresh load");
        assert!(
            stamped(&CompletionRequest::new("x")).is_none(),
            "nothing to stamp means no clone"
        );
    }

    #[tokio::test]
    async fn inside_a_turn_every_call_carries_the_same_token() {
        let token = TurnAdmission::new("turn-1");
        scope(Some(token.clone()), async {
            let a = stamped(&CompletionRequest::new("judge")).expect("stamped");
            let mut b = CompletionRequest::new("draft");
            stamp(&mut b);
            assert_eq!(a.admission.as_ref(), Some(&token));
            assert_eq!(b.admission.as_ref(), Some(&token));
        })
        .await;
        assert!(current().is_none(), "the scope closes with the turn");
    }

    /// A token the caller set explicitly is never overwritten — the ambient
    /// is a default, not an authority.
    #[tokio::test]
    async fn an_explicit_token_survives_the_ambient_one() {
        let mine = TurnAdmission::new("mine");
        scope(Some(TurnAdmission::new("ambient")), async {
            let mut r = CompletionRequest::new("x");
            r.admission = Some(mine.clone());
            stamp(&mut r);
            assert_eq!(r.admission.as_ref(), Some(&mine));
            assert!(stamped(&r).is_none());
        })
        .await;
    }
}
