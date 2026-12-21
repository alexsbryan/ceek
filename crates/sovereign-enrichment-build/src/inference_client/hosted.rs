// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the host's owner wrote about a model server: the key to send it and
//! the custody they release to it. Not upstream: a hosted model was the
//! daemon's business there; ceek has no daemon, so its models file names the
//! server directly (`ceek-enrich`'s `full_install`, the one writer here).
//!
//! The table is keyed by the server's base URL, so a key reaches only the
//! server it was written beside: a client built for another URL in the same
//! process (a local research model next to a hosted reader) carries none. A
//! [`super::DaemonInferenceClient`] reads its row when it is built and when
//! its embed URL is set, so every verb that builds one sends the same key and
//! faces the same gate with nothing threaded through it.

use sovereign_contracts::egress::ConsentGrant;
use sovereign_contracts::types::Custody;
use std::sync::RwLock;

/// One server's row.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Hosted {
    /// Sent as `Authorization: Bearer`. Never logged or printed.
    pub api_key: Option<String>,
    /// The most restrictive custody released to this server; `None` releases
    /// nothing (the gate's default-deny).
    pub consent: Option<Custody>,
}

// The key is never in a debug line.
impl std::fmt::Debug for Hosted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hosted")
            .field("api_key", &self.api_key.as_ref().map(|_| "<set>"))
            .field("consent", &self.consent)
            .finish()
    }
}

static TABLE: RwLock<Vec<(String, Hosted)>> = RwLock::new(Vec::new());

/// A base URL as the table keys it: no trailing slash and no `/v1`, so the
/// chat base (`…/v1`) and the embed base (written without) of one server meet.
fn key(base_url: &str) -> String {
    let b = base_url.trim().trim_end_matches('/');
    b.strip_suffix("/v1")
        .unwrap_or(b)
        .trim_end_matches('/')
        .to_string()
}

/// Record what the owner wrote for the server at `base_url`, replacing an
/// earlier row for it.
pub fn register(base_url: &str, hosted: Hosted) {
    let k = key(base_url);
    let mut table = TABLE.write().unwrap_or_else(|e| e.into_inner());
    table.retain(|(b, _)| *b != k);
    table.push((k, hosted));
}

/// The row for the server at `base_url`, if its owner wrote one.
pub(super) fn lookup(base_url: &str) -> Option<Hosted> {
    let k = key(base_url);
    TABLE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(b, _)| *b == k)
        .map(|(_, h)| h.clone())
}

/// Whether the server at `base_url` is on this machine, by the test the
/// client's own gate uses: such a server needs neither a key nor consent.
pub fn on_this_machine(base_url: &str) -> bool {
    oicp_client::endpoint_is_loopback(base_url)
}

/// The grant a row's `consent` stands for. Its run id says where it came
/// from, since no run granted it: the owner did, in the models file.
pub(super) fn grant(floor: Custody) -> ConsentGrant {
    ConsentGrant {
        run_id: "models-file".to_string(),
        granted_at_unix: chrono::Utc::now().timestamp(),
        release_floor: floor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_found_by_its_server_with_or_without_v1_and_by_no_other() {
        register(
            "https://hosted-a.example/api/",
            Hosted {
                api_key: Some("k".into()),
                consent: Some(Custody::Personal),
            },
        );
        let found = lookup("https://hosted-a.example/api/v1").expect("the chat base's row");
        assert_eq!(found.api_key.as_deref(), Some("k"));
        assert_eq!(lookup("https://hosted-a.example/api"), Some(found));
        assert_eq!(lookup("https://hosted-a.example"), None);
        assert_eq!(lookup("http://127.0.0.1:8080"), None);
    }

    #[test]
    fn the_key_is_not_in_the_debug_line() {
        let h = Hosted {
            api_key: Some("sk-secret".into()),
            consent: None,
        };
        assert!(!format!("{h:?}").contains("sk-secret"));
    }
}
