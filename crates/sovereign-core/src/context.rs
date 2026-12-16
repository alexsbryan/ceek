// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai svrn/crates/sovereign-core/src/context.rs@4b029d3d0 (lines 1-100)
//! Campaign record (port-corpus-routes): the caller's corpus scope only —
//! [`PrincipalScope`] and [`empty_ceiling_reason`], which the OICP read
//! surface decides with (ceek-serve's `oicp_evidence::readable_corpora`).
//! Upstream's `build_context` and the rest of this file build a turn's
//! conversation context over the state store; the turn runtime is not
//! lifted (docs/LIFT_PLAN.md §0), so neither are they.

use crate::traits::PrincipalResolver;

/// How a turn's caller was resolved — the input [`build_context`] turns into
/// the conversation's corpus ceiling.
///
/// # Why three arms and not `Option<&str>`
///
/// `None` used to carry two different facts — "this host has no tenancy" and
/// "a resolver is wired but could not name this caller" — and BOTH were
/// permissive, so the second read as *all corpora eligible*. They are not the
/// same fact and they must not resolve the same way: a host with no tenancy is
/// a declared single-user host, while an unattributable caller is an absence,
/// and absence refuses (ARCH principle 6 — never silently substitute; an
/// `Err`-shaped state is not a success-shaped value).
///
/// The daemon and the desktop reach retrieval through the same `Runtime`, so
/// the distinction is structural here rather than a rule each host remembers
/// (ARCH principle 10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrincipalScope {
    /// No `PrincipalResolver` is wired on this host. Single-user: every corpus
    /// is visible and the ceiling is absent, bit-identical to the behaviour
    /// before tenancy existed.
    Unscoped,
    /// A resolver is wired and attributed this conversation to a principal.
    /// Only `Org` corpora and this principal's own `Private` corpora are
    /// visible; the ceiling is `Some`.
    Resolved(String),
    /// [`Self::Resolved`], with the host's corpus grant: only the named
    /// corpora are visible, and an empty grant shows nothing. A keyed on-prem
    /// daemon resolves here (`[retrieval] corpora`).
    Granted {
        /// The attributed principal.
        principal: String,
        /// The corpus ids this caller may retrieve from.
        corpora: Vec<String>,
    },
    /// A resolver is wired and could NOT attribute this conversation. The
    /// ceiling is EMPTY — nothing is visible. Absence refuses.
    Unresolved,
}

impl PrincipalScope {
    /// The principal, when the caller was attributed.
    pub fn principal(&self) -> Option<&str> {
        match self {
            Self::Resolved(p) | Self::Granted { principal: p, .. } => Some(p.as_str()),
            Self::Unscoped | Self::Unresolved => None,
        }
    }

    /// Whether this caller's corpus grant admits `corpus_id` — the one
    /// intersection both the turn's ceiling and the seed check read.
    pub fn admits(&self, corpus_id: &str) -> bool {
        match self {
            Self::Granted { corpora, .. } => corpora.iter().any(|c| c == corpus_id),
            Self::Unresolved => false,
            Self::Unscoped | Self::Resolved(_) => true,
        }
    }

    /// A resolver's answer for a conversation it named.
    pub fn resolved(p: impl Into<String>) -> Self {
        Self::Resolved(p.into())
    }

    /// Resolve a caller from the host's optional resolver. No resolver is
    /// [`Self::Unscoped`] (a declared single-user host); a resolver that cannot
    /// name the conversation is [`Self::Unresolved`], which refuses.
    pub fn from_resolver(resolver: Option<&dyn PrincipalResolver>, conversation_id: &str) -> Self {
        match resolver {
            None => Self::Unscoped,
            Some(r) => match (r.principal_for(conversation_id), r.corpus_grant()) {
                (Some(principal), Some(corpora)) => Self::Granted { principal, corpora },
                (Some(p), None) => Self::Resolved(p),
                (None, _) => Self::Unresolved,
            },
        }
    }
}

/// Why a resolved ceiling holds no corpus, for the turn that would otherwise
/// search nothing in silence. `registered` is the registry's row count, `None`
/// when it was not read (an unresolved caller) or could not be.
pub fn empty_ceiling_reason(scope: &PrincipalScope, registered: Option<usize>) -> &'static str {
    match (scope, registered) {
        (PrincipalScope::Unresolved, _) => "the caller could not be attributed",
        (_, None) => "the corpus registry could not be read",
        (_, Some(0)) => "the corpus registry holds no corpus",
        (_, Some(_)) => "no registered corpus is visible to this caller",
    }
}
