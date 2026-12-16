# The live inventory (L0) — the exact live/drop table

**L0, 2026-10-21; closed 2026-10-21.** Source: commonwealth-ai
`4b029d3d0`. The plan is `docs/LIFT_PLAN.md`; the map is
`docs/PORT_INVENTORY.md`. The operator agreed to the seven decisions and
the code-intel extension; L1 begins.

The counts are all lines (`wc`); the product/test split is the map's.
The live slice is ~130–160k product; the full engine (with authoring,
code intel, update/sharding/notes and the old generations) is ~245k.

## 1. The live slice

| Unit | Source | Lines | Stance | Tests |
|---|---|---:|---|---|
| Corpus index / read | `shared/crates/corpus-index/src/{index/*,corpus.rs,types.rs,source.rs,recipe.rs,host.rs,embed_fn.rs,embed_http.rs,fs_source*,freshness.rs,stream_axes.rs,v1_models.rs,error.rs,prompt.rs,enrichment_state*}` | 18,942 (16,129 product, 2,813 tests) | lift/adapt | `index/tests/*`, `enrichment_state/tests`, `fs_source/tests`, `evidence_reds`; the text/readiness/rows/read/search |
| Engine | `corpus-engine/src/engine/` (19: `ingest*`, `pass`, `reindex`, `status`, `cancel`, `install_prep`, `document_ledger`, `article_stats`, `expand`, `yield_gate`; `daemon_port`/`atlas_port`/`tool_ports` adapt) | 11,463 | lift/adapt | the inline tests; `reindex_tests` |
| Recipe / registry / snapshot | `recipe.rs` (3,918), `recipe_parsing` (518), `recipe_install` (571), `recipe_documents` (433), `recipe_source` (100), `recipe_schema` (24), `recipe_corpus_fields`, `recipe_tester`/`templates`, `recipe_ontology` (2,086), `registry.rs` (970), `snapshot.rs` (1,559), `snapshot_compat` (745), `snapshot_meta` (90), `snapshot_restore` (312) | ~13,000 | lift/adapt | `recipe_*_tests`, `snapshot_restore_e2e`, the registry tests; the extractor/acquirer configs split to packs |
| Chunkers | `chunkers/` (9) | 2,647 | lift the simple (fixed/paragraph/passthrough/sectioned/sentence); semantic/threaded/portal are pass packs | the inline tests |
| Filters | `filters/` (7) | 1,720 | lift the simple; ranking is a pass pack | the inline tests |
| Acquisition | `acquirers/` (10) | 2,305 | adapt (Source Packs) | `http_api_pagination_e2e`, the inline tests |
| Extraction | `extractors/` (34) | 17,286 | adapt (Content Extraction; shared with DR) | `parquet_ingest_e2e`, `chatgpt_real_export`, the inline tests |
| Vocabulary | `understanding-vocab/src/` (22: `ontology/`, `atoms*`, `edges`, `stable_key`, `skeleton`, `read`, `source`-side, `lib`) | 8,284 | lift | the ontology/atoms tests |
| Typed query | `understanding-atlas/src/atlas_traversal/{typed*,spans}` | ~2,540 | lift | `tests/{typed,typed_ledger,typed_prompt}` |
| Record read | `corpus-engine-atlas-reader/src/{records.rs,store.rs,opener.rs,field_model.rs,resolve.rs,evidence_site.rs,citation.rs,question_kind.rs,projection.rs,raw.rs,schema_report.rs,section_cache.rs,ann_store.rs,linalg.rs,provider.rs,ports*}` | 20,731 (the read/store part; the governance/context/summary/wiki/ann/raptor are p3) | adapt (Record/Read Store) | `records_tests`, the store/read tests |
| Reader | `enrichment/pipeline/document_read/` (26) | 6,289 | lift | the `document_read` tests |
| Ontology validation | `enrichment/ontology/` (5) | 1,977 | lift | `validate_layer_tests` |
| Pass contract | `enrichment/pass.rs` (547), `checkpoint.rs` (187), `state.rs` (7), `engine/pass.rs` (159) | 900 | lift | the inline tests |
| Typed records / RESOLVE | `enrichment/atlas/{resolution.rs,resolution_derived/*,resolution_records/*,resolution_identity/*,resolution_documents.rs,resolution_placement.rs,resolution_sources/*,resolution_ontology.rs,resolve_records.rs,resolve_records/*}` | ~15,000 | lift | the resolution tests |
| Atlas store/writer | `enrichment/atlas/{store/*,writer.rs,ingestion.rs,seed_population.rs,typed_extension.rs}` | ~3,000 | adapt (the record store) | the atlas store tests |
| First pass | `enrichment/atlas/{doc_to_atoms.rs,ingestion.rs,seed_population.rs,typed_extension.rs}` + `resolve_records` + the reader (the **AtlasPass**); the `field_engine`/`field_atoms`/`skeleton_parse`/`entity_extraction`/`tiered`/`domains/`/`clustering`/`fault_lines`/`chunk_ner`/`sep`/`filter`/`alignment`/`asker`/`tokens` (the **FieldModelPass**, fallback) | the pass slice ~10–20k | lift the first pass; the rest are pass packs | the pass tests |
| Build/resolve | `sovereign-enrichment-build/src/{atlas_resolve*,resolve_statements,extract/*,inference_client/*,build/*,corpus_io,pipeline_map,pipeline_resolve,source_loader,window_manifest,schema_review,seed_cmd}` | 15,556 (the build part; the `atlas_tensions*`/gaps/configuration are p3) | adapt | `layer_contract_tests`, `integration_tests`, `atlas_resolve*_tests` |
| Evidence | `shared/crates/quote-align/src/*` (2,336); `shared/crates/oicp-types/src/{evidence,verify}.rs` (681); `svrn/crates/sovereign-core/src/{quote_verification.rs,runtime/evidence.rs,runtime/quote_surface.rs,runtime/grounding/*}`; `svrn/crates/sovereign-daemon/src/{routes_oicp_verify.rs,routes_oicp_align.rs,oicp_evidence.rs}`; `svrn/crates/sovereign-cli/src/verify_cmd.rs` | ~12–15k | lift/adapt (the Evidence) | `golden_align`, `oicp_verify_e2e`, `oicp_align_e2e`, `oicp_evidence_e2e`, the grounding tests |
| The ask/witness | the `svrn` `ask` path (the zoracite `Witness`); exact files at the L0 review | ~? | lift/adapt | the `ask`/witness tests |
| The DR | `sovereign-core/src/deep_research/` (18 files, 26,227); `research_http.rs` (478), `deep_research_cmd.rs` (558), `daemon_wire/research.rs` (168); the reached gate/custody/search/model slices | 26,227 + the surfaces | lift; the gate/quote-align to the Evidence | the loop's 11,185 tests |
| The service | a new `corpus-serve`/`evidence-serve`; the existing `svrn` OICP as prior art | 2–5k | new seam | the line conformance |

