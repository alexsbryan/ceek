//! Deterministic local Markdown for a replay-verified research run.
use crate::{Admission, Plan, ResearchPort, Run, Verdict};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;
use corpus_protocol::{
    Citation, CitationCheck, Custody, Fact, Refusal, SemanticSupport, Verification,
};

struct Witness<'a> {
    number: usize,
    fact: &'a Fact,
    citation: &'a Citation,
    admission: &'a Admission,
}

impl Run {
    /// Render a finished, replay-verified run as deterministic local Markdown.
    ///
    /// The run must be finished. [`Run::verify`] checks the plan, pin, rounds,
    /// claims, gaps and budgets first. Rendering then reopens every admitted
    /// witness through `port` and refuses if the passage, origin, custody,
    /// text hash or support differs from the verified admission. Claims keep
    /// their recorded verdict and reason, including `Unknown` support; nothing
    /// is promoted to a pass or an inferred absence. Untrusted text, including
    /// quotes, origins and gaps, is escaped so it cannot become Markdown.
    ///
    /// ```compile_fail,E0432
    /// use ceek_corpus::Store;
    /// ```
    pub fn render_verified(
        &self,
        port: &impl ResearchPort,
        expected: &Plan,
    ) -> Result<String, Refusal> {
        if !self.finished {
            return Err(Refusal::Invalid("run is not finished".into()));
        }
        self.verify(port, expected)?;

        let mut admissions: BTreeMap<(Fact, Citation), &Admission> = BTreeMap::new();
        for admission in self.rounds.iter().flat_map(|r| &r.fetches) {
            let key = (admission.row.fact.clone(), admission.row.cite.clone());
            if let Some(existing) = admissions.insert(key, admission)
                && *existing != *admission
            {
                return Err(Refusal::Invalid(
                    "conflicting admissions for one witness".into(),
                ));
            }
        }

        let mut numbers: BTreeMap<(Fact, Citation), usize> = BTreeMap::new();
        let mut witnesses: Vec<Witness<'_>> = Vec::new();
        let mut claim_refs: Vec<Vec<usize>> = Vec::new();
        for claim in &self.claims {
            let mut refs = Vec::new();
            for citation in &claim.witnesses {
                let key = (claim.row.fact.clone(), citation.clone());
                let admission = admissions
                    .get(&key)
                    .ok_or_else(|| Refusal::Invalid("claim witness was not admitted".into()))?;
                let number = match numbers.get(&key) {
                    Some(number) => *number,
                    None => {
                        let number = witnesses.len() + 1;
                        numbers.insert(key, number);
                        witnesses.push(Witness {
                            number,
                            fact: &claim.row.fact,
                            citation,
                            admission,
                        });
                        number
                    }
                };
                if !refs.contains(&number) {
                    refs.push(number);
                }
            }
            claim_refs.push(refs);
        }
        if witnesses.len() != admissions.len()
            || self
                .rounds
                .iter()
                .flat_map(|r| &r.fetches)
                .any(|a| !numbers.contains_key(&(a.row.fact.clone(), a.row.cite.clone())))
        {
            return Err(Refusal::Invalid(
                "an admitted witness is missing from the claims".into(),
            ));
        }

        for witness in &witnesses {
            let passage = port.reopen(witness.citation)?;
            let check = Verification {
                citation: CitationCheck::Reopened,
                support: port.support(witness.fact, &passage),
            };
            let admission = witness.admission;
            if passage.quote != admission.quote
                || passage.origin != admission.origin
                || passage.custody != admission.custody
                || passage.text_hash != admission.text_hash
                || check != admission.check
            {
                return Err(Refusal::Invalid(format!(
                    "witness {} does not match its admission",
                    witness.number
                )));
            }
        }

        let mut out = String::new();
        let _ = writeln!(out, "# Research report");
        let _ = writeln!(out);
        let _ = writeln!(out, "## Question");
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", escape(&self.charter.plan.question));
        let _ = writeln!(out);
        let _ = writeln!(out, "## Revision");
        let _ = writeln!(out);
        let _ = writeln!(out, "- Corpus: {}", escape(&self.charter.at.corpus));
        let _ = writeln!(out, "- Revision: {}", escape(&self.charter.at.revision));
        let _ = writeln!(out, "- Version: {}", self.charter.at.version);
        let _ = writeln!(out);
        let _ = writeln!(out, "## Budgets");
        let _ = writeln!(out);
        let (searches, fetches) = self.spent();
        let _ = writeln!(
            out,
            "- Searches: {} spent of {} allowed",
            searches, self.charter.plan.searches
        );
        let _ = writeln!(
            out,
            "- Fetches: {} spent of {} allowed",
            fetches, self.charter.plan.fetches
        );
        let _ = writeln!(
            out,
            "- Rounds: {} committed of {} allowed",
            self.rounds.len(),
            self.charter.plan.rounds
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "## Gaps");
        let _ = writeln!(out);
        if self.gaps.is_empty() {
            let _ = writeln!(out, "- none recorded");
        } else {
            for gap in &self.gaps {
                let _ = writeln!(out, "- {}", escape(gap));
            }
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "## Claims");
        let _ = writeln!(out);
        if self.claims.is_empty() {
            let _ = writeln!(out, "- none recorded");
        } else {
            for (index, claim) in self.claims.iter().enumerate() {
                let _ = writeln!(out, "### Claim {}", index + 1);
                let _ = writeln!(out);
                let _ = writeln!(out, "- Subject: {}", escape(&claim.row.fact.subject));
                let _ = writeln!(out, "- Field: {}", escape(&claim.row.fact.field));
                let _ = writeln!(out, "- Value: {}", escape(&claim.row.fact.value));
                let _ = writeln!(out, "- Verdict: {}", verdict(&claim.verdict));
                let _ = writeln!(out, "- Reason: {}", escape(&claim.reason));
                let refs = &claim_refs[index];
                if refs.is_empty() {
                    let _ = writeln!(out, "- Witnesses: none recorded");
                } else {
                    let list: Vec<String> =
                        refs.iter().map(|number| format!("[{number}]")).collect();
                    let _ = writeln!(out, "- Witnesses: {}", list.join(", "));
                }
                let _ = writeln!(out);
            }
        }
        let _ = writeln!(out, "## Citations");
        let _ = writeln!(out);
        if witnesses.is_empty() {
            let _ = writeln!(out, "- none recorded");
        } else {
            for witness in &witnesses {
                let admission = witness.admission;
                let _ = writeln!(
                    out,
                    "{}. Document {}",
                    witness.number,
                    escape(&witness.citation.document)
                );
                let _ = writeln!(
                    out,
                    "   - Offsets: {}..{}",
                    witness.citation.start, witness.citation.end
                );
                let _ = writeln!(
                    out,
                    "   - At: {} version {} revision {}",
                    escape(&witness.citation.at.corpus),
                    witness.citation.at.version,
                    escape(&witness.citation.at.revision)
                );
                let _ = writeln!(
                    out,
                    "   - Fact: {} / {} = {}",
                    escape(&witness.fact.subject),
                    escape(&witness.fact.field),
                    escape(&witness.fact.value)
                );
                let _ = writeln!(
                    out,
                    "   - Record hash: {}",
                    escape(&witness.citation.record_hash)
                );
                let _ = writeln!(
                    out,
                    "   - Quote hash: {}",
                    escape(&witness.citation.quote_hash)
                );
                let _ = writeln!(out, "   - Text hash: {}", escape(&admission.text_hash));
                let _ = writeln!(out, "   - Origin: {}", escape(&admission.origin));
                let _ = writeln!(out, "   - Custody: {}", custody(&admission.custody));
                let _ = writeln!(
                    out,
                    "   - Citation check: {}",
                    citation_check(&admission.check.citation)
                );
                let _ = writeln!(out, "   - Support: {}", support(&admission.check.support));
                let _ = writeln!(out, "   - Quote: {}", escape(&admission.quote));
                let _ = writeln!(out);
            }
        }
        Ok(out)
    }
}

