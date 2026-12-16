# Open Inference Capabilities Protocol (OICP) — v0.8

**Version:** 0.8.0 (draft)
**Status:** An Addition: corpus-engine-core order `cec-p1-contract`, approved
2026-11-02 with its questions ruled (rulings 1, 2, 3 and 5), for zoracite order
o1-ownership row P. Extends v0.7 additively; v0.7 remains the fallback path.
**License:** CC0 (public domain dedication)

v0.7 (`docs/oicp-v0.7.md`) is a ratified text and is not edited: what the
contract gains for row P is written here, one section per row, each behind its
feature. Section numbers continue v0.7's. As before, **feature presence, not
the version string, gates behaviour**, and everything added is a
serde-defaulted member or a feature string.

## 2. The evidence extension, continued

### 2.1 Advertisement (additions)

| feature | meaning | requires |
|---|---|---|
| `evidence:identity` | `GET {identity_endpoint}` answers the identity report, held with `after` until its generation passes; every verify, align and consult reply carries `identity` (§2.21) | `evidence:text` |
| `evidence:scoped` | align, verify and consult take `documents`; they and knowledge search take `exclude`; a named text not read is named in `documents_unavailable` (§2.22) | `knowledge:scoped` |
| `evidence:served` | search, align, verify and consult take the privacy envelope as `oicp`; every reply names in `served` each model slot its calls went to; a `local_only` request whose route would leave the machine is refused before any model call (§2.23) | — |
| `ingest:served` | an install takes the privacy envelope, refused `local_only` as above; its progress names where its embedding and enrichment calls are served (§2.23) | `ingest:v1` |

### 2.21 Identity

```
EvidenceEndpoints { …, identity_endpoint?: String }     // present iff evidence:identity
GET {identity_endpoint}[?after=<generation>&boot=<boot>&wait_ms=<ms>]
IdentityReport  { boot: String, generation: u64, contracts: [String],
                  verifiers?: [{tier, verifier}], aligner: String, consulter?: String,
                  corpora: [CorpusTexts], corpora_unavailable?: [Unavailable] }
VerifyResponse | AlignResponse | ConsultResponse { …, identity?: {boot, generation} }
```

The types are in `crates/oicp-types/src/evidence.rs` (`IdentityReport`,
`TierVerifier`, `ReplyIdentity`, `IdentityQuery`).

- **What it states.** Before a client asks anything: each verify tier the
  host serves, in `verify_tiers` order, with the `verifier` its replies name;
  the `aligner`; the `consulter`, absent iff consult is not offered; each
  corpus the caller may read with the `texts_digest` its replies name, or why
  its texts could not be digested; and `contracts`, the contract texts the
  host serves, named as their documents are (`oicp-v0.8`), oldest first.
- **`boot` and `generation`.** `boot` is a nonce fixed when the host starts;
  `generation` is raised whenever any member above changes: an install that
  changes a corpus's texts, a model, a rung. Two reads at one `boot` and
  `generation` are byte-identical for the same caller. A restart is a new
  `boot`, whose generations count afresh.
- **The change, as a held read.** With `after`, the read is held until the
  generation passes it, the host's boot is not `boot`, or the wait ends:
  `wait_ms`, at most the host's own bound (30 s on the reference host). It
  then answers the report, unchanged when the wait ended. One mechanism, no
  stream: a client that missed a change learns it from the next reply.
- **`identity` on every reply.** A verify, align or consult reply names the
  report it was served under. Its `verifier`, `aligner` or `consulter`, and
  each `texts_digest` it names, are byte-equal to that report's. A reply no
  report holds (the host cannot list its corpora, or they changed again while
  the reply read them) is sent without `identity`, and a client keeps it for
  its session only.
- **Scope.** The report's corpora are cut to what the caller may read, as
  every evidence route's are; the generation is the host's, one for all
  callers.
- **The reference host** (`crates/ceek-serve/src/routes_oicp_identity.rs`)
  raises the generation when an install's run returns, whatever it returned,
  and when a reply or a read is served under what its record does not hold
  (other layers, or a corpus whose texts changed with no install to say so),
  so a reply never names a report that misdescribes it. Its models are fixed
  when it starts, so a model or rung changes only by a restart. Every member
  a reply names is computed by the one function the report is built with.
  Refusals, as `{"error": "<reason>"}`, are the evidence routes' own: no
  corpus engine (503, `hosted_ingest::NO_INGEST`), and the installed corpora
  unread (503, naming why).
- **`oicp_version` is not this report.** The manifest's `oicp_version`
  still reads `0.4.0`, which the DR's slot policies carry; `contracts` is
  what a client reads. Correcting it is the DR's change, its own row.

#### The law

