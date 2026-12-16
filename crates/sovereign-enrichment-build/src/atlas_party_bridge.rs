// SPDX-License-Identifier: AGPL-3.0-or-later
//! Derive court company-party claims only from an installed, byte-verified
//! numeric path. A caption or a name detector is never an input.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use corpus_engine::enrichment::atlas::atoms::{
    AtomId, ChunkRef, Claim, Entity, SignalKind, SignalProvenance,
};
use corpus_engine::enrichment::atlas::cross_corpus::{
    CrossCorpusAtomRef, CrossCorpusEdge, CrossCorpusEdgesFile, IdentifierProof, MatchTrace,
};
use corpus_engine::enrichment::atlas::edges::{Edge, EdgeId, EdgeProvenance, EdgeType};
use corpus_engine::enrichment::atlas::party_bridge::{
    read_table, sha256, valid_corpus_id, PartyBridgeRow, SourcePin,
};
use corpus_engine::enrichment::atlas::resolution_records::BuildAtoms;
use corpus_engine::enrichment::atlas::{
    read_atlas_atoms, read_atlas_cross_corpus_edges, write_atlas_cross_corpus_edges,
};
use corpus_engine::enrichment::ontology::OntologyPolicies;
use serde_json::{json, Map};
use sovereign_enrichment_catalog::paths;
use understanding_vocab::ontology::DOCUMENT_COUNT_ATTR;
use understanding_vocab::taxonomy::{
    ClaimScope, DiscourseAct, EnrichmentDepth, EntityType, EpistemicStatus,
};

pub(crate) fn derive(
    atoms: &mut BuildAtoms<'_>,
    policies: &OntologyPolicies,
    corpus_id: &str,
) -> Result<usize, String> {
    let Some(decl) = &policies.derivation.party_bridges else {
        return Ok(0);
    };
    let recipe_dir = paths::recipes_dir().join(corpus_id);
    let table = read_table(&recipe_dir, decl)?;
    let court_snapshot = snapshot(corpus_id)?;
    let mut made = 0;
    for (bridge, row_sha256) in &table.rows {
        if bridge.court_corpus_id != corpus_id || bridge.court_source_snapshot != court_snapshot {
            return Err(format!(
                "party bridge {} names a different court corpus or source snapshot",
                bridge.bridge_id
            ));
        }
        if bridge.sec_source_snapshot != snapshot(&bridge.sec_corpus_id)? {
            return Err(format!(
                "party bridge {} names a different SEC source snapshot",
                bridge.bridge_id
            ));
        }
        let case_id = case_atom(atoms.entities, bridge)?;
        let company_id = company_atom(atoms.entities, bridge, corpus_id, &decl.path)?;
        let claim_id = AtomId::from_raw(format!("claim-party-{}", bridge.bridge_id));
        if atoms.claims.iter().any(|c| c.id == claim_id) {
            return Err(format!(
                "party bridge {} would duplicate a claim",
                bridge.bridge_id
            ));
        }
        let receipt = json!({"bridge_id": bridge.bridge_id,
            "table_sha256": table.table_sha256, "row_sha256": row_sha256});
        atoms.claims.push(Claim {
            id: claim_id,
            content: format!(
                "CIK {} is {} in Supreme Court case {} (derived by party bridge)",
                bridge.sec_cik, bridge.scotus_role, bridge.scdb_case_id
            ),
            discourse_act: DiscourseAct::Assert,
            epistemic_status: EpistemicStatus::Attributed,
            scope: ClaimScope::Contextual,
            evidence: supporting_citations(
                &recipe_dir,
                &decl.path,
                bridge,
                &table.table_sha256,
                row_sha256,
            )?,
            quotable_excerpt: None,
            attributed_to: None,
            subject: Some(case_id),
            attributes: Map::from_iter([
                ("company".into(), json!(company_id)),
                ("role".into(), json!(bridge.scotus_role)),
                ("__derived_by_party_bridge".into(), receipt),
            ]),
            confidence: None,
            anchor: None,
            claim_kind: Some("party_in_case".into()),
            concession_outcome: None,
            evidence_kind: None,
            enrichment_depth: EnrichmentDepth::Structural,
        });
        made += 1;
    }
    Ok(made)
}

