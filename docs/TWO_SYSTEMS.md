# Two systems — Deep Research and Understanding

> **Boundary charter, 2026-10-21.** This file creates the two system
> boundaries. The deep design of the first is `NORTH_STAR.md` and
> `DESIGN.md`; the second is `CORPUS_ENGINE_MAP.md`,
> `ENRICHMENT_CORE.md` and `CORPUS_ENGINE_BOUNDARY.md`. The people and the
> 20 minutes are `ONBOARDING.md`; the ring is `INTEGRATION_SVRNGS.md` and
> is a second effort. Where this file and a detail doc disagree about a
> boundary, this file wins.

## 1. The two systems in one page

**Deep Research (DR)** answers a question and publishes a checked report.
It owns the question, the run, the evidence window, the claim gate, the
report and the research package. It does not build a corpus.

**Understanding (U)** builds, enriches, queries and shares corpora. It
owns the recipe, the corpus, the index, the ontology, the typed records,
the enrichment **pass contract**, the query and the prebuilt snapshot. The
pass implementations, the source packs and the authoring/bench are
supporting specialists/plugins, not the core. It does not know a research
question or a report verdict.

```text
                      [svrngs]  (external; a second effort)
                         │  kind=research / kind=corpus / report shelf
                         ▼
   [Deep Research] ── corpus-protocol ──▶ [Understanding]
        │  judge/draft                         │  embed / pass model
        ▼                                      ▼
   [Inference]                            [Inference]
   [Web / run sources]                    [Recipe sources]
```

The two systems are **siblings**. They share a published language and a
small wire, nothing else: no domain code, no store, no run directory, no
index. The svrngs ring, the model inference and the web/sources are
**external contexts**: the first is a second effort, the other two are
generic infrastructure with their own owners.

## 2. The shared stance

Both systems answer to the same stance, and each has its own north star
below:

- **No silent substitution.** Absence is reported, never defaulted. A
  missing source, model, corpus, record or judge is named.
- **One decider per question.** The recipe/corpus/ontology belong to U;
  the question/claim/verdict/report belong to DR; the door/group belongs
  to svrngs.
- **Structural over remembered.** Closed sets are enums; declared types
  are data; a citation is a type; an invariant is held by a type, a test
  or a gate, never by a habit.
- **The localhost test.** Each system runs on a member's computer, with
  no platform account, registry, marketplace or centre. A group can lend
  one; that is svrngs's business.
- **The flight recorder.** Every boundary writes a versioned artifact:
  the run directory in DR, the corpus/atlas/snapshot in U.

### 2.1 The forever core and the evolving periphery

The architecture is a small, complete **core** plus a periphery that
evolves. The core is the language and the kernel: the types, the
operations, the refusals and the ports. The periphery is every strategy,
domain, source, store, model, authoring tool and app. The core is
**done** when it can express any corpus, record, query, pass, source,
store and domain without a new core type or a core code path. The
periphery is never done, and that is fine.

**Forever invariants.** The invariants in §3.4, §4.4 and §5.4 are the
contract with the future. They do not change with a new pass, source,
store, domain, model, app or corpus. A change to an invariant is a new
version of the core, not a feature. The invariant tests are the core's
tests; the periphery runs them, the core holds them.

**The closed surface.** The core's public surface is a closed set:

- identity and facts: `CorpusId`, `ChunkId`, `RecordId`, `Source`,
  `Custody`, `Provenance`, `EmbedSpace`, `OntologyRef`, `RecipeRef`,
  `PrebuiltRef`/`CorpusRef`;
- reads: `Chunk`, `Record`, `Query`, `Answer`, `SearchHit`;
- lifecycle: corpus build/open/search/enrich/snapshot/install; run/
  evidence/claims/gate/report;
- refusals: unknown term, embed/ontology/version mismatch, missing
  provenance, ungrounded claim, pass outside its namespace, snapshot sha
  mismatch;
- ports: `IndexStore`, `RecordStore`, `Source`/`Acquirer`/`Extractor`,
  `EnrichmentPass`, `Reader`, `Inference`, `ObjectStore`,
  `SnapshotStore`; DR's `Acquirer`, `Model`, `RunStore`.

Adding a capability must not add to this list. If it does, the capability
is a core change, and the core change is a version.

**Done.** The core is done when:

1. the invariants are checked by the conformance suite;
2. the no-link/lean gate shows the core imports no peripheral type;
3. the size budget holds (U core 30,000 product; DR core 20,000);
4. the demo passes: build a corpus, search it, run a pass, query a
   record, snapshot/install the prebuilt, refuse a mismatch; run a
   question, gate a claim, emit a report, resolve the citations;
5. a new pass, source, store, domain, model, app or corpus adds **no
   core code** — the plugin test.

The core's roadmap ends at that gate. The periphery's roadmap does not.

**The freeze.** `core-v1` freezes the types, the operations, the refusals
and the ports. After the freeze, a core change is only an invariant fix
or a compatibility-versioned amendment; a peripheral addition is not a
core version. The periphery declares the core version it targets; the
core refuses an incompatible consumer; the protocol version is the
contract between the two systems.

