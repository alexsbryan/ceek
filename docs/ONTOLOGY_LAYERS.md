# Ontology layers — the expensive projection, published and reused

**Operator, 2026-10-28.** The corpus layers are the evidence. The ontology is
a derived estate: expensive to build, valuable to keep, and reproducible from
the evidence plus a pass. It is published as an open layer family beside the
corpus, installed without re-running the pass, and reused when the evidence
and the pass have not moved. A user who invests compute in an ontology is not
asked to throw it away to install the corpus.

The family, its key, the records store and the local install run (unit
`lean-ontology`). The capstone's ontology pass is the next act. It extends
`docs/OPEN_LAYERS.md`; the corpus layers, the index, the footprint and the
gate there are unchanged.

The decisions, all the operator's (2026-10-28):

1. The ontology is a **companion layer family**, not a fourth corpus layer.
   The corpus layers stay the evidence; the ontology is a derived estate that
   cites them.
2. One family per pass/ontology: `ontology/<name>/`. A corpus may carry
   several; the recipe names the default.
3. The family is open Parquet in the same discipline as the corpus layers:
   zstd, shards, a `cec` footer, a manifest entry with sha256/bytes/rows.
4. Every family carries an `OntologyKey`: the ontology version, the pass and
   its version, the pass config/prompt hash, the model/judge stamp, and the
   evidence's input fingerprint. Every record also carries its own
   `input_hash`.
5. An install reuses the published layer by default. It never re-runs the
   pass for a record the layer holds. A changed chunk re-evaluates only that
   chunk's records; a changed pass/model/ontology version names the rebuild,
   never silently substitutes.
6. The records store is built from the ontology layer; the search index is
   built from the corpus layers. Both are caches; deleting them and rebuilding
   from the layers reproduces them (U-5, U-13).
7. The lean cap covers the corpus evidence. The ontology layer is reported as
   its own footprint part, with its own cap only if the operator sets one.
8. The snapshot stays the optional shortcut. The open ontology layer is the
   transparent, first-class artifact.
9. The corpus manifest's `layout` stays 1. The ontology has its own layout
   version in a companion `ontologies` section; a reader refuses an unknown
   ontology layout, and a corpus reader that does not know the section still
   reads the corpus.
10. The frame act: the new layer family and the companion manifest section
    are an Addition/Architecture, approved 2026-10-28. Unit `lean-ontology`
    lands after unit 12; the capstone then includes the ontology act.

## 1. Why: the compute is the artifact

The SEP atlas is the case that forced this. The SEP corpus's per-article
ontology is the product of a long model/pass run; today it travels only inside
the `tar.zst` snapshot (`SnapshotManifest::atlas_included`). The snapshot is
opaque: a reader cannot inspect the records, a different pass cannot reuse the
atoms, and a user who built a better ontology has no open artifact to publish.

The same is true of any expensive pass: the field model, the atlas resolve, a
domain's own reader. Their output is derived, but it is not free. Treating it
as "just rebuild it" makes the compute a second-class citizen. The corpus
layers solved this for text and vectors with the embeddings cache (U-15). The
ontology layer is the same move for the pass: record the output, key it to the
exact inputs and the exact pass, publish it, and reuse it.

## 2. The shape

| Layer family | What | Store (`docs/TWO_SYSTEMS.md` §4.3) | Kept on this machine | Published |
|---|---|---|---|---|
| corpus `documents` | each document's canonical text | `CorpusStore` | always | yes |
| corpus `chunks` | each chunk's text, place and hashes | `CorpusStore` | until published | yes |
| corpus `embeddings` | one vector per distinct embedded text | `CorpusStore` | until published | yes |
| `ontology/<name>` | the pass's records, atoms and edges, keyed to the evidence | `RecordStore` | the user's choice | yes |
| index | the Lance table and its vector/keyword indexes | `IndexStore` | while served | optional snapshot |
| records store | the typed records over the ontology layer | `RecordStore` | while served | rebuilt |

The build writes the corpus layers first (acquire → documents → chunks →
embeddings), then the pass writes the ontology family, then the index and the
records store are built from the layers. The pass is the extension (U-7); the
family is what the pass produced.

