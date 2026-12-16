// SPDX-License-Identifier: AGPL-3.0-or-later
//! `judge/falsify` on verify's `judge` tier (zoracite order c5-facts, row
//! F1): the falsifier line ([`crate::falsify`]) over the unit's corpus,
//! searched through the route's sentence search and read from the source
//! judge/prove reads, and its verdict put on the wire with the passage a
//! contradiction cites. corpus-engine-core's own.

use std::collections::HashMap;
use std::sync::OnceLock;

use oicp_types::evidence::Span;
use oicp_types::verify::{Checkability, VerifyVerdict};

use super::{sentence_specifics, Judged, Judgement, Passage, Retrieval};
use crate::falsify::{self, Candidate, Library, Shown, Text, RUNG_FALSIFY};
use crate::routes_oicp_verify_prove::{self as prove_rung, Prover};

/// judge/falsify's library: sentence search over the corpora read, and the
/// source's stored texts by name, each cut into sentences once, when a hit
/// first names it.
pub(super) struct Falsifying<'a> {
    retrieval: &'a Result<Retrieval<'a>, String>,
    source: &'a prove_rung::Source,
    texts: HashMap<String, (usize, OnceLock<Text>)>,
}

impl<'a> Falsifying<'a> {
    pub(super) fn of(
        retrieval: &'a Result<Retrieval<'a>, String>,
        source: &'a prove_rung::Source,
    ) -> Self {
        let texts = source
            .texts()
            .iter()
            .enumerate()
            .map(|(i, (d, _))| (d.text_sha256.clone(), (i, OnceLock::new())))
            .collect();
        Falsifying {
            retrieval,
            source,
            texts,
        }
    }

    /// The cited passage as an OICP span on its stored text, with up to 32
    /// code points of context either side. Cut from the stored text, never
    /// from the one its readers were shown (v0.8 §2.22 blanks what they may
    /// not read).
    pub(super) fn span(&self, cited: &Shown) -> Option<Span> {
        let (i, _) = self.texts.get(&cited.doc)?;
        let shown = self.text(&cited.doc)?;
        let (a, b) = cited.range;
        let stored = &self.source.texts()[*i].1;
        let slice = |(a, b): (usize, usize)| {
            if !self.source.blanked() {
                return shown.slice((a, b));
            }
            let n = shown.len();
            let (a, b) = (a.min(n), b.min(n));
            stored.chars().skip(a).take(b.saturating_sub(a)).collect()
        };
        Some(Span {
            corpus_id: self.source.corpus_id().to_string(),
            document: self.source.texts()[*i].0.clone(),
            start: a as u64,
            end: b as u64,
            exact: slice((a, b)),
            prefix: slice((a.saturating_sub(32), a)),
            suffix: slice((b, b + 32)),
            locator: None,
        })
    }
}

#[async_trait::async_trait]
impl Library for Falsifying<'_> {
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<Candidate>, String> {
        let retrieval = self.retrieval.as_ref().map_err(Clone::clone)?;
        Ok(retrieval
            .sentences_at(query, limit)
            .await?
            .into_iter()
            .map(|p| Candidate {
                doc: p.span.document.text_sha256.clone(),
                range: (p.span.start as usize, p.span.end as usize),
                text: p.span.exact,
            })
            .collect())
    }

    fn text(&self, doc: &str) -> Option<&Text> {
        let (i, cut) = self.texts.get(doc)?;
        Some(cut.get_or_init(|| Text::new(self.source.shown(*i))))
    }
}

