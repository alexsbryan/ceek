# If the corpus engine is its own system — the boundary and the protocol

> **Exploration, 2026-10-21.** The corpus engine as a sibling system to
> `deep-research`: what it owns, what the deep-research system becomes, and
> the protocol between them. This is the preferred split if the corpus
> engine is lifted whole; the `corpus-index` fork in the current
> `docs/INHERITANCE.md` is then the bootstrap adapter, not the
> architecture.

## 1. The answer

**The corpus engine owns the corpus. The deep-research system owns the
report.** The estate is no longer something deep-research builds or
formats; it is a corpus the engine builds, installs and serves. The deep
research asks it for evidence, gates the claims it writes, and publishes
the report with a reference to the corpus recipe.

The seam is a **small protocol**, not shared engine code:

- the engine is a localhost service (or a library behind one) with a
  small, versioned HTTP surface;
- both systems share a **wire crate** (`corpus-protocol`) of ids, corpus
  metadata, search hits, chunks, atlas/ontology refs, custody and
  progress — not the engine's recipe parser, index, atlas or enrichment;
- the **recipe is opaque** to deep-research: a `RecipeRef` with a path,
  a hash and a schema version. The engine validates it. Deep-research
  never links the 3,918-line `recipe.rs` or the 169,935-line engine
  (127,640 product; with the atlas/enrichment/recipes/pipeline and shared
  leaves, 309,528 source / 244,998 product).

The corpus engine already has most of this. Its recipe has `[prebuilt]`
(`hf_repo`, `hf_filename`, `sha256`, `compatible_embedding_model`), an
engine-side snapshot restore and an embedding compatibility probe; its
`[enrichment]`/`[enrichment.ontology]` block carries the atlas and the
versioned ontology; its public API is `CorpusEngine`/`CorpusIndex` with
the `EmbedFn` injection point. The standalone system is a service and a
protocol around that, not a new corpus engine.

## 2. The corpus engine as a system

The system owns:

| Thing | What it is |
|---|---|
| the recipe | acquire → extract → filter → chunk → embed → index, plus `[prebuilt]`, `[enrichment]`, `[enrichment.ontology]`, `[parameters]`, `[catalog]`, `[update]`, `[retrieval]` |
| the index | LanceDB + Tantivy hybrid; the corpus directory; the snapshot/prebuilt archive |
| the corpus id and chunk ids | the identity the report's citations use |
| the embedding space | the corpus's model and dimension; `compatible_embedding_model`; the snapshot probe |
| the atlas | the typed atoms/edges computed from the corpus; structural or extraction-first |
| the ontology | the versioned declaration the atlas extracts to; `[enrichment.ontology]` |
| search and read | the hybrid search; a chunk by id; the atlas/ontology projection |
| the prebuilt install | the HuggingFace archive + sha + compatibility check; the engine's `ingest` |
| custody and source provenance | the source, the class, the hash, the licence, the retrieval time |
| the corpus bundle | the recipe + snapshot + meta + `SHA256SUMS`; the engine's install |

Its north star, if it were written here, would be: **a corpus is a recipe;
the recipe is reproducible; the index, atlas and ontology are derived; the
prebuilt install is verified; the embedding space is stamped; the corpus
is shareable; the engine is local and knows nothing about the research
question.**

The engine is already a library with two downstreams (Sovereign,
Commonwealth). A standalone system adds a service and the protocol; it
does not change the engine's public API or its recipe schema.

## 3. The ownership split

| Question | Owner |
|---|---|
| What is a corpus; how is it built; what is the recipe? | corpus engine |
| What is the corpus id, the chunk ids, the embed space, the index? | corpus engine |
| What is the atlas/ontology, and which version? | corpus engine |
| Search a corpus; read a chunk; export/install a corpus? | corpus engine |
| What is the question; what gaps; what evidence was acquired for this run? | deep-research |
| What claims were written; what verdict; what report; what parent report? | deep-research |
| What is the run's egress grant and its consent? | deep-research |
| What is published as the research package? | deep-research (report + research recipe + a corpus recipe reference) |
| What is the corpus's custody class and source licence? | corpus engine stamps; deep-research reports and refuses |
| The prebuilt HF archive and its compatibility check | corpus engine |
| The group's lend, card and tenant | svrngs (second effort) |

The one-decider rule is clean: the engine is the only builder of a corpus;
deep-research is the only writer of a report. The report's citations are
the engine's chunk ids; the corpus's embed space is the engine's; the
report's verdicts are deep-research's.

