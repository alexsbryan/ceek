# The U core and zoracite — the second user's check

**A design check, 2026-10-21.** zoracite at `0d7fbed`; the U core at the
corpus-engine-core campaign (`PROTOCOL.md`, `TWO_SYSTEMS.md`, `LAYOUT.md`,
`PORT_INVENTORY.md`). The question: does the U core work smoothly for
zoracite, which today reaches the platform only through commonwealth-ai's
`svrn`?

**The answer is conditional.** The U core is a **better substrate** than
`svrn` for zoracite's corpus and atlas half — its typed records and
read-only query are exactly what PL8–PL12 asked for. It is **not a
drop-in** for the whole platform port: zoracite's Evidence (`verify`,
`align`, `dereference`, `web`) and Witness (`write`) are not the U core's,
and the U protocol as written has no library/install, text, scoped-search
or per-document read. With the amendments below, zoracite is the U core's
second user and the split is clean.

> **After the assessment:** the amendments below were the first pass.
> The postmortem `U_CORE_INTEGRATION_LESSON.md` shows the update was hard
> and the design was first-client-shaped; the next step is the
> re-derivation, not a patch list. Read the lesson with this map.

## 1. zoracite's platform port

`DESIGN.md` §5.2, four roles:

| Role | Operations | zoracite needs |
|---|---|---|
| Evidence | `search`, `verify`, `align`, `dereference`, `web` | corpus search, the calibrated claim verifier, quote alignment, canonical text by hash, web snapshots |
| Ingest | `install`, `progress`, `capabilities`, `publish` | a library's sources installed as a corpus, per-document readiness, the operations list, a reference recipe published |
| Atlas | `atoms` | the stored atoms and edges (read only) |
| Witness | `write` | a platform reading through `ask`, verified before it is shown |

Every operation is async and falls into an `Absence`; the adapter is the
anti-corruption layer; the core is sans-IO. The port is the whole of
zoracite's platform knowledge (invariant 2), and the `EXTENSIBILITY.md`
ledger records every surface the platform lacked.

The operations zoracite asks for: `Operation` is a closed enum of eleven:
`Search`, `Verify`, `Align`, `Dereference`, `Web`, `Install`, `Progress`,
`Capabilities`, `Publish`, `Atoms`, `Write`.

## 2. The U core today

The protocol (`docs/PROTOCOL.md`) is read-only for the DR:

`capabilities`, `open`, `search`, `chunks`, `records`, `query`, `status`;
the types `CorpusRef` (corpus id, recipe hash, embed space, ontology
version, prebuilt sha), `CorpusMeta`, `SearchHit`, `Chunk`, `Record`,
`Query`, `Answer`, `Progress`, `Source`, `Custody`, `Provenance`,
`PrebuiltRef`, `Capabilities`. The admin (build, enrich, snapshot,
install) is U's CLI, not the protocol.

## 3. The mapping

