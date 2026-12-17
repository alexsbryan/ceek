// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/understanding-vocab/src/ontology/decl.rs@4b029d3d0
//! What an author DECLARES — the TOML-facing shapes under `[enrichment]`.
//!
//! Two families that turned out to be one concept: the investigation
//! pipeline's `[[enrichment.entity_types]]` / `[[enrichment.relationship_types]]`
//! / `[[enrichment.patterns]]` (lived in `recipe.rs`), and the version-1
//! ontology language's declared types on five axes (lived in
//! `enrichment/ontology/language.rs`). The `From` impls at the bottom are the
//! convergence: an investigation entity type IS a version-1 entity type with
//! untyped attributes. `OntologyVocabulary` (version 0's term overrides) is
//! here for the same reason — it is what [`super::ProsePolicy`] carries.
//!
//! `corpus-engine`'s `recipe_schema` test renders this file into
//! `ingest/crates/sovereign-recipes/SCHEMA.md`, so every `pub` item here is author-facing
//! documentation as well as code.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::derived::FoldBy;
pub use super::source::{
    FieldReader, FieldRelationDecl, MentionsDecl, MetadataSourceDecl, SameAsDecl, SourceDecl,
    SourceRef, TableSourceDecl,
};
use super::{
    AssertionPolicy, ChangePolicy, DerivationPolicy, IdentityPolicy, NavigationPolicy,
    OntologyPolicies, ProsePolicy, ShapePolicy,
};

fn is_false(value: &bool) -> bool {
    !value
}

fn default_true() -> bool {
    true
}

/// Per-domain term overrides for the configurable atlas pipeline's vocabulary.
/// Maps onto the engine's `Vocabulary`; any omitted term uses a generic default.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OntologyVocabulary {
    #[serde(default)]
    pub concern_term: Option<String>,
    #[serde(default)]
    pub position_term: Option<String>,
    #[serde(default)]
    pub tension_term: Option<String>,
    #[serde(default)]
    pub absence_term: Option<String>,
    #[serde(default)]
    pub evidence_term: Option<String>,
}

/// One typed entity an investigation extracts. The recipe author
/// declares the *shape* — name, description, expected attribute
/// keys — and the investigation pipeline generates the LLM
/// extraction prompt directly from this schema. No Rust required.
///
/// Example:
/// ```toml
/// [[enrichment.entity_types]]
/// name = "company"
/// description = "A corporation or legal entity"
/// attributes = ["name", "ticker", "cik", "role"]
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityTypeDecl {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Attribute keys the LLM should try to populate on each
    /// extracted instance. Free-form — the LLM extracts whatever
    /// keys it can locate in the chunk; missing keys land as null.
    #[serde(default)]
    pub attributes: Vec<String>,
}

/// One typed relationship the investigation extracts (e.g.
/// `revenue`, `investment`, `cloud_commitment`, `board_seat`).
/// Combined with [`EntityTypeDecl`], the schema fully drives the
/// LLM extraction prompt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipTypeDecl {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Attribute keys for the relationship instance — typically
    /// numeric (`amount_usd`, `percentage_of_total`) or temporal
    /// (`date`, `period`, `duration_years`).
    #[serde(default)]
    pub attributes: Vec<String>,
    /// `true` for asymmetric relationships (A → B is different
    /// from B → A: e.g. `revenue` and `investment`). `false` for
    /// symmetric ones (e.g. `co_membership`).
    #[serde(default = "default_true")]
    pub directional: bool,
}

/// A graph-level pattern to detect once the relationship graph is
/// built. The investigation pipeline runs every declared
/// [`PatternDecl`] after the graph is populated; matches land in
/// `pattern_findings.json` for the audit step.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PatternDecl {
    /// Money / influence flows in a cycle: A→B→C→A. Powered by
    /// petgraph's Tarjan SCC; filters cycles with `len >=
    /// min_entities` whose edges all match `edge_types`.
    CircularFlow {
        #[serde(default = "default_name_circular_flow")]
        name: String,
        #[serde(default)]
        description: String,
        #[serde(default = "default_circular_flow_min_entities")]
        min_entities: u32,
        edge_types: Vec<String>,
    },
    /// Same pair of entities connected by two edge types that
    /// represent distinct roles. Canonical example: `(investor,
    /// customer)` — A invests in B AND A is a major customer of
    /// B's product. `entity_roles` maps a free-form role name
    /// (used in narration) to a typed-edge specifier
    /// `"<edge_type>.<from|to>"` describing which side of the edge
    /// the entity sits on.
    RoleOverlap {
        #[serde(default = "default_name_role_overlap")]
        name: String,
        #[serde(default)]
        description: String,
        entity_roles: BTreeMap<String, String>,
    },
    /// Numeric-attribute threshold over edges of a single type.
    /// E.g. "revenue concentration > 10%": find revenue edges
    /// whose `percentage_of_total` attribute exceeds 0.10.
    Threshold {
        #[serde(default = "default_name_threshold")]
        name: String,
        #[serde(default)]
        description: String,
        edge_type: String,
        attribute: String,
        threshold: f64,
        #[serde(default = "default_comparison")]
        comparison: Comparison,
    },
    /// **Reserved — not yet implemented.** Recipe authors can
    /// declare `type = "custom_sql"` today; the runtime parses
    /// it cleanly and the validator surfaces a warning so the
    /// author knows it won't run yet. The future implementation
    /// will execute `query` on a read-only SQLite connection
    /// materialised from the relationship graph, with
    /// `set_authorizer` rejecting `ATTACH` / `PRAGMA` /
    /// `load_extension`, a 5-second statement timeout, and
    /// single-statement enforcement. See SYSTEM_OVERVIEW.md §3.10
    /// for the back-compat rationale: reserving the shape now lets
    /// us land the SQL escape hatch later without forcing a
    /// schema migration on recipes already in the wild.
    CustomSql {
        #[serde(default = "default_name_custom_sql")]
        name: String,
        #[serde(default)]
        description: String,
        /// SQL query against `entities` / `relationships` /
        /// `pattern_findings` tables. Validation is parse-only
        /// today; execution arrives in a follow-up PR.
        query: String,
    },
}

fn default_circular_flow_min_entities() -> u32 {
    3
}

// A pattern's `name` defaults to its `type` (ONTOLOGY_PRIMITIVES.md §1.6
// writes no name). One fn per variant because serde takes a zero-argument
// path; `pattern_name_defaults_to_type` pins each to its wire tag.
fn default_name_circular_flow() -> String {
    "circular_flow".into()
}

fn default_name_role_overlap() -> String {
    "role_overlap".into()
}

fn default_name_threshold() -> String {
    "threshold".into()
}

fn default_name_custom_sql() -> String {
    "custom_sql".into()
}

fn default_comparison() -> Comparison {
    Comparison::GreaterThan
}

/// Comparison operator for [`PatternDecl::Threshold`]. Strict
/// (`gt`/`lt`) by default — boundary-equal cases are rare in the
/// investigation domain and the recipe author can opt into
/// inclusive comparisons explicitly.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    GreaterThan,
    GreaterOrEqual,
    LessThan,
    LessOrEqual,
    Equal,
}

// ── Version-1 TOML types (rendered into SCHEMA.md) ──────────────────────────

pub use super::limits::{
    MAX_ENTITIES_PER_SECTION, MAX_WINDOW_CHARS, MIN_ENTITIES_PER_SECTION, MIN_WINDOW_CHARS,
};

