// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/understanding-vocab/src/ontology/source.rs@4b029d3d0
//! `source` on a declared type: where its instances come from without a model
//! call. Two forms, chosen by which key is present: a TABLE the corpus already
//! holds (`file`), or the documents' OWN metadata fields (`metadata`), e.g.
//! the address headers of a letter archive or the mint field of a catalogue.
//!
//! The field names are the corpus's own and live only in the recipe. The one
//! fixed vocabulary here is [`FieldReader`], what to read out of a field's
//! value. Split from `decl.rs`, which renders into `SCHEMA.md` beside it.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

/// A declared type's structural source: a table file (`file`), or the
/// documents' own metadata fields (`metadata`). Exactly one: a source naming
/// both, or neither, refuses at load.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum SourceDecl {
    /// A file already holding the type as a table.
    Table(TableSourceDecl),
    /// The documents' own fields, one atom per distinct identity value.
    Metadata(MetadataSourceDecl),
    /// A relation stated by the documents' own fields (`spec/ONTOLOGY.md`
    /// 4.13): `metadata` with `from_field` or `to_field`.
    Fields(FieldRelationDecl),
}

/// Dispatch on the key that names the form, then parse that form strictly,
/// so an unknown key or reader is refused naming what was wrong, not as "no
/// variant matched".
impl<'de> Deserialize<'de> for SourceDecl {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let raw = serde_json::Value::deserialize(d)?;
        let Some(keys) = raw.as_object() else {
            return Err(D::Error::custom("`source` must be a table"));
        };
        let form = |e: serde_json::Error| D::Error::custom(format!("`source`: {e}"));
        match (keys.contains_key("file"), keys.contains_key("metadata")) {
            (true, true) => Err(D::Error::custom(
                "`source` names both `file` (a table) and `metadata` (the documents' own \
                 fields); a source is one or the other",
            )),
            (false, false) => Err(D::Error::custom(
                "`source` names neither `file` (a table) nor `metadata` (the documents' own \
                 fields)",
            )),
            (true, false) => serde_json::from_value(raw).map(Self::Table).map_err(form),
            (false, true) if keys.contains_key("from_field") || keys.contains_key("to_field") => {
                serde_json::from_value(raw).map(Self::Fields).map_err(form)
            }
            (false, true) => serde_json::from_value(raw)
                .map(Self::Metadata)
                .map_err(form),
        }
    }
}

/// `source = { metadata = ["<field>"], from_field | to_field, documents,
/// attributes, makes }` on a relation type (`spec/ONTOLOGY.md` 4.13, an
/// Addition approved 2026-12-17): each document the `documents` filter keeps
/// states one relation per value of its `metadata` field (a list, one per
/// member). With `from_field`, the document's value of that field names the
/// `from` end and the `metadata` value the `to` end; with `to_field`, the
/// reverse. Endpoints land as a table row's do; each relation cites its
/// document (`corpus_engine` `resolution_tables::project_field_relations`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldRelationDecl {
    /// The one field whose values name the far end.
    pub metadata: Vec<String>,
    /// The field naming the `from` end on the document itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_field: Option<String>,
    /// The field naming the `to` end on the document itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_field: Option<String>,
    /// Field → values a document must hold one of to state the relation
    /// (`kind = ["change"]`). Absent: every document.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub documents: BTreeMap<String, Vec<String>>,
    /// Declared attribute name → the document field it is read from.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, String>,
    /// As a table's (§4.9): which ends make a record no stage holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub makes: Vec<String>,
}

/// `source = { file = … }`: a file already holding the type as a table,
/// ingested without a model call. `from`/`to` name the endpoint columns of a
/// relation; `attributes` maps attribute name → column. RESOLVE reads it for
/// entity and relation types (`corpus_engine` `resolution_tables`): each row
/// fills or makes the record its identity names, or is one relation between
/// the records its `from` and `to` values name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableSourceDecl {
    /// Path of the table (CSV or JSONL), relative to the corpus source.
    pub file: String,
    /// Relations: the column holding the `from` endpoint's identity.
    #[serde(default)]
    pub from: Option<String>,
    /// Relations: the column holding the `to` endpoint's identity.
    #[serde(default)]
    pub to: Option<String>,
    /// Declared attribute name → column name.
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    /// Relations: which ends (`"from"`, `"to"`) make the record a row names
    /// when no record of the endpoint type holds that identity value: the
    /// record is named by the table only, pinned to the first row naming it,
    /// with no document (`spec/ONTOLOGY.md` 4.9). Absent: such a row makes
    /// nothing and is recorded, as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub makes: Vec<String>,
}