## 4. The protocol

The engine's service exposes, at minimum:

| Route | What it does |
|---|---|
| `GET /v1/capabilities` | engine version, recipe schema version, atlas/ontology versions, embed models, prebuilt support |
| `POST /v1/corpora` | install/build from a recipe or a prebuilt; 202 + progress |
| `GET /v1/corpora` / `GET /v1/corpora/{id}` | the shelf; the corpus metadata (chunks, embed space, ontology, atlas, custody, hash, prebuilt) |
| `POST /v1/corpora/{id}/search` | query (text or embedding), limit → hits with chunk ids, scores, sources, custody, atlas atoms |
| `GET /v1/corpora/{id}/chunks/{chunk_id}` | the chunk, provenance, custody, derived flags |
| `GET /v1/corpora/{id}/atlas` / `GET /v1/ontology/{id}` | the atoms/edges; the declared ontology and version |
| `GET /v1/corpora/{id}/export` | the prebuilt snapshot + recipe + meta + sums |
| `GET /v1/recipes` / `GET /v1/recipes/{id}` | the recipe shelf and a recipe's metadata |
| `POST /v1/corpora/{id}/abort` / `GET /v1/corpora/{id}/progress` | the install job |

The shared wire (`corpus-protocol`) carries: `CorpusId`, `ChunkId`,
`RecipeRef { path, sha256, schema_version }`, `PrebuiltRef`,
`CorpusMeta`, `SearchHit`, `Chunk`, `AtlasAtom`, `AtlasEdge`,
`OntologyId`, `EmbedSpace`, `Custody`, `Progress`, `Capabilities`,
`CorpusRef`. The recipe itself is a file; the wire does not mirror its
fields. The engine's `capabilities` + the recipe's schema version are the
compatibility check.

**Why a wire crate, not the engine library.** The engine's recipe schema
is 3,918 lines; the engine's `src` is 169,935 (127,640 product, 42,295
tests); with its atlas/enrichment/recipes/pipeline and shared leaves the
system is 309,528 source / 244,998 product / 64,530 tests. A
deep-research binary that links the engine owns the recipe parser, the
LanceDB/Tantivy stack, the enrichment models and the engine's release
cadence. The wire crate is a few hundred lines and a conformance
suite; the engine remains the one implementation. If both systems live in
one monorepo, the wire crate is a shared leaf; if they are separate
repos, it is pinned/vendored and conformance-tested. The recipe is
opaque, so the recipe schema can evolve with the engine without a
deep-research release.

**Versioning.** The engine's `capabilities` names the protocol version,
the recipe schema version, the atlas/ontology versions and the embed
models. A corpus's `CorpusMeta` records the recipe hash, the embed space,
the ontology id/version and the prebuilt sha. The research package records
the `CorpusRef` (engine version, recipe hash, corpus id, prebuilt sha) so
a report can be checked against the corpus it cites. The install refuses
a corpus built with a different embedder (`compatible_embedding_model`),
a recipe schema it cannot read, or a report whose `CorpusRef` does not
match.

## 5. The impact on deep-research

### The estate becomes a request

`ResearchPort.estate_listing`, `estate_search` and `estate_fetch` become
the engine client:

- `estate_listing` → `GET /v1/corpora/{id}` (or the shelf);
- `estate_search` → `POST /v1/corpora/{id}/search` with the query; the
  engine embeds with the corpus's model and returns the hits;
- `estate_fetch` → `GET /v1/corpora/{id}/chunks/{chunk_id}` for the
  `estate:<corpus>:<chunk>` locator;
- the run-close estate → `POST /v1/corpora` with the run's evidence as a
  recipe/source (the engine builds `dr-estate-<run>`), or the run's
  evidence handed to the engine's build; the engine returns the corpus id
  and chunk ids the report cites.

The loop's `ResearchPort` stays the seam; the `LiveResearchPort`'s
estate methods delegate. The `gym` mock becomes a protocol stub. The
`corpus-index` crate is the engine's read/write leaf; deep-research does
not fork it. The `corpus-engine`, `corpus-engine-atlas-reader`,
`understanding-vocab` and `corpus-engine-*` leaves are the engine's; they
are not carried.

### The embed moves to the engine

