// SPDX-License-Identifier: AGPL-3.0-or-later
//! Verify's `judge/prove` rung (OICP v0.7 §2.19; zoracite order c3-proof,
//! row P2b): a claim judged by the frozen instrument over the whole
//! source, with its proof.
//!
//! - **The source** is the one corpus read: its stored texts joined as
//!   the instrument's `general.book` joins them (by name, a blank line
//!   between), and normalised as `text.py`'s norm-v1 for the verifier's
//!   windows. `judge/prove` reads one corpus; more than one is not judged.
//! - **The calls** are [`crate::prove_calls`] through [`Prover`]'s Z.ai
//!   backend: the reader's proposal, the blind verifier per step and the
//!   claim's own reading, and, where the decision would rest on the
//!   reader's attested value against the claim, the second reading
//!   (zoracite `second.py`, the frozen instrument's composition).
//! - **The decision** is [`crate::prove::prove`] under `policies/c2.json`,
//!   its operands cut on the stored texts.
//! - **PL14 before the reply**: a proof that does not follow from itself
//!   is never sent. The claim is `could_not_judge`, naming the binding
//!   that broke.
//!
//! Out of this slice: the falsifier line (an attested judgement never
//! flags here) and elimination.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use corpus_index::ingest_port::daemon::IngestPort;
use oicp_client::zai::Zai;
use oicp_types::evidence::{CorpusTexts, Document, Span};
use oicp_types::verify::proof::timeline::{Tier, Verdict};
use oicp_types::verify::proof::{proof_follows, Proof};
use oicp_types::verify::{VerifiedClaim, VerifyVerdict};
use serde_json::Value;

use crate::evidence_scope::Scope;
use crate::falsify::RUNG_FALSIFY;
use crate::oicp_evidence::{absence_reason, open_for_reading, wire_document};
use crate::prove;
use crate::prove_calls::{self, Normed};

/// The rung's name on the wire.
pub const RUNG_PROVE: &str = "judge/prove";
/// The variable naming the answer store; unset, it is
/// `prove-answers.jsonl` in verify's journal directory.
pub const ANSWERS_ENV: &str = "CEEK_PROVE_ANSWERS";
/// Set to `1`, the store answers and nothing reaches Z.ai.
pub const REPLAY_ENV: &str = "CEEK_PROVE_REPLAY";
/// Z.ai's key, read from the environment and never written.
pub const KEY_ENV: &str = "ZAI_API_KEY";

/// The instrument's model calls: layered on the client router, as the
/// checker's judge is. Without it the `judge` tier is not offered.
#[derive(Clone)]
pub struct Prover(pub Arc<Zai>);

impl Prover {
    /// From the environment: the store at [`ANSWERS_ENV`], replayed under
    /// [`REPLAY_ENV`], else live with Z.ai's key. `Err` says what is
    /// missing.
    pub fn from_env() -> Result<Self, String> {
        let store = std::env::var(ANSWERS_ENV)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                sovereign_contracts::types::journal_dir().join("prove-answers.jsonl")
            });
        let zai = if std::env::var(REPLAY_ENV).is_ok_and(|v| v == "1") {
            Zai::replay(&store)?
        } else {
            let key = std::env::var(KEY_ENV)
                .ok()
                .filter(|k| !k.is_empty())
                .ok_or_else(|| format!("no Z.ai key ({KEY_ENV} unset)"))?;
            Zai::live(&store, key)?
        };
        Ok(Prover(Arc::new(zai)))
    }

    /// Where judge/prove's and judge/falsify's calls are served (OICP v0.8
    /// §2.23): Z.ai's hosted endpoint ([`oicp_client::zai::URL`]), the
    /// vendor this backend is written for, is a third party; a replay
    /// answers what Z.ai answered, so it is named the same. Any other
    /// endpoint is not declared here, and so is never local.
    pub fn locus(&self) -> crate::served::Declared {
        if self.0.url() == oicp_client::zai::URL {
            crate::served::Declared::is(dr_core::traits::ServingLocus::ForwardsToThirdParty)
        } else {
            crate::served::Declared::UNDECLARED
        }
    }

    /// Who judges, for the reply's `verifier`: a claim holding a figure, a
    /// date or a quantity is proved, any other falsified.
    pub fn identity(&self) -> String {
        format!(
            "{RUNG_PROVE} policy=c2 + {RUNG_FALSIFY} line=f0-confirm {}",
            self.0.identity()
        )
    }
}

