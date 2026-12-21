# Open layers — the corpus as open files, the index as a cache

**Operator, 2026-10-27.** A corpus is published as open Parquet files that
any reader can use without this engine. The search index is built from
them, configured by the recipe, and deletable. Every build reports its
footprint — the bytes it keeps for each byte of text — and the gate holds
the default build to a cap that only goes down, beside a recall floor that
keeps search as good as it is today.

This is the technical design and the order of work (§12). All twelve units
have landed; the install-from-HuggingFace check ran on 2026-10-29 at
`svrnmesh/corpus-engine-capstone`. Paths are under `crates/` unless they
start `docs/`, `quality/`, `scripts/` or name a registry crate
(`~/.cargo/registry/src/*/<crate>`).

The decisions, all the operator's (2026-10-27):

1. The promise above is a tested commitment: a cap only goes down; a raise
   is the operator's, with a reason.
2. Installing a corpus means downloading its open layers and building the
   index locally. The tar.zst index snapshot stays as an optional shortcut.
3. Vectors keep 1,024 dimensions and are stored as 2-byte floats; 4-byte is
   a recipe setting; 1-byte is not offered for stored vectors.
4. The recall bar is today's served search, measured on real questions.
5. A published chunk carries its text and its place in its document,
   counted in Unicode code points; place-only is a recipe setting.
6. The local copy of the chunk and embedding layers is kept until the
   corpus is published, then offered for deletion.
7. Chunk size stays each recipe's choice; the footprint reports its cost.
8. The layer layout is a public contract: it changes only with a version.
9. Order: the measuring instruments first, then the cuts and the layers.

## 1. Why: what a corpus costs today

`python3 -I scripts/footprint_probe.py parts ~/.svrnmesh/indexes/wikipedia/chunks.lance`,
2026-10-27: 2,051,764 chunks, 1.40 GB of chunk text, Lance file format 2.0,
122 versions.

| Part | GB | × chunk text |
|---|---:|---:|
| `embedding`: 1,024 × 4-byte floats | 8.40 | 6.0 |
| `metadata`: the page's fields as JSON, on every chunk, uncompressed | 3.23 | 2.3 |
| `content`: the chunk text | 1.40 | 1.0 |
| `content_hash`, `url`, `source_doc_id`, `title`, `id` | 0.46 | 0.3 |
| the empty code-intelligence columns and `mtime` | 0.08 | 0.06 |
| live indexes: `content_idx` 0.94, `embedding_idx` (IVF_PQ) 0.16, `title_idx` 0.11 | 1.21 | 0.9 |
| unreferenced index builds (814 of 817 directories) | 2.42 | 1.7 |
| unreferenced data files (79 of 82) | 13.37 | 9.5 |
| **total** | **30.6** | **21.8** |

`sep` (187,967 chunks, 0.136 GB of text, one version): 1.0 GB, 7.3×, of
which the vectors are 5.65×.

The causes:

- **Nothing is compressed.** Lance defaults to file format 2.0
  (`lance-encoding-4.0.0/src/version.rs:30-31`), which compresses a column
  only when its field metadata asks (`previous/encoder.rs:289-336`). CEC
  sets no `WriteParams` (`corpus-index/src/index/create.rs:192`,
  `texts.rs:632`).
- **Nothing compacts.** `CorpusIndex::optimize`
  (`corpus-index/src/index/maintain.rs:326`) has no caller; every
  2,000-chunk write is two commits (`corpus-engine/src/engine/ingest.rs:1544`).
  Lance's own cleanup only prunes versions older than 14 days
  (`lance-4.0.0/src/dataset/write.rs:142-149`).
- **Per-document fields are copied onto every chunk** as JSON
  (`ingest.rs:1378`).
- **Vectors are 4-byte floats**, and floats do not compress: Lance
  plain-encodes fixed-size float lists (`lance-encoding-4.0.0/src/compression.rs:553-562`).

The same chunks as zstd Parquet (`footprint_probe.py layers`, first 100,000
`wikipedia` chunks; first 50,000 `sep` chunks):

| Written as | wikipedia | sep |
|---|---:|---:|
| chunks, text inline | 0.36× | 0.35× |
| the metadata JSON column | 0.11× (from 2.29×) | — |
| vectors, 4-byte | 5.55× | 5.12× |
| vectors, 2-byte | 2.80× | 2.58× |
| vectors, 1-byte | 1.31× | 1.23× |
| recall@10 against exact 4-byte search: 2-byte / 1-byte / sign bits | 0.9993 / 0.9927 / 0.68 | 0.9987 / 0.9866 / 0.65 |

The recall is a proxy (held-out chunk vectors as queries, no query prompt);
§6 measures the real thing. For scale: today's served search already gives
up about 2% against exact search. IVF_PQ alone recalled 0.59–0.66 of the
top 30, and refinement against the stored vectors brings it to 0.98
(`corpus-index/src/index/search.rs:206-212`, measured 2026-07-16).

**Projected** by arithmetic from the parts above (a projection, not a
build), at Wikipedia's proportions:

| | × text |
|---|---:|
| This machine: documents layer + index (§8) | ≈ 4.8 |
| Published: documents + chunks + 2-byte embeddings | ≈ 3.3 |
| Documents only | ≈ 0.3 |

Once the waste is gone, the vectors (2 KB per chunk) are about 60% of the
local footprint. Chunk size is the only lever left on them.

## 2. The shape

| Layer | What | Store (`docs/TWO_SYSTEMS.md` §4.3) | Kept on this machine | Published |
|---|---|---|---|---|
| `documents` | each document's canonical text, the string its chunks are cut from | `CorpusStore` | always; it replaces the `texts/` store | always |
| `chunks` | each chunk's text, place and hashes | `CorpusStore` | until published, then offered for deletion | yes |
| `embeddings` | one vector per distinct embedded text, in a stamped embed space | `CorpusStore` | until published, then offered for deletion | yes |
| index | the Lance table and its vector and keyword indexes | `IndexStore` | while the corpus is served | optional, as the snapshot |
| `revisions/documents` | the texts a refresh, `update` or `reindex` replaced, in the `documents` layer's format: a citation to one still opens by its name | `CorpusStore` | always | yes, with `revisions/snapshots` (the archived families and the snapshot order), since 2026-11-24 |

The build writes the layers in order: acquire → `documents` → `chunks` →
`embeddings` → index. Each layer is written in shards, and each finished
shard is a checkpoint, so a stopped build resumes at its first unfinished
shard rather than re-reading the source. `--until documents|chunks|embeddings`
stops a build after that layer: `documents` (unit 7) and `embeddings` (unit
10) are built; `chunks` is not (the full build writes the chunks layer
before the embeddings layer). A stopped build leaves its partition in place,
unpromoted, for a later build.

