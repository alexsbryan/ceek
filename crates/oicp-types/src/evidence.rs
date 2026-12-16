// SPDX-License-Identifier: AGPL-3.0-or-later
// ported from commonwealth-ai shared/crates/oicp-types/src/evidence.rs@4b029d3d0
//! Evidence extension (v0.5 §2): stored texts, the record of where each came
//! from, spans into them, and the alignment of a quotation against them.
//!
//! **Units.** Every range is a half-open `[start, end)` count of Unicode code
//! points into a stored text (or, for [`Difference::quote`], into the
//! request's quote). Every reply that carries a range also carries the exact
//! string it names, so a client in any language checks a range by comparing
//! strings, never by knowing how the host stores text.
//!
//! **Names.** A text is named by the sha256 of its UTF-8 bytes, 64 lowercase
//! hex characters. Ingest-side identities (chunk ids, row ids) never appear
//! here.

use serde::{Deserialize, Serialize};

// The `#[cfg(doc)] use crate::manifest::KnowledgeManifest;` above the lifted
// body is cut: the OICP manifest module is not in this crate's slice (the
// lift-evidence row lifts the evidence/verify types; the manifest plane stays
// with the line), and nothing in the kept doc text links the type.

/// The named refusals of the evidence routes (v0.5 §2.5). Each travels as
/// `{"error": "<reason>"}`, the ingest routes' body shape, and as
/// [`Unavailable::reason`]. A client matches these strings exactly and
/// treats any other reason as opaque.
pub mod reasons {
    /// No corpus the caller may read holds a text of that name.
    pub const TEXT_NOT_HELD: &str = "text not held";
    /// The corpus keeps no texts: built before texts were stored, or its
    /// recipe opted out.
    pub const TEXTS_NOT_STORED: &str = "texts not stored";
    /// This one document's text was not stored, though the corpus keeps
    /// texts.
    pub const TEXT_NOT_STORED: &str = "text not stored";
    /// `start`/`end` fall outside the text, or `start > end`.
    pub const RANGE_OUTSIDE_TEXT: &str = "range outside text";
    /// v0.8 §2.22: a request's `documents` or `exclude` names something
    /// that is not a text name (64 lowercase hex). Refused before any work,
    /// never read as "any text".
    pub const NOT_A_TEXT_NAME: &str = "not a text name";
    /// v0.8 §2.23: a `local_only` request whose route would call a model
    /// slot that does not serve on this machine. Refused before any model
    /// call, the slot, its model and its locus named ([`LocusRefusal`]).
    pub const NOT_SERVED_ON_THIS_MACHINE: &str = "not served on this machine";
    /// v0.8 §2.23: a `local_only` request whose route would call a model
    /// slot whose locus the host's configuration does not declare. Nothing
    /// undeclared is local; refused as [`NOT_SERVED_ON_THIS_MACHINE`] is.
    pub const LOCUS_NOT_DECLARED: &str = "locus not declared";
    /// A requested corpus the caller may not read, or that the host does not
    /// hold. One answer for both, so a reply never tells a caller which
    /// corpora exist beyond its reach: the corpus-level twin of
    /// [`TEXT_NOT_HELD`].
    pub const CORPUS_NOT_HELD: &str = "corpus not held";
    /// A hit's text is stored but its record could not be read or served:
    /// a damaged store, named on the hit (`KnowledgeResult::document_absent`),
    /// never an absent field.
    pub const DOCUMENT_UNREADABLE: &str = "document unreadable";

    /// Every reason a hit may give for carrying no `document` (§3).
    pub const HIT_ABSENCES: [&str; 3] = [TEXTS_NOT_STORED, TEXT_NOT_STORED, DOCUMENT_UNREADABLE];

    /// A passage's text is not an exact slice of its stored text, so no span
    /// is given for it (v0.6 §2.6, §2.8).
    pub const NOT_AN_EXACT_SLICE: &str = "not an exact slice";
    /// A passage names no stored text it was cut from, so no span is given
    /// (v0.6 §2.6, §2.8).
    pub const PASSAGE_NAMES_NO_TEXT: &str = "passage names no text";

    /// Every reason a passage may give for carrying no span (v0.6 §2.6,
    /// §2.8): the hit absences, and the two of a text that was read.
    pub const SPAN_ABSENCES: [&str; 5] = [
        TEXTS_NOT_STORED,
        TEXT_NOT_STORED,
        DOCUMENT_UNREADABLE,
        NOT_AN_EXACT_SLICE,
        PASSAGE_NAMES_NO_TEXT,
    ];
}

