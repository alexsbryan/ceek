// SPDX-License-Identifier: AGPL-3.0-or-later
//! A two-corpus link exists only when the sealed party path, court claim,
//! reciprocal edge proofs and both current source snapshots agree.

use std::collections::{BTreeMap, HashMap};

use corpus_engine_atlas_reader::cross_corpus::{CrossCorpusEdge, IdentifierProof};
use corpus_engine_atlas_reader::party_bridge::PartyBridgeRow;
use serde_json::{Value, json};
use understanding_vocab::atoms::AtomId;

use super::{Side, normalize_cik, valid_bridge_file};

pub(super) fn identifier_links(
    local: &Side,
    peer: &Side,
) -> Result<(Vec<Value>, Vec<Value>), String> {
    if let Some(e) = local
        .bridge_error
        .as_ref()
        .or(peer.bridge_error.as_ref())
        .or(peer.table_error.as_ref())
    {
        return Err(format!("malformed party bridge: {e}"));
    }
    for side in [local, peer] {
        if side
            .bridges
            .as_ref()
            .is_some_and(|file| !valid_bridge_file(file, &side.corpus))
        {
            return Err(format!(
                "malformed party bridge: {} edge file has a different schema or local corpus ID",
                side.corpus
            ));
        }
    }
    let Some(table) = peer.table.as_ref() else {
        return Ok((
            Vec::new(),
            vec![json!({"code": "missing_party_relation",
            "reason": "court recipe declares no installed party bridge table"})],
        ));
    };
    let (Some(left), Some(right)) = (
        local
            .bridges
            .as_ref()
            .filter(|f| valid_bridge_file(f, &local.corpus)),
        peer.bridges
            .as_ref()
            .filter(|f| valid_bridge_file(f, &peer.corpus)),
    ) else {
        return Ok((
            Vec::new(),
            vec![json!({"code": "missing_procedural_hop",
            "reason": "reciprocal outside-identifier edges are absent"})],
        ));
    };
    let (Some(left_hash), Some(right_hash), Some(local_recipe), Some(peer_recipe)) = (
        local.bridge_hash.as_ref(),
        peer.bridge_hash.as_ref(),
        local.recipe_hash.as_ref(),
        peer.recipe_hash.as_ref(),
    ) else {
        return Ok((
            Vec::new(),
            vec![json!({"code": "missing_source",
            "reason": "registered recipe or bridge file bytes are absent"})],
        ));
    };
    let mut links = Vec::new();
    let mut gaps = Vec::new();
    let peer_rows: HashMap<&str, &Value> = peer.out["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["atom_id"].as_str().map(|id| (id, row)))
        .collect();
    for sec_row in local.out["rows"].as_array().into_iter().flatten() {
        let Some(sec_id) = sec_row["atom_id"].as_str() else {
            continue;
        };
        let Some(cik) = sec_row["attributes"]["cik"]
            .as_str()
            .and_then(normalize_cik)
        else {
            gaps.push(json!({"code": "missing_cik", "local_atom": sec_id}));
            continue;
        };
        let candidates: Vec<_> = table
            .rows
            .iter()
            .filter(|(r, _)| {
                r.sec_cik == cik
                    && r.sec_corpus_id == local.corpus
                    && r.court_corpus_id == peer.corpus
            })
            .collect();
        if candidates.is_empty() {
            gaps.push(
                json!({"code": "missing_party_relation", "local_atom": sec_id,
                "cik": cik, "reason": "no source-pinned party path for this CIK and corpus pair"}),
            );
            continue;
        }
        let mut matches = BTreeMap::<(String, String), Value>::new();
        for (bridge, row_sha) in candidates {
            if local.out["coverage"]["snapshot"]["source"] != bridge.sec_source_snapshot
                || peer.out["coverage"]["snapshot"]["source"] != bridge.court_source_snapshot
            {
                return Err(format!(
                    "snapshot_mismatch: bridge {} names a different source snapshot",
                    bridge.bridge_id
                ));
            }
            verify_document_pins(bridge, local, peer)?;
            let case = peer_rows.values().find(|row| {
                row["attributes"]["case_id"] == bridge.scdb_case_id
                    && row["attributes"]["docket"] == bridge.scdb_docket
                    && row["attributes"]["cite"] == bridge.scdb_us_cite
            });
            let Some(case) = case else {
                gaps.push(json!({"code": "missing_scdb_key", "local_atom": sec_id,
                    "bridge_id": bridge.bridge_id}));
                continue;
            };
            let Some(case_id) = case["atom_id"].as_str() else {
                continue;
            };
            let Some(claim_id) = party_claim(peer, case_id, bridge, &table.table_sha256, row_sha)
            else {
                gaps.push(json!({"code": "missing_party_relation", "local_atom": sec_id,
                    "bridge_id": bridge.bridge_id, "reason": "court graph has no receipted company-party claim"}));
                continue;
            };
            if !row_cites_current(sec_row, None) || !row_cites_current(case, Some(&claim_id)) {
                return Err(format!(
                    "stale_source_pin: selected SEC or court row cites a claim whose original pin is not current ({})",
                    bridge.bridge_id
                ));
            }
            let proof = IdentifierProof {
                bridge_id: bridge.bridge_id.clone(),
                party_claim_atom_id: AtomId::from_raw(claim_id.clone()),
                table_sha256: table.table_sha256.clone(),
                row_sha256: row_sha.clone(),
            };
            let edge = left.edges.iter().find(|e| {
                e.edge.source.as_str() == sec_id
                    && e.peer.corpus_id == peer.corpus
                    && e.peer.atom_id.as_str() == case_id
                    && proof_edge(e, &proof, &cik, bridge, true)
            });
            let mirror = right.edges.iter().find(|e| {
                e.edge.source.as_str() == case_id
                    && e.peer.corpus_id == local.corpus
                    && e.peer.atom_id.as_str() == sec_id
                    && proof_edge(e, &proof, &cik, bridge, false)
            });
            for (side, source_id, target_corpus, target_id) in [
                (left, sec_id, peer.corpus.as_str(), case_id),
                (right, case_id, local.corpus.as_str(), sec_id),
            ] {
                if side.edges.iter().any(|e| {
                    e.trace.detector == "outside_identifier"
                        && e.edge.source.as_str() == source_id
                        && e.peer.corpus_id == target_corpus
                        && e.peer.atom_id.as_str() == target_id
                        && e.identifier_proof.as_ref().is_some_and(|p| p != &proof)
                }) {
                    return Err(format!(
                        "malformed party bridge: {} edge has a conflicting proof for {}",
                        side.local_corpus_id, bridge.bridge_id
                    ));
                }
            }
            let (Some(edge), Some(mirror)) = (edge, mirror) else {
                gaps.push(json!({"code": "missing_procedural_hop", "local_atom": sec_id,
                    "bridge_id": bridge.bridge_id, "reason": "matching reciprocal proof edges are absent"}));
                continue;
            };
            matches.insert(
                (bridge.scdb_case_id.clone(), bridge.scotus_role.clone()),
                json!({
                    "local": sec_row, "peer": case,
                    "identifiers": {"cik": cik, "scdb_case_id": bridge.scdb_case_id,
                        "docket": bridge.scdb_docket, "cite": bridge.scdb_us_cite},
                    "party_role": bridge.scotus_role,
                    "party_claim_atom_id": claim_id,
                    "proof": bridge,
                    "table_sha256": table.table_sha256, "row_sha256": row_sha,
                    "bridge_files": {"local_sha256": left_hash, "peer_sha256": right_hash,
                        "local_edge": edge.edge.id, "peer_edge": mirror.edge.id},
                    "versions": {"local_recipe_sha256": local_recipe,
                        "peer_recipe_sha256": peer_recipe,
                        "local_atlas": local.atlas_hashes, "peer_atlas": peer.atlas_hashes,
                        "local_snapshot": local.out["coverage"]["snapshot"],
                        "peer_snapshot": peer.out["coverage"]["snapshot"]}
                }),
            );
        }
        if matches.len() > 1 {
            gaps.push(json!({"code": "ambiguous_bridge", "local_atom": sec_id,
                "candidates": matches.len()}));
        } else {
            links.extend(matches.into_values());
        }
    }
    Ok((links, gaps))
}

fn row_cites_current(row: &Value, verified_party_claim: Option<&str>) -> bool {
    row["cites"].as_array().into_iter().flatten().all(|cite| {
        cite["pin_status"] == "current"
            || verified_party_claim.is_some_and(|id| cite["claim"].as_str() == Some(id))
    })
}

fn proof_edge(
    edge: &CrossCorpusEdge,
    proof: &IdentifierProof,
    cik: &str,
    bridge: &PartyBridgeRow,
    sec_side: bool,
) -> bool {
    if edge.identifier_proof.as_ref() != Some(proof) || edge.trace.detector != "outside_identifier"
    {
        return false;
    }
    let court_value = match edge.trace.signal.as_str() {
        "cik_to_docket" => &bridge.scdb_docket,
        "cik_to_citation" => &bridge.scdb_us_cite,
        _ => return false,
    };
    if sec_side {
        normalize_cik(&edge.trace.local_form).as_deref() == Some(cik)
            && edge.trace.peer_form == *court_value
    } else {
        edge.trace.local_form == *court_value
            && normalize_cik(&edge.trace.peer_form).as_deref() == Some(cik)
    }
}

fn verify_document_pins(bridge: &PartyBridgeRow, sec: &Side, court: &Side) -> Result<(), String> {
    for hop in &bridge.hops {
        let Some(pin) = &hop.document_pin else {
            continue;
        };
        let side = if pin.corpus_id == sec.corpus {
            sec
        } else if pin.corpus_id == court.corpus {
            court
        } else {
            return Err(format!(
                "stale_source_pin: unknown corpus {}",
                pin.corpus_id
            ));
        };
        let Some(rows) = side.current.get(&pin.document_id) else {
            return Err(format!(
                "missing_source: document {} is absent",
                pin.document_id
            ));
        };
        let [row] = rows.as_slice() else {
            return Err(format!(
                "stale_source_pin: document {} is ambiguous",
                pin.document_id
            ));
        };
        if row.1 != pin.text_sha256 || row.2 != pin.record_sha256 {
            return Err(format!(
                "stale_source_pin: document {} changed",
                pin.document_id
            ));
        }
    }
    Ok(())
}

fn party_claim(
    peer: &Side,
    case_id: &str,
    bridge: &PartyBridgeRow,
    table_sha: &str,
    row_sha: &str,
) -> Option<String> {
    let company_ids: Vec<String> = peer
        .atoms
        .iter()
        .filter_map(|atom| {
            let value = serde_json::to_value(atom).ok()?;
            if value["atom_type"] == "Entity"
                && value["data"]["entity_type"] == "company"
                && value["data"]["attributes"]["cik"] == bridge.sec_cik
            {
                value["data"]["id"].as_str().map(str::to_owned)
            } else {
                None
            }
        })
        .collect();
    if company_ids.len() != 1 {
        return None;
    }
    let matches: Vec<String> = peer
        .atoms
        .iter()
        .filter_map(|atom| {
            let value = serde_json::to_value(atom).ok()?;
            let data = &value["data"];
            let receipt = &data["attributes"]["__derived_by_party_bridge"];
            if value["atom_type"] == "Claim"
                && data["claim_kind"] == "party_in_case"
                && data["subject"] == case_id
                && data["attributes"]["company"] == company_ids[0]
                && data["attributes"]["role"] == bridge.scotus_role
                && receipt["bridge_id"] == bridge.bridge_id
                && receipt["table_sha256"] == table_sha
                && receipt["row_sha256"] == row_sha
                && data["evidence"].as_array().is_some_and(|citations| {
                    citations.iter().any(|citation| {
                        citation["chunk_id"] == format!("party-table:{table_sha}:{row_sha}")
                    })
                })
            {
                data["id"].as_str().map(str::to_owned)
            } else {
                None
            }
        })
        .collect();
    let [only] = matches.as_slice() else {
        return None;
    };
    Some(only.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use corpus_engine_atlas_reader::cross_corpus::{
        CrossCorpusAtomRef, CrossCorpusEdgesFile, MatchTrace,
    };
    use corpus_engine_atlas_reader::party_bridge::LoadedPartyBridges;
    use understanding_vocab::atoms::{AtomEnvelope, ChunkRef};
    use understanding_vocab::edges::{Edge, EdgeId, EdgeProvenance, EdgeType};

    fn fixture() -> (Side, Side) {
        let bridge: PartyBridgeRow = serde_json::from_value(json!({
            "schema": "party_bridge_v1", "bridge_id": "bridge-one", "sec_cik": "123",
            "scdb_case_id": "2001-001", "scdb_docket": "No. 01-2",
            "scdb_us_cite": "123 U.S. 45", "scotus_role": "petitioner",
            "scotus_party": {"docket": "No. 01-2", "role": "petitioner", "pins": []},
            "sec_corpus_id": "sec", "sec_source_snapshot": "a".repeat(64),
            "court_corpus_id": "court", "court_source_snapshot": "b".repeat(64),
            "hops": []
        }))
        .unwrap();
        let proof = IdentifierProof {
            bridge_id: bridge.bridge_id.clone(),
            party_claim_atom_id: AtomId::from_raw("claim-party"),
            table_sha256: "c".repeat(64),
            row_sha256: "d".repeat(64),
        };
        let edge = CrossCorpusEdge {
            edge: Edge {
                id: EdgeId::from_raw("cc-party"),
                edge_type: EdgeType::Grounding,
                source: AtomId::from_raw("entity-sec"),
                target: AtomId::from_raw("entity-case"),
                evidence: vec![ChunkRef::new("proof", None)],
                trigger_event: None,
                sub_question: None,
                confidence: 1.0,
                provenance: EdgeProvenance::Derived,
            },
            peer: CrossCorpusAtomRef {
                corpus_id: "court".into(),
                atom_id: AtomId::from_raw("entity-case"),
                canonical_name: "Case".into(),
            },
            trace: MatchTrace {
                detector: "outside_identifier".into(),
                signal: "cik_to_docket".into(),
                local_form: "123".into(),
                peer_form: "No. 01-2".into(),
                confidence: 1.0,
                rejected_alternatives: Vec::new(),
            },
            identifier_proof: Some(proof),
        };
        let mirror = edge.flip_for_peer("CIK 123".into(), "sec".into());
        let company: AtomEnvelope = serde_json::from_value(json!({"atom_type": "Entity", "data": {
            "id": "entity-company", "canonical_name": "CIK 123", "entity_type": "company",
            "first_appearance": {"chunk_id": "table:bridge"}, "description": "",
            "salience": 0.0, "enrichment_depth": "structural", "attributes": {"cik": "123"}
        }}))
        .unwrap();
        let claim: AtomEnvelope = serde_json::from_value(json!({"atom_type": "Claim", "data": {
            "id": "claim-party", "content": "party", "discourse_act": "assert",
            "epistemic_status": "attributed", "scope": "contextual", "subject": "entity-case",
            "evidence": [{"chunk_id": format!("party-table:{}:{}", "c".repeat(64), "d".repeat(64))}],
            "attributes": {"company": "entity-company", "role": "petitioner",
                "__derived_by_party_bridge": {"bridge_id": "bridge-one",
                    "table_sha256": "c".repeat(64), "row_sha256": "d".repeat(64)}},
            "claim_kind": "party_in_case", "enrichment_depth": "structural"
        }}))
        .unwrap();
        let sec = Side {
            corpus: "sec".into(),
            out: json!({"rows": [{"atom_id": "entity-sec", "attributes": {"cik": "123"}}],
                "coverage": {"snapshot": {"source": "a".repeat(64)}}}),
            current: HashMap::new(),
            atoms: Vec::new(),
            bridges: Some(CrossCorpusEdgesFile::new("sec".into(), vec![edge])),
            bridge_hash: Some("e".repeat(64)),
            bridge_error: None,
            table: None,
            table_error: None,
            recipe_hash: Some("f".repeat(64)),
            atlas_hashes: BTreeMap::new(),
        };
        let court = Side {
            corpus: "court".into(),
            out: json!({"rows": [{"atom_id": "entity-case", "attributes": {
                "case_id": "2001-001", "docket": "No. 01-2", "cite": "123 U.S. 45"}}],
                "coverage": {"snapshot": {"source": "b".repeat(64)}}}),
            current: HashMap::new(),
            atoms: vec![company, claim],
            bridges: Some(CrossCorpusEdgesFile::new("court".into(), vec![mirror])),
            bridge_hash: Some("e".repeat(64)),
            bridge_error: None,
            table: Some(LoadedPartyBridges {
                table_sha256: "c".repeat(64),
                rows: vec![(bridge, "d".repeat(64))],
            }),
            table_error: None,
            recipe_hash: Some("f".repeat(64)),
            atlas_hashes: BTreeMap::new(),
        };
        (sec, court)
    }

    #[test]
    fn a_name_label_cannot_replace_table_claim_and_reciprocal_proof() {
        let (mut sec, court) = fixture();
        assert_eq!(identifier_links(&sec, &court).unwrap().0.len(), 1);
        sec.bridges.as_mut().unwrap().edges[0].identifier_proof = None;
        assert!(identifier_links(&sec, &court).unwrap().0.is_empty());
        sec.bridges.as_mut().unwrap().edges[0].trace.detector = "grounding".into();
        assert!(identifier_links(&sec, &court).unwrap().0.is_empty());
        let (mut sec, court) = fixture();
        sec.bridges.as_mut().unwrap().edges[0]
            .identifier_proof
            .as_mut()
            .unwrap()
            .row_sha256 = "0".repeat(64);
        assert!(
            identifier_links(&sec, &court)
                .unwrap_err()
                .contains("conflicting proof")
        );
        let (sec, mut court_with_claim) = fixture();
        court_with_claim.atoms.pop();
        assert!(
            identifier_links(&sec, &court_with_claim)
                .unwrap()
                .0
                .is_empty()
        );
        let (sec, mut court_without_table_cite) = fixture();
        if let AtomEnvelope::Claim(claim) = &mut court_without_table_cite.atoms[1] {
            claim.evidence.clear();
        }
        assert!(
            identifier_links(&sec, &court_without_table_cite)
                .unwrap()
                .0
                .is_empty()
        );
        let (sec, mut court) = fixture();
        court.out["coverage"]["snapshot"]["source"] = json!("stale");
        assert!(
            identifier_links(&sec, &court)
                .unwrap_err()
                .contains("snapshot_mismatch")
        );
        let (mut sec, court) = fixture();
        sec.out["rows"][0]["cites"] = json!([{"claim": "old-claim", "pin_status": "changed"}]);
        assert!(
            identifier_links(&sec, &court)
                .unwrap_err()
                .contains("stale_source_pin")
        );
    }
}