| Law | Statement |
|---|---|
| PI1 | A reply's `identity` names a report whose `verifier` (at the reply's tier), `aligner`, `consulter` and each `texts_digest` the reply names are byte-equal to the reply's; with nothing changed, every reply names the generation the last read did, and two reads at one generation are byte-identical. |
| PI2 | An install that changes a corpus's texts raises the generation, and a read held past the generation before it answers with the new digest. |

### 2.22 Scope

```
AlignRequest | VerifyRequest | ConsultRequest { …, documents?: [String], exclude?: [Excluded] }
KnowledgeSearchRequest                       { …, exclude?: [Excluded] }   // documents: v0.6 §2.8
Excluded             { text_sha256: String, start: u64, end: u64 }        // half-open code points
AlignResponse | VerifyResponse | ConsultResponse | KnowledgeSearchResponse
                     { …, documents_unavailable?: [DocumentUnavailable] }
DocumentUnavailable  { text_sha256: String, reason: String }              // "text not held" | "text not stored"
```

The types are in `crates/oicp-types/src/evidence.rs` (`Excluded`,
`DocumentUnavailable`), with the members on the requests and replies of
`evidence.rs`, `verify.rs`, `consult.rs` and `knowledge.rs`.

- **`documents`** names, by text name, the texts every span of the reply
  must be cut from, as search's has since v0.6 §2.8; empty is any text. It
  narrows `corpora`, never replaces it: the texts are looked for in the
  corpora the request reads.
- **`exclude`** names ranges no span of the reply may overlap: a span of
  text `t` overlaps `{t, start, end}` when the two share a code point
  (touching is not overlapping, and an empty range overlaps nothing). A
  range of a text not read excludes nothing.
- **Never widened.** A named text that no corpus read holds is named in
  `documents_unavailable`, `text not held`, or `text not stored` when one
  holds its record and not its words; the reply is never answered from the
  rest of the corpus in its place. A scope whose texts are all unheld reads
  nothing: consult asks no reader.
- **Align reads each named text whole.** Under `documents` no lexical step
  ranks the candidates: every named text the corpora hold is aligned
  against, so a scoped miss means that text does not hold the words.
- **What is excluded is not read.** The reference host
  (`crates/ceek-serve/src/evidence_scope.rs`) pushes the scope into each
  retrieval: search's index filter, read deeper past the exclusions until
  `limit` hits are admitted; the sentence rows scanned (a row overlapping an
  excluded range is never scored); and, for align, judge/prove,
  judge/falsify and consult, each text shown with its excluded ranges
  blanked, every offset kept, every span still cut from the stored text.
  Each reply is checked against the scope before it is sent: a verify claim
  whose evidence or proof would name a span outside it is
  `could_not_judge`, never sent with it, and a search hit of an excluded
  text with no span to say where it stands is not returned.
- **Refusals**, as `{"error": "<reason>"}` with `400`, before any work: a
  name that is not 64 lowercase hex, `not a text name`; a range whose start
  is past its end, `range outside text`. Search keeps v0.6 §2.8's refusal,
  `400` with an empty reply.
- **Identity** (§2.21) stamps a scoped reply as any other: the report names
  the corpora and their digests, never the scope.

#### The law

| Law | Statement |
|---|---|
| PL5 | Under `documents` and `exclude`, no span of a search, align, verify or consult reply is cut from a text outside `documents` or overlaps an excluded range; each named text not read is named in `documents_unavailable`. |
| PS1 | An align scoped by `documents` finds a quotation in a named text however its lexical step would rank that text. |

### 2.23 Served

```
AlignRequest | VerifyRequest | ConsultRequest | KnowledgeSearchRequest | CorpusInstallRequest
                { …, oicp?: PrivacyEnvelope }
PrivacyEnvelope { privacy?: { sharding: "local_only" | "mesh_allowed" } }   // v0.3 §3.1
AlignResponse | VerifyResponse | ConsultResponse | KnowledgeSearchResponse
                { …, served?: [ServedSlot] }
CorpusIngestProgress { …, served?: [ServedSlot] }                          // uncounted
ServedSlot      { slot: String, model: String, locus: Locus, calls?: u64 }
Locus           = "own_weights" | "on_this_machine" | "another_machine" | "third_party" | "undeclared"
422 LocusRefusal { error: "not served on this machine" | "locus not declared",
                   slot: String, model: String, locus: Locus }
```

The types are in `crates/oicp-types/src/evidence.rs` (`PrivacyEnvelope`,
`Locus`, `ServedSlot`, `LocusRefusal`), with the members on the requests and
replies of `evidence.rs`, `verify.rs`, `consult.rs`, `knowledge.rs` and
`ingest.rs`.

