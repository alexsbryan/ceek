// SPDX-License-Identifier: AGPL-3.0-or-later
//! Whether what a table says is what the documents were read to say, and
//! where it was looked for (the coverage layer).
//!
//! A relation a table made (`resolution_tables`) is a record no model wrote.
//! The ontology already says which read statements could state it: a claim
//! kind whose `subject` is one endpoint's type and which declares a `ref`
//! attribute of the other's (a `vote` about a `case` whose `justice` is a
//! `person` states a `sat` from that person to that case). No recipe key names
//! the pairing; it is read off the declarations, and a relation type no claim
//! kind can state is reported as such and left alone.
//!
//! Each table relation gets [`ATTESTATION_ATTRIBUTE`]: the read claims that
//! state it, and for each attribute the relation and the claim kind both
//! declare, which claims agree with the table and which give another value;
//! and, stated or not, how many documents name the subject record and how
//! many of them the build read. A relation no claim states, all of whose
//! subject's documents were read, was looked for and not found: an absence
//! with its search, not a silence. It is the read's absence, not the text's;
//! the record says what was searched, never that the text lacks it.
//!
//! Failing input, named: court-graph-all (2026-11-11). SCDB's 268 seats
//! became `sat` relations; the view could say only that 184 of them had "no
//! vote read", which conflated a seat whose papers the reader read and found
//! no vote in with one whose papers it never read.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};
use tracing::info;

use super::atoms::{Claim, Relation};
use super::resolution::fold;
use super::resolution_documents::SectionDocuments;
use super::resolution_sources::Participants;
use super::resolution_tables::TABLE_SOURCE_ATTRIBUTE;
use crate::enrichment::ontology::{AttrFamily, OntologyPolicies, TypeIndex, TypeKind};
use crate::enrichment::pipeline::atlas::{EnrichmentDepth, SectionExtraction};
use crate::enrichment::pipeline::document_read::{statement_attributes, DocumentReadStatus};

/// The attribute a table relation carries once asked of the read:
/// `{ "status": "stated" | "not stated", "by": [claim ids],
///    "agree": { attribute: [claim ids] }, "differ": { attribute: [{claim, value}] },
///    "also_read": [{claim, names}], "searched": { "documents": n, "read": m } }`.
/// `also_read` holds the claims about the row's subject that name another end,
/// one no table row pairs the subject with.
pub const ATTESTATION_ATTRIBUTE: &str = "__attestation";

/// One way a claim kind states a relation type: claims of `kind` about the
/// endpoint `subject_end` ("from" or "to") whose `attr` names the other end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stating {
    pub kind: String,
    pub attr: String,
    pub subject_end: &'static str,
    /// Attributes the relation type and the claim kind both declare.
    pub shared: Vec<String>,
    /// The kind's stance attribute and the values that state the relation
    /// (`pairs.states`, spec/ONTOLOGY.md 4.11); `None`: every claim states it.
    pub stance: Option<(String, Vec<String>)>,
}

impl Stating {
    /// Whether `c` states the relation: a claim whose stance is not one that
    /// states (denied, quoted) keeps it on the claim and states nothing.
    pub fn states(&self, c: &Claim) -> bool {
        match &self.stance {
            None => true,
            Some((attr, values)) => c
                .attributes
                .get(attr)
                .and_then(Value::as_str)
                .is_some_and(|v| values.iter().any(|x| x == v)),
        }
    }
}

/// What attestation found for one relation type.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttestTypeReport {
    pub statings: Vec<Stating>,
    pub relations: usize,
    pub stated: usize,
    /// Not stated, and every document naming the subject was read.
    pub searched_not_found: usize,
    /// Not stated, and some document naming the subject was not read (or
    /// no document names it).
    pub not_searched: usize,
    /// Attribute → relations with an agreeing claim / a differing one.
    pub agree: BTreeMap<String, usize>,
    pub differ: BTreeMap<String, usize>,
    /// Read claims stating a pair of this type that no table row holds, and
    /// the distinct pairs they state: the read's side of the comparison.
    pub read_not_in_table: usize,
    pub pairs_not_in_table: usize,
    /// Claims of a stating kind whose stance states nothing (`pairs.states`):
    /// kept on the claim, never in `by`, `also_read` or the count above.
    pub apart: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttestReport {
    pub types: BTreeMap<String, AttestTypeReport>,
}

