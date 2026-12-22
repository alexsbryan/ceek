//! Pure alignment and mismatch classification over two pinned record lists.
//!
//! Callers supply both sides explicitly: which fields join records, which
//! typed values are compared once joined, and each record's provenance, fields
//! and exact text anchor. Nothing is inferred, scored or ranked by an expected
//! answer. A record missing a join key or a compared value is `Unevaluated`,
//! never silently folded into left-only, right-only, matched or conflicting.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::{format, string::String, vec::Vec};
use corpus_protocol::{CorpusRef, Custody, Refusal};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An exact decimal number, canonicalised so `1.0` and `1.00` compare equal.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Number(String);

impl Number {
    /// Parse an exact decimal number and store its canonical spelling.
    ///
    /// Accepts an optional sign, decimal digits and at most one fractional
    /// part. Exponents and non-digits are refused rather than guessed.
    pub fn parse(raw: &str) -> Result<Self, Refusal> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(Refusal::Invalid("number must not be empty".into()));
        }
        let (negative, rest) = match trimmed.as_bytes()[0] {
            b'-' => (true, &trimmed[1..]),
            b'+' => (false, &trimmed[1..]),
            _ => (false, trimmed),
        };
        let mut parts = rest.split('.');
        let integer = parts.next().unwrap_or("");
        let fraction = parts.next();
        if parts.next().is_some() {
            return Err(Refusal::Invalid(format!("not a decimal number: {raw}")));
        }
        if !integer.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Refusal::Invalid(format!("not a decimal number: {raw}")));
        }
        if let Some(f) = fraction
            && (f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(Refusal::Invalid(format!("not a decimal number: {raw}")));
        }
        if integer.is_empty() && fraction.is_none_or(|f| f.is_empty()) {
            return Err(Refusal::Invalid(format!("not a decimal number: {raw}")));
        }
        let integer = integer.trim_start_matches('0');
        let fraction = fraction.unwrap_or("").trim_end_matches('0');
        let zero = integer.is_empty() && fraction.is_empty();
        let mut canonical = String::new();
        if negative && !zero {
            canonical.push('-');
        }
        if integer.is_empty() {
            canonical.push('0');
        } else {
            canonical.push_str(integer);
        }
        if !fraction.is_empty() {
            canonical.push('.');
            canonical.push_str(fraction);
        }
        Ok(Self(canonical))
    }
}

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

/// A typed field value compared during alignment.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Text(String),
    Number(Number),
    Bool(bool),
}

impl Value {
    /// Construct a canonical decimal number value.
    pub fn number(raw: &str) -> Result<Self, Refusal> {
        Number::parse(raw).map(Self::Number)
    }
}

/// Where one side's record came from: its pinned corpus, exact record and
/// original source custody. Retained on every candidate that keeps the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub at: CorpusRef,
    pub document: String,
    pub origin: String,
    pub custody: Custody,
}

/// An exact span of a record's own text, in Unicode scalar offsets.
///
/// It is kept separately from the record's typed fields. A field-only record
/// has no anchor and therefore no quotation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextAnchor {
    pub start: usize,
    pub end: usize,
    pub quote: String,
}

impl TextAnchor {
    /// Check that the span and quote match the exact record text.
    pub fn validate(&self, text: &str, document: &str) -> Result<(), Refusal> {
        let length = self.quote.chars().count();
        if self.quote.is_empty() {
            return Err(Refusal::Invalid(format!(
                "anchor for {document} has an empty quote"
            )));
        }
        if self.end <= self.start || self.end - self.start != length {
            return Err(Refusal::Invalid(format!(
                "anchor for {document} has inconsistent span {}..{} for {length} characters",
                self.start, self.end
            )));
        }
        if self.end > text.chars().count() {
            return Err(Refusal::Invalid(format!(
                "anchor for {document} runs past the record text"
            )));
        }
        if !text
            .chars()
            .skip(self.start)
            .take(length)
            .eq(self.quote.chars())
        {
            return Err(Refusal::Invalid(format!(
                "anchor for {document} quote does not match its exact text span"
            )));
        }
        Ok(())
    }
}

/// One pinned record offered to [`align`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub provenance: Provenance,
    #[serde(default)]
    pub fields: BTreeMap<String, Value>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<TextAnchor>,
}

/// The parts of a record retained on an alignment candidate.
///
/// Fields and the exact text anchor remain separate, so a field-only side
/// never gains a quotation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retained {
    pub provenance: Provenance,
    pub fields: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<TextAnchor>,
}

/// One explicit left/right field pairing in an [`AlignSpec`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldPair {
    pub left: String,
    pub right: String,
}

/// Explicit join keys and compared value fields for [`align`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AlignSpec {
    /// Fields whose typed values must be equal for two records to join.
    pub keys: Vec<FieldPair>,
    /// Fields whose typed values are compared after records join.
    pub values: Vec<FieldPair>,
}

