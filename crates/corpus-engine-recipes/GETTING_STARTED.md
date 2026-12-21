# Build your first recipe

A **recipe** is one TOML file that tells the corpus engine how to turn a
data source into a searchable local corpus. It declares one pipeline:

```
acquire → extract → filter → chunk → embed → index → (optional) enrich
```

You do not write code. You pick an acquirer, an extractor and a chunker from a
fixed menu, point them at your data, and run `ceek-enrich`. This guide takes you
from an idea to a queryable corpus.

Every section, key, allowed value and default is in
[`SCHEMA.md`](./SCHEMA.md), generated from the engine source. Keep it open
while you author.

---

## 0. Prerequisites

- Build the binaries: `cargo build -p ceek-enrich --bin ceek-enrich` and
  `cargo build -p ceek-serve --bin ceek-serve`.
- A model server that serves an embeddings model and a chat model on one
  OpenAI-compatible `/v1` endpoint. The binaries read its base from
  `SOVEREIGN_DAEMON_URL` (otherwise the setup config); the examples use
  `http://127.0.0.1:9741`. `ceek-enrich install` needs the embeddings route;
  the atlas pass needs the chat route.
- Your data: a URL, a HuggingFace dataset, a local file or folder, or a REST
  API.
- A data root: `SOVEREIGN_DATA_DIR` (default `~/.svrnmesh`). The engine writes
  `recipes/<id>/` and `indexes/<id>/` under it.

---

## 1. Two ways to use a recipe

| | **Local-only** (just for you) | **Contribute** (ship to everyone) |
|---|---|---|
| Where it lives | `$SOVEREIGN_DATA_DIR/recipes/<id>/recipe.toml` | `crates/corpus-engine-recipes/<id>/recipe.toml` |
| How it loads | `ceek-enrich install <path>` registers it | vendored into the binary; the registry lists it |
| Rebuild needed? | **No** — edit the file and re-install | No for you; ships on the next build |
| Published? | Never. Private to your machine. | Yes, through a pull request |

`ceek-enrich install <path-to-recipe.toml> --embed-model <stem>` reads the
`[corpus] id`, copies the recipe to `$SOVEREIGN_DATA_DIR/recipes/<id>/`, and
installs that id. A relative `[acquire] path` is resolved against the recipe's
own directory when it is registered, so a recipe and its source file can sit in
one folder and travel together.

`install` also takes an id: an installed recipe's, else a shipped one's (written,
with any source in `SOURCES` in `src/lib.rs`, to `$SOVEREIGN_DATA_DIR/recipes/<id>/`).
For a recipe the document reader reads (`[enrichment.ontology] reader =
"document"`), install goes on through `init`, `extract`, `resolve` and `ontology
export` to a graph whose answers carry citation tokens, and run again it resumes
where it stopped. It needs a reader as well as an embedder; give them as flags or
write them once in `~/.config/ceek/models.toml` (or `$CEEK_MODELS`):

```toml
[embed]
model = "qwen3-embedding-0.6b"
base_url = "http://127.0.0.1:8080"
[reader]
model = "qwen4-35b-a3b"
base_url = "http://127.0.0.1:28081"
```

