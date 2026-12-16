// SPDX-License-Identifier: AGPL-3.0-or-later
//! A read claim's voice, attributed once RESOLVE has made its records.
//!
//! Step 3b resolves a claim's `attributed_to`, which under the document
//! reader is the window's `said_by` (`SAID_BY_ATTRIBUTE` keeps the words),
//! against the entities Phase 3a holds. A source-free type that declares an
//! `identity_criterion` has no entity until RESOLVE decides it, and RESOLVE
//! runs after 3b. So a voice naming one of its records found nothing, and 3b
//! recorded the attribution as dropped while the record it names was made a
//! step later. Failing input, named: spike8's run 1 over
//! incompatibilism-arguments (2026-11-01). All 14 of 14 `said_by` voices were
//! left unattributed while RESOLVE made `person` records named "van
//! Inwagen", "Holbach" and "Lewis" (alias "David Lewis"), six of those voices.
//!
//! This pass runs after RESOLVE and asks again of the entities as they now
//! stand, by 3b's strict first rule only: the voice's words, folded, are the
//! name or an alias of exactly one entity. 3b's token and salience fallbacks
//! are not used, because over a reader's records they snap a voice to
//! whatever shares a word with it. On that run, "the defense attorney" would
//! have gone to the position "defense attorney's conclusion" and "the
//! fatalist" to the objection "fatalist response". A voice that names no
//! entity, or names several, stays unattributed, and its failure stays
//! recorded.
//!
//! Before that corpus-wide rule, a voice is asked of its own document
//! ([`attribute_read_voices_in`]): the one atom that document's fields name
//! and give the voice's words as a name (`Participant::names`). A name
//! several identities are given is no corpus-wide alias (`resolution_sources`),
//! so only its own document can say whom it means: "Bob" in each of two
//! threads, a title held in turn ("THE CHIEF JUSTICE" in a 1957 report and in
//! a 1971 one, court-graph-all 2026-11-10).
//!
//! A statement the reader read with no `said_by` is in its document's own
//! voice: the reader names a speaker only when the words are someone else's.
//! Where the recipe declares the field naming who wrote each document
//! (`change.document.author`) and the types a voice may be
//! (`voices.attributed_to`), that statement is attributed to the one record
//! of a voice type its own document's fields name under the author's name
//! (`Participant::names`), never to a corpus-wide match. Failing input, named:
//! congress-trades-mini (2026-12-08), 147 of 160 floor-speech statements read
//! with no `said_by`, so nothing said which member said them, and "What has
//! Nancy Pelosi said about Medicaid?" could not be asked.

use std::collections::BTreeMap;

use tracing::{debug, info};

use super::atoms::{AtomId, Claim, Entity};
use super::edges::{Edge, EdgeId, EdgeProvenance, EdgeType};
use super::resolution::trajectories::next_edge_index;
use super::resolution::{fold, unresolved_attribution_reason};
use super::resolution_documents::{locate, SectionDocuments};
use super::resolution_rules::PIN_ATTRIBUTE;
use super::resolution_sources::Participants;
use crate::enrichment::pipeline::document_read::SAID_BY_ATTRIBUTE;
use crate::enrichment::pipeline::types::{PhaseFailure, PhaseFailureKind};

/// What the pass did, for the resolve step's output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VoicesReport {
    /// Read claims with a `said_by` and no attribution when the pass began.
    pub unattributed: usize,
    /// Of those, the ones now attributed to the one entity their voice names.
    pub attributed: usize,
    /// Of those, the ones whose voice is the name of more than one entity.
    pub ambiguous: usize,
    /// Read claims with no `said_by`, in a document whose declared author
    /// field holds a name.
    pub authored: usize,
    /// Of those, the ones attributed to the one record of a voice type the
    /// document's fields name under that name.
    pub authored_attributed: usize,
}

impl VoicesReport {
    /// One line for the resolve step's output.
    pub fn summary(&self) -> String {
        let mut line = format!(
            "voices after RESOLVE: {} of {} unattributed read claim(s) attributed by exact name; \
             {} name several entities, {} name none",
            self.attributed,
            self.unattributed,
            self.ambiguous,
            self.unattributed - self.attributed - self.ambiguous
        );
        if self.authored > 0 {
            line.push_str(&format!(
                "; {} of {} read in their document's own voice attributed to its author",
                self.authored_attributed, self.authored
            ));
        }
        line
    }
}