fn supporting_citations(
    root: &std::path::Path,
    table_path: &str,
    bridge: &PartyBridgeRow,
    table_sha: &str,
    row_sha: &str,
) -> Result<Vec<ChunkRef>, String> {
    let mut seen = BTreeSet::new();
    let mut citations = Vec::new();
    for pin in bridge
        .hops
        .iter()
        .flat_map(|h| &h.pins)
        .chain(&bridge.scotus_party.pins)
    {
        let key = (&pin.local_path, pin.byte_start, pin.byte_end);
        if seen.insert(key) {
            citations.push(source_citation(root, pin)?);
        }
    }
    let mut table = ChunkRef::new(
        format!("party-table:{table_sha}:{row_sha}"),
        Some(format!("party_bridge_v1 row {}", bridge.bridge_id)),
    );
    table.source_doc_id = Some(table_path.into());
    citations.push(table);
    Ok(citations)
}

fn source_citation(root: &std::path::Path, pin: &SourcePin) -> Result<ChunkRef, String> {
    let path = root.join(&pin.local_path);
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    if sha256(&bytes) != pin.file_sha256 {
        return Err(format!(
            "{}: cited source changed after table validation",
            path.display()
        ));
    }
    let (start, end) = (pin.byte_start as usize, pin.byte_end as usize);
    let slice = bytes
        .get(start..end)
        .ok_or_else(|| format!("{}: cited span is outside source", path.display()))?;
    if sha256(slice) != pin.span_sha256 {
        return Err(format!(
            "{}: cited span changed after table validation",
            path.display()
        ));
    }
    let preview: String = String::from_utf8_lossy(slice).chars().take(200).collect();
    let mut cite = ChunkRef::new(
        format!("party-source:{}:{}:{}", pin.file_sha256, start, end),
        Some(preview),
    );
    cite.source_doc_id = Some(pin.local_path.clone());
    Ok(cite)
}

fn snapshot(corpus_id: &str) -> Result<String, String> {
    corpus_index::index::history::source_snapshot(paths::index_root(corpus_id))
        .map_err(|e| format!("{corpus_id}: source snapshot: {e}"))?
        .ok_or_else(|| format!("{corpus_id}: no source snapshot"))
}

fn case_atom(entities: &mut [Entity], bridge: &PartyBridgeRow) -> Result<AtomId, String> {
    let found: Vec<usize> = entities
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.entity_type == EntityType::from_str_repr("case")
                && e.attributes.get("case_id").and_then(|v| v.as_str())
                    == Some(bridge.scdb_case_id.as_str())
        })
        .map(|(i, _)| i)
        .collect();
    let [i] = found.as_slice() else {
        return Err(format!(
            "party bridge {} has {} court case records",
            bridge.bridge_id,
            found.len()
        ));
    };
    let case = &mut entities[*i];
    for (name, value) in [
        ("docket", &bridge.scdb_docket),
        ("cite", &bridge.scdb_us_cite),
    ] {
        if case.attributes.get(name).is_some_and(|v| v != value) {
            return Err(format!(
                "party bridge {} conflicts with case {name}",
                bridge.bridge_id
            ));
        }
        case.attributes.insert(name.into(), json!(value));
    }
    Ok(case.id.clone())
}

fn company_atom(
    entities: &mut Vec<Entity>,
    bridge: &PartyBridgeRow,
    corpus_id: &str,
    table_path: &str,
) -> Result<AtomId, String> {
    let found: Vec<AtomId> = entities
        .iter()
        .filter(|e| {
            e.entity_type == EntityType::from_str_repr("company")
                && e.attributes
                    .get("cik")
                    .and_then(|v| v.as_str())
                    .is_some_and(|cik| cik_matches(cik, &bridge.sec_cik))
        })
        .map(|e| e.id.clone())
        .collect();
    if let [one] = found.as_slice() {
        return Ok(one.clone());
    }
    if !found.is_empty() {
        return Err(format!(
            "CIK {} has ambiguous court company records",
            bridge.sec_cik
        ));
    }
    let ty = EntityType::from_str_repr("company");
    let id = AtomId::exact_entity_content_hash(&bridge.sec_cik, &ty, corpus_id);
    entities.push(Entity {
        id: id.clone(),
        canonical_name: format!("CIK {}", bridge.sec_cik),
        aliases: Vec::new(),
        entity_type: ty,
        first_appearance: ChunkRef::new(format!("table:{table_path}"), None),
        description: String::new(),
        defining_quote: None,
        salience: 0.0,
        enrichment_depth: EnrichmentDepth::Structural,
        affiliation: None,
        role: None,
        participants: Vec::new(),
        provenance: SignalProvenance::new(
            "party_bridge",
            table_path,
            SignalKind::Other("party_bridge".into()),
        ),
        attributes: Map::from_iter([
            ("cik".into(), json!(bridge.sec_cik)),
            (DOCUMENT_COUNT_ATTR.into(), json!(0)),
        ]),
        concept_kind: None,
    });
    Ok(id)
}