/// Context, in code points, a host puts on each side of a span or slice when
/// the request names none.
pub const DEFAULT_CONTEXT: u32 = 32;

/// `knowledge.evidence` in the manifest (v0.5 §2.1): where the evidence
/// routes are mounted. Paths are relative to the manifest's origin, like
/// `search_endpoint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceEndpoints {
    /// `GET {text_endpoint}/{text_sha256}`, returning a [`TextSlice`].
    /// Advertising it requires the `evidence:text` feature.
    pub text_endpoint: String,
    /// `POST {align_endpoint}`, taking an [`AlignRequest`]. Present iff the
    /// host advertises `evidence:align`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_endpoint: Option<String>,
    /// `POST {verify_endpoint}`, taking a [`crate::verify::VerifyRequest`].
    /// Present iff the host advertises `evidence:verify` (v0.6 §2.6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_endpoint: Option<String>,
    /// The tiers `verify_endpoint` serves. Empty iff it is absent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verify_tiers: Vec<crate::verify::VerifyTier>,
    /// `POST {verify_correction_endpoint}`, taking a
    /// [`crate::verify::VerifyCorrection`] (v0.6 §2.10). Present iff
    /// `evidence:verify_corrections`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify_correction_endpoint: Option<String>,
    /// `POST {consult_endpoint}`, taking a
    /// [`crate::consult::ConsultRequest`] (v0.7 §2.20). Present iff
    /// `evidence:consult`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consult_endpoint: Option<String>,
    /// `GET {identity_endpoint}`, answering an [`IdentityReport`] (v0.8
    /// §2.21). Present iff `evidence:identity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity_endpoint: Option<String>,
}

/// One stored text, and where it came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// sha256 of the text's UTF-8 bytes, 64 lowercase hex: the text's name.
    pub text_sha256: String,
    /// The extractor that produced the text, with its version
    /// (`<tag>@<version>` on the reference host). Opaque to clients.
    pub extractor: String,
    /// The source the extractor read.
    pub source: SourceRef,
    /// The document's metadata as the extractor or the recipe declared it,
    /// verbatim. `None` when neither declared any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    /// v0.6 §2.16 (`ingest:lookups`): `metadata` merged with what a
    /// resolver returned for an identifier it carries, each field's origin
    /// named; the same record progress lists beside the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<crate::record::MergedRecord>,
}

/// The source of a stored text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    /// The host's id for the source document: an attribute, never the
    /// text's name.
    pub id: String,
    /// sha256 of the bytes the extractor read. `null` on the wire exactly
    /// when the document is a record inside a file of many (a JSONL line, a
    /// CSV row, a dump entry), whose own bytes were never a file. Serialized
    /// even when `null`, so the absence is stated rather than omitted.
    pub sha256: Option<String>,
}

/// A range of a stored text, as found by a search or an alignment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// The corpus it was found in: a location, never the text's name. The
    /// same text may be held by several corpora.
    pub corpus_id: String,
    /// The text the range points into.
    pub document: Document,
    /// First code point of the range.
    pub start: u64,
    /// One past the last code point of the range.
    pub end: u64,
    /// The text's `[start, end)`, exactly.
    pub exact: String,
    /// Up to the requested context of code points before `start`.
    pub prefix: String,
    /// Up to the requested context of code points after `end`.
    pub suffix: String,
    /// v0.6 §2.13 (`knowledge:locator`): where the extraction that stored
    /// the text found `start` (a heading path, a transcript turn, a page, a
    /// row). Absent when it found none, never invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<crate::locator::SpanLocator>,
}

/// `GET {text_endpoint}/{text_sha256}` response: the whole text, or a range
/// of it with context.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSlice {
    /// The text this slice is cut from.
    pub document: Document,
    /// First code point of `text`; `0` when no range was asked.
    pub start: u64,
    /// One past the last code point of `text`; the text's length when no
    /// range was asked.
    pub end: u64,
    /// The text's `[start, end)`, exactly.
    pub text: String,
    /// Up to `context` code points before `start`.
    pub before: String,
    /// Up to `context` code points after `end`.
    pub after: String,
}