/// The instrument's source: one corpus's stored texts.
pub struct Source {
    corpus_id: String,
    /// Each stored text with its record, by name.
    texts: Vec<(Document, String)>,
    /// Each text as the readers are shown it, its excluded ranges blanked
    /// (v0.8 §2.22); `None` when nothing is excluded.
    shown: Option<Vec<String>>,
    /// The texts joined, as the reader reads them.
    book: String,
    normed: Normed,
}

impl Source {
    /// The instrument's source over `texts` (each with its record), in the
    /// order given: joined as the reader reads them, normalised for the
    /// verifier.
    pub fn of(corpus_id: &str, texts: Vec<(Document, String)>) -> Self {
        Self::shown_as(corpus_id, texts, None)
    }

    /// [`Source::of`], its readers shown `shown` in place of each text: the
    /// same code points, with what they may not read blanked. Every span is
    /// still cut from the stored text.
    pub fn shown_as(
        corpus_id: &str,
        texts: Vec<(Document, String)>,
        shown: Option<Vec<String>>,
    ) -> Self {
        let book = match &shown {
            Some(shown) => shown.join("\n\n"),
            None => texts
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n\n"),
        };
        Source {
            corpus_id: corpus_id.to_string(),
            normed: Normed::of(&book),
            texts,
            shown,
            book,
        }
    }

    /// Whether any text is shown blanked, other than it is stored.
    pub fn blanked(&self) -> bool {
        self.shown.is_some()
    }

    /// Text `i` as the readers are shown it.
    pub fn shown(&self, i: usize) -> &str {
        match &self.shown {
            Some(shown) => &shown[i],
            None => &self.texts[i].1,
        }
    }

    /// The corpus read.
    pub fn corpus_id(&self) -> &str {
        &self.corpus_id
    }

    /// Each stored text with its record, in the order read.
    pub fn texts(&self) -> &[(Document, String)] {
        &self.texts
    }

    /// The stored texts by name, for PL14's quote binding.
    pub fn by_name(&self) -> BTreeMap<String, String> {
        self.texts
            .iter()
            .map(|(d, t)| (d.text_sha256.clone(), t.clone()))
            .collect()
    }

    /// A step's operand: its quote's first norm-v1 place in a text as the
    /// readers are shown it, cut from the stored text.
    fn operand(&self, quote: Option<&Value>) -> Option<Span> {
        let quote = quote?.as_str()?;
        self.texts.iter().enumerate().find_map(|(i, (doc, text))| {
            let found = prove::operand(&self.corpus_id, doc, self.shown(i), quote)?;
            match &self.shown {
                None => Some(found),
                Some(_) => {
                    let (start, end) = (found.start as usize, found.end as usize);
                    prove::operand_at(&self.corpus_id, doc, text, start, end)
                }
            }
        })
    }
}

/// The one corpus read, as the instrument's source, or why it is not one:
/// under `scope` (v0.8 §2.22) only the texts it names, each shown with its
/// excluded ranges blanked.
pub async fn source(
    engine: &dyn IngestPort,
    corpora: &[CorpusTexts],
    scope: &Scope,
) -> Result<Source, String> {
    let [corpus] = corpora else {
        return Err(format!(
            "{RUNG_PROVE} reads one corpus as its source; {} were read",
            corpora.len()
        ));
    };
    let index = open_for_reading(engine, &corpus.corpus_id).await?;
    let records = match index.documents().await {
        Ok(Ok((_, records))) => records,
        Ok(Err(absence)) => return Err(absence_reason(absence).into()),
        Err(e) => return Err(format!("records unread: {e}")),
    };
    let mut names: Vec<_> = records
        .iter()
        .filter(|r| r.text_stored && scope.admits_text(&r.text_sha256))
        .map(|r| r.text_sha256)
        .collect();
    names.sort_by_key(|n| n.to_hex());
    names.dedup();
    let mut texts = Vec::new();
    let mut shown = Vec::new();
    for name in names {
        let stored = match index.text(&name).await {
            Ok(Ok(stored)) => stored,
            Ok(Err(absence)) => return Err(absence_reason(absence).into()),
            Err(e) => return Err(format!("text {name} unread: {e}")),
        };
        let record = stored
            .documents
            .first()
            .ok_or_else(|| format!("text {name} has no record"))?;
        if scope.excludes() {
            shown.push(scope.masked(&name, &stored.text).into_owned());
        }
        texts.push((wire_document(record)?, stored.text));
    }
    if texts.is_empty() {
        return Err(match scope.documents() {
            Some(_) => format!("{} holds none of the named texts", corpus.corpus_id),
            None => format!("{} holds no stored text", corpus.corpus_id),
        });
    }
    let shown = scope.excludes().then_some(shown);
    Ok(Source::shown_as(&corpus.corpus_id, texts, shown))
}

