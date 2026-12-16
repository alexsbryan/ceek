# deep-research — the design

> This is the only design in force. It answers to `NORTH_STAR.md`; where
> they disagree, this file is rewritten. `PLAN.md` is the order of work.
> The system is a sibling to svrngs, ersilia, eutropia and
> commonwealth-ai; it links none of them at runtime. The svrngs
> integration is a second effort in `docs/INTEGRATION_SVRNGS.md`.

## 1. What it is

A local deep-research system. A question becomes a corpus; the system
searches, fetches and reads into it, gates every claim it writes, and
returns a verdict-stamped report. The corpus outlives the report and
compounds.

The thesis is **corpus construction, not context-filling.** A cloud deep
research product reads the web in-context at frontier prices, per query,
and persists nothing. This system reads and enriches locally, stamps
provenance, keeps the estate, and gates the writing. The report is a
verified artifact where every claim carries a verdict, every citation
resolves, and every absence is named.

It is one service on loopback, one small client, one page. It is not a
platform.

## 2. The shape

```text
question + budget
        |
        v
  the loop (R0–R9, R11)  ──►  run dir (versioned artifacts)
        |  ^                        |
        |  |                        v
  ResearchPort (estate, web,   report.md / report.json / manifest.json
  fetch, draft, embed)              |
        |                           v
  host config: judge, embed,    the person reads it
  draft, search, corpora, runs
        |
        v
  dr-serve  ──  /v1/research (7 routes) + the service page
        |
        v
  dr (small client) or the page
```

The loop never reaches into corpus-engine, the search tools, the network
or a model client. It asks `ResearchPort`; the live port implements it.
The host config names the resources. The service exposes the job. The
clients only speak the wire.

## 3. The loop

R0 charter, R1 director, R2 estate survey, R3 gap auditor, R4
acquisition, R5 triage, R6 fetch/ingest, R7 enrichment, R8 synthesist,
R9 claim gate and renderer, R10 egress, R11 the flight recorder. The
controller is deterministic code; the model roles are explicit.

| Component | Class | Who may hold it | Failure posture |
|---|---|---|---|
| R0 charter, R2 listing/search, R4 search execution, R6 fetch, R7 thin enrichment, R9 render, R10 egress, R11 state/checkpoint, budget, custody | **C** control | code only | fail closed; absence recorded; a defect here is a stance violation |
| R2 embedding, R3 gate, R9 claim gate, the embed model | **I** instrument | calibrated **local** models | verdict integrity; four verdicts, never defaulted |
| R1 director, R4 query forming, R5 triage, R8 synthesis, the researcher notes | **G** generator | local or a frontier model | may waste budget or coverage; never mint a pass |

The full atlas/enrichment (R7) is not in the thin loop; the thin R7 is
the deterministic tag/custody join (C). If the atlas is added, its
derived evidence is G and must be tagged derived-vs-primary so the gate
can weight or exclude it.

**The razor.** A component may be G only if its worst output can waste
budget or reduce coverage — never mint a false green, never corrupt
evidence, never cross the custody boundary. Otherwise it is C or I.

**Three model roles, not one.** The host config names:

- **`judge`** — I; local, calibrated; the gate (`audit`, containment,
  corroboration). It is never a frontier model.
- **`embed`** — I; local; the corpus/retrieval space. The same embedder
  builds the index and the query.
- **`draft`** — G; local or a frontier endpoint; the director, the
  sections, the researcher, the synthesis.

The current inherited loop builds **one** provider and uses it for chat
and embeddings; `embed_model` is only the index label, and the same
provider judges what it wrote if it is a frontier. The host splits the
three. This is a correctness fix and a north-star requirement
(`NORTH_STAR` §3). The `ResearchPort` holds `draft`/`embed`; `run` takes
the `judge`; the audit uses the judge; the estate uses the embed; the
writing uses the draft. `dr-serve doctor` refuses a judge that is not
local, and the card says what the draft is.

The gate's four verdicts are `passed`, `failed`, `could-not-judge`,
`never-ran`. A judge that fails to run is could-not-judge, never passed.
A claim whose support is one origin is could-not-judge at the
corroboration floor; a claim whose specifics are absent from the
referenced chunks is downgraded; a claim whose support has unknown
provenance is refused. A failed claim is rendered with its flag, never
deleted. A could-not-judge is an open question.

## 4. The host

The host config is the one place the resources are named:

