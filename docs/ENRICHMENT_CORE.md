# The enrichment core — the ontology work, the ball of wax, and the reset

> **Exploration, 2026-10-21.** The enrichment half of the corpus engine at
> commonwealth-ai `4b029d3d0`: what the recent ontology work is, the
> generations it landed inside, and a reset into an enrichment core that
> can be extended without another layer of wax. Companion to
> `CORPUS_ENGINE_MAP.md` and `CORPUS_ENGINE_BOUNDARY.md`.

## 1. The ontology work we recently finished

The recent work is **ontology-v1**, the declared ontology layer. It is not
one directory; it is a slice that landed across the vocabulary, the recipe,
the reader, the records and the typed query:

| Where | What it is |
|---|---|
| `shared/crates/understanding-vocab/src/ontology/` (`decl.rs` 885, `derived.rs` 626, `navigation.rs` 594, `mod.rs` 470, `source.rs` 227, `limits.rs` 20; tests) | the declared types and the five policy axes: shape, assertion, identity, change, derivation; `OntologyV1`, `OntologyTypeDecl`, `AttrDecl`, `TypeKind`, `SourceDecl`, `NavigationPolicy`, `VoicesDecl`, `DeriveDecl`, `SupersessionClock` |
| `shared/crates/understanding-vocab/src/{atoms,edges,stable_key,skeleton,read,source}` | the closed atom/edge vocabulary, the stable id, the skeleton, the source/provenance and the depth |
| `ingest/crates/corpus-engine/src/recipe_ontology/` (`mod.rs`, `language.rs`, `language/`, `resolve_defaults.rs`, `lifecycle.rs`, `docs/v1.md`) | the `[enrichment.ontology]` block, its versioned languages (v0 prose, v1 declared types), the defaults and the lifecycle |
| `ingest/crates/corpus-engine/src/enrichment/ontology/` (`validate.rs`, `validate_layer.rs`, `validate_derived.rs`) | the load-time validation of the block, the layer and the derived declarations |
| `ingest/crates/corpus-engine/src/enrichment/pipeline/document_read/` (6,274) | the window reader: one call reads a document window into typed statements/particulars, the per-document values, the answer and the refs |
| `ingest/crates/corpus-engine/src/enrichment/atlas/resolution_derived/` (5,011), `resolution_records/` (2,756), `resolution_identity/` (565), `resolution_documents.rs` (616), `resolution_placement.rs` (188), `resolution_sources.rs` (677), `resolution_ontology.rs` (1,039), `resolve_records.rs` (1,064), the resolution in `resolution.rs` | the typed records: identity and RESOLVE, the read fields and their `by` folds, the ref targets, the derived fields, the evidence/placement, the per-document values |
| `ingest/crates/understanding-atlas/src/atlas_traversal/` (`typed.rs` 583, `typed_check.rs` 704, `typed_match.rs` 741, `typed_group.rs` 205, `typed_prompt.rs` 307, `brief.rs` 766, `engine.rs` 956, `classifier.rs` 1,013) | the typed query: enumerate, aggregate, filter, `where`, ref; the brief/engine/classifier |
| `shared/crates/corpus-engine-atlas-reader/src/records.rs` (342) | the read model the query and the record share |
| `ingest/crates/sovereign-enrichment-build/src/{atlas_resolve.rs, atlas_resolve_documents.rs, resolve_statements.rs, extract/mod.rs, inference_client/mod.rs}` | the build's resolve, the model that answers, the model stamp |
| `ingest/crates/sovereign-pipeline/src/enrich_cmd/atlas_query.rs` (755) | the CLI's typed query |
| `shared/crates/corpus-index/src/v1_models.rs`, `shared/crates/sovereign-contracts/src/openai_http.rs` | the model the answer is stamped with, never the alias |

The recent commits are the `ontology-layer` series from the pre-registered
S1–S6 and the twelve-recipe census through `4b029d3d0` (`docs(ontology-layer):
typed records from your documents`), plus the typed-query commits
(`6b2422bfa`, `a4fc792e8`, `4004ef278`, `033295962`, `d18c802b4`,
`9dc2e9649`, `37f8b1899`, `d3afbd8b7`, `820ba9a00`, `d36b9f69b`), the
model-stamp (`f502608db`, `081765d20`) and the replay (`89a75abbb`).

