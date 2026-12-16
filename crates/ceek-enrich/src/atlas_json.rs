// SPDX-License-Identifier: AGPL-3.0-or-later
//! `ceek-enrich atlas <corpus> --json`: a corpus's resolved atlas as a small,
//! versioned surface (`cec-atlas/1`), so a periphery reads it through the
//! engine and not by parsing `atlas/atoms.json` (operator Addition,
//! 2026-11-13, for cityhall's review finding 2: the page's audit gate rested
//! on the atoms file's unversioned, engine-private shape).
//!
//! What it gives, and only this:
//! - each entity: its id, type, name, and attributes as plain values (a
//!   stored `{value}` or a list of them flattened; keys the engine keeps for
//!   itself, `__…`, left out);
//! - each claim: its id, kind, subject (id and name), document, quote, and
//!   each field it carries: the value the reading established (`value`, from
//!   a reading whose status is "supported", else the field's stored literal),
//!   and, when the field is a reference RESOLVE decided, the record (`record`
//!   and `record_name`). A field the reading did not establish has no value:
//!   never the reading's status object as one.
//! - the atoms file's sha256, so two builds can be compared.
//!
//! The engine's own shape stays the engine's: this reads it in one place.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use sovereign_enrichment_catalog::paths;

pub const FORMAT: &str = "cec-atlas/1";

pub fn run(args: &[String]) -> i32 {
    let Some(corpus) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("usage: ceek-enrich atlas <corpus> --json");
        return 2;
    };
    if !args.iter().any(|a| a == "--json") {
        eprintln!("usage: ceek-enrich atlas <corpus> --json  (the atlas is given as JSON only)");
        return 2;
    }
    let path = paths::indexes_dir().join(corpus).join("atlas/atoms.json");
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: no atlas for `{corpus}` ({}: {e})", path.display());
            return 1;
        }
    };
    match project(corpus, &bytes) {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            eprintln!("error: {}: {e}", path.display());
            1
        }
    }
}

/// The atlas as `cec-atlas/1`, from the atoms file's bytes.
pub fn project(corpus: &str, bytes: &[u8]) -> Result<Value, String> {
    let atoms: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let list = atoms["atoms"].as_array().ok_or("no `atoms` list")?;
    let mut names: HashMap<&str, &str> = HashMap::new();
    for a in list.iter().filter(|a| a["atom_type"] == "Entity") {
        if let (Some(id), Some(n)) = (
            a["data"]["id"].as_str(),
            a["data"]["canonical_name"].as_str(),
        ) {
            names.insert(id, n);
        }
    }
    let mut entities = Vec::new();
    let mut claims = Vec::new();
    for a in list {
        let d = &a["data"];
        match a["atom_type"].as_str() {
            Some("Entity") => {
                let attributes: Map<String, Value> = d["attributes"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .filter(|(k, _)| !k.starts_with("__"))
                    .filter_map(|(k, v)| plain(v).map(|p| (k.clone(), p)))
                    .collect();
                entities.push(json!({
                    "id": d["id"],
                    "type": d["entity_type"],
                    "name": d["canonical_name"],
                    "attributes": attributes,
                }));
            }
            Some("Claim") => {
                let attrs = &d["attributes"];
                let read = attrs["__document_read_fields"].as_object();
                let mut fields: BTreeMap<String, Value> = BTreeMap::new();
                let mut keys: Vec<&String> = attrs
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| k)
                    .filter(|k| {
                        !k.starts_with("__") && *k != "document_id" && *k != "document_date"
                    })
                    .collect();
                keys.extend(read.into_iter().flatten().map(|(k, _)| k));
                keys.sort();
                keys.dedup();
                for k in keys {
                    let stored = attrs.get(k).filter(|v| !v.is_null());
                    let record = stored
                        .and_then(Value::as_str)
                        .filter(|s| names.contains_key(s));
                    let reading = read.and_then(|r| r.get(k.as_str()));
                    let read_value = reading
                        .filter(|r| r["status"] == "supported")
                        .and_then(|r| r.get("value"))
                        .filter(|v| !v.is_null())
                        .and_then(plain);
                    let literal = stored.filter(|_| record.is_none()).and_then(plain);
                    fields.insert(
                        k.clone(),
                        json!({
                            "value": read_value.or(literal),
                            "record": record,
                            "record_name": record.and_then(|r| names.get(r)),
                            "status": reading.and_then(|r| r.get("status")),
                        }),
                    );
                }
                let document_id = attrs["document_id"]
                    .as_str()
                    .or_else(|| d["evidence"][0]["source_doc_id"].as_str());
                let subject = d["subject"].as_str();
                claims.push(json!({
                    "id": d["id"],
                    "kind": d["claim_kind"],
                    "subject": subject,
                    "subject_name": subject.and_then(|s| names.get(s)),
                    "document_id": document_id,
                    "quote": d["quotable_excerpt"],
                    "fields": fields,
                }));
            }
            _ => {}
        }
    }
    Ok(json!({
        "format": FORMAT,
        "corpus": corpus,
        "atoms_sha256": format!("{:x}", Sha256::digest(bytes)),
        "schema_version": atoms["schema_version"],
        "entities": entities,
        "claims": claims,
    }))
}