/// `judge/falsify` on one claim: the falsifier line's verdict, and the
/// passage a contradiction cites.
pub(super) async fn judge(
    claim: &str,
    prover: &Prover,
    library: &Result<Falsifying<'_>, String>,
) -> Judged {
    let specifics = sentence_specifics(claim);
    let library = match library {
        Ok(library) => library,
        Err(why) => return Judged::could_not(specifics, RUNG_FALSIFY, why.clone()),
    };
    let started = std::time::Instant::now();
    let f = match falsify::falsify(&prover.0, library, claim).await {
        Ok(f) => f,
        Err(why) => {
            tracing::warn!(%claim, %why, "oicp verify: judge/falsify's call failed; could not judge");
            let reason = format!("the falsifier line's call failed: {why}");
            return Judged::could_not(specifics, RUNG_FALSIFY, reason);
        }
    };
    tracing::info!(
        %claim,
        verdict = f.verdict.as_str(),
        found = f.found.as_str(),
        composed = f.composed.judged.verdict.as_str(),
        rescued = f.rescue.is_some(),
        check_s = started.elapsed().as_secs_f64(),
        "oicp verify: judge/falsify"
    );
    let verdict = match f.verdict {
        falsify::Verdict::Supported => VerifyVerdict::Supported,
        falsify::Verdict::Contradicted => VerifyVerdict::Contradicted,
        falsify::Verdict::NotSay => VerifyVerdict::Unsupported,
        falsify::Verdict::CouldNotJudge => VerifyVerdict::CouldNotJudge {
            reason: format!("the judge's reply was not read ({})", f.composed.judged.why),
        },
    };
    // A contradiction carries the passage it cites, a backing the passage
    // the judge named (PL2); a claim the library does not settle carries none.
    let named = match f.verdict {
        falsify::Verdict::Contradicted => {
            f.cited.as_ref().map(|c| (c, VerifyVerdict::Contradicted))
        }
        falsify::Verdict::Supported => f.backing.as_ref().map(|c| (c, VerifyVerdict::Supported)),
        falsify::Verdict::NotSay | falsify::Verdict::CouldNotJudge => None,
    };
    let evidence = named
        .and_then(|(c, verdict)| library.span(c).map(|span| (span, verdict)))
        .map(|(span, verdict)| Judgement {
            passage: Passage {
                corpus_id: span.corpus_id.clone(),
                span,
                score: 0.0,
            },
            verdict,
            score: None,
            differing: Vec::new(),
        })
        .into_iter()
        .collect();
    Judged {
        specifics,
        evidence,
        ..Judged::new(Checkability::Checkable, verdict, RUNG_FALSIFY)
    }
}

#[cfg(test)]
mod tests {
    use oicp_types::evidence::{Document, Excluded, SourceRef};

    use super::*;
    use crate::evidence_scope::Scope;

    /// v0.8 §2.22: the library judge/falsify and consult read shows its
    /// readers the text with the excluded range blanked, and cuts every span
    /// it sends from the stored text. Failing input: the excluded words in
    /// the text a reader is shown, or a span's context cut from the blanked
    /// text.
    #[test]
    fn the_library_shows_the_blanked_text_and_cuts_spans_from_the_stored_one() {
        let text = "The tables were wrong. I wrote this line. The tide turned.".to_string();
        let name = kernel_types::Sha256Hash::of_str(&text).to_hex();
        let doc = Document {
            text_sha256: name.clone(),
            extractor: "scripted/test".into(),
            source: SourceRef {
                id: "account".into(),
                sha256: None,
            },
            metadata: None,
            record: None,
        };
        let scope = Scope::of(
            &[],
            &[Excluded {
                text_sha256: name.clone(),
                start: 23,
                end: 41,
            }],
        )
        .unwrap();
        let hash = kernel_types::Sha256Hash::from_hex(&name).unwrap();
        let shown = scope.masked(&hash, &text).into_owned();
        let source =
            prove_rung::Source::shown_as("scripted", vec![(doc, text.clone())], Some(vec![shown]));
        let retrieval = Err("no search".to_string());
        let library = Falsifying::of(&retrieval, &source);
        let read = library.text(&name).expect("the text").slice((0, 58));
        assert!(!read.contains("wrote") && read.starts_with("The tables were wrong."));
        let span = library
            .span(&Shown {
                doc: name.clone(),
                range: (42, 58),
                text: String::new(),
                ranks: Vec::new(),
            })
            .expect("a span");
        assert_eq!(span.exact, "The tide turned.");
        assert_eq!(
            span.prefix, " were wrong. I wrote this line. ",
            "the stored text's"
        );
    }
}
