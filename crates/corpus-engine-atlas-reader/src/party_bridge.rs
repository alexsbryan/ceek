// SPDX-License-Identifier: AGPL-3.0-or-later
//! The installed, source-pinned numeric party path used by two-corpus queries.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use understanding_vocab::ontology::party_bridge::PartyBridgesDecl;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartyBridgeRow {
    pub schema: String,
    pub bridge_id: String,
    pub sec_cik: String,
    pub scdb_case_id: String,
    pub scdb_docket: String,
    pub scdb_us_cite: String,
    pub scotus_role: String,
    pub scotus_party: ScotusParty,
    pub sec_corpus_id: String,
    pub sec_source_snapshot: String,
    pub court_corpus_id: String,
    pub court_source_snapshot: String,
    pub hops: Vec<BridgeHop>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScotusParty {
    pub docket: String,
    pub role: String,
    pub pins: Vec<SourcePin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeHop {
    pub from: BridgeIdentifier,
    pub to: BridgeIdentifier,
    pub relation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_role: Option<String>,
    pub pins: Vec<SourcePin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_pin: Option<CorpusDocumentPin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BridgeIdentifier {
    pub kind: String,
    pub namespace: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourcePin {
    pub source_uri: String,
    pub issuing_body: String,
    pub source_revision: String,
    pub local_path: String,
    pub file_sha256: String,
    pub byte_start: u64,
    pub byte_end: u64,
    pub span_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusDocumentPin {
    pub corpus_id: String,
    pub document_id: String,
    pub text_sha256: String,
    pub record_sha256: String,
}

#[derive(Debug)]
pub struct LoadedPartyBridges {
    pub table_sha256: String,
    pub rows: Vec<(PartyBridgeRow, String)>,
}

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn lowercase_sha(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn valid_corpus_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn exact_identifier(text: &str, value: &str) -> bool {
    text.match_indices(value).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + value.len()..].chars().next();
        let continues = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/');
        !before.is_some_and(continues) && !after.is_some_and(continues)
    })
}

fn exact_cik(text: &str, normalized: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit()).any(|digits| {
        !digits.is_empty() && digits.len() <= 10 && digits.trim_start_matches('0') == normalized
    })
}

fn identifier_occurs(text: &str, identifier: &BridgeIdentifier) -> bool {
    if identifier.kind == "cik" {
        exact_cik(text, &identifier.value)
    } else {
        exact_identifier(text, &identifier.value)
    }
}

fn relative_inside(root: &Path, name: &str) -> Result<PathBuf, String> {
    let relative = Path::new(name);
    if name.is_empty()
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(format!(
            "source path {name:?} must be relative inside the recipe"
        ));
    }
    let canonical_root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let path = root.join(relative);
    let canonical_path = path
        .canonicalize()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if !canonical_path.starts_with(canonical_root) {
        return Err(format!("source path {name:?} escapes the installed recipe"));
    }
    Ok(canonical_path)
}

pub fn read_table(root: &Path, decl: &PartyBridgesDecl) -> Result<LoadedPartyBridges, String> {
    if !lowercase_sha(&decl.sha256) {
        return Err("party_bridges.sha256 is not lowercase SHA-256".into());
    }
    let path = relative_inside(root, &decl.path)?;
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let table_sha256 = sha256(&bytes);
    if table_sha256 != decl.sha256 {
        return Err(format!(
            "party bridge table changed: expected {}, found {table_sha256}",
            decl.sha256
        ));
    }
    let mut rows = Vec::new();
    let mut identities = BTreeSet::new();
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let row: PartyBridgeRow =
            serde_json::from_slice(line).map_err(|e| format!("party bridge row {}: {e}", i + 1))?;
        let row_sha256 = canonical_row_sha256(&row)?;
        verify_row(root, &row).map_err(|e| format!("party bridge row {}: {e}", i + 1))?;
        if !identities.insert((row.sec_cik.clone(), row.scdb_case_id.clone())) {
            return Err(format!(
                "party bridge row {} repeats a CIK/case relation",
                i + 1
            ));
        }
        rows.push((row, row_sha256));
    }
    Ok(LoadedPartyBridges { table_sha256, rows })
}

pub fn canonical_row_sha256(row: &PartyBridgeRow) -> Result<String, String> {
    serde_json::to_vec(row)
        .map(|bytes| sha256(&bytes))
        .map_err(|e| format!("serialize party bridge row: {e}"))
}

fn expected_bridge_id(row: &PartyBridgeRow) -> Result<String, String> {
    let mut value = serde_json::to_value(row).map_err(|e| format!("serialize bridge: {e}"))?;
    value
        .as_object_mut()
        .ok_or("bridge row is not an object")?
        .remove("bridge_id");
    serde_json::to_vec(&value)
        .map(|bytes| sha256(&bytes))
        .map_err(|e| format!("serialize bridge identity: {e}"))
}