`ceek-enrich install wessex-hoard-doc` then builds the shipped hoard graph.
`ceek-enrich install wessex-hoard-read` installs the same hoard already read,
from layers inside the program: no models file, no reader and no embedder
(its recipe's header says which models read it, and when). A
recipe whose source may not ship declares it as a required parameter, and
install refuses without it, naming the parameter and what it is:
`sep-consciousness-doc` takes the SEP entry as `--param source=<file>`, because
Stanford forbids redistributing SEP text.

The catalog is `crates/corpus-engine-recipes/`: `registry.toml` is the catalog,
and `RECIPES` in `src/lib.rs` ships the offline copy. The tree test there names
an id that is missing from either. A recipe with a `[prebuilt]` table restores a
snapshot whose SHA and embedding space the install checks.

---

## 2. Author the recipe

For a folder of your own files (notes, PDF, Office files, web pages, mail,
code), `ceek-enrich add <folder>` writes the recipe (`[extract] type = "files"`) and says what it
chose: see `docs/RECIPES.md`, "A folder of your own files". For anything
else, write one:

Copy the annotated template — do not write from a blank file:

```bash
mkdir -p "$SOVEREIGN_DATA_DIR/recipes/my-corpus"
cp crates/corpus-engine-recipes/_templates/annotated/recipe.toml \
   "$SOVEREIGN_DATA_DIR/recipes/my-corpus/recipe.toml"
```

Open it and fill in the four required blocks. Every option is in
[`SCHEMA.md`](./SCHEMA.md); the common shape is:

```toml
[corpus]
id   = "my-corpus"              # must match the directory name
name = "My Corpus"
description = "One sentence a stranger could understand."
license = "CC-BY-4.0"           # license of the SOURCE DATA
mesh_sharing = false            # may peers replicate this index? (respect the license)

[acquire]
type = "bulk_download"          # see SCHEMA.md → AcquirerConfig for all types
url  = "https://example.org/dump.jsonl.gz"
resume = true

[extract]
type = "jsonl"                  # match your data's format (jsonl, parquet, html, email, …)
content_field = "text"
title_field   = "title"

[chunk]
type = "paragraph"              # paragraph | sentence | fixed | passthrough
max_chars = 2048
overlap_chars = 256

[index]
fts = true
vector = true
embedding_model = "qwen-embedding-0.6b"   # the model server's embed model
embedding_dimensions = 1024
store_texts = true
```

**Picking the pieces** (full menus in `SCHEMA.md`):

- **`[acquire]`** — `bulk_download` (a URL/dump), `huggingface_dataset`,
  `local_file` (a file or folder you already have), `http_api` (paginated
  REST), `inline` (the documents are in the recipe). `web_crawl` is not in
  this build and refuses by name.
- **`[extract]`** — match your bytes: `jsonl`, `parquet`, `csv`, `html`,
  `html_sections`, `xml_sections`, `email`, `markdown`, `plaintext`, `files`
  (a folder of `.md`, `.txt` and `.pdf` files, each read by its kind),
  `mediawiki_xml`, `wikipedia_jsonl`, … Each has its own fields (e.g.
  `content_field`, `content_column`). The cut families (`code`,
  `described_asset`, `tabular_atoms`) refuse with the row that owns them.
- **`[chunk]`** — `paragraph` is the right default. Use `passthrough` to keep
  documents whole. `semantic`, `threaded_turns` and `portal_event_bullet` are
  pass packs, not in this build; they refuse by name.
- **`[[filter]]`** (optional, repeatable) — drop documents before chunking
  (`boilerplate`, `title_list`, `pageview_rank`, `knowledge_density`).
- **`[enrichment]`** (optional, advanced) — build an atlas over the corpus. An
  `[enrichment.ontology]` block selects the recipe-driven `custom_atlas`
  pipeline; leave it off for your first recipe.

---

## 3. Build the corpus

```bash
export SOVEREIGN_DAEMON_URL=http://127.0.0.1:9741
SOVEREIGN_DATA_DIR=~/corpora \
  target/debug/ceek-enrich install ./my-corpus.toml --embed-model qwen-embedding-0.6b
```

This registers the recipe and runs acquire → extract → filter → chunk → embed →
index. It prints the document, chunk and vector counts, and the footprint. The
index lands at `$SOVEREIGN_DATA_DIR/indexes/my-corpus/`. To stop after the
documents layer (useful while tuning the extractor), add `--until documents`.

The install resumes an interrupted build and reuses the embeddings layer, so a
second run embeds only text the layer does not already hold.

---

## 4. Inspect and serve it

```bash
target/debug/ceek-enrich footprint my-corpus
target/debug/ceek-serve --data-dir ~/corpora --embed-model qwen-embedding-0.6b
```

`ceek-serve` listens on `127.0.0.1:9842`. Query it with the knowledge route:

```bash
curl -s localhost:9842/v1/knowledge/search -H 'content-type: application/json' \
  -d '{"query_text": "the question your corpus answers", "corpora": ["my-corpus"], "limit": 5}'
```

`ceek-serve` also serves install and progress, recipe dry-run, stored texts,
quote align and claim verify. The `dr` binary runs deep research over an
installed corpus (see the repository README).

---

## 5. Publish and install the open layers

The corpus is open files; the index is a cache. Publish the layers, then install
them on another data root without re-embedding:

```bash
target/debug/ceek-enrich publish my-corpus --out ./my-corpus-repo
```

The publish writes `documents/`, `chunks/`, `embeddings/`, `README.md`,
`cec-manifest.json` and the optional snapshot, and prints the `[prebuilt]`
block. Append that block to a copy of the recipe, point its `[acquire]` at the
source, then:

```bash
target/debug/ceek-enrich install ./install-recipe.toml \
  --embed-model qwen-embedding-0.6b --from ./my-corpus-repo
```

The `--from` install checks the manifest's SHA and the embed space, rebuilds the
index from the layers, and makes no model call for chunks.
`scripts/capstone.py` runs this path end to end on the Federalist corpus.

---

## 6. (Optional) Enrich into an atlas

If your recipe declares `[enrichment.ontology]`, `init` selects `custom_atlas`.
Otherwise pass `--pipeline literary_atlas`; the build accepts only atlas
pipelines:

```bash
target/debug/ceek-enrich init my-corpus --from-corpus my-corpus
target/debug/ceek-enrich extract my-corpus --full --asker daemon
target/debug/ceek-enrich resolve my-corpus --asker daemon
target/debug/ceek-enrich build my-corpus --skip backfill
target/debug/ceek-enrich ontology export my-corpus
```

The pass writes the typed records to `indexes/my-corpus/atlas/`; the export
writes the open `ontology/atlas/` family beside the corpus layers. Enrichment is
model-heavy; start without it. `--skip backfill` is required on a host with no
query-side embedder.

---

## 7. Contribute it to the catalog

When a local recipe earns its keep, promote it:

1. Add `crates/corpus-engine-recipes/my-corpus/recipe.toml`.
2. Add a `[[recipes]]` entry to [`registry.toml`](./registry.toml) — copy a
   nearby entry and set `id`, `name`, `description`, `license`, the size
   estimates, and `catalog_status` (`featured` | `preview` | `hidden`).
3. Add its id to `RECIPES` in [`src/lib.rs`](./src/lib.rs); the tree test names
   the one you missed.
4. Run `cargo xtask gate` (the repository's land check) and open a pull request.

---

## Troubleshooting

- **`install` cannot embed** — the model server is not reachable at
  `SOVEREIGN_DAEMON_URL` (or the setup config), or it does not serve the
  embeddings route. `ceek-enrich` names the URL and the status.
- **An unknown variant** — a `type = "…"` value is not in the menu. Check the
  relevant enum in `SCHEMA.md` for the exact strings.
- **The build extracts 0 documents** — wrong extractor for the format, or wrong
  field names (`content_field` / `content_column`). Re-read your data's shape.
- **Chunks are huge or tiny** — tune `[chunk] max_chars` / `overlap_chars`.
- **`build` says backfill needs a query-side embedder** — pass
  `--skip backfill`; this host does not carry one.
- **The atlas is unplaced** — the pass's quotes are not exact substrings of the
  installed chunks; the export names each unplaced record. Check the family
  with `scripts/ontology_check.py <index-dir> atlas`.