```toml
[models.judge]
endpoint = "http://127.0.0.1:PORT/v1"   # local only
model    = "qwen3-35b-a3b"

[models.embed]
endpoint = "http://127.0.0.1:PORT/v1"   # local
model    = "qwen3-embedding-0.6b"

[models.draft]
endpoint = "http://127.0.0.1:PORT/v1"   # local, or a frontier endpoint
model    = "qwen3-35b-a3b"

[search]
provider = "searx"          # or tavily | brave | duckduckgo
endpoint = "http://127.0.0.1:PORT/"

[corpora]
indexes = "/Users/ana/.local/share/deep-research/indexes"
shared  = ["house-rules"]

[runs]
base = "/Users/ana/.local/share/deep-research/runs"

[consent]
max = "public-web"          # the host's release cap

[limits]
max_seconds = 3600          # 0 = no cap
max_rounds  = 6             # 0 = no cap

[serve]
listen = "127.0.0.1:8099"

[estates]
store = "hf"                # or a local path/url
hf_token_env = "HF_TOKEN"
```

- `judge` and `embed` are local. `draft` may be a frontier endpoint; the
  card and the page say so; the egress grant and the local judge remain.
- The search backend is one of the existing backends, or a SearXNG
  endpoint. The key stays in the config (`0600`), never in a card or a
  report.
- `indexes` is the estate root; `runs` is the run base; `shared` is the
  corpora a service exposes (the standalone service can leave it empty;
  the tenant is the integration).
- `max` is the most releasing custody class the host will grant;
  `max_seconds`/`max_rounds` are the ceilings. A request above them is
  refused, not lowered.
- There is no `SetupConfig`, no daemon port, no mesh, no per-user data
  root assumed. The config is the host's; the `dr-serve` binary reads it.
- `estates` names the store for `dr estate`; `hf` reads `HF_TOKEN` from
  the environment. The token never enters a recipe, a bundle or a report.
- `dr-serve doctor` probes the three model endpoints' `/v1/models`, the
  search, the corpus root, the run base and the estate store. A failure
  is printed and is the `capabilities.error`, never a green.

## 5. The service

`dr-serve serve` mounts the loop's existing HTTP surface on loopback:

| Route | What it does |
|---|---|
| `GET /v1/research/capabilities` | can this host run research, with what; the error when it cannot |
| `POST /v1/research` | accept a run (202); one at a time; a second is 409 |
| `GET /v1/research/{job_id}/progress?after=N` | frames from the caller's cursor; the clocks |
| `POST /v1/research/{job_id}/abort` | raise the loop's abort flag; it lands on a truncated report |
| `GET /v1/research/runs` | the run shelf |
| `GET /v1/research/active` | the runs this service is driving |
| `GET /v1/research/runs/{run_id}/report` | the checked report projection |

The run dir is the single state source; the service reads the loop's own
ICD artifacts with the loop's own types, so schema drift is a compile
error. The job table is the service's, not a process global. One run at a
time is the GPU's; the 409 names the run in flight. `max_seconds` is a
timer that raises the abort; the loop's abort path already lands on a
truncated report with the truncation declared.

The service's root page is the no-install asker: ask, progress, report.
It is same-origin with the API. The service is single-user; the
`x-svrngs-key` tenant is the svrngs integration, not the core.

## 6. The clients and the package

- **`dr-serve`** — the service, the host config, the local `ask`, the
  page, `doctor`, `card`. It owns the loop. The provider runs it; a
  person who runs the loop themselves runs it.
- **`dr`** — the small client for `--at`: ask, status, report. It carries
  the wire types and an HTTP client, not the loop.
- **The service's page** — the ten-second ask for a person; no install.

The one thing that is one is the wire and the card:
`ResearchRequest`, `ResearchFrame`, `ResearchProgress`, `ResearchReport`,
and the `kind=research` card. The loop is not in the client.

## 7. The data

- **The config** — the host's; `0600`; the model refs, search, corpora,
  runs, consent, limits.
- **The run dir** — the flight recorder: `charter.json`, `plan.json`,
  `survey.json`, `gap-list-<round>.json`, `evidence-window-<round>.json`,
  `draft-<round>.json`, `verdict-set.json`, `budget-ledger.json`,
  `manifest.json`, `report.md`, `report.json`, `checkpoint.json`, the
  resume sidecar, the RACE page. Every boundary is a versioned artifact.
