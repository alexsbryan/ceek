# Inheritance — what is forked, what it reaches, what is left behind

The loop is commonwealth-ai's deep-research system at
`4b029d3d0ff56b2846bd4a424e14d03359f491e4`. This is the inventory the
fork starts from; it is not a rewrite. The campaign's
`docs/PORT_MANIFEST.md` consolidates this with the U side; the S0 unit
table is `docs/PORT_INVENTORY.md`; the per-file expansion is each port
row's first commit.

## What comes over

| Piece | Source | Size |
|---|---|---|
| The loop (R0–R9, R11-thin) | `svrn/crates/sovereign-core/src/deep_research/` | 26,227 (15,042 product, 11,185 tests) |
| HTTP job surface | `svrn/crates/sovereign-daemon/src/research_http.rs` | 651 (632 product) |
| CLI verb | `svrn/crates/sovereign-cli/src/deep_research_cmd.rs` | 751 (710 product) |
| Wire types | `shared/crates/sovereign-contracts/src/daemon_wire/research.rs` | 294 |
| The spec | `svrn/docs/specs/DEEP_RESEARCH.md` | the thesis, trust classes, roster |
| The spine | `research/deep-research/SPINE.md` | the five mechanisms and the bars |
| The demo record | `research/deep-research/demo/README.md` | the measured failures |

Every source file lands with `ported from commonwealth-ai <path>@<commit>`.
The edition, rustfmt policy and clippy allowances stay upstream's until a
change replaces them. Behaviour changes only after the port, in commits
that say what changed; a diff against upstream shows what this system
changed.

## What the loop reaches

The `deep_research` modules are not a clean leaf. They call into
`sovereign-core` and the workspace:

| Reached | Used for | Fork stance |
|---|---|---|
| `runtime::grounding` | the judge's grounding gate and `scan_unsupported_specifics` | fork the slice |
| `runtime::number_words` | the one number-word reader | fork |
| `runtime::quote_surface` | the quote guard / alignment | fork |
| `setup_config` | the local daemon endpoint, models, search, indexes | **replace** with `HostConfig` |
| `traits::InferenceProvider` | chat/embed | keep as a small owned trait or the client interface |
| `types::Custody`, `egress` | the custody classes and the one egress boundary | fork; it is the trust story |
| `oicp::ShardingPrivacy` | the local-only posture | keep local-only; no mesh |
| `corpus-index` | the estate read/write: `CorpusIndex::open` / `search` / `get_chunks` / `create_with_sharing` / `insert_batch` | fork the read/write leaf — or, if the corpus engine is a sibling, use its protocol and do not fork it |
| `corpus-engine`, `sovereign-recipes` | building a corpus from a recipe | **not used by the thin loop**; the engine can produce the indexes the loop reads, but the loop creates the run-close `dr-estate` directly; drop |
| `corpus-engine-atlas-reader`, `understanding-vocab` | the atlas/enrichment | **not used by the thin loop**; the thin `enrich.rs` is tags + custody; drop unless R7 is added |
| `corpus-engine-yield`, `corpus-engine-scip` | runtime yields / code graph | not used by the loop; drop |
| `sovereign-tools-base` | the search registry, orchestrator, HTML/PDF extract | fork the slice or replace with a thin backend |
| `oicp-client` | the OpenAI/daemon client | fork or own a small client |
| `host-kit` | the run lock, job table, loopback guard | fork the leaves |
| `kernel-types` | the four verdicts, Custody | fork |
| `quote-align` | the quote checker | fork |
| `pdf-extract` | the PDF text | an external crate; keep |
| `understanding-vocab` | the atlas vocabulary, if the thin loop uses it | fork if used |

The first task is to turn this table into the exact fork list: **leaf**,
**replace**, or **drop**. The loop's `Cargo.toml` dependencies are the
starting point; a module that reaches a large part of `sovereign-core` may
be replaced by a smaller owned type. No code moves before the list is
reviewed. This is the inventory outranking the plan.

If the corpus engine is its own system, this table changes: the corpus,
recipe, atlas, ontology, embed and prebuilt install are the engine's, and
this system's `ResearchPort` estate methods are a protocol client. See
`docs/CORPUS_ENGINE_BOUNDARY.md`. The `corpus-index` fork is the bootstrap.

One finding already: the estate is **not** a `corpus-engine` dependency.
The `deep_research` modules import `corpus_index` only — `CorpusIndex`
opens, searches and reads chunks, and `create_with_sharing` /
`insert_batch` write the run-close `dr-estate` directly. The only
`corpus-engine` mentions are comments and the gym's F27 row. The engine's
on-disk format (`chunks.lance`, `_corpus_meta.json`) is the contract, so
an index built by `sovereign corpus ingest` is readable; the engine is one
producer, not the loop's runtime. Recipes are not used by the thin loop.

The one estate dependency that is **not** structural in the inherited
loop is the embedding space: the engine stamps the corpus's embed model at
ingestion, but `CorpusEntry`/`EstateListing` do not carry it, and
`estate_search` embeds the query with the host's model. A corpus built
with a different embedder is retrieved incoherently; the gym's F27 names
the stamp as corpus-engine's, not a loop-port shape. The standalone system
carries the embed model in the estate listing and refuses a mismatch.

## What is left behind

- the daemon's other routes, the mesh, the desktop deep-research view, the
  `svrn` CLI, and `SetupConfig`;
- the `sovereign-daemon` host and its job table; the service owns its own;
- the old `sovereign-cli deep-research` verb; `dr-serve ask --local` and
  `dr ask --at` replace it;
- the gym/mock deck from the product build (feature-gated for tests);
- any frontier judge: the loop's single provider is split into
  `judge`/`embed`/`draft`, and the judge is local;
- `corpus-engine` and `sovereign-recipes`: the thin loop does not use
  them. The estate recipe this system publishes is its own contract; the
  engine may produce a corpus in the same on-disk format, but it is not
  carried.

No commonwealth-ai crate is linked after the port. The system is a
sibling; the original is read for fixes and the pair is listed in this
document until the fork diverges. A fix on either side is seen on the
other; a divergence is named.

## What the system adds

- `HostConfig`: the three model refs, the search, the corpora, the runs,
  the consent cap, the limits;
- the live port wired to the host, not `SetupConfig`;
- the service-owned job table; the seven routes; the run-dir view;
- `dr-serve` (the service, the local ask, the page, `doctor`, `card`);
- `dr` (the small `--at` client);
- the service page (the no-install asker);
- the card;
- `dr estate`: the publish/install of a report + recipe + evidence; the
  HuggingFace dataset store; the parent chain; the evidence/index
  contract;
- the standalone tests and the demo.

## The tests

The inherited tests come with the loop: the gate's red-first cases, the
fetch/custody tests, the synthesis and render tests, the checkpoint and
state tests. The demo's failures (`docs/FAILURES.md`) become the new
system's regression tests before the behavior changes. The gym is the
mock surface for the standalone demo; it is feature-gated out of the
product build.

## The size

The inherited loop is 15,042 product lines. The host, the three-provider
split and the service are about 2,600; the client 300–500; the page
300–600; the config/doctor/card 500–900; the `dr estate`
publish/install 600–1,200. The first product budget is 21,000 lines, the
tests apart; the publish/install is a later step and may raise it (the
operator's, after an economizing pass). The new code is what a reader
reads first; the loop is the tested engine.