The corpus's embed space is the engine's: the recipe names
`embedding_model`/`compatible_embedding_model`; the engine's `EmbedFn` is
its own; the prebuilt probe verifies it. Deep-research's
`[models.embed]` is removed; the host config gains a `[corpus]` engine
address. The `R8`/`R9` window retrieval uses the engine's embed/search
(over the run's evidence corpus or a transient one) or the engine's
`embed` route; the one embedder is the corpus's. The `ResearchPort.embed`
is the engine's call. The F27/embed space is the engine's check.

### The atlas and ontology move to the engine

The engine's `[enrichment]`/`[enrichment.ontology]` is the one atlas and
ontology. The thin `enrich.rs` (tags/custody) is replaced by the engine's
metadata; the `R7` full atlas is the engine's. The `SearchHit` carries
the atlas atoms and a `derived` flag; the report's claim gate can treat
derived evidence as derived, and the report records the ontology
id/version. The deep-research system no longer forks the atlas or the
ontology.

### The publish becomes a research package

The corpus engine's `[prebuilt]` is the estate install: `hf_repo`,
`hf_filename`, `sha256`, `compatible_embedding_model`. The engine's
snapshot restore downloads the archive, verifies the sha and probes the
embedding model. That is the user's vision: **a recipe which installs the
estate from HuggingFace.**

The deep-research package is therefore:

```text
README.md            the research card: question, report summary, parent, licence
report.md            the checked report
report.json          claims, verdicts, citations, not_covered, budget, consent
manifest.json        sources, failures, what was not covered
research.toml        the report + the corpus reference (below)
corpus.toml          the corpus engine's recipe, opaque to deep-research
corpus/              the engine's prebuilt snapshot (optional if corpus.toml has [prebuilt])
SHA256SUMS
```

`research.toml`:

```toml
v = 1
id = "dr-research-<run>"
question = "…"
report = "report.md"
report_sha256 = "…"
parent = "hf:org/parent-research@<rev>"   # the report this one was built on

[corpus]
recipe = "corpus.toml"
sha256 = "…"
engine_version = "…"
corpus_id = "…"
prebuilt_sha256 = "…"     # the engine's [prebuilt] archive, if any

[custody]
classes = ["public-web"]
[license]
bundle = "CC-BY-4.0"
```

The `corpus.toml` is the engine's recipe — `[corpus]`, `[acquire]` or
`[prebuilt]`, `[chunk]`, `[index]`, `[enrichment]`/ontology. The engine
installs it; deep-research never parses it. `dr estate publish` writes
the report, the research recipe and the corpus recipe, and (if prebuilt)
the engine's snapshot; `dr estate install` calls the engine's install,
then installs the report. The report's citations are the engine's chunk
ids; the corpus `mode` is the engine's `[prebuilt]` vs acquire, not a
deep-research mode.

The **riff** has two lineages, both in the package: the research
`parent` (report) and the corpus recipe's `[prebuilt]`/source or an
engine `[corpus]` parent if the engine adds one. A child report cites the
parent report and the installed corpus; a new run builds a new evidence
corpus (the engine) and a new report. The group's shelf shows the chain.

**The 95% reuse is the corpus.** A related question on an installed
estate calls the engine's search/read; the run's estate survey comes
first; the acquisition only for the gaps; the new evidence is a delta
corpus; the report cites the parent corpus and the delta. The engine's
`[prebuilt]`/snapshot is the 95%; the new delta is the 5%. The ratio is
measured by the report's citations and the manifest, not promised by the
architecture. The chunk ids, the embed space and the ontology version are
what make the reuse seamless; a mismatch refuses.

### The host config

```toml
[corpus]
engine = "http://127.0.0.1:PORT"   # or a corpus lend
recipes = "/Users/ana/.local/share/deep-research/recipes"

[models.judge]   # local
[models.draft]   # local or frontier
[search]         # the run's web acquisition
[estates]        # the HF store
```

No `[models.embed]`; the engine's corpus/recipe names it. The
`dr-serve doctor` probes the engine's `/v1/capabilities` and the
judge/draft; a mismatch is `capabilities.error`.

### The svrngs integration

The corpus engine is another app/lend, ideally `kind=corpus`:
`POST/GET /v1/corpora`, search/read/atlas, the recipe/prebuilt. The
deep-research host's `[corpus] engine` points at the provider's lend
origin; the corpus provider sees the queries; the card says so. The
group's folder holds the research package (report + research recipe +
corpus recipe), not the corpus snapshot; the `dr estate install` fetches
the prebuilt from HF via the corpus engine. The `apps/research` shelf
lists the research reports/recipes; the corpus engine's service is
another lend (its own card/need). The two services and the model/search
lends compose. This remains the second effort.

