// SPDX-License-Identifier: AGPL-3.0-or-later
//! When the `http_api` acquirer asks again, and what a response says about
//! the pages after it (recipe hardening, 2026-11-07; RECIPES.md gaps 4, 7).
//! A 429 or a 5xx had ended the pull 0.11 s after the previous request,
//! `Retry-After: 30` ignored. None of this is a recipe key; the timeout and
//! a daily budget became ones later the same day (`timeout_secs`,
//! `daily_request_budget`, budget.rs; lane B).

use std::time::Duration;

/// Attempts per request, the first included.
pub(super) const MAX_ATTEMPTS: u32 = 5;

/// The longest `Retry-After` the acquirer sleeps through. A server asking
/// for longer (a daily allowance spent) stops the pull with the wait named;
/// the journal holds every page that landed, so a later run resumes there.
pub(super) const MAX_WAIT: Duration = Duration::from_secs(600);

/// A status worth asking again: too many requests, or the server's fault.
pub(super) fn retryable(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

/// The server's `Retry-After` in seconds (RFC 9110 §10.2.3's delay-seconds
/// form; an HTTP-date is read as absent, and the backoff applies).
pub(super) fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let v = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    v.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// The wait before attempt `attempt + 1` when the server named none:
/// 1, 2, 4, 8 seconds.
pub(super) fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(1u64 << attempt.saturating_sub(1).min(6))
}

/// Whether a `Link` header (RFC 8288) names a `rel="next"` page. The
/// acquirer does not follow one (no recipe needs a `link_header` strategy:
/// the GitHub recipes page GraphQL by `body_cursor`); it reads one to refuse
/// calling a cut-short pull complete.
pub(super) fn link_has_next(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get_all(reqwest::header::LINK)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|link| {
            link.split(';').skip(1).any(|p| {
                let p = p.trim().replace(' ', "");
                p == "rel=\"next\"" || p == "rel=next"
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_header_names_its_next_page() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::LINK,
            "<https://x/i?page=2>; rel=\"next\", <https://x/i?page=9>; rel=\"last\""
                .parse()
                .unwrap(),
        );
        assert!(link_has_next(&h));
        h.insert(
            reqwest::header::LINK,
            "<https://x/i?page=1>; rel=\"prev\"".parse().unwrap(),
        );
        assert!(!link_has_next(&h));
    }

    #[test]
    fn backoff_doubles() {
        assert_eq!(backoff(1), Duration::from_secs(1));
        assert_eq!(backoff(4), Duration::from_secs(8));
    }
}
