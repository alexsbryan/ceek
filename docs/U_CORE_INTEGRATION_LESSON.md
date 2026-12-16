# A lesson in brittleness: the U core's first second-user integration

**A design postmortem, 2026-10-21.** The U core at the corpus-engine-core
campaign; zoracite at `0d7fbed`; the assessment is
`U_CORE_ZORACITE.md`. The task was to amend the U design for zoracite and
"lock it in". It was hard, and the hardness is the finding.

**The verdict: the U core's language is sound; its platform surface was
shaped by its first client.** The protocol was the DR's read path, not the
platform's contract. The second user invalidated the *surface*, not the
invariants: the closed sets, the typed records, the corpus identity, the
read-only query and the no-link all held. What did not hold was the
protocol, the ownership, the vocabulary and the freeze.

The lesson is not "the design was bad". It is "a first-client surface is
not a platform surface, and the second user is where that shows."

## 1. The evidence: one integration, many decisions

zoracite's platform port (`DESIGN.md` §5.2) is four roles and eleven
operations:

- **Evidence**: `search`, `verify`, `align`, `dereference`, `web`;
- **Ingest**: `install`, `progress`, `capabilities`, `publish`;
- **Atlas**: `atoms`;
- **Witness**: `write`.

The U protocol v0 had seven methods: `capabilities`, `open`, `search`,
`chunks`, `records`, `query`, `status`. It was **read-only for the DR**,
one `CorpusRef` per call, no text-by-hash, no span, no per-document
status, no install/publish, no scoped search, no atom/edge query, no
corpus name, no library digest.

Making the U serve zoracite required: the **library scope** (install,
documents, publish), the **text/span** surface, the **scope**
(multi-corpus, citekeys, excluded ranges), **per-document progress**, the
**records/atoms** query, the **corpus name/alias** and the **library
digest**, the **capabilities** operations — and a **new shared service**
(the Evidence: `verify`, `align`, `write`), a **second protocol**
(`evidence-protocol`), a third system in the layout, and edits to:

`TWO_SYSTEMS.md`, `PROTOCOL.md`, `LAYOUT.md`, `GATES.md`,
`quality/laws.toml`, `spec/ONTOLOGY.md`, `PORT_MANIFEST.md`,
`PORT_INVENTORY.md`, `EUTROPIA_CAMPAIGN.md`, `TWO_SYSTEMS_PLAN.md`,
`PLAN_UNDERSTANDING.md`, `README.md`, `AGENTS.md`, the campaign queue,
and the shared assessment. That is **one integration, ~15 documents, one
new service, one new protocol, and a budget question**.

A platform amendment that touches one protocol, one service and one
client adapter is normal. An amendment that touches every design
document is a signal: the decision did not have one home.

## 2. The assumptions the second user invalidated

| The U design assumed | zoracite's reality | The change |
|---|---|---|
| One client, the DR | Two clients: the DR (report) and zoracite (a platform app) | The protocol is a platform contract, not a DR contract |
| Read-only | The library installs, publishes and owns a corpus | The read-only is a **capability grant**, not the service's identity; a library scope with the host's authority |
| One corpus per call | A `Scope` of corpora, citekeys and excluded ranges | Multi-corpus scope and one rank order |
| The chunk is the evidence unit | The span is: source bytes hash, text hash, extractor, range, locator, quote/prefix/suffix, metadata | `Span` and canonical text by hash become first-class |
| Corpus-level progress | Per-document status, unread sections, records, text hash | `DocumentStatus` |
| The admin CLI installs | A client installs a library and watches it | The library is a protocol scope |
| `CorpusRef` is the content identity | `CorpusRef` is a stable name; the identity is separate | `CorpusName` vs the identity; the alias |
| The corpus is the answer | Atoms, edges, persons, tensions are read | The typed records/query must carry the atlas shape |
| The DR gate is internal | `verify`/`align` are a platform service and a second user | The Evidence is a context; the DR is a client |
| The only shared code is `corpus-protocol` | The Evidence needs `evidence-protocol` | Two shared protocols, two roles |
| Two systems | U + DR + Evidence + the zoracite client | The charter is three contexts, not two |
| `core-v1` is near | The first independent second user has not run | The freeze waits for the second user |

The pattern: every assumption was true **of the DR** and false **of the
platform**. The design mistook a client's path for the platform's roles.

## 3. The vocabulary collisions

The words cost decisions, not mappings:

- **`CorpusRef`** — zoracite: a stable name; U: a content identity. The U
  needed a `CorpusName`/alias and a separate digest.
- **`Span`** — zoracite: the evidence unit; U: a `Chunk` (a retrieval
  unit). The U's chunk is not the span; the span had to be added.
- **`Library`** — zoracite: the items a project cites; U: a corpus built
  from a recipe. The install/publish is the bridge.
- **`Evidence`** — zoracite: a role; the DR: its internal claim gate; the
  `svrn`: the platform verifier/aligner. They are not one type; the
  Evidence service is the shared context, the DR gate a client.
- **`verify`** — the platform's calibrated verifier vs the DR's report
  claim gate. Same word, different instrument; the Evidence owns the
  former.
- **`write`** — zoracite: the witness/ask; the DR: the draft/synthesis.
  The Witness is the platform reading; the DR synthesis is the report.
- **`Scope`** — zoracite: several corpora, citekeys, excluded ranges; U:
  one `SearchRequest`. The platform scope is the U's new shape.
- **`LibraryDigest`** — zoracite: over source bytes and canonical texts;
  U: recipe/embed/ontology/prebuilt. The digest must be the content
  digest, not the recipe hash.