/// `[enrichment.ontology]` under `version = 1`: the declaration language for
/// "your own types". Every key is optional; each defaults to today's
/// behaviour, so a block carrying only `version = 1` (or only the version-0
/// `guidance` / `vocabulary` keys) is exactly a version-0 block. Declared
/// types are predicates over the fixed atom kinds — kinds stay closed, types
/// are declared. See `svrn/docs/specs/ONTOLOGY_PRIMITIVES.md` §1 for the
/// ten worked declarations and §4 for what `recipe validate` checks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OntologyV1 {
    /// Domain-language extraction guidance, appended under "Domain focus" to
    /// the neutral Phase-1 prompt. Kept from version 0 as explanation; the
    /// declarations below are what generate the schema.
    #[serde(default)]
    pub guidance: String,
    /// Version-0 term overrides, still honoured. In version 1 prefer `label`
    /// on a type and `tension.label`; `validate` warns when both are set.
    #[serde(default)]
    pub vocabulary: Option<OntologyVocabulary>,
    /// Things the corpus must never be used for ("give dosing advice"). Read
    /// by the extraction prompt and the answer gate. Block-level.
    #[serde(default)]
    pub must_not: Vec<String>,
    /// The declared types (`[[enrichment.ontology.types]]`), each
    /// specializing one atom kind.
    #[serde(default)]
    pub types: Vec<OntologyTypeDecl>,
    /// How many entities one section may introduce in Phase 1. Absent takes
    /// the shipped schema's cap of 15 — raise it for a corpus whose sections
    /// enumerate (a data table, a list of recipients). Outside
    /// `MIN_ENTITIES_PER_SECTION`..=`MAX_ENTITIES_PER_SECTION` (5..=60) the
    /// recipe refuses at load rather than clamping.
    #[serde(default)]
    pub max_entities_per_section: Option<usize>,
    /// The most characters one window holds (`window_manifest`). Absent takes
    /// the shipped size; outside `MIN_WINDOW_CHARS`..=`MAX_WINDOW_CHARS` the
    /// recipe refuses at load.
    #[serde(default)]
    pub window_chars: Option<usize>,
    /// One document per window, never packed with another (`window_manifest`);
    /// a document over `window_chars` is still cut at its chunks. Absent: packed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window_alone: bool,
    /// Override the reader the declaration selects. Absent keeps the derived
    /// choice; `document` refuses a declaration the document reader cannot
    /// read, and `general` reads sections even when the declaration would
    /// support the document reader.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reader: Option<ReaderOverride>,
    /// Who speaks in the corpus, and which speakers are not subject matter.
    #[serde(default)]
    pub voices: VoicesDecl,
    /// What holds when: the clock and which claim types supersede.
    #[serde(default)]
    pub change: ChangeDecl,
    /// Which claim types can be in tension, and what makes two comparable.
    #[serde(default)]
    pub tension: TensionDecl,
    /// Opt-in derivation passes (interpretive configurations, arguments).
    #[serde(default)]
    pub derive: DeriveDecl,
    /// Graph patterns to detect over declared relation/event types. Same
    /// shapes as `[[enrichment.patterns]]` (`PatternDecl`).
    #[serde(default)]
    pub patterns: Vec<PatternDecl>,
    /// `[enrichment.ontology.navigation]` — how a reader walks the atlas per
    /// question kind (`NavigationPolicy`). Omit it, or any row, to take the
    /// spec's pre-registered defaults; the policy struct IS the TOML shape.
    #[serde(default)]
    pub navigation: NavigationPolicy,
    /// `[[enrichment.ontology.paths]]`, `sets`, `folds`: what fills a
    /// derived attribute (`derived.rs`).
    #[serde(default)]
    pub paths: Vec<super::derived::PathDecl>,
    #[serde(default)]
    pub sets: Vec<super::derived::SetDecl>,
    #[serde(default)]
    pub folds: Vec<super::derived::FoldDecl>,
    /// `[[enrichment.ontology.tenures]]`: tables of terms, who held a seat or
    /// a title when (`tenure.rs`, spec/ONTOLOGY.md §4.3). A title names its
    /// holder on a paper's date; a bench is the holders sitting on a case's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tenures: Vec<super::tenure::TenureDecl>,
    /// Source-pinned procedural paths that derive court party claims.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party_bridges: Option<super::party_bridge::PartyBridgesDecl>,
}

impl OntologyV1 {
    /// Map the parsed block onto the five axes. Pure; the only judgement calls
    /// are the two label→term mappings, both documented on the fields they
    /// read (`tension.label`, `OntologyTypeDecl::label`).
    pub fn into_policies(self) -> OntologyPolicies {
        let mut terms = self.vocabulary.unwrap_or_default();
        if let Some(label) = &self.tension.label {
            terms.tension_term = Some(label.clone());
        }
        if let Some(label) = self
            .types
            .iter()
            .filter(|t| t.kind == TypeKind::Claim)
            .find_map(|t| t.label.as_ref())
        {
            terms.position_term = Some(label.clone());
        }

        // Read before `self.types` moves into `ShapePolicy` below.
        let declares_types = !self.types.is_empty();

        let mut identity = BTreeMap::new();
        let mut identity_fallback = BTreeMap::new();
        for t in &self.types {
            if !t.identity.is_empty() {
                identity.insert(t.name.clone(), t.identity.clone());
            }
            if !t.identity_fallback.is_empty() {
                identity_fallback.insert(t.name.clone(), t.identity_fallback.clone());
            }
        }

        OntologyPolicies {
            shape: ShapePolicy {
                types: self.types,
                max_entities_per_section: self.max_entities_per_section,
                window_chars: self.window_chars,
                window_alone: self.window_alone,
            },
            assertion: AssertionPolicy {
                voices: self.voices,
                must_not: self.must_not,
            },
            identity: IdentityPolicy {
                identity,
                identity_fallback,
            },
            change: ChangePolicy {
                clock: self.change.clock.unwrap_or_default(),
                supersedes: self.change.supersedes,
                document: self.change.document,
            },
            derivation: DerivationPolicy {
                tension: self.tension,
                patterns: self.patterns,
                // Phase 8's prompt is written in the literary frame, so a
                // corpus that declares its OWN types gets the rollups only
                // when its author asked (ONTOLOGY_MIGRATION §P4: "Phase 8
                // off for declared corpora until a neutral prompt
                // exists"). A block that declares nothing keeps today's
                // `true`, which is invariant I1.
                configurations: self.derive.configurations.unwrap_or(!declares_types),
                arguments: self.derive.arguments.unwrap_or(false),
                derived: super::derived::DerivedPolicy {
                    paths: self.paths,
                    sets: self.sets,
                    folds: self.folds,
                },
                tenures: self.tenures,
                party_bridges: self.party_bridges,
            },
            prose: ProsePolicy {
                guidance: self.guidance,
                terms,
            },
            navigation: self.navigation,
            reader: self.reader,
        }
    }
}

