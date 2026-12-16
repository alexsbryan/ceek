# The port manifest — what is lifted, adapted, replaced or dropped

> **Draft for the operator.** The campaign is a porting campaign with a new
> boundary (`docs/EUTROPIA_CAMPAIGN.md` §1.1), not a greenfield. This is
> the map; the S0 unit table is `docs/PORT_INVENTORY.md`; the per-file
> expansion inside each unit is the port row's first commit. The source is
> commonwealth-ai `4b029d3d0ff56b2846bd4a424e14d03359f491e4`.

## The rule

- Every lifted source file lands with
  `ported from commonwealth-ai <path>@<commit>`.
- Behaviour is kept first: the inherited tests come with the code; a
  behaviour change is a later row that says what changed.
- `scripts/ports.py` lists every source/destination pair. The `port` gate
  refuses a source file without the provenance and a source file absent
  from the manifest.
- The edition, rustfmt policy and clippy allowances stay upstream's until
  a change replaces them.
- The `drop` list is named, with why. No source file is silently left.
- The manifest is reviewed at `s0` before any code moves. The inventory
  outranks the plan.

## Deep Research — the loop

| Piece | Source | Size | Stance | Destination |
|---|---|---|---:|---|
| The loop | `svrn/crates/sovereign-core/src/deep_research/` | 26,227 (15,042 product, 11,185 tests) | **lift** | `dr-core` |
| HTTP job surface | `svrn/crates/sovereign-daemon/src/research_http.rs` | 651 (632) | adapt | `dr-serve` |
| CLI verb | `svrn/crates/sovereign-cli/src/deep_research_cmd.rs` | 751 (710) | adapt | `dr-cli` |
| Wire types | `shared/crates/sovereign-contracts/src/daemon_wire/research.rs` | 294 | adapt | `dr-wire` |
| The spec / spine / demo record | `svrn/docs/specs/DEEP_RESEARCH.md`, `research/deep-research/SPINE.md`, `research/deep-research/demo/README.md` | docs | lift | `docs/` |
| `runtime::grounding`, `number_words`, `quote_surface` | `sovereign-core` | the gate slices | **lift** | `dr-core` |
| `setup_config` | `sovereign-core` | — | **replace** | `HostConfig` (`dr-live`) |
| `InferenceProvider`, `types`, `egress`, `Custody` | `sovereign-core` | — | lift/adapt | `dr-core`, `dr-live` |
| `oicp::ShardingPrivacy` | `sovereign-core` | — | keep local-only; drop the mesh | `dr-core` (a flag) |
| `corpus-index` | `shared/crates/corpus-index` | 16,129 product | **drop the fork**; use the U protocol | `corpus-protocol` client |
| `corpus-engine`, `sovereign-recipes` | `ingest/crates/...` | — | drop; the U's | — |
| `corpus-engine-atlas-reader`, `understanding-vocab` | `shared/crates/...` | — | drop; the U's | — |
| `corpus-engine-yield`, `corpus-engine-scip` | `ingest/crates/...` | — | drop | — |
| `sovereign-tools-base` | `shared/crates/...` | — | adapt | `dr-live` (search/extract) |
| `oicp-client` | `shared/crates/...` | — | adapt | `dr-live` (model client) |
| `host-kit` | `shared/crates/...` | — | adapt | `dr-serve` (lock/jobs/loopback) |
| `kernel-types` | `shared/crates/...` | — | adapt | `dr-core` (verdicts/Custody) |
| `quote-align` | `shared/crates/...` | — | adapt | `dr-core` |
| `pdf-extract` | crates.io | — | keep | `u-source` / `dr-live` |
| The gym/mock deck | the product build | — | feature-gate for tests | `dr-core` tests |

The old `corpus-index` fork is the bootstrap only if the U protocol is not
ready; the campaign's default is the protocol, not a second index.

## Understanding — the language, stores, source and passes

