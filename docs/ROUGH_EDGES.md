# Rough edges

The code was lifted from a larger system, and some of that system's names
came along. They work, but they will look strange:

- **Two names, and old formats.** What this repository builds is ceek; the
  repository and many crates keep their working names (`corpus-engine-*`,
  `dr`, `u-*`). Files ceek writes keep a `cec-` format name (`cec-answer/1`,
  `cec-atlas/1`, `cec-receipt/1`, `cec-manifest.json` and the layers' `cec`
  footer), so records written before the name changed still read.
- **Old environment names.** `SOVEREIGN_DAEMON_URL` is the model server,
  `SOVEREIGN_CLIENT_TOKEN` is the client token, and `SVRNMESH_DATA_DIR` or
  `SOVEREIGN_DATA_DIR` is the data root (default `~/.svrnmesh`).
- **Old config shape.** `dr`'s `config.toml` uses the old app's layout,
  `.gguf` paths included, even though only the file stem is read as a model
  id.
- **`svrn` in help text.** `dr deep-research --help` prints
  `svrn deep-research`.
- **Recipes fetched from elsewhere.** Installing by id first fetches the
  recipe from the original project's recipe repository on GitHub, checked
  against the SHA-256 in `crates/corpus-engine-recipes/registry.toml`. The
  bundled copy is only a fallback. To avoid the fetch, post the recipe as
  `recipe_toml`, or put an override in `<data root>/recipes/`.
- **`sovereign-*` names.** Many crates keep the old prefix. The HTTP
  client's user agent names `sovereign.dev`.
- **Placeholder binaries.** `u-serve`, `u-cli`, `dr-serve` and `dr-cli`
  print `not built`. Use `ceek-serve`, `ceek-enrich` and `dr`.
- **Model servers.** The model client follows the OpenAI API, and its docs
  name vLLM, Ollama and llama.cpp server. The end-to-end runs here used the
  original system's model daemon, so treat the other servers as untried
  until you try one.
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
