# The port inventory — the exact fork table (S0 gate)

> **Draft for the operator.** This is the S0 table: the source unit, the
> destination crate, the stance, the tests and the landing order. It is
> built from `docs/PORT_MANIFEST.md`; the per-file expansion inside each
> unit is the port row's first commit. Source:
> commonwealth-ai `4b029d3d0ff56b2846bd4a424e14d03359f491e4`.
>
> The line counts are `wc -l` over the source unit (all lines), matching
> the map's units. The product/test split is the map's; the exact split
> is the row's ledger.

## The rule

- Every file lands with `ported from commonwealth-ai <path>@<commit>`.
- Behaviour first: the inherited tests come with the code; a change is a
  later row.
- A unit is **lift** (copy, keep behaviour), **adapt** (copy, change the
  seams: imports, host, paths, ports), **replace** (a new owned type), or
  **drop** (named, with why).
- `scripts/ports.py` lists the pairs; the `port` gate refuses a file with
  no provenance or no manifest row.
- No code moves before the operator reviews this table.

## Deep Research — the loop and the surfaces

| Source | Lines | Destination | Stance | Tests/notes |
|---|---:|---|---|---|
| `deep_research/acquisition.rs` | 1,285 | `dr-core` | lift | the acquisition/query planning |
| `audit.rs` | 3,508 | `dr-core` | lift | the gate's audit/containment; the red-first cases |
| `budget.rs` | 714 | `dr-core` | lift | the budget |
| `containment.rs` | 645 | `dr-core` | lift | the quote containment |
| `enrich.rs` | 141 | `dr-core` / drop | adapt | the thin R7; the U's pass is the real path |
| `estate.rs` | 551 | `dr-live` / drop | adapt | the run-close estate; the U protocol is the estate |
| `fetch.rs` | 2,106 | `dr-core` | lift | fetch/custody; the egress tests |
| `gym.rs` | 1,631 | `dr-core` tests | lift, feature-gated | the mock deck; not the product build |
| `icd.rs` | 1,251 | `dr-core` | lift | the initial context document |
| `launch.rs` | 710 | `dr-core` | lift | the charter/launch |
| `mod.rs` | 4,756 | `dr-core` | lift | the loop, R0–R11; the inherited tests |
| `notes.rs` | 598 | `dr-core` / drop | adapt | the researcher notes; the report's provenance |
| `port.rs` | 1,642 | `dr-core` | lift/adapt | the `ResearchPort`; the live port is `dr-live` |
| `render.rs` | 1,397 | `dr-core` | lift | the report renderer |
| `research_run_dir.rs` | 708 | `dr-core` | lift | the run dir/checkpoint |
| `search.rs` | 604 | `dr-core` | lift | the search |
| `state.rs` | 474 | `dr-core` | lift | the state |
| `synthesize.rs` | 3,144 | `dr-core` | lift | the synthesis |
| `sovereign-daemon/src/research_http.rs` | 651 | `dr-serve` | adapt | the seven routes; the service-owned jobs |
| `sovereign-cli/src/deep_research_cmd.rs` | 751 | `dr-cli` | adapt | the client verb |
| `sovereign-contracts/src/daemon_wire/research.rs` | 294 | `dr-wire` | adapt | the research wire |
| The reached slices: `runtime::grounding`, `number_words`, `quote_surface`; `types`, `egress`, `Custody`; `kernel-types` verdicts; `quote-align`; `host-kit`; `sovereign-tools-base`; `oicp-client`; `pdf-extract` | — | `dr-core` / `dr-live` / `dr-serve` | lift/adapt | the gate, the custody, the search, the model, the lock/jobs; `pdf-extract` is a crates.io dep |
| The gate's judge (the `runtime::grounding` slice the loop reaches): `judge.rs` + `judge/{batched,prompts,scan}.rs` + `judge/tests/` + `testdata/`, `call_census.rs`, `config.rs`, `value_presence.rs`, `number_presence.rs`, `decline.rs` + `repair.rs` (the decline zoo the scan's rider test calls); `search.rs` (the `SealedEvidenceSearch` trait only); `mod.rs` (the module record); `tests.rs` (`GateMock` + the slice's own tests); `runtime/number_words.rs`; `runtime/admission.rs` (less `AdmittedTurn`); `runtime/prompts.rs::GK_CAVEAT_PREFIX`; `retrieval_pipeline::EnvFlag`; `claim_class_classifier.rs` + `router_axis.rs` + `data/router/claim_class_examples.toml`; `sovereign-contracts` `types/grounding_journal.rs` (the gate-call census types) | 5,039 product + 3,194 tests landed (product: the lines before each file's first `#[cfg(test)]`) | `dr-core` | lift; the records adapt (named cuts) | the judge/census/value-presence/config/decline/repair/classifier/admission tests; cut: the `impl Runtime` block, `ClaimSearcher`/`AttachedAssetSearcher`/`SealedIndex*`, the conversation evidence, `AdmittedTurn` (the daemon chat gate's; they reach the `Runtime` and the U index, DR-9), the gate orchestration (`gate`, `inner`, `longform`, `surgical`, `citation*`, `native_grounding`, `audit_pass`, `specifics`, `pipeline`, `sealed`, `replay`, `mod.rs`'s body) |
| The MCP door (ui-door, operator 2026-12-03): `host-kit` `mcp.rs` + `mcp/http.rs` + `mcp/http_tests.rs`; `oicp-types` `jsonrpc.rs` + `mcp.rs` | 1,451 | `host-kit` (features `mcp`, `http`) / `oicp-types` | lift | the dispatcher, its Streamable HTTP framing and wire vocabulary, unchanged; `ceek-enrich mcp` is the tool host (docs/UI_LAYER_SPEC.md) |
| `setup_config` | — | `dr-live` | **replace** | `HostConfig` |
| `oicp::ShardingPrivacy` | — | `dr-core` | keep local-only | drop the mesh |
| `corpus-index` (the DR's old fork) | 18,942 | `corpus-protocol` client | **drop the fork** | the U's store; the DR reads by protocol |
| `corpus-engine`, `sovereign-recipes`, `atlas-reader`, `understanding-vocab` (the DR's old deps) | — | — | drop | the U's; the protocol |
| `corpus-engine-yield`, `corpus-engine-scip` | — | — | drop | not the loop |

The DR loop total is 26,227 all lines / 15,042 product / 11,185 tests
(the map's numbers). The `gym` is test-only; the `estate`/`enrich`/`notes`
adapt or drop at the seam.

**The gate's judge (decided 2026-10-23, row `cec-s1-1-dr-loop`).** The
judge is not a new port: the loop calls `claim_violation_joint`,
`spans_supporting_claim_batched`, `grounding_gate_threshold` and
`value_present_in_chunks`, and each takes the model as
`&Arc<dyn InferenceProvider>` (the charter's `InferencePort`; the judge is
a `ModelRole`, TWO_SYSTEMS §3.3) and no searcher and no `Runtime`. The
`Runtime` reaches the slice only through one `impl Runtime` block in
`grounding/search.rs` (`claim_searcher`, the daemon chat gate's
constructor); it is cut like the `Runtime` itself, and `search.rs` lands
as the `SealedEvidenceSearch` trait `judge.rs` names. The slice lands in
`dr-core` as modules (the slices, not the crates); the `ClaimGate` is the
DR's (DR-6). The Evidence line (LIVE_INVENTORY's "the gate/quote-align to
the Evidence", LIFT_PLAN L2) serves the same code later; that move is its
row's, not this one's. The surfaces and the wire counts are `wc -l` at
`4b029d3d0` (`git -C ~/dev/commonwealth-ai show 4b029d3d0:<path>`).

**The landing order (row `cec-s1-1-dr-loop`).** The loop's module graph is
one strongly connected unit through `deep_research/mod.rs`: every
submodule but `state.rs` reaches `super::super`, `crate::deep_research` or
`super::icd`, and `mod.rs` reaches the contract types, the egress, the
judge and `corpus_index`. So the controller and its sixteen siblings land
together, after their closure; the leaves land first. Landed: `state.rs`
(with an interim `mod.rs` record), the host kit's `RunLock`, the kernel's
`custody`/`judgement`, `number_words`; then the contract slice: `error`,
`slot_policy`, `time` (over the `sovereign-time` leaf), `types` (a carved
record: the inference re-export, `custody`, `search_privacy`), `traits`
(a carved record: `InferenceProvider`, `ServingLocus`,
`frames_to_text_stream`; seven defaulted host-introspection methods cut),
`egress` less its two `reqwest` factories (they go to `dr-live`), and
`oicp`'s completion vocabulary (`completion`, `capability`,
`requirements`, `forced_choice`, `response`, `error`, `version`, and
`manifest`'s `features` block; the manifest schema, scoring, evidence,
ingest, knowledge and slot planes are cut). Then the
judge: `runtime::grounding` as a carved module record over the judge, the
call census, the config, the value and number checks and the decline zoo
with its repair text; `runtime::admission` less `AdmittedTurn`; one item
each of `runtime::prompts` and `runtime::retrieval_pipeline`; the
claim-class classifier and its router-axis maths; and `types`'
`grounding_journal` line, carved to the gate-call census vocabulary (the
judge names no `grounding_verdict` or `epistemic` item). Then the loop:
the upstream `mod.rs` (replacing the interim record) and fourteen
siblings, thirteen of them byte-identical to `4b029d3d0` but for the
provenance line (`icd.rs` and `state.rs` add one seam `use` each), and
`gym.rs` test-only and carved: its corpus surface serves the U's
`corpus_index`, which `dr-core` does not link, and it returns over the
protocol's read surface. Not landed, named in `mod.rs`: `launch.rs` and
`port.rs`. They are the live port (the host's `SetupConfig`, the remote
model client, the `reqwest` factories, `pdf-extract`, the corpus index),
and the HTTP/CLI surfaces call them (`launch::prepare`, `build_port`), so
the surfaces wait on them and they go with the live row (`cec-d1-live`).
`dr-core` is edition 2021, upstream's (`INHERITANCE.md`: the edition stays
upstream's); under 2024 `std::env::set_var` is `unsafe`, which the
workspace forbids, and four inherited tests set env. Each carved record
names its cut in the file.

**The three roles (row `cec-s1-1-dr-loop`, the change after the port).**
The inherited loop already draws the draft from the port
(`ResearchPort::draft`) and hands `run`'s provider to the audit alone, so
`run`/`resume` take the `judge` (DESIGN.md "Three model roles"); the
embed stays the port's. Two behaviour changes, both in
`deep_research/mod.rs`: a judge whose `serving_locus` is off this machine
(`ForwardsOffBox`, `ForwardsToThirdParty`) refuses the run or the resume
before the run dir is touched, and the audit asks the judge `LocalOnly`
whatever the run's posture (upstream handed it the run's `posture`, so a
`MeshAllowed` run let the gate's call shard to a peer). The posture stays
in the charter. `dr-serve doctor`'s check on the host config is the
service row's.

**One home (row `cec-dedup-dr`, L6).** The live callers run dr-core's
loop and judge, and sovereign-core's twins are deleted: the fifteen loop
modules and `mod.rs`, the gate's judge slice, `number_words`, `admission`,
`time`, `router_axis`, the claim-class classifier and its exemplars, and
the three fetch goldens. `replay` and `specifics` move into dr-core's
`runtime::grounding` with the judge whose private items they reach.
ceek-serve's verify route and sentence index call `dr_core::runtime`. The
research wire's one home is dr-wire, and the contract crate's `research`
family is cut. sovereign-core keeps what cec-d1-live moves: `launch.rs`,
`port.rs` and the surfaces, under a `deep_research` record that
re-exports dr-core's loop so their `super::` paths stand. It also keeps
the Evidence line's `native_grounding`, which reaches `quote-align`. The
live models are the contract crate's `InferenceProvider`. They cross
into dr-core's through `sovereign_core::dr_provider`, which forwards
every method and carries the values the wire form drops: the request's
`admission` and an error finish's message. The three roles change
nothing on the live path: launch already sets the run's posture
`LocalOnly`, and `RemoteApiProvider` reports `OwnWeights`. Behaviour
lost with the cuts cec-s1-1-dr-loop made in dr-core, named at each
site:

- `--backend mock --search-source corpus` refuses. The mock's corpus
  surface served the U's `corpus_index`, so its loop test and its gym
  test go with it.
- `ClaimSearcher` and `AdmittedTurn` had no live caller, so the
  searcher's five tests go with them.

Two homes remain, and each needs the operator's decision. The contract
slice dr-core carries (`error`, `traits`, `types` with `custody`,
`search_privacy` and `grounding_journal`, `egress`, `slot_policy`), the
kernel's `custody`/`judgement` and the `oicp` root are copies of
`sovereign-contracts`, `kernel-types` and `oicp-types`. Those crates
are not sovereign-core's: the U's live crates link them (`corpus-engine`,
`corpus-index`, `oicp-client`, `sovereign-tools-base`, `ceek-enrich`, …),
and dr-core may link neither them nor the U.

## Understanding — the language

| Source | Lines | Destination | Stance | Tests/notes |
|---|---:|---|---|---|
| `understanding-vocab/src/` (22 files: `ontology/`, `atoms.rs`, `atoms/tests.rs`, `edges.rs`, `stable_key.rs`, `skeleton.rs`, `read.rs`, `source`-side files, `lib.rs`, `axis_catalog.rs`, `canonical.rs`, `articulation.rs`, `reading_formatters.rs`, `reconciliation.rs`, `taxonomy.rs`) | 8,284 | `u-core` | lift | the vocabulary; the ontology slice; the S0 dependency check may move `reconciliation`/`taxonomy`/`articulation` to a pack |
| `recipe_ontology/` (8: `mod.rs`, `language.rs`, `language/tests.rs`, `lifecycle.rs`, `resolve_defaults.rs`, `resolve_defaults_tests.rs`, `docs/v0.md`, `docs/v1.md`) | 2,086 | `u-core` | lift | the ontology block; the data docs |
| `recipe.rs` / `recipe_parsing.rs` / `recipe_install.rs` / `recipe_documents.rs` / `recipe_source.rs` / `recipe_schema.rs` / `registry.rs` | 5,564 + 970 | `u-core` | lift/adapt | the core schema/validation/install; the extractor/acquirer configs split to packs; the registry/prebuilt |
| `enrichment/ontology/` (5: `mod.rs`, `validate.rs`, `validate_layer.rs`, `validate_derived.rs`, `validate_layer_tests.rs`) | 1,977 | `u-core` | lift | the load-time validation |
| `enrichment/pipeline/document_read/` (26: `window*`, `pick`, `projection`, `schema`, `validation`, `line_classes`, `cache`, `runner_support`, the prompts/tests) | 6,289 | `u-core` | lift | the reader; the prompts are data |
| `enrichment/atlas/resolution_derived/` (13), `resolution_records/` (15), `resolution_identity/` (2), `resolution_sources/` (2), `resolution_documents.rs` (616), `resolution_placement.rs` (188), `resolution_ontology.rs` (1,039), `resolution.rs` (2,953), `resolve_records.rs` (1,064), `resolve_records/` (24) | ~15,000 | `u-core` | lift | the typed records/RESOLVE/derived/read fields/refs; the tests |
| `enrichment/pass.rs` (547), `checkpoint.rs` (187), `state.rs` (7), `engine/pass.rs` (159) | 900 | `u-core` | lift | the pass contract/registry/checkpoint |
| `understanding-atlas/src/atlas_traversal/{typed.rs 583, typed_check.rs 704, typed_match.rs 741, typed_group.rs 205, typed_prompt.rs 307, spans.rs, typed_query_grammar.md}` | 2,540 + | `u-core` | lift | the typed query; the grammar |
| `corpus-engine-atlas-reader/src/records.rs` (342), `records_tests.rs` | 342 + | `u-core` | lift | the record read model |
| `snapshot.rs` (1,559), `snapshot_compat.rs` (745), `snapshot_meta.rs` (90), `snapshot_restore.rs` (312) | 2,706 | `u-core` | lift/adapt | the prebuilt/snapshot; the embed/sha check |
| The U core target | ~30k product | `u-core` | — | the map's budget; the S0 split pins it |

## Understanding — the stores, source, service

| Source | Lines | Destination | Stance | Tests/notes |
|---|---:|---|---|---|
| `corpus-index/src/index/` (16: `chunk_key`, `create`, `enrichment`, `evidence`, `maintain`, `read`, `readiness`, `rows`, `search`, `texts`, `texts_holding`, `write`, `tests/*`) | 16,129 product | `u-index` | lift/adapt | the Index/Search Store; the `IndexStore` port |
| `corpus-index/src/{corpus,types,source,recipe,host,embed_fn,embed_http,fs_source,freshness,stream_axes,v1_models,error,prompt}.rs` | — | `u-core` / `u-index` / `u-source` | adapt | the corpus/chunk types (core/protocol); the embed/host/fs (store/source); the prompt |
| `corpus-index/src/ingest_port/` (9: daemon/double/enrich_config/merge/newsworthy/tiered) | — | — | **drop/replace** | the old daemon contract; the new `IndexStore`/engine ports; the `double` is a test double |
| `corpus-index/src/enrichment_state/` | — | `u-core`/`u-index` | lift/adapt | the pass state |
| `corpus-index/src/chunkers.rs`, `filters.rs` | — | `u-index`/`u-core` | adapt | the store-facing config; the engine's chunkers/filters are the real ones |
| `corpus-engine/src/engine/` (19: `ingest*`, `pass`, `reindex`, `status`, `cancel`, `install_prep`, `document_ledger`, `article_stats`, `expand`, `yield_gate`, `daemon_port`, `atlas_port`, `tool_ports`) | 11,463 | `u-core` / `u-serve` | lift/adapt | the orchestration; the daemon/atlas/tool ports are the new seams |
| `corpus-engine/src/chunkers/` (9) | 2,647 | `u-core` | lift the simple; the semantic/threaded/portal to `u-pass-*`/`p1` | the strategies |
| `corpus-engine/src/filters/` (7) | 1,720 | `u-core` | lift the simple; ranking to `p1` | the strategies |
| `corpus-engine/src/acquirers/` (10) | 2,305 | `u-source` | adapt | the source packs |
| `corpus-engine/src/extractors/` (34) | 17,286 | `u-source` | adapt | the content extraction; shared with DR |
| `corpus-engine/src/registry.rs` (970), `wikipedia_columnar.rs` | 970+ | `u-core` / `u-source` | lift/adapt | the catalog/prebuilt; the columnar source |
| `corpus-engine-atlas-reader/src/` (54; `field_model`, `resolve`, `evidence_site`, `citation`, `question_kind`, `projection`, `raw`, `schema_report`, `store`, `opener`, `section_cache`, `ann_store`, `linalg`, `provider`, `ports`, `fixtures`, tests) | 20,731 | `u-read` | adapt | the Record/Read Store; the governance/inventory/context/summary and wiki/ann/raptor to `p3`/drop |
| `corpus-engine-atlas-reader/src/meta_atlas/`, `governance*`, `inventory.rs`, `context*`, `summary.rs`, `cross_corpus.rs`, `wiki_store*`, `wikipedia_*`, `raptor_read.rs`, `parcel_analytics.rs`, `sec_facts/`, `ground/` | — | `p3-analysis` / drop | adapt | the analysis/read periphery, not the store |
| `sovereign-enrichment-build/src/` (46; `atlas_resolve*`, `resolve_statements`, `extract/`, `inference_client/`, `build/`, `corpus_io`, `pipeline_map`, `pipeline_resolve`, `source_loader`, `window_manifest`, `schema_review`, `seed_cmd`) | 15,556 | `u3` / `u-core` / `u-serve` | adapt | the build/resolve/model stamp; the `atlas_tensions*`/`atlas_configuration`/`atlas_gaps` to `p3` |
| `sovereign-pipeline/src/` (108; `corpus_cmd`, `corpus_snapshot_cmd`, `enrich_cmd/{atlas_query,atlas_resolve,build,extract,...}`) | 45,451 | `u-cli` / `u3` | adapt | the admin verbs; the `eval`/`atlas_*`/`classifier`/`bench`/`bin/svrn-ingest`/`driver` to `p2`/`p3`/drop |
| `sovereign-recipe-author` (6,826), `sovereign-authoring-harness` (1,044), `testing` (1,760), `harness` (1,541) | — | `p2-authoring` | adapt | the studio; not the core |
| `corpus-engine-scip` (13,381), `corpus-engine/src/enrichment/code_intel` (2,282) | — | `crates/corpus-engine-scip` (a live crate); corpus-engine's `enrichment::code_intel` (the scip half behind `code`) | **lifted whole** 2026-12-04 (operator: "Fork"; LIVE_INVENTORY §5) | the code intelligence; its consumers outside the engine (daemon, CLI, desktop, `code/crates/*`, the watcher, the code walk) are not lifted |
| `update` (3,014), `sharding.rs` (2,669), `notes_sync` (460), `canonical_sync` (303), `alignment_projector` (634), `pii.rs` (509), `asset_store` (599) | — | `p4` / drop | adapt | the periphery |

## The first pass (the open choice)

The **fixture** uses the new `DocumentPass` (thin, new). The **first real
pass** is one of:

- **`AtlasPass` (recommended):** the ontology-v1 path — `atlas/doc_to_atoms`,
  `atlas/ingestion`, `atlas/seed_population`, `atlas/typed_extension`, the
  `resolve_records`/`atlas/store`/`writer`, over the `document_read`
  reader. It exercises the core's typed records, which is the point of the
  reset.
- **`FieldModelPass` (fallback):** `field_engine`, `field_atoms`,
  `skeleton_parse`, `tiered`, `domains/`, `entity_extraction` (~9k). It is
  the v1 path, less coupled to the new ontology.
- **`TieredPass`/`InvestigationPass`:** later packs.

The choice is a de-risk lane (A2): the chosen pass must write typed
records through the core's `EnrichmentPass` port with no core change. The
other is a `p1` pack.

## The tests to move

- The DR loop's inline tests (11,185) and `gym.rs`.
- `corpus-engine/tests/main/{ontology_recipe, ontology_recipe_validate,
  ontology_resolution_e2e, ontology_identity_e2e, ontology_retrieval_e2e,
  typed_answer_graph, recipe_templates, enrichment_type_deciders_census,
  snapshot_restore_e2e, filter_pipeline, ...}.rs`.
- `understanding-atlas/atlas_traversal/tests/{typed,typed_ledger,
  typed_prompt}.rs`.
- `corpus-index/src/index/tests/*`, `corpus-engine-atlas-reader/src/
  records_tests.rs`, `understanding-vocab` tests, the
  `sovereign-enrichment-build` layer/integration tests.
- The twelve recipes under `research/ontology-apps/census/`, the
  `sovereign-recipes/_templates/ontology-v1/`, the `svrn/docs/RECORDS_FROM_DOCUMENTS.md`
  fixtures.

## The landing order (the port rows)

| Row | Unit | Depends on | Count |
|---|---|---|---|
| P0 | the protocol types: the shared language; the new read surface/version/refusals | — | ~1–2k new + the lifted types |
| P1 | the DR loop: the 18 files + the surfaces + the reached slices; the three roles; the host | P0 | 26,227 + the slices |
| P2 | the U core: the vocab, recipe, ontology validation, reader, typed records, pass, typed query, snapshot, record type | P0 | ~30k product |
| P3 | the stores: the `corpus-index` index, the `atlas-reader` read, the snapshot/prebuilt | P2 | 16,129 + 20,731 |
| P4 | the source/content: the acquirers, extractors, family packs; shared with DR | P2 | 2,305 + 17,286 |
| P5 | the first real pass: the `AtlasPass` (or `FieldModelPass`) + the host | P2, P4 | ~? (the pass slice) |
| P6 | the service/live: the U admin CLI/service, the DR routes/page, the host/doctor | P1, P3, P4 | the new seams |
| P7 | the golden: the corpus/report, the install/follow-up, the X gates | P3, P5, P6 | — |
| P8 | the freeze: the laws, the sizes, the no-link | P7 | — |
| P9 | the periphery: the pass packs, authoring, analysis, code, update, sharding, sync, PII, assets, inference, HF, svrngs | P8 | the rest |

The `PORT_MANIFEST` maps the units; this table is the order. The exact
per-file list inside each row is that row's first commit; the row's ledger
names the files and the source commit.

## The drops

- The daemon's other routes, the mesh, the desktop view, the `svrn` CLI,
  `SetupConfig`.
- `corpus-engine`, `sovereign-recipes`, `corpus-engine-atlas-reader`,
  `understanding-vocab` as the DR's direct dependencies (the U's; the
  protocol).
- `corpus-engine-yield`, `corpus-engine-scip` (unless `p4`).
- The `corpus-index` `ingest_port/daemon` contract and its doubles.
- The old broad engine's `update`, `sharding`, `notes`, `alignment`,
  `PII`, `asset_store` (the `p4` periphery or drop).
- The gym from the product build (feature-gated for tests).
- The old CLI verb (`deep_research_cmd` is the port; the new `dr ask` is
  the surface).

## The S0 check

- Every source unit has a row; every row has a destination and a stance.
- The DR loop's 26,227 and the U core's ~30k product are the port's
  measured bounds; the generative seam is ~10–15k.
- The port rows are ~40–60; the seams ~20–30; the measurements ~10–15;
  the review/operator ~10–15 (the campaign's ~80–120 rows).
- The operator reviews the first-pass choice, the `corpus-index`/
  `atlas-reader` splits and the `sovereign-pipeline` admin/authoring split
  before `s1` moves code.