impl AttestReport {
    pub fn summary_lines(&self) -> Vec<String> {
        self.types
            .iter()
            .map(|(t, r)| {
                if r.statings.is_empty() {
                    return format!(
                        "attest {t}: {} table relation(s); no claim kind states it (none is \
                         about one end with a reference to the other)",
                        r.relations
                    );
                }
                let by: Vec<String> = r
                    .statings
                    .iter()
                    .map(|s| format!("{}.{}", s.kind, s.attr))
                    .collect();
                format!(
                    "attest {t} by {}: {} table relation(s); {} stated, {} searched and not \
                     found, {} not searched; agree {:?}, differ {:?}; read but in no table row: \
                     {} claim(s) on {} pair(s); {} claim(s) whose stance states no relation",
                    by.join(", "),
                    r.relations,
                    r.stated,
                    r.searched_not_found,
                    r.not_searched,
                    r.agree,
                    r.differ,
                    r.read_not_in_table,
                    r.pairs_not_in_table,
                    r.apart
                )
            })
            .collect()
    }
}

/// Every way a claim kind states `rel` (a relation type), read off the
/// declarations.
pub fn statings(policies: &OntologyPolicies, rel: &str) -> Vec<Stating> {
    let index = TypeIndex::from_policies(policies);
    let Some(r) = index.get(rel) else {
        return Vec::new();
    };
    let (Some(from), Some(to)) = (r.from.as_deref(), r.to.as_deref()) else {
        return Vec::new();
    };
    let is = |t: &str, of: &str| t == of || index.is_a(t, of);
    let rel_attrs: BTreeSet<&str> = r.attributes.iter().map(|a| a.name.as_str()).collect();
    let mut out = Vec::new();
    for t in policies.shape.types.iter().filter(|t| {
        t.kind == TypeKind::Claim
            || (t.kind == TypeKind::Relation
                && (t.name == rel || index.is_a(&t.name, rel))
                && t.is_read_statement(&policies.shape.types))
    }) {
        let Some(subject) = t.read_subject() else {
            continue;
        };
        let attrs = statement_attributes(&index, t);
        for (subject_end, other) in [("from", to), ("to", from)] {
            let end = if subject_end == "from" { from } else { to };
            if !is(subject, end) {
                continue;
            }
            for a in &attrs {
                if matches!(&a.family, AttrFamily::Ref { of } if is(of, other) || is(other, of)) {
                    let shared = attrs
                        .iter()
                        .filter(|b| {
                            !matches!(b.family, AttrFamily::Ref { .. })
                                && rel_attrs.contains(b.name.as_str())
                        })
                        .map(|b| b.name.clone())
                        .collect();
                    out.push(Stating {
                        kind: t.name.clone(),
                        attr: a.name.clone(),
                        subject_end,
                        shared,
                        stance: t
                            .pairs
                            .as_ref()
                            .filter(|p| !p.states.is_empty())
                            .map(|p| (p.answer.clone(), p.states.clone())),
                    });
                }
            }
        }
    }
    out
}

/// The attribute every record carries once RESOLVE has counted where a
/// reader could have found statements about it: `{ "documents": n, "read": m }`,
/// the documents whose fields name the record and how many of them a reader
/// judged ([`ReadDocuments`]). A view saying "no statement of kind K" says it
/// with these counts, so an absence is a search, not a silence.
pub const READ_COVERAGE_ATTRIBUTE: &str = "__read_coverage";

/// Which documents a reader judged. A section the rules only traversed (a
/// structural section with no reading, as `--no-reader` and its bootstrap
/// make) is no read: the rules' fixed forms are not a reader looking for a
/// kind. A section read whole, with no per-document outcome, reads every
/// document it holds; a section read document by document reads those whose
/// outcome is `read` or `nothing_applicable`, and not one the reader could not
/// judge or did not read.
///
/// Failing input, named: llama-cpp-graph (2026-11-11 and 2026-11-19). Every
/// section of a rules-only graph counted as read, so a fix the rules did not
/// state was "searched, not found (40 document(s) name it, 40 read)", and a
/// record no model ever read would have shown "6 of them read".
#[derive(Debug, Clone, Default)]
pub struct ReadDocuments {
    /// Sections read whole: every document in them is read.
    whole: BTreeSet<String>,
    /// Document → judged by a reader, from per-document outcomes.
    judged: HashMap<String, bool>,
    /// Document → the reader's verdict on it, from per-document outcomes:
    /// the most a section gave it ([`verdict_rank`]).
    verdicts: HashMap<String, DocumentReadStatus>,
    /// Whether any section was read by the document reader, which reads every
    /// window of every document against the whole declared schema: then a
    /// record no document's fields name could be stated in any document, and
    /// every document is where it was searched ([`ReadScope::documents_of`]).
    document_reader: bool,
}