The tests and the instrument are part of the work: the
`corpus-engine/tests/main/{ontology_recipe,ontology_recipe_validate,
ontology_resolution_e2e,ontology_identity_e2e,ontology_retrieval_e2e,
typed_answer_graph,recipe_templates,enrichment_type_deciders_census}.rs`,
the `understanding-atlas/atlas_traversal/tests/{typed,typed_ledger,
typed_prompt}.rs`, the twelve blind-authored recipes under
`research/ontology-apps/census/`, the `sovereign-recipes/_templates/
ontology-v1/`, `svrn/docs/specs/ONTOLOGY_PRIMITIVES.md` and
`ONTOLOGY_METHOD.md`, and the user journey
`svrn/docs/RECORDS_FROM_DOCUMENTS.md` (`4b029d3d0`).

**Size: about 30,000–40,000 source lines (25,000–30,000 product)** (the
exact by the inventory), against the 106,710-line `enrichment` directory.
The rest is the older enrichment.

## 2. The ball of wax

The `enrichment` directory accumulated at least five generations:

| Generation | Code | What it does |
|---|---|---|
| **v1 field model** | `field_engine.rs` (1,199), `field_atoms.rs` (688), `skeleton_parse.rs` (1,060), `entity_extraction.rs` (2,959), `tiered.rs` (696), `domain.rs` (617), `domains/` (2,464), `clustering.rs` (574), `fault_lines.rs` (423), `chunk_ner*.rs` (343 + 374), `sep.rs` (298), `filter.rs` (212), `alignment.rs` (147), `asker.rs` (328), `tokens.rs` (51) | the field-model 5-phase engine and the domain prompts |
| **v2 pipeline** | `pipeline/` (35,032; the `Pipeline` trait, 7 phases, `pipelines/{literary,philosophy,referential,engineering,conversation}`, clustering, tensions, gaps, validation) | the second, seven-phase field-model/atlas pipeline |
| **atlas (old)** | `atlas/` (48,042; `doc_to_atoms`, `analysis/{tensions,configuration,gaps,starter_questions,tension_policy}`, `wiki_store`, `cross_corpus`, `summary`, `context`, `migrate_ids`, `schema_validation`, `store`, `writer`) | the first atlas ingestion and read |
| **investigation / code** | `investigation/` (3,441), `code_intel/` (2,282) | typed relationships/patterns; code intelligence |
| **reconciliation / NER** | `reconciliation/` (2,222), `chunk_ner`, `entity_extraction` | multi-origin reconciliation and entity extraction |
| **ontology-v1** | the slice in §1 | the declared ontology, typed records, one window reader, RESOLVE, typed query |

The four built-in `EnrichmentPass`es (`FieldModelPass`, `TieredPass`,
`AtlasPass`, `InvestigationPass`) are in `enrichment/pass.rs`; the v2
`Pipeline` is a **sibling trait**, not an extension of the pass port; the
v1 `Domain`/`FieldModelEngine` is a third path. The new ontology-v1 landed
**inside** the old `atlas/` and `pipeline/` directories: the new
`resolution_*` and `document_read` sit beside the old `analysis/`,
`doc_to_atoms`, `field_*` and `pipelines/`. That is the wax: three traits,
two stores, three generations in two directories, and the new layer
carrying old neighbours.

## 3. The reset — the enrichment core

The reset is **Understanding as its own system**, with the corpus engine
calling it through one port. The **pass host is a supporting specialist**;
the core owns the port, the ontology, the records, the reader, the resolve
and the query; the pass implementations are plugins, and the core links
none of them. The code already names this direction:
`pass.rs` says the passes “are Understanding’s: this is the `enrichment/`
half that becomes `understanding-host`”; `ontology/mod.rs` says the policy
data lives in `understanding-vocab`, the pure clock/type index in
`understanding-atlas`, the languages in `recipe_ontology`. The reset
finishes that move.

### The core