**The test of done.** Add a pass: no core code. Add a source or format:
no core code. Add a store: no core code. Add a domain: data, no core
code. Add an analysis or app: no core code. Add a model: the inference
port, no core code. Add a corpus: a recipe/prebuilt, no core code. If any
of these needs the core, the core was not done — or the capability is
genuinely a new invariant, and that is a version.

**The risk.** A core that absorbs a specialist becomes a product again
(the ball of wax). The test is the same: the core can lose any peripheral
row without losing the corpus, the records, the query, the prebuilt, the
run or the report. The periphery is allowed to evolve; the core is
allowed to be finished.

## 3. Deep Research

### 3.1 Engineering north star

1. **A question becomes a publishable estate, not a chat turn.** The
   report is checked; the corpus it cites is U's; the next question on
   the same ground reuses it.
   *Test: a clean machine installs the published corpus and resolves
   every citation; a follow-up cites it and names the parent.*
2. **Every claim is gated, and absence is named.** Four verdicts:
   passed, failed, could-not-judge, never-ran. A failed claim is shown; a
   could-not-judge is an open question; a never-ran is not evaluated; a
   truncated run says so.
   *Test: an invented figure fails; a 404 source is named; a budget-cut
   run declares it on page one.*
3. **The judge is local; the writer is replaceable.** The gate is a
   calibrated local instrument; the draft may be local or a frontier
   model; the writer never judges its own output.
   *Test: the same draft gated by the same local judge gives the same
   verdicts; a frontier key cannot flip a failed claim.*
4. **Custody is structural; there is one egress boundary.** The run's
   consent is the only key; unknown provenance never leaves; the
   frontier sees only the granted window.
   *Test: a personal chunk is withheld without the grant; the report
   records the consent floor.*
5. **The run is a flight recorder; the report is checkable.** Every
   boundary is a versioned artifact; a run resumes; a report replays; a
   citation resolves to a chunk.
   *Test: kill and resume; copy the run dir and read it; every citation
   opens.*
6. **A localhost system, small enough to own.** One service, one small
   client, one page. No group, no model serving, no corpus index, no
   marketplace.
   *Test: a laptop with a model endpoint, a corpus service and a search
   runs it; no cloud dependency; the new code is bounded.*

### 3.2 Bounded context and ubiquitous language

**Context:** `DeepResearch` — a run that turns a question into a gated
report.

| Term | Meaning | Not |
|---|---|---|
| **Question** | the person's research question | a query string to a corpus |
| **Charter** | the frozen question, budget, consent and model roles at launch | re-read at each round |
| **Run** | one charter driven to a terminal state | a corpus ingest |
| **Round** | one evidence/acquisition/gap cycle | a corpus version |
| **Evidence window** | the chunk refs and fetched sources a round reads | the corpus itself |
| **Source** | a web page or a corpus chunk the run used | a recipe source |
| **Report claim** | a sentence the gate judges | an atom `Claim` in U |
| **Verdict** | passed / failed / could-not-judge / never-ran | a model's opinion |
| **Report** | the checked prose and claims | an atlas `Answer` |
| **Estate** | the user-facing word for a corpus + its report | a formal U type |
| **Research package** | the report + research manifest + `CorpusRef`s | a corpus recipe |
| **Parent** | the report this one was built on | the corpus recipe's parent |
| **Judge** | the local model that gates claims | the draft model |
| **Draft** | the model that writes | the judge |

Ambiguities are resolved here: *recipe* is U's corpus recipe; the DR's
file is a **research manifest**. *Claim* as an atom is U's; a **report
claim** is DR's. *Estate* is the DR's user-facing name; the formal
references are `CorpusRef` and `ReportRef`.

### 3.3 Domain model

**Aggregate root — `ResearchRun`.** The consistency boundary and the
unit of persistence; its repository is the run directory.

| Part | Kind | What it is |
|---|---|---|
| `RunId` | value object | the run's identity |
| `Charter` | value object | question, budget, consent, model roles, corpus refs; frozen |
| `RunState` | value object | the enumerated state machine |
| `Round`s | entities | the evidence/acquisition/gap cycle |
| `EvidenceWindow` | entity/value | chunk refs, sources, custody, derived flags |
| `GapList` | value object | the named missing evidence |
| `Draft` | entity | the round's writing |
| `VerdictSet` | value object | the claims and their four verdicts |
| `Report` | entity | the final claims, not-covered, parent, `CorpusRef`, model stamp, consent |
| `Manifest` | value object | sources, failures, budget, consent, what was not covered |
| `Checkpoint` | value object | the resumable state and the charter hash |

**Other aggregates and roots:**

- `ResearchPackage` — the published projection: `ReportRef`, the
  research manifest, the `CorpusRef`s and the parent. It is written only
  after the report is terminal.
- `EvidenceWindow` is a part of the run, not a second store.
- `Report` is an entity inside the run and the source of the package;
  it is never a U record.

**Value objects:** `Question`, `Budget`, `Consent`, `ModelRole`
(`Judge`/`Draft`), `CorpusRef`, `OntologyRef`, `LayerRef`, `ChunkRef`,
`SourceRef`, `Custody`, `Citation`, `Verdict`, `ModelStamp`, `ParentRef`.

**Domain services:**

