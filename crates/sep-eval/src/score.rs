// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai bench/crates/sovereign-cli-bench/src/eval_cmd/score.rs@9dda35829 (partition_facts, FactScore, SourceScore, score_sources_titles)
// ported from commonwealth-ai shared/crates/sovereign-contracts/src/eval_bank.rs@6c51bba85 (keyword_tokens)
//! The strict scorers. A fact is matched when every keyword token of it
//! appears, lowercased, in the haystack. The rule is the commonwealth-ai
//! scorer's and is unchanged: the replay gate depends on it.

/// The scorer's fact tokens: alphanumeric runs of three or more characters,
/// lowercased. Shorter words are dropped, so "a brief fact" keeps "brief" and "fact".
pub fn keyword_tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.chars().count() >= 3)
        .map(|t| t.to_lowercase())
        .collect()
}

/// One question's fact scoring. A fact with no keyword tokens is unscorable:
/// no haystack could match it, so it is neither matched nor missing.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct FactScore {
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    pub unscorable: Vec<String>,
    pub total_expected: usize,
}

impl FactScore {
    /// Facts the scorer could evaluate: the ratio's denominator.
    pub fn scorable(&self) -> usize {
        self.total_expected.saturating_sub(self.unscorable.len())
    }

    /// Matched over scorable. `None` when nothing was scorable, which is
    /// "nothing to measure", distinct from 0.0 "measured and missed everything".
    pub fn ratio(&self) -> Option<f32> {
        let scorable = self.scorable();
        if scorable == 0 {
            None
        } else {
            Some(self.matched.len() as f32 / scorable as f32)
        }
    }
}

/// Score `expected` against `text`. The same rule scores the synthesised
/// answer (the synth lane) and the retrieved chunks (the retrieval lane).
pub fn score_facts_in_text(expected: &[String], text: &str) -> FactScore {
    partition_facts(expected, &text.to_lowercase())
}

fn partition_facts(expected: &[String], lowered: &str) -> FactScore {
    let mut out = FactScore {
        total_expected: expected.len(),
        ..FactScore::default()
    };
    for fact in expected {
        let tokens = keyword_tokens(fact);
        if tokens.is_empty() {
            out.unscorable.push(fact.clone());
        } else if tokens.iter().all(|t| lowered.contains(t.as_str())) {
            out.matched.push(fact.clone());
        } else {
            out.missing.push(fact.clone());
        }
    }
    out
}

/// Expected sources matched against retrieved titles.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct SourceScore {
    pub matched: Vec<String>,
    pub missing: Vec<String>,
    pub total_expected: usize,
}

impl SourceScore {
    /// Matched over all expected sources. `None` when none were expected.
    pub fn ratio(&self) -> Option<f32> {
        if self.total_expected == 0 {
            None
        } else {
            Some(self.matched.len() as f32 / self.total_expected as f32)
        }
    }
}

/// Match `expected` against retrieved titles. Titles compare through
/// `understanding_vocab::canonical::normalize_title`, so "Albert Einstein",
/// "albert_einstein" and "Albert  Einstein" are one source.
pub fn score_sources_titles<S: AsRef<str>>(expected: &[String], titles: &[S]) -> SourceScore {
    let normalized: Vec<String> = titles
        .iter()
        .map(|t| understanding_vocab::canonical::normalize_title(t.as_ref()))
        .collect();
    let mut out = SourceScore {
        total_expected: expected.len(),
        ..SourceScore::default()
    };
    for want in expected {
        let want_norm = understanding_vocab::canonical::normalize_title(want);
        if normalized.iter().any(|t| t == &want_norm) {
            out.matched.push(want.clone());
        } else {
            out.missing.push(want.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_tokens_drops_short_words() {
        assert_eq!(
            keyword_tokens("a brief fact about Newton"),
            vec!["brief", "fact", "about", "newton"]
        );
    }

    #[test]
    fn a_fact_of_only_short_words_is_unscorable_not_missing() {
        let s = score_facts_in_text(&["a of".to_string(), "Locke".to_string()], "Locke wrote");
        assert_eq!(s.unscorable, vec!["a of".to_string()]);
        assert_eq!(s.matched, vec!["Locke".to_string()]);
        assert!(s.missing.is_empty());
        assert_eq!(s.ratio(), Some(1.0));
    }

    #[test]
    fn nothing_scorable_is_no_ratio() {
        let s = score_facts_in_text(&["a".to_string()], "anything");
        assert_eq!(s.ratio(), None);
    }

    #[test]
    fn sources_match_across_title_spellings() {
        let s = score_sources_titles(&["albert_einstein".to_string()], &["Albert  Einstein"]);
        assert_eq!(s.matched, vec!["albert_einstein".to_string()]);
        assert_eq!(s.ratio(), Some(1.0));
    }
}