/// `POST {align_endpoint}` request: find where a quotation stands in the
/// stored texts, and how it differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlignRequest {
    /// The quotation, as the writer quoted it. An ellipsis (`...` or `…`)
    /// marks an elision; square brackets mark editorial text.
    pub quote: String,
    /// Corpora to align against. Empty means every corpus the caller may
    /// read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora: Vec<String>,
    /// Most alignments to return; [`AlignRequest::DEFAULT_LIMIT`] when
    /// absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
    /// Code points of `prefix`/`suffix` on each span; [`DEFAULT_CONTEXT`]
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u32>,
    /// v0.8 §2.22 (`evidence:scoped`): the text names every alignment must
    /// stand in, each read whole. Empty means any text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents: Vec<String>,
    /// v0.8 §2.22 (`evidence:scoped`): ranges no alignment may overlap.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<Excluded>,
    /// v0.8 §2.23 (`evidence:served`): the privacy envelope. Absent, the
    /// request is served as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oicp: Option<PrivacyEnvelope>,
}

impl AlignRequest {
    /// Alignments returned when `limit` is absent.
    pub const DEFAULT_LIMIT: u32 = 5;

    /// `limit`, or its default.
    pub fn effective_limit(&self) -> u32 {
        self.limit.unwrap_or(Self::DEFAULT_LIMIT)
    }

    /// `context`, or its default.
    pub fn effective_context(&self) -> u32 {
        self.context.unwrap_or(DEFAULT_CONTEXT)
    }
}

/// `POST {align_endpoint}` response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignResponse {
    /// Best first. Empty when nothing reached the host's coverage floor.
    pub alignments: Vec<Alignment>,
    /// The aligner's identity (`align/3 norm/0` on the reference host). It
    /// changes whenever the same input could align differently, so a client
    /// keys cached alignments on it.
    pub aligner: String,
    /// Each corpus that was aligned against, with the digest of its texts.
    pub corpora: Vec<CorpusTexts>,
    /// Each requested corpus that could not be aligned against, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora_unavailable: Vec<Unavailable>,
    /// v0.8 §2.21 (`evidence:identity`): the report this reply was served
    /// under. Absent, the reply encodes as before v0.8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<ReplyIdentity>,
    /// v0.8 §2.22 (`evidence:scoped`): each text `documents` named that no
    /// corpus read holds, and why. Absent, every named text was read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub documents_unavailable: Vec<DocumentUnavailable>,
    /// v0.8 §2.23 (`evidence:served`): each model slot the reply's calls
    /// went to; `[]` when it made none. Absent from a host without the
    /// feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub served: Option<Vec<ServedSlot>>,
}

/// v0.8 §2.23 (`evidence:served`, `ingest:served`): the privacy envelope an
/// evidence or ingest request carries as `oicp`, v0.3 §3's: its §3.1
/// `privacy` member is read, and any other member of an
/// [`InferenceRequirements`](crate::requirements::InferenceRequirements) is
/// ignored. An envelope without `privacy` is `local_only`, §3.1's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacyEnvelope {
    /// §3.1: whether inference may leave this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy: Option<crate::requirements::PrivacyRequirements>,
}

impl PrivacyEnvelope {
    /// An envelope asking `local_only`.
    pub fn local_only() -> Self {
        Self {
            privacy: Some(crate::requirements::PrivacyRequirements {
                sharding: crate::requirements::ShardingPrivacy::LocalOnly,
            }),
        }
    }

    /// What the envelope asks, `local_only` when it does not say (§3.1).
    pub fn sharding(&self) -> crate::requirements::ShardingPrivacy {
        self.privacy
            .as_ref()
            .map(|p| p.sharding)
            .unwrap_or_default()
    }
}

/// v0.8 §2.23: where a model slot's calls were served, as the endpoint that
/// served them declares it. Never read off an address: a loopback address
/// may forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Locus {
    /// The host's own process holds the weights.
    OwnWeights,
    /// Another process on this machine.
    OnThisMachine,
    /// Another machine.
    AnotherMachine,
    /// A party outside the estate: a hosted vendor.
    ThirdParty,
    /// The host's configuration does not say. Never local.
    Undeclared,
}

/// v0.8 §2.23: one model slot a request's calls went to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServedSlot {
    /// The slot, by the role it plays (`embed`, `checker`, `judge/prove`, …).
    pub slot: String,
    /// The model the slot names.
    pub model: String,
    /// Where it is served.
    pub locus: Locus,
    /// How many calls the request made to it; absent where the host does not
    /// count them (an install's progress).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<u64>,
}