- `Director` — decompose the question and plan.
- `GapAuditor` — the gate as compass; four verdicts and named gaps.
- `Acquirer` — the run's web/source acquisition (its own, not U's).
- `Synthesist` — write from the curated window.
- `ClaimGate` — the local judge, the containment/corroboration check.
- `Renderer` — the verdict-stamped report and manifest.
- `ResearchPort` — the **anti-corruption layer** to U and the sources:
  estate listing/search/fetch, web search/fetch, terminal poll, draft,
  embed. It speaks the protocol; it never opens U's index or recipe.
- `InferencePort` — the judge and draft; the OpenAI seam; the judge is
  local.

**Domain events** are the artifacts, not a bus: `RunStarted`,
`PlanWritten`, `EvidenceAcquired`, `GapAudited`, `ClaimGated`,
`ReportRendered`, `RunAborted`, `RunResumed`.

**Repository/factories:** `RunStore` (the run dir), `ReportStore` (the
package), `CharterFactory`, `RunFactory`, `PackageFactory`.

### 3.4 Invariants

| ID | Invariant | Held by |
|---|---|---|
| DR-1 | The charter is frozen at launch; no field is re-read | `Charter`, the checkpoint hash |
| DR-2 | Every state boundary writes a versioned artifact; the run dir is the only state | the run dir, the state tests |
| DR-3 | No claim without one of the four verdicts; a judge failure is could-not-judge; an empty window is never-ran | `ClaimGate`, the verdict tests |
| DR-4 | A passed claim has a citation that resolves to an evidence chunk and a containment/corroboration check | the gate, the citation tests |
| DR-5 | A failed claim is shown; a could-not-judge is an open question; a never-ran is not evaluated; a cut run says so | `Renderer`, the report tests |
| DR-6 | The judge is local; the writer is not the judge; a frontier draft cannot buy a pass | the trust-class tests |
| DR-7 | The run's consent is the only egress key; unknown provenance never leaves; the frontier sees only the granted window | the egress gate |
| DR-8 | The report names its `CorpusRef`, ontology version, model stamp, consent and parent; its citations are U's chunk ids | `Report`, `ResearchPackage` |
| DR-9 | The run never builds, indexes or enriches a corpus; the corpus is U's | the `ResearchPort` boundary; no index dependency |
| DR-10 | A run resumes from its checkpoint; a different config/host refuses | the checkpoint/charter hash |
| DR-11 | A report is published only with its research package and parent; a child names its parent | `ResearchPackage` |
| DR-12 | No silent substitution: a missing source, model, corpus or judge is named | the refusal paths |

### 3.5 Context map and the anti-corruption layer

- **DR → U: customer/supplier.** U is upstream; DR is downstream. The
  `ResearchPort` is the ACL; the `corpus-protocol` is the published
  language. DR reads the corpus/records; it never parses the recipe or
  opens the index.
- **DR → Inference: conformist/ACL.** The OpenAI-compatible seam; the
  judge and draft are `ModelRole`s; the local judge is an invariant.
- **DR → Web/Sources: its own.** The run's acquisition is DR's; the
  sources it fetches carry the shared `Custody`/`Source`.
- **DR → svrngs: external, a second effort.** The `kind=research` lend,
  the card, the report shelf; no code link.

### 3.6 Code and physical boundary

The `deep-research` repository: the `dr-core` (the loop, the domain), the
`dr-host` (the models, the corpus client, the run dir), the `dr-cli`
(`dr-serve`/`dr`, the page); the `corpus-protocol` client; the tests.

The system's code is about **20,000 product lines** (the loop 15,042; the
host/service ~2,600; the client/page ~1,500; the rest). It links the
protocol, not U's engine.

### 3.7 What is not this system

No corpus recipe, index, ontology, enrichment pass or prebuilt snapshot.
No group, membership, door, relay or report shelf. No model serving. No
web archive. No marketplace or ranking.

## 4. Understanding

### 4.1 Engineering north star

1. **A corpus is a recipe; the recipe is the one config.** A corpus is
   reproducible from its recipe/hash; a prebuilt is the same corpus.
   *Test: the same recipe and embed model give the same corpus id; a
   prebuilt installs; a different recipe or embedder refuses.*
2. **The index, records and ontology are derived; the chunk/quote is the
   evidence.** The corpus is the truth; the index/atlas are projections;
   a record cites its chunk.
   *Test: delete the index and the records; the recipe/evidence rebuilds;
   every record's citation resolves.*
3. **The ontology is data; the pass is the extension.** A new domain is
   a recipe `[enrichment.ontology]`; a new strategy is an
   `EnrichmentPass`; a new reader is a trait; a new atom kind is a spec
   revision; the core has no domain branch.
   *Test: a new declared domain adds no Rust; a new pass registers and
   runs; the core is unchanged.*
4. **The embed space is stamped; the prebuilt is verified.** The corpus's
   model/dimension; the snapshot refuses a different embedder; a
   renumbering rebuild refuses.
   *Test: a mismatched prebuilt refuses; the citations survive a restore.*
5. **Provenance and custody are structural.** Every record cites its
   chunk/quote, the model, the per-document value, derived/primary and
   custody; the enrichment never writes a research verdict.
   *Test: a record without a citation is invalid; the DR gate, not the
   pass, decides a report claim.*