**A refresh keeps what it replaces** (`ceek-enrich refresh`; demo/revisions.sh). Before the new build is
swapped in, every row of the old `documents` layer and of the old revisions whose record the new build does not hold
is written to the new build's `revisions/documents`, with every field it had, custody included. A read by text
name alone (`GET /oicp/v1/text/{text_sha256}`, a document-scoped align) consults the revisions only for a name the
current record table lacks. An [exact-record text read](SERVICE.md#exact-record-text-reads) can select retained metadata
even when the name also exists in the current table. The current documents, the records, the library digest, the chunks and search see only
the current revision, so no current read is answered from history. No chunk, vector or index is kept for a revision.
A corpus built before the `documents` layer, with its texts only in `texts/`, keeps nothing.

The name is a digest of bytes, not a revision, and that limits what a read by name can say. If a later revision's
text equals an earlier one's byte for byte, the name is current again, and the read serves the current record's
metadata, not the earlier revision's. A cited `Span` keeps the metadata it was issued with, but the host cannot say
which revision its citer saw from the text digest alone. Retention keys a row on
`(doc_id, ordinal, text_sha256, record_sha256)`, so distinct revision metadata survives even when the bytes match.
When several documents share a text, the read serves the
lowest `(source.id, ordinal)`. A citation that must pin a revision carries the revision's identity itself.

The index is built from the layers and holds nothing they lack, apart from
build bookkeeping (`unit_id`). Deleting the index and rebuilding it from
the layers reproduces it; that is U-5's test (`docs/TWO_SYSTEMS.md` §4.4),
which becomes runnable. The index also carries every column the chunk and
embedding layers need, so both can be re-exported from it exactly. That is
what makes deleting the local layers after publishing safe.

Lance cannot index or query Parquet it does not own: a Lance data file is
always a Lance file (`lance-table-4.0.0/src/format/fragment.rs:26-53`), and
an index cannot outlive its column (`lance-4.0.0/src/dataset/transaction.rs:2367-2374`).
So while both are kept, the vectors exist twice on this machine. The
footprint reports that cost (§5).

## 3. The layout, version 1

**Every layer** is Parquet, zstd, with row groups of at most 128 MiB
uncompressed and shards of at most 1 GiB on disk, at
`<layer>/part-NNNNN.parquet`. (HF's viewer refuses row groups above 286 MiB
and recommends 100–300 MB; a folder may hold at most 10,000 files.) Each
file's footer carries the key-value pair `cec` = JSON
`{"layout": 1, "layer": "<name>", "corpus_id": "...", "recipe_sha256": "..."}`.
A reader refuses a layout version it does not know.

**`documents`**, one row per document:

| Column | Type | Source |
|---|---|---|
| `doc_id` | string | `source_doc_id`: the url, else the extractor's source id (`corpus-engine/src/engine/ingest.rs:1287`) |
| `text_sha256` | string, hex | SHA-256 of `text`; the `texts/` store's key today (`corpus-index/src/index/texts.rs:225`) |
| `title` | string, nullable | `ExtractedDoc.title` (`corpus-engine/src/extractors/mod.rs:72-99`) |
| `url` | string, nullable | `ExtractedDoc.url` |
| `text` | string | the canonical text: `normalize_content(doc.content)`, the string the chunks are cut from (`ingest_helpers.rs:40-50`) |
| `extractor` | string | `DocumentRecord.extractor` (`texts.rs:64-80`) |
| `source_sha256` | string, nullable | `DocumentRecord.source_sha256` |
| `custody` | string: `public-web` / `peer` / `personal`, nullable | the metadata's `custody` key (`corpus-index/src/index/provenance.rs:396-401`); `Custody`'s kebab-case spelling (`corpus-protocol/src/provenance.rs:15-22`). An absent custody is written as null and refused at publish, never defaulted |
| `metadata` | string, Parquet JSON logical type, nullable | the extractor's per-document fields, written once per document instead of once per chunk |
| `locators` | string, nullable | the places the text's spans are located by (JSON), as the old `<sha256>.locators` sidecar held them; align and verify read them (`ceek-serve/src/oicp_evidence.rs:364-374`) |
| `ordinal` | int64 | the text's position among its source's texts; with `doc_id` it is the record table's identity (`DocumentRecord::key`, `texts.rs:84-92`). A source id can repeat (500 SEP sections share one article URL), so `doc_id` alone is not unique |

**`chunks`**, one row per chunk:

| Column | Type | Source |
|---|---|---|
| `chunk_id` | int64 | the corpus's chunk id, as citations carry it (§4) |
| `doc_id` | string | the document it was cut from |
| `ordinal` | int64 | the document's ordinal among its source's texts; with `doc_id` it joins `documents` (a source id can repeat: 500 SEP sections share one article URL) |
| `start_char`, `end_char` | int64 | its place in `documents.text`, in Unicode code points, end-exclusive. Code points are what the W3C character model recommends, and DuckDB, Polars and pyarrow all slice by them. CEC's `Span` and locators already count them (`oicp-types/src/evidence.rs:139-143`) |
| `text` | string, nullable | the chunk as stored and searched: `title_headed(title, documents.text[start_char..end_char])` (`ingest_helpers.rs:48`). Null when the corpus is published with `chunk_text = "spans"`. The card states `title_headed`'s format so a spans reader can rebuild it |
| `content_hash` | string, hex | BLAKE3 of `text`, as today (`ingest.rs:1351`, `kernel-types/src/hash.rs:50-58`) |
| `embed_hash` | string, hex | BLAKE3 of the exact text sent to the embedder. That is `text`, except that a single-chunk document embeds its extractor's `embed_text` instead (`ingest.rs:1344-1372`) |

A chunk joins its document by `(doc_id, ordinal)`. The chunkers return byte
spans; the layer writes them as code points. The paragraph chunker now emits
the document's own slice rather than its normalized join, so every fixture
chunk equals `title_headed` of its slice; a chunker that cannot is named in
the build's log and its chunk is recorded at 0..0.

**`embeddings`**, one row per distinct embedded text:

| Column | Type |
|---|---|
| `embed_hash` | string, hex: the key |
| `embedding` | `fixed_size_list<float16>[dimensions]`, or `float32` when the recipe says so |

Parquet has no fixed-size list. The writer stores a LIST of FLOAT16, and
the fixed size travels in the embedded Arrow schema
(`parquet-57.3.1/src/arrow/schema/mod.rs:614-619,772`). pyarrow, Polars and
`datasets` read it back fixed-size. DuckDB reads it as a variable-length
`FLOAT[]` widened to 4 bytes, so the card shows the cast
`embedding::FLOAT[1024]`.

The embeddings footer also carries `cec.embed_space` = the embed
declaration (§4.1).

**The manifest.** `cec-manifest.json` sits at the root of a published
corpus:

```json
{"layout": 1, "corpus_id": "...", "recipe_sha256": "...", "text_bytes": 0,
 "chunk_text": "inline",
 "embed_space": {...},
 "files": [{"path": "chunks/part-00000.parquet", "layer": "chunks",
            "sha256": "...", "bytes": 0, "rows": 0}]}
```

A record that names local documents has one more entry,
`"document_paths": {"root": "{source}", "files": ["documents/part-00000.parquet", ...]}`:
the name the source's folder is written as in the layers, and the files it
is written in (§9, "Local documents"). `layout` stays 1: a reader that does
not know the entry reads the same columns and shows the documents by their
relative names.

**The card.** `README.md` carries:

- YAML `license:`: the recipe's `[corpus] license` mapped to a Hub id, else
  `other` with `license_name`;
- `configs:` for `documents` (with `default: true`), `chunks` and
  `embeddings`, each with `data_files: <layer>/*.parquet` (the MTEB
  corpus/queries/qrels precedent);
- in prose:
  - the sources and their licenses;
  - the recipe and its sha256;
  - the embed space in sentence-transformers' terms (model and revision,
    query prompt, document prompt, pooling, normalization, similarity);
  - `title_headed`'s format;
  - a DuckDB query and a `datasets` load;
  - the CEC install line.

## 4. Identity

- **A document** is its `doc_id`. Its text is `text_sha256`.
- **A chunk** is its `chunk_id` within the corpus, and its evidence is
  `content_hash`.
  - A from-source build assigns `chunk_id` once, with today's allocator
    (`corpus-index/src/index/write.rs:63-98`, from
    `IndexMeta.next_chunk_id`, `mod.rs:283`).
  - From then on the `chunks` layer owns it. Install, a rebuild from the
    layers and a snapshot restore all read it and never allocate, and a
    build ends with `next_chunk_id` at the maximum plus one.
  - A rebuild that would change the id of a (`doc_id`, `content_hash`) it
    already holds refuses (U-3). That pair is today's dedup key, `ChunkKey`
    (`corpus-index/src/index/chunk_key.rs:27-34`).
- **A vector** is its `embed_hash` within an embed space. The `embeddings`
  layer is also the recorded-embedding cache:
  - A build looks up each text's `embed_hash` before calling the model, so
    re-chunking or fixing an extractor re-embeds only new text, and
    identical text across documents is embedded once.
  - The gate's replay embedder (§7) is the same lookup with the model
    absent. A hash the layer lacks is refused, never defaulted.

A citation that names its text (`Span.document.text_sha256` with a code-point range: OICP's `Span` and `TextSlice`)
already survives a refresh, since the text is kept in the revisions (§2). A chunk number does not.
**Chunk ids stay as they are for now.** The protocol's `ChunkId` is already
an opaque string (`corpus-protocol/src/facts.rs:37`), so a later move to
ids derived from content changes no protocol type. But today's citations
carry today's numbers (the DR's `estate:<corpus>:<n>` included), and keying
vectors by `embed_hash` already gives the reuse across rebuilds that
content-derived ids would. The move waits until a rebuild from source has
to keep its citations; then it is a protocol version.

### 4.1 The embed declaration