- **The envelope** is v0.3 §3's, as `oicp`: its §3.1 `privacy` is read, and
  any other member of an inference envelope is ignored, so either shape is
  read. An envelope that does not say is `local_only`, §3.1's default. A
  request with no envelope is served as before: an additive change never
  alters what an existing client's call means, and a client that needs
  local-only says so.
- **`served` on every reply** names each slot the request's calls went to,
  in the order its route names them, with the model the slot names, its
  locus and how many calls were handed to it, answered or not. A route that
  made no model call says `served: []`; `served` absent is a host without
  the feature. An install's progress names the slots its calls go to,
  uncounted, for an install the host ran or is running; a corpus held from
  before the host's start names none (another run made its calls).
- **The locus is declared, and nothing undeclared is local** (ruling 3).
  Each model endpoint the host holds carries the locus its configuration
  declares; an address is never read for one, since a service on loopback
  may forward. A slot whose endpoint declares nothing is `undeclared`. A
  reply names the locus the endpoint that served the slot declares, never
  the host's configuration in its place.
- **`local_only` is refused before any model call** when a slot its route
  may call is not on this machine, `not served on this machine`, or is not
  declared, `locus not declared`: `422`, the first such slot named with its
  model and its locus, nothing read and nothing called. On this machine is
  the DR judge's rule (`dr_core::traits::ServingLocus::on_this_machine`):
  `own_weights` and `on_this_machine` are; `another_machine` and
  `third_party` are not. `mesh_allowed` is served wherever the
  configuration sends it, and `served` says where.