/// Attribute every read claim whose voice 3b could not resolve to the one
/// entity its words name now, with the `Involves` edge 3b gives an
/// attribution, and retract the failure 3b (or RESOLVE's retire) recorded for
/// it. Claims with an attribution, and claims the document reader did not
/// read, are left as they are.
pub fn attribute_read_voices(
    claims: &mut [Claim],
    entities: &[Entity],
    edges: &mut Vec<Edge>,
    failures: &mut Vec<PhaseFailure>,
) -> VoicesReport {
    attribute_read_voices_in(claims, entities, edges, failures, None, &Authors::default())
}

/// What makes a document's author a statement's voice: the field naming who
/// wrote each document (`change.document.author`) and the types a voice may
/// be (`voices.attributed_to`). Either missing, no statement takes its
/// document's author as its voice.
#[derive(Debug, Clone, Default)]
pub struct Authors<'p> {
    pub field: Option<&'p str>,
    pub voice_types: &'p [String],
}

/// [`attribute_read_voices`], asking each voice of its own document first
/// when the build loaded documents and their participants: the one atom the
/// claim's document names whose names there fold equal to the voice. Several
/// such atoms are ambiguous, as several entities are corpus-wide.
pub fn attribute_read_voices_in(
    claims: &mut [Claim],
    entities: &[Entity],
    edges: &mut Vec<Edge>,
    failures: &mut Vec<PhaseFailure>,
    scope: Option<(&SectionDocuments, &Participants)>,
    authors: &Authors<'_>,
) -> VoicesReport {
    let held: std::collections::HashSet<&str> = entities.iter().map(|e| e.id.as_str()).collect();
    // Folded name or alias -> the one entity it names; `None` when several do.
    let mut names: BTreeMap<String, Option<&AtomId>> = BTreeMap::new();
    for e in entities {
        for name in std::iter::once(&e.canonical_name).chain(&e.aliases) {
            names
                .entry(fold(name))
                .and_modify(|held| {
                    if *held != Some(&e.id) {
                        *held = None;
                    }
                })
                .or_insert(Some(&e.id));
        }
    }
    let mut report = VoicesReport::default();
    let mut next = next_edge_index(edges);
    let voice_type: BTreeMap<&str, bool> = entities
        .iter()
        .map(|e| {
            let t = e.entity_type.as_str_repr();
            (e.id.as_str(), authors.voice_types.iter().any(|v| v == t))
        })
        .collect();
    for claim in claims.iter_mut().filter(|c| c.attributed_to.is_none()) {
        let Some(voice) = claim
            .attributes
            .get(SAID_BY_ATTRIBUTE)
            .and_then(|v| v.as_str())
        else {
            if let Some(id) = author_voice(claim, scope, authors, &voice_type, &names, &mut report)
            {
                edges.push(involves(next, claim, &id));
                next += 1;
                claim.attributed_to = Some(id);
                report.authored_attributed += 1;
            }
            continue;
        };
        report.unattributed += 1;
        let want = fold(voice);
        let local: Vec<&AtomId> = scope
            .and_then(|(documents, participants)| {
                let doc = locate(claim, documents).ok()?;
                participants.get(doc.key.as_str())
            })
            .into_iter()
            .flatten()
            .filter(|p| held.contains(p.id.as_str()) && p.names.iter().any(|n| fold(n) == want))
            .map(|p| &p.id)
            .fold(Vec::new(), |mut v, id| {
                if !v.contains(&id) {
                    v.push(id);
                }
                v
            });
        let found = match local.as_slice() {
            [one] => Some(Some(*one)),
            [] => names.get(&want).copied(),
            _ => Some(None),
        };
        let id = match found {
            Some(Some(id)) => id.clone(),
            Some(None) => {
                debug!(claim = %claim.id.as_str(), %voice, "atlas/voices: the voice names several entities; it stays unattributed");
                report.ambiguous += 1;
                continue;
            }
            None => continue,
        };
        debug!(claim = %claim.id.as_str(), %voice, entity = %id.as_str(), "atlas/voices: a voice 3b could not resolve names an entity RESOLVE made");
        let from_3b = unresolved_attribution_reason(voice, &claim.content);
        let retired = format!("atom:{}", claim.id.as_str());
        if let Some(i) = failures.iter().position(|f| {
            f.kind == PhaseFailureKind::UnresolvedClaimAttribution
                && (f.reason == from_3b || f.subject == retired)
        }) {
            failures.remove(i);
        }
        edges.push(involves(next, claim, &id));
        next += 1;
        claim.attributed_to = Some(id);
        report.attributed += 1;
    }
    info!(
        authored = report.authored,
        authored_attributed = report.authored_attributed,
        unattributed = report.unattributed,
        attributed = report.attributed,
        ambiguous = report.ambiguous,
        "atlas/voices: read claims' voices attributed after RESOLVE"
    );
    report
}

