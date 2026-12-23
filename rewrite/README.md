# ceek rewrite experiment

This is a separate Rust 1.95 workspace with its own lockfile. Give each corpus a new root, a directory of UTF-8 Markdown files or one prepared `.jsonl` file, and a JSON recipe. Only a fresh model reading needs a local inference server.

For parallel work, see the [Eutropia queue](../ralph/next/ceek-breadth/README.md). From the repository root, run `cargo xtask rewrite` for the offline checks. The full `cargo xtask gate` includes them.

## North Star

**Keep the evidence. Make decisions reproducible from it.** A model proposes readings once. A saved corpus must answer questions, reopen citations and support a second investigation with the model turned off.

1. **Keep decisions in Rust.** `corpus-protocol`, `ceek-records`, `ceek-evidence` and `ceek-research` use `#![no_std]` with `alloc`. They own values and decisions. The host owns model calls and run files. The corpus adapter owns source and storage I/O. Research sees only a read-only port over a pinned snapshot.
2. **One writer per root.** Checkpoint each document by exact record and bound recipe. Publish a verified immutable snapshot by replacing `CURRENT` atomically. An interrupted build leaves the previous snapshot usable. Readers stay pinned across edits. Stores, run files and journals explicitly unlock at the end of the write, so a child process cannot prolong the lock by inheriting its descriptor. A competing writer still fails immediately.
3. **Separate durable evidence from derived state.** Keep original records, custody, recipe, admitted readings and manifest together. Rebuild the index from those layers. Save a run's plan, pinned revision and completed rounds together. Derive spending from those rounds. A report can never become source material.
4. **Bound the model's authority.** Every declared field needs an answer array, including explicit empty arrays. Rust checks that each value occurs verbatim in its cited paragraph and derives Unicode offsets. An invalid reply rejects the document. A valid citation alone leaves semantic support for a model reading `Unknown`. A scoped miss says only what this reader returned.
5. **Make reuse explicit.** The host copies the complete readings and originals of admitted documents, preserving custody and the parent revision. A new question can use facts the first question never asked about. This operation needs no inference.

The research controller mutates only its own run after a round succeeds. The current host serves its read port entirely from memory. To check the four core crates separately from the host, run the following with the Wasm target installed.

```sh
cargo check --locked --target wasm32-unknown-unknown \
  -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research
```

## Read with a local model

The two `model.json` files declare scope, fields and their meanings. Neither contains extraction patterns or answer keys. The same [adapter](crates/ceek/src/model.rs) implements [`Reader`](crates/ceek-records/src/lib.rs) in both cases. Only use a trusted, non-forwarding server. It receives the document text and field definitions. The client connects to loopback with proxies and redirects disabled.

Start a compatible llama.cpp build in one terminal. Set `WEIGHTS` to the local GGUF first.

```sh
llama-server -m "$WEIGHTS" --alias qwen4-35b-a3b-t-r10 \
  --host 127.0.0.1 --port 19371 --ctx-size 4096 --parallel 1 \
  --reasoning off --no-webui --offline --no-warmup
```

From this directory in another terminal, run the [live test](crates/ceek/tests/local_model.rs) in empty stores or keep a corpus for later.

```sh
export CEEK_READER_MODEL=qwen4-35b-a3b-t-r10 CEEK_LOCAL_READER_PORT=19371
cargo test --locked --test local_model -- --ignored --nocapture

work=$(mktemp -d)
cargo build --locked -p ceek
for name in falkirk wessex; do
  target/debug/ceek --root "$work/$name" build "fixtures/$name/model.json" \
    "fixtures/$name/source" --reader-model "$CEEK_READER_MODEL" \
    --local-reader-port "$CEEK_LOCAL_READER_PORT"
done
# Stop the server here.
target/debug/ceek --root "$work/falkirk" ask tram.cost
target/debug/ceek --root "$work/wessex" ask coin.material --value gold
```

The stamp includes the served model ID and a digest of the prompt, schema, paragraph format version and generation settings. The server must echo the requested ID. Give changed weights a new ID. The client cannot detect a server silently switching weights under the same name. Each document must fit one request. There is no fallback reader.

### Measured on Qwen4 35B A3B

Two fresh builds using the local `t-r10.gguf` variant at temperature zero produced the same revisions. The weights' SHA-256 was `416428b3d311d9077538902adac20dfc1122e41f222e3f0dc3ea166cc8753d50`.

| Fixture | Live result | Replay with inference stopped |
| --- | --- | --- |
| Falkirk, 5 files | 7 expected values and source files, including £214,000 contract and £223,400 final cost | Rebuilt the index, paused and resumed research, then recovered all four follow-up values from four saved originals. All four verdicts remained `CouldNotJudge`. |
| Wessex, 20 sections | 7 specimen materials and 7 author mentions, each in the expected section | Reinstalled the package, reopened Offa and Coenwulf gold citations, and found no Efe author attribution across all 20 sections. |