- **The corpus** — the estate indexes under `indexes/`; each run's
  fetched evidence becomes `dr-estate-<run-id>`; a later run cites it
  before going back to the web. The corpus is local; the report is
  portable. The corpus's embedding space is stamped with its embed model;
  the host's embed model must match. The system carries it in the estate
  listing and refuses a mismatch. The inherited loop embeds the query with
  its own model and does not carry the corpus's stamp; the gym's F27 names
  the gap.
- **The report** — Markdown for a person and JSON for a program; claims,
  verdicts, citations, `not_covered`, budget, consent, constitution. The
  report can be read without the corpus; the citations name the sources.
- **The budget** — `budget-ledger.json` in the run dir; fail-closed; the
  run says what it spent and what it did not cover.

## 8. The publishable estate

> **The preferred split.** If the corpus engine is its own system
> (`docs/CORPUS_ENGINE_BOUNDARY.md`), the corpus, recipe, index, atlas,
> ontology, embed space, chunk ids and prebuilt install are the engine's;
> this system's package is the report + a research recipe + a reference to
> the engine's corpus recipe. The section below is the fallback if the
> engine is not adopted: it must not become a second corpus engine.

A run's estate is a shareable artifact: **a report, a recipe and the
evidence.** The evidence is the artifact; the index is derived. The
report's citations name the evidence's chunk ids; the install preserves
them. A bundle that renumbers the chunks is refused, and a corpus built
with a different embedder than the recipe's is refused.

A published bundle is:

```text
README.md            the dataset card: question, report summary, recipe, parent, license
report.md            the checked report
report.json          claims, verdicts, citations, not_covered, budget, consent
manifest.json        sources fetched, sources failed, what was not covered
recipe.toml          the contract (below)
evidence/            the window's chunks, content-addressed, with ids, sources, times, custody
index/               optional; the embed-space index, or the install rebuilds it
SHA256SUMS
```

The recipe:

```toml
v = 1
id = "dr-estate-<run>"
question = "…"
report = "report.md"
report_sha256 = "…"
parent = "hf:org/parent@<rev>"     # optional; the estate this one was built on

[embed]
space = "qwen3-embedding-0.6b@<rev>"
dim = 1024

[evidence]
mode = "evidence"                  # or "sources" when a license forbids bundling
root = "evidence/"
manifest = "manifest.json"

[[sources]]
url = "https://…"
retrieved_at = "2026-10-21T…"
sha256 = "…"
license = "…"
custody = "public-web"

[custody]
classes = ["public-web"]           # only what may be published

[license]
bundle = "CC-BY-4.0"
sources = ["…"]

[system]
version = "0.1"
```

The commands:

```sh
dr estate publish <run-id> --repo hf:<org>/<repo> [--private]
dr estate install hf:<org>/<repo>[@<rev>] [--index published|rebuild]
dr estate list
dr estate info <id>
```

- **Publish** exports the run's window evidence and report, writes the
  recipe (with the parent and the embed space), hashes the bundle, and
  uploads it to the store. It refuses a bundle with a personal or peer
  chunk unless the run's grant covers it, and it names the sources'
  licenses.
- **Install** fetches the bundle, verifies `SHA256SUMS`, the report hash,
  the evidence manifest and the embed space. It installs the evidence
  under the recipe's corpus id, reuses the published index when the space
  matches, else rebuilds it from the evidence with the pinned embedder.
  The report's citations resolve to the evidence, not to the index.
- **Riff** — an installed estate is read-only. A follow-up run cites it
  as a corpus; its new report can be published with `parent = the
  installed estate`. The chain is the lineage; each child adds evidence.
  No central catalogue: the store is an address (HuggingFace first, a
  local path/URL/tarball the same shape), and a report + recipe is a
  link.

The default bundle carries the **evidence**, because the report's
citations must resolve after the web moves. Where a source's license
forbids redistribution, the recipe may set `mode = "sources"` and carry
the source reference instead; the install fetches the source under the
reader's acceptance, and the report says what could not be bundled. The
two modes are one contract: the report, the recipe and the custody are
always there; only the evidence's location changes.

The store is not a platform: the system has no catalogue, ranking or
discovery. A person shares the link where they talk; the group's folder
carries the report and recipe, not the evidence or the index. The
svrngs integration's shelf lists the reports and recipes; a member
installs the estate from the store and riffs. The corpus is local again.

## 9. The failure model

The system's failure posture is in the north star; the inherited measured
failures are `docs/FAILURES.md`. The rules:

- **Four verdicts.** An empty window is never-ran; a judge that did not
  run is could-not-judge; a failed claim is shown; a passed claim has a
  citation and a containment/corroboration check. No default.