## 2. The drop

- **Authoring / CLI**: `sovereign-pipeline` 45,451; `sovereign-recipe-author`
  6,826; `sovereign-authoring-harness` 1,044; `testing` 1,760; `harness`
  1,541.
- **Code intelligence**: `corpus-engine-scip` 13,381 (lifted whole
  2026-12-04, operator: "Fork"; §5).
- **Update / sharding / notes / alignment / PII / asset**: `update` 3,014;
  `sharding.rs` 2,669; `notes_sync` 460; `canonical_sync` 303;
  `alignment_projector` 634; `pii.rs` 509; `asset_store` 599.
- **Old generations**: the v2 `pipeline/` 35k (the 7-phase field model;
  the first pass uses the AtlasPass/FieldModelPass, not the whole);
  the old `atlas/analysis` 48k (tensions/gaps/configuration are p3
  apps); `investigation` 3,441; `code_intel` 2,282 (lifted 2026-12-04,
  operator: "Fork"; §5); the `domains/`;
  `reconciliation`/`chunk_ner`/`entity_extraction` beyond the first
  pass; `wiki_store`/`cross_corpus`/`summary`/`context`/`migrate_ids`/
  `schema_validation`/`vital_tier`; the `meta_atlas` old.
- **The corpus-index `ingest_port/`** (the old daemon/double contract):
  drop/replace with the new line/store ports.
- **The gym/mock deck** from the product build; feature-gate for tests.
- **The `sovereign-tools-base`, `oicp-client`, `host-kit`, `kernel-types`**
  are for the DR/line: lift the slices, not the crates.