The live test reopens all 21 findings. A separate paraphrased account with changed figures returned £154,200 and £163,700 for contract and cost. These checks cover the named fixtures and values. They do not establish general accuracy or validate every generated subject label.

## One offline session: prepared records to verified output

A recipe with `split_headings: false` can also build one explicit `.jsonl` file. Each record carries `id`, `content` and `url`; other string, bool and exact-integer fields become metadata. Build uses the same command as Markdown sources. `--metadata` is refused with a `.jsonl` source so record fields are never silently overwritten.

From this directory, this session runs offline against synthetic records and empty roots. It builds the CLI, selects candidates, pages every group, verifies and installs a package, and verifies and renders local research output.

```sh
cargo build --locked -p ceek
bin="$PWD/target/debug/ceek"
work=$(mktemp -d)
cat > "$work/recipe.json" <<'JSON'
{
  "corpus": "synthetic-demo",
  "scope": "Synthetic prepared records for the offline demo",
  "custody": "Personal",
  "split_headings": false,
  "ontology": { "fields": { "record.cost": "One" } },
  "rules": [
    { "field": "record.cost", "pattern": "cost (?<value>£[0-9]+)", "subject": "record" }
  ]
}
JSON
: > "$work/records.jsonl"
for i in $(seq 0 92); do
  printf '{"id":"doc-%02d","content":"synthetic candidate record %d cost £%d","url":"https://example.test/doc-%02d","author":"Ada","bucket":"bucket-%02d"}\n' \
    "$i" "$i" "$((100 + i))" "$i" "$((i % 12))" >> "$work/records.jsonl"
done
printf '%s\n' '{"id":"other","content":"synthetic candidate record outside cost £999","url":"https://example.test/other","author":"Grace","bucket":"bucket-00","only":"x"}' >> "$work/records.jsonl"
"$bin" --root "$work/r" build "$work/recipe.json" "$work/records.jsonl" > "$work/reference.json"
```

`select` prints the pinned `at` revision, the full `total` counted before limiting, and the ordered `ids`. Here ten IDs are shown from 93 matches. A limited result is a candidate list, not proof of absence. Keys are checked against the full pinned document set, so a key carried only outside the match is a true zero rather than an unknown key.

```sh
"$bin" --root "$work/r" select --field author=Ada --contains candidate --limit 10
"$bin" --root "$work/r" select --field author=Ada --field only=x --limit 5
"$bin" --root "$work/r" select --field only=x --limit 5
```

`groups` reuses the same validation and matching. It prints the pin `at`, the all-match `matched` and `missing` counts, `total_groups`, and the requested page of `counts` ordered by key. Missing keys differ from present empty values. `--offset` defaults to zero and neither paging option changes the totals. These two pages cover all 12 groups; their counts sum to 93. The final query groups by `only`, which is known from the full pin but carried by no matching record, so all 93 matches are missing and `total_groups` is zero.

```sh
"$bin" --root "$work/r" groups --field author=Ada --contains candidate --by bucket --offset 0 --limit 10
"$bin" --root "$work/r" groups --field author=Ada --contains candidate --by bucket --offset 10 --limit 10
"$bin" --root "$work/r" groups --field author=Ada --by only --limit 10
```

Pack, verify read-only and install into an empty root. `verify-package` checks a package against an explicit reference; `--root` is optional for this command and is never created. Repeating the selections and group pages in the installed root returns the same `at` revision, IDs, totals and counts.

```sh
"$bin" --root "$work/r" pack "$work/package" > "$work/packed.json"
"$bin" verify-package "$work/package" "$work/packed.json"
"$bin" --root "$work/clean" install "$work/package" "$work/packed.json"
"$bin" --root "$work/clean" select --field author=Ada --contains candidate --limit 10
"$bin" --root "$work/clean" groups --field author=Ada --contains candidate --by bucket --offset 0 --limit 10
```

Run local research in the installed root, verify it against the separate plan, and render deterministic Markdown. `verify-run` opens the report's pinned revision, never the current one, and replays every committed round; an unfinished or paused checkpoint is refused rather than accepted as a final report. `render-verified` requires a finished, replay-verified run, reopens every witness at that same pinned revision, and prints the question, revision, budgets, gaps, claims with verdicts and reasons, and numbered citations with quotes, origins and custody. Both commands refuse a tampered quote, a forged verdict or a changed plan.

```sh
cat > "$work/plan.json" <<'JSON'
{
  "question": "What do the synthetic records cost?",
  "targets": [{ "field": "record.cost" }],
  "searches": 12,
  "fetches": 40,
  "rounds": 3
}
JSON
"$bin" --root "$work/clean" research "$work/plan.json" "$work/run" > "$work/report.json"
"$bin" --root "$work/clean" verify-run "$work/run/report.json" "$work/plan.json"
"$bin" --root "$work/clean" render-verified "$work/run/report.json" "$work/plan.json" > "$work/report.md"
```

