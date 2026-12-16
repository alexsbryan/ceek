// SPDX-License-Identifier: AGPL-3.0-or-later
//! OICP v0.8 §2.23 (`evidence:served`, `ingest:served`): where each model
//! call a request makes is served, one decider for every route.
//!
//! Every model endpoint this host holds carries a [`Declared`] locus: what
//! the host's configuration says of it, never what its address suggests (a
//! loopback address is not proof of local: the service there may forward).
//! A route names the slots it may call ([`Slot`]) before it calls any, and
//! [`admit`] refuses a `local_only` request when one of them is not on this
//! machine (`not served on this machine`) or is not declared at all (`locus
//! not declared`), by the judge's own rule
//! ([`ServingLocus::on_this_machine`]). A request with no envelope is served
//! as before. Each call is counted where it is made ([`called`]) in the
//! request's ledger ([`scoped`]), and each reply names what the ledger holds
//! ([`so_far`]): a route that made no model call says `served: []`.
//! corpus-engine-core's own.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Mutex;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use dr_core::traits::ServingLocus;
use oicp_types::evidence::{reasons, Locus, LocusRefusal, PrivacyEnvelope, ServedSlot};
use oicp_types::requirements::ShardingPrivacy;

/// The slots, as the wire names them.
pub const EMBED: &str = "embed";
pub const RERANK: &str = "rerank";
pub const CHECKER: &str = "checker";
pub const PROVE: &str = "judge/prove";
pub const FALSIFY: &str = "judge/falsify";
pub const CONSULT_CHEAP: &str = "consult/cheap";
pub const CONSULT_READER: &str = "consult/reader";
pub const CONSULT_SECOND: &str = "consult/second";
pub const ENRICH: &str = "enrich";

/// The configuration variable that declares the model service's locus (the
/// service at `SOVEREIGN_DAEMON_URL`): `on_this_machine`, `another_machine`
/// or `third_party`.
pub const MODEL_LOCUS_ENV: &str = "CEEK_SERVE_MODEL_LOCUS";

/// What this host's configuration says of where one model endpoint serves:
/// a locus, or nothing. Nothing undeclared is local.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Declared(pub Option<ServingLocus>);

impl Declared {
    /// No declaration.
    pub const UNDECLARED: Declared = Declared(None);

    /// Declared at `locus`.
    pub fn is(locus: ServingLocus) -> Self {
        Declared(Some(locus))
    }

    /// The locus on the wire.
    pub fn locus(self) -> Locus {
        match self.0 {
            None => Locus::Undeclared,
            Some(ServingLocus::OwnWeights) => Locus::OwnWeights,
            Some(ServingLocus::ForwardsOnBox) => Locus::OnThisMachine,
            Some(ServingLocus::ForwardsOffBox) => Locus::AnotherMachine,
            Some(ServingLocus::ForwardsToThirdParty) => Locus::ThirdParty,
        }
    }

    /// The declaration `value` makes, in configuration variable `var`, of
    /// the endpoint at `url`. Unset or empty is [`Declared::UNDECLARED`].
    /// `Err` refuses the host's start: a value that names no locus, or
    /// `on_this_machine` for an address off loopback, which no service
    /// there can be. The reader is oicp-client's
    /// ([`oicp_client::declared_locus`]), the one the DR's launch reads its
    /// model service's declaration with (cec-p1-locus).
    pub fn read(var: &str, value: Option<&str>, url: &str) -> Result<Declared, String> {
        oicp_client::declared_locus(var, value, url)
            .map(|locus| Declared(locus.map(sovereign_core::dr_provider::locus)))
    }

    /// [`Declared::read`] of the environment's `var`.
    pub fn from_env(var: &str, url: &str) -> Result<Declared, String> {
        Self::read(var, std::env::var(var).ok().as_deref(), url)
    }

    /// Why a `local_only` call to this endpoint is refused, if it is.
    fn refusal(self) -> Option<&'static str> {
        match self.0 {
            None => Some(reasons::LOCUS_NOT_DECLARED),
            Some(locus) => {
                (!locus.on_this_machine()).then_some(reasons::NOT_SERVED_ON_THIS_MACHINE)
            }
        }
    }
}

/// One slot a route may call: its name on the wire, the model it names, and
/// where its endpoint serves, as the endpoint that serves it declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub name: &'static str,
    pub model: String,
    pub declared: Declared,
}

impl Slot {
    pub fn new(name: &'static str, model: impl Into<String>, declared: Declared) -> Self {
        Slot {
            name,
            model: model.into(),
            declared,
        }
    }

    fn wire(&self, calls: Option<u64>) -> ServedSlot {
        ServedSlot {
            slot: self.name.to_string(),
            model: self.model.clone(),
            locus: self.declared.locus(),
            calls,
        }
    }
}