fn verdict(value: &Verdict) -> &'static str {
    match value {
        Verdict::Passed => "Passed",
        Verdict::Failed => "Failed",
        Verdict::CouldNotJudge => "CouldNotJudge",
        Verdict::NeverRan => "NeverRan",
    }
}

fn custody(value: &Custody) -> &'static str {
    match value {
        Custody::Public => "Public",
        Custody::Personal => "Personal",
    }
}

fn support(value: &SemanticSupport) -> &'static str {
    match value {
        SemanticSupport::Unassessed => "Unassessed",
        SemanticSupport::Supported => "Supported",
        SemanticSupport::Contradicted => "Contradicted",
        SemanticSupport::Unknown => "Unknown",
    }
}

fn citation_check(value: &CitationCheck) -> String {
    match value {
        CitationCheck::Reopened => "Reopened".into(),
        CitationCheck::Invalid(reason) => format!("Invalid({})", escape(reason)),
    }
}

/// Escape one untrusted value for inline Markdown. Line breaks and controls
/// become visible escapes so no value can start a new block or carry markup.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control()
                || matches!(
                    c,
                    '\u{2028}'
                        | '\u{2029}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{200E}'
                        | '\u{200F}'
                ) =>
            {
                let _ = write!(out, "\\u{{{:X}}}", c as u32);
            }
            c if c.is_ascii_punctuation() => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}