impl AlignSpec {
    fn validate(&self) -> Result<(), Refusal> {
        if self.keys.is_empty() {
            return Err(Refusal::Invalid(
                "alignment needs at least one join key".into(),
            ));
        }
        if self.values.is_empty() {
            return Err(Refusal::Invalid(
                "alignment needs at least one compared value field".into(),
            ));
        }
        let mut left = BTreeSet::new();
        let mut right = BTreeSet::new();
        for pair in self.keys.iter().chain(self.values.iter()) {
            if pair.left.trim().is_empty() || pair.right.trim().is_empty() {
                return Err(Refusal::Invalid(
                    "alignment field names must not be empty".into(),
                ));
            }
            if !left.insert(pair.left.as_str()) {
                return Err(Refusal::Invalid(format!(
                    "duplicate left alignment field: {}",
                    pair.left
                )));
            }
            if !right.insert(pair.right.as_str()) {
                return Err(Refusal::Invalid(format!(
                    "duplicate right alignment field: {}",
                    pair.right
                )));
            }
        }
        Ok(())
    }
}

/// How one candidate stands after joining and comparing typed values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    /// Both sides joined and every compared value agreed.
    Matched,
    /// A left record with all keys and values had no right partner.
    LeftOnly,
    /// A right record with all keys and values had no left partner.
    RightOnly,
    /// Both sides joined and at least one compared value differed.
    Conflicting,
    /// A join key or compared value was missing, so the candidate was not judged.
    Unevaluated,
}

/// One compared field whose typed values differ between two joined records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Difference {
    pub left_field: String,
    pub right_field: String,
    pub left: Value,
    pub right: Value,
}

/// One aligned candidate, retaining both sides' provenance, fields and anchors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub classification: Classification,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<Retained>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<Retained>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differences: Vec<Difference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// All candidates from one pure alignment, ordered by provenance document id.
///
/// Ordering is deterministic and never uses an answer key or score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alignment {
    pub candidates: Vec<Candidate>,
}

impl Alignment {
    /// Count candidates in one classification.
    pub fn count(&self, classification: Classification) -> usize {
        self.candidates
            .iter()
            .filter(|candidate| candidate.classification == classification)
            .count()
    }
}

/// Align two pinned record lists on explicit join keys and classify mismatches.
///
/// Every record in each list must have a unique document id and valid
/// provenance; an anchor, when present, must quote its record's exact text
/// span. Join keys and value fields must be carried by at least one record on
/// their side, or the whole call is refused with [`Refusal::Unknown`]. A
/// record missing a key or compared value is `Unevaluated`, not a match or a
/// one-sided record. Duplicate join-key references remain separate candidates
/// with their own provenance; they are never collapsed.
pub fn align(left: &[Record], right: &[Record], spec: &AlignSpec) -> Result<Alignment, Refusal> {
    spec.validate()?;
    validate_records(left, "left")?;
    validate_records(right, "right")?;
    for pair in spec.keys.iter().chain(spec.values.iter()) {
        known_field(left, &pair.left, "left")?;
        known_field(right, &pair.right, "right")?;
    }

    let mut right_index: BTreeMap<Vec<Value>, Vec<usize>> = BTreeMap::new();
    let mut right_without_keys = BTreeSet::new();
    for (index, record) in right.iter().enumerate() {
        match keys_of(record, &spec.keys, false) {
            Ok(key) => right_index.entry(key).or_default().push(index),
            Err(_) => {
                right_without_keys.insert(index);
            }
        }
    }

    let mut matched_right = BTreeSet::new();
    let mut candidates = Vec::new();

    for record in left {
        let key = match keys_of(record, &spec.keys, true) {
            Ok(key) => key,
            Err(missing) => {
                candidates.push(unevaluated(
                    Some(record),
                    None,
                    format!("left record missing join key: {}", missing.join(", ")),
                ));
                continue;
            }
        };
        let left_missing = missing_values(record, &spec.values, true);
        let partners = right_index.get(&key);
        let Some(indices) = partners else {
            if left_missing.is_empty() {
                candidates.push(Candidate {
                    classification: Classification::LeftOnly,
                    left: Some(retain(record)),
                    right: None,
                    differences: Vec::new(),
                    reason: None,
                });
            } else {
                candidates.push(unevaluated(
                    Some(record),
                    None,
                    format!(
                        "left record missing value fields: {}",
                        left_missing.join(", ")
                    ),
                ));
            }
            continue;
        };
        for &index in indices {
            matched_right.insert(index);
            let other = &right[index];
            let right_missing = missing_values(other, &spec.values, false);
            if !left_missing.is_empty() || !right_missing.is_empty() {
                let mut parts = Vec::new();
                if !left_missing.is_empty() {
                    parts.push(format!(
                        "left missing value fields: {}",
                        left_missing.join(", ")
                    ));
                }
                if !right_missing.is_empty() {
                    parts.push(format!(
                        "right missing value fields: {}",
                        right_missing.join(", ")
                    ));
                }
                candidates.push(unevaluated(Some(record), Some(other), parts.join("; ")));
                continue;
            }
            let mut differences = Vec::new();
            for pair in &spec.values {
                let left_value = &record.fields[&pair.left];
                let right_value = &other.fields[&pair.right];
                if left_value != right_value {
                    differences.push(Difference {
                        left_field: pair.left.clone(),
                        right_field: pair.right.clone(),
                        left: left_value.clone(),
                        right: right_value.clone(),
                    });
                }
            }
            let classification = if differences.is_empty() {
                Classification::Matched
            } else {
                Classification::Conflicting
            };
            candidates.push(Candidate {
                classification,
                left: Some(retain(record)),
                right: Some(retain(other)),
                differences,
                reason: None,
            });
        }
    }

    for &index in &right_without_keys {
        let record = &right[index];
        let missing = missing_keys(record, &spec.keys, false);
        candidates.push(unevaluated(
            None,
            Some(record),
            format!("right record missing join key: {}", missing.join(", ")),
        ));
    }

    for (index, record) in right.iter().enumerate() {
        if right_without_keys.contains(&index) || matched_right.contains(&index) {
            continue;
        }
        let missing = missing_values(record, &spec.values, false);
        if missing.is_empty() {
            candidates.push(Candidate {
                classification: Classification::RightOnly,
                left: None,
                right: Some(retain(record)),
                differences: Vec::new(),
                reason: None,
            });
        } else {
            candidates.push(unevaluated(
                None,
                Some(record),
                format!("right record missing value fields: {}", missing.join(", ")),
            ));
        }
    }

    candidates.sort_by(|a, b| {
        let a_left = a
            .left
            .as_ref()
            .map(|side| side.provenance.document.as_str())
            .unwrap_or("");
        let b_left = b
            .left
            .as_ref()
            .map(|side| side.provenance.document.as_str())
            .unwrap_or("");
        let a_right = a
            .right
            .as_ref()
            .map(|side| side.provenance.document.as_str())
            .unwrap_or("");
        let b_right = b
            .right
            .as_ref()
            .map(|side| side.provenance.document.as_str())
            .unwrap_or("");
        a_left
            .cmp(b_left)
            .then_with(|| a_right.cmp(b_right))
            .then_with(|| a.classification.cmp(&b.classification))
    });
    Ok(Alignment { candidates })
}