/// One request's route and the calls it made, by slot.
#[derive(Default)]
struct Ledger {
    route: Vec<Slot>,
    calls: BTreeMap<&'static str, u64>,
}

tokio::task_local! {
    static LEDGER: Mutex<Ledger>;
}

/// `f` with a ledger of its own: the one scope [`admit`], [`called`] and
/// [`so_far`] read for a request. Every call the request makes is made on
/// its task, so it is counted here.
pub async fn scoped<F: Future>(f: F) -> F::Output {
    LEDGER.scope(Mutex::new(Ledger::default()), f).await
}

/// Admit a request whose route may call `route`'s slots, before any model
/// call: a `local_only` envelope with a slot not on this machine, or not
/// declared, is refused, `422` naming the slot, its model and its locus.
/// No envelope, or `mesh_allowed`, is served wherever the configuration
/// sends it, and the reply says where. The route is kept for the reply.
// The refusal is the route's whole response, returned as each route returns
// its own refusals.
#[allow(clippy::result_large_err)]
pub fn admit(route: Vec<Slot>, envelope: Option<&PrivacyEnvelope>) -> Result<(), Response> {
    let local_only = envelope.is_some_and(|e| e.sharding() == ShardingPrivacy::LocalOnly);
    let refused = route
        .iter()
        .filter(|_| local_only)
        .find_map(|s| s.declared.refusal().map(|why| (s, why)));
    if let Some((slot, why)) = refused {
        tracing::info!(
            slot = slot.name,
            model = %slot.model,
            locus = ?slot.declared.locus(),
            reason = why,
            "served: a local_only request refused before any model call"
        );
        let body = LocusRefusal {
            error: why.to_string(),
            slot: slot.name.to_string(),
            model: slot.model.clone(),
            locus: slot.declared.locus(),
        };
        return Err((StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response());
    }
    match LEDGER.try_with(|l| l.lock().expect("the ledger is never poisoned").route = route) {
        // Outside a request's scope (a unit test) there is no reply to name.
        Ok(()) | Err(_) => Ok(()),
    }
}

/// One model call at `slot`, counted in the request's ledger. Outside a
/// request (a background index, a bench) there is none, and nothing is
/// counted.
pub fn called(slot: &'static str) {
    let counted = LEDGER.try_with(|l| {
        *l.lock()
            .expect("the ledger is never poisoned")
            .calls
            .entry(slot)
            .or_default() += 1;
    });
    if counted.is_err() {
        tracing::trace!(slot, "served: a call outside any request, not counted");
    }
}

/// What the request's calls were served by so far: each slot called, in
/// its route's order, with its model, its locus and its count; `[]` when
/// none was called; `None` outside a request's scope. A slot called that
/// its route did not name is named all the same, its locus `undeclared`.
pub fn so_far() -> Option<Vec<ServedSlot>> {
    LEDGER
        .try_with(|l| {
            let l = l.lock().expect("the ledger is never poisoned");
            let mut served: Vec<ServedSlot> = l
                .route
                .iter()
                .filter_map(|s| l.calls.get(s.name).map(|n| s.wire(Some(*n))))
                .collect();
            for (name, n) in &l.calls {
                if !l.route.iter().any(|s| s.name == *name) {
                    tracing::error!(
                        slot = name,
                        "served: a call at a slot its route did not name"
                    );
                    served.push(Slot::new(name, "not named", Declared::UNDECLARED).wire(Some(*n)));
                }
            }
            served
        })
        .ok()
}

/// The model the host's in-process service embeds with: the space it
/// publishes, else the service's own name for it.
fn embed_model(state: &crate::state::AppState) -> String {
    let serving = &state.inner.serving;
    serving
        .embed_model
        .as_ref()
        .map(|m| m.model_id.clone())
        .or_else(|| serving.local_inference.as_ref().map(|l| l.embed_model_id()))
        .unwrap_or_else(|| "no local inference".to_string())
}

/// The embed slot: the in-process service's embedder, served where the
/// host's model service is ([`crate::state::serving::ServingSeed::locus`]).
pub fn embed(state: &crate::state::AppState) -> Slot {
    Slot::new(EMBED, embed_model(state), state.inner.serving.locus)
}

/// The rerank slot: the in-process service's reranker, where it serves.
pub fn rerank(state: &crate::state::AppState) -> Slot {
    let model = state
        .inner
        .serving
        .local_inference
        .as_ref()
        .and_then(|l| {
            l.resident_slots()
                .into_iter()
                .find(|s| s.role == "rerank")
                .map(|s| s.model_id)
        })
        .unwrap_or_else(|| "no rerank slot".to_string());
    Slot::new(RERANK, model, state.inner.serving.locus)
}

/// An install's route: its texts and sentences embedded and its recipe's
/// enrichment asked, both through the corpus engine's one provider, which
/// `main.rs` composes over the model service with the embed model as its
/// one model.
pub fn install(state: &crate::state::AppState) -> Vec<Slot> {
    let model = embed_model(state);
    let locus = state.inner.serving.locus;
    vec![
        Slot::new(EMBED, model.clone(), locus),
        Slot::new(ENRICH, model, locus),
    ]
}

/// `route`'s slots as an install's progress names them: where its calls go,
/// not a count (the engine does not count its calls per install).
pub fn slots(route: &[Slot]) -> Vec<ServedSlot> {
    route.iter().map(|s| s.wire(None)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A declaration is configuration: unset is undeclared whatever the
    /// address, `on_this_machine` off loopback refuses the start, and a
    /// loopback address declared elsewhere is taken at its word (the
    /// service there may forward).
    #[test]
    fn a_locus_is_declared_never_read_off_an_address() {
        let var = MODEL_LOCUS_ENV;
        let here = "http://127.0.0.1:9741";
        let there = "http://192.168.1.20:9741";
        assert_eq!(Declared::read(var, None, here), Ok(Declared::UNDECLARED));
        assert_eq!(
            Declared::read(var, Some(" "), there),
            Ok(Declared::UNDECLARED)
        );
        assert_eq!(
            Declared::read(var, Some("on_this_machine"), here),
            Ok(Declared::is(ServingLocus::ForwardsOnBox))
        );
        assert_eq!(
            Declared::read(var, Some("third_party"), here),
            Ok(Declared::is(ServingLocus::ForwardsToThirdParty))
        );
        assert_eq!(
            Declared::read(var, Some("another_machine"), there),
            Ok(Declared::is(ServingLocus::ForwardsOffBox))
        );
        let off = Declared::read(var, Some("on_this_machine"), there).unwrap_err();
        assert!(off.contains("off loopback"), "{off}");
        for value in ["own_weights", "undeclared", "local"] {
            assert!(Declared::read(var, Some(value), here).is_err(), "{value}");
        }
    }

    /// The judge's rule decides: own weights and a process on this machine
    /// are admitted under `local_only`; another machine, a third party and
    /// no declaration are refused, each by its reason.
    #[test]
    fn local_only_admits_what_the_judge_rule_calls_local() {
        let local_only = PrivacyEnvelope::local_only();
        for (declared, refused) in [
            (Declared::is(ServingLocus::OwnWeights), None),
            (Declared::is(ServingLocus::ForwardsOnBox), None),
            (
                Declared::is(ServingLocus::ForwardsOffBox),
                Some(reasons::NOT_SERVED_ON_THIS_MACHINE),
            ),
            (
                Declared::is(ServingLocus::ForwardsToThirdParty),
                Some(reasons::NOT_SERVED_ON_THIS_MACHINE),
            ),
            (Declared::UNDECLARED, Some(reasons::LOCUS_NOT_DECLARED)),
        ] {
            assert_eq!(declared.refusal(), refused, "{declared:?}");
            let route = vec![Slot::new(CHECKER, "m", declared)];
            assert_eq!(
                admit(route.clone(), Some(&local_only)).is_err(),
                refused.is_some()
            );
            assert!(
                admit(route.clone(), None).is_ok(),
                "no envelope: served as before"
            );
            let mesh = PrivacyEnvelope {
                privacy: Some(oicp_types::requirements::PrivacyRequirements {
                    sharding: ShardingPrivacy::MeshAllowed,
                }),
            };
            assert!(
                admit(route, Some(&mesh)).is_ok(),
                "mesh_allowed is not checked"
            );
        }
    }

    /// The ledger counts by slot, reports in route order, names an
    /// unrouted slot rather than dropping it, and is absent outside a
    /// request.
    #[tokio::test]
    async fn the_ledger_names_each_slot_called() {
        assert_eq!(so_far(), None);
        let served = scoped(async {
            assert_eq!(so_far(), Some(Vec::new()));
            let route = vec![
                Slot::new(EMBED, "e", Declared::is(ServingLocus::OwnWeights)),
                Slot::new(CHECKER, "c", Declared::UNDECLARED),
                Slot::new(RERANK, "r", Declared::UNDECLARED),
            ];
            admit(route, None).unwrap();
            called(CHECKER);
            called(EMBED);
            called(CHECKER);
            called(ENRICH);
            so_far()
        })
        .await
        .unwrap();
        let named: Vec<(&str, &str, Locus, Option<u64>)> = served
            .iter()
            .map(|s| (s.slot.as_str(), s.model.as_str(), s.locus, s.calls))
            .collect();
        assert_eq!(
            named,
            [
                (EMBED, "e", Locus::OwnWeights, Some(1)),
                (CHECKER, "c", Locus::Undeclared, Some(2)),
                (ENRICH, "not named", Locus::Undeclared, Some(1)),
            ]
        );
    }
}