There is no single home today. `EmbedSpace {model, dimension, alias}` is
the protocol's (`corpus-protocol/src/facts.rs:81-89`). `EmbedQuirks
{pooling, normalize, query_instruction, document_instruction, eos_token,
output_dimensions}` has no model (`oicp-types/src/embed_quirks.rs:68-90`).
Only `SnapshotManifest` holds the model, the dimensions and the quirks
together (`corpus-engine/src/snapshot.rs:82-175`).

The design extracts one type, `EmbedDeclaration {model, dimensions,
element, model_revision, quirks: Option<EmbedQuirks>}`, in corpus-engine
beside the snapshot. `SnapshotManifest` flattens it, so its JSON keys
(`embedding_model`, `embedding_dimensions`, `embed_quirks`) stay as they
are. The layer manifest and the embeddings footer serialize it too. No
standard exists for declaring an embed space: Parquet's VECTOR logical type
proposal, apache/parquet-format#624, fixes only the dimension. So the card
states the declaration in sentence-transformers' vocabulary.

For Qwen3-Embedding-0.6B, per its own `config_sentence_transformers.json`,
`modules.json` and `1_Pooling/config.json`:

- **query prompt:** `Instruct: Given a web search query, retrieve relevant passages that answer the query\nQuery:`;
- **document prompt:** none;
- **pooling:** the last token;
- **normalized:** yes, compared by cosine.

## 5. The footprint

**Footprint** = the bytes a corpus keeps on disk ÷ its text bytes, reported
by part.

- **Text bytes:** the sum of the UTF-8 bytes of `documents.text`. The build
  records it as `text_bytes` in `IndexMeta` (`_corpus_meta.json`,
  `corpus-index/src/index/mod.rs:166`). For a corpus built before this,
  the ratios are *could-not-judge*; the bytes are still listed.
- **The parts:**
  - each layer;
  - in the index: the vectors, the text, the other columns, the vector
    index, each keyword index, the documents table;
  - unreferenced data files and index directories.

  The parts are read from the Lance manifest (live fragments and live index
  uuids), never from `du`. The probe in §1 shows how, and a first count by
  `du` mistook 2.4 GB of unreferenced index builds for live.
- **The source cache:** `_downloads/` is reported on its own line, outside
  the footprint.
- **The published footprint** is a second figure: published bytes ÷ text
  bytes, reported by the publish step.
- **Where it appears:**
  - printed at the end of every build;
  - written as `footprint.json` beside `_corpus_meta.json`;
  - available on demand from `ceek-enrich footprint <corpus>`, which moves
    to `u-cli` when that is built;
  - as JSON with `--json`, for the gate.

## 6. The recall bar

- **What is measured:** served recall@k is the index's vector path as
  served (nprobes 50, refine 30, `corpus-index/src/index/search.rs:200-226`),
  scored against exact 4-byte search over the same chunks.
  - k is the served limit.
  - The questions are real, recorded questions, embedded with the embed
    space's query prompt.
  - The question set is chosen by inventory first: `quality/flow/questions.toml`,
    then commonwealth-ai's bench lanes.
- **The floor** is today's served recall, measured before any change.
  - IVF training is random, so the baseline is measured over five index
    builds, and the floor is the lowest of the five.
  - The floor is re-measured only when the questions or the corpus change.
- **Keyword results** must be identical before and after a storage change.
- **Every change reports two numbers:** what it saved, and the recall it
  kept.
- **The query prompt comes first.** Served queries carry no query prompt
  today (§12, `embed-query-prompt`), and a baseline over that broken path
  would be the wrong floor.

## 7. The gate

`cargo xtask gate` (`xtask/src/main.rs:79-136`) gets a `lean` row.

- **The fixture**, committed under `quality/lean/fixture/`:
  - a few hundred documents from three recipes as `local_file` sources:
    - a `wikipedia_structured` slice, which carries the per-document
      metadata that is the 2.3× above;
    - a `sep` parquet slice;
    - `federalist-starter`'s text;
  - their recorded embeddings as an `embeddings` layer, 4-byte, keyed by
    `embed_hash`;
  - the recorded questions as `queries.parquet` (text, `embed_hash`,
    vector).

  Both are recorded once from Qwen3-Embedding-0.6B with the declared
  prompts, and the recording command goes in the unit's commit. About
  2,000 chunks keeps the fixture near 8 MB.
- **What the row does:**
  1. builds the fixture with the replay embedder, so no model server runs;
  2. measures the local and published footprint and the recall;
  3. compares them with `quality/lean.toml`.
- **`quality/lean.toml`** is the one home of the caps and the floor:

  ```toml
  [fixture]
  k = 10
  [cap]                  # fixture footprint: bytes kept ÷ text bytes
  local = 0.0            # set by lean-gate to the measured value
  published = 0.0
  [floor]
  recall_at_k = 0.0      # the lowest of the baseline builds
  ```

  Each value's commit gives the measurement that set it.
- **Verdicts:**
  - *passed*;
  - *failed*: over a cap, under the floor, or a cap stale by more than 1%
    (the measurement is that far under it), so a saving cannot land
    without lowering its cap;
  - *could-not-judge*: the fixture would not build, or a hash is missing
    from the replay;
  - *never-ran*: the row is not built yet.
- **Plants**, each watched failing before the row counts:
  - compaction skipped: the local cap fails;
  - vectors cut to sign bits: the floor fails;
  - `text_bytes` removed: could-not-judge;
  - a cap left above a saving: stale.
- **A raise** is the operator's. Its commit carries a `Footprint:` line
  giving the reason, the economizing pass that came before it, and what
  that pass cut.
- **Scale:** the fixture's ratios are not a large corpus's, because index
  overheads do not scale linearly. A rebuild of `sep` from its layers would
  move a cap's real-scale figure; it is not recorded yet (the `demo/` tree is
  local and ignored).
- **Confirmed in the units:**
  - the fixture builds its IVF index (`create.rs:119-129`);
  - the 2-byte column searches (the gate's recall is 1.0000 over it);
  - IVF training is not seeded; the ten-build spread is zero, so the floor
    is 1.0000 and the below-ten-builds rule was not needed (unit 4's commit).

## 8. The index, the cache

- **File format:** Lance 2.2, which is stable in 4.0.0
  (`lance-encoding-4.0.0/src/version.rs:51-52`). It is set when the table
  is created (`create.rs:192`, `texts.rs:632`), with
  `lance-encoding:compression = zstd` and miniblock structural encoding on
  every string column (`lance-encoding-4.0.0/src/constants.rs:11-57`).
  - Measured on 50,000 rows: `content` 34.7 → 12.2 MB, `metadata` 78.9 →
    4.6 MB.
  - Zstd without miniblock left them at 20–27 MB.
  - A random take of 500 rows went from 3 ms to 24–29 ms.
  - Appends keep a dataset's file version (`lance-4.0.0/src/dataset/write.rs:721-726`),
    so an existing corpus moves by a rebuild from its layers.
- **The vector column** is at the recipe's element, 2-byte by default.
  Lance supports L2, cosine and dot on float16 (`lance-4.0.0/src/index/vector/utils.rs:190-200`), but its PQ and SQ builders reject int8
  (`lance-index-4.0.0/src/vector/pq/builder.rs:177-184`, `lance-index-4.0.0/src/vector/sq.rs:149-162`).
  - Refinement reads this column (`lance-4.0.0/src/dataset/scanner.rs:3496-3503`),
    so its precision is the precision of the refined score.
- **The ANN index type** is chosen by the recall bar at scale.
  - On 20,000 vectors (nprobes 16, refine 30, 2-byte column), IVF_PQ
    recalled 0.965 and IVF_RQ 0.977.
  - Both indexes are small beside the column: 99–145 bytes per vector,
    against 2 KB.
  - IVF_PQ stays until the measurement says otherwise.
- **New columns:** the chunks table adds `start_char`, `end_char` and
  `embed_hash` (`corpus-index/src/index/mod.rs:114-148`), so both layers can
  be re-exported exactly. The documents table (`texts.rs:36`) holds the
  per-document fields. Per-chunk `metadata` stays on the rows, compressed,
  unless a measurement shows a join is worth its complexity.
- **Compaction and pruning:**
  - The index store compacts and prunes at the end of its own build, before
    any reader opens the corpus: `optimize(Some(retention))`, with the
    retention at zero, through lancedb `Table::optimize`
    (`lancedb-0.27.2/src/table/optimize.rs:172-185`). The record table
    (`documents`) is compacted and pruned beside the chunks
    (`CorpusIndex::maintain_records`).
  - `ceek-enrich update` and `reindex` do the same at their end: each holds
    the corpus alone. History is the revisions and the snapshot archives,
    never a table's old versions, so nothing reads a pruned one.
  - The delta and reindex paths write in batches (`DELTA_BATCH`,
    `REPLACE_BATCH`, 256 documents): one commit per table per batch, not
    per document. A table's own cleanup (`lance.auto_cleanup`, every 20
    commits, versions older than 14 days) reads every manifest and, inside
    14 days, removes none. So per-document commits made a 3,000-document
    update quadratic: past 6 h, 10,800 record versions (2026-11-28).
  - A serving process prunes only with a grace window. A reader on a pruned
    version fails with "Not found" (`lance-4.0.0/src/dataset/cleanup.rs:909-917`),
    and lancedb handles never re-check by default
    (`lancedb-0.27.2/src/connection.rs:610,748-756`).

**The documents layer replaces `texts/`** (one file per document,
`texts.rs:366-380`, about 10^8 files at OpenAlex's size). Align and verify
read documents by `text_sha256` (`texts.rs:404,451`, `texts_holding.rs:22`).
They read the documents layer by row selection, through the page index,
using a `text_sha256 → (shard, row)` lookup written beside the layer:
`documents/part-NNNNN.lookup` is a sorted binary index of the rows in
`part-NNNNN.parquet`, and a missing or stale one is rebuilt from the shard's
`text_sha256` column. A corpus built before the layer keeps its `texts/`
files and reads them; the layer is preferred once it holds the name.
`documents/source-snapshot.cache` holds the source snapshot
(`history::source_snapshot`) with the shards it was computed over, each by
name, byte length and modification time; the snapshot is read from it while
the layer's shards are those, and recomputed from the rows (and the cache
rewritten, best effort) otherwise (2026-11-30: on the whole llama.cpp record
the recomputation was about 14 of each query's 17 seconds).

Align latency is measured on `federalist-starter` and `sep` before and
after. If row selection is too slow, holding the text in the Lance
documents table is the fallback. The unit names that finding; it is never
chosen silently.

Measured 2026-10-27 (unit `lean-documents`) on the lean fixture's texts,
because this machine's installed `federalist-starter` and `sep` corpora carry
no text store: `cargo test -p corpus-index --test align_latency -- --ignored
--nocapture`. The read path is `texts_holding` + ten `text` reads, five
rounds. The layer is slower than the old `texts/` store — 500 SEP documents
78 ms vs 37 ms median, 85 Federalist documents 109 ms vs 25 ms — because the
verbatim scan decodes the whole zstd text column where the old store read
uncompressed files. Row selection is accepted; the Lance-table text fallback
is not taken. A later unit may revisit it with a larger corpus.

## 9. Publishing and installing

**`ceek-enrich publish <corpus> --out <dir> [--upload --hf-repo <id>
--revision <rev>] [--delete]`** writes the three open layers (documents,
chunks and embeddings) to a local repo; `<corpus> <hf-repo>` stages under
`<data root>/published/<corpus>`. It moves to `u-cli` when that is built. It:

1. refuses unless every document's custody is released by the grant floor
   (`--grant public-web|peer|personal`, default `public-web`) and the recipe
   names a license (U-10). That is law L6 (`quality/laws.toml:32-35`); no
   publish-time check existed before unit 8. An absent or unparseable
   custody is `unknown` and never released; the refusal names the classes
   and the first document. It also refuses a recipe that sets
   `mesh_sharing = false` or `scope = "local"`: `mesh_sharing` governs
   byte-level redistribution (`recipe.rs` `CorpusMeta`), and a publish is
   that (recipe hardening, 2026-11-07; before it, publish never read the
   flag). `publish_layers::a_recipe_that_forbids_redistribution_is_refused`
   holds it;
2. writes the card, `recipe.toml` with its sha256 (`recipe_sha256`,
   `corpus-index/src/corpus.rs:218-220`), `cec-manifest.json`, and the
   optional `tar.zst` snapshot. It refuses a recipe whose sha256 differs
   from the corpus's `_recipe.sha256` stamp;
   writes the corpus's kept history, `revisions/` whole (the departed rows and texts, the archived
   families, `snapshots/order.jsonl`), each file in the manifest under the layer `revisions`, and refuses a
   kept revision whose custody the grant does not release, as it refuses a current document. An install
   carries it into the installed index, so a citation to an earlier revision opens there too (the
   operator's act of 2026-11-24, EVIDENCE_BARS.md section 9;
   `ontology_layer_e2e::kept_history_publishes_and_installs_with_the_corpus`);
   writes `tables/<table>`, byte for byte, for each table the current relations are pinned to, so `verify`
   reopens a cited table relation's row (VERIFY_SPEC.md, "table relations"; the operator's act of
   2026-11-28), each in the manifest under the layer `tables`; a table whose file no longer hashes to its
   pins' digest, or one name pinned with two digests, is refused (`publish::pinned_tables`);
   writes the atlas's vocabulary (`atlas/ontology.json`, its declared types) as
   `ontology/vocabulary/atlas-ontology.json`, byte for byte, in the manifest under the layer `vocabulary`;
   a layer install restores it to `atlas/ontology.json`, so the installed atlas answers typed queries
   (2026-12-17: without it a clean install held the records and refused every typed query, "No declared
   ontology in this atlas"; `publish_layers::the_atlas_vocabulary_is_published_and_a_layer_install_restores_it`);
   writes the atlas's seed table (`atlas/atoms_ann.lance`, the vectors a search by meaning over the graph
   starts from) as `ontology/seeds/atoms-ann.parquet` (`key`, an atom's id; `embedding`, its vector as
   2-byte halves), with its population marker beside it, both in the manifest under the layer `seeds`;
   only a table fresh for its atlas is written (`seeds_layer::write_seeds`). A layer install restores it
   with the writer a build uses. The vectors are the publisher's embedder's, and an install already
   requires that embed space (step 2 below); built on the installing machine instead, sep-all's 204,777
   atoms took ~3 h on a 4-slot llama-server against a 415 MB download (2026-12-19;
   `seeds_layer::a_fresh_seed_table_is_published_and_restored_fresh`). A package without it installs as
   before, and the install embeds the atoms itself;
   writes every local document's name from the source's root, not as its path on this machine
   ("Local documents" below);
3. reports the published footprint (published layer bytes ÷ text bytes);
4. with `--upload`, uploads with `hf upload --repo-type=dataset`. The upload
   is the Store's (`docs/TWO_SYSTEMS.md` §4.8), and `HF_TOKEN` is the Hub
   CLI's (an install reads `HF_TOKEN`, else the token file `hf auth login` writes); it prints the `[prebuilt]` block, verifies the uploaded manifest's
   sha256 reads back, and offers to delete the local `chunks` and
   `embeddings` layers (`--delete` accepts).

`ceek-enrich install <recipe> --from <repo>` installs a local published repo
(the Hub source is the default); `ceek-enrich rebuild <corpus>` deletes the
index and rebuilds it from the layers, leaving the layers in place.

The `parquet` crate (57.3.1) has no content-defined chunking for HF's Xet
dedup, so a changed shard re-uploads whole. That is bounded by the 1 GiB
shard.

**Local documents** (2026-12-20). The markdown reader names a document
`file://` and its absolute path, and the documents, chunks and ontology
layers and every pin repeat that name. Published as it was, it gave away the
publisher's folder names and pointed an installed record's citations at
files that were not there. So, for a recipe whose `[acquire]` is
`local_file` (`corpus-engine/src/layer_paths.rs`):