/// One declared type (`[[enrichment.ontology.types]]`). `name` and `kind`
/// are required; every other facet is optional and most apply to one kind
/// only (`from`/`to` to relations, `participants` to events, `of` to states,
/// `force`/`deontic`/`subject`/`grades`/`anchors`/`scope` to claims).
/// `recipe validate` checks that every reference resolves to a declared type.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OntologyTypeDecl {
    /// The author's noun for the type (`coin`, `rule`, `symptom`). Becomes
    /// the atom's `subtype` and the schema enum value.
    pub name: String,
    /// The atom kind this type specializes. Closed set.
    pub kind: TypeKind,
    /// What the type is, for the extraction prompt.
    #[serde(default)]
    pub description: String,
    /// Typed attributes in four value families (text, quantity, time, ref).
    /// At most `MAX_ATTRS_PER_TYPE`.
    #[serde(default)]
    pub attributes: Vec<AttrDecl>,
    /// A declared type this one is a kind of (`sceatta` specializes `coin`).
    /// The child inherits the parent's attributes and identity.
    #[serde(default)]
    pub specializes: Option<String>,
    /// A declared type this one is a part something plays (`ruler` is a role
    /// of `person`). Recorded as a State on the rigid atom, never a merge.
    #[serde(default)]
    pub role_of: Option<String>,
    /// Relations only: the declared type at the source end.
    #[serde(default)]
    pub from: Option<String>,
    /// Relations only: the declared type at the target end.
    #[serde(default)]
    pub to: Option<String>,
    /// Events only: role name → declared type of the participant.
    #[serde(default)]
    pub participants: BTreeMap<String, String>,
    /// States only: the declared type the state is of.
    #[serde(default)]
    pub of: Option<String>,
    /// Where instances come from without a model call: a table file
    /// (`TableSourceDecl`), or the documents' own metadata fields, one atom
    /// per identity value (`MetadataSourceDecl`).
    #[serde(default)]
    pub source: Option<SourceDecl>,
    /// What the UI calls instances of this type. Defaults to `name`. On the
    /// first claim type that sets it, this also becomes the position term.
    #[serde(default)]
    pub label: Option<String>,
    /// External identifiers that make two mentions one thing (`rxnorm_id`).
    /// An external key merges strictly.
    #[serde(default)]
    pub identity: Vec<String>,
    /// Descriptive keys used when no external identifier is present
    /// (`["name", "employer"]`). A descriptive key is judged, not trusted.
    #[serde(default)]
    pub identity_fallback: Vec<String>,
    /// When two mentions are one particular, in the author's words. RESOLVE
    /// gives it to the model beside the candidates whenever no `identity` key
    /// settles the question (ONTOLOGY_METHOD.md §The core).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_criterion: Option<String>,
    /// The posterior a link decided by evidence must reach; RESOLVE weighs
    /// every source at what it is estimated to be worth on the corpus
    /// (ONTOLOGY_METHOD.md §Identity). Absent: the most probable decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_bar: Option<f64>,
    /// Attributes whose values must agree: two mentions whose values differ,
    /// both read, are different particulars. Each a declared attribute with
    /// `values`, READ per statement as one forced choice over them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub identity_necessary: Vec<String>,
    /// Claims only, REQUIRED there: what a source does with the claim.
    #[serde(default)]
    pub force: Option<Force>,
    /// Claims with `force = "directive"` only: the deontic modes the type can
    /// carry. `forbid X` is stored as `require not-X`.
    #[serde(default)]
    pub deontic: Vec<Deontic>,
    /// Claims only: the declared entity, event or state type the claim is
    /// about (the is-about relation).
    #[serde(default)]
    pub subject: Option<String>,
    /// Claims only: an ordered evidence scale, strongest first
    /// (`["trial", "case-series", "member-report"]`).
    #[serde(default)]
    pub grades: Vec<String>,
    /// Claims only: which anchor kinds count as evidence when it matters
    /// (`["table", "figure", "text"]`). Anchors are mandatory regardless.
    #[serde(default)]
    pub anchors: Vec<String>,
    /// Claims only: whether the claim is about the work or inside it.
    /// Default universal.
    #[serde(default)]
    pub scope: Option<ClaimScopeDecl>,
    /// Claims only: fixed forms that state a claim of this kind, read from
    /// each document's text by pattern, no model call (RESOLVE's rule reader,
    /// `corpus_engine` `resolution_rules`). Each match is one claim (or one
    /// per item of `each`), quoting the match, about the one record of the
    /// claim's `subject` type that its document's fields name. A document that
    /// names none, or several, gets no claim from a rule, and the rule's
    /// report counts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<RuleDecl>,
    /// Claims only: the documents a claim of this kind may come from, by
    /// their fields ([`DocumentFilter`]). A claim read from any other
    /// document, by the reader or by a rule, is refused at RESOLVE with its
    /// reason, never re-kinded: a `holding` is what the Court's opinion says,
    /// so one read from a dissent or from counsel's argument is not one.
    /// Empty: every document.
    #[serde(default, skip_serializing_if = "DocumentFilter::is_empty")]
    pub documents: DocumentFilter,
    /// Claims only: the attributes a statement of this kind is not one
    /// without (`required = ["change"]`: a fix statement that names no change
    /// states no fix). The document reader refuses, and counts, a statement it
    /// reads without one (`corpus_engine` `document_read`). Empty: none. The
    /// operator's frame act, 2026-11-19.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required: Vec<String>,
    /// Claims with `required` only: offer the kind only to a document that
    /// names a record each required reference could land on, by its fields or
    /// a name in its own text, and do not ask a window where no document is
    /// offered any kind (its documents are reported not read). Off: the kind
    /// is offered as `documents` says, and `required` only refuses. Part of
    /// `required` from the frame act of 2026-11-19 (the llama.cpp CUDA slice:
    /// 215 of 376 windows could ground no fix link and were read anyway);
    /// split off by the operator's Alteration of 2026-12-01, because a window
    /// not asked leaves its documents not read, which a read's coverage counts
    /// against it (rung 8 attempt 4's registration: about 120 windows).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub offer_where_grounded: bool,
    /// Claims with `rules` only: who reads statements of this kind
    /// ([`ReadBy`]). `"rules"`: the kind's `rules` alone; the window reader
    /// is not offered it, and RESOLVE refuses a claim of it the reader read,
    /// recorded with its kind, document and words, keeping every claim a
    /// rule read. Absent: the reader and the rules. For a statement made only
    /// in fixed forms, read exactly by a rule, whose readings by the reader
    /// often name no member and so block a bench (spec/ONTOLOGY.md 4.4, law
    /// R1; the court floor's readings capped the derivable coalitions at 40
    /// to 47 of 60 over two reads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_by: Option<ReadBy>,
    /// Claims only: read pair by pair ([`PairDecl`], RESOLVE's pair reader,
    /// `corpus_engine` `resolution_pairs`). Each candidate pair is the one
    /// record of the kind's `subject` type a document's fields name and a
    /// record of the `other` attribute's type the same document's fields
    /// name; the reader is asked one closed question per pair over the
    /// sentences of the documents that name both. Absent: no pair is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairs: Option<PairDecl>,
    /// Claims only: the period a statement is for, its start derived by RESOLVE
    /// rather than read ([`PeriodDecl`], `corpus_engine` `resolution_periods`).
    /// The reader states the period's end and its span; the start is the day
    /// after the preceding end of that span the same `within` group states.
    /// Absent: a start is whatever the reader read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<PeriodDecl>,
    /// Claims only: a figure's sign normalized at RESOLVE against the
    /// polarity its line's label carries ([`SignDecl`], `corpus_engine`
    /// `resolution_signs`). Absent: a value is whatever the reader read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign: Option<SignDecl>,
    /// Claims only: the values a claim's own fields must hold for RESOLVE to
    /// keep it, field → allowed values (`admit = { entity = ["the filer"] }`);
    /// a claim holding another value, or none, is refused and recorded with
    /// its reason (spec/ONTOLOGY.md 4.8). Empty: every claim.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub admit: BTreeMap<String, Vec<String>>,
    /// Claims only: a field RESOLVE reads from the heading of the claim's page
    /// rather than the reader ([`HeadingDecl`], spec/ONTOLOGY.md 4.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<HeadingDecl>,
    /// Claims only: a figure's scale read by RESOLVE from its page's own words
    /// ([`ScalesDecl`]), not the reader's copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scales: Option<ScalesDecl>,
    /// Claims only: claims of one cell at two precisions resolved to the finer
    /// ([`CellsDecl`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cells: Option<CellsDecl>,
    /// Claims only: RESOLVE's line reader, a closed question per page line a
    /// concept's declared labels match and no claim states ([`LinesDecl`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<LinesDecl>,
    /// Claims only: RESOLVE's table reader ([`TotalsDecl`]): code finds each
    /// table of bare-year columns on a page, Flash answers one closed question,
    /// which row is the total of a concept, and code writes that row's figures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totals: Option<TotalsDecl>,
}