/// `source = { metadata = [...], attributes = {...} }`: one entity atom per
/// distinct value of the type's `identity` attribute seen in the named fields
/// of any document, no model call. A model-extracted atom of the type
/// carrying the same identity value merges into it (strict merge). A coin
/// catalogue: `metadata = ["mint"], attributes = { name = "value" }`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataSourceDecl {
    /// The document metadata fields read, by the corpus's own names.
    pub metadata: Vec<String>,
    /// Declared attribute name → the reader that fills it from each field.
    /// The type's `identity` attributes must be among them.
    #[serde(default)]
    pub attributes: BTreeMap<String, FieldReader>,
    /// Identity values never projected, compared after the identity fold: a
    /// value is excluded when it equals one or ends in one at a word boundary
    /// (`example.org` covers `mail.example.org`). An entry `@bundled:<key>`
    /// names a list shipped with the recipes, one value a line, such as
    /// `@bundled:mailbox_providers`, the free-mail domains whose addresses
    /// name no organization. Nothing is excluded that the recipe does not name.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Declared `ref` attribute → the sourced type it links to, and the reader
    /// whose value on the same document is that type's identity value. Scholar
    /// → museum: `affiliation = { of = "museum", reader = "domain" }`. A value
    /// the target type excludes or never projects links nothing; a role, never
    /// an identity key (`ONTOLOGY_METHOD.md`).
    #[serde(default)]
    pub refs: BTreeMap<String, SourceRef>,
    /// Other fields of the same document whose value names the record its
    /// `metadata` fields identify there: a case identified by `case_id` and
    /// named by `case_name`, an issue by its number and named by its title.
    /// Read only from a document whose fields identify exactly one record of
    /// the type (one that names several cannot say which the name is for, and
    /// is counted). The names join a display name's: the most frequent names
    /// the record, the rest are aliases, and a name several records are
    /// given names each only in the documents that give it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Fields whose values are surface forms of the type's records, not keys
    /// (`spec/ONTOLOGY.md` 4.10): a commit's author name and email beside the
    /// login the documents' author fields key a person by. A value read from
    /// such a field folds into the record a strict majority of its evidence
    /// names, or stays a record of its own; the evidence is the form itself
    /// or the document's own text, never a table mapping one to the other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub same_as: Vec<SameAsDecl>,
    /// Names of the type's records written in the documents' text (a GitHub
    /// `@handle`): each match outside the text's markdown code names the
    /// record its key gives when a field of some document keys that record,
    /// and nothing otherwise; a mention never makes a record
    /// (`spec/ONTOLOGY.md` 4.10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<MentionsDecl>,
}

/// One `same_as` entry of a metadata source: one way a value of `field` is
/// shown to be another record of the type. Exactly one of `form` (with `key`)
/// and `text` (with `document` and `from`); validation refuses anything else.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SameAsDecl {
    /// The metadata field holding the surface forms: one of the source's
    /// `metadata`, read as the others are, and no record's key.
    pub field: String,
    /// A regular expression over the surface form's identity value whose
    /// `key` group, put into `key`, is the identity value of the record it
    /// names: a GitHub noreply address names its login.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// With `form`: the named identity value, `{key}` the group's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// A regular expression over the document's own text whose `key` group,
    /// put into `document`, names another document; the record that
    /// document's `from` field keys is the one named: a commit's subject
    /// ending `(#N)` names pull request N, whose author field keys a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// With `text`: the other document's id, `{key}` the group's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// With `text`: the other document's field, read with the type's identity
    /// readers; evidence only when it keys exactly one record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// `mentions` on a metadata source: the form a record's name takes in text