- **An empty estate is searchable.** The web leg runs; the estate being
  empty is not a refusal.
- **An empty search result is a record.** A blocked backend is named, not
  an error that kills the run.
- **Budget exhaustion transitions to synthesis.** A run at its round
  limit lands on a truncated report, not a dead state.
- **A failed source is named.** A 404, a timeout, a refused content
  admission; the manifest lists it.
- **A model or backend down is named.** The capabilities/doctor says it;
  the run fails with the sentence; the report is not faked.
- **The judge's failure is could-not-judge.** Never a pass.
- **The run resumes.** The checkpoint is written after every round; the
  resume restores the config and verifies the charter hash; a mismatch
  refuses.
- **A frontier draft is a G.** It can be used only with a local judge;
  the evidence window is what it sees; the consent is recorded.
- **Unknown provenance never releases.** The egress refuses with the
  class and the missing grant.

## 10. Non-goals

No model registry or marketplace. No mesh or membership. No distributed
inference. No cloud dependency. No central catalogue: the estate store is
an address, not a registry; no ranking or discovery. No frontier judge.
No accounts. No app SDK. No scheduler or queue (v0 is one run at a time).
No money, kudos or reputation. No research code in svrngs and no svrngs
code here. The svrngs integration is a second effort: a card, a need, a
pantry recipe, a report shelf and a tenant. The group's report shelf is
the group's, not this system's.

## 11. The lineage

The loop, the HTTP surface, the wire types and the measured failure
lessons are forked from commonwealth-ai:

- `svrn/crates/sovereign-core/src/deep_research/` — 26,227 lines (15,042
  product, 11,185 tests), at `4b029d3d0`;
- `svrn/crates/sovereign-daemon/src/research_http.rs` — 632 product;
- `svrn/crates/sovereign-cli/src/deep_research_cmd.rs` — 710 product;
- `shared/crates/sovereign-contracts/src/daemon_wire/research.rs` — 294;
- `svrn/docs/specs/DEEP_RESEARCH.md`, `research/deep-research/SPINE.md`,
  and the demo's records — the thesis, the trust classes and the
  failures.

Behaviour is kept first; paths and imports are rewritten; every source
file carries `ported from commonwealth-ai <path>@<commit>`. The system
owns the slice, never the whole `sovereign-core`; the inventory of what
the loop reaches is `docs/INHERITANCE.md`. The old CLI verb retires; the
gym is feature-gated for tests; the daemon, the desktop view, the mesh
and the `SetupConfig` are not carried.

The system's own code is the host, the service, the client, the page, the
card and the `dr estate` publish/install. The loop is the tested engine.
The `corpus-engine` and `sovereign-recipes` are not carried; the estate
recipe is the system's own contract, not the engine's ingest recipe. The
new code is what a reader reads first.

## 12. The size

The inherited engine is 15,042 product lines. The host, the service and
the three-provider split are about 2,600; the `dr` client 300–500; the
service page 300–600; the config/doctor/card 500–900; the publish/install
(`dr estate`, the HF client, the recipe and the evidence bundle) 600–1,200.
The system's own code is about 4,600–6,200; the loop is reused. The first
product budget is 21,000 lines, the tests apart; the publish/install is a
later step and may raise it (the operator's, after an economizing pass);
the inventory may move it by naming
what the loop reaches (`runtime::grounding`, `number_words`,
`quote_surface`, `setup_config`, `traits`, `egress`, `corpus-index`,
`tools-base`, `oicp-client`, `host-kit`, `kernel-types`, `quote-align`,
`pdf-extract`). The test budget follows the inherited tests. A raise is
the operator's, after an economizing pass, as in svrngs.

## 13. The first milestone

The standalone service, not the svrngs integration:

1. the loop forked, its tests passing in this repository, with a mock
   `ResearchPort` and a stub judge;
2. the host config; the three model refs; the live port; the
   service-owned jobs; the run-dir view;
3. `dr-serve serve`/`ask`/`doctor`/`card`; the `dr` client; the page;
4. a real model, a search backend and a corpus; a report with every claim
   gated; a source failure named; a truncated run declared; a resumed
   run; the estate answering a re-ask;
5. the publishable estate: publish a run, install it on a clean machine
   from the store, every citation resolves, and a follow-up cites the
   installed estate and names the parent.

The demo is a person asking a question of their own, reading the report.
The svrngs integration starts only after this works, in `PLAN.md` Step 2.
