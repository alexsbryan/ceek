# Enrichment (ceek-enrich)

Enrichment is an optional pass that runs after indexing. It reads a corpus
against an ontology, declared in the recipe's `[enrichment.ontology]`, and
writes typed records that search results and reports can cite.

It needs both model routes: `install` uses the embeddings route, and the
atlas pass uses the chat route.

## A typical run

```sh
cargo build -p ceek-enrich
ceek-enrich validate recipe.toml
ceek-enrich install recipe.toml --embed-model qwen3-embedding-0.6b
ceek-enrich init <corpus> --from-corpus <corpus>
ceek-enrich extract <corpus> --full
ceek-enrich resolve <corpus>
ceek-enrich build <corpus>
```

`ceek-enrich` is the engine's name in a source build. The release `ceek`
takes the same verbs: type `ceek` where this page says `ceek-enrich`, and
skip the build.

A document whose metadata carries `voice = "paratext"` (a contents page, a
list of figures, the references, an index) is not the work's text. `init`
carries the voice onto its section; `extract` skips that section unread, and
`resolve` drops it from a cache read before the source said so, which needs
no re-read. The source declares the voice: a converter reads it from the
document's own structure (a PDF's outline), not from the page's words.

## The verbs

| Verb | What it does |
|---|---|
| `validate <recipe.toml>` | Check the recipe offline, print errors/warnings/derived facets, exit 1 on errors (`--offline` is also accepted) |
| `install <recipe.toml> --embed-model <stem>` | Register a recipe and ingest its corpus |
| `init <corpus> --from-corpus <id>` | Write the chapter manifest and `config.json` |
| `extract <corpus> --full` | Run the extraction pass over the corpus. A declared ontology's windows are read `SOVEREIGN_WINDOW_IN_FLIGHT` at once (default 8); the answer store, checkpoint, run file and chapter manifest are written in chapter order, byte for byte what a run at 1 writes. A chapter's answers reach the store in its turn, so a run killed mid-flight keeps no answer of a chapter it did not checkpoint |
| `extract <corpus> --chapters <id,...>` / `--retry-failed [--terse]` | Read only the named chapters, or the failed ones of the latest run file, and merge them into the Phase 1 cache in place of their old entries |
| `miniature <corpus> --chapters <id,...>` | Read a window sample exactly as `extract` would (the configured daemon, `--asker`, the window settings and count in flight in the environment) in a scratch copy of the store (`--scratch <dir>`, removed unless `--keep`; the store itself is not written). Prints `cec-miniature/1`: each document not judged and why (a failed chapter's documents included), refusals by reason, statements refused for a missing required field by kind and field, calls, tokens and cost (only as the daemon's responses state it, `usage.estimated_cost` or `usage.cost`) in all and per call, and a projection of calls, cost and wall time to the whole chapter manifest. Exits 1 when any document is unjudged: no sealed hosted run starts until its miniature is clean |
| `resolve <corpus>` | Resolve the extracted records; `--no-reader` resolves with no reader's claims (the documents' fields, declared tables and rules make the graph), where no extraction ran |
| `build <corpus>` | Run the build steps. `--full`, `--skip <step>` and `--dry-run` are available. |
| `rebuild <corpus>` | Delete the index and rebuild it from the layers |
| `refresh <corpus \| recipe.toml> --embed-model <stem>` | Pull the source again into `<indexes>/_refresh/<id>` and swap the build in for the corpus (its dir, partitions and fetch journal); a failed pull leaves the corpus as it was. `install` on an installed corpus resumes its journal and appends, so it is not a refresh |
| `publish <corpus> --out <dir>` | Publish the open layers, card, recipe and manifest |
| `export-layers <corpus>` | Write an old index's chunks and vectors as the open layers |
| `ontology export` / `ontology restore` | Write the atlas as a family of files, or rebuild it from one |
| `ontology ground <corpus> "<question>" [--kind <kind>] [--json]` | Run the atlas's declared grounding walk and resolve its evidence; show seeds, hops, quotes, installed chunk ids, budgets and degradations |
| `ontology bundle <corpus> <record> [--json]` | One record's evidence as the graph holds it: each claim about it numbered with its quote, document, voice and reader; the declared kinds no claim states; each table relation naming it, with what the read says of it; its tensions |
| `ontology prompts <corpus> [--candidate <id>]...` | The prompts this corpus's pipeline sends a model, as JSON: which frame steps run, the naming and conflict-classifier prompts; with `--candidate`, the exact classifier prompt for each tension candidate. No model call |
| `footprint <corpus>` | Report the bytes the corpus keeps, by part |
| `lean-gate` | Build the lean fixture and check its caps and recall floor |