/// Write reciprocal proof records after the court atlas is on disk. Existing
/// name-detector edges remain in their own files.
pub(crate) fn write_edges(
    policies: &OntologyPolicies,
    corpus_id: &str,
    court_atlas: &std::path::Path,
) -> Result<usize, String> {
    let Some(decl) = &policies.derivation.party_bridges else {
        return Ok(0);
    };
    let table = read_table(&paths::recipes_dir().join(corpus_id), decl)?;
    let court_atoms =
        read_atlas_atoms(court_atlas).map_err(|e| format!("court party atlas: {e}"))?;
    let mut sec_id = None;
    let mut sec_edges = Vec::new();
    let mut court_edges = Vec::new();
    for (bridge, row_sha) in &table.rows {
        if bridge.court_corpus_id != corpus_id
            || bridge.court_source_snapshot != snapshot(corpus_id)?
            || bridge.sec_source_snapshot != snapshot(&bridge.sec_corpus_id)?
        {
            return Err(format!(
                "party bridge {} changed corpus snapshot",
                bridge.bridge_id
            ));
        }
        if sec_id
            .as_ref()
            .is_some_and(|id| id != &bridge.sec_corpus_id)
        {
            return Err("one party table names more than one SEC corpus version".into());
        }
        sec_id = Some(bridge.sec_corpus_id.clone());
        let sec_atlas = paths::index_root(&bridge.sec_corpus_id).join("atlas");
        let sec_atoms = read_atlas_atoms(&sec_atlas)
            .map_err(|e| format!("{} company atlas: {e}", bridge.sec_corpus_id))?;
        let sec: Vec<_> = sec_atoms
            .atoms()
            .iter()
            .filter_map(|atom| match atom {
                understanding_vocab::atoms::AtomEnvelope::Entity(e)
                    if e.entity_type == EntityType::from_str_repr("company")
                        && e.attributes
                            .get("cik")
                            .and_then(|v| v.as_str())
                            .is_some_and(|cik| cik_matches(cik, &bridge.sec_cik)) =>
                {
                    Some(e)
                }
                _ => None,
            })
            .collect();
        let case: Vec<_> = court_atoms
            .atoms()
            .iter()
            .filter_map(|atom| match atom {
                understanding_vocab::atoms::AtomEnvelope::Entity(e)
                    if e.entity_type == EntityType::from_str_repr("case")
                        && e.attributes.get("case_id").and_then(|v| v.as_str())
                            == Some(bridge.scdb_case_id.as_str()) =>
                {
                    Some(e)
                }
                _ => None,
            })
            .collect();
        let ([sec], [case]) = (sec.as_slice(), case.as_slice()) else {
            return Err(format!(
                "party bridge {} does not land on one SEC company and one court case",
                bridge.bridge_id
            ));
        };
        let claim_id = AtomId::from_raw(format!("claim-party-{}", bridge.bridge_id));
        if !court_atoms.atoms().iter().any(|atom| {
            matches!(atom,
            understanding_vocab::atoms::AtomEnvelope::Claim(c) if c.id == claim_id)
        }) {
            return Err(format!(
                "party bridge {} has no derived court claim",
                bridge.bridge_id
            ));
        }
        let edge = CrossCorpusEdge {
            edge: Edge {
                id: EdgeId::from_raw(format!("cc-party-{}", bridge.bridge_id)),
                edge_type: EdgeType::Grounding,
                source: sec.id.clone(),
                target: case.id.clone(),
                evidence: Vec::new(),
                trigger_event: None,
                sub_question: None,
                confidence: 1.0,
                provenance: EdgeProvenance::Derived,
            },
            peer: CrossCorpusAtomRef {
                corpus_id: corpus_id.into(),
                atom_id: case.id.clone(),
                canonical_name: case.canonical_name.clone(),
            },
            trace: MatchTrace {
                detector: "outside_identifier".into(),
                signal: "cik_to_docket".into(),
                local_form: bridge.sec_cik.clone(),
                peer_form: bridge.scdb_docket.clone(),
                confidence: 1.0,
                rejected_alternatives: Vec::new(),
            },
            identifier_proof: Some(IdentifierProof {
                bridge_id: bridge.bridge_id.clone(),
                party_claim_atom_id: claim_id,
                table_sha256: table.table_sha256.clone(),
                row_sha256: row_sha.clone(),
            }),
        };
        court_edges
            .push(edge.flip_for_peer(sec.canonical_name.clone(), bridge.sec_corpus_id.clone()));
        sec_edges.push(edge);
    }
    replace_edges(
        corpus_id,
        court_atlas,
        sec_id.as_deref(),
        sec_edges,
        court_edges,
        |id| paths::index_root(id).join("atlas"),
    )?;
    Ok(table.rows.len())
}

