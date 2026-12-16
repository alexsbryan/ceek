# The corpus engine system — domains, code, and the lift

> **Exploration, 2026-10-21.** A map of the corpus engine as it exists at
> commonwealth-ai `4b029d3d0`: the domains, where the code lives, the real
> core, and what to lift for the research estate. Companion to
> `CORPUS_ENGINE_BOUNDARY.md` (the protocol) and `ONBOARDING.md` (the
> people's 20 minutes).

## 1. The system in one diagram

```text
sources ──► acquirers ──► extractors ──► filters ──► chunkers ──► embed(Fn) ──► corpus-index ──► search/read
              ▲                                                                    │
              │ recipe / registry / catalog                                        │
              │                                                                    ▼
              └── snapshot / prebuilt (HF) ───────────────────────────────► the same index
                                                                                   │
atlas / ontology ──► enrichment ──► meta-atlas ──► atlas-reader ──► atoms/edges ──┘ (a second index)
host: sovereign-pipeline CLI / daemon corpus routes / a new corpus-serve ──► the engine
tooling: recipe-author / authoring-harness / testing / harness
periphery: update/delta, sharding, scip (code), notes/alignment, asset store, PII
```

Two things are one: **the index** (the state) and **the recipe** (the
config). The pipeline is the horizontal flow; the atlas/ontology is a
vertical second index; the host and tooling are around them.

## 2. The domains

| Domain | Code (source / product / tests) | Owns | Lift? |
|---|---|---|---|
| **Corpus read model** | `shared/crates/corpus-index` (18,942 / 16,129 / 2,813) | the chunk row, index metadata, hybrid vector+FTS search, evidence/provenance, the corpus directory | **generic store**; behind `IndexStore`; not the language |
| **Pipeline orchestration** | `corpus-engine/src/engine` (11,463 source) | `CorpusEngine`/`CorpusIndex`, ingest, open/search, reindex/status/cancel, the pass, the prebuilt path | **core** |
| **Recipe and catalog** | `corpus-engine/src/recipe.rs` (3,918), `recipe_parsing` (518), `recipe_install` (571), `recipe_documents` (433), `recipe_source` (66), `recipe_ontology` (1,748), `registry.rs` (970); `sovereign-recipes` (181; the rest is TOML data) | the declarative pipeline, the ontology block, the registry and overrides | **core** |
| **Acquisition** | `corpus-engine/src/acquirers` (2,305) | bulk download, HTTP API, HuggingFace, inline, local file | **supporting specialist** (Source Packs); the core keeps the port |
| **Extraction** | `corpus-engine/src/extractors` (17,286) | text/HTML/JSON/CSV/Parquet/XML/DOCX/XLSX/email/PDF, Wikipedia/Gutenberg/chat exports, described assets | **supporting specialist** (Content Extraction, shared with DR); the core keeps the port |
| **Chunking** | `corpus-engine/src/chunkers` (2,647) | fixed, paragraph, passthrough, sectioned, sentence, semantic, threaded, portal | **core** (the simple chunkers); semantic/threaded/portal are strategies |
| **Filtering** | `corpus-engine/src/filters` (1,720) | boilerplate, knowledge density, pageview rank, title list, assets | **core** (the simple filters); ranking is a strategy |
| **Prebuilt and snapshot** | `corpus-engine/src/snapshot.rs` (1,559), `snapshot_compat` (745), `snapshot_restore` (312) | the tar.zst snapshot, the embed-model check, the restore | **core** (the share) |
| **Registry** | `corpus-engine/src/registry.rs` (970) | bundled/live recipe catalog, the prebuilt entry, SHA checks | **core** (the share) |
| **Atlas / ontology / enrichment** | `corpus-engine/src/enrichment` (106,710), `meta_atlas` (1,945), `atlas_traversal` (47), `shared/crates/understanding-atlas` (10,257), `corpus-engine-atlas-reader` (20,731), `sovereign-enrichment-build` (15,556), `sovereign-enrichment-catalog` (1,088), `understanding-vocab` (8,284) | the typed atoms/edges, the field model, the investigation, the ontology, the traversal, the second index | **separate lift**; optional for the first report |
| **Update / delta** | `corpus-engine/src/update` (3,014) | delta updates, watchers, newsworthy | drop for the research estate |
| **Sharding** | `corpus-engine/src/sharding.rs` (2,669) | the Commonwealth three-operation contract | drop for the research estate |
| **Notes / alignment / canonical** | `notes_sync` (460), `canonical_sync` (303), `alignment_projector` (634) | notes sync, canonical tar, alignment projection | drop for the research estate |
| **PII** | `pii.rs` (509) | producer-side sanitization for artifacts that leave the box | not the corpus; drop |
| **Asset store** | `asset_store` (599) | content-addressed described assets | optional; not the text research |
| **Testing / harness** | `testing.rs` (1,760), `harness` (1,541) | recipe tests, the authoring harness | not the service; tests |
| **Authoring / CLI** | `sovereign-pipeline` (42,894 / 37,526 / 5,368; the `enrich`/`corpus`/`atlas`/`recipe`/`pipeline`/`alignment` verbs and driver), `sovereign-recipe-author` (6,826 / 5,151 / 1,675), `sovereign-authoring-harness` (1,044 / 914 / 130) | the CLI/host, the recipe authoring, the bench | not the core; a thin service replaces it |
| **Code intelligence** | `corpus-engine-scip` (13,381 / 9,626 / 3,755) | the SCIP code graph | drop for the text research |
| **Host / service** | `sovereign-daemon` corpus routes (4,652: `corpus_catalog_http` 894, `atlas_http` 798, `enrich_http` 131, `documents_http` 1,180, `corpus_watch_http` 1,649), `auto_ingest`/`ingest_executor`; a new `corpus-serve` | the HTTP surface, the jobs, the ingest executor | **new thin service** (2,000–5,000); the daemon routes are prior art |
| **Yield** | `corpus-engine-yield` (383 / 305 / 78) | the foreground lease | small; keep if the engine yields |

The engine's own crate is **169,935 source / 127,640 product / 42,295
tests**. The full system with the other crates is **309,528 / 244,998 /
64,530**.

The `corpus-engine` source splits roughly:

| `corpus-engine/src` | Source |
|---|---:|
| `enrichment/` | 106,710 |
| `extractors/` | 17,286 |
| `engine/` | 11,463 |
| `update/` | 3,014 |
| `chunkers/` | 2,647 |
| `acquirers/` | 2,305 |
| `meta_atlas/` | 1,945 |
| `recipe_ontology/` | 1,748 |
| `filters/` | 1,720 |
| `harness/` | 1,541 |
| `index/` | 675 |
| `asset_store/` | 599 |
| `wikipedia_columnar/` | 421 |
| top-level files | 17,748 (incl. `recipe.rs` 3,918, `sharding.rs` 2,669, `testing.rs` 1,760, `snapshot.rs` 1,559, `registry.rs` 970) |

## 3. The real core

The real core is **the language — the recipe/engine/chunk/filter/snapshot
plus the ontology/records/reader/pass/query — with the index/search and
record/read stores behind ports**:

- `corpus-index` — the **Index/Search Store** (generic); the core owns
  `Chunk`/`IndexMeta`/`SearchHit` and the `IndexStore` port.
- `atlas-reader` — the **Record/Read Store** (generic); the core owns
  `Record`/`Query`/`Answer` and the `RecordStore`/`Read` port.
- the `CorpusEngine` — ingest, open/search, status, the prebuilt path.
- the recipe + registry — the one configuration surface.
- the simple chunkers/filters, the snapshot/prebuilt + the registry entry.
- the ontology/records/reader/pass/query — the enrichment core.

That is about **30,000–40,000 product lines** (budget 30; 35 the honest
midpoint): the enrichment core 25–30k plus the corpus language 8–12k.
The **Index/Search Store is 16k and the Record/Read Store 19k**, both
generic and behind ports. The source/content extraction (the 17k
extractors, the acquirers, PDF/office/OCR) is a specialist shared with
DR's fetch; the core keeps the `Source`/`Extractor`/`Acquirer` ports and
the custody. The pass host/source packs/authoring are supporting, not the
core. The deep research is ~20k, so the two standalones together are
about **50,000–60,000 product** at the core.

The **atlas/ontology/enrichment** is a separate domain: the 106,710-line
`enrichment/`, the meta-atlas, the atlas reader, the enrichment build,
the atlas vocabulary and the `understanding-atlas`; about **100,000+
product**. It reads the index and writes a second index; the report's
claims can use it, but the 95% chunk reuse does not need it. It is the
**second lift**, not the first. The recent ontology-v1 work and the reset
into an extensible core are `docs/ENRICHMENT_CORE.md`.

The **host and tooling** — the `sovereign-pipeline` CLI/pipeline driver
(37,526 product), the recipe author, the authoring harness, the
`sovereign-daemon` corpus routes — are the existing host, not the core.
The standalone corpus serve is a **thin service** over the engine, not
the CLI suite.

The **periphery** — update/delta, sharding, the code vertical, notes/
alignment/canonical sync, PII, the asset store — is not the research
estate. Drop it for the first lift.

The full 244,998 product is a **corpus-authoring platform**; the real
core is about a fifth of it. The map is the reason the “few commands and
20 minutes” is possible: the provider runs the core, not the full
authoring system.

## 4. The lift

1. **`corpus-index`** — the leaf. The deep-research `ResearchPort`
   estate methods (`listing`, `search`, `fetch`) call it through the
   engine; the index is the one state.
2. **The engine core** — `CorpusEngine`, the recipe, the acquirers, the
   generic extractors, the chunkers, the filters.
3. **The prebuilt/snapshot + registry** — the HF archive, the sha, the
   `compatible_embedding_model`, the recipe catalog.
4. **The thin service + protocol** — `corpus-serve` with the
   recipe/install/search/read/atlas routes; the `corpus-protocol` wire.
   The `sovereign-daemon` corpus routes are the prior art; a new service
   is 2,000–5,000 lines.
5. **The atlas/ontology (optional, second)** — the report's typed
   evidence; the full atlas is a separate system. If the report only
   cites chunks, it can wait.

**Drop for the first lift:** `update/`, `sharding.rs`, the
`corpus-engine-scip` code vertical, `notes_sync`/`canonical_sync`/
`alignment_projector`, `pii.rs`, the asset store if the research has no
described assets, the authoring/CLI (`sovereign-pipeline`,
`recipe-author`, `authoring-harness`, `testing`/`harness` in the
product), and the family-specific extractors the research does not use.

The tests come with the lift: the engine's 42,295, the index's 2,813,
the recipe/registry/snapshot tests, the atlas tests if lifted. The new
service has the protocol conformance and the estate/reuse tests.

## 5. The boundaries, as one decider each

| Question | Decider |
|---|---|
| What is a corpus, and how is it built? | the recipe (`Recipe`), one schema |
| Where is it on disk, and what is its id? | `Corpus`/`CorpusIndex` |
| What is a chunk, and how is it searched? | `corpus-index` |
| What is the embedding space? | the recipe's `embedding_model` + the injected `EmbedFn` |
| What is the atlas/ontology? | the engine's enrichment + `understanding-*`; a second index |
| What is the prebuilt archive? | `snapshot` + `registry`; the HF entry |
| What is the run's question, evidence, claims, report? | deep-research |
| What may be published, and to whom? | the recipe's sources + custody; deep-research's report/consent |
| What is the service? | `corpus-serve` (new) or the daemon routes (prior art) |

The engine never knows the research question; deep-research never parses
the recipe. The corpus id, chunk ids, embed space and ontology/atlas
version are the contract.

## 6. Where this leaves the two standalones

- **U core:** ~30–40k product (budget 30; the enrichment core 25–30k,
  the corpus language 8–12k), plus a 2–5k service. The Index/Search Store
  16k and Record/Read Store 19k are generic; the full engine 127,640; the
  full system 244,998.
- **Deep research:** ~20k product. The loop, the host/service, the
  client/page.
- **Together:** **~50–60k with the core**; ~265k with the full engine.
- **Friction:** the group's corpus provider 20–30 min once (the core +
  0.6 GB embedder); the research provider 20 min; the asker under 1
  min; the recipient 0 if using the sender's service, 20 if their own;
  the first report without an engine 20, no 95% share. The full engine's
  recipe/ontology authoring is a separate, larger effort.

The corpus engine is the larger system, and the atlas is the larger
half of it. The core we would lift is the pipeline, the index and the
prebuilt; the atlas is its own system; the host and tooling are not the
core.

## 7. Sources

- `ingest/crates/corpus-engine/src/` — the module map and the counts in
  §2; `engine/`, `extractors/`, `chunkers/`, `filters/`, `acquirers/`,
  `enrichment/`, `recipe.rs`, `recipe_ontology/`, `registry.rs`,
  `snapshot*.rs`, `sharding.rs`, `update/`;
- `shared/crates/corpus-index`, `corpus-engine-atlas-reader`,
  `understanding-atlas`, `understanding-vocab`,
  `sovereign-enrichment-build`, `corpus-engine-scip`,
  `corpus-engine-yield`;
- `ingest/crates/sovereign-recipes/SCHEMA.md` and the recipe data;
- `ingest/crates/sovereign-pipeline/` (the CLI/pipeline driver);
- `svrn/crates/sovereign-daemon/src/{corpus_catalog_http,atlas_http,
  enrich_http,documents_http,corpus_watch_http}.rs`;
- `deep-research/docs/CORPUS_ENGINE_BOUNDARY.md`,
  `ONBOARDING.md`, `PLAN.md`.