| Unit | Source | Size | Stance | Destination |
|---|---|---|---:|---|
| Ontology/vocab | `shared/crates/understanding-vocab/src/{ontology,atoms,edges,stable_key,skeleton,read,source}` | 8,284 | **lift** | `u-core` |
| Recipe block + ontology | `corpus-engine/src/recipe_ontology` (1,748), `recipe.rs` core, `recipe_parsing` (518), `recipe_install` (571), `recipe_documents` (433), `recipe_source` (66) | ~7,200 | lift/adapt; the extractor/acquirer configs split to packs | `u-core` |
| Ontology validation | `enrichment/ontology` (`validate`, `validate_layer`, `validate_derived`) | 1,977 | lift | `u-core` |
| The reader | `enrichment/pipeline/document_read` | 6,274 | **lift** | `u-core` |
| The typed records | `enrichment/atlas/resolution_derived` (5,011), `resolution_records` (2,756), `resolution_identity` (565), `resolution_documents` (616), `resolution_placement` (188), `resolution_sources` (677), `resolution_ontology` (1,039), `resolve_records` (1,064), `resolution.rs` | ~15,000 | **lift** | `u-core` |
| The pass contract | `engine::pass`, `enrichment/pass`, `state`, `checkpoint` | — | lift | `u-core` |
| The typed query | `understanding-atlas/atlas_traversal/{typed,typed_check,typed_match,typed_group,typed_prompt}` | ~4,000 | lift | `u-core` |
| The brief/engine/classifier | `atlas_traversal/{brief,engine,classifier}` | ~2,700 | adapt; the analysis app | `p3-analysis` |
| Record read types | `corpus-engine-atlas-reader/src/records.rs` | 342 | lift | `u-core` |
| Record/read store | `corpus-engine-atlas-reader` (governance/inventory/context/summary) | 20,731 | adapt | `u-read` + `p3-analysis` |
| Index/search store | `shared/crates/corpus-index` | 18,942 / 16,129 | adapt | `u-index` (the `IndexStore` port) |
| Pipeline orchestration | `corpus-engine/src/engine` | 11,463 | lift/adapt | `u-core` (ingest/open/search/snapshot) + `u-serve` |
| Chunkers | `corpus-engine/src/chunkers` | 2,647 | lift the simple; the semantic/threaded/portal are strategies | `u-core` + `p1-passes` |
| Filters | `corpus-engine/src/filters` | 1,720 | lift the simple; ranking is a strategy | `u-core` + `p1-passes` |
| Snapshot/prebuilt/registry | `snapshot.rs` (1,559), `snapshot_compat` (745), `snapshot_restore` (312), `registry.rs` (970) | 3,586 | lift/adapt | `u-core` + `u-serve` |
| Acquirers | `corpus-engine/src/acquirers` | 2,305 | adapt | `u-source` |
| Extractors | `corpus-engine/src/extractors` | 17,286 | adapt (Content Extraction; shared with DR) | `u-source` |
| The passes | `enrichment/field_engine`/`field_atoms`/`skeleton_parse`/`entity_extraction`/`tiered`/`domains/`/`clustering`/`fault_lines`/`chunk_ner`/`sep`/`filter`/`alignment`/`asker`/`tokens`; `enrichment/pipeline` (35,032); old `atlas` (48,042); `investigation` (3,441); `code_intel` (2,282) | the ball of wax | lift the **first pass**; the rest are pass packs | `u-pass-*` + `p1-passes` |
| Analysis | `atlas/analysis/{tensions,configuration,gaps,starter_questions,tension_policy}` | — | adapt | `p3-analysis` |
| Edit/build | `sovereign-enrichment-build` | 15,556 | adapt | `u3` (the build) + `u-serve` |
| Admin/CLI | `sovereign-pipeline` (42,894 / 37,526 / 5,368) | — | adapt the `corpus/enrich/atlas/recipe` verbs | `u-cli` |
| Authoring/bench | `sovereign-recipe-author` (6,826), `sovereign-authoring-harness` (1,044), `testing` (1,760), `harness` (1,541) | — | adapt; the studio | `p2-authoring` |
| Code intelligence | `corpus-engine-scip` | 13,381 / 9,626 | adapt or drop | `p4` / drop |
| Update/sharding/notes/alignment/PII/asset | `update` (3,014), `sharding.rs` (2,669), `notes_sync` (460), `canonical_sync` (303), `alignment_projector` (634), `pii.rs` (509), `asset_store` (599) | — | adapt or drop | `p4` / drop |
| The tests | `corpus-engine/tests/main/{ontology_*,typed_answer_graph,...}`, `understanding-atlas/atlas_traversal/tests/...`, the census | — | **lift** | the owning crate |

The U core target is ~30k product; the stores ~35k; the source ~20k; the
first pass is the thin one, not the whole ball of wax. The rest of the
passes, authoring and analysis are P8 (`p1`–`p4`), not the core.

## The protocol — the seam

| Piece | Source | Stance | Destination |
|---|---|---|---|
| The research wire | `shared/crates/sovereign-contracts/src/daemon_wire/research.rs` (294) | adapt | `dr-wire` |
| The corpus types | `understanding-vocab`, `atlas-reader/records`, the contracts | lift the types (the shared language) | `corpus-protocol` |
| The read surface, the version, the refusals | new | **generate** (~1–2k) | `corpus-protocol` |

The admin (build/enrich/snapshot/install) is U's CLI, not the protocol.
The DR's `ResearchPort` is internal; its live corpus adapter is the
protocol client.

## The new (generative) code

- the campaign gates/`xtask` (~2–3k);
- the protocol seam (~1–2k);
- the host config/`doctor`/setup (~1–1.5k);
- the three model roles split (~1k);
- the plugin test, the demos and the adapter seams (~3–5k);
- the thin U service and the DR page (~3–5k).

Total ~10–15k, against ~60–80k lifted. The campaign's level of effort
counts the port/adapt rows, not the copied line count.

## The landing order

1. The protocol types (the shared language; the seam).
2. The DR loop fork, its tests, the host and the three roles.
3. The U core lift (ontology, records, reader, pass, query, recipe,
   snapshot), its tests.
4. The stores (`u-index`, `u-read`).
5. The source/content (`u-source`).
6. The first pass (`u-pass-*`).
7. The service/live port.
8. The golden and the freeze.
9. The periphery (P8).

The port rows are ~40–60; the seam/gate rows ~20–30; the measurement rows
~10–15; the review/operator rows ~10–15. The exact count is the `s0`
per-file list.

## The gates

- **The port gate:** every source file has its `ported from` line, its
  manifest row and its `scripts/ports.py` pair; the `drop` list is named.
- **The behaviour conformance:** the inherited tests pass unchanged in the
  new crate; a change is a later row.
- **The roles/names/no-link:** the lifted code names no product, no
  downstream repository, no harness; the roles hold.
- **The change gate:** the port is a **Fill** (no new core type); a seam
  that changes behaviour is a **Law/Addition/Alteration** the operator
  ratifies.
- **The license:** the source commit, the campaign's license, the upstream
  fixes and the divergence are recorded.

## The exact list (`s0`)

`s0-repo` turns this map into the per-file table: source path →
destination crate → stance → tests → notes. The operator reviews it
before `s1` moves any code. The table is the campaign's inventory; it
outranks the plan.