Run `ceek-enrich --help` for the full usage text. With no arguments it
prints the first-run guide.

## Trial installs and separate embedding services

To ingest a small source selection, give the trial recipe its own corpus id,
then select exact source ids/URLs or exact Parquet labels:

```sh
ceek-enrich install trial.toml --embed-model qwen3-embedding-0.6b \
  --embed-base-url http://127.0.0.1:8082 --only <doc_id> --only <another_id>
ceek-enrich install another-trial.toml --embed-model qwen3-embedding-0.6b \
  --embed-base-url http://127.0.0.1:8082 --only-label "An exact label"
ceek-enrich init <trial> --from-corpus <trial> \
  --embed-base-url http://127.0.0.1:8082
```

Both selectors are repeatable and combine by union. `--only-label` requires
the Parquet extractor's `label_column`; it keeps every row with that label.
Filtering happens after extraction and before text storage/chunking. Source
text and identities are preserved; installed chunk row ids belong to the
trial index. No matches is an error. The checkpoint records its selection
in `document-scope.json`; resuming it with different selectors, or with no
selectors, refuses and names the need for a fresh corpus id. Published-layer
installs and prebuilt snapshots are complete artifacts, so selectors do not
apply to them.

`install --embed-base-url` routes the ingest's embedding calls. The same flag
on `init` writes the existing `embed_base_url` setting in `config.json` for
later phases and grounding. With no flag the existing shared endpoint is
used. These flags take a bare host URL, for example `http://127.0.0.1:8082`.

## Reader choice and framing

Validation prints the reader inferred from the declaration. An optional
`reader = "document"` or `reader = "general"` in `[enrichment.ontology]`
overrides it. `document` requires claim kinds with resolvable subjects;
validation names unsupported kinds. An explicitly selected document reader
treats declarations it ignores (such as `derive.arguments`) as errors.
`general` can also read a mixed declaration that the automatic choice refuses.

The document reader derives its framing from the existing `change.clock`:
`document_date` is a dated stream, `narrative` is one work's ordered parts,
and `none` is independent reference documents with no implied endings or
supersession. The dated prompt is unchanged; the other two re-key recorded
answers through the read contract.

## Inspecting grounding and rebuilding changed inputs

Grounding uses the existing atlas provider, classifier, navigation policy,
walk and evidence resolver. `--kind` chooses one of `thematic`, `trajectory`,
`tension`, `enumeration`, `lookup`; omitting it runs the classifier. It needs
the enrichment config and its embedding service. It loads the shared atom
bag and uses an existing ANN table when present; a missing table is reported
as a degradation. The shared loader may embed the atom bag. No chat call or
new ontology build is involved. Query and classifier inputs use their
respective embedding preparations.

Downstream build steps refuse when `config.json` disagrees with the frozen
`atlas/ontology.json`, including when a cached output exists. Run
`ceek-enrich resolve <corpus>` to apply the changed declaration first.

Cluster, name, resolve, tensions, gaps and report cache reuse now requires a
matching content fingerprint of their declared file dependencies and config,
not output existence alone. Success writes `cache/<step>.inputs`; a missing
marker or changed dependency re-runs that step. Old outputs without markers
are rebuilt once. Extract's read-contract check and backfill's existing ANN
freshness check remain their own checks. Seed/configure retain their own
driver caches.

## Askers: where the answers come from

Enrichment asks a model a question for each step that needs one. The
`--asker` flag decides who answers:

| Asker | Where the answer comes from |
|---|---|
| `daemon` (default) | The model service |
| `recorded` | The model service, but only for questions not already in the store |
| `replay` | The store alone. No model is called, and a question the store does not hold is refused. |
| `gold` | The store, as with `replay` |

Every question and answer is written to `enrichment/<corpus>/answers.jsonl`
under the data root. That file is what makes a run reproducible: replay the
store and you get the same run with no model.
