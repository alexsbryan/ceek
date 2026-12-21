# Rough edges

The code was lifted from a larger system, and some of that system's names
came along. They work, but they will look strange:

- **Two names, and old formats.** What this repository builds is ceek; many
  crates keep their working names (`corpus-engine-*`, `dr`, `u-*`), and
  comments still call the repository `corpus-engine-core`. Files ceek writes
  keep a `cec-` format name (`cec-answer/1`, `cec-atlas/1`, `cec-receipt/1`,
  `cec-manifest.json` and the layers' `cec` footer), so records written
  before the name changed still read.
- **Old environment names.** `SOVEREIGN_DAEMON_URL` is the model server,
  `SOVEREIGN_CLIENT_TOKEN` is the client token, and `SVRNMESH_DATA_DIR` or
  `SOVEREIGN_DATA_DIR` is the data root (default `~/.svrnmesh`).
- **Old config shape.** `dr`'s `config.toml` uses the old app's layout,
  `.gguf` paths included, even though only the file stem is read as a model
  id.
- **`svrn` and `ceek-enrich` in help text.** `ceek dr deep-research --help`
  prints `svrn deep-research`. `ceek --help`, each verb's usage line and the
  line `ceek mcp` prints when it starts say `ceek-enrich`, the engine's name
  in a source build; type `ceek`.
- **Recipes asked for elsewhere.** `ceek install <id>` writes the recipe
  shipped in the binary into `<data root>/recipes/` and fetches no recipe.
  The HTTP service's install by id first asks the original project's recipe
  repository on GitHub. A fetched recipe replaces the shipped one only when
  `crates/corpus-engine-recipes/registry.toml` carries its SHA-256 and it
  matches; no entry carries one, so the shipped copy installs. To avoid the
  request, post the recipe as `recipe_toml`, or put an override in
  `<data root>/recipes/`.
- **A record installed from layers.** `ceek install wessex-hoard-read`
  installs the read's claims without the reader's answer for each window,
  which published layers do not carry. A typed question the record states
  is answered with its quotes and tokens; a question no claim answers comes
  back `not searched`, where the store the reader built says `searched, not
  found`, and an answer's `Searched:` line counts 0 documents (seen on that
  record, 2026-12-20). The first question asked of such a record says so on
  stderr, in a line that starts `from layers:`.
- **Published layers carry the publisher's paths.** `publish` writes what
  the record holds, and three things in it name the folder the source was
  read in: every document id of a record read by the markdown reader
  (`file://` and the file's absolute path, so every citation shows it), and
  the source path in the published folder's `recipe.toml` and in its card.
  Anyone who publishes a record read from their home folder publishes that
  folder's name. `wessex-hoard-read` was read in a folder made for it,
  `/private/tmp/ceek-sample/`, for that reason, and its citations show that
  path (2026-12-20). Not fixed. The smallest change that would: the markdown
  reader names a document by its path inside the source, with no URL, as the
  `files` reader does (`corpus-engine/src/extractors/files.rs`), and
  `publish` writes the source path as the recipe gave it, not resolved.
  Records already read keep their ids until they are read again.
- **`sovereign-*` names.** Many crates keep the old prefix. The HTTP
  client's user agent names `sovereign.dev`.
- **Placeholder binaries.** In a source build, `u-serve`, `u-cli`,
  `dr-serve` and `dr-cli` print `not built`. Use `ceek`, or `ceek-serve`,
  `ceek-enrich` and `dr` built apart. The release's one program is `ceek`.
- **Model servers.** The model client follows the OpenAI API. ceek's guide
  names llama.cpp's `llama-server`, LM Studio and vLLM, and the client's
  docs name Ollama too. The runs recorded here used `llama-server` or the
  original system's model daemon, so treat LM Studio, vLLM and Ollama as
  untried until you try one.
- **Web crawling is off.** `web_crawl` is refused in this build. The
  upstream README describes a `robots.txt` policy for crawls; this port
  has no such code, and it does not need it while crawling is refused.

Renaming these is planned after the code is reshaped. A rename now would
break the port's line-by-line comparison with its upstream.

## Where this came from

This is a port of the corpus engine and the deep-research loop from
commonwealth-ai at `4b029d3d0`. It was lifted with their own tests and cut at
a service line, so both can run on their own. Every lifted file starts with
`ported from commonwealth-ai <path>@<commit>`.

The upstream docs for the corpus engine live in
`commonwealth-ai/ingest/crates/corpus-engine/` (`README.md`, `ATLAS.md`,
`ENRICHMENT.md`). They describe the wider original. This build cuts part of
it. `docs/LIVE_INVENTORY.md` is the record of what was cut and why.

Step one, the faithful port, closed on 2026-10-23 with its checks green
(`docs/LIFT_PLAN.md` §0):

```sh
cargo xtask gate                      # every test green
scripts/port_census.py --check        # every upstream test ported, or cut with a reason
scripts/port_census.py --check-diffs  # every lifted file is upstream's, or has a reason
scripts/zoracite-compare.sh           # an existing client sees no difference
scripts/dr-drill.sh                   # the poisoned-source drill gives the same verdicts
```