/// A stored attribute as a plain value: a string, number or bool as it is; a
/// `{value: x}` as x; a list as the list of its plain items; anything else
/// (an object the engine keeps for itself) as none.
pub(crate) fn plain(v: &Value) -> Option<Value> {
    match v {
        Value::String(_) | Value::Number(_) | Value::Bool(_) => Some(v.clone()),
        Value::Object(o) => o.get("value").and_then(plain),
        Value::Array(items) => {
            let p: Vec<Value> = items.iter().filter_map(plain).collect();
            (!p.is_empty()).then_some(Value::Array(p))
        }
        Value::Null => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atoms() -> Vec<u8> {
        serde_json::to_vec(&json!({"schema_version": 3, "atoms": [
            {"atom_type": "Entity", "data": {"id": "e-item", "entity_type": "item", "canonical_name": "Tax Levy",
                "attributes": {"file_number": {"value": "AR2026-001"}, "document_count": 1, "__folds": {"x": 1}}}},
            {"atom_type": "Entity", "data": {"id": "e-c", "entity_type": "concern", "canonical_name": "housing and tenants", "attributes": {}}},
            {"atom_type": "Claim", "data": {"id": "c1", "claim_kind": "effect", "subject": "e-item",
                "quotable_excerpt": "Tax Levy For Voter-Approved Indebtedness",
                "attributes": {"document_id": "AR2026-001-v1", "concern": "e-c",
                    "__document_read_fields": {
                        "concern": {"status": "supported", "value": "housing and tenants"},
                        "affected": {"status": "unknown", "reason": "\"real and personal property\" is neither a party nor words it holds"},
                        "amount": {"status": "supported", "value": 4133013}}}}}
        ]}))
        .unwrap()
    }

    #[test]
    fn a_claim_gives_its_reading_and_its_record_never_a_status_as_a_value() {
        let v = project("x", &atoms()).unwrap();
        assert_eq!(v["format"], FORMAT);
        let e = &v["entities"][0];
        assert_eq!(
            e["attributes"]["file_number"], "AR2026-001",
            "a {{value}} flattened"
        );
        assert!(
            e["attributes"].get("__folds").is_none(),
            "the engine's own keys left out"
        );
        let c = &v["claims"][0];
        assert_eq!(c["subject_name"], "Tax Levy");
        assert_eq!(c["document_id"], "AR2026-001-v1");
        assert_eq!(c["fields"]["concern"]["record"], "e-c");
        assert_eq!(c["fields"]["concern"]["record_name"], "housing and tenants");
        assert_eq!(c["fields"]["amount"]["value"], 4133013);
        // A reading the window did not establish has no value: not its
        // status object, whose `reason` text a reader would take for words.
        assert!(c["fields"]["affected"]["value"].is_null());
        assert_eq!(c["fields"]["affected"]["status"], "unknown");
        assert_eq!(v["atoms_sha256"].as_str().unwrap().len(), 64);
    }
}