| Contract | What it is | One decider |
|---|---|---|
| **Ontology** | `OntologyV1`/`OntologyPolicies`: the five axes (shape, assertion, identity, change, derivation), prose, navigation, voices, limits, source, derived | the recipe’s `[enrichment.ontology]`; a new domain is data |
| **Vocabulary** | the closed atom kinds (Entity, Event, State, Relation, Claim, Question, Configuration), the closed edge types (Involves, Transition, Causes, Grounds, Tensions, Contrasts, CrossCorpus), the atom/edge/record, the stable key, the source, the depth (structural/extracted), derived/primary, custody | `understanding-vocab`; a new kind is a spec revision; a new type is declared |
| **Reader** | the window/document reader: one call reads a window into typed statements/particulars, the per-document values, the answer and the refs | `document_read`; a new reader is a trait impl |
| **Pass** | `EnrichmentPass`: id, install/deferred, declared artifacts, run(ctx), progress, the registry | `engine::pass`; a new strategy is a pass; the v1/v2/investigation/code are passes |
| **Store** | the atoms/edges/records, `atlas/atoms.json`, `edges.json`, `ontology.json`, the checkpoint, the state | the atlas store; one layout |
| **Resolve** | identity/RESOLVE, the read fields and `by` folds, the ref targets, the derived, the evidence/placement, the per-document values | the resolution modules; the defaults |
| **Query** | the typed query (enumerate, aggregate, filter, `where`, ref), the brief/engine/classifier, the atlas read | `atlas_traversal`/`atlas-reader`; read-only |
| **Validation** | the block, the layer and the derived rules; the load-time refusal | `enrichment/ontology`; the recipe load |
| **Provenance** | every record cites the installed chunk/quote; the model that answered (not the alias); the per-document values; the derived/primary; the custody | the record evidence; the model stamp |

The **enrichment never writes the research verdict.** It writes typed
records with provenance, depth and custody. The deep-research gate
(`Checked`/`Failed`/`Couldn't check`/`Not reached`) is the research
system’s; the enrichment is evidence.

### The extension surface

| New thing | How it lands | No core change? |
|---|---|---|
| a domain / ontology | a recipe `[enrichment.ontology]` (`OntologyV1`) | yes — data |
| a derived field, navigation, voices, limits | the ontology block | yes — data |
| an enrichment strategy | an `EnrichmentPass` impl, registered | yes — one impl |
| a reader / input shape | the reader trait | yes — one impl |
| a query shape | the typed query grammar/data | yes — data |
| a domain pack / prompts | data beside the pass | yes — data |
| a new atom or edge kind | a spec revision; the kinds stay closed | no — by design |
| a new declared type over the closed kinds | the ontology | yes — data |

The v2 `Pipeline` and v1 `Domain` become **passes** on this port (the v2
seven phases are one pass; the v1 field model another; the investigation
and code passes the others). The `domains/` code becomes data packs. The
old `atlas/analysis` becomes a pass or retires. The `reconciliation`/
`chunk_ner`/`entity_extraction` are helpers/passes. The `atlas` and
`pipeline` directories stop being the home of the new layer.

## 4. The code split

| New home | Code | Source | What |
|---|---|---:|---|
| **`understanding-core`** (the enrichment core) | `understanding-vocab/src/{ontology,atoms,edges,stable_key,skeleton,read,source}`; `recipe_ontology`; `enrichment/ontology`; `pipeline/document_read`; `atlas/resolution_*`; `engine::pass`/`enrichment/pass`; `state`/`checkpoint`; `atlas/store`/`writer`; `understanding-atlas/atlas_traversal` typed; the `Record`/`Query`/`Answer` contracts | **~30,000–40,000 source / ~25,000–30,000 product** | the schema, the reader, the pass, the resolve, the query, the validation, the provenance; **the record/read store is a generic port, not this crate** |
| **`understanding-host`** (supporting specialist) | the `FieldModelPass`/`TieredPass`/`AtlasPass`/`InvestigationPass`; `field_engine`/`field_atoms`/`skeleton_parse`/`entity_extraction`/`tiered`/`domain(s)`/`clustering`/`fault_lines`/`chunk_ner`/`sep`/`filter`/`alignment`/`asker`/`tokens`; the v2 `pipeline`/`pipelines`; the old `atlas/analysis`/`doc_to_atoms`; `investigation`; `code_intel`; `reconciliation` | **~60,000–80,000** | the passes and domain packs; plugins, not the core |
| **`understanding-atlas`** | `understanding-atlas` (typed/brief/engine/classifier); `atlas-reader` (records/read/governance/inventory/context); `meta_atlas`/`atlas_traversal`; the `sovereign-enrichment-build`; the `catalog`; the `sovereign-pipeline/enrich_cmd/atlas_query` | **~30,000–40,000** | the typed query (core); the brief/read/build (apps); the `Record/Read Store` is generic, not this crate |
| **`corpus-engine`** | the corpus pipeline; the `engine::pass` port; a thin `enrichment` registry/facade; no domain logic | the corpus language **~8,000–12,000** | the corpus; the `Index/Search Store` (16k) and `Record/Read Store` (19k) are generic, not this crate |