- `publish` writes the source's folder (the path itself when it is a folder,
  else the folder the file is in; as the recipe spells it and with its links
  resolved) as `{source}` in every string cell of the layer files it copies
  (documents, chunks, embeddings, the ontology families, disagreements, the
  vocabulary, `revisions/`), before it hashes them. A document id reads
  `file://{source}/notes/a.md#ordinal=3`. A file with nothing to replace is
  copied byte for byte, as before. The manifest's `document_paths` names
  `{source}` and lists the files it was written in. The index the publisher
  built is not touched;
- it refuses, naming the document, a `file://` document that is not under
  that folder, and a document whose own text holds the folder's path (the
  text is published as it is, so the path would be);
- the name stands for the folder and nothing else. When a document's id,
  title, url, metadata or text already says `{source}`, the folder is
  published as `{source-2}` (then `{source-3}`, to 16), and the manifest
  says which; a file that would hold both is refused;
- `ceek-enrich publish` also writes the folder as that name in the published
  `recipe.toml` and the card, which the engine writes as the recipe has
  them, and says in the card that the recipe sha256 is of the recipe as it
  was built from. The `tables/` are not rewritten (the relations pin their
  bytes), and neither is the snapshot archive, which is the index as built:
  `publish` warns that it carries the paths, and `--no-snapshot` leaves it
  out;
- an install, after every file has been checked against the manifest and
  before the index is built, writes its own folder back in the listed files
  when the source is on that machine: the recipe's `local_file` path is
  absolute and exists, and every document is under it. The record then
  names its documents as one built there would
  (`file:///home/you/notes/a.md#ordinal=3`), and the install says under
  which folder. Otherwise the names stay relative and the install says so,
  naming `{source}`;
- layers published before this (no `document_paths`, and `file:///` document
  ids) install as they are; the install says they carry the publisher's
  absolute paths and shows the first. Nothing in them is rewritten.

