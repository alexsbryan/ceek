// SPDX-License-Identifier: AGPL-3.0-or-later
//! Where an HTTP forwarder's turns run, as its configuration declares it
//! (cec-p1-locus, cec-p1-contract ruling 3): the one reader of a locus
//! declaration, for ceek-serve's endpoints and the DR's launch alike, and the
//! declaration a [`RemoteApiProvider`] answers
//! [`InferenceProvider::serving_locus`] with.
//!
//! Nothing undeclared is local. A provider no declaration reaches answers
//! `None`, whatever its address: a loopback address is not proof of local,
//! since the service there may forward. corpus-engine-core's own.

#[cfg(doc)]
use sovereign_contracts::traits::InferenceProvider;
use sovereign_contracts::traits::ServingLocus;

use crate::RemoteApiProvider;

/// The declaration `value` makes, in configuration variable `var`, of the
/// endpoint at `url`: `on_this_machine`, `another_machine` or `third_party`.
/// Unset or empty is `Ok(None)`, undeclared. `Err` refuses the start: a value
/// that names no locus, or `on_this_machine` for an address off loopback
/// ([`crate::endpoint_is_loopback`], the one decider), which no service there
/// can be. A forwarder's far end is another process, so `own_weights` is
/// never its locus.
pub fn declared_locus(
    var: &str,
    value: Option<&str>,
    url: &str,
) -> Result<Option<ServingLocus>, String> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let locus = match value {
        "on_this_machine" => ServingLocus::ForwardsOnBox,
        "another_machine" => ServingLocus::ForwardsOffBox,
        "third_party" => ServingLocus::ForwardsToThirdParty,
        other => {
            return Err(format!(
                "{var}={other:?} names no locus: a model service is on_this_machine, \
                 another_machine or third_party"
            ))
        }
    };
    if locus == ServingLocus::ForwardsOnBox && !crate::endpoint_is_loopback(url) {
        return Err(format!(
            "{var}=on_this_machine for {url:?}, an address off loopback: a service there \
             is not on this machine"
        ));
    }
    Ok(Some(locus))
}

impl RemoteApiProvider {
    /// Answer [`InferenceProvider::serving_locus`] with `locus`, what this
    /// endpoint's configuration declares ([`declared_locus`]); `None` keeps
    /// it undeclared, the default.
    pub fn declaring(mut self, locus: Option<ServingLocus>) -> Self {
        self.declared_locus = locus;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sovereign_contracts::traits::InferenceProvider;

    /// A declaration is configuration: unset is undeclared whatever the
    /// address, `on_this_machine` off loopback refuses the start, and a
    /// loopback address declared elsewhere is taken at its word (the
    /// service there may forward).
    #[test]
    fn a_locus_is_declared_never_read_off_an_address() {
        let var = "X_LOCUS";
        let here = "http://127.0.0.1:9741";
        let there = "http://192.168.1.20:9741";
        assert_eq!(declared_locus(var, None, here), Ok(None));
        assert_eq!(declared_locus(var, Some(" "), there), Ok(None));
        assert_eq!(
            declared_locus(var, Some("on_this_machine"), here),
            Ok(Some(ServingLocus::ForwardsOnBox))
        );
        assert_eq!(
            declared_locus(var, Some("third_party"), here),
            Ok(Some(ServingLocus::ForwardsToThirdParty))
        );
        assert_eq!(
            declared_locus(var, Some("another_machine"), there),
            Ok(Some(ServingLocus::ForwardsOffBox))
        );
        let off = declared_locus(var, Some("on_this_machine"), there).unwrap_err();
        assert!(off.contains("off loopback"), "{off}");
        for value in ["own_weights", "undeclared", "local"] {
            assert!(declared_locus(var, Some(value), here).is_err(), "{value}");
        }
    }

    /// An HTTP forwarder is not in-process weights: undeclared, it answers
    /// `None`, on loopback as off it, and declared, what was declared.
    /// Failing input: the trait's `OwnWeights` default reaching a forwarder.
    #[test]
    fn a_forwarder_answers_its_declaration_and_undeclared_by_default() {
        for url in ["http://127.0.0.1:9741/v1", "http://192.168.1.20:9741/v1"] {
            let p = RemoteApiProvider::new(url, None, "m", 0);
            assert_eq!(p.serving_locus(), None, "{url}");
        }
        let p = RemoteApiProvider::new("http://127.0.0.1:9741/v1", None, "m", 0)
            .declaring(Some(ServingLocus::ForwardsOnBox));
        assert_eq!(p.serving_locus(), Some(ServingLocus::ForwardsOnBox));
    }
}