/// The `Involves` edge 3b gives an attribution.
fn involves(index: usize, claim: &Claim, to: &AtomId) -> Edge {
    Edge {
        id: EdgeId::new(index),
        edge_type: EdgeType::Involves,
        source: claim.id.clone(),
        target: to.clone(),
        evidence: Vec::new(),
        trigger_event: None,
        sub_question: None,
        confidence: 1.0,
        provenance: EdgeProvenance::Derived,
    }
}

/// The record a read claim with no `said_by` is said by: its document's
/// author, as the one record of a voice type that document's fields name
/// under the author's name. `None`, and nothing counted, when the claim was
/// not read by the document reader, the recipe declares no author field or
/// voice type, or the claim's document is not one document; counted and
/// `None` when the author names no such record there, or several.
///
/// The author field may be a mail address list of one mailbox (`"Davis,
/// Pete" <pete.davis@x.com>`): its address and its display name each name the
/// author. When the document's own fields name no record under them (a
/// message embedded in another, whose header gives "From: Davis, Pete" and no
/// address, makes no participant), the one record of a voice type anywhere
/// carrying exactly that name is the author; several, or none, attribute
/// nothing. Why: 8 of 10 voiceless statements in the work-mail miniature
/// (2026-12-09) were in embedded messages whose sender is a header record
/// named the same.
fn author_voice(
    claim: &Claim,
    scope: Option<(&SectionDocuments, &Participants)>,
    authors: &Authors<'_>,
    voice_type: &BTreeMap<&str, bool>,
    names: &BTreeMap<String, Option<&AtomId>>,
    report: &mut VoicesReport,
) -> Option<AtomId> {
    let field = authors.field?;
    if authors.voice_types.is_empty() || !claim.attributes.contains_key(PIN_ATTRIBUTE) {
        return None;
    }
    let (documents, participants) = scope?;
    let doc = locate(claim, documents).ok()?;
    let author = doc
        .metadata()
        .get(field)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|a| !a.is_empty())?;
    report.authored += 1;
    let wants = author_names(author);
    let is_voice = |id: &AtomId| voice_type.get(id.as_str()) == Some(&true);
    let mut found: Vec<&AtomId> = Vec::new();
    for p in participants.get(doc.key.as_str()).into_iter().flatten() {
        if is_voice(&p.id)
            && p.names.iter().any(|n| wants.contains(&fold(n)))
            && !found.contains(&&p.id)
        {
            found.push(&p.id);
        }
    }
    if found.is_empty() {
        for w in &wants {
            if let Some(Some(id)) = names.get(w) {
                if is_voice(id) && !found.contains(id) {
                    found.push(id);
                }
            }
        }
    }
    match found.as_slice() {
        [one] => Some((*one).clone()),
        _ => {
            debug!(claim = %claim.id.as_str(), %author, records = found.len(), "atlas/voices: the document's author names no one record of a voice type");
            None
        }
    }
}

/// The folded names an author field gives its author: the field itself, and
/// when it is a mail address list of exactly one mailbox, that mailbox's
/// address and display name.
fn author_names(author: &str) -> Vec<String> {
    let mut out = vec![fold(author)];
    if let Ok(list) = mailparse::addrparse(author) {
        if let [mailparse::MailAddr::Single(one)] = list.as_slice() {
            for n in [Some(one.addr.as_str()), one.display_name.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                let f = fold(n);
                if !out.contains(&f) {
                    out.push(f);
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "resolution_voices_tests.rs"]
mod tests;