/// The reader's verdict on a document as a receipt writes it: its
/// per-document outcome, `read` for a section read whole, and `no read` for a
/// document no section the build holds read at all (its window's read failed
/// or never ran). Only the last is due to change with no text changing: the
/// next extract reads that window.
pub const NO_READ: &str = "no read";

fn verdict_word(s: DocumentReadStatus) -> &'static str {
    match s {
        DocumentReadStatus::Read => "read",
        DocumentReadStatus::NothingApplicable => "nothing applicable",
        DocumentReadStatus::CouldNotJudge => "could not judge",
        DocumentReadStatus::NotRead => "not read",
    }
}

/// Which of two verdicts on one document (in two sections) stands: a judged
/// one over one that is not.
fn verdict_rank(s: DocumentReadStatus) -> u8 {
    match s {
        DocumentReadStatus::Read => 3,
        DocumentReadStatus::NothingApplicable => 2,
        DocumentReadStatus::CouldNotJudge => 1,
        DocumentReadStatus::NotRead => 0,
    }
}

impl ReadDocuments {
    /// From the sections a resolve was given.
    pub fn from_sections(sections: &[SectionExtraction]) -> Self {
        let mut out = Self::default();
        for s in sections {
            match &s.document_read {
                Some(read) => {
                    out.document_reader = true;
                    for d in &read.documents {
                        *out.judged.entry(d.document_id.clone()).or_default() |= matches!(
                            d.status,
                            DocumentReadStatus::Read | DocumentReadStatus::NothingApplicable
                        );
                        let v = out
                            .verdicts
                            .entry(d.document_id.clone())
                            .or_insert(d.status);
                        if verdict_rank(d.status) > verdict_rank(*v) {
                            *v = d.status;
                        }
                    }
                }
                None if s.enrichment_depth == EnrichmentDepth::Extracted => {
                    out.whole.insert(s.section_id.clone());
                }
                None => {}
            }
        }
        out
    }

    /// Sections read whole, by id.
    pub fn whole_sections(sections: BTreeSet<String>) -> Self {
        Self {
            whole: sections,
            judged: HashMap::new(),
            verdicts: HashMap::new(),
            document_reader: false,
        }
    }

    fn reads(&self, section: &str, doc: &str) -> bool {
        self.whole.contains(section) || self.judged.get(doc).copied().unwrap_or(false)
    }

    /// The reader's verdict on `doc` in `section` ([`NO_READ`] when none).
    pub fn verdict(&self, section: &str, doc: &str) -> &'static str {
        if self.whole.contains(section) {
            return verdict_word(DocumentReadStatus::Read);
        }
        self.verdicts.get(doc).map_or(NO_READ, |s| verdict_word(*s))
    }
}

/// The class of a reader's verdict a derived side's coverage records: `judged`
/// (`read` or `nothing applicable`, as T2 counts a paper judged), `no read`,
/// or `not judged` (`could not judge`, `not read`). Only the distinction T2
/// and T3 draw, and the one the next extract changes: which of two judged
/// verdicts a re-read of an unchanged text gives is a read difference, not a
/// change to what the side rests on.
pub fn verdict_class(word: &str) -> &'static str {
    match word {
        "read" | "nothing applicable" => "judged",
        NO_READ => NO_READ,
        _ => "not judged",
    }
}

/// A verdict word's standing, for picking one across sections.
fn word_rank(w: &str) -> u8 {
    match w {
        "read" => 4,
        "nothing applicable" => 3,
        "could not judge" => 2,
        "not read" => 1,
        _ => 0,
    }
}

/// The reader's verdict on every document `documents` holds, as
/// [`ReadDocuments::verdict`] gives it: a document in several sections takes
/// the most any gave it. The same words a derived side's coverage records
/// (`resolution_derived::bench`), so a later state can be judged against them
/// (`ceek-enrich invalidated`).
pub fn reader_verdicts(
    documents: &SectionDocuments,
    read: &ReadDocuments,
) -> HashMap<String, &'static str> {
    let mut out: HashMap<String, &'static str> = HashMap::new();
    for (section, doc, _) in documents.each_document() {
        let v = read.verdict(section, doc);
        let e = out.entry(doc.to_string()).or_insert(v);
        if word_rank(v) > word_rank(e) {
            *e = v;
        }
    }
    out
}