/// One claim judged: its verdict and the proof it rests on.
pub async fn judge(
    prover: &Prover,
    source: &Source,
    claim: &str,
) -> (VerifyVerdict, Option<Proof>) {
    let started = Instant::now();
    let before = prover.0.counts();
    match instrument(&prover.0, source, claim).await {
        Ok(proved) => {
            let (fresh, recorded) = prover.0.counts();
            tracing::info!(
                %claim,
                verdict = proved.verdict.as_str(),
                tier = proved.tier.map(|t| t.as_str()),
                value = ?proved.value,
                fail = ?proved.fail,
                proof = proved.proof.is_some(),
                check_s = started.elapsed().as_secs_f64(),
                fresh_calls = fresh - before.0,
                recorded_calls = recorded - before.1,
                "oicp verify: judge/prove"
            );
            (proved.claim_verdict(), proved.proof)
        }
        Err(why) => {
            tracing::warn!(%claim, %why, "oicp verify: judge/prove's call failed; could not judge");
            let reason = format!("the instrument's model call failed: {why}");
            (VerifyVerdict::CouldNotJudge { reason }, None)
        }
    }
}

/// The instrument on one claim: propose, ask, the second reading where an
/// attested value would flag, and the decision under c2.
pub async fn instrument(zai: &Zai, source: &Source, claim: &str) -> Result<prove::Proved, String> {
    let policy = prove::policy(prove::C2)?;
    let mut proposal = prove_calls::propose(zai, &source.book, claim)
        .await?
        .unwrap_or(Value::Null);
    let mut ledger = prove_calls::ask(zai, &mut proposal, claim, &source.normed).await?;
    let operands: Vec<Option<Span>> = proposal
        .get("steps")
        .and_then(Value::as_array)
        .map(|steps| {
            steps
                .iter()
                .map(|st| source.operand(st.get("quote")))
                .collect()
        })
        .unwrap_or_default();
    // second.py: where the decision without a second reading is the
    // reader's attested value against the claim, it is read again.
    let without = oicp_types::verify::proof::Policy {
        attested_second: false,
        ..policy.clone()
    };
    let first = prove::prove(Some(&proposal), &ledger, &without, &operands);
    let stepped = ledger
        .get("steps")
        .and_then(Value::as_array)
        .is_some_and(|s| !s.is_empty());
    if first.tier == Some(Tier::Attested) && first.verdict == Verdict::Contradicted && stepped {
        let check = prove_calls::second_reading(zai, &proposal, &source.normed).await?;
        ledger["answer_check"] = check;
    }
    tracing::debug!(%claim, %proposal, %ledger, "oicp verify: judge/prove's records");
    Ok(prove::prove(Some(&proposal), &ledger, &policy, &operands))
}

/// PL14 before the reply: a claim whose proof does not follow keeps no
/// proof and is `could_not_judge`, naming the binding that broke.
pub fn follows_or_not_judged(
    mut claim: VerifiedClaim,
    texts: &BTreeMap<String, String>,
) -> VerifiedClaim {
    if let Err(why) = proof_follows(&claim, texts) {
        tracing::warn!(claim = %claim.exact, ?why, "oicp verify: judge/prove's proof does not follow; not sent");
        claim.proof = None;
        claim.verdict = VerifyVerdict::CouldNotJudge {
            reason: format!("the proof does not follow (PL14: {why:?}); not sent"),
        };
    }
    claim
}

#[cfg(test)]
#[path = "routes_oicp_verify_prove_tests.rs"]
mod tests;