A citation token names the digest of the records store it was issued from
(`cite:<corpus>:atlas:<sha256 of atoms.json>:<claim>`), and the store holds
each claim's document name. So a record installed where its source is has
its own digest, as a record built there would, and a token copied from the
publisher's machine does not open in it; the manifest's
`atlas.atoms_sha256` is still the publisher's, and `ceek-enrich verify
<the published folder>` holds the publisher's tokens as before. Claim and
record ids do not depend on the path and are the same everywhere.

`layer_paths_e2e` holds it: a published folder has no byte of the folder the
source was read in (watched failing with the rewrite off, 2026-12-20), an
install beside another copy of the source names the documents there, one
with no source keeps `{source}`, a document outside the folder is refused by
name, a text that says `{source}` is published and installed unchanged, and
a package in the earlier form installs and is reported.

**The reader's account** (2026-12-20). An answer says what was searched:
which documents name the records it rests on and which of them a reader
judged, so a question no claim answers is `searched, not found` and not
`not searched`. That is derived from the reader's verdict on each document,
which a build keeps in its Phase 1 cache (`enrichment/<corpus>/cache/questions.json`)
and the layers did not carry. A record installed from layers counted 0
documents searched, and answered `not searched` ("derived documents disagree
with the stamped count") where the store it was published from said
`searched, not found` (wessex-hoard-read, 2026-12-20).

The cache is not published: it holds every claim the reader wrote, the
claims that were refused with each refusal's reason, and the reader's
questions, which is text the claims layer does not publish. `publish` writes
the part the coverage derivation reads
(`resolution_attest::ReadDocuments::from_sections`) and nothing else, as
`ontology/account/read-account.json`, in the manifest under the layer
`account` (`corpus-engine/src/read_account.rs`):

```json
{"layout": 1, "reader_model": "<the model the read was stamped with>",
 "sections": [{"section_id": "sec_00001", "enrichment_depth": "extracted",
               "documents": [{"document_id": "file://{source}/a.md#ordinal=0",
                              "status": "read"}]}]}
```

`status` is one of `read`, `nothing_applicable`, `could_not_judge` and
`not_read`; a section read whole has no `documents`. Every string in it is a
section's id, a document's id (which the documents layer already
publishes), one of those words, a depth, or the reader model's name, which
the layers did not name before. The types refuse any other field, on write
and on read (`read_account::tests::the_account_holds_ids_and_verdict_words_and_none_of_the_readers_text`).
The document ids are written from the source's root like every other
("Local documents").

It is written when the record has a graph (`atlas/atoms.json`) and its Phase
1 cache is there. A layer install restores it to `atlas/read-account.json`
and says how many documents it covers; the coverage derivation reads it when
the record has no Phase 1 cache and its graph is the one the restore wrote
(no `trajectories.json`, which a build on the machine writes), so a record
read again locally answers from its own cache. Layers without it install as
before: the install says "not possible from these layers: the answer
`searched, not found`", naming the file, and the first question says `from
layers: ...` on stderr.

`read_account_e2e` holds the publish and the restore (the published file
has none of the reader's words and names its documents from the root),
`atlas_resolve_tests::a_restored_graph_takes_its_sections_from_the_readers_account`
the derivation's use of it, and `read_sample` the two answers on the shipped
record (2026-12-20: the first watched failing with the restore switched off,
the other two with the derivation made to ignore the account).

**Installing from the layers:**

1. Fetch `cec-manifest.json` first and check its sha256 against the
   recipe's.
2. Check its embed space against this machine's embedder before downloading
   anything else. A mismatch refuses, naming both spaces.
3. Download the layers, then build the index from them with no model call
   for any chunk. A recipe with a `[prebuilt]` block acquires nothing, so its
   acquisition parameters (a source path) are not asked for.

**A record that ships already read** (2026-12-20). The layers a recipe's
`manifest_sha256` pins may be inside the program instead of on the Hub:
`crates/corpus-engine-recipes/<id>/layers/` holds `cec-manifest.json` and
every file it lists, `READS` in that crate's `src/lib.rs` lists them with who
read the record, and `install::BundledLayerSource` serves them to the same
install, under the same checks (the recipe's manifest hash, then each file's
hash in the manifest; `shipped_read::shipped_bytes_that_do_not_match_are_refused_by_name`).
The recipe's `hf_repo` is empty, and `--from <repo>` still overrides the
source. One record ships this way, `wessex-hoard-read`: the hoard sample,
read on 2026-12-20 by `qwen/qwen4-35b-a3b` and embedded by
`Qwen3-Embedding-0.6B`, nine files and 324,913 bytes. An install writes
`wessex-hoard.md` beside the installed recipe, so its documents are named
there (`file://<data root>/recipes/wessex-hoard-read/wessex-hoard.md#ordinal=3`),
and `shipped_read::the_shipped_layers_name_no_path_of_the_machine_that_read_them`
reads every string cell of the shipped layers for a path (`cargo xtask
private` reads tracked files for one home folder's name, and cannot read a
compressed column). `scripts/republish-shipped-read.sh <data root>` replaces
the shipped layers and the pin with a publish of the read that data root
holds.

Such an install is the one install that needs no model named. With no embed
model (`--embed-model`, or `[embed]` in the models file) there is nothing to
check the manifest's embed space against, so the record is stamped with the
space the manifest names and the install says so; with one named, step 2
runs as above. It then says what this machine cannot do with the record
yet, each with what to write in the models file: search by meaning (a
question's words are embedded by the model the layers were embedded with,
which `research` reaches at `[embed]`'s `base_url` and the door by its
`--embed-model` and `--embed-base-url`), and a question in plain words
(`[query]`). Every other install
still refuses without its models, the Hub and `--from` installs included.

Its layers carry the reader's account ("The reader's account" above), so
it answers what was searched as the store the reader built does: the gold
question's `Searched:` line counts 20 documents, a reader judged 20, and a
question about a record that no claim answers (the scholar Efe's
attributions) comes back `searched, not found`, naming the reader and the 20
documents (`read_sample`). The reader's name and the date are also in
`READS` and the recipe header: the ontology key's `model` is the embedding
model.

The archive URL form stays `https://huggingface.co/datasets/{hf_repo}/resolve/{revision}/{path}`
(`corpus-engine/src/engine/ingest_prebuilt.rs:90`, which uses the recipe's
`revision`), and `HF_TOKEN` reaches private repos as it does now
(`acquirers/bulk_download.rs:108-117`). The snapshot shortcut, today's
`publish_snapshot` (`snapshot.rs:376`) and `try_restore_prebuilt`, skips the
index build when its archive is present.

The install-from-HF check ran on 2026-10-29: `ceek-enrich publish
federalist-capstone --out <repo> --hf-repo svrnmesh/corpus-engine-capstone
--upload` uploaded 14 files, the uploaded manifest sha256 read back, and a
clean `ceek-enrich install` from the Hub restored 1,624 chunks, 1,624 vectors
and the 2,844-record ontology family with no enrichment state (0 pass calls);
`ceek-serve` answered a Federalist No. 51 query from the installed index.

## 10. The recipe

These keys are a frame Addition (`AGENTS.md` rule 5), decided 2026-10-27.
`SCHEMA.md` regenerates with
`UPDATE_RECIPE_SCHEMA=1 cargo test -p corpus-engine --test main recipe_schema`
(`corpus-engine/tests/main/recipe_schema.rs:89`).

- **`[index] vector_element = "f16" | "f32"`**, default `"f16"`: a closed
  set, so an enum. It sits beside `fts`, `vector`, `embedding_model`,
  `embedding_dimensions` and `store_texts` (`corpus-engine/src/recipe.rs:1754-1768`).
  `store_texts` goes away with the `texts/` store: the documents layer is
  always written.
- **`[prebuilt]`** (`recipe.rs:146-156`) gains:
  - `revision`, the HF commit;
  - `manifest_sha256`;
  - `chunk_text = "inline" | "spans"`, default `"inline"`.

  `hf_repo` is shared. `hf_filename` and `sha256` keep their meaning, as
  the optional snapshot.

  `compatible_embedding_model` is removed. It is never read (no reader
  found, 2026-10-27), and the manifest's embed space replaces it, checked
  before any download.

### 10.1 Three Additions, decided 2026-11-07

The operator approved three frame Additions (`AGENTS.md` rule 5) on
2026-11-07, after real datasets pulled through the recipe system showed what
it could not say (`quality/evidence-studies/RECIPES.md`, gaps 1, 5 and 8):