**Who runs the corpus engine?** The 95% story needs an answer. Either one
technical member runs `corpus-serve` and lends it (`kind=corpus`), and
the research setup uses that lend; or the research setup starts a local
`corpus-serve` and its embedder (one binary + ~0.6 GB) as part of its
20 minutes; or there is no shared estate — the first report uses its own
sources and the 95% share waits. The first report does not need the
engine; the shared estate does. The local `corpus-index` bootstrap is the
run's own evidence, not a second decider for the shared corpus.

## 6. The code and the friction

The full domain map — where every module lives, the core, the periphery,
and the lift — is `docs/CORPUS_ENGINE_MAP.md`. The enrichment half, its
recent ontology-v1 layer, and the reset are `docs/ENRICHMENT_CORE.md`.

The corpus engine is not a small sibling. Its own crate is **169,935
lines of source (127,640 product, 42,295 tests)**. The full ingredients —
recipes, atlas, enrichment, pipeline and the shared leaves — are
**309,528 source / 244,998 product / 64,530 tests**:

| Piece | Source | Product | Tests |
|---|---:|---:|---:|
| `corpus-engine` | 169,935 | 127,640 | 42,295 |
| `sovereign-pipeline` | 42,894 | 37,526 | 5,368 |
| `corpus-engine-atlas-reader` | 20,731 | 18,660 | 2,071 |
| `corpus-index` | 18,942 | 16,129 | 2,813 |
| `sovereign-enrichment-build` | 15,556 | 13,219 | 2,337 |
| `corpus-engine-scip` | 13,381 | 9,626 | 3,755 |
| `understanding-atlas` | 10,257 | 7,748 | 2,509 |
| `understanding-vocab` | 8,284 | 7,263 | 1,021 |
| `sovereign-recipe-author` | 6,826 | 5,151 | 1,675 |
| others | 2,722 | 2,036 | 686 |
| **full** | **309,528** | **244,998** | **64,530** |

The **research slice** — the engine core, the recipe/prebuilt, the
extractors for text/HTML/PDF, the chunkers/filters, the corpus index and
search, the registry, without the full enrichment/atlas/pipeline, the
family-specific extractors, the update/watch loop, the sharding, the
code-intelligence leaves or the recipe authoring — is about **40,000–60,000
product lines**. The exact number is `PLAN.md` 1b's inventory. The full
corpus-authoring system is not what the research provider runs; the slice
is.

The standalone **service/protocol/config/CLI/client** adds about
**2,000–5,000 new lines** around the inherited engine. The engine is the
bulk. Deep-research is about **20,000 product lines**; the two standalones
with the slice are ~60,000–80,000 product, and with the full engine
~265,000. The “few commands and 20 minutes” is a surface over a large
system, and the corpus engine is the larger half.

The friction, by actor:

| Actor | What they install/configure | Time | Note |
|---|---|---|---|
| the group's corpus provider (Sam) | `corpus-serve` (the slice), a 0.6 GB embedder, the data root, the defaults, the `kind=corpus` lend | 20–30 min once | the full engine's recipe/ontology authoring is a separate, larger effort |
| the research provider (Ana) | `dr-serve`, the setup; a 2 GB checker; Sam's engine or a local `corpus-serve`; the search; the share | 20 min; under 7 with a local model+engine; under 5 with Sam's engine | no TOML, no HF token, no search key |
| the asker (Bo/Cy) | nothing; the group's page | under 1 min | no install |
| a recipient with their own service | `dr-serve`, the setup, an engine, the prebuilt install | 20 min; 0 if they use Ana's service | the 95% share |
| the first report without an engine | `dr-serve`, the checker, no engine | 20 min | the report is a document; the 95% waits |
| the group | one engine, one or more research services | the two setups | the code is the engine + the research system |

The engine's **full** 245k product is not the research provider's 20
minutes; it is a corpus-authoring platform. The research slice is the
service; the full engine is its own system. The protocol is the seam; the
slice is the first build.

## 7. What this changes in the current plan

The current `docs/INHERITANCE.md`, `DESIGN.md` §8 and `PLAN.md` 1b/1f
assume deep-research forks `corpus-index` and writes the `dr-estate`
corpus and its own evidence/index bundle. If the corpus engine is a
sibling, those become:

- `corpus-index` is **not** forked; it is the engine's read/write leaf.
  The deep-research `ResearchPort` estate methods are a protocol client;
  the `gym` is a protocol stub.
- the `dr estate` bundle is a **research package**: report + research
  recipe + the engine's corpus recipe (`[prebuilt]` or acquire). The
  deep-research `evidence/`/`index/`/`mode` are the engine's snapshot and
  `[prebuilt]`; deep-research does not define a parallel corpus format.