pub fn verify_row(root: &Path, row: &PartyBridgeRow) -> Result<(), String> {
    if row.schema != "party_bridge_v1" || row.bridge_id != expected_bridge_id(row)? {
        return Err("bridge schema or canonical bridge_id does not match".into());
    }
    let cik = &row.sec_cik;
    if cik.is_empty()
        || cik.len() > 10
        || cik.starts_with('0')
        || !cik.bytes().all(|b| b.is_ascii_digit())
    {
        return Err("SEC CIK must be 1–10 normalized decimal digits".into());
    }
    for (name, value) in [
        ("SCDB case ID", &row.scdb_case_id),
        ("SCDB docket", &row.scdb_docket),
        ("SCDB U.S. citation", &row.scdb_us_cite),
        ("SEC corpus", &row.sec_corpus_id),
        ("court corpus", &row.court_corpus_id),
    ] {
        if value.trim().is_empty() {
            return Err(format!("{name} is missing"));
        }
    }
    if !valid_corpus_id(&row.sec_corpus_id) || !valid_corpus_id(&row.court_corpus_id) {
        return Err("party bridge corpus IDs must be safe single path components".into());
    }
    for (name, value) in [
        ("SEC source snapshot", &row.sec_source_snapshot),
        ("court source snapshot", &row.court_source_snapshot),
    ] {
        if !lowercase_sha(value) {
            return Err(format!("{name} is not SHA-256"));
        }
    }
    if !matches!(row.scotus_role.as_str(), "petitioner" | "respondent")
        || row.scotus_party.role != row.scotus_role
        || row.scotus_party.docket != row.scdb_docket
    {
        return Err("Supreme Court party role or docket conflicts with SCDB row".into());
    }
    if row.hops.is_empty() || row.hops[0].relation != "filer_party" {
        return Err("the first hop must assert filer_party".into());
    }
    let first = &row.hops[0].from;
    if first.kind != "cik" || first.namespace != "sec:cik" || first.value != *cik {
        return Err("the first hop must start at the SEC CIK".into());
    }
    if !matches!(row.hops[0].to.kind.as_str(), "docket" | "us_cite") {
        return Err("the filer-party hop must reach a numeric docket or U.S. citation".into());
    }
    for (n, hop) in row.hops.iter().enumerate() {
        for identifier in [&hop.from, &hop.to] {
            if !matches!(
                identifier.kind.as_str(),
                "cik" | "docket" | "scdb_case_id" | "us_cite"
            ) || identifier.namespace.trim().is_empty()
                || identifier.value.trim().is_empty()
            {
                return Err(format!("hop {} has an unknown or empty identifier", n + 1));
            }
            let namespace_ok = match identifier.kind.as_str() {
                "cik" => identifier.namespace == "sec:cik",
                "scdb_case_id" => identifier.namespace == "scdb:case_id",
                "docket" => {
                    identifier.namespace.contains(':') && identifier.namespace.ends_with(":docket")
                }
                "us_cite" => {
                    identifier.namespace.contains(':') && identifier.namespace.ends_with(":cite")
                }
                _ => false,
            };
            if !namespace_ok {
                return Err(format!(
                    "hop {} has an identifier in the wrong namespace",
                    n + 1
                ));
            }
        }
        if !matches!(
            hop.relation.as_str(),
            "filer_party" | "appeal_of" | "reported_as" | "scdb_row"
        ) {
            return Err(format!("hop {} has an unknown relation", n + 1));
        }
        if hop.relation == "filer_party" {
            if n != 0
                || hop.from.kind != "cik"
                || !matches!(hop.to.kind.as_str(), "docket" | "us_cite")
            {
                return Err(format!(
                    "hop {} is not a CIK-to-court filer-party step",
                    n + 1
                ));
            }
            if !hop.party_role.as_deref().is_some_and(|r| {
                matches!(
                    r,
                    "plaintiff"
                        | "defendant"
                        | "appellant"
                        | "appellee"
                        | "petitioner"
                        | "respondent"
                )
            }) {
                return Err(format!("hop {} has no declared filer party role", n + 1));
            }
        } else if hop.party_role.is_some() {
            return Err(format!("hop {} has party_role outside filer_party", n + 1));
        }
        if hop.relation == "appeal_of" && !(hop.from.kind == "docket" && hop.to.kind == "docket") {
            return Err(format!("hop {} appeal_of must connect two dockets", n + 1));
        }
        if hop.relation == "reported_as" && !(hop.from.kind == "docket" && hop.to.kind == "us_cite")
        {
            return Err(format!(
                "hop {} reported_as must connect a docket to U.S. Reports",
                n + 1
            ));
        }
        if hop.relation == "scdb_row"
            && (n != row.hops.len() - 1
                || !matches!(hop.from.kind.as_str(), "docket" | "us_cite")
                || hop.to.kind != "scdb_case_id")
        {
            return Err(format!(
                "hop {} scdb_row must finish the numeric path",
                n + 1
            ));
        }
        if n > 0 && row.hops[n - 1].to != hop.from {
            return Err(format!("hop {} does not continue the numeric path", n + 1));
        }
        let text = verify_pins(root, &hop.pins).map_err(|e| format!("hop {}: {e}", n + 1))?;
        if !identifier_occurs(&text, &hop.from) || !identifier_occurs(&text, &hop.to) {
            return Err(format!(
                "hop {} pins do not show both numeric identifiers",
                n + 1
            ));
        }
        if hop.relation == "filer_party"
            && !text.to_ascii_lowercase().contains(
                hop.party_role
                    .as_deref()
                    .expect("validated filer-party role"),
            )
        {
            return Err("filer-party pins omit the claimed party role".into());
        }
    }
    let final_hop = row.hops.last().expect("checked nonempty");
    if final_hop.relation != "scdb_row"
        || final_hop.to.kind != "scdb_case_id"
        || final_hop.to.value != row.scdb_case_id
        || !matches!(final_hop.from.kind.as_str(), "docket" | "us_cite")
        || (final_hop.from.kind == "docket" && final_hop.from.value != row.scdb_docket)
        || (final_hop.from.kind == "us_cite" && final_hop.from.value != row.scdb_us_cite)
    {
        return Err("the last hop must bind the SCDB row to its case ID".into());
    }
    let scdb_text = verify_pins(root, &final_hop.pins)?;
    if !exact_identifier(&scdb_text, &row.scdb_docket)
        || !exact_identifier(&scdb_text, &row.scdb_us_cite)
        || !exact_identifier(&scdb_text, &row.scdb_case_id)
    {
        return Err("pinned SCDB row omits its case ID, docket or U.S. citation".into());
    }
    let party_text = verify_pins(root, &row.scotus_party.pins)
        .map_err(|e| format!("Supreme Court party: {e}"))?;
    if !exact_identifier(&party_text, &row.scdb_docket)
        || !party_text.to_ascii_lowercase().contains(&row.scotus_role)
    {
        return Err("Supreme Court party pins omit the docket or party role".into());
    }
    Ok(())
}