The full 245k is the live + the drop; the drop is ~80–100k. The live is
the use cases; the drop is the authoring, code, update and the old
generations.

## 3. The line

The line is the **service/protocol**, not the internal core:

- **U corpus protocol**: reads (search, text/span, documents, records/
  atoms, scope, name/digest) + the **library scope** (install, progress,
  publish). The DR's read-only scope and the zoracite library scope are
  grants.
- **Evidence protocol**: `verify`, `align`, `write`, `capabilities`; the
  verifier identity, the library digest, the scope/span, the verdicts,
  the alignment, the reading.
- **The service**: `corpus-serve`/`evidence-serve`; the existing `svrn`
  OICP is the prior art.
- **The clients**: the DR (`dr-live`), zoracite (`zoracite-adapter-u`/
  `-evidence`); the fake/replay.

## 4. The decisions (agreed 2026-10-21)

1. **First pass: `AtlasPass`.** The typed/ontology path; the
   `FieldModelPass` is a pass pack; the thin `DocumentPass` is the fixture.
   L1 measures the AtlasPass's dependency closure; the FieldModelPass is
   the fallback only if the closure cannot be cut. (Step one, port-diffs,
   2026-10-22: the FieldModelPass and TieredPass packs are lifted whole.
   The pass registry knows upstream's four passes, so recipe.rs's load-time
   type/domain guards run verbatim. `provider_inference`, `chunk_ner*`,
   `code_intel` and `governance` stay cut. `code_intel` was lifted
   2026-12-04, §5.)
2. **Atlas reader: read/store live; analysis `p3`/drop.** The
   `records`/`store`/`opener`/`resolve`/`citation`/`projection`/`raw`/
   `section_cache`/`ports` are live; the `ann_store`/`linalg`/`provider`
   stay with the read/search; the governance/inventory/context/summary/
   wiki/cross-corpus/raptor are `p3`/drop; `wiki_store` is a source pack.
3. **Old v2 pipeline / old atlas analysis: drop/p3.** The `pipelines/`
   seven-phase generation is dropped; the old `atlas/analysis` is `p3`;
   the `document_read` and the typed records are live.
4. **Build/resolve/inference live; analysis `p3`.** The
   `atlas_resolve*`/`resolve_statements`/`extract`/`inference_client`/
   `corpus_io`/`pipeline_map`/`pipeline_resolve`/`source_loader`/
   `window_manifest`/`schema_review`/`seed_cmd` are live; the
   `atlas_tensions*`/`atlas_gaps`/`atlas_configuration` are `p3`.
5. **Ask/witness: the Evidence, not the core.** The `write` is the
   Evidence service; the exact `svrn` ask path is named at L1; the
   zoracite `Witness` is the second user; a small `write` over the line's
   corpus + the model if the old ask cannot be lifted cleanly.