/// How a claim kind is read pair by pair (`pairs = { other, answer }` on a
/// claim type). `closes`, a merged change's own text stating it fixes an
/// issue: `pairs = { other = "issue", answer = "certainty" }`. For every
/// document the kind's `documents` admit, the pairs are its one record of the
/// kind's `subject` type and each record of `other`'s type its fields name;
/// the sentences of those documents that name the other record (by a name
/// the document's fields give it, or its identity value) are put to the
/// reader with one question: does this text make a statement of this kind
/// about this pair, and with which of `answer`'s declared values, or none;
/// and which numbered sentence says it. The claim quotes that sentence, is
/// pinned to it, and names the reader that answered.
///
/// Failing input, named: the window reader of the llama.cpp CUDA slice
/// (read-v7, 2026-11-20), asked to find fixes in a window of a thread, wrote
/// fix claims for contrary, mention, prerequisite, first-bad-commit and
/// build-hash sentences: 132 of the key's 140 fix links with 44 false.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairDecl {
    /// The claim's `ref` attribute that names the pair's other end.
    pub other: String,
    /// A text attribute of the claim with declared `values`: the reader
    /// answers one of them, or none (no statement of the kind about the pair).
    pub answer: String,
    /// The forms in which a sentence names the other record, each a regular
    /// expression in which `{name}` stands for one of the names the
    /// document's fields give it (escaped): `["#{name}", "/pull/{name}"]`.
    /// Empty: any name standing as a token. Why: a change named only by a
    /// hex prefix of its merge commit in a thread is a version, build, bisect
    /// or base-commit line far more often than a fix ("Using the patch ... on
    /// top of f9f09f02c I was able to confirm the crash fixed" read as a fix
    /// by the commit's change; the Vulkan dev slice, 2026-11-29), and the
    /// recipe, not the engine, knows how its documents name a record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<String>,
    /// The `answer` values that state the claim's content (`spec/ONTOLOGY.md`
    /// 4.11): a claim whose value is another keeps it and states no relation,
    /// so a report that a change was tried and did not fix the issue, or a
    /// quotation of another's fix, never attests a `fixes` row. Empty: every
    /// value states, as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
}

/// The period a claim kind's statements are for, with its start derived, not
/// read (`period = { span, end, start, within, ends }` on a claim type,
/// spec/ONTOLOGY.md 4.7). The reader states `end` (a YYYY-MM-DD date) and
/// `span`, a text attribute whose declared values are each `instant` or a
/// length, `<n> months` or `<n> weeks`; it is not offered `start`. RESOLVE
/// fills `start` from the period ends the statement's group states: every
/// `end` its claims of the kind state and every value of the `ends` document
/// fields, over the documents sharing the `within` field's value. The start is
/// the day after the stated end that precedes `end` by the span (within a
/// week, the closest); with none, a span in weeks starts `7n - 1` days before
/// its end, and a span in months on a group whose every stated end is a
/// month's last day starts on the first day `n` months back; else the claim is
/// refused, naming it. An `instant` has no start.
///
/// Failing input, named: SEC filings read by the window reader (rung 8-SEC
/// development, 2026-11-29), which stated starts by its own date arithmetic:
/// 114 of 180 ungradeable claims on nine filings, 52/53-week years and 13-week
/// quarters miscounted, the prior period's end written as the start.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeriodDecl {
    /// The text attribute naming the span: `instant`, `<n> months`, `<n> weeks`.
    pub span: String,
    /// The attribute holding the period's last day, or the instant, YYYY-MM-DD.
    pub end: String,
    /// The attribute RESOLVE fills with the period's first day.
    pub start: String,
    /// The document field whose value groups the documents one calendar
    /// belongs to (a filing).
    pub within: String,
    /// Document fields that state a period end of the group (a cover's).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ends: Vec<String>,
    /// Snap a stated end to the group's own calendar: the `ends` fields'
    /// values and the year ends that calendar gives before them (its months'
    /// last days, or its 52/53-week rule), when it lies within this many days
    /// of one and is none of them. Absent: ends are as stated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snap_days: Option<i64>,
    /// A pattern over a balance's label (its quote before the figure): one it
    /// matches ("beginning of year") is the balance at the calendar end before
    /// the one stated. Absent: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<String>,
    /// Date each figure by its table's column header, in code: a header of
    /// bare fiscal-year labels ("2022 2021 2020") maps label `L` to the
    /// calendar end `k = focus - L` years before the cover's, `focus` being this
    /// document field (the fiscal year the cover's period is named for). A
    /// header that cannot be paired with the row's figures is skipped, recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<ColumnsDecl>,
}

/// The column dating of a `period` (`columns = { focus, value }`): `focus` the
/// document field naming the fiscal year the cover's period is named for,
/// `value` the attribute holding the figure whose column is found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColumnsDecl {
    pub focus: String,
    pub value: String,
}

/// How a claim kind's figure is signed (`sign = { value, by, polarity }` on a
/// claim type, spec/ONTOLOGY.md 4.8). The reader states `value` exactly as the
/// page prints it, parentheses and minus included; RESOLVE reads the line's
/// label (the claim's quote before its first figure) and signs the figure as
/// the concept is signed: the polarity entry whose `concepts` holds the
/// claim's `by` value says which label words name the concept's positive
/// direction and which its negative. A parenthesized term says what a
/// parenthesized figure is ("Income tax (expense)/benefit": a figure in
/// parentheses is an expense); a label naming one direction only signs the
/// figure by it (a figure on "Net cash used in ..." is negative), where on a
/// `subtracted` concept parentheses on a positive-only line mark a deduction,
/// not a negative amount ("Provision for income taxes (191,722)" is an
/// expense of 191,722). A label whose terms conflict, or a `subtracted`
/// concept's parenthesized figure on a line naming neither direction, is
/// refused, naming it. A concept with no entry keeps the printed sign.
///
/// Failing input, named: rung 8-SEC attempt 1 (ledger row 32): 25 of the 83
/// wrong values were signs flipped on "(Provision) benefit for income taxes"
/// and "(expense)/benefit" lines, after the declaration's description had
/// said how to sign them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignDecl {
    /// The text attribute holding the figure as printed; RESOLVE rewrites it
    /// signed (`-1,234` or `1,234`), its digits unchanged.
    pub value: String,
    /// The attribute whose value picks the polarity entry (a concept).
    pub by: String,
    /// One entry per family of concepts signed alike.
    pub polarity: Vec<PolarityDecl>,
}