fn verify_pins(root: &Path, pins: &[SourcePin]) -> Result<String, String> {
    if pins.is_empty() {
        return Err("source pins are empty".into());
    }
    let mut pinned_text = String::new();
    for pin in pins {
        if pin.source_uri.trim().is_empty()
            || pin.issuing_body.trim().is_empty()
            || pin.source_revision.trim().is_empty()
            || !lowercase_sha(&pin.file_sha256)
            || !lowercase_sha(&pin.span_sha256)
        {
            return Err("source pin has missing provenance or hash".into());
        }
        let path = relative_inside(root, &pin.local_path)?;
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if sha256(&bytes) != pin.file_sha256 {
            return Err(format!("source bytes changed: {}", pin.local_path));
        }
        let (start, end) = (pin.byte_start as usize, pin.byte_end as usize);
        if start >= end || end > bytes.len() || sha256(&bytes[start..end]) != pin.span_sha256 {
            return Err(format!(
                "source span changed: {} [{start},{end})",
                pin.local_path
            ));
        }
        pinned_text.push_str(&String::from_utf8_lossy(&bytes[start..end]));
        pinned_text.push(' ');
    }
    Ok(pinned_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(root: &Path) -> (PartyBridgesDecl, PartyBridgeRow) {
        fs::create_dir_all(root.join("sources")).unwrap();
        let text = b"SEC CIK 123 is petitioner in No. 01-2. SCDB 2001-001 No. 01-2 123 U.S. 45.";
        fs::write(root.join("sources/chain.txt"), text).unwrap();
        let pin = SourcePin {
            source_uri: "https://example.test/official-record".into(),
            issuing_body: "test court".into(),
            source_revision: "test revision".into(),
            local_path: "sources/chain.txt".into(),
            file_sha256: sha256(text),
            byte_start: 0,
            byte_end: text.len() as u64,
            span_sha256: sha256(text),
        };
        let cik = BridgeIdentifier {
            kind: "cik".into(),
            namespace: "sec:cik".into(),
            value: "123".into(),
        };
        let docket = BridgeIdentifier {
            kind: "docket".into(),
            namespace: "us:scotus:docket".into(),
            value: "No. 01-2".into(),
        };
        let case = BridgeIdentifier {
            kind: "scdb_case_id".into(),
            namespace: "scdb:case_id".into(),
            value: "2001-001".into(),
        };
        let mut row = PartyBridgeRow {
            schema: "party_bridge_v1".into(),
            bridge_id: String::new(),
            sec_cik: "123".into(),
            scdb_case_id: "2001-001".into(),
            scdb_docket: "No. 01-2".into(),
            scdb_us_cite: "123 U.S. 45".into(),
            scotus_role: "petitioner".into(),
            scotus_party: ScotusParty {
                docket: "No. 01-2".into(),
                role: "petitioner".into(),
                pins: vec![pin.clone()],
            },
            sec_corpus_id: "sec-v1".into(),
            sec_source_snapshot: "a".repeat(64),
            court_corpus_id: "court-v1".into(),
            court_source_snapshot: "b".repeat(64),
            hops: vec![
                BridgeHop {
                    from: cik,
                    to: docket.clone(),
                    relation: "filer_party".into(),
                    party_role: Some("petitioner".into()),
                    pins: vec![pin.clone()],
                    document_pin: None,
                },
                BridgeHop {
                    from: docket,
                    to: case,
                    relation: "scdb_row".into(),
                    party_role: None,
                    pins: vec![pin],
                    document_pin: None,
                },
            ],
        };
        row.bridge_id = expected_bridge_id(&row).unwrap();
        let line = format!("{}\n", serde_json::to_string(&row).unwrap());
        fs::write(root.join("bridges.jsonl"), &line).unwrap();
        (
            PartyBridgesDecl {
                path: "bridges.jsonl".into(),
                sha256: sha256(line.as_bytes()),
            },
            row,
        )
    }

    #[test]
    fn installed_rows_reopen_every_original_byte_pin() {
        let dir = tempfile::tempdir().unwrap();
        let (decl, row) = fixture(dir.path());
        let loaded = read_table(dir.path(), &decl).unwrap();
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.rows[0].0.bridge_id, row.bridge_id);
        fs::write(dir.path().join("sources/chain.txt"), b"changed").unwrap();
        assert!(read_table(dir.path(), &decl)
            .unwrap_err()
            .contains("source bytes changed"));
    }

    #[test]
    fn a_name_or_broken_numeric_hop_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut row) = fixture(dir.path());
        row.hops[0].from.kind = "name".into();
        row.bridge_id = expected_bridge_id(&row).unwrap();
        assert!(verify_row(dir.path(), &row)
            .unwrap_err()
            .contains("first hop"));
        row.hops[0].from.kind = "cik".into();
        row.hops[1].from.value = "different docket".into();
        row.bridge_id = expected_bridge_id(&row).unwrap();
        assert!(verify_row(dir.path(), &row)
            .unwrap_err()
            .contains("continue the numeric path"));
    }

    #[test]
    fn wrong_endpoint_kind_namespace_or_party_role_refuses() {
        let dir = tempfile::tempdir().unwrap();
        let (_, row) = fixture(dir.path());
        let mut wrong = row.clone();
        wrong.hops[0].to.kind = "scdb_case_id".into();
        wrong.bridge_id = expected_bridge_id(&wrong).unwrap();
        assert!(verify_row(dir.path(), &wrong)
            .unwrap_err()
            .contains("filer-party hop"));
        let mut wrong = row.clone();
        wrong.hops[0].to.namespace = "display:name".into();
        wrong.bridge_id = expected_bridge_id(&wrong).unwrap();
        assert!(verify_row(dir.path(), &wrong)
            .unwrap_err()
            .contains("wrong namespace"));
        let mut wrong = row;
        wrong.scotus_role = "respondent".into();
        wrong.scotus_party.role = "respondent".into();
        wrong.bridge_id = expected_bridge_id(&wrong).unwrap();
        assert!(verify_row(dir.path(), &wrong)
            .unwrap_err()
            .contains("party role"));
    }

    #[test]
    fn longer_identifiers_do_not_satisfy_a_pinned_numeric_path() {
        assert!(!exact_cik("CIK 1234", "123"));
        assert!(exact_cik("CIK 0000000123", "123"));
        assert!(!exact_identifier("No. 01-20", "No. 01-2"));
        assert!(!exact_identifier("2001-0010", "2001-001"));
        assert!(!exact_identifier("123 U.S. 450", "123 U.S. 45"));
        assert!(exact_identifier("No. 01-2, petitioner", "No. 01-2"));

        let dir = tempfile::tempdir().unwrap();
        let (_, mut row) = fixture(dir.path());
        row.sec_cik = "12".into();
        row.hops[0].from.value = "12".into();
        row.bridge_id = expected_bridge_id(&row).unwrap();
        assert!(verify_row(dir.path(), &row)
            .unwrap_err()
            .contains("pins do not show both numeric identifiers"));
    }
}