/// v0.8 §2.23: the body of a `local_only` request refused before any model
/// call: `error` is [`reasons::NOT_SERVED_ON_THIS_MACHINE`] or
/// [`reasons::LOCUS_NOT_DECLARED`], and the slot the route would have called
/// is named with its model and its locus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocusRefusal {
    /// Why, by name: one of [`reasons`].
    pub error: String,
    /// The slot the route would have called.
    pub slot: String,
    /// The model that slot names.
    pub model: String,
    /// Where that slot is served, as its endpoint declares.
    pub locus: Locus,
}

/// v0.8 §2.22 (`evidence:scoped`): a range of a stored text no span of a
/// scoped reply may overlap, by the text's name and half-open code points.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Excluded {
    /// The text's name (64 lowercase hex).
    pub text_sha256: String,
    /// First code point of the range.
    pub start: u64,
    /// One past its last code point.
    pub end: u64,
}

impl Excluded {
    /// Whether `[start, end)` of text `text_sha256` shares a code point with
    /// this range. An empty range overlaps nothing.
    pub fn overlaps(&self, text_sha256: &str, start: u64, end: u64) -> bool {
        self.text_sha256 == text_sha256 && start.max(self.start) < end.min(self.end)
    }
}

/// v0.8 §2.22 (`evidence:scoped`): a text a scoped request named that it
/// could not read, and why: [`reasons::TEXT_NOT_HELD`] when no corpus read
/// holds it, [`reasons::TEXT_NOT_STORED`] when one holds its record but not
/// its words. Named, never widened to the corpus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentUnavailable {
    /// The text's name, as the request named it.
    pub text_sha256: String,
    /// Why, by name: one of [`reasons`].
    pub reason: String,
}

/// A corpus an alignment read, and the digest of what it read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusTexts {
    /// The corpus.
    pub corpus_id: String,
    /// sha256, 64 lowercase hex, over the corpus's sorted
    /// `"<text_sha256> <source_sha256 or -> <extractor>"` lines (v0.5
    /// §2.4). Opaque to clients: it changes exactly when a text, a source
    /// or an extractor changes, and never when chunking or embedding does.
    pub texts_digest: String,
}

/// A corpus that could not be read, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unavailable {
    /// The corpus.
    pub corpus_id: String,
    /// Why, by name: one of [`reasons`] where one applies.
    pub reason: String,
}

/// One place a quotation stands, and how it differs from the source there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alignment {
    /// The stretch of source text the quotation aligns with.
    pub span: Span,
    /// Every difference between the quotation and `span`, in quote order.
    /// Empty when the quotation is verbatim under the host's matching
    /// normalisation.
    pub differences: Vec<Difference>,
    /// Aligned quote tokens over quote tokens, in `[0, 1]`.
    pub coverage: f32,
}

/// One difference between a quotation and its source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    /// What kind of difference.
    pub kind: DifferenceKind,
    /// `[start, end)` in code points into the request's quote. Empty
    /// (`start == end`) for `omitted`, where it marks the point.
    pub quote: [u64; 2],
    /// `[start, end)` in code points into the text. Empty for `added`,
    /// where it marks the point.
    pub source: [u64; 2],
}

/// The closed set of differences an alignment reports (v0.5 §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DifferenceKind {
    /// The quote has other words where the source has these.
    Substituted,
    /// The quote has words the source does not.
    Added,
    /// The source has words the quote dropped, with no ellipsis to say so.
    Omitted,
    /// An ellipsis in the quote stands for this stretch of source.
    Elided,
    /// Square-bracketed editorial text in the quote stands for this stretch
    /// of source (possibly empty, as for `[sic]`).
    Bracketed,
}

impl DifferenceKind {
    /// Every kind, in declaration order.
    pub const ALL: [DifferenceKind; 5] = [
        DifferenceKind::Substituted,
        DifferenceKind::Added,
        DifferenceKind::Omitted,
        DifferenceKind::Elided,
        DifferenceKind::Bracketed,
    ];

    /// The wire spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            DifferenceKind::Substituted => "substituted",
            DifferenceKind::Added => "added",
            DifferenceKind::Omitted => "omitted",
            DifferenceKind::Elided => "elided",
            DifferenceKind::Bracketed => "bracketed",
        }
    }
}