6. **A localhost system, small enough to own; no platform.** One engine;
   a local/live recipe registry, not a marketplace; the corpus is local
   and portable; the prebuilt is the share.
   *Test: a laptop with a recipe and an embedder builds, searches and
   snapshots; a prebuilt installs; no cloud dependency.*
7. **A corpus is open files first, and lean.** Its documents, chunks and
   embeddings are Parquet any reader can use without this engine; the
   index is built from them, configured by the recipe, and deletable.
   Every build reports its footprint, and the gate holds the default to a
   cap that only goes down (operator, 2026-10-27; `docs/OPEN_LAYERS.md`).
   *Test: publish a corpus; read each layer with DuckDB and `datasets`, no
   engine installed; install it on a clean machine with no model call for
   its chunks; delete the index and rebuild it from the layers; the
   footprint and recall hold `quality/lean.toml`.*

### 4.2 Bounded context and ubiquitous language

**Context:** `Understanding` — the corpus engine core: the corpus, the
recipe, the index, the ontology, the typed records, the enrichment
**contract**, the query and the prebuilt. The pass implementations, the
source packs, the analysis, the authoring/CLI, the code vertical, the
update and the sharding are **supporting/specialists or outside**, not the
core.

| Term | Meaning | Not |
|---|---|---|
| **Corpus** | a recipe-built, named evidence set and its index/records | a report |
| **Recipe** | the one TOML pipeline: acquire/extract/chunk/embed/index, `[enrichment.ontology]`, `[prebuilt]` | a DR research manifest |
| **Source** | a corpus source (URL, HF dataset, file) | a DR report source |
| **Chunk** | one indexed passage with a stable id and a content hash | a report claim |
| **Index** | the vector/FTS retrieval structure over chunks | the corpus evidence |
| **Embed space** | the model/dimension the corpus was embedded with | a model alias |
| **Ontology** | the declared types, axes, navigation, voices, limits and derived fields | the DR's report schema |
| **Atom / Edge** | the closed vocabulary (Entity/Event/State/Relation/Claim/Question/Configuration; Involves/Transition/Causes/Grounds/Tensions/Contrasts/CrossCorpus) | a report claim |
| **Claim (atom)** | a proposition the corpus asserts | a DR report claim with a verdict |
| **Record** | a typed, resolved statement/particular/atom with provenance | a report |
| **Pass** | the `EnrichmentPass` contract/registry; a strategy (field model, atlas, investigation, code) is a supporting plugin | a report step |
| **Reader** | the window/document reader that emits typed statements | a web fetch |
| **Resolve** | identity, read fields, ref targets, derived values, evidence | the DR's claim gate |
| **Query / Answer** | the typed read over records | a report |
| **Prebuilt / Snapshot** | the published open layers with their manifest, file sha256s and embed space; the tar.zst index image is an optional shortcut | a research package |
| **Layer** | one of a corpus's open files: documents, chunks, embeddings | the index |
| **Footprint** | the bytes a corpus keeps for each byte of its text, by part | the source download |
| **Provenance** | the chunk/quote, model, per-document value, derived/primary, custody | a DR citation |
| **Custody** | public-web / peer / personal | the DR's consent (the DR holds the run's grant) |

Ambiguities: *Claim* is an atom kind; a **report claim** is DR's. *Atlas*
is U's records/read; *estate* is DR's word. *Recipe* is U's; the DR's
file is a research manifest. *Source* is qualified by the context.

### 4.3 Domain model

**Aggregate roots:**

- **`Corpus`** — the consistency boundary of a built corpus:
  `CorpusId`, `RecipeRef` (hash/schema), `EmbedSpace`, the `Index` (the
  chunks, their ids and search), `OntologyRef`, `Provenance`, `Custody`,
  the `PrebuiltRef`. The corpus is immutable except by a new
  recipe/version; the index is derived.
- **`Recipe`** — the one config: the pipeline, the `[enrichment.ontology]`
  block, the parameters, the `[prebuilt]`; the parse/validate/install.
- **`Enrichment`** (the Atlas) — the second index: the ontology, the
  atoms/edges/records, the pass **registry/checkpoint**, the resolve, the
  query. The pass implementations are supporting plugins. It reads the
  corpus; it never changes the chunks.
- **`Snapshot`** — the prebuilt: the open layers and their manifest; the
  optional index archive; the install and restore.
- **`Registry`** — the recipe catalog and the prebuilt entries; a local
  or live list, not a marketplace.

**Entities:** `Corpus`, `Recipe`, `Chunk`, `Atom`, `Edge`, `Record`,
`Pass`, `Reader`, `SnapshotEntry`, `RegistryEntry`.

**Value objects:** `CorpusId`, `ChunkId`, `RecipeRef`/hash,
`RecipeSchemaVersion`, `EmbedSpace`, `OntologyRef`/version, `AtomKind`,
`EdgeKind`, `RecordId`, `StableKey`, `ContentHash`, `SourceRef`,
`Provenance`, `Custody`, `EnrichmentDepth` (structural/extracted),
`DerivedFlag`, `PrebuiltRef`, `Query`, `Answer`, `ModelStamp`.

**Domain services:**

- `Ingestor` — acquire/extract/filter/chunk/embed/index, through the
  `Source`/`Extractor`/`Chunker`/`Filter`/`EmbedPort` ports; the source and
  content packs are supporting specialists.