fn validate_records(records: &[Record], side: &str) -> Result<(), Refusal> {
    let mut seen = BTreeSet::new();
    for record in records {
        let provenance = &record.provenance;
        if provenance.at.corpus.trim().is_empty()
            || provenance.at.revision.trim().is_empty()
            || provenance.document.trim().is_empty()
            || provenance.origin.trim().is_empty()
        {
            return Err(Refusal::Invalid(format!(
                "{side} record needs a non-empty pin, document and origin"
            )));
        }
        if !seen.insert(provenance.document.as_str()) {
            return Err(Refusal::Invalid(format!(
                "duplicate {side} record id: {}",
                provenance.document
            )));
        }
        if let Some(anchor) = &record.anchor {
            anchor.validate(&record.text, &provenance.document)?;
        }
    }
    Ok(())
}

fn known_field(records: &[Record], field: &str, _side: &str) -> Result<(), Refusal> {
    if records
        .iter()
        .any(|record| record.fields.contains_key(field))
    {
        Ok(())
    } else {
        Err(Refusal::Unknown(String::from(field)))
    }
}

fn keys_of(record: &Record, pairs: &[FieldPair], left: bool) -> Result<Vec<Value>, Vec<String>> {
    let mut key = Vec::with_capacity(pairs.len());
    let mut missing = Vec::new();
    for pair in pairs {
        let field = if left { &pair.left } else { &pair.right };
        match record.fields.get(field) {
            Some(value) => key.push(value.clone()),
            None => missing.push(field.clone()),
        }
    }
    if missing.is_empty() {
        Ok(key)
    } else {
        Err(missing)
    }
}

fn missing_keys(record: &Record, pairs: &[FieldPair], left: bool) -> Vec<String> {
    pairs
        .iter()
        .map(|pair| if left { &pair.left } else { &pair.right })
        .filter(|field| !record.fields.contains_key(*field))
        .cloned()
        .collect()
}

fn missing_values(record: &Record, pairs: &[FieldPair], left: bool) -> Vec<String> {
    missing_keys(record, pairs, left)
}

fn retain(record: &Record) -> Retained {
    Retained {
        provenance: record.provenance.clone(),
        fields: record.fields.clone(),
        anchor: record.anchor.clone(),
    }
}

fn unevaluated(left: Option<&Record>, right: Option<&Record>, reason: String) -> Candidate {
    Candidate {
        classification: Classification::Unevaluated,
        left: left.map(retain),
        right: right.map(retain),
        differences: Vec::new(),
        reason: Some(reason),
    }
}