- the `[models.embed]` and the R7/atlas/ontology are the engine's; the
  host config gains `[corpus]`.
- the run-close `dr-estate` is an engine corpus build; the report cites
  the engine's chunk ids.
- the product budget shrinks: no engine/recipe/atlas/index fork; a
  protocol client, the `[corpus]` host config, and the research package
  (~400–800 lines of new code instead of the corpus layer).
- the current `PLAN.md` 1b inventory is where the decision is made; the
  `corpus-index` adapter is the bootstrap if the engine service is not
  ready, but the `ResearchPort` is written against the protocol.

## 8. Open questions

1. **Service or library.** The engine is a library today; the standalone
   system needs a service and the protocol. Does the service wrap the
   `CorpusEngine`/`CorpusIndex` directly, or does the engine get a
   first-class `corpus-serve`? The protocol is the same.
2. **Does the engine own the embed?** Recommended: yes, because the
   corpus's embed space, the prebuilt's `compatible_embedding_model` and
   the F27 check are already the engine's. Deep-research's
   `[models.embed]` then moves; the `R8`/`R9` window retrieval uses the
   engine.
3. **Does the engine own web acquisition?** The recipe's `[acquire]` is
   the engine's for a corpus; the deep-research run's search/fetch is the
   research loop's. The custody is stamped by the engine's ingest; the
   run's egress grant is deep-research's. The two source paths share a
   `Custody` type and a `public-web` rule.
4. **The atlas/ontology ownership.** The engine's `[enrichment.ontology]`
   is the one ontology. The report names the ontology id/version; the
   `derived` flag travels in the wire; the gate treats derived evidence
   as derived.
5. **The `parent` and the two lineages.** The research `parent` is the
   report; the corpus recipe's `[prebuilt]`/source is the corpus lineage.
   Does the engine need a corpus `parent`/`supersedes` field, or is the
   HF repo's revision enough?
6. **The group's corpus service.** Is the corpus engine a lending app
   (`kind=corpus`) with its own tenant, or is it always local to the
   research service? The former lets one member's corpus serve the
   group; the latter keeps the corpus with the research run.
7. **The engine's north star and trust.** The engine's enrichment uses
   models; its trust classes, custody and egress need their own
   statement. The deep-research gate can trust the engine's derived flags
   only if the engine's classes are honest.
8. **The protocol's conformance.** The wire crate needs golden fixtures:
   a corpus built by the engine, a search hit, a chunk read, an atlas
   atom, a prebuilt install, an embed mismatch, a version mismatch. The
   two systems' tests share them; a change to one that breaks the other
   fails loudly.
9. **The bootstrap.** If the engine service is not ready, does
   deep-research ship the `corpus-index` adapter (the current plan) and
   swap to the protocol later, or wait for the engine? The `ResearchPort`
   seam makes the swap small; the `corpus-index` adapter must not grow
   into a second corpus engine.
10. **Who runs the engine.** One technical member lends `corpus-serve`
    (the group's shared estate), or each research provider starts a local
    one (the 20 minutes), or the first report runs without and the 95%
    share waits. The setup must name the choice; the story must not hide
    it.

## 9. Sources

- commonwealth-ai: `ingest/crates/corpus-engine/README.md` (the public
  API, the `EmbedFn`, the sharding contract),
  `ingest/crates/corpus-engine/src/recipe.rs` (3,918 lines; `[prebuilt]`
  at `PrebuiltConfig`; `[enrichment]`/`[enrichment.ontology]`),
  `ingest/crates/corpus-engine/ATLAS.md` (the atoms/edges, the two
  ingestion strategies, the ontology), `ingest/crates/sovereign-recipes/SCHEMA.md`
  (the recipe schema, the prebuilt, the ontology v1),
  `ingest/crates/corpus-engine/src/snapshot_compat.rs` (the prebuilt
  embed probe), `src/registry.rs` (the prebuilt registry checks),
  `src/snapshot.rs`/`src/snapshot_restore.rs` (the archive),
  `ingest/crates/understanding-atlas/`,
  `ingest/crates/sovereign-enrichment-*`;
- the deep-research docs: `DESIGN.md` §3/§4/§7/§8, `PLAN.md` 1b/1f,
  `docs/INHERITANCE.md`, `docs/FAILURES.md`,
  `docs/INTEGRATION_SVRNGS.md`, `NORTH_STAR.md`.
