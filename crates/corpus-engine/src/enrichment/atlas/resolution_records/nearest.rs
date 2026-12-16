// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai ingest/crates/corpus-engine/src/enrichment/atlas/resolution_records/nearest.rs@4b029d3d0
//! The vectors `propose::Nearest` offers records by: each placed statement's
//! words with the text around them, each name its reader gave its particular
//! alone (each distinct name embedded once), and each seeded record's card
//! (`mentions::Seeded::cards`), embedded once before the type's documents are
//! resolved by the run's own embedder. A text the embedder refuses is left
//! without a vector, logged, and offered nothing; nothing is guessed for it.

use std::collections::HashMap;

use tracing::{debug, info, warn};

use super::super::resolve_records::propose::Nearest;
use super::Placed;
use crate::EmbedFn;

/// How many records `Nearest` offers each statement. A cost knob: it bounds
/// the candidates a question shows and decides nothing.
const NEAREST_K: usize = 8;

/// The bytes of a statement's surroundings embedded with its words, on each
/// side: enough to carry the sentence a short mention sits in.
const AROUND: usize = 120;

/// The text a statement is embedded as: what its reader named its particular
/// (`Described::names`), then its words, then the text around them. The name
/// is what the statement's identity is about; without it a mention of
/// Medicaid inside a passage on SNAP and the budget was not near the
/// Medicaid record, and 8 records named Medicaid were opened
/// (congress-trades-119, 2026-12-08). A name is offered by, never decides.
fn statement_text(names: &[&str], body: &str, start: usize, end: usize) -> String {
    let mut from = start.saturating_sub(AROUND);
    while !body.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (end + AROUND).min(body.len());
    while !body.is_char_boundary(to) {
        to += 1;
    }
    let words = format!("{}\n{}", &body[start..end], &body[from..to]);
    if names.is_empty() {
        words
    } else {
        format!("{}\n{words}", names.join("; "))
    }
}

/// The proposer for one type: its placed statements and seeded cards
/// embedded, every record a statement opens later carded by that statement.
pub(super) async fn nearest(
    embed: &EmbedFn,
    type_name: &str,
    placed: &[Placed<'_>],
    cards: &[(String, String)],
) -> Nearest {
    let (mut statements, mut records, mut refused) = (HashMap::new(), Vec::new(), 0usize);
    let mut by_name: HashMap<String, Vec<Vec<f32>>> = HashMap::new();
    let mut name_vectors: HashMap<String, Vec<f32>> = HashMap::new();
    for p in placed {
        for s in &p.statements {
            let names: Vec<&str> = s.described.names.iter().map(String::as_str).collect();
            for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
                let v = match name_vectors.get(n) {
                    Some(v) => v.clone(),
                    None => match embed(n).await {
                        Ok(v) => {
                            name_vectors.insert(n.to_string(), v.clone());
                            v
                        }
                        Err(e) => {
                            refused += 1;
                            debug!(r#type = type_name, statement = %s.id, error = %e, "atlas/resolve: a read name the embedder refused; nearest offers it nothing");
                            continue;
                        }
                    },
                };
                by_name.entry(s.id.clone()).or_default().push(v);
            }
            match embed(&statement_text(&names, &p.body, s.start, s.end)).await {
                Ok(v) => {
                    statements.insert(s.id.clone(), v);
                }
                Err(e) => {
                    refused += 1;
                    debug!(r#type = type_name, statement = %s.id, error = %e, "atlas/resolve: a statement the embedder refused; nearest offers it nothing");
                }
            }
        }
    }
    for (id, card) in cards {
        match embed(card).await {
            Ok(v) => records.push((id.clone(), v)),
            Err(e) => {
                refused += 1;
                debug!(r#type = type_name, record = %id, error = %e, "atlas/resolve: a card the embedder refused; nearest never offers it");
            }
        }
    }
    if refused > 0 {
        warn!(
            r#type = type_name,
            refused, "atlas/resolve: texts the embedder refused are offered nothing by nearest"
        );
    }
    info!(
        r#type = type_name,
        statements = statements.len(),
        seeded = records.len(),
        names = name_vectors.len(),
        k = NEAREST_K,
        "atlas/resolve: nearest proposer built"
    );
    Nearest::new(NEAREST_K, statements, records).with_names(by_name)
}

#[cfg(test)]
mod tests {
    use super::statement_text;

    /// A statement is embedded under the name its reader gave its particular,
    /// so records named alike are near whatever passage each sits in.
    #[test]
    fn a_statement_is_embedded_under_its_read_name() {
        let body = "We will cut $700 billion from Medicaid, they said.";
        let start = body.find("Medicaid").unwrap();
        let end = start + "Medicaid".len();
        let named = statement_text(&["Medicaid"], body, start, end);
        assert!(named.starts_with("Medicaid\nMedicaid\n"), "{named}");
        assert!(named.ends_with(body), "{named}");
        assert_eq!(
            statement_text(&[], body, start, end),
            format!("Medicaid\n{body}")
        );
    }
}