/// Which documents name a record, and which a reader judged: the one count
/// behind a table row's `searched` and a record's [`READ_COVERAGE_ATTRIBUTE`].
pub struct ReadScope<'a> {
    /// Record id → the documents whose fields name it.
    named_in: HashMap<&'a str, BTreeSet<&'a str>>,
    /// Document → whether a reader judged it.
    read_doc: HashMap<String, bool>,
    /// Document → the reader's verdict on it ([`reader_verdicts`]).
    verdict_doc: HashMap<String, &'static str>,
    /// With the document reader: every document, each with whether that
    /// reader judged it, where a record no document's fields name was
    /// searched. `None` with no document reader: such a record was searched
    /// nowhere, as a reader that answers questions is not looking for every
    /// statement of a kind.
    ///
    /// Why: a record a reader found in the text (a philosopher an article
    /// discusses) is named by no document's fields, so it was "named by no
    /// document" and every absence about it was "not searched", though the
    /// document reader had read every word of the corpus for every declared
    /// kind (sep-consciousness-doc and wessex-hoard-doc, 2026-12-05). Counting
    /// only the documents that hold a claim about it would be circular: a
    /// document the reader missed it in would drop out of the set.
    everywhere: Option<Vec<(String, bool)>>,
}

impl<'a> ReadScope<'a> {
    pub fn new(
        documents: Option<&SectionDocuments>,
        participants: &'a Participants,
        read: &ReadDocuments,
    ) -> Self {
        let mut named_in: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        for (doc, ps) in participants {
            for p in ps {
                named_in
                    .entry(p.id.as_str())
                    .or_default()
                    .insert(doc.as_str());
            }
        }
        let mut read_doc: HashMap<String, bool> = HashMap::new();
        if let Some(docs) = documents {
            for (section, doc, _) in docs.each_document() {
                *read_doc.entry(doc.to_string()).or_default() |= read.reads(section, doc);
            }
        }
        let verdict_doc = documents
            .map(|d| reader_verdicts(d, read))
            .unwrap_or_default();
        // Judged by the document reader itself, not by a section another
        // reader read whole: only it looked for every declared kind.
        let everywhere = documents.filter(|_| read.document_reader).map(|docs| {
            let mut seen = BTreeSet::new();
            docs.each_document()
                .into_iter()
                .filter(|(_, doc, _)| seen.insert(doc.to_string()))
                .map(|(_, doc, _)| {
                    let judged = read.judged.get(doc).copied().unwrap_or(false);
                    (doc.to_string(), judged)
                })
                .collect()
        });
        Self {
            named_in,
            read_doc,
            verdict_doc,
            everywhere,
        }
    }

    /// The reader's verdict on `doc` ([`NO_READ`] when no section read it).
    pub fn verdict(&self, doc: &str) -> &'static str {
        self.verdict_doc.get(doc).copied().unwrap_or(NO_READ)
    }

    /// The documents naming `record`, each with whether a reader judged it,
    /// in document order: the list behind [`Self::searched`]'s two counts,
    /// for a coverage record that names what was searched (promise 4,
    /// docs/EVIDENCE_GOALS.md).
    ///
    /// A record no document's fields name is searched in every document when
    /// the document reader read the corpus ([`Self::everywhere`]).
    pub fn documents_of(&self, record: &str) -> Vec<(String, bool)> {
        match self.named_in.get(record) {
            Some(docs) => docs
                .iter()
                .map(|d| {
                    (
                        d.to_string(),
                        self.read_doc.get(*d).copied().unwrap_or(false),
                    )
                })
                .collect(),
            None => self.everywhere().to_vec(),
        }
    }

    /// Where a record no document's fields name was searched: every document
    /// with whether the document reader judged it, or nowhere with no
    /// document reader.
    pub fn everywhere(&self) -> &[(String, bool)] {
        self.everywhere.as_deref().unwrap_or_default()
    }

    /// The documents naming any of `records`, and how many a reader judged.
    pub fn searched<'r>(&self, records: impl IntoIterator<Item = &'r str>) -> (usize, usize) {
        let mut docs: BTreeMap<String, bool> = BTreeMap::new();
        for r in records {
            for (d, read) in self.documents_of(r) {
                *docs.entry(d).or_default() |= read;
            }
        }
        (docs.len(), docs.values().filter(|r| **r).count())
    }
}