`resume` and `reuse` call `Run::verify` against the pinned snapshot before writing, so an internally inconsistent checkpoint is refused even with a valid checksum, leaving the run and any reuse destination untouched.

## One binary: CLI, MCP, chat, HTTP and live pages

The release binary `ceek` carries the same typed host dispatcher over four
client adapters and the live viewer. Every host operation in `capabilities`
is reachable from every adapter. `describe` is a read-only report of a root's
`corpus`, `scope`, `current` pin, held `revisions` and `missing_media: "absent"`
(v1 has no media layer, and the absence is named). `open-document` is an exact
read by `at`, `document` and `record_hash`: a missing selector is refused before
I/O and a mismatched hash is refused with no digest-only fallback.

Offline commands from this directory (synthetic records, empty roots, no model
or socket except the private loopback listener):

```sh
# Continuing with the offline session's $bin and $work:
cat > "$work/consult.json" <<'JSON'
{ "text": "synthetic candidate record 0 cost £100", "stretch": null, "limit": 10 }
JSON
cat > "$work/calls.json" <<JSON
[ { "id": "call-1", "type": "function",
    "function": { "name": "describe", "arguments": "{\"root\":\"$work/r\"}" } } ]
JSON
"$bin" --root "$work/r" describe
"$bin" --root "$work/r" map --group-by bucket --time-by date > "$work/map.json"
jq '.at' "$work/map.json" > "$work/pin.json"
jq '.documents[0]' "$work/map.json" > "$work/doc.json"
"$bin" --root "$work/r" open-document --at "$work/pin.json" doc-00 \
  "$(jq -r '.record_hash' "$work/doc.json")"
"$bin" --root "$work/r" explore --contains candidate --by bucket --limit 10
"$bin" --root "$work/r" claims
"$bin" --root "$work/r" consult "$work/consult.json"
"$bin" --root "$work/r" survey "$work/r" --field author=Ada
# MCP stdio (default read-only; add --write to permit mutations).
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | \
  "$bin" --root "$work/r" mcp
# Recorded OpenAI-style chat tool calls from a JSON array file.
"$bin" --root "$work/r" chat "$work/calls.json"
# Loopback HTTP and the live viewer (default read-only; --write opts in).
"$bin" --root "$work/r" serve --bind 127.0.0.1:9842
```

Open `http://127.0.0.1:9842/map?root=$work/r`, `/explore` or `/claims` for the
viewer; `?synthetic=1` still selects the explicit synthetic port. The server
embeds `index.html`, `app.js`, `port.js`, `style.css` and serves the three
views at their exact paths. `port.js` maps the viewer's read port onto the HTTP
routes and joins an exact `reopen` with `open-document` so live claims and map
documents show their exact highlighted span in context. `serve` and `mcp`
allow the working directory and any explicit `--root`; both default to
read-only and require `--write` for mutating operations. A non-loopback bind
address is refused before a socket is created.

### Operation matrix

The CLI command name is the operation name (kebab case), with these aliases and
flags: `keep` = `keep-query`, `archive` = `inspect-archive`, `build --refresh`
= `refresh`; `serve`, `mcp` and `chat` are local adapters, not host operations.
Every operation is an MCP and chat tool with the same kebab-case name (for
example `describe` and `open-document`). Over HTTP, `capabilities`, `progress`,
`corrections` and `describe` are `GET /v1/capabilities`,
`GET /v1/corpus/{progress,corrections,describe}?root=...`; `recipe-test` is
`POST /v1/recipe/test`; every other operation is
`POST /v1/corpus/<operation>` with a JSON body of its named arguments. The
client operation list therefore matches the host manifest exactly on CLI,
MCP/chat and HTTP.

## Run the four cases with the pattern reader

From this directory, run the tests and build the local binary.

```sh
cargo test --workspace --locked
cargo build --locked -p ceek
```

The tests include a real child process killed at five publication points and after the first research checkpoint. The CLI test runs without inherited environment variables. To repeat the workflow by hand, use the same shell for the following commands.

### 1. Build, ask and reopen

```sh
bin="$PWD/target/debug/ceek"
work=$(mktemp -d)
mkdir "$work/source"
cp fixtures/falkirk/source/*.md "$work/source/"
"$bin" --root "$work/a" build fixtures/falkirk/recipe.json "$work/source"
"$bin" --root "$work/a" ask tram.cost > "$work/receipt.json"
"$bin" --root "$work/a" rebuild
jq '.answer.rows[0]' "$work/receipt.json" > "$work/row.json"
jq '.cite' "$work/row.json" > "$work/pin.json"
"$bin" --root "$work/a" read "$work/pin.json"
"$bin" --root "$work/a" check "$work/row.json"
```