- `Reader` — the window/document reader (one call; typed statements).
- `PassRegistry` — `EnrichmentPass` registration/run/checkpoint; the
  v1 field model, the v2 pipeline, the investigation and the code are
  supporting plugins registered with it.
- `Resolver` — identity/RESOLVE, read fields, ref targets, derived.
- `Querier` — the typed query; read-only; the brief/engine.
- `Snapshotter` — build/restore the prebuilt; the embed check.
- `EmbedPort` / `InferencePort` — the embed and the pass model; the
  corpus engine never owns the model runtime.
- `RecipeRegistry` — the one recipe catalogue and the prebuilt refs.

**Domain events** are artifacts: `CorpusInstalled`,
`IngestStarted/Completed`, `PassStarted/Completed`, `RecordsResolved`,
`SnapshotBuilt/Restored`.

**Repositories/factories:** `CorpusStore`, `IndexStore`, `AtlasStore`,
`SnapshotStore`, `RecipeRegistry`; `CorpusFactory`, `RecipeFactory`,
`PrebuiltFactory`.

**Subdomains:** the **corpus** (core), the **ontology/records** (core),
the **recipe/index/query/prebuilt** (core), the **pass host/source packs**
(supporting/specialists), the **authoring/bench/catalog** (supporting/
specialist), the **analysis/governance/brief** (supporting/apps), the
**code/update/sharding/sync/PII/asset** (generic/outside), the
**storage/inference** (generic).

### 4.4 Invariants

| ID | Invariant | Held by |
|---|---|---|
| U-1 | A corpus is built only from a recipe; the recipe hash is part of its identity | `Recipe`, `Corpus`, `RecipeRef` |
| U-2 | The corpus's embed space is stamped; a search/query uses it; a mismatch refuses | `EmbedSpace`, the prebuilt/snapshot check |
| U-3 | A chunk id is stable; its content hash/quote is the evidence; a renumbering rebuild is refused | `ChunkId`, the index tests |
| U-4 | A prebuilt is the same corpus; the manifest, sha and embed model are verified; a different embedder/recipe refuses | `Snapshot`, `PrebuiltRef` |
| U-5 | The index and records are derived; the chunk/quote is the truth; a record cites its chunk | `Record`, the citation tests |
| U-6 | The ontology is data; declared types are over closed kinds; an unknown version/field is refused | `OntologyV1`, the validation |
| U-7 | A pass is the one extension; it registers, runs, checkpoints; it never writes a research verdict | `EnrichmentPass`, the registry |
| U-8 | Every record carries its per-document value, derived/primary, provenance and custody | the Record/Provenance |
| U-9 | The typed query is read-only; an answer is stamped with the model it was bound to | `Querier`, `ModelStamp` |
| U-10 | The corpus's sources and custody are recorded; a publish only releases public-web/granted classes and named licences | `Source`, `Custody` |
| U-11 | The corpus is local and portable; a recipe/evidence rebuild is possible; no platform dependency | the recipe/index/snapshot |
| U-12 | No silent substitution: a missing recipe, source, chunk, record, pass or embedder is named | the refusal paths |
| U-13 | A corpus's documents, chunks and embeddings are open layers in a versioned layout; the index is built from them and holds nothing they lack; a reader refuses an unknown layout version | the layer writer and reader, the rebuild-from-layers test |
| U-14 | A chunk's text is its document's slice, title-headed; its code-point span and content hash agree with the documents layer | the golden slice test |
| U-15 | A vector is keyed by the hash of the exact text embedded, in a stamped embed space; a build embeds only texts the layer lacks | the embeddings layer, the replay embedder |
| U-16 | Every build records its text bytes and reports its footprint by part; the default build holds `quality/lean.toml`'s caps and recall floor; a cut lowers a cap, a raise is the operator's | the `lean` gate row |

### 4.5 Context map and the anti-corruption layer

- **U → DR: upstream/supplier.** U publishes the `corpus-protocol`:
  `CorpusMeta`, `SearchHit`, `Chunk`, `Record`, `CorpusRef`. It never
  knows the question or the report.
- **U → Inference: conformist/ACL.** The embed and pass models; the
  `EmbedPort`/`InferencePort`.
- **U → Sources: its own.** The recipe's acquisition; the custody/source
  stamps.
- **U → Authoring/Build/CLI: supporting.** The recipe author, the build,
  the CLI; the same domain, not the core.
- **U → svrngs: external, a second effort.** The `kind=corpus` lend; no
  code link.

### 4.6 Code and physical boundary

The `understanding` repository (the corpus language core): the
`understanding-vocab` (the ontology/vocabulary leaf), the
`understanding-atlas` (the typed query), the `corpus-engine` (the
pipeline/recipe/search/snapshot), the `corpus-serve` (the service). The
`corpus-index` (the **Index/Search Store**) and
`corpus-engine-atlas-reader` (the **Record/Read Store**) are generic
stores beside it, behind `IndexStore`/`RecordStore` ports; the
`understanding-host` (the passes), `sovereign-enrichment-build` (the
build), the source packs, the authoring and the analysis are supporting
specialists; the core links none of them, the host composes them.