/// One family of concepts signed alike ([`SignDecl::polarity`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolarityDecl {
    /// The `by` values this entry signs.
    pub concepts: Vec<String>,
    /// Label words naming the concept's positive direction (`expense`).
    pub positive: Vec<String>,
    /// Label words naming its negative direction (`benefit`).
    pub negative: Vec<String>,
    /// Parentheses on a line naming only the positive direction mark a
    /// deduction (an expense line of an income statement), not a negative.
    #[serde(default)]
    pub subtracted: bool,
}

/// A claim field read by RESOLVE from its page's heading, not by the reader
/// (`heading = { ... }` on a claim type, spec/ONTOLOGY.md 4.8). The heading
/// is the page's first `lines` lines. `others` patterns there (a parent-only
/// or cross-guarantee heading) make the claim another entity's; else each
/// company name the `names` pattern finds there (group `name`) is compared
/// with the filer's names: the `filer` document fields' values, and the names
/// the `aliases` pattern (group `name`) finds in the `within` group's pages
/// (all of them when it finds one, those matching a filer field when it finds
/// several, a combined filing's registrants). A name that is none of the
/// filer's makes the claim another entity's; no name found leaves it the
/// filer's, the absence recorded. `field` takes `filer_value` or `other_value`.
///
/// Failing input, named: rung 8-SEC attempt 1 (ledger row 32), a utility's
/// statements in its parent's combined filing stated as the parent's; on 20
/// development filings the reader, asked whose statement a figure was in,
/// answered "the filer" every time, Amcor's cross-guarantee group included.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadingDecl {
    pub field: String,
    pub filer_value: String,
    pub other_value: String,
    pub filer: Vec<String>,
    pub within: String,
    #[serde(default)]
    pub aliases: Option<String>,
    pub names: String,
    #[serde(default)]
    pub others: Vec<String>,
    pub lines: usize,
}

/// A figure's scale read by RESOLVE from its page (`scales = { ... }`): a
/// `fixed` value by another field's value (a per-share amount is in ones);
/// else the scale word printed right after the figure (`words`: "billion");
/// else the nearest `headers` match above the figure on its page, one whose
/// `units` holds the claim's `by` value first; else the claim is refused,
/// naming it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScalesDecl {
    pub field: String,
    pub value: String,
    pub by: String,
    #[serde(default)]
    pub fixed: BTreeMap<String, String>,
    #[serde(default)]
    pub words: BTreeMap<String, String>,
    pub headers: Vec<ScaleHeaderDecl>,
    /// The scale of a figure printed in full (at least `full_digits` digits)
    /// under no header and with no word: its digits are the amount.
    #[serde(default)]
    pub full_digits: Option<usize>,
    #[serde(default)]
    pub full_value: Option<String>,
    /// Units whose figure printed in full is `full_value` before any header:
    /// a share count of ten digits is shares, whatever scale its table's
    /// dollars are in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub full_units: Vec<String>,
    /// A document field grouping a filing's pages (`within = "filing_id"`):
    /// a figure whose page states no scale takes the scale most of its
    /// group's pages that state one for its unit state (a note page under
    /// the statements' "(Dollars in millions)"), named as such. Absent: such a
    /// figure is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

/// One scale statement a page heads a table with (`(in thousands)`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScaleHeaderDecl {
    pub pattern: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<String>,
}

/// One cell's claims at two precisions (`cells = { ... }`): claims of the
/// same `within` group and `fields` values whose amounts (`value` times the
/// `scales` factor of `scale`) agree within the coarser's rounding are one
/// statement: the finer is kept and records the coarser as consistent; ones
/// that disagree are both kept, a conflict.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CellsDecl {
    pub fields: Vec<String>,
    pub value: String,
    pub scale: String,
    pub within: String,
    pub scales: BTreeMap<String, f64>,
    /// Values of the `fields`' first field (a concept) whose cell's claims
    /// disagree, with a pattern over each claim's label: the claims whose label
    /// matches are kept and the others dropped, recorded ("Net income
    /// attributable to" over "Net income" before noncontrolling interests).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub prefer: BTreeMap<String, String>,
}

/// RESOLVE's line reader (`lines = { by, labels }`): each page line that a
/// `labels` pattern of a `by` value matches, holding a figure, on a page no
/// claim of that value came from, is put to the reader with its page: does
/// the line state that value, and the figures' fields. Each answer is a claim
/// of the kind, quoting the line, pinned to it, naming the reader.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinesDecl {
    pub by: String,
    pub labels: BTreeMap<String, Vec<String>>,
}

/// The table reader (`totals = { by, value, unit, span, end, concepts }`): for
/// each page a concept's `page` pattern matches, from which no claim of the
/// concept came, the page's tables (rows ending in as many figures as a
/// header line above them has bare year labels) are found in code; Flash is
/// asked, per table, which numbered row is the concept's total, or none; the
/// answer's row becomes one claim per column, its `value` the column's figure
/// as printed, `unit` and `span` as declared, its end dated by `period`'s
/// columns. The answer is a few tokens, so its call reserves little.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotalsDecl {
    pub by: String,
    pub value: String,
    pub unit: String,
    pub span: String,
    pub end: String,
    #[serde(default)]
    pub concepts: BTreeMap<String, TotalConceptDecl>,
    /// Rollforward balances (`balances.<concept> = { page, unit,
    /// description }`): on a page `page` matches, from which no claim of the
    /// concept came, code finds the rows labelled with their own date
    /// ("Balance at December 31, 2021", "Balances as of ...", "Balance,
    /// ...") that end in as many figures; the reader is asked, per such
    /// table, which numbered column holds the concept, or none; code writes
    /// that column's figure of each row, an instant dated by the row's label
    /// (`period`'s snap holds it to the filing's calendar; its column dating
    /// leaves it alone).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub balances: BTreeMap<String, BalanceConceptDecl>,
}

/// One concept the table reader reads from a rollforward's dated balances.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BalanceConceptDecl {
    /// A pattern a page holding the concept's rollforward matches.
    pub page: String,
    pub unit: String,
    /// What the column holds, for the question.
    pub description: String,
}

/// One concept the table reader asks about.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TotalConceptDecl {
    /// A pattern a page holding the concept's table matches.
    pub page: String,
    pub unit: String,
    pub span: String,
    /// What the total is, for the question.
    pub description: String,
    /// A pattern over a row's label (its section's words included): only
    /// rows it matches are offered. Absent: every row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<String>,
    /// A pattern over a row's label naming a rollforward's opening balance
    /// ("Balance at beginning of year"): where declared, the reader is also
    /// asked which offered row is the opening balance, and that row's figures
    /// are dated a year before their columns (`period`'s calendar end before).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<String>,
}

/// Who reads statements of a claim kind (`read_by` on a claim type,
/// spec/ONTOLOGY.md 4.4). A closed set: any other value is refused at load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadBy {
    /// The kind's own `rules`, and nothing else.
    Rules,
}