## 3. The layout, version 1

Every family is Parquet, zstd, at `ontology/<name>/part-NNNNN.parquet`, with
the corpus layers' row-group and shard limits. The `cec` footer carries the
layout and the key:

```json
{"layout": 1, "layer": "ontology", "name": "atlas",
 "corpus_id": "...", "recipe_sha256": "...",
 "ontology_version": "...", "pass": "...", "pass_version": "...",
 "config_sha256": "...", "model": "...",
 "input_fingerprint": "..."}
```

One row per record, atom or edge:

| Column | Type | Source |
|---|---|---|
| `record_id` | string | the pass's stable id for the record, unique within the key |
| `record_type` | string: `atom` / `edge` / `record` | the closed set the family carries |
| `kind` | string | the ontology kind, closed by `ontology_version` |
| `ontology_version` | string | the recipe's ontology block / the pass's version |
| `doc_id` | string | the document the evidence is in; for an unplaced record of a field atlas, the article the atlas is anchored to |
| `ordinal` | int64 | the document's ordinal (the documents-layer join); 0 with no part behind it when `chunk_id` is null, so join on it only when `chunk_id` is set |
| `chunk_id` | int64, nullable | the chunk the record cites, when it cites one |
| `start_char`, `end_char` | int64, nullable | the quote's place in the document, in code points |
| `quote` | string, nullable | the cited text, when the record quotes |
| `payload` | string, Parquet JSON logical type | the typed record/atom/edge |
| `derived` | bool | `true` for a pass output; `false` only for a recorded primary |
| `provenance` | string | the pass, model, prompt and config that produced it |
| `custody` | string: `public-web` / `peer` / `personal` | the join of the inputs; absent is refused |
| `input_hash` | string, hex | BLAKE3 of the exact evidence the pass saw |
| `pass` | string | the pass id |
| `pass_version` | string | the pass version |
| `model` | string | the model/judge stamp, or `none` for a deterministic pass |
| `config_sha256` | string, hex | the pass's config, prompts and ontology block |

`input_hash` is the ontology's `embed_hash`: the BLAKE3 of the exact text and
context the pass read (the chunk text with its title, the document metadata
the pass declared). The per-record hash is what lets a changed chunk
re-evaluate only its own records.

The typed `payload` is one JSON column, like the documents layer's `metadata`.
A typed column set per ontology kind is a later layout choice; the common
columns and the citation are the public surface now.

## 4. Identity and the key

A family is identified by its name and its `OntologyKey`:

```
ontology_version
pass, pass_version
config_sha256
model
input_fingerprint
```

`input_fingerprint` is the chunks layer's content fingerprint: the set of
chunk ids and content hashes the pass read. The corpus's chunks layer carries
the fingerprint in its footer/manifest, or the build records it in the family's
footer. A record is identified by `(record_id, input_hash)` within the key.

The key answers one question: **is this layer the recorded output of this
pass over this evidence?** If yes, use it. If no, name the difference:

- **same key** → reuse; build the records store from the layer; no model or
  pass call.
- **changed chunk** → the affected records have a different `input_hash`; the
  pass evaluates only those, and the family gains a new shard.
- **changed pass, config, model or ontology version** → the layer is a
  different artifact. The old layer is still valid for its key; the user may
  keep it, publish it, or ask for the new one. The install refuses to use it
  silently.

A pass output is never silently swapped for another pass's output, and a
record's citation never points at a chunk that is not in the installed
evidence.