The core is about **30,000–40,000 product lines** (budget 30; the
enrichment core 25,000–30,000 plus the corpus language 8,000–12,000); the
Index/Search Store (16k) and Record/Read Store (19k) are generic; the
pass host, source packs, authoring, analysis and the build/CLI take the
full Understanding to ~120,000–150,000; the code/update/sharding/sync/PII/
asset and the rest are beyond, in the broad corpus engine (~245,000). The
core links the protocol, not DR's run code.

### 4.7 What is not this system

No question, run, report claim, verdict or report. No group, membership,
door or relay. No model serving (the embed/pass are ports). No research
run's web acquisition. The core does not own the pass implementations, the
domain packs, the source-family packs, the analysis/governance/brief apps,
the code vertical, the update/delta/watch, the sharding, notes/alignment/
sync, PII, the object store, the authoring/bench/catalog, or the HF
transfer. Each is a supporting specialist or a generic service. No
marketplace or ranking.

### 4.8 What U delegates

U owns the **language and the substrate**; the specialists own the
**strategies and the domains**. The test: the core can lose any row below
without losing the corpus, the ontology, the records, the query or the
prebuilt. If U absorbs them, the ball of wax returns.

| Piece | Why not U's core | Better owner | U's contract |
|---|---|---|---|
| index/search store (`corpus-index`, 16k product) | a generic vector/FTS store, not the corpus language | **Index/Search Store** | `Chunk`/`IndexMeta`/`SearchHit`; `IndexStore` port |
| record/read store (`atlas-reader`, 19k product) | a generic record read model, not the language | **Record/Read Store** | `Record`/`Query`/`Answer`; `RecordStore`/`Read` port |
| pass implementations: field model, v2 pipeline, investigation, code, old atlas analysis | a strategy, not the language; each has its own prompts, models and tests | **Pass Packs** / `understanding-host` | `EnrichmentPass`, `Reader`, `Record`, `OntologyPolicies` |
| domain packs and prompts (philosophy, personal, conversational, business_email, institutional) | data by domain, not the engine | **Domain Packs** | the ontology block; a pass id |
| source and content packs: bulk/HF/HTTP/local acquirers, family extractors (Wikipedia, Gutenberg, OpenAlex, chat exports, described assets), and HTML/PDF/office/OCR extraction | source and format knowledge, not the corpus language; new sources/formats should not change the core | **Source Packs / Content Extraction** (shared with DR) | `Source`/`Acquirer`/`Extractor` ports; `Source`/`Custody`/`ContentHash` |
| recipe authoring, bench, harness, gallery and public catalog | making recipes is a studio; U only parses/validates/installs | **Corpus Authoring** | the recipe schema/validation/install and the local recipe store |
| analysis (tensions, configuration, gaps), governance, brief and asker | analysis and presentation over the records | **Analysis / Governance / Brief apps** | the typed `Query`/`Answer` and the records |
| NER, entity extraction, clustering, reconciliation | specialist models/algorithms | **specialist tools/passes** | the reader/pass ports; the per-document/provenance fields |
| code intelligence (SCIP graph) | a code vertical, not a text corpus | **Code Intelligence** | the generic corpus/record contract |
| update, delta, watchers | freshness, not the corpus identity | **Corpus Freshness** | the recipe/rebuild and a new corpus version |
| sharding and remote placement | distribution, not the index | **Corpus Distribution** | the prebuilt/snapshot and the `CorpusRef` |
| notes, alignment, canonical sync | another store and its transport | **Notes / Sync** | the corpus/record contract |
| PII scrubber | producer-side redaction | **Redaction** | the artifact field; never the corpus chunks |
| asset store | a content-addressed object store | **Object Store** | the asset reference/atom |
| brief/asker | a consumer's narrative | **DR / an agent app** | the typed `Answer`/records |
| governance atlas | a domain app | **the governance app** | the typed query/records |
| model inference, embed and pass model | a runtime, not a corpus | **Inference** | `EmbedPort`/`InferencePort`; the embed-space stamp |
| HuggingFace transfer/store | a store, not the corpus | **a Store** | the layer manifest, sha256s and embed check |
| DR's web acquisition | a source fetch, not the report | **Source Fetch / DR's `Acquirer` port** | the shared `Source`/`Custody`; the DR's run |

**U keeps:** the recipe schema/validation/install; the corpus/index/search;
the ontology/vocabulary; the typed records/reader/pass contract; the
resolve/derived; the typed query; the snapshot/prebuilt; the provenance/
custody; the local recipe store; the **`IndexStore`/`RecordStore` ports**; the
source/extractor/acquirer **ports**; and the simple chunkers/filters. The
core's `Enrichment` aggregate owns the **registry**, not the strategies;
the `Ingestor` owns the **ports**, not the source/content packs; the
`Querier` owns the typed **Answer**, not the brief.

The code effect: once the index/search store, the record/read store, the
pass host, the source/content packs and the authoring are out, the U core
is about **30,000–40,000 product** — the ontology/vocabulary, the
reader/resolve/derived, the recipe/ingest/chunk/filter/snapshot, the typed
query and the ports. **30,000 is the budget; 35,000 the honest midpoint.**
The 55–75k was the core with the current `corpus-index`/`atlas-reader` and
the full pipeline. The full Understanding is 120–150k; the broad corpus
engine is 245k.