- **`[corpus] custody = "public-web" | "peer" | "personal"`**, the closed
  `kernel_types::Custody` set, written into every document's metadata, where
  the documents layer and `ceek-enrich publish`'s grant floor read it. *Why:*
  publish refuses every document whose custody is unknown, and a recipe had
  no way to state one, so nothing could be published, even CC0 data. There
  is no default: absent, a document's custody is its record's, else unknown,
  which nothing releases. A record's own stricter custody stands; a looser
  one is raised to the recipe's (`recipe_documents.rs` `with_custody`).
- **`[[filter]] type = "field"`** with `field` and the tests `equals`,
  `one_of`, `list_file` and `min_chars` (`corpus-index` `FieldFilterConfig`;
  `corpus-engine` `filters/field.rs`). *Why:* a recipe could not scope rows by
  a field: the Supreme Court's rows of a many-court dump, the cases in the
  Supreme Court Database, issues that are not pull requests, merged changes.
  The pipeline counts what it keeps and drops, by filter, and the ingest
  reports it. An entry that names no test is refused.
- **`ceek-enrich install --param <key>=<value>` and `--param-env
  <key>=<ENV_VAR>`**, also taken by `validate`. *Why:* `install` could pass
  no parameter, so a recipe that needs a token ran only through `ceek-serve`.
  A value read from the environment is held as `ParameterValue::Secret`: it
  reaches the request and is replaced by its `{name}` in the acquirer's
  logs, errors and journal, and by `<redacted>` in `ceek-enrich`'s own output;
  the registered recipe keeps its placeholder, and it never enters argv.

`SCHEMA.md` was regenerated with the command above. Not approved, and left on
RECIPES.md's list: Link-header paging, a cursor in a POST body, a zip member
key, nested column paths or content templates, PDF, tables or facts as typed
records, code extraction, user-agent headers, an `http_api` timeout key and a
daily budget. (Three of these were approved later the same day, below.)

**Three more, decided 2026-11-07** ("Let's get unblocked"), for the recipes the
first three left blocked or reading the wrong text (RECIPES.md gaps 6 and 9):

- **`content_template`** on `[extract] type = "jsonl" | "csv" | "parquet"`: a
  document's text rendered from its record's fields, `{name}` a field and
  `{{` `}}` literal braces (`extractors/template.rs`). A string renders as
  itself, a number or boolean as JSON spells it, a list of those joined by
  one space. A field the template names that is missing or null (an empty
  CSV cell) skips the record, counted under a reason naming the field, never
  rendered empty; a column the file lacks is refused. It is one of
  `content_field` / `content_column` and the template, not both; csv and
  parquet need one, jsonl falls back to `content`, `text` as before. *Why:*
  an SEC fact was a bare number with its company and period beside it in
  metadata, and FiNER's sentences are lists of tokens.
- **`explode = "<column>"`** on parquet: one document per element of a
  list-of-structs column; the element's fields are named as columns are (an
  element field first), as `content_column` or in the template; the row's
  other columns and the element's scalar fields ride as metadata. The id is
  the row's and the element's index, `<slug>:<i>`, and a label repeated on
  the next row is a second row here, not a part. A row whose list is empty
  or null is skipped and counted. *Why:* cold-cases holds a case's opinions,
  with who wrote each and whether it is a majority, concurrence or dissent,
  in such a column, and the bulk recipe could read only the headmatter.
- **`[acquire] member = "<name>"`** on `local_file` and `bulk_download`: the
  member of a zip of several files to read, by its path in the zip or by a
  file name no other member shares, unpacked once beside the archive
  (`extractors/zip_member.rs`). An unknown or ambiguous member is refused
  naming the members present; a member of a file that is not a zip, or for
  an extractor that reads its archive itself (`wikipedia_jsonl`, `custom`),
  is refused. *Why:* ConvoKit and FiNER ship a zip of several files and had
  to be unpacked by hand. It sits on `[acquire]` because the ingest reads a
  zip through before any extractor sees it.