**A refresh keeps the families it replaces** (the operator's option (A), 2026-11-22, under rule 5; demo/findings.sh).
`ontology export` binds a family to the **source snapshot** of the documents it was exported over: the sha256 over the
current document rows (`doc_id`, `ordinal`, `text_sha256`, `source_sha256`, extractor, and the digest of the record's
metadata in canonical JSON), sorted. It is written as `ontology/<name>/source-snapshot.json`. Unlike the library
digest, a metadata-only revision changes it, and identical bytes at two revisions are two snapshots. Before the new
build is swapped in, `ceek-enrich refresh` carries the old build's archives on, then copies every family bound to the
departing snapshot, byte for byte, to `revisions/snapshots/<snapshot>/<archive>/ontology/<name>/`. `<archive>` is the
sha256 over the family's files (length-framed paths and bytes, in path order). The shards' footers hold the family's
key, so a revisited snapshot under another key, or a re-run pass with other records, is another archive. An
`archive.json` beside it records the family, key, snapshot and archive id. An identical archive is held once. One that
exists is accepted only after its record and file tree compare equal; otherwise the refresh is refused, and nothing
is replaced. A family never bound, or bound to another snapshot (a stale export), is named in the refresh's
output and not archived, so it is never labelled as the departing build. The current family, its key and its
admission are unchanged; an archive is history and nothing reads it as current.

A rule's claim, and a window reader's, carries a **pin** written when it is read (`__document_read_pin`). A rule's claim is pinned at RESOLVE, to the text the rule read. A reader's claim is pinned when its response is validated against the documents its prompt held, so a recorded or replayed read never takes the pin of a later text under the same key (a cached read stands only while the window's fingerprint, bodies included, is unchanged). The pin holds the evidence document's key, the
`text_sha256` of the canonical text it was read in, the digest of the stored record, the record's `revision` when it
has one, and the quote's `start`/`end` in code points on the canonical text when it stands there exactly once, verbatim or,
failing that, with only its whitespace folded (a reader's multi-line quote), every match counted and ambiguity refused;
`source_excerpt` then holds the text's own bytes (otherwise `range` says why there is none). A document with no canonical text gives no pin. The record bundle
(`ceek-enrich ontology bundle`) shows each current item's pin and the corpus's `source_snapshot`, and lists the record's
archived claims apart, under `history`. Each archived claim gets a status from comparing its full pin with the current
record of the same document: `needs review for current use` when they differ or the document is gone; `source
unchanged; not among the current findings` when the source is current but no current finding is the same finding;
`currency not judged` with no pin. An archived claim is left out only as an exact duplicate of a current finding. Two
findings are the same when their claim's canonical JSON is equal, with the claim id dropped, the subject and voice
compared as their records' type and name, and the evidence compared as document and passage. Content, kind,
attributes, the rule and the pin all count. Its citation opens through `GET
/oicp/v1/text/{text_sha256}` because a refresh also keeps the replaced text (OPEN_LAYERS §2). A current item whose pin
is not its document's current record is marked `pin_status: not the current source`, never shown as current unsaid.
`ceek-enrich ontology query` gives each claim a joined row cites the same `pin` and `pin_status` (`current`; `not the
current source: ...`; `currency not judged` for a claim with no pin, or when the current records cannot be read), so
the query's own response reopens its evidence and says whether it is current; no other status word is used there.

A relation a table row makes carries a pin too (the operator's act of 2026-11-24, EVIDENCE_BARS.md section 9): `__document_read_pin` is `{table, path, table_sha256, row, row_sha256}`, the table as declared and as read, the sha256 of its bytes, the row counted from 1 with the header not counted, and the sha256 of the row's content (its columns and non-empty values as canonical JSON, `resolution_tables::row_sha256`). It is current while the file at `path` hashes to `table_sha256` and holds that row (`resolution_tables::table_pin_holds`); a changed, moved or shorter table makes it `not the current source`. For the invalidation set (`ceek-enrich invalidated`) the relation stands while a row with that content still stands in the table, at any place (`table_row_stands`): a table that gained rows invalidates only the relations of rows edited or gone.

**A source of several documents** (the wiki-rev slice, oc-eaagai 2026-11-22). A Wikipedia article's sections, like
SEP's, are several documents under one `doc_id`, told apart by `ordinal` (OPEN_LAYERS §3). Hydration reads the ordinal
of each chunk from the chunks layer and makes each section its own document, with its own canonical text and record;
inside a window its key is `<doc_id>#ordinal=<n>` (`section_key`, an implementation detail of the window, never
cited). Its pin carries the source's `doc_id` and the `ordinal` apart. A chunk of such a source whose ordinal is not
known names none of its documents, so a claim read there has no pin rather than a sibling's. Currency compares content,
never place: a pin is current when exactly one current row of its `doc_id` holds its `text_sha256` and
`record_sha256`. A section that moved is then current; a row that took its place with other content is not; two rows
holding the same text and record are not judged to be the pinned one. A source of one document keeps its `doc_id` as
its key, so every corpus written before is read as it was.

**Citations** (record-bundle-v18; the slice after the maintainer check, maint-20684/RESULT.md). Each reopenable item
carries a token, in the JSON (`cite`) and in the text view a writer receives (a `cite ...` line under the item with the
full revision and `[start, end)` of `text_sha256`). The token is `cite:<corpus>:atlas:<atoms.json sha256>:<claim id>` for
a current finding: it is bound to the exact claims of that build, so after a re-RESOLVE it is refused, never re-bound.
It is `cite:<corpus>:archive:<archive id>:<claim id>` for an archived one. An item without a range says `not
reopenable`, and an item label (E1, ...) is said not to be a citation. A host reopens a token only through the bundle
JSON and `GET /oicp/v1/text` (demo/citations.sh); a cut of the view falls at a whole line, so no token is half shown.

## 5. The pass and the records store

The pass is the one extension (U-7): it registers, runs and checkpoints. The
family is its checkpoint: each finished shard is durable, and a stopped pass
resumes at its first unfinished shard rather than re-reading the evidence. The
pass's model/judge calls are the compute; the family preserves them.

The pass looks up `input_hash` before calling the model, exactly as a build
looks up `embed_hash` before calling the embedder. Identical evidence in two
documents is evaluated once. A re-chunk that keeps the same chunk text does
not re-run the pass; a fixed extractor re-evaluates only the chunks whose text
changed.

The **records store** is built from the family: the typed records, atoms and
edges the reader serves (`corpus-engine-atlas-reader`, `understanding-atlas`).
It is a cache; deleting it and rebuilding it from the family reproduces the
records (U-5). The search index is built from the corpus layers; the records
store is built from the ontology layer; neither is the truth.

## 6. Publishing and installing

The published manifest keeps the corpus's `layout` 1 and gains a companion
section:

```json
{"layout": 1, "corpus_id": "...", "recipe_sha256": "...", "text_bytes": 0,
 "chunk_text": "inline", "embed_space": {...},
 "ontologies": [
   {"name": "atlas", "layout": 1,
    "ontology_version": "...", "pass": "...", "pass_version": "...",
    "config_sha256": "...", "model": "...", "input_fingerprint": "...",
    "files": [{"path": "ontology/atlas/part-00000.parquet",
               "layer": "ontology", "sha256": "...", "bytes": 0, "rows": 0}]}
 ],
 "files": [...]}
```

A reader that does not know the `ontologies` section still reads the corpus. A
reader that does checks each family's `layout` and refuses an unknown one.

The card states the family: the pass, its version, the model/judge, the config
hash, the ontology version, the record types, the citations, and that the
records are derived. It carries `configs:` for the family's Parquet files, so
DuckDB and `datasets` can read them without CEC.

The install:

1. fetches the manifest and checks its sha256, the corpus layers and the embed
   space (the unit 11 path);
2. checks each family's `layout`, `ontology_version`, `input_fingerprint`,
   pass/config/model against the installed evidence and the recipe;
3. downloads and sha256-checks the family's files;
4. builds the records store from the family and the index from the corpus
   layers, with no model call for any chunk and no pass call for any record;
5. refuses a key mismatch, naming the family, the field that moved and the
   rebuild that would settle it. A rebuild is an explicit choice, never a
   default.

The custody check covers the records: a record's custody is the join of its
inputs. A personal or peer record refuses without the grant, exactly as a
document does (U-8, U-10).

The snapshot stays the optional shortcut. It may carry the records store (the
current `atlas_included`); the open family is the transparent version. The
install uses the open layers by default and the snapshot when the user asks for
the shortcut.

The publish's delete offer names the corpus's local chunks and embeddings
(decision 6 of `OPEN_LAYERS.md`). The local ontology family is the user's
compute; it is offered for deletion only on an explicit choice, never by
default.

## 7. The footprint and the lean cap

The ontology family is its own footprint part: `ontology layer` (and one line
per family if there are several). It is reported beside the corpus layers, not
folded into the lean cap. The lean cap is the evidence's promise; an expensive
ontology is the user's value, not a corpus regression. The operator may set a
separate cap for a family; the default build's lean cap is unchanged.

The published footprint reports the corpus layers and the ontology family
separately. The SEP atlas's size is the family's size, not the corpus's.

## 8. SEP, the expensive case

The SEP atlas becomes `ontology/sep-atlas`:

- the family's `input_fingerprint` is the SEP chunks layer's fingerprint;
- the pass/config/model are the SEP recipe's;
- the per-article records cite their article's chunks;
- the install uses the published family with no SEP pass run;
- a changed article's chunks change only that article's `input_hash`s; the
  pass re-evaluates only those records;
- the snapshot remains the shortcut, and the family is the open artifact.

The same shape serves the field model, the Federalist atlas and any domain
pass: one family per pass, one key, one cache.

## 9. The frame

The new family and the companion manifest section are an Addition/Architecture
(the operator, 2026-10-28). The corpus's layout 1 is unchanged; the ontology
family has its own layout version; a reader refuses an unknown ontology layout.
The `RecordStore`/`Read` port is the existing one; no new core type or port.
The `EnrichmentPass` contract is unchanged; the family is its recorded output.

## 10. The order of work

Unit 12 (`lean-publish-all`) stays the corpus publish/install/rebuild. The
ontology unit follows it:

| # | Unit | What | Check |
|---|---|---|---|
| 13 | `lean-ontology` | landed: the `ontology/<name>` family writer/reader, the `OntologyKey` and per-record `input_hash`, the pass's lookup/checkpoint, the records store from the family, the companion manifest/card, the install's key check and no-pass reuse, the footprint part | `ontology_layer_e2e`: a published family installs with zero pass calls; a changed chunk replaces only its records; a changed pass/ontology version refuses and names the rebuild. `ceek-enrich ontology export federalist-starter` + `scripts/ontology_check.py`: 84 records read by DuckDB and `datasets`; the placed synthetic record's citation resolves (the federalist atlas's evidence is unplaced, named) |

The capstone then adds the ontology act (§6 of the sketch): the Federalist
corpus and its family, published and installed with the compute preserved;
delete the records store and rebuild it from the family; the citation resolves;
an unknown ontology version or a key mismatch refuses.

Measured (2026-10-29, the capstone run and its install from HuggingFace at
`svrnmesh/corpus-engine-capstone`): the pass (`init`, `extract --full`,
`resolve`, `build --skip backfill`) produced 2,844 records (1,396 atoms,
1,448 edges); 948 evidence records placed by quote, the other 1,896 unplaced
and named; the family is 317,587 bytes (0.273x the text) and is reported
outside the corpus footprint (3.579x). A clean `ceek-enrich install` from the
Hub restored the records store with no enrichment state (0 pass calls);
`ontology_check.py` read 948/948 placed citations with DuckDB and `datasets`,
and `ceek-serve` answered a Federalist No. 51 query from the installed index.

The alongside chores from `OPEN_LAYERS.md` §12 remain before the first large
build.

## 11. What this is not

- **Not a fourth corpus layer.** The corpus layers are the evidence; the
  ontology is a derived estate that cites them.
- **Not a new core type or port.** The family is the existing `RecordStore`'s
  open artifact; the pass is the existing extension.
- **Not a default model call on install.** The install uses the published
  family; a rebuild is the user's explicit choice.
- **Not a silent rebuild.** A key mismatch names the family, the field and the
  rebuild; it never substitutes a different pass's output.
- **Not a replacement for the pass.** The pass is how a new ontology or a
  changed one is made; the family is what it recorded.
- **Not a new hash.** `input_hash` and `config_sha256` are BLAKE3, as
  `content_hash` and `embed_hash` are.
- **Not a typed schema per ontology kind.** The payload is one JSON column;
  typed columns per kind are a later layout choice.