- **The reference host's slots**
  (`crates/ceek-serve/src/served.rs`): `embed` and `rerank`, the in-process
  service's (search, verify's and consult's sentence search, an install's
  sentences); `checker`, the judge layered on; `judge/prove` and
  `judge/falsify`, Z.ai's hosted endpoint, a third party whether its store
  replays or not; `consult/cheap`, `consult/reader` and `consult/second`
  (the cheap endpoint's locus when no second is configured); and an
  install's `embed` and `enrich`, the corpus engine's one provider. A
  route's slots are those its tier or path may call: verify's fast tier
  `embed`, the checker `embed` and `checker`, the judge `embed`,
  `judge/prove` and `judge/falsify`; consult `embed` and its three roles;
  search `embed` (and `rerank` under a reranking scorer), none when the
  caller sends its own vector to the passage search; align none.
- **Declaring a locus.** `CEEK_SERVE_MODEL_LOCUS` declares the model service
  at `SOVEREIGN_DAEMON_URL` (the checker, the in-process service and the
  corpus engine are all composed over it), and `CEEK_CONSULT_<ROLE>_LOCUS`
  each consult role's endpoint at its `_URL`: `on_this_machine`,
  `another_machine` or `third_party`. Unset is `undeclared`. A value that
  names no locus, or `on_this_machine` for an address off loopback, refuses
  the host's start. A model service is another process, so `own_weights`
  is not declared; a provider handed in whole (a test's embedder) states
  its own.
- **Identity** (§2.21) is unchanged: `served` is where this reply's calls
  ran, never a member of the report.

#### The law

| Law | Statement |
|---|---|
| PL7 | A `local_only` request is never served off this machine: a request whose route would call a slot whose declared locus is not on this machine, or is undeclared, is refused before any model call, naming the slot and its locus. |
| PV1 | Every search, align, verify and consult reply names in `served` each slot its calls went to, with its model, the locus its endpoint declares and the count of its calls; a reply that made none says `served: []`. |

### 2.25 Consult: what a client may rely on

Corpus-engine-core order `cec-rc1-cancel`, its decisions 2 and 3, approved
2026-11-03 (the operator: "Approve all"). Nothing on the wire changes; this
states what v0.7 §2.20's consult already does on the reference host. (§2.24
is held for zoracite's proposed source identity.)

- **Cancel on disconnect.** A consult whose last client has left, its
  connection closed before the reply, is dropped with the model calls it
  had not yet made. A client that stops waiting need send nothing else.
- **Joining.** An identical consult from the same principal, sent while
  one is running, joins it and is answered with the same reply, for one
  set of model calls. A consult re-asked after its reply resumes from what
  the host's answer store kept.
- **The cost of a reading.** A consideration's provenance names, at each
  stage, what each reading it rests on cost (§2.20, "what that stage's
  calls for it cost"), so two considerations that rest on one reading both
  name it. The stage totals in `stages` and the reply's `usage` count each
  reading once.

No feature string is added: the three hold wherever the reference host
advertises `evidence:consult`. A client that must rely on them at another
host needs one, a later addition.

## 6. Conformance (additions)

| Law | Test |
|---|---|
| I1, a reply or the evidence endpoints without identity is v0.7's bytes | `crates/oicp-types/tests/identity_laws.rs` `i1_a_reply_without_identity_encodes_exactly_as_v0_7` (the fixture was encoded at 3efcca0, before v0.8) |
| I2, `identity` is one added member and reads back | `i2_identity_is_one_added_member_and_reads_back`; the report, `i3_the_report_reads_back_as_it_was_encoded` |
| PI1 | `crates/ceek-serve/tests/main/oicp_identity_e2e.rs` `every_reply_names_a_report_that_states_what_it_names` (every tier, align and consult); `a_reply_that_read_texts_the_report_does_not_hold_names_a_raised_report` |
| PI2 | `an_install_that_changes_the_texts_answers_the_held_read_with_the_new_digest`; the bound, `a_held_read_ends_at_its_wait_unchanged_and_another_boot_is_answered_at_once` |
| S1, a request without `documents` or `exclude`, and a reply without `documents_unavailable`, is v0.8's bytes before §2.22 | `crates/oicp-types/tests/scope_laws.rs` `s1_an_unscoped_request_and_its_reply_encode_exactly_as_before` (the fixture was encoded at d8b5258, before §2.22) |
| S2, S3, the members are appended last and read back; overlap shares a code point | `s2_the_scope_is_members_appended_last_that_read_back`, `s3_an_exclusion_overlaps_what_shares_a_code_point_with_it` |
| PL5 | `crates/ceek-serve/tests/main/oicp_scope_e2e.rs` `no_span_of_a_scoped_reply_is_outside_its_texts_or_inside_an_excluded_range` (passage and sentence search, align, verify) and `a_named_text_no_corpus_holds_is_named_never_widened_to_the_corpus`; consult, `oicp_consult_e2e.rs` `a_scoped_consult_offers_nothing_outside_its_texts_or_inside_an_excluded_range` |
| PS1 | `an_align_scoped_to_a_text_reads_it_whole_past_the_lexical_k` |
| V1, a request without `oicp`, and a reply without `served`, is v0.8's bytes before §2.23 | `crates/oicp-types/tests/served_laws.rs` `v1_a_request_without_an_envelope_and_its_reply_encode_exactly_as_before` (the fixture was encoded at 60a5d79, before §2.23) |
| V2, V3, the members are appended last and read back; the envelope is v0.3's, `local_only` when unsaid | `v2_the_envelope_and_served_are_members_appended_last_that_read_back`, `v3_the_envelope_is_v0_3s_and_the_locus_and_refusal_are_their_stated_shapes` |
| PL7 | `crates/ceek-serve/tests/main/oicp_served_e2e.rs` `a_local_only_request_whose_route_leaves_the_machine_is_refused_before_any_model_call` (checker, judge/prove, consult and install, each fake recording no call); the rule, `crates/ceek-serve/src/served.rs` `local_only_admits_what_the_judge_rule_calls_local`; the declaration, `a_locus_is_declared_never_read_off_an_address` |
| PV1 | `a_local_only_request_served_on_this_machine_names_each_call_where_it_was_served` (each count the fake's own); `a_route_with_no_model_call_says_so_and_no_envelope_is_served_as_before` |
| §2.25, cancel on disconnect and joining | `crates/ceek-serve/tests/main/oicp_consult_flight_e2e.rs` `a_consult_whose_client_leaves_is_dropped_with_every_model_call_it_made`, `an_identical_consult_joins_the_running_one_and_outlives_a_client_that_leaves`, `a_re_ask_after_a_cancel_resumes_from_the_answer_store` |
| §2.25, the cost of a reading | `crates/ceek-serve/src/consult_facts_tests.rs` `a_reading_two_items_rest_on_is_asked_once_and_each_is_given_its_cost` |

## 7. Backward compatibility

`identity` and `identity_endpoint` are optional members, absent until a host
advertises `evidence:identity`, and serde ignores an unknown member on every
reply type: a v0.7 client reads a v0.8 reply as before. The reference host
advertises the feature wherever its evidence routes are, so its replies gain
the one member, last; no v0.7 member changes.

`documents`, `exclude` and `documents_unavailable` are members skipped when
empty, appended after every earlier member: a request that names no scope
encodes and is answered as before, and a v0.7 or §2.21 client reads a scoped
reply as before, the one member unknown to it ignored. A v0.6 search with
`documents` naming an unheld text gains `documents_unavailable`; nothing it
already read changes.

`oicp` and `served` are optional members, skipped when absent and appended
after every earlier member: a request with no envelope encodes and is served
as before, and a client that does not know §2.23 reads a reply with `served`
as before, the member unknown to it ignored. The reference host advertises
both features wherever its evidence and ingest routes are, so every reply of
those routes gains the one member, last.