/// Which documents something applies to, by the documents' own fields: one
/// map of field → the values it may hold (every field must hold one; a
/// document lacking the field holds none), or a list of such maps, any one
/// of which admits it. `{ kind = ["minutes"] }`;
/// `[{ kind = ["report"] }, { opinion_type = ["majority"] }]`, the report or a
/// majority opinion, though a report has no `opinion_type`. Empty: every
/// document. A claim type's `documents` and a rule's share this one reading.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DocumentFilter {
    /// One set of conditions, all of which hold.
    All(BTreeMap<String, Vec<String>>),
    /// Alternatives: a document any one of them admits.
    Any(Vec<BTreeMap<String, Vec<String>>>),
}

impl Default for DocumentFilter {
    fn default() -> Self {
        Self::All(BTreeMap::new())
    }
}

impl DocumentFilter {
    /// Whether it admits every document.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::All(m) => m.is_empty(),
            Self::Any(v) => v.is_empty() || v.iter().any(BTreeMap::is_empty),
        }
    }

    /// Every field it names, for validation.
    pub fn fields(&self) -> Vec<&str> {
        let maps: Vec<&BTreeMap<String, Vec<String>>> = match self {
            Self::All(m) => vec![m],
            Self::Any(v) => v.iter().collect(),
        };
        let mut out: Vec<&str> = maps
            .iter()
            .flat_map(|m| m.keys().map(String::as_str))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Whether a document with these fields is admitted. A field's value is a
    /// string, each string of a list, or any other JSON value as text.
    pub fn admits(&self, fields: &serde_json::Map<String, serde_json::Value>) -> bool {
        let holds = |m: &BTreeMap<String, Vec<String>>| {
            m.iter().all(|(field, accepted)| {
                let held: Vec<String> = match fields.get(field) {
                    Some(serde_json::Value::String(s)) => vec![s.clone()],
                    Some(serde_json::Value::Array(a)) => a
                        .iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect(),
                    Some(serde_json::Value::Null) | None => Vec::new(),
                    Some(other) => vec![other.to_string()],
                };
                held.iter().any(|h| accepted.iter().any(|a| a == h))
            })
        };
        match self {
            Self::All(m) => holds(m),
            Self::Any(v) => v.is_empty() || v.iter().any(holds),
        }
    }
}

/// One fixed form a claim kind is stated in (`rules = [{ … }]` on the claim
/// type). `"MR. JUSTICE DOUGLAS dissents."` is a `vote`:
/// `{ id = "dissents", pattern = '…(?P<justice>…) dissents\.', fields = { stance = "dissent" } }`.
///
/// A fixed form is one whose words are the statement whatever surrounds
/// them: an opinion's heading, a syllabus line, a ballot record. A pattern
/// over free speech is no reading of it: "fixed by #123" also matches "is
/// this fixed by #123?", "not fixed by #123" and a quotation of someone else
/// (llama-cpp-graph, 2026-11-11: negation, questions and quoted speech read as
/// fixes). What is said in prose is the reader's to read; every rule's claim
/// is marked as read by rule (`__read_by_rule`) so a view can tell them apart.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDecl {
    /// Names the rule on each claim it reads and in its report.
    pub id: String,
    /// A regular expression (Rust `regex` syntax) over a document's text.
    /// Each named group fills the claim field of the same name; a group that
    /// names no declared field is refused at load.
    pub pattern: String,
    /// Field → the value every claim the rule reads takes (a stance, a kind).
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// A named group holding a list of names ("Brennan, White, and Marshall"):
    /// one claim per item, the item filling `field`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<EachDecl>,
    /// The documents this rule reads ([`DocumentFilter`]): a document it
    /// does not admit is not read by this rule. Empty: every document.
    #[serde(default, skip_serializing_if = "DocumentFilter::is_empty")]
    pub documents: DocumentFilter,
    /// The claim's content, `{field}` replaced by its value; absent, the
    /// matched text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// A list a rule reads one claim per item of (`RuleDecl::each`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EachDecl {
    /// The named group holding the list.
    pub group: String,
    /// The claim field each item fills.
    pub field: String,
    /// The separator between items, a regular expression; absent, commas
    /// and "and" (`\s*(?:,\s*(?:and\s+)?|\s+and\s+)\s*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    /// A regular expression every item must match whole; its group `value`,
    /// else the whole item, fills the field. An item that does not match
    /// (`C. J.` between names in "Burger, C. J., and Brennan") is no claim,
    /// counted. Absent: every item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
}

impl OntologyTypeDecl {
    /// Whether this claim has the force and subject contract required by the
    /// accountable document reader. Source-backed metadata entities are
    /// references only and need declared identity fields; the reader never
    /// re-extracts them.
    pub fn is_document_reading_eligible(&self, declared_types: &[Self]) -> bool {
        self.kind == TypeKind::Claim
            && self.force.is_some()
            && self
                .subject
                .as_deref()
                .is_some_and(|s| resolvable_subject(s, declared_types))
    }

    /// Whether only this kind's `rules` read it (`read_by = "rules"`): the
    /// window reader is not offered it, and RESOLVE refuses a claim of it the
    /// reader read (spec/ONTOLOGY.md 4.4).
    pub fn read_only_by_rules(&self) -> bool {
        self.read_by == Some(ReadBy::Rules)
    }

    /// The fields RESOLVE fills for this kind, which no reader is asked for:
    /// a `period`'s start, a `heading` field, a `scales` field
    /// (spec/ONTOLOGY.md 4.7, 4.8).
    pub fn resolved_fields(&self) -> Vec<&str> {
        let mut out = Vec::new();
        if let Some(p) = &self.period {
            out.push(p.start.as_str());
        }
        if let Some(h) = &self.heading {
            out.push(h.field.as_str());
        }
        if let Some(s) = &self.scales {
            out.push(s.field.as_str());
        }
        out
    }

    /// What a read statement of this type is about: a claim's `subject`, a
    /// state's holder (`of`), a relation's first endpoint (`from`).
    pub fn read_subject(&self) -> Option<&str> {
        match self.kind {
            TypeKind::Claim => self.subject.as_deref(),
            TypeKind::State => self.of.as_deref(),
            TypeKind::Relation => self.from.as_deref(),
            TypeKind::Entity | TypeKind::Event => None,
        }
    }

    /// The fields a read statement of this type carries that its shape
    /// declares rather than its attributes: a state's value, named for the
    /// state type; a relation's other endpoint ([`STATEMENT_TO`]), a reference
    /// to its `to` type. The reader asks them, validation and projection keep
    /// them, and a record view lists them, all from here.
    pub fn implied_fields(&self) -> Vec<AttrDecl> {
        let field = |name: String, family, description: String| AttrDecl {
            name,
            family,
            description,
            derived: None,
            by: None,
            exclusive: false,
            rests_on: Vec::new(),
        };
        match self.kind {
            TypeKind::State => vec![field(
                self.name.clone(),
                AttrFamily::Text { values: Vec::new() },
                self.description.clone(),
            )],
            TypeKind::Relation => self
                .to
                .iter()
                .map(|to| {
                    field(
                        STATEMENT_TO.into(),
                        AttrFamily::Ref { of: to.clone() },
                        format!("the {to} it relates to"),
                    )
                })
                .collect(),
            TypeKind::Claim | TypeKind::Entity | TypeKind::Event => Vec::new(),
        }
    }