Only the two JSON selections need jq. The £223,400 final cost differs from the £214,000 contract. Change only the row's value to £223,401. The citation still opens, and the typed check reports a contradiction. With `--citation-only` support remains unassessed.

### 2. Interrupt and reuse

```sh
"$bin" --root "$work/a" research fixtures/falkirk/first.json "$work/first" --step > "$work/round1.json"
"$bin" --root "$work/a" resume "$work/first" > "$work/complete.json"
"$bin" --root "$work/a" reuse "$work/first" "$work/saved"
"$bin" --root "$work/saved" research fixtures/falkirk/second.json "$work/second" > "$work/followup.json"
```

The first plan asks about the contract, final cost, opening ridership, incline and conversion date. Five searches lead to five exact reads across four documents. The host copies these original documents with their origins and custody into a new local corpus. The CLI test moves the first corpus and run away before asking the second question.

The follow-up locates £223,400, 2,314,807 passengers, Amelia Voss and £88,500. The last two facts were outside the first plan. Each has one origin, so the verdicts remain `CouldNotJudge`. The tests also exercise corroboration, duplicates and an insufficient budget. See `report.json` for audited claims, quoted sources and gaps.

### 3. Read and reinstall Wessex

```sh
"$bin" --root "$work/w" build fixtures/wessex/recipe.json fixtures/wessex/source
"$bin" --root "$work/w" pack "$work/package" > "$work/reference.json"
"$bin" --root "$work/clean" install "$work/package" "$work/reference.json"
"$bin" --root "$work/clean" ask coin.material --value gold
"$bin" --root "$work/clean" ask attribution.scholar --value Efe
```

The first answer gives the Offa and Coenwulf coins. The second reports no matching attribution in the declared reading of 20 sections. The rules look for dated scholars in headings. This is a scoped statement about that rule. Efe also appears in the text as a moneyer. A missing field reader or deferred document precludes a negative finding.

### 4. Change a record

```sh
echo '{"act-and-construction.md":{"edition":"B"}}' > "$work/meta.json"
"$bin" --root "$work/a" build fixtures/falkirk/recipe.json "$work/source" --metadata "$work/meta.json"
"$bin" --root "$work/a" compare "$work/receipt.json"
"$bin" --root "$work/a" read "$work/pin.json"
"$bin" --root "$work/a" build fixtures/falkirk/recipe.json "$work/source"
"$bin" --root "$work/a" compare "$work/receipt.json"
```

Metadata alone flags the receipt while the answer remains the same. Restoring the original inputs clears the flag. Edit the amount in the temporary Markdown copy and build again to see both flags change. Prior citations continue to open their exact revisions.

## Boundaries and limits

- Only the host links the research and corpus packages. The research controller accepts a read-only port. An immutable snapshot implements reads. The shared protocol carries identities, coverage, questions, citations, evidence and refusals.
- Recipes declare field cardinality, explicit identity aliases, scope and either model field descriptions or regular-expression captures. A typed query specifies a field and optional subject and value. A disagreement on a single-valued field retains the conflicting rows. There is no natural-language query interpretation, general graph traversal, vector search or model judge.
- A manifest pins the Parquet documents, recipe, reading and expected field index digest. This v1 uses Unicode scalar offsets and explicitly has no embedding space. A writer locks the root, reuses matching per-document checkpoints and promotes one complete generation by atomically replacing `CURRENT`. On interruption an unreferenced directory may remain. The current experiment retains all history. Data and indexes must fit in memory.
- The research question is a label for explicit query targets. The local survey finds matching rows, then each round opens a share of the outstanding evidence. Budget accounting applies to committed local reads. `--step` pauses after a checkpoint. The host saves original sources only when `reuse` is requested. Claims need matching typed evidence from at least two different declared origins with different document text. File names supply origins for Markdown imports. This heuristic cannot establish independent authorship.
- Use trusted local data and keep package references separately. Digests detect changes relative to an expected reference. They do not authenticate a publisher or protect against replacement of both data and reference. No old formats, remote publication, live web, or DRB evaluation are included.

## Fixture provenance

The five fictional sources are unmodified files from `commonwealth-ai@ea3a689895203d0cac282889b833616d7293f8a8`, tree `research/deep-research/demo/demo11/source` (`c4529210ce9a3d2ac87bb29265addc6bbf822560`). Wessex is the raw `crates/corpus-engine-recipes/wessex-hoard-doc/wessex-hoard.md` from ceek at `35b6628`, Git blob `04e09868c339389f5251267e4ebdf7b7d9abf6d5`. Both repositories use AGPL-3.0-or-later. Recipes, targets and Rust code in this workspace are new.