/// How much of the evidence naming the records a reader judged, record by
/// record: a record is fully judged when a reader judged every document naming
/// it, partly judged when some, not judged when none, and named by none when
/// no document's fields name it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReadCoverage {
    pub records: usize,
    pub fully_judged: usize,
    pub partly_judged: usize,
    pub not_judged: usize,
    pub named_by_none: usize,
}

impl ReadCoverage {
    pub fn summary_line(&self) -> String {
        format!(
            "read coverage: {} record(s); {} fully judged by a reader (every document naming it), \
             {} partly, {} not judged, {} named by no document",
            self.records,
            self.fully_judged,
            self.partly_judged,
            self.not_judged,
            self.named_by_none
        )
    }
}

/// Write [`READ_COVERAGE_ATTRIBUTE`] on every entity, and count the records
/// by how much of their evidence a reader judged.
pub fn stamp_read_coverage(
    entities: &mut [super::atoms::Entity],
    scope: &ReadScope<'_>,
) -> ReadCoverage {
    let mut c = ReadCoverage::default();
    for e in entities.iter_mut() {
        let (documents, read) = scope.searched([e.id.as_str()]);
        c.records += 1;
        match (documents, read) {
            (0, _) => c.named_by_none += 1,
            (d, r) if r == d => c.fully_judged += 1,
            (_, 0) => c.not_judged += 1,
            _ => c.partly_judged += 1,
        }
        e.attributes.insert(
            READ_COVERAGE_ATTRIBUTE.into(),
            json!({ "documents": documents, "read": read }),
        );
    }
    c
}