6. **`corpus-index` `ingest_port`: kept** (reversed by the operator
   2026-10-22; it read "drop/replace with the line's `corpus-serve` and the
   `IndexStore`/library ports"). Every svrn route zoracite and the DR call
   reaches the corpus through `IngestPort` and `CorpusEngine`'s impl of it,
   so step one (`LIFT_PLAN.md` §0) restores both, with their tests. The
   replacement by a protocol and store ports is step two.
7. **Recipe extractor/acquirer configs: split to packs.** The core recipe
   stays; the format/source families are pack configs; the source packs
   own them.

## 5. The code-intel extension (planned as E1; forked 2026-12-04)

The old `corpus-engine-scip` (13,381 / 9,626 product) and
`enrichment/code_intel` (2,282) are **not lifted**. Code is another
domain; it is a client/extension of the line, reimagined on the live
ontology v1:

- **Source/extractor**: the SCIP graph + code files as a `Source`/
  `Extractor` pack; the code corpus is a library.
- **Pass**: a thin `EnrichmentPass` writes the code typed records/edges —
  symbol, definition, reference, call — with file/line provenance; the
  code types are ontology data, not core types.
- **Query/analysis**: the live typed records/edges/atoms; a `p3` code app
  for the graph analysis.
- **Line**: the U protocol's library/text/scope/documents/records/atoms
  carries it; no core change; the plugin test.
- **Size**: ~5–10k later (the SCIP extractor + the thin pass + the
  ontology + the app), after L5; not the old 13k vertical.

**Moved forward, 2026-11-07 (operator; `docs/OPEN_LAYERS.md` §10.1).** The
tree-sitter extraction route alone, `extractors/code` and its symbol
queries, is lifted now, behind corpus-engine's `code` feature, with C and C++
grammars added, so `[extract] type = "code"` installs one document per
symbol. The SCIP graph, the pass, the code walk and the watcher above are
still E1 and not lifted.

**Forked, 2026-12-04 (operator: "Fork").** The rewrite above is reversed:
the code intelligence is lifted as upstream has it, not reimagined.
`corpus-engine-scip` is lifted whole from `4b029d3d0` into
`crates/corpus-engine-scip`, its own workspace crate (a live crate, like
corpus-index, so not in `quality/ROLES.toml`), with its 145 unit tests and
`tests/export_stamp.rs` (`#[ignore]`d upstream: it runs scip-python from
PATH). `enrichment/code_intel` is lifted whole into corpus-engine with
its inline tests: `mod` and `store` compile always, as upstream has them;
`scip_source`, `pass` and `error::from_scip` sit behind `code` (upstream's
`treesitter`), which now pulls in `corpus-engine-scip`. Not lifted: the
consumers outside the engine (the daemon, CLI, desktop, `code/crates/*`),
the watcher (`update::watch::CodeWatcher`) and the code walk
(`atlas::strategies::code_walk`, which reads code_intel's cache). Their
`treesitter` arms stay uncompiled.

The first edit past upstream (operator, 2026-12-04: "Yes"): `scip_export`
gains a sixth exporter, `scip-clang`, for C and C++. It needs a
`compile_commands.json` at the repo root or under `build/`, and with none
the language is reported skipped with that reason.
`examples/export_live.rs` runs `ScipGraph::export_to_live` from the
command line. The second edit past upstream, also 2026-12-04, is
`cxx_names`. It names scip-clang's symbols by the SCIP grammar: the plain
identifier, with a macro's name read from the source. Symbols that have
no name in the source, and rows in generated `build/` files, are left out.
The count is recorded in `scip_meta.last_export_omissions`. The other
exporters' global symbols are named as upstream names them. The third
edit applies to every exporter, and `source_text` reads the source for
it. A local (`local N`) is named by its definition token, or by its token
at the reference when it has no definition in the document. A symbol with
no definition occurrence in its document is left out and counted, where
upstream stored it at (0, 0). In the fourth edit, a scip-python module is
named by the last part of its dotted path, and its row is kept only where
that name is written on its definition line. A local declared inside a
macro's expansion is named where it is used, not by the macro. The fifth
edit handles a scip-python fault: scip-python 0.6.8 writes one symbol for
several names in an import list or attribute chain. A reference whose
source names a different function, term or type is left out and counted
as `scip-python-wrong-symbol`.

The sixth edit adds several configurations (operator: option A). Every
`compile_commands.json` at the root, in `build/` or in `build-*/` is a
configuration of the code. The C/C++ exporter runs once per configuration,
and the rows are merged: one symbol per (file, line, name) and one
reference per (file, span, caller, callee). A scip-clang local is
qualified by its definition position and name, the same in every
configuration. `file_coverage(file_path, configuration)` records which
configurations compiled each file; `scip_meta.configurations` and
`uncovered_files` record the configurations and the tracked files none
compiled.

The seventh edit fixes how a reference finds its caller (Test B run 1's
defect classes 2 to 5). Upstream treated a definition without an
`enclosing_range` as 50 lines long. scip-clang 0.4.3 writes no
`enclosing_range`, so a reference deeper than 50 lines into a C or C++
function had no caller and was dropped. A parameter, a field or an
implicit destructor also became the caller of the 50 lines after it; in
Python that made `(self)` the caller of `self.method()`. Now a definition
without an extent is no caller, for every exporter. A C or C++
definition's extent is read from the source by `source_text::extent`:
a body to its closing brace, an initializer to its `;`. An implicit member
(at its class's name) and a definition at a macro get no extent. A file
(scip-clang's `<file>/…/`) and a scip-python module enclose their whole
document, so a prototype in a header is a reference from its file. A
reference with no caller is counted for every exporter. A reference to a
virtual method also gets a `dynamic` row to each override (scip-clang's
`is_implementation`), unless it is qualified by its class. Class 1 (calls
to a C API declared in an `extern "C"` block) is scip-clang's: 0.4.3 writes
no symbol for a declaration inside a linkage block (upstream issue #544,
unmerged fix #548), so those references are not in the index at all.

The eighth edit follows Test B run 2. Inside a template, scip-clang writes
a call whose overload is not resolved there as a reference to each
overload, all at one span; the configuration merge kept one. Now every
callee one configuration names at a span stands, and another
configuration's copies collapse onto them in order. A
`std::make_unique<T>(args)` or `std::make_shared<T>(args)` constructs T
inside the standard library's template, which scip-clang does not index;
the reference to T gets a direct row to the one written constructor of T
whose parameters admit the argument count, read from the source
(`source_text::parameters`, `template_call_arguments`). With several, none
is guessed and the reference is counted
(`forwarded-constructor-ambiguous`). scip-clang runs with
`--show-compiler-diagnostics`: a TU stopped by a fatal error (a header not
found) is indexed only up to where it stopped, and scip-clang still counts
it as indexed, so each configuration's coverage records its fatal errors,
its compiler errors and the headers not found.

The ninth edit follows Test B run 3. scip-clang names a `static` function
or variable as it names an external one, so two files' distinct `static
foo` shared one symbol. Such a definition is now qualified by its file
(`` `<file>/path`/foo(hash). ``), and a reference names the internal definition its
own file or an included header holds; with none visible, the external
definition. Where scip-clang wrote several overloads at one call it did not
resolve, each row's `ref_kind` is `candidate` (`CallKind::Candidate`). The
rule: an overload's references are its direct rows, and its candidate rows
are calls that may reach it. A driver error (a target option the CPU
refuses) is counted as fatal: scip-clang writes that TU an empty index.

The tenth edit follows Test B run 4. The file qualification is written in
the SCIP grammar, as scip-clang writes its own file-scope names
(`` `<file>/path`/foo(hash). ``), so a reader classifying by the
descriptor (`descriptor::descriptor_kind`, `leaf_name`) still reads a
function; the suffix form ended in the path. And the configuration merge
tells a callee a stored symbol names by that name: when one
configuration's types resolve a call to one overload and another's to a
second, both rows stand. A callee no stored row names still collapses onto
the earlier configuration's row at its span.

## 6. The gate

## 5. The gate

- The operator agreed to the live/drop table, the seven decisions and the
  code-intel extension.
- L1 is the lift: the live units, their tests, the service skeleton; the
  inherited tests pass; the sizes.
- The line, the DR, the zoracite and the first flow follow (L2–L5).
- The code-intel extension is E1, after L5; the 30k core extraction is L6;
  the eutropia queue is deferred.
- **Inherited red**: an inherited test that fails at the source commit is
  ignored beside itself, with the reason. The fix is upstream's; the port
  takes it later as its own row.
  - `sovereign-core`
    `quote_verification::tests::every_stretch_of_a_source_is_located_where_it_stands`.
    Running `cargo test -p sovereign-core --lib every_stretch_of_a_source`
    in commonwealth-ai@4b029d3d0 misses the same 26 stretches as the port.
    The keep rules reject them under `align.toml`'s first settings, which
    are unfitted (ADDRESSED_TEXT §5.3 step 4). The test (be6f963ea)
    predates the aligner changes up to 4c3ada613.
  - `ceek-serve` (from upstream `sovereign-daemon`)
    `oicp_sentences_e2e::a_corpus_removed_while_it_embeds_stops_and_the_next_goes`:
    a race in the test, not in the port. The sentence-index worker is
    byte-identical to upstream; traced on the port, the removed corpus embeds
    the one batch in flight and stops, which is what the test is named for.
    The test's `WordHash::worker_batches` also counts the corpus behind it,
    whose batches start before the 5 ms poll sees the queue change, so the
    count depends on scheduling (2 of 3 runs counted 2-5 batches). Not run
    at the source commit, so "fails upstream" is inferred, not observed. The
    fix (count the removed corpus's batches only) is step two's.