- **`VerifierIdentity`** — no U equivalent. It is the Evidence's; the U's
  `ModelStamp` is the pass/query model, not the verifier.

A shared language with one meaning per word is not documentation; it is
the contract. The collisions are where the design had not decided.

## 4. The third context was discovered, not designed

The U/DR charter had no home for `verify`/`align`/`write`. They lived in
the commonwealth-ai `svrn` platform (the `oicp` evidence routes, the
`quote-align` crate, the verify CLI) and in the DR's internal gate. The
zoracite integration forced the question: **who owns the platform's
claim/quote/witness service?** The answer is a third shared context — the
Evidence — with the DR as its first user and zoracite as its second. That
context should have been in the charter before the protocol was frozen;
it was found by the integration.

The general lesson: **the count of contexts is a design output, not a
given.** "Two systems" was a hypothesis; the platform's roles proved it
was three (plus the shared Source Fetch and Content Extraction).

## 5. The freeze was premature

The campaign planned `core-v1` after the two cores, the first adapters
and a golden demo. That is a **first-client** freeze. The first
independent second user arrived before it and changed the protocol. If
the freeze had landed first, the second user's changes would have been a
**breaking version** of a "done" core, or a workaround in the adapter.

The freeze gate should be: **an independent second user has exercised the
protocol, its conformance is in the gate, and its adapter changes the
protocol no more.** The first user is not evidence of generality; the
second user is.

## 6. The one-decider cost

The same decision — "what is the platform surface?" — lived in the
protocol, the charter, the layout, the gates, the laws, the port, the
campaign and the plan. The amendment was a **distributed edit**, and each
document had a slightly different vocabulary for the same boundary. A
single **platform contract** (the protocols and their types, one home)
with the narrative documents deriving from it would have made the
integration a diff: the contract changes, the docs render, the adapters
follow.

The one-decider rule is not only "one document per decision"; it is
"one **machine-checkable** contract per surface". The U's `PROTOCOL.md`
was prose; the zoracite `EXTENSIBILITY` was the real consumer record; the
two were not one home.

## 7. The lessons

1. **A platform protocol is role-shaped, not first-client-shaped.** Start
   from the platform's roles (Evidence, Ingest, Atlas, Witness), then
   serve the DR. The DR is one client.
2. **The core language is closed; the platform surface is open,
   versioned and second-user-tested.** The closed sets and typed records
   held. The surface must be expected to grow. Do not call the surface
   "forever".
3. **A client policy is not a service invariant.** "Read-only for the DR"
   was a grant; it became the protocol's identity. The library scope and
   the DR's read scope are capability grants.
4. **The second user is the freeze gate.** No `core-v1` before an
   independent client runs the protocol and its conformance is in the
   gate.
5. **The evidence is a context, not a DR internal.** `verify`, `align`
   and `write` are a shared platform service; the DR's gate is a client;
   zoracite is the second.
6. **The vocabulary is the contract.** `CorpusRef`, `Span`, `Evidence`,
   `Library`, `verify`, `write`, `Scope`, `LibraryDigest`,
   `VerifierIdentity`: one meaning per word, defined once.
7. **The contract has one home.** The protocols and types are the source;
   the charter, layout, gates, port and plan derive. The integration is a
   contract diff, not fifteen narrative edits.
8. **"Forever" belongs to the invariants, not the surface.** The corpus
   identity, the records, the read-only query, the no-link and the
   provenance held. The protocol, the ownership and the docs did not. Say
   which is which.

## 8. What the re-derivation would look like

If the design were re-derived today from the platform roles, it would
lock in:

- **Three contexts**: U (corpus/atlas), DR (report), Evidence
  (verify/align/write); plus the shared Source Fetch and Content
  Extraction; the zoracite client is external.
- **Two protocols**: `corpus-protocol` (the U: read, library, text/span,
  scope, documents, atoms, name/digest) and `evidence-protocol` (the
  Evidence: verify, align, write, capabilities). The corpus protocol is a
  platform contract; the DR's read-only is a grant.
- **The U's additions** from the assessment: the library scope, the
  text/span, the scope, the documents, the atoms/records, the name/digest
  and the capabilities.
- **The Evidence** from the `svrn` evidence/quote-align/ask and the DR's
  gate/quote-align, with the verifier identity, the library digest, the
  scope/span, the four verdicts and the witness; the DR and zoracite
  clients.
- **The zoracite adapter** as `zoracite-adapter-u` +
  `zoracite-adapter-evidence`; the fake/replay; the `EXTENSIBILITY` rows
  close only when both users are served.
- **The second-user gate** in the freeze: the zoracite conformance is a
  `GATES.md` row and a freeze checklist item.
- **The contract one home**: the two protocols are the source; the
  `TWO_SYSTEMS`, `LAYOUT`, `GATES`, `PORT` and `EUTROPIA` derive.
- **The budgets**: the U core plus the U's additions; the Evidence core;
  the zoracite adapter external; the campaign's done-when includes the
  Evidence and the zoracite conformance.

That is the design the amendments should produce. The patch list is not
the lesson; the re-derivation is.

## 9. The cost, and why it is not a failure

The integration was hard because the design was early. It is better to
learn this before `core-v1` than to freeze a first-client surface and
discover it in a second user's workaround. The U core's invariants held;
the surface changed; the design is now a platform design. The cost is the
amendment, paid once, before the freeze.

The next step is not "lock the patch list"; it is "approve the
re-derivation, then lock". The campaign's S1 is paused for the eutropia
fixes, which is the right time to settle the protocol, the Evidence and
the second-user gate. The `core-v1` freeze moves after the zoracite
conformance.