/// Ask each table relation of the read: write [`ATTESTATION_ATTRIBUTE`] on it.
/// A document is read when a reader judged it ([`ReadDocuments`]).
pub fn attest_table_relations(
    policies: &OntologyPolicies,
    claims: &[Claim],
    relations: &mut [Relation],
    documents: Option<&SectionDocuments>,
    participants: &Participants,
    read: &ReadDocuments,
) -> AttestReport {
    let mut report = AttestReport::default();
    let scope = ReadScope::new(documents, participants, read);
    // (kind, subject id) → claims, for each stating's lookup.
    let mut about: HashMap<(&str, &str), Vec<&Claim>> = HashMap::new();
    for c in claims {
        if let (Some(k), Some(s)) = (c.claim_kind.as_deref(), c.subject.as_ref()) {
            about.entry((k, s.as_str())).or_default().push(c);
        }
    }
    let table_types: BTreeSet<String> = relations
        .iter()
        .filter(|r| r.attributes.contains_key(TABLE_SOURCE_ATTRIBUTE))
        .map(|r| r.relation_type.as_str_repr().to_string())
        .collect();
    for ty in table_types {
        let mut r = AttestTypeReport {
            statings: statings(policies, &ty),
            ..Default::default()
        };
        // The other direction: read claims stating a pair of this type that no
        // table row holds, by the record they are about. A many-to-many
        // relation (a case's justices) is matched pair by pair, so a vote
        // naming a justice the table seats is matched by that justice's own
        // row; only a pair the table lacks is reported. Failing input, named:
        // llama-cpp-graph (2026-11-11), issue 846, whose thread names change
        // 9249 where the table links 8980, printed `differ {}`, as if the read
        // agreed.
        let held: BTreeSet<(String, String)> = relations
            .iter()
            .filter(|x| {
                x.relation_type.as_str_repr() == ty
                    && x.attributes.contains_key(TABLE_SOURCE_ATTRIBUTE)
            })
            .map(|x| {
                (
                    x.participants[0].as_str().to_string(),
                    x.participants[1].as_str().to_string(),
                )
            })
            .collect();
        // Subject → the claims about it naming an end the table does not pair
        // it with, each with the record it names.
        let mut unheld: HashMap<&str, Vec<(&Claim, &str)>> = HashMap::new();
        let mut unheld_pairs: BTreeSet<(&str, &str)> = BTreeSet::new();
        let mut apart: BTreeSet<&str> = BTreeSet::new();
        for s in &r.statings {
            for c in claims
                .iter()
                .filter(|c| c.claim_kind.as_deref() == Some(s.kind.as_str()))
            {
                if !s.states(c) {
                    apart.insert(c.id.as_str());
                    continue;
                }
                let (Some(subject), Some(other)) = (
                    c.subject.as_ref().map(|x| x.as_str()),
                    c.attributes.get(&s.attr).and_then(Value::as_str),
                ) else {
                    continue;
                };
                let pair = if s.subject_end == "from" {
                    (subject, other)
                } else {
                    (other, subject)
                };
                if held.contains(&(pair.0.to_string(), pair.1.to_string())) {
                    continue;
                }
                let list = unheld.entry(subject).or_default();
                if !list.iter().any(|(b, _)| b.id == c.id) {
                    list.push((c, other));
                    r.read_not_in_table += 1;
                }
                unheld_pairs.insert(pair);
            }
        }
        r.pairs_not_in_table = unheld_pairs.len();
        r.apart = apart.len();
        for rel in relations.iter_mut().filter(|x| {
            x.relation_type.as_str_repr() == ty && x.attributes.contains_key(TABLE_SOURCE_ATTRIBUTE)
        }) {
            r.relations += 1;
            if r.statings.is_empty() {
                continue;
            }
            let [from, to] = [&rel.participants[0], &rel.participants[1]];
            let mut by: Vec<&Claim> = Vec::new();
            for s in &r.statings {
                let (subject, other) = if s.subject_end == "from" {
                    (from, to)
                } else {
                    (to, from)
                };
                for c in about
                    .get(&(s.kind.as_str(), subject.as_str()))
                    .into_iter()
                    .flatten()
                {
                    if c.attributes.get(&s.attr).and_then(Value::as_str) == Some(other.as_str())
                        && s.states(c)
                        && !by.iter().any(|b| b.id == c.id)
                    {
                        by.push(c);
                    }
                }
            }
            let mut agree: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut differ: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            let shared: BTreeSet<&String> = r.statings.iter().flat_map(|s| &s.shared).collect();
            for a in shared {
                let Some(table) = rel.attributes.get(a).map(text) else {
                    continue;
                };
                for c in &by {
                    let Some(read) = c.attributes.get(a).map(text) else {
                        continue;
                    };
                    if fold(&read) == fold(&table) {
                        agree
                            .entry(a.clone())
                            .or_default()
                            .push(c.id.as_str().to_string());
                    } else {
                        differ
                            .entry(a.clone())
                            .or_default()
                            .push(json!({ "claim": c.id.as_str(), "value": read }));
                    }
                }
            }
            for a in agree.keys() {
                *r.agree.entry(a.clone()).or_default() += 1;
            }
            for a in differ.keys() {
                *r.differ.entry(a.clone()).or_default() += 1;
            }
            // The subject the statings look for claims about: when they
            // disagree on which end, both ends' documents are searched.
            let subjects: BTreeSet<&str> = r
                .statings
                .iter()
                .map(|s| {
                    if s.subject_end == "from" {
                        from.as_str()
                    } else {
                        to.as_str()
                    }
                })
                .collect();
            let (documents, read) = scope.searched(subjects.iter().copied());
            let stated = !by.is_empty();
            if stated {
                r.stated += 1;
            } else if documents > 0 && read == documents {
                r.searched_not_found += 1;
            } else {
                r.not_searched += 1;
            }
            // What the read says of this subject that the table does not: a
            // claim naming another end. Kept beside the row, not chosen
            // between, as `differ` keeps an attribute.
            let also_read: Vec<Value> = subjects
                .iter()
                .flat_map(|s| unheld.get(s).into_iter().flatten())
                .map(|(c, other)| json!({ "claim": c.id.as_str(), "names": other }))
                .collect();
            rel.attributes.insert(
                ATTESTATION_ATTRIBUTE.into(),
                json!({
                    "status": if stated { "stated" } else { "not stated" },
                    "by": by.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
                    "agree": agree,
                    "differ": differ,
                    "also_read": also_read,
                    "searched": { "documents": documents, "read": read },
                }),
            );
        }
        info!(ty = %ty, relations = r.relations, stated = r.stated,
            searched_not_found = r.searched_not_found, not_searched = r.not_searched,
            read_not_in_table = r.read_not_in_table, pairs_not_in_table = r.pairs_not_in_table,
            "atlas/attest: table relations asked of the read, and the read of the table");
        report.types.insert(ty, r);
    }
    report
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
#[path = "resolution_attest_tests.rs"]
mod tests;