## 5. The context map and the shared kernel

### 5.1 The relationships

| Upstream | Downstream | Pattern | Mechanism |
|---|---|---|---|
| Understanding | Deep Research | customer/supplier | `corpus-protocol`; the `ResearchPort` ACL |
| Inference | Deep Research | conformist | OpenAI-compatible; the judge/draft roles |
| Inference | Understanding | conformist | the embed/pass models |
| Sources | Deep Research | separate ways | its own run acquisition |
| Sources | Understanding | separate ways | its own recipe acquisition |
| Source Packs / Content Extraction | U and DR | supporting specialist | `Source`/`Acquirer`/`Extractor` ports; `Source`/`Custody`/`ContentHash` |
| Index/Search Store | Understanding | generic | `IndexStore`; `Chunk`/`IndexMeta`/`SearchHit` |
| Record/Read Store | Understanding | generic | `RecordStore`/`Read`; `Record`/`Query`/`Answer` |
| Authoring/Build | Understanding | supporting specialist | the recipe schema/validation/install; the local store |
| svrngs | both | external integration, second effort | the door/card; `kind=research`/`kind=corpus` |

### 5.2 The published language

`corpus-protocol` is the only shared code. It carries:

- identity: `CorpusId`, `ChunkId`, `RecordId`, `RecipeRef`/hash,
  `OntologyRef`/version, `PrebuiltRef`;
- facts: `CorpusMeta`, `EmbedSpace`, `Custody`, `Source`, `Provenance`,
  `EnrichmentDepth`, `DerivedFlag`;
- reads: `SearchHit`, `Chunk`, `Record`, `Query`, `Answer`;
- jobs: `Progress`, `Capabilities`, `CorpusRef`;
- the DR side: `ReportRef`/`ResearchPackageRef`.

It does **not** carry the recipe body, the ontology body, the run
charter, the report claims or the verdicts. The recipe is an opaque
`RecipeRef`; the report is DR's.

### 5.3 The anti-corruption layer

The DR's `ResearchPort` maps protocol `SearchHit`/`Chunk`/`Record` into
its `EvidenceWindow` and `Citation`; the `CorpusRef` into its report. The
U's `Querier` maps the protocol into its `Answer`; it never sees a
`Charter`, a `Claim` or a `Verdict`. A recipe change or an engine version
change crosses only through `Capabilities`/`RecipeRef`; a mismatched
embed/ontology is refused at the boundary.

### 5.4 Cross-context invariants

| ID | Invariant | Held by |
|---|---|---|
| X-1 | A report's citation resolves to a `ChunkId` in the `CorpusRef`/version it names | the package + the corpus meta |
| X-2 | The report names the corpus's recipe hash, embed space and ontology version; U's meta matches | `CorpusRef`, `CorpusMeta` |
| X-3 | The report never contains the corpus index/records; the corpus never contains report claims/verdicts | the package/corpus stores |
| X-4 | DR does not parse the recipe; U does not read the run dir | the protocol ACL |
| X-5 | `Custody`/`Source` are shared; the DR's consent and U's licenses; a publish only public-web/granted | the protocol + the DR gate |
| X-6 | The prebuilt/embed/renumber checks are the contract; a mismatch refuses | the snapshot + the corpus meta |
| X-7 | The only shared code is `corpus-protocol` (and the small IDs/custody); no other link | the lean/no-link gate |
| X-8 | svrngs is external; neither system holds group state | the integration boundary |
| X-9 | The stores are separate; no shared database or run dir | the repositories |
| X-10 | A corpus/records change is a new version; a report cites the version; no silent mutation | the version/`CorpusRef` |

### 5.5 The third contexts

- **svrngs** — the group, the door, the card, the report shelf; the
  `kind=research`/`kind=corpus` lends. A second effort; no code link.
- **Inference** — the judge/draft (DR) and the embed/pass model (U); the
  OpenAI-compatible seam; the local judge is DR's invariant.
- **Sources** — DR's run acquisition and U's recipe acquisition; both
  stamp `Custody`/`Source`; neither is the other.