/// and the identity value it gives.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MentionsDecl {
    /// A regular expression over the document's text with a `key` group.
    pub pattern: String,
    /// The identity value named, `{key}` the group's value lowercased.
    pub key: String,
}

/// One `refs` entry of a metadata source: the target type and the reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRef {
    /// A declared entity type with a metadata source and one identity key.
    pub of: String,
    /// The reader whose value is the target's identity value.
    pub reader: FieldReader,
}

impl MetadataSourceDecl {
    /// Whether any declared reader (attribute or ref) parses address lists.
    pub fn reads_addresses(&self) -> bool {
        self.attributes.values().any(|r| r.reads_addresses())
            || self.refs.values().any(|r| r.reader.reads_addresses())
    }

    /// The reader filling each identity key, or why the declaration cannot
    /// project: an atom's identity value IS its identity keys' values, so a
    /// type with no key, or a key no reader fills, has none. The one check,
    /// shared by `recipe validate` and the projection.
    pub fn identity_readers<'a>(
        &self,
        identity: &'a [String],
    ) -> Result<Vec<(&'a str, FieldReader)>, String> {
        if identity.is_empty() {
            return Err(
                "declares no `identity`; a metadata source projects one atom per \
                        identity value"
                    .to_string(),
            );
        }
        identity
            .iter()
            .map(|k| match self.attributes.get(k) {
                Some(r) => Ok((k.as_str(), *r)),
                None => Err(format!(
                    "identity key `{k}` is not a source attribute (source attributes: {})",
                    self.attributes
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            })
            .collect()
    }
}

/// What a metadata source reads out of one field's value. Closed: the only
/// fixed vocabulary a source has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldReader {
    /// Every address in an address list (`Ann <ann@x.org>, bob@y.com`),
    /// lowercased.
    Address,
    /// Each address's domain, lowercased.
    Domain,
    /// The name paired with each address; nothing for a bare address.
    DisplayName,
    /// The field's whole value: a string or number, or each one of a list.
    Value,
    /// The name of the field the value was read from, as the recipe names it:
    /// which of `metadata`'s fields named the record (`to`, `cc`).
    Field,
}

impl FieldReader {
    pub const ALL: [FieldReader; 5] = [
        Self::Address,
        Self::Domain,
        Self::DisplayName,
        Self::Value,
        Self::Field,
    ];

    /// The wire spelling (`source_reader_keys_are_the_wire_names` pins it).
    pub const fn key(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Domain => "domain",
            Self::DisplayName => "display_name",
            Self::Value => "value",
            Self::Field => "field",
        }
    }

    /// Reads a field as an address list, as opposed to its whole value or
    /// its name.
    pub const fn reads_addresses(self) -> bool {
        matches!(self, Self::Address | Self::Domain | Self::DisplayName)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_reader_keys_are_the_wire_names() {
        for r in FieldReader::ALL {
            assert_eq!(
                serde_json::to_value(r).unwrap(),
                serde_json::json!(r.key()),
                "{r:?}"
            );
        }
    }

    #[test]
    fn a_source_is_a_table_or_metadata_and_never_both() {
        let table: SourceDecl =
            serde_json::from_value(serde_json::json!({ "file": "t.csv" })).unwrap();
        assert!(matches!(table, SourceDecl::Table(_)));
        let meta: SourceDecl = serde_json::from_value(serde_json::json!({
            "metadata": ["author"], "attributes": { "login": "value" }
        }))
        .unwrap();
        assert!(matches!(meta, SourceDecl::Metadata(_)));
        // The untagged serializer writes the form back as its own keys.
        assert_eq!(
            serde_json::from_value::<SourceDecl>(serde_json::to_value(&meta).unwrap()).unwrap(),
            meta
        );
        for bad in [
            serde_json::json!({ "file": "t.csv", "metadata": ["from"] }),
            serde_json::json!({ "attributes": {} }),
        ] {
            assert!(serde_json::from_value::<SourceDecl>(bad).is_err());
        }
    }
}