    /// Whether the document reader reads statements of this type: an eligible
    /// claim, or a state or relation whose holder RESOLVE decides (a
    /// relation's other endpoint must be declared, for its Pick).
    pub fn is_read_statement(&self, declared_types: &[Self]) -> bool {
        match self.kind {
            TypeKind::Claim => self.is_document_reading_eligible(declared_types),
            TypeKind::State => self
                .read_subject()
                .is_some_and(|s| resolvable_subject(s, declared_types)),
            TypeKind::Relation => {
                self.read_subject()
                    .is_some_and(|s| resolvable_subject(s, declared_types))
                    && self
                        .to
                        .as_deref()
                        .is_some_and(|t| declared_types.iter().any(|d| d.name == t))
            }
            TypeKind::Entity | TypeKind::Event => false,
        }
    }
}

/// A relation statement's field naming its other endpoint.
pub const STATEMENT_TO: &str = "to";

/// Whether RESOLVE can decide the records of `subject_name`: an entity or an
/// event it identifies by criterion, or an entity a metadata source projects
/// by declared identity fields.
fn resolvable_subject(subject_name: &str, declared_types: &[OntologyTypeDecl]) -> bool {
    declared_types
        .iter()
        .find(|subject| subject.name == subject_name)
        .is_some_and(|subject| {
            let resolvable = match &subject.source {
                None => subject.identity_criterion.is_some(),
                Some(SourceDecl::Metadata(_)) => {
                    !subject.identity.is_empty()
                        && subject.identity.iter().all(|key| {
                            subject.attributes.iter().any(|attribute| {
                                attribute.name == *key && attribute.derived.is_none()
                            })
                        })
                }
                Some(SourceDecl::Table(_) | SourceDecl::Fields(_)) => false,
            };
            match subject.kind {
                TypeKind::Entity => resolvable,
                TypeKind::Event => subject.source.is_none() && subject.identity_criterion.is_some(),
                _ => false,
            }
        })
}

/// The atom kind a declared type specializes. Closed set: a new kind is a
/// design change to the atom model, not a recipe edit. Spellings match
/// `AtomType::label()` (`type_kind_spelling_matches_atom_type_label`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeKind {
    /// A re-identifiable particular (things are basic).
    #[default]
    Entity,
    /// A typed link between two declared types (`from` / `to`).
    Relation,
    /// Content plus force, with an evidence anchor.
    Claim,
    /// Something that happened, with `participants`.
    Event,
    /// A condition of a declared type (`of`), with a trajectory.
    State,
}

/// One typed attribute on a declared type. `name` and `type` are required;
/// the remaining keys belong to the family named by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AttrDecl {
    /// The attribute key the extractor fills (`weight`, `dose`, `valid`).
    pub name: String,
    /// The value family, selected with `type = "…"`, plus its family keys.
    #[serde(flatten)]
    pub family: AttrFamily,
    /// What the attribute holds, for the extraction prompt.
    #[serde(default)]
    pub description: String,
    /// The declared path or fold that fills it, instead of the extractor
    /// (`derived.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived: Option<String>,
    /// How a record holds what its statements read of this field: `agree`,
    /// `all`, `most`, `earliest` or `latest`, decided as a fold's `by` is
    /// over each statement's reading. Absent on a field of a type RESOLVE
    /// decides, the declaration language supplies `agree` when the document
    /// reader reads the declaration (`recipe_ontology::resolve_defaults` in
    /// corpus-engine); elsewhere each statement keeps its own reading and the
    /// record holds none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<FoldBy>,
    /// A listed text attribute (`values`) whose values exclude each other:
    /// one applies per record (a coin has one metal). Without it a reader's
    /// pick of one value per statement says nothing of the others ("holds"
    /// and "argues for" may both be true of one view), so an answer emptied
    /// by such a pick is no absence; with it, a record stating another value
    /// is a record the value is not, and one stating two is a conflict in the
    /// source, reported, never settled. The operator's frame act, 2026-12-06;
    /// `validate` refuses it on an attribute with no `values`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exclusive: bool,
    /// A reference only: where the reader's evidence for it may come from.
    /// `"quote"` is the statement's own words, the rule when this is absent
    /// (a reference its quote does not name is refused). Any other entry
    /// names a document field, a key of the extractor's metadata (`to`,
    /// `cc`), whose listed people the reference may rest on when the quote
    /// names none of its names: a message's "you" is its addressee. The field
    /// must list the reference's person, and when the fields list several
    /// people, the evidence the reader cites must name that one. Absent:
    /// `["quote"]`. `validate` refuses it on an attribute that is no reference.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rests_on: Vec<String>,
}

impl AttrDecl {
    /// The document fields a reference may rest on besides its quote
    /// ([`AttrDecl::rests_on`] without `"quote"`).
    pub fn rests_on_fields(&self) -> impl Iterator<Item = &str> {
        self.rests_on
            .iter()
            .map(String::as_str)
            .filter(|f| *f != "quote")
    }

    /// Whether the attribute is a listed text attribute declared `exclusive`.
    pub fn is_exclusive(&self) -> bool {
        self.exclusive && matches!(&self.family, AttrFamily::Text { values } if !values.is_empty())
    }
}

/// The four value families an attribute can take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AttrFamily {
    /// Free text, or a closed set when `values` is given (at most
    /// `MAX_ENUM_VALUES`).
    Text {
        #[serde(default)]
        values: Vec<String>,
    },
    /// A number, optionally in a `unit` (`"g"`, `"mg"`, `"K"`, `"USD"`).
    Quantity {
        #[serde(default)]
        unit: Option<String>,
    },
    /// A point in time, or a span when `range = true`.
    Time {
        #[serde(default)]
        range: bool,
    },
    /// A reference to an instance of the declared type named by `of`.
    Ref { of: String },
}

impl AttrFamily {
    /// The wire spelling of the family (`text`, `quantity`, `time`, `ref`).
    pub fn key(&self) -> &'static str {
        match self {
            AttrFamily::Text { .. } => "text",
            AttrFamily::Quantity { .. } => "quantity",
            AttrFamily::Time { .. } => "time",
            AttrFamily::Ref { .. } => "ref",
        }
    }
}

/// What a source does with a claim (Searle's forces). Required on every
/// claim type; the parser refuses a claim type without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Force {
    /// States that something is so (findings, attributions, readings).
    Assertive,
    /// Requires, forbids, permits or requests (rules, obligations).
    Directive,
    /// Makes something so by saying it (decisions, definitions).
    Declaration,
    /// Commits the speaker to something (promises, undertakings).
    Commissive,
}

impl Force {
    /// Every force, for error messages and gates.
    pub const ALL: [Force; 4] = [
        Force::Assertive,
        Force::Directive,
        Force::Declaration,
        Force::Commissive,
    ];
}

/// Deontic mode of a directive claim type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deontic {
    Require,
    Forbid,
    Permit,
    Request,
}

/// Which clock orders supersession. Derived as `document_date` when the
/// corpus carries document dates; declared only for narrative time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupersessionClock {
    /// The date of the document a claim appears in.
    #[default]
    DocumentDate,
    /// Order within the work (chapters, scenes).
    Narrative,
    /// No temporal ordering; nothing supersedes.
    None,
}

