# The service: ceek-serve

`ceek-serve` serves the corpus engine over HTTP. By default it listens on
`127.0.0.1:9842`. It is built from source; the release's one program,
`ceek`, does not carry it.

## Start it

```sh
cargo build -p ceek-serve --bin ceek-serve
SOVEREIGN_DAEMON_URL=http://127.0.0.1:9741 \
  target/debug/ceek-serve --data-dir ~/corpora --embed-model qwen3-embedding-0.6b
```

| Setting | What it does |
|---|---|
| `--data-dir DIR` | Where the engine keeps `recipes/` and `indexes/`. Without it the engine is off, and every named corpus answers "unavailable". |
| `--embed-model MODEL` or `CEEK_SERVE_EMBED_MODEL` | The embedding model. Required with `--data-dir`. There is no default: start refuses and names what is missing. |
| `--bind ADDR` or `CEEK_SERVE_BIND` | The listen address. Default `127.0.0.1:9842`. |
| `SOVEREIGN_DAEMON_URL` | The model server, an OpenAI-compatible `/v1` endpoint. Start refuses if it is absent. |
| `SOVEREIGN_CLIENT_TOKEN` | If set, every call must carry it. If unset, the server answers loopback only and says so at start. |

## Routes

| Route | What it does |
|---|---|
| `POST /v1/knowledge/search` | Hybrid search over installed corpora |
| `GET /oicp/v1/capabilities` | The manifest: what this host serves and where |
| `POST /oicp/v1/corpus/install` | Install a corpus by recipe id, or from a full `recipe_toml` |
| `GET /oicp/v1/corpus/progress` | Progress per corpus, up to `complete` or `failed` |
| `POST /oicp/v1/recipe/test` | Dry-run a recipe |
| `GET /oicp/v1/text/{text_sha256}` | A stored text, by digest. Takes `start`, `end`, `context` and `corpus`; optionally selects an exact current or archived record (below). |
| `POST /oicp/v1/align` | Where a quotation stands in the stored texts, and how it differs |
| `POST /oicp/v1/verify` | Judge a passage's claims against the same texts |
| `/oicp/v1/verify/correction` | Where corrections to verify verdicts are taken. They go to a journal. |

### Exact-record text reads

To reopen a citation, use its `text_sha256` in the existing text URL path and
supply all four query fields: `corpus`, `source_id` (the pin's `document`),
`ordinal`, and `record_sha256` (the pin's lowercase hex metadata fingerprint).
Use `start` and `end` for the cited code-point span as usual. The lookup
matches the current and retained records of that readable corpus. It returns
`404` with `record not held` when the exact record is absent; it never substitutes
another record with the same text. Partial or malformed selectors return `400`.
When `source_id`, `ordinal` and `record_sha256` are all omitted, `corpus` remains
a hint and digest-only reads behave as before.

## Limits

- Request bodies are capped at 8 MB and must arrive within 30 seconds.
  Corpus install has its own, larger cap.
- `align` and `verify` read a corpus's stored texts, and a prebuilt
  snapshot may not carry them. `federalist-starter`'s snapshot does not, so
  install it from source instead: post its recipe without the `[prebuilt]`
  table, as `scripts/flow.sh` does.

## On disk

```
<data root>/
├── indexes/
│   ├── _downloads/              acquired source files, kept so downloads resume
│   └── federalist-starter/
│       ├── _corpus_meta.json    the authoritative record: id, embed model, dimensions
│       ├── chunks.lance/        the table, with its vector and full-text indexes
│       └── …
└── enrichment/
    └── federalist-starter/
        └── answers.jsonl        every model answer enrichment asked for
```

The directory names are for humans. `_corpus_meta.json` is the record that
counts.

## Embedding models

Each index records the embedding model it was built with. Opening it with a
different one fails with `IncompatibleEmbedding`, so a search never mixes
vectors from two models. Keep one embedding model per data root.