/// Where the reference host mounts the identity report (v0.8 §2.21).
pub const IDENTITY_ENDPOINT: &str = "/oicp/v1/identity";

/// `GET {identity_endpoint}` (v0.8 §2.21, `evidence:identity`): what a
/// client is talking to, read at connect, before it asks anything. Every
/// member but `boot` and `generation` is what a verify, align or consult
/// reply names; `generation` is raised whenever any of them changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityReport {
    /// A nonce the host fixed when it started: a restart is a new `boot`,
    /// and its `generation` counts afresh.
    pub boot: String,
    /// Raised whenever anything below changes: an install that changes a
    /// corpus's texts, a model or a rung. Two reads at one `boot` and
    /// `generation` are byte-identical for the same caller.
    pub generation: u64,
    /// The contract texts the host serves, each named as its document is
    /// (`oicp-v0.7`), oldest first.
    pub contracts: Vec<String>,
    /// Each verify tier the host serves, in `verify_tiers` order, with the
    /// `verifier` its replies name. Empty iff verify is not offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verifiers: Vec<TierVerifier>,
    /// The `aligner` align's replies name.
    pub aligner: String,
    /// The `consulter` consult's replies name; absent iff consult is not
    /// offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consulter: Option<String>,
    /// Each corpus the caller may read whose texts the host could digest,
    /// by `corpus_id`, with the `texts_digest` its replies name.
    pub corpora: Vec<CorpusTexts>,
    /// Each corpus the caller may read whose texts could not be digested,
    /// and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub corpora_unavailable: Vec<Unavailable>,
}

impl IdentityReport {
    /// What a reply served under this report names.
    pub fn names(&self) -> ReplyIdentity {
        ReplyIdentity {
            boot: self.boot.clone(),
            generation: self.generation,
        }
    }

    /// The `verifier` a reply at `tier` names, if the tier is served.
    pub fn verifier(&self, tier: crate::verify::VerifyTier) -> Option<&str> {
        self.verifiers
            .iter()
            .find(|v| v.tier == tier)
            .map(|v| v.verifier.as_str())
    }

    /// The `texts_digest` a reply names for `corpus_id`, if it is reported.
    pub fn texts_digest(&self, corpus_id: &str) -> Option<&str> {
        self.corpora
            .iter()
            .find(|c| c.corpus_id == corpus_id)
            .map(|c| c.texts_digest.as_str())
    }
}

/// One verify tier and the `verifier` its replies name (v0.8 §2.21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierVerifier {
    /// The tier.
    pub tier: crate::verify::VerifyTier,
    /// Its replies' `verifier`.
    pub verifier: String,
}

/// `identity` on a verify, align or consult reply (v0.8 §2.21): the report
/// it was served under, by `boot` and `generation`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyIdentity {
    /// The report's `boot`.
    pub boot: String,
    /// The report's `generation`.
    pub generation: u64,
}

/// `GET {identity_endpoint}`'s query (v0.8 §2.21). With `after`, the read is
/// held until the host's generation passes it, its boot is not `boot`, or
/// the wait ends: `wait_ms`, at most the host's own bound. It then answers
/// the report, unchanged when the wait ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityQuery {
    /// The generation the client holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<u64>,
    /// The boot the client's generation belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<String>,
    /// How long the client will wait, in milliseconds; the host's bound
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
}

/// The bytes [`CorpusTexts::texts_digest`] is the sha256 of (v0.5 §2.4):
/// one line per stored text of the corpus,
/// `"<text_sha256> <source_sha256, or - for a record> <extractor>\n"`, the
/// distinct lines sorted bytewise and concatenated. Each item is
/// `(text_sha256, source sha256, extractor)`. The one derivation: a host
/// computing the digest and a client re-checking one both go through this,
/// and hash it with sha256 themselves.
pub fn texts_digest_preimage<'a>(
    texts: impl IntoIterator<Item = (&'a str, Option<&'a str>, &'a str)>,
) -> String {
    let mut lines: Vec<String> = texts
        .into_iter()
        .map(|(text, source, extractor)| format!("{text} {} {extractor}\n", source.unwrap_or("-")))
        .collect();
    lines.sort();
    lines.dedup();
    lines.concat()
}

/// Whether `s` is a well-formed text or source name: 64 lowercase hex.
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
#[path = "evidence_tests.rs"]
mod tests;