The `enrichment` 106,710 source is split: ~30–40k core (25–30k product),
~60–80k passes, the read/build 30–40k. The **U core is ~30–40k product**:
the enrichment core (25–30k) plus the corpus language (recipe/engine/chunk/
filter/snapshot/query ~8–12k), **with the Index/Search Store (16k) and
Record/Read Store (19k) behind `IndexStore`/`RecordStore` ports**. The
pass host is a supporting specialist; the core links none of its passes
and none of its stores. The full Understanding is ~120–150k; the deep
research ~20k. The new core is about a third of the enrichment; the old
passes and the stores are the rest.

## 5. The reset rules

1. **Freeze the ontology-v1 layer as the core.** The commits through
   `4b029d3d0`, the census, the S1–S6, the typed records and the typed
   query are the baseline. No new feature lands in the v1/v2 field-model,
   investigation, code or old atlas paths.
2. **One schema, one pass.** A new domain is an `OntologyV1` block; a new
   strategy is an `EnrichmentPass`; the v1 `Domain`, the v2 `Pipeline`,
   the investigation and the code pass implement the same port.
3. **The old passes are ported or retired, not extended.** The field
   model, the v2 pipeline, the atlas analysis, the investigation, the
   code, the reconciliation and the domains move behind the port one at a
   time; each keeps its tests; the overlapping ones retire.
4. **The corpus engine calls the port.** The `enrichment/` folder becomes
   a registry/facade; the corpus engine does not grow another enrichment
   branch.
5. **The atoms/edges are closed; the types are declared.** A new kind is
   a spec revision, not a pass adding a string; a new type is data.
6. **The provenance is the core’s.** The chunk/quote citation, the model
   stamp, the per-document values, the derived/primary and the custody;
   a pass cannot mint a research verdict.
7. **The reset gate is the census.** The S1–S6, the twelve blind-authored
   recipes, the ontology tests and a conformance battery for every pass;
   the old tests stay green through the port.

## 6. What this means for the corpus engine and deep research

- The corpus engine’s **prebuilt snapshot** already carries
  `enrichment/<corpus>/`; the typed records/atlas travel with the corpus.
  The recipient’s Understanding core reads them; the report can query the
  typed records; the 95% chunk share is unchanged, and the typed records
  are the extra that makes a **related question** richer.
- The deep-research report names the **ontology id/version** and the
  `derived`/primary flags; its gate consumes the records as evidence,
  never as verdicts. The first report can use chunks alone; the enrichment
  is optional, and the shared estate can carry it.
- The group’s corpus provider runs the **corpus core + Understanding**;
  the research provider runs the **deep research**; the 20-minute setup
  hides both; the full corpus authoring is still separate.
- The **atlas/read** is the second index; the **enrichment core** is its
  schema and pass engine; the **deep research** is the report. The three
  boundaries stay one decider each.

## 7. The reset order

1. **Inventory and freeze.** List the ontology-v1 files, the old passes,
   the tests and the census; tag the baseline; no new features in the
   legacy paths.
2. **Extract the core.** The schema/vocabulary/reader/pass/store/resolve/
   query/validation/provenance; the tests; the `understanding-core` crate.
3. **Port the passes.** The v1 field model, the v2 pipeline, the
   investigation, the atlas analysis, the code; the domains as data packs;
   the pass conformance; the old tests.