| zoracite | The U today | The finding |
|---|---|---|
| Evidence `search` | `search` (`text`, `limit`, `filters?`), one `CorpusRef` | **Amend:** the zoracite `Scope` is several corpora, a set of citekeys and **excluded ranges**; the U search is one corpus with an untyped filter. Add the scope (or a multi-corpus adapter) and the sentence mode (`P3`, `P3`'s queue row). |
| Evidence `dereference` | `chunks` returns chunk text | **Amend:** add `text`/`document` by text hash, with the extractor; the U has the canonical text (`corpus-index` texts) but the protocol has no method, no text hash and no extractor. |
| Evidence `verify` | — | **Not U.** The DR's gate and the U's corpus are the ingredients; a calibrated `verify` (per unit, scope, tier; verdicts, verifier identity, library digest) is a shared **Evidence** service, not the U language. |
| Evidence `align` | — | **Not U.** The DR's `quote-align`/containment is the natural core; an **Evidence** service over the U's canonical text. |
| Evidence `web` | `u-source` (Source/Content Extraction), the `Source`/`Custody` types | **Move:** the `web` snapshot is the shared **Source Fetch** specialist, not the U protocol; the U's source packs are the extraction half. `P12`. |
| Ingest `install` | U admin CLI (`corpus build/install`) | **Amend:** add a **library scope** to the protocol, with the host's authority: install (the library recipe + sources), progress/documents, publish. The DR's read-only scope stays. |
| Ingest `progress` | `status` (`Progress`: state, processed, total) | **Amend:** add the per-document shape (`DocumentStatus`: source hash, state, unread sections, record, text hash). The U's `corpus-index` readiness/ledger is the source. `P6`, `P8`. |
| Ingest `capabilities` | `Capabilities` (protocol, corpora, embed, ontology, passes, limits, read_only) | **Amend:** the operation list, the library/evidence scopes; the combined adapter merges the U's and the Evidence's. |
| Ingest `publish` | `PrebuiltRef`, the HF snapshot, `u-cli` | **Amend:** a publish surface for the zoracite reference recipe, or the prebuilt/recipe store as the U's `Store`; the library recipe carries the CSL records and the tension pairs. `P14`. |
| Atlas `atoms` | `records`/`query` (typed records, read-only; `ModelStamp`; provenance) | **Yes.** This is the U's strength: a read-only typed query fixes the `svrn` atoms' recompute/write problem (PL8/P15). **Amend** the query shape to the zoracite atom/edge/person (`AtomId`, quote span, date; `EdgeKind` supersedes/argument/tension; `AtomFilter::person`), and the recipe's `TensionPairs` in the U recipe/ontology. |
| Witness `write` | — | **Not U.** The DR's `ask`/draft or a **Witness** service; the U's corpus is the journal. The DR's report is not a general `ask`; a named sibling. |

The **library digest** is the U's `CorpusRef`/`CorpusMeta`/`PrebuiltRef`
(recipe, embed, ontology, snapshot) plus a **content digest** over the
source bytes and canonical texts. The **verifier identity** is the
Evidence's. The zoracite `EvidenceReply` carries both, per corpus: the U
must expose the digest; the Evidence the verifier.

The **`CorpusRef`** is the sharpest naming gap: zoracite's is a **name**
derived from the library id (`zoracite-<library>`), the U's is the
content/recipe identity. The U needs a **name/alias** on the corpus (the
library's stable name), with the identity still the hash. The zoracite
adapter cannot invent the U's identity; the host's library is the name.

The **`Span`** is the second: zoracite's span is the **source bytes
hash**, the exact quote with prefix/suffix, the **text hash** and
**extractor**, the code-point range, the locator and the document
metadata. The U's `Chunk` has text, chunk hash, source, custody,
provenance and ordinal; the source bytes hash, text hash, extractor,
range, locator and the quote's prefix/suffix are not in the protocol.
The U's `Source`/`Provenance`/`Chunk` must expose a **span** shape; the
Evidence's `align` and zoracite's receipts read it.

The **`Scope`** is the third: the U search is one corpus; zoracite's
scope is the library, the project's own text and journals, narrowed by
citekeys, less excluded ranges. The U's search/query must take the
multi-corpus scope (or the adapter loops and merges, losing one rank
order). The excluded ranges are zoracite's `S3-3`/`PL5`; the U's
`SearchRequest.filters` is not enough.

## 4. The U core's tech design, as a second user

The **core domain** is right: corpus, recipe, ontology, typed records,
reader, pass contract, query, snapshot, provenance, custody; the ports
(`IndexStore`, `RecordStore`, `Source`/`Acquirer`/`Extractor`,
`EnrichmentPass`, `Reader`, `Inference`, `ObjectStore`, `SnapshotStore`);
the read-only query; the no-link. The **stores** (`u-index`, `u-read`)
and the **source/content packs** (`u-source`) are the parts zoracite
needs; the **pass host** and the **authoring** are not.

The U's **read-only** is a feature for zoracite's Atlas (the `svrn`
atoms recompute and write; the U's records are stored and read). The U's
**typed query** is a better fit for the zoracite reflect items than the
`svrn` tools. The U's **recipe/ontology** can carry the library's CSL
metadata, the source list and the tension pairs; the **prebuilt** can
carry the library corpus; the **source/custody** fit the snapshots.

The missing half is the **Evidence/Witness**. The DR's `dr-core` holds
the gate, the quote alignment/containment and the local judge; those are
the natural core of an **Evidence** service (verify/align) and a
**Witness** (`ask`), with the U's corpus/text/records as the evidence.
The U core must not absorb them: the `TWO_SYSTEMS` boundary says the U
is the corpus/records/query; the DR is the report; an Evidence/Witness
sibling is a third context, shared by the DR and zoracite. The
`TWO_SYSTEMS` §5.5's specialist list should name it; the `LAYOUT` should
have its crate(s); the `EXTENSIBILITY` ledger should map its rows.

## 5. The amendments before S1

1. **The library scope** — install, progress/documents, publish, with the
   host's authority; the DR's read-only scope unchanged.
2. **The text/span surface** — `text` by hash with the extractor; the
   `Span` shape (source bytes hash, text hash, extractor, range, locator,
   quote with prefix/suffix, metadata); the `Source`/`Chunk`/`Provenance`
   mapping.
3. **The scoped search** — multi-corpus, citekeys, excluded ranges, the
   sentence mode; one rank order.
4. **The per-document progress** — `DocumentStatus` (source, state,
   unread, record, text hash).
5. **The records/atoms query** — atom/edge/person shapes, the read-only
   query, the tension pairs in the recipe/ontology.
6. **The corpus name/alias and the library digest** — the name the
   library installs under; the digest over source bytes and canonical
   texts; the `Capabilities` operations.
7. **The Evidence/Witness sibling** — verify, align, witness (the DR's
   gate/quote-align/ask, or a new service); the verifier identity; the
   U's digest + the Evidence's identity in the zoracite `EvidenceReply`.
8. **The adapter split** — `zoracite-adapter-u` (the corpus/atlas) and
   `zoracite-adapter-evidence` (verify/align/witness); the fake/replay
   stays a second implementation of the zoracite port; the `svrn` adapter
   remains for the evidence until the new service lands.
9. **The source fetch/publish** — the web snapshot as the shared Source
   Fetch; the reference recipe as the U's prebuilt/recipe store; the
   `Snapshot`/`Source`/`Custody` types.
10. **The decorators** — the named client, the trace context, the
    local-only mark (`P9`, `P11`, `PL7`) on the U/Evidence calls; the
    adapters hold them.

## 6. The ledger and the second user

zoracite's `EXTENSIBILITY.md` is the record of the platform's surfaces
and their primitives P1–P15. The U core closes or moves:

- **U**: P1a (canonical text) with the text/span surface; P2 (dereference);
  P3 (search) with the scope; P6/P8 (documents/progress); P7 (metadata);
  P9/P11/PL7 (the adapter); P10 (atom date); P14 (publish); P15 (atoms,
  read-only); P12 (source fetch, with the shared source pack).
- **Evidence/Witness**: P4 (verify), P5 (align), P13 (periods); the
  Witness (write); the verifier identity.
- **Open**: the `svrn` atom write/recompute is fixed by the U's read-only
  query; the sentence-search queue is the U's ingest; the web/publish
  rows are the Source Fetch/U prebuilt; the missing operations are the
  Evidence/Witness.

The platform change rule (zoracite `AGENTS.md`, L11) says a missing
surface is a platform change **with a second user inside the platform**.
Here the second user is zoracite itself: the U protocol's library/text/
scope/atoms additions have the DR as the first user and zoracite as the
second. The `EXTENSIBILITY` rows should close only when both are served.

## 7. The answer

**Yes, for the corpus/atlas half; not yet as the whole platform port.**
The U core's design — the language, the stores, the source packs, the
typed records/query, the read-only protocol — is the right foundation,
and it fixes the atlas read problem the `svrn` platform has. To make
zoracite a smooth second user, the U protocol needs the **library
scope**, **text/span**, **scoped search**, **per-document progress**,
**records/atoms**, **publish**, **corpus name/digest** and the
**Evidence/Witness sibling**; the zoracite adapter becomes U + Evidence.
The amendments are best made **before the S1 port**, while the protocol
is still a scaffold; the campaign's S1 then serves both users from its
first version.