- **The supporting/generic specialists** — `Index/Search Store`,
  `Record/Read Store`, `Corpus Authoring` (recipes/bench/catalog),
  `Source Packs`, `Content Extraction` (HTML/PDF/office/OCR; shared with
  DR), `Pass Packs`/`understanding-host`, `Analysis` (tensions/gaps/
  configuration), `Governance`, `Brief`/`asker`, `Code Intelligence`,
  `Corpus Freshness`, `Corpus Distribution`, `Notes/Sync`, `Redaction`,
  `Object Store`, `Store` (HF), `Source Fetch` (DR's web). Each has its
  own contract with U; none is U's core.

## 6. The tests and gates

**Deep Research:** the run-dir/replay, the four verdicts, the citation,
the containment/corroboration, the budget, the local judge, the consent,
the `CorpusRef`, the package/parent. The north star's six tests.

**Understanding:** the recipe/ontology, the type/layer, the corpus id,
the chunk id, the embed, the snapshot, the pass registry, the records/
provenance, the typed query, the census, the prebuilt/renumber. The north
star's six tests.

**The supporting/generic specialists:** the Index/Search Store (chunk id/
search/meta), the Record/Read Store (records/query/provenance), the
Source/Content packs (source/custody/hash), the Pass Packs (typed records/
provenance), the Authoring (recipe validation), the Code/Update/Sharding/
Sync/PII/Asset (their own contracts), the Inference and Store ports; each
runs the U core's conformance; the core links none.

**Cross-system:** one golden corpus built by U, one report by DR; every
citation resolves; the prebuilt installs on a clean store; an embed/
ontology/version mismatch refuses; the protocol conformance; the no-link
gate; a new pass changes no DR code; a new ontology adds no Rust.

**The plugin test:** a new pass, source, store, domain, model, analysis,
app or corpus adds no core code; the core's surface is unchanged; only
the adapter, pack or config is new. The core is done when this holds and
the invariants, the no-link, the budget and the demos hold.

## 7. Sizes, ownership, and the first build

| System | Core product | Full |
|---|---:|---:|
| Deep Research | ~20,000 | ~20,000 |
| Understanding (language + ports, after the store/pass/source/authoring delegation) | **~30,000–40,000 (budget 30,000)** | ~120,000–150,000 |
| The two new systems (DR + Understanding core) | **~50,000–60,000** | **~140,000–170,000** |
| The full corpus engine (the broader implementation, beyond Understanding) | — | ~245,000 |
| The full corpus engine + DR | — | ~265,000 |

The **friction** is the setup, not the code: the Understanding provider
20–30 minutes once (the core + a 0.6 GB embedder); the DR provider 20
minutes (the checker, the engine, the share); the asker under a minute;
the recipient 0 if using the sender's service, 20 if their own; the first
report without an engine 20, no 95% share. The full corpus authoring is
separate.

**The first build:**

1. **Understanding core:** the corpus core + the enrichment reset
   (`ENRICHMENT_CORE.md`); the protocol; the prebuilt; the tests/census.
2. **Deep Research:** the loop, the host/service, the `ResearchPort`
   client, the page; the report package.
3. **The cross-system conformance:** a corpus, a report, the citations,
   the prebuilt, the mismatches.
4. **svrngs:** the card/need/pantry/report shelf; the second effort.
5. **The freeze:** the `core-v1` gate — the invariants, the no-link,
   the size budget, the demos, the plugin test. The core is done; the
   periphery's roadmap begins.

## 8. Open questions

- **The DR's embed.** Is the window embed the corpus's (U) or the DR's
  local model? The boundary says the corpus's space is U's; the DR's
  `embed` uses it.
- **The `CorpusRef` fields.** Recipe hash, embed space, ontology version,
  prebuilt sha: which are required, which optional? The cross invariants
  need them.
- **The research package vs the corpus prebuilt.** Does the DR package
  reference the U prebuilt by repo+sha, or include it? The reference is
  the seam.
- **The `Claim` collision.** The atom `Claim` vs the report claim: the
  protocol should never carry a report verdict; the doc names both.
- **The svrngs card/need** for U (`kind=corpus`) and DR (`kind=research`);
  the card field; the pantry; the second effort.
- **The first 20 minutes** with a local Understanding: the 0.6 GB
  embedder, the core; the 20-minute table.
- **The reset's freeze.** The ontology-v1 baseline (`4b029d3d0`) and the
  `EnrichmentPass` port; the old passes; the retirement.
- **The pass/source/authoring boundary.** The pass host and source packs
  are supporting specialists; the core links none. The authoring/bench/
  catalog is a separate studio. The analysis/governance/brief are apps.
  Which of these are packages in the repository, and which are separate
  services? The core's port is the same either way.
- **The source/content extraction.** HTML/PDF/office/OCR and the family
  extractors are a specialist shared with DR's run fetch; the core keeps
  the `Source`/`Extractor` ports and the custody. Does the DR's `fetch`
  use the same service, or a package? The contract is the same.
- **The size.** The U core 30–40k after the index/record store, pass,
  source/content and authoring delegation (budget 30k; 35k the honest
  midpoint); the stores are 16k + 19k; the full U 120–150k; the two systems
  50–60k core / 140–170k full; the full corpus engine 245k; the full engine
  + DR 265k; the inventory pins.

## 9. Sources

- Deep Research: `NORTH_STAR.md`, `DESIGN.md`, `PLAN.md`,
  `docs/ONBOARDING.md`, `docs/INTEGRATION_SVRNGS.md`.
- Understanding: `docs/CORPUS_ENGINE_MAP.md`,
  `docs/ENRICHMENT_CORE.md`, `docs/CORPUS_ENGINE_BOUNDARY.md`.
- The program: `docs/TWO_SYSTEMS_PLAN.md`, `docs/GATES.md`,
  `docs/LAYOUT.md`, `docs/PROTOCOL.md`,
  `docs/PLAN_UNDERSTANDING.md`; the execution:
  `docs/EUTROPIA_CAMPAIGN.md`.
- The ontology-v1 commits through `4b029d3d0`; the
  `corpus-engine`/`understanding-*`/`corpus-index`/`atlas-reader` code;
  `svrn/docs/specs/ONTOLOGY_PRIMITIVES.md`,
  `ONTOLOGY_METHOD.md`, `RECORDS_FROM_DOCUMENTS.md`.