And a Fill: `validate` reads the first 20 records of a local jsonl file, and
refuses a `content_field` those records hold and never as a string
(FiNER's `tokens`), which install would read to the end and skip. The tests
are `recipe_hardening::` in `corpus-engine/tests/main` and `ceek-enrich
--test hardening validate_refuses_what_install_refuses`.

**Five more, decided 2026-11-07** (third batch). The operator set the
objective that every evidence-studies recipe work fully, natively, checked
against its source ("the objective in this session is to get ALL to working
fully"), which approves the recipe-format Additions it needs; they are
recorded here as that act (`quality/evidence-studies/RECIPES.md`, third
batch):

- **`[acquire] members = [..]`** on `local_file` and `bulk_download`: several
  members of a zip read together, unpacked into one folder of their own
  under `<zip>.unzipped/members-<hash>/` and read as a directory, each record
  naming its file as `source_file`. One of `member` and `members`. *Why:*
  FiNER's three splits are three members, and `member` read one.
- **`content_tokens`** and **`token_labels`** on jsonl
  (`extractors/tokens.rs`): the text is a list of tokens joined by a stated
  rule (no space before closing punctuation, none after opening, "’ s" as
  "’s", a hyphen between two words joined), and each IOB2 run of the labels
  a span `{text, label, start, end}` in the metadata's `spans`, in code
  points of the text. Neither list is repeated in the metadata. *Why:*
  FiNER read "Credco ’ s" and "$ 11 million", and nothing read its XBRL tags.
- **`[[extract.join]]`** on jsonl (`extractors/join.rs`): `file`, `on` (a
  dotted path), `key`, `explode` and `fields`; the file is read from beside
  the records, another member of the same zip, or a file downloaded beside
  it. A record finding no row keeps no joined field and is counted. With it,
  a `bulk_download` of several `urls` finds `member` in the folder's one zip
  (a Fill). *Why:* a ConvoKit utterance names its speaker and case only by
  id; their names, title, term and argument date are in other files.
- **`parent_content_column`** on an exploded parquet: the row's own
  document, its id the row's, its text that column, named by each element as
  `parent_id`; the column rides on no element. *Why:* every opinion carried
  its case's headmatter (2.7 MB of metadata for 19.4 MB of text on one part).
- **`[records]`** with `[[records.column]]` (`name`, `from`, `type` of
  `string`, `int`, `float`, `date`, and `pattern`), and the verb **`ceek-enrich
  records <corpus>`** with `--where`, `--min`, `--max`, `--group-by`, `--sum`
  (`corpus-engine` `records.rs`): typed rows read from each stored
  document's metadata, written beside the documents layer at
  `records/records.parquet`. A value absent is null; one present and not
  readable is null and counted. *Why:* an SEC fact was a sentence no one
  could sum, compare or filter by value (RECIPES.md gap 11). Upstream's
  `tabular_atoms` writes atlas atoms, which are not lifted, and reads no
  parquet, so it was not ported.

And one new edge, which rule 3 makes the operator's and this objective
approves: **`ceek-enrich` → `pdf-extract`** (the workspace's line, already
built for sovereign-core, so no new crate enters the lockfile). ceek-enrich
registers `[extract] type = "custom"`, `kind = "pdf"` (`src/pdf.rs`), page by
page; a registered extractor's form feed is a page break, and a paged text
keeps `page_starts` and a `page` locator on its stored text (a Fill to
`custom_file.rs` and the documents writer; the recipe format is unchanged).
*Why:* FinanceBench's text came from `pdftotext` outside the system.

Not made: a `user_agent` key on `bulk_download` (gap 14). SCDB answered an
honest agent naming this tool with Cloudflare's challenge (HTTP 403,
`cf-mitigated: challenge`), and the objective says to stop there, not evade.
The tests are `recipe_formats::` in `corpus-engine/tests/main`.

**Lane B, decided 2026-11-07** ("the objective in this session is to get ALL
to working fully": every evidence-studies recipe on its native route, verdict
"works natively", checked against the source data). The operator's
instruction approves the recipe-format Additions and the code-route lift this
needs. For four recipes (`scotus-opinions`, `llama-cpp-issues`,
`llama-cpp-merged-changes`, `llama-cpp-code`; RECIPES.md gaps 7, 10 and 13):

- **`[[acquire.link]]`** on `http_api`: `records`, `field`, `url`
  (`{ids}`), `ids_separator`, `results`, `key`, `keep`, `prefix`
  (`acquirers/http_api/link.rs`). Each record names a related resource by an
  id; one request per page asks for the page's ids together, each id fetched
  once and kept under `linked/`, and `keep`'s fields are copied onto the
  record as `<prefix><name>`. A record without the field is counted and left
  as it is; an id asked for and not answered stops the pull. *Why:* a
  CourtListener opinion names its case only by `cluster_id`, so its title was
  a URL path, with no case name, date, docket number or citation.
- **`daily_request_budget`** on `http_api`: the most requests in any 24 hours,
  retries and links included, kept in `_budget.json`
  (`acquirers/http_api/budget.rs`). A spent budget stops the pull before the
  next request, naming when the window frees one; the next run reads every
  landed page and resource from disk. *Why:* a free CourtListener key allows
  125 requests a day; a pull that needs many days could never finish.
- **`timeout_secs`** on `http_api`: one request's limit, 60 s when absent.
  *Why:* CourtListener answered pages in 78 to 108 s on 2026-11-07, past the
  fixed 60 s.
- **`[acquire.pagination] type = "body_cursor"`** with `param` and
  `response_path`: `{param}` in the POST body renders `null`, then each page's
  cursor as a JSON string; a null cursor is the last page, and a response
  with no value at `response_path` (a GraphQL `errors` answer) stops the pull.
  Pages are journaled by URL and cursor (and, since the fourth batch, the
  body's hash). *Why:* GitHub's GraphQL, the one API
  that nests an issue's comments and a change's closing issues, carries its
  cursor in the body, and a cursor on the URL returned page 1 again.
- **`[[acquire.nested]]`** on `http_api`: `records`, `connection`, `key`,
  `body` (`{record}`, `{after}`), `response` (`acquirers/http_api/nested.rs`).
  A record whose nested GraphQL connection says `pageInfo.hasNextPage` is
  asked for the rest, page by page, and the answers' nodes join it before it
  is kept; an answer with no connection stops the pull. *Why:* GitHub returns
  at most 100 of an issue's comments with the issue, and 11 llama.cpp issues
  have more (the longest 210).
- **`content_template`** on `[extract] type = "json"`, as on jsonl, and with a
  JSONPath field, `{$.comments.nodes[*].body}`, whose matches join by a blank
  line and none of which renders empty. `content_field` becomes optional:
  one of the two. *Why:* an issue's text is its body and its thread.
- **`[corpus] strip_think_blocks = false`**: the ingest stores a text as
  written, where by default (`true`, as before) it strips each
  `<think>`…`</think>` span, as model-made datasets carry. *Why:* llama.cpp
  issues about reasoning models quote the tags, and the strip cut the text of
  178 of 10,025 issues, whole comments with it, with no count. (Reindex and
  the update path read it too since the fourth batch, below.)
- **The code route, lifted now, not at E1.** The earlier plan put the code
  route at E1, to be proved in commonwealth-ai first (`docs/LIVE_INVENTORY.md`
  §5); this instruction moves the lift of the extraction route forward.
  commonwealth-ai's tree-sitter extractor (`extractors/code/mod.rs`, its five
  `queries/*/symbols.scm`) is forked here behind a `code` feature, which
  ceek-enrich enables, with C and C++ grammars added (`tree-sitter-c`,
  `tree-sitter-cpp`) and their queries. The SCIP half of E1 (the call graph,
  the code walk, the watcher) is still not lifted.

The tests are `http_api_links::` and `code_route::` in
`corpus-engine/tests/main`, and `extractors::code::tests` in the library.

**Fourth batch, decided 2026-11-07.** The same objective ("every
evidence-studies recipe works FULLY ... verdict 'works natively' ... checked
against the source data"), which approves the recipe-format Additions it
needs, recorded here as that act (`quality/evidence-studies/RECIPES.md`,
fourth batch):

- **`[[records.table]]`** in `[records]`: `name`, `path` or `url`, `member`,
  `sha256`, and `[[records.table.column]]` as `[[records.column]]`, `from`
  naming a column of the file (`corpus-engine` `records.rs`). Typed rows read
  straight from one csv, parquet or jsonl file (or a zip of one), a row of
  the file a row of the table, written in batches to `records/<name>.parquet`
  beside the documents' own `records.parquet`; no document is made of them.
  A table that names no columns takes `[records]`' own. A `from` the file
  lacks is refused naming the columns it has, by `validate` (reading a zipped
  csv's header without unpacking it) and by the build; a name that is
  `records`, repeated, or not letters, digits, `_` and `-` is refused, as is a
  table naming both or neither of `path` and `url`. `[records]` may now name
  tables and no columns. *Why:* SCDB's votes are one row per justice per case
  in a file of their own (84,256 rows), not a document's metadata; the SEC
  mirror's other six files hold 125M facts, 122M in Facts_UsGaap, which as
  documents would be far past this disk.
- **`ceek-enrich records <corpus> --table <name>`**: asks a table; the
  documents' own is `records`, the default. A table the corpus lacks is
  refused naming those it has. A query now reads the records a batch at a
  time and only the columns it names, so a 122M-row table is never held
  whole.
- **`sha256`** on `[acquire] type = "local_file"` and `"bulk_download"` (with
  `url`, not `urls`), and on a `[[records.table]]`: 64 hex digits; a file that
  is not that one is refused before anything reads it, naming both hashes,
  by `validate` for a local file and by the install for every one
  (`corpus-engine` `pinned.rs`). *Why:* a file fetched once by hand (SCDB's
  zip) or a third party's mirror (the SEC facts) can change under the recipe
  unseen.
- **The operator's decision on SCDB, 2026-11-07** (answering the pending
  question: "A, pinned zip"): a one-time download of SCDB's release zip, read
  by the recipe and pinned by its sha256 so a mismatch is refused, counts as
  the native route. The recipe reads the 2026 Release 01 zips
  `quality/evidence-studies/prepare.py` fetched on 2026-11-06 (sources and
  hashes in the recipe and in `~/.svrnmesh/bench-corpora/evidence-studies/
  manifest.jsonl`); nothing is downloaded from SCDB, whose link answers an
  honest client with Cloudflare's bot check.
- **An unknown recipe key is refused** (a Fill: no key is added). Every table
  the author wrote is compared with the one the loaded types write back (as
  JSON, so an unset optional key is still named); a key the types did not keep
  is refused at load, by `validate` and `install`, naming its place
  (`[corpus]`, `[[filter]] 2`) and the nearest valid key there, or the keys
  the place takes (`corpus-engine` `recipe_keys.rs`). Seven registered
  recipes held `[prebuilt] compatible_embedding_model`, which §10 removed and
  nothing read (brothers-karamazov-book-1, enron-sample-multi-wide,
  federalist-starter, sep, uap-blue-book, uap-blue-book-index, wikipedia), and
  `sep` held `[enrichment] paragraphs_per_section`, which no type reads; those
  lines are removed, as is the key from the annotated template and from the
  snippet `snapshot.rs` writes for a recipe's `[prebuilt]`.
- **Fills, lane B's leftovers:** a reindex, the update path and the authoring
  harness read `[corpus] strip_think_blocks` as the ingest does (one rule,
  `canonical_content`); an `http_api` page is journaled by its URL, its cursor
  and the BLAKE3 of its body as redacted, and after a complete walk the pages
  an earlier recipe's walk left are removed from the folder the extractor
  reads and from the journal, so a changed query is asked again and its old
  pages are not read; a JSONPath that matches nothing (GraphQL's empty last
  page) is no match, not one skipped record.
- **Fills in ceek-enrich's `pdf` extractor** (`src/pdf_open.rs`): an AES-256
  PDF (V 5, R 5 or 6) with an empty user password is decrypted (ISO 32000-2
  Algorithm 2.B, the key checked against `U`; each top-level string and
  stream decrypted through lopdf's load filter, before it reads the object
  streams), and a file cut inside its cross-reference table has the table
  rebuilt from its objects, the install saying so. A new edge, ceek-enrich →
  `aes` and `sha2`, both already in the lockfile.
- **Fills in ceek-enrich's `pdf` extractor, what a glyph shows**
  (`src/pdf_marks.rs`, 2026-11-08): a marked-content span's ActualText stands
  for the glyphs inside it (Workiva's ligatures and small capitals, whose
  ToUnicode maps them to U+0000), and a glyph that maps to no character (a
  simple font with no ToUnicode whose glyph names are indices, as McDonald's
  Type 3 fonts are; or a ToUnicode entry of a control code) is dropped, never
  stored. A page that lost glyphs opens with a note between two ASCII SUBs,
  which corpus-engine's custom-extractor pages (`paged`) list in the
  document's `unreadable_pages` (`{page, reason}`), not in its text.
  A colour space pdf-extract cannot build (DeviceN, Indexed, a Separation)
  is read as DeviceGray, and a text operator in a font resource that is not
  there is dropped and counted in the note, where both panicked a page.

- **Fills in the embed client** (`sovereign-enrichment-build`
  `inference_client`): a batch request's timeout is 15 s and a second for
  each 2,000 bytes it asks to embed, where it was a fixed 15 s that 64 long
  code symbols passed on every retry; and an embedding value that is not a
  number (llama-server writes a NaN as `null`) is refused, where it was read
  as 0.0, so a server gone bad no longer fills a corpus with zero vectors.
- **A Fill in the paragraph chunker**: a chunk, the document's exact slice,
  is held to `max_chars` (FinanceBench had chunks of up to 79,841 bytes
  against 4,096, which the embedder refused).

And a build setting, not a recipe key: the dev profile builds `lance-index`
and `lance-linalg` at opt-level 3, as it already did `sha2`, because their
k-means trained the IVF centroids of SCDB's 9,409 chunks in 430 s of a 552 s
install, unoptimized (122 s with them optimized). The tests are
`records_tables::` and `recipe_keys::` in `corpus-engine/tests/main`, and
ceek-enrich's `hardening` and `pdf::tests`.

## 11. The charter, amended (unit `lean-charter`)

**`docs/TWO_SYSTEMS.md` §4.1** gains:

> 7. **A corpus is open files first, and lean.** Its documents, chunks and
>    embeddings are Parquet any reader can use without this engine; the
>    index is built from them, configured by the recipe, and deletable.
>    Every build reports its footprint, and the gate holds the default to a
>    cap that only goes down (operator, 2026-10-27; `docs/OPEN_LAYERS.md`).
>    *Test: publish a corpus; read each layer with DuckDB and `datasets`, no
>    engine installed; install it on a clean machine with no model call for
>    its chunks; delete the index and rebuild it from the layers; the
>    footprint and recall hold `quality/lean.toml`.*

**§4.2's glossary** changes:

- **Prebuilt / Snapshot** becomes "the published open layers with their
  manifest, file sha256s and embed space; the tar.zst index image is an
  optional shortcut".
- It gains **Layer**: "one of a corpus's open files: documents, chunks,
  embeddings". Not: the index.
- It gains **Footprint**: "the bytes a corpus keeps for each byte of its
  text, by part". Not: the source download.

**§4.3's `Snapshot` aggregate** becomes "the prebuilt: the open layers and
their manifest; the optional index archive; the install and restore".

**§4.4** gains:

| ID | Invariant | Held by |
|---|---|---|
| U-13 | A corpus's documents, chunks and embeddings are open layers in a versioned layout; the index is built from them and holds nothing they lack; a reader refuses an unknown layout version | the layer writer and reader, the rebuild-from-layers test |
| U-14 | A chunk's text is its document's slice, title-headed; its code-point span and content hash agree with the documents layer | the golden slice test |
| U-15 | A vector is keyed by the hash of the exact text embedded, in a stamped embed space; a build embeds only texts the layer lacks | the embeddings layer, the replay embedder |
| U-16 | Every build records its text bytes and reports its footprint by part; the default build holds `quality/lean.toml`'s caps and recall floor; a cut lowers a cap, a raise is the operator's | the `lean` gate row |

**§4.8's HuggingFace row** reads "the layer manifest, sha256s and embed
check".

`docs/LIFT_PLAN.md` §7 lists this doc, and the README's "Start here" table
points to it.

## 12. The order of work

These are step-two edits past upstream (`docs/LIFT_PLAN.md` §0). All twelve
landed, one commit each, and each passed `cargo xtask gate`; the L6 moves
carry them when those resume. A lifted file that came to differ from
upstream got its reason line on `quality/port-diffs.toml` in the same commit
(`scripts/port_census.py --check-diffs`).

| # | Unit | What | Check |
|---|---|---|---|
| 0 | `lean-charter` | §11's amendments; the LIFT_PLAN and README pointers | docs only |
| 1 | `embed-query-prompt` | served queries and build documents carry the embed space's prompts and EOS on the client side. `with_input_prep` has no caller (`oicp-client/src/lib.rs:522`), and ceek-serve sets `embed_model: None` (`ceek-serve/src/main.rs:211`); the daemon used to add them | a test that the posted query begins with the query prompt; recall measured with and without it on `sep` |
| 2 | `lean-footprint` | §5: `text_bytes` recorded; the report; `footprint.json`; `ceek-enrich footprint` | on this Mac's `wikipedia` and `sep`, the parts match `scripts/footprint_probe.py parts`; plant: a dataset with known unreferenced files |
| 3 | `lean-recall` | §6: the recorded questions; exact reference; the baseline over five builds of `sep`'s index from its existing vectors (no model) | the baseline committed as data, with its spread |
| 4 | `lean-gate` | §7: the fixture, the replay embedder, `quality/lean.toml` at today's values, the `lean` row | the four plants, each watched failing |
| 5 | `lean-compact` | the index store compacts and prunes at the end of its build (§8) | cap lowered; plant: compaction skipped |
| 6 | `lean-index-format` | Lance 2.2, zstd and miniblock on string columns, 2-byte vector column by `vector_element` | cap lowered; the floor holds; keyword results identical |
| 7 | `lean-documents` | the `documents` layer; `--until documents`; `texts/` replaced (§8) | align latency before and after; the existing align and verify tests unchanged |
| 8 | `lean-publish-text` | publish `documents` with the card, manifest, recipe and custody check (§9) | a test repo's layers read by DuckDB and `datasets`; plant: a personal-custody document refused |
| 9 | `lean-chunks` | chunkers return code-point spans; the `chunks` layer; the golden slice test | every fixture chunk equals `title_headed` of its slice; any chunker that cannot is named (the paragraph chunker rejoins with `"\n\n"`, `corpus-engine/src/chunkers/paragraph.rs:87-94`) |
| 10 | `lean-embeddings` | the `embeddings` layer keyed by `embed_hash`; lookup before embedding; resume from shards; the index built from the layers | a re-chunk re-embeds only new text; a build killed mid-way resumes at its shard; rebuild-from-layers reproduces the index |
| 11 | `lean-install` | install from layers; the `[prebuilt]` keys; the embed-space check before download | install on a clean data root makes no model call for chunks; a mismatched space refuses before downloading |
| 12 | `lean-publish-all` | landed: publish the `chunks` and `embeddings` layers; the snapshot shortcut; the offer to delete after a verified upload | landed: the published footprint reported; install-from-HF at `svrnmesh/corpus-engine-capstone` (manifest `1ac4c1fd…`), clean root, 2,844-record family, 948/948 placed citations, no pass calls |

**The ontology layer family** is `docs/ONTOLOGY_LAYERS.md`: the pass's
expensive output published beside the corpus as `ontology/<name>/`, keyed to
the evidence and the pass, installed and reused without re-running the pass.
Its unit (`lean-ontology`) landed after unit 12.

**Alongside** (all landed before the first large build):

- **Retry failed embeds:** landed. A failed embed is retried with backoff
  (three attempts, 250ms then 500ms) when the failure is the model call or
  the HTTP transport; a malformed request, a bad recipe or a dimension
  mismatch still ends the run at once. The engine's
  `embed_one_with_retry`/`embed_batch_with_retry` cover ingest and reindex;
  the clients keep their 503 `Retry-After` loop.
- **Stop re-downloading finished files:** landed. `bulk_download` runs its
  ZIP EOCD check only on a `.zip`; a finished `.bz2`, `.gz` or `.zst` is
  reused. A truncated zip is still caught and re-fetched.
- **Refuse instead of panicking:** landed. `make_extractor`/`make_chunker`
  return a `Recipe` error naming the cut family (the old code vertical,
  `tabular_atoms`, the described-asset vertical, the semantic/threaded/portal
  chunkers) or the bad recipe (an `html_sections` pattern that will not
  construct, a custom extractor kind nothing registered); ingest, reindex,
  `chunk_document` and the recipe test path carry the error.
- **Batch `ceek-enrich install`'s embeds:** landed. `DaemonInferenceClient`
  keeps one embeddings client instead of building one per call, and
  `embed_batch` posts the daemon's array `input` form in batches of 64;
  `ceek-enrich install` wires it as the engine's batch embedder. A
  two-document check embedded both texts in one request (29 ms).
- **Rewrite the getting-started guide:** landed. The guide uses
  `ceek-enrich`/`ceek-serve`, this repository's catalog paths and the actual
  verbs (install, publish, init/extract/resolve/build, ontology export), and
  the annotated template's header names the build command.

## 13. What this is not

- **A new core type or port.** The layers are the `CorpusStore` the charter
  already names, Lance stays the `IndexStore`, and the HF upload stays the
  Store.
- **A new hash.** `content_hash` and `embed_hash` are BLAKE3, and
  `text_sha256` is SHA-256, as today.
- **A typed schema per source.** Document fields stay one JSON column;
  typed columns per extractor are a later choice.
- **Content-derived chunk ids** (§4).
- **A 1-byte vector product.** A 1-byte or binary export, as Cohere ships
  beside its 4-byte vectors, is a later, separate export.