struct EdgeUpdate {
    atlas: PathBuf,
    old: CrossCorpusEdgesFile,
    new: CrossCorpusEdgesFile,
    had_file: bool,
}

/// Replace the proof pair for this court graph. An empty table removes the
/// previous pair on both sides; it must not leave a prior corpus advertising
/// an outside identifier that the new graph no longer supports.
fn replace_edges(
    court_id: &str,
    court_atlas: &Path,
    current_sec: Option<&str>,
    sec_edges: Vec<CrossCorpusEdge>,
    court_edges: Vec<CrossCorpusEdge>,
    sec_atlas_for: impl Fn(&str) -> PathBuf,
) -> Result<(), String> {
    let old_court = read_existing(court_atlas, court_id)?;
    let mut sec_ids = BTreeSet::new();
    if let Some(id) = current_sec {
        sec_ids.insert(id.to_owned());
    }
    for edge in &old_court.edges {
        if edge.trace.detector == "outside_identifier" {
            if !valid_corpus_id(&edge.peer.corpus_id) {
                return Err("old party edge names an unsafe peer corpus ID".into());
            }
            sec_ids.insert(edge.peer.corpus_id.clone());
        }
    }
    if sec_ids.is_empty() && court_edges.is_empty() {
        return Ok(());
    }
    let mut updates = Vec::new();
    for sec_id in sec_ids {
        if !valid_corpus_id(&sec_id) {
            return Err(format!("unsafe SEC corpus ID {sec_id:?}"));
        }
        let atlas = sec_atlas_for(&sec_id);
        if !atlas.join("atoms.json").is_file() {
            if current_sec == Some(sec_id.as_str()) {
                return Err(format!("SEC corpus {sec_id} has no installed atlas"));
            }
            // The previous peer corpus was removed; dropping the court-side
            // proof is the only remaining state to repair.
            continue;
        }
        let old = read_existing(&atlas, &sec_id)?;
        let mut new = old.clone();
        new.edges.retain(|edge| {
            edge.trace.detector != "outside_identifier" || edge.peer.corpus_id != court_id
        });
        if current_sec == Some(sec_id.as_str()) {
            new.edges.extend(sec_edges.iter().cloned());
        }
        updates.push(EdgeUpdate {
            had_file: atlas.join("cross_corpus_edges.json").is_file(),
            atlas,
            old,
            new,
        });
    }
    let mut new_court = old_court;
    new_court
        .edges
        .retain(|edge| edge.trace.detector != "outside_identifier");
    new_court.edges.extend(court_edges);
    let mut written = Vec::new();
    for (i, update) in updates.iter().enumerate() {
        if let Err(e) = write_atlas_cross_corpus_edges(&update.atlas, &update.new) {
            let rollback = rollback_edges(&updates, &written);
            return Err(format!("write SEC party edges: {e}; rollback: {rollback}"));
        }
        written.push(i);
    }
    if let Err(e) = write_atlas_cross_corpus_edges(court_atlas, &new_court) {
        let rollback = rollback_edges(&updates, &written);
        return Err(format!(
            "write court party edges: {e}; SEC rollback: {rollback}"
        ));
    }
    Ok(())
}

fn rollback_edges(updates: &[EdgeUpdate], written: &[usize]) -> String {
    let mut failures = Vec::new();
    for &i in written.iter().rev() {
        let update = &updates[i];
        let restored = if update.had_file {
            write_atlas_cross_corpus_edges(&update.atlas, &update.old).map(|_| ())
        } else {
            fs::remove_file(update.atlas.join("cross_corpus_edges.json"))
        };
        if let Err(e) = restored {
            failures.push(format!("{}: {e}", update.atlas.display()));
        }
    }
    if failures.is_empty() {
        "restored prior SEC edge state".into()
    } else {
        format!("FAILED: {}", failures.join("; "))
    }
}