4. **Move the read/build.** The `understanding-atlas` query/read, the
   `atlas-reader`, the `sovereign-enrichment-build`, the CLI; the
   `corpus-serve` query routes.
5. **Retire the overlap.** The old field model/atlas/investigation/code
   paths that the new core or a ported pass supersedes; the `enrichment`
   facade remains in the corpus engine.
6. **Use it.** The corpus engine’s prebuilt includes the enrichment; the
   deep-research report queries the records; the group’s estate travels
   with the typed evidence.

The reset is not a rewrite: the new layer is already ~35–40k source
(25–30k product) of the 106,710. The work is to **draw the line** around
it, move the old passes behind one port, and stop extending the wax.

## 8. Open questions

- **The v2 `Pipeline` as a pass.** Does the seven-phase pipeline become
  one pass, or do its phases become passes? One pass preserves its run
  output; phases would change its checkpoint contract.
- **The old atlas analysis.** Tensions/configuration/gaps: a pass, a
  derived query, or retired? The new ontology’s tension/derivation axes
  may cover them.
- **The old `field_model`/`investigation`/`code`.** Which have a user
  after the reset? The census says the declared ontology covers the
  records; the old passes may retire.
- **The store.** `atoms.json`/`edges.json`/`ontology.json`/records: one
  layout, one writer; the `atlas-reader` is the read.
- **The query/read boundary.** Is the typed query part of the core or the
  `understanding-atlas` read? The core owns the types; the read/query
  evaluates.
- **The model stamp.** The answer names the model its alias is bound to
  (`f502608db`); the host’s `judge`/`draft` split and the enrichment’s
  model are separate; the report’s gate stays local.
- **The domain packs.** The five `domains/` become data; the old prompts
  move to data; the new ontology can declare them.
- **The reset’s size.** The **U core ~30–40k product** (budget 30; 35 the
  honest midpoint): the enrichment core 25–30k plus the corpus language
  8–12k. The Index/Search Store 16k and Record/Read Store 19k are generic
  stores behind ports; the passes 60–80k; the source/content ~20k; the
  authoring ~40k; the deep research ~20k; the full system ~245k. The
  inventory pins the split; if the language lands above 30k, the budget
  is the finding.

## 9. Sources

- the ontology-v1 commits through `4b029d3d0` (the `ontology-layer`
  series; the typed-query `6b2422bfa`, `a4fc792e8`, `4004ef278`,
  `033295962`, `d18c802b4`, `9dc2e9649`, `37f8b1899`, `d3afbd8b7`,
  `820ba9a00`, `d36b9f69b`; the model stamp `f502608db`, `081765d20`;
  the replay `89a75abbb`);
- `shared/crates/understanding-vocab/src/ontology/`,
  `shared/crates/understanding-atlas/src/atlas_traversal/`,
  `shared/crates/corpus-engine-atlas-reader/src/records.rs`;
- `ingest/crates/corpus-engine/src/recipe_ontology/`,
  `src/enrichment/ontology/`, `src/enrichment/pipeline/document_read/`,
  `src/enrichment/atlas/resolution_*`, `src/enrichment/pass.rs`,
  `src/engine/pass.rs`;
- `ingest/crates/sovereign-enrichment-build/src/{atlas_resolve,
  atlas_resolve_documents,resolve_statements,extract,inference_client}`,
  `ingest/crates/sovereign-pipeline/src/enrich_cmd/atlas_query.rs`;
- the tests and census: `corpus-engine/tests/main/ontology_*`,
  `typed_answer_graph`, `recipe_templates`,
  `enrichment_type_deciders_census`; `understanding-atlas/.../tests/typed*`;
  `research/ontology-apps/census/`; `sovereign-recipes/_templates/
  ontology-v1/`;
- `svrn/docs/specs/ONTOLOGY_PRIMITIVES.md`, `ONTOLOGY_METHOD.md`,
  `svrn/docs/RECORDS_FROM_DOCUMENTS.md`;
- `deep-research/docs/CORPUS_ENGINE_MAP.md`,
  `CORPUS_ENGINE_BOUNDARY.md`, `ONBOARDING.md`.