/// Which reader reads a declaration, when the author overrides the one the
/// declaration selects. `None` (the default) keeps the derived choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderOverride {
    /// Read each document against the declared claim kinds.
    Document,
    /// Read sections with the general extractor.
    General,
}

/// Whether a claim type speaks about the work or from inside it. Default
/// universal; declare `about_work` for criticism of a fiction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimScopeDecl {
    /// True inside the work (what Alyosha believes).
    InWork,
    /// Said about the work (what a critic argues).
    AboutWork,
}

/// `[enrichment.ontology.voices]` — who speaks, and who is not subject
/// matter. Enforced in the Phase-1 parser, not only asked of the model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VoicesDecl {
    /// Speaker roles that must never become entity atoms ("the narrator",
    /// "the poster"). The document reader reads a statement said by one as
    /// said in its document's own voice ("Mr. Speaker" on a floor turn).
    #[serde(default)]
    pub not_entities: Vec<String>,
    /// The author's own voice, when the corpus is theirs (`self = "me"`).
    #[serde(default, rename = "self")]
    pub self_voice: Option<String>,
    /// The kinds of speaker a claim may be attributed to ("paper",
    /// "clinician", "member"). Under the document reader, the declared entity
    /// types among them are what a voice is a record of: a statement read in
    /// its document's own voice (no `said_by`) is attributed to the document's
    /// author (`change.document.author`) as the one record of such a type its
    /// fields name, and with exactly one such type a query asks who says a
    /// statement through `<kind>.said_by`.
    #[serde(default)]
    pub attributed_to: Vec<String>,
}

impl VoicesDecl {
    /// Is `name` a speaker role the corpus declared as not-subject-matter?
    /// The one decider: the general extractor and the document reader both ask it.
    pub fn is_voice(&self, name: &str) -> bool {
        let name = fold_voice(name);
        self.not_entities
            .iter()
            .map(|v| fold_voice(v))
            .any(|v| !v.is_empty() && v == name)
    }
}

/// Fold a speaker role for comparison: lowercased, trimmed, leading `the`
/// dropped. `"The Cataloguer"`, `"the cataloguer"` and `"cataloguer"` are one
/// voice; an author should not have to spell all three.
fn fold_voice(s: &str) -> String {
    let lower = s.trim().to_lowercase();
    lower
        .strip_prefix("the ")
        .unwrap_or(lower.as_str())
        .trim()
        .to_string()
}

#[cfg(test)]
#[path = "voices_tests.rs"]
mod voices_tests;

/// `[enrichment.ontology.change]` — what holds when.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangeDecl {
    /// The clock supersession folds on. Omit to derive `document_date`.
    #[serde(default)]
    pub clock: Option<SupersessionClock>,
    /// Claim type → the clock it supersedes on: `"document_date"` or a
    /// time-family attribute of that type (`{ rule = "valid" }`). A later
    /// instance retires the earlier one for the same subject.
    #[serde(default)]
    pub supersedes: BTreeMap<String, String>,
    /// The metadata fields each document carries that place a claim in time
    /// and in its thread (`{ date = "published", thread = "series", id =
    /// "report_no" }` for a run of hoard reports). Every claim is stamped from the ONE
    /// document its evidence lands in. Omit when documents carry no metadata.
    #[serde(default)]
    pub document: Option<DocumentFieldsDecl>,
}

/// `change.document` — which of a document's own metadata fields to stamp
/// on every claim it carries. The names are the corpus's, whatever its
/// extractor wrote; nothing else is read. A field a document lacks, or a date
/// that is neither RFC 2822 nor ISO 8601, stamps nothing and is counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentFieldsDecl {
    /// The field holding the document's date, RFC 2822 or ISO 8601. Stamped
    /// as `document_date` in ISO 8601 — the clock supersession folds on.
    #[serde(default)]
    pub date: Option<String>,
    /// The field naming the thread the document belongs to. Stamped as
    /// `document_thread`.
    #[serde(default)]
    pub thread: Option<String>,
    /// The field holding the document's own identifier. Stamped as
    /// `document_id`.
    #[serde(default)]
    pub id: Option<String>,
    /// The field naming who wrote the document (`from`, `author`). Not
    /// stamped: the reader shows it among the document's declared facts
    /// (ONTOLOGY_METHOD §Reading, prefill).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// `[enrichment.ontology.tension]` — which claims can conflict, and what makes
/// two of them comparable. Replaces the Rust-side governance filter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TensionDecl {
    /// What the UI calls a tension in this domain (`"conflict"`). Becomes
    /// the tension term.
    #[serde(default)]
    pub label: Option<String>,
    /// The claim types tensions are sought between.
    #[serde(default)]
    pub between: Vec<String>,
    /// Fields two claims must share to be comparable: `"subject"`, `"clock"`,
    /// or a declared attribute name. Omit the key for the default (subject
    /// plus the type's clock); write `same = []` for NO criterion, which is
    /// how a corpus seeks tensions across subjects — two characters in
    /// conflict are two claims with different subjects, and the default rules
    /// out exactly those pairs.
    //
    // `Option` rather than `Vec` because the two answers differ: a bare `Vec`
    // read "declared empty" as "declared nothing" and silently substituted
    // the default (ARCH 6), which left a literary ontology unable to express
    // its central relation at all.
    #[serde(default)]
    pub same: Option<Vec<String>>,
    /// Pairs that look like conflicts and are not, in the author's words.
    /// Rendered into the Phase-6 classifier; never complete, so versioned
    /// with the recipe.
    #[serde(default)]
    pub not_conflicts: Vec<String>,
}

/// `[enrichment.ontology.derive]` — opt-in derivation passes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeriveDecl {
    /// Run the interpretive-configuration rollups (Phase 8). Default true.
    #[serde(default)]
    pub configurations: Option<bool>,
    /// Reconstruct arguments. Default false.
    #[serde(default)]
    pub arguments: Option<bool>,
}

// ── Convergence: the investigation path's view of the same concept ──────────

impl From<&EntityTypeDecl> for OntologyTypeDecl {
    /// An investigation `[[enrichment.entity_types]]` entry is a version-1
    /// entity type whose attribute keys are untyped text.
    fn from(e: &EntityTypeDecl) -> Self {
        OntologyTypeDecl {
            name: e.name.clone(),
            kind: TypeKind::Entity,
            description: e.description.clone(),
            attributes: text_attrs(&e.attributes),
            ..Default::default()
        }
    }
}

impl From<&RelationshipTypeDecl> for OntologyTypeDecl {
    /// An investigation `[[enrichment.relationship_types]]` entry is a
    /// version-1 relation type with unresolved endpoints. `directional` has no
    /// version-1 facet (a relation is directional; symmetric ones are declared
    /// twice or as an attribute), so it is dropped here.
    fn from(r: &RelationshipTypeDecl) -> Self {
        OntologyTypeDecl {
            name: r.name.clone(),
            kind: TypeKind::Relation,
            description: r.description.clone(),
            attributes: text_attrs(&r.attributes),
            ..Default::default()
        }
    }
}

fn text_attrs(keys: &[String]) -> Vec<AttrDecl> {
    keys.iter()
        .map(|k| AttrDecl {
            name: k.clone(),
            family: AttrFamily::Text { values: Vec::new() },
            description: String::new(),
            derived: None,
            by: None,
            exclusive: false,
            rests_on: Vec::new(),
        })
        .collect()
}