fn read_existing(atlas: &std::path::Path, corpus: &str) -> Result<CrossCorpusEdgesFile, String> {
    match read_atlas_cross_corpus_edges(atlas) {
        Ok(file)
            if file.schema_version == CrossCorpusEdgesFile::SCHEMA_VERSION
                && file.local_corpus_id == corpus =>
        {
            Ok(file)
        }
        Ok(_) => Err(format!(
            "{corpus}: cross-corpus edge file has a different schema or local ID"
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Ok(CrossCorpusEdgesFile::new(corpus.into(), Vec::new()))
        }
        Err(e) => Err(format!("{corpus}: cross-corpus edge file: {e}")),
    }
}

// SEC metadata commonly carries the ten-digit presentation CIK. The bridge
// keeps the numeric identity without leading zeroes, so compare their digits
// rather than their display width; names never enter this comparison.
fn cik_matches(value: &str, normalized: &str) -> bool {
    let digits = value.trim();
    !digits.is_empty()
        && digits.len() <= 10
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.trim_start_matches('0') == normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_presentation_cik_matches_numeric_bridge_identity() {
        assert!(cik_matches("0000021344", "21344"));
        assert!(cik_matches("21344", "21344"));
        assert!(!cik_matches("0000000000", "21344"));
        assert!(!cik_matches("Acme", "21344"));
        assert!(!cik_matches("00000021344", "21344"));
    }

    #[test]
    fn removing_the_last_table_row_removes_both_proofs_but_keeps_name_edges() {
        let root = tempfile::tempdir().unwrap();
        let sec = root.path().join("sec/atlas");
        let court = root.path().join("court/atlas");
        fs::create_dir_all(&sec).unwrap();
        fs::write(sec.join("atoms.json"), b"{}").unwrap();
        let proof = CrossCorpusEdge {
            edge: Edge {
                id: EdgeId::from_raw("party-proof"),
                edge_type: EdgeType::Grounding,
                source: AtomId::from_raw("sec-company"),
                target: AtomId::from_raw("court-case"),
                evidence: Vec::new(),
                trigger_event: None,
                sub_question: None,
                confidence: 1.0,
                provenance: EdgeProvenance::Derived,
            },
            peer: CrossCorpusAtomRef {
                corpus_id: "court".into(),
                atom_id: AtomId::from_raw("court-case"),
                canonical_name: "Case".into(),
            },
            trace: MatchTrace {
                detector: "outside_identifier".into(),
                signal: "cik_to_docket".into(),
                local_form: "123".into(),
                peer_form: "No. 1".into(),
                confidence: 1.0,
                rejected_alternatives: Vec::new(),
            },
            identifier_proof: Some(IdentifierProof {
                bridge_id: "bridge".into(),
                party_claim_atom_id: AtomId::from_raw("claim"),
                table_sha256: "a".repeat(64),
                row_sha256: "b".repeat(64),
            }),
        };
        let mut name = proof.clone();
        name.edge.id = EdgeId::from_raw("name-edge");
        name.trace.detector = "grounding".into();
        name.identifier_proof = None;
        write_atlas_cross_corpus_edges(
            &sec,
            &CrossCorpusEdgesFile::new("sec".into(), vec![proof.clone(), name.clone()]),
        )
        .unwrap();
        write_atlas_cross_corpus_edges(
            &court,
            &CrossCorpusEdgesFile::new(
                "court".into(),
                vec![
                    proof.flip_for_peer("Company".into(), "sec".into()),
                    name.flip_for_peer("Company".into(), "sec".into()),
                ],
            ),
        )
        .unwrap();
        replace_edges("court", &court, None, Vec::new(), Vec::new(), |id| {
            root.path().join(id).join("atlas")
        })
        .unwrap();
        for atlas in [&sec, &court] {
            let after = read_atlas_cross_corpus_edges(atlas).unwrap();
            assert_eq!(after.edges.len(), 1);
            assert_eq!(after.edges[0].trace.detector, "grounding");
            assert_eq!(after.edges[0].edge.id.as_str(), "name-edge");
        }
    }
}
