# deep-research — the plan

> The two-system program plan is `docs/TWO_SYSTEMS_PLAN.md`; this is the
> DR execution detail. The U detail is `docs/PLAN_UNDERSTANDING.md`; the
> gates are `docs/GATES.md`; the layout is `docs/LAYOUT.md`. The design
> is `DESIGN.md`; the north star is `NORTH_STAR.md`. **Step 1 is the
> standalone system. Step 2 is the svrngs integration, a second effort.**
> Work before Step 2 must not depend on svrngs.

## Step 1 — the standalone system

### 1a. The system defined (done)

The repository, `NORTH_STAR.md`, `DESIGN.md`, `docs/INHERITANCE.md`,
`docs/FAILURES.md` and `docs/INTEGRATION_SVRNGS.md`. No code. The system
is a sibling; it links no svrngs or commonwealth-ai crate at runtime.

### 1b. The inventory

The loop is not a clean leaf. Before a fork, list what each module reaches
inside `sovereign-core` and the workspace:

| Reached | Why it matters |
|---|---|
| `runtime::grounding`, `number_words`, `quote_surface` | the gate's judge and the claim/quote checks |
| `setup_config` | the current host assumption; replaced by `HostConfig` |
| `traits::InferenceProvider`, `types`, `egress` | the model and custody boundary |
| `oicp::ShardingPrivacy` | the local-only posture; keep local |
| `corpus-index` | the estate read/write (`CorpusIndex::open`/`search`/`get_chunks`/`create_with_sharing`/`insert_batch`); fork the leaf |
| `corpus-engine`, `sovereign-recipes` | **not used** by the thin loop; the engine can produce the indexes the loop reads; drop |
| `corpus-engine-atlas-reader`, `understanding-vocab` | **not used** by the thin loop; the atlas is out; drop unless R7 is added |
| `corpus-engine-yield`, `corpus-engine-scip` | not used by the loop; drop |
| `sovereign-tools-base` | the search backend and extractor |
| `oicp-client` | the model client |
| `host-kit` | the run lock, the job table, the loopback guard |
| `kernel-types`, `quote-align`, `pdf-extract` | verdicts, quotes, PDF text |

For each: **leaf** (fork it), **replace** (a small owned type), or
**drop** (not used). The result is the fork list and a product-line
budget. The inventory is the first review; no code moves before it.

**The corpus engine boundary.** If the corpus engine is its own system
(`docs/CORPUS_ENGINE_BOUNDARY.md`), `corpus-index` is not forked: the
corpus, recipe, atlas, ontology, embed and prebuilt install are the
engine's, and the `ResearchPort` estate methods are a protocol client.
The `corpus-index` fork below is the bootstrap if the engine service is
not ready.

The corpus engine is the large half: its crate is 169,935 source /
127,640 product (42,295 tests); the full recipes + ontology + atlas +
enrichment + pipeline is 309,528 source / 244,998 product. The research
slice is 40,000–60,000 product; the full authoring system is not the
research provider's. The inventory pins the slice. The domain map and the
lift are `docs/CORPUS_ENGINE_MAP.md`: the core is the language + pipeline +
recipe + prebuilt/registry (~30–40k product; budget 30) and a 2–5k
service, with the Index/Search Store (16k) and Record/Read Store (19k) as
generic stores behind ports; the atlas/ontology is a separate ~100k+ lift;
the host/tooling/periphery are not the core.

### 1c. The fork

- Copy the loop modules, the HTTP surface, the wire types and the CLI
  verbs with `ported from commonwealth-ai <path>@<commit>` on every
  source file.
- Keep behaviour: the same tests, the same artifacts, the same verdicts.
  Rewrite only paths, imports and the host assembly. A behaviour change
  is a later commit.
- Replace `SetupConfig`/daemon targets with `HostConfig`.
- Split the providers: `judge` (local I), `embed` (local I), `draft` (G,
  local or frontier). The loop's single provider is the known defect.
- Move the job table into the service; remove the process global.
- Feature-gate the gym/mock deck for tests; retire the old CLI verb in
  favour of `dr-serve ask --local` and `dr ask --at`.
- The loop's tests pass in this repository with a mock port and a stub
  judge before any real model is called.

**Done:** the inherited loop's tests pass; the three providers are
distinct; the judge is local; the host config is the only resource
reader.

### 1d. The host and the service

- `HostConfig` in TOML; `dr-serve doctor` and `dr-serve card`.
- The live port: estate, search, fetch, draft, embed; the consent; the
  indexes; the run base.
- The corpus engine: the setup uses a group `kind=corpus` lend, starts a
  local `corpus-serve` + 0.6 GB embedder, or runs the first report
  without a shared estate. The 20-minute budget counts the local engine;
  the first report does not need it.
- The seven routes; the service-owned jobs; one at a time; the
  `max_seconds` timer; the run-dir view; the `capabilities` error.
- `dr-serve serve`/`ask --local`; the `dr` client; the service page.
- `max_consent`, `max_seconds`, `max_rounds`; a request above them is
  refused.

**Done:** a run from the page, the client and the CLI; the same report;
the same claim verdicts; a second run refused with a 409; the run
resumes.

### 1e. The standalone demo

A person asks a question of their own; a real model, a search backend and
a corpus; the report has a citation or a could-not-judge for every claim;
a source failure is named; a truncated run declares it; a resumed run
continues; the second ask cites the estate and the demo records what it
saved (the inherited zero-fetch collapse was not met).

**Bars:** every claim gated; every citation resolves; the failed source
named; the truncation on page one; the run replays from its artifacts;
the judge is local; a frontier draft (if used) is gated by the local
judge; the provider's setup is under 20 minutes; the asker's question is
under a minute; the words are the people's; the operator reads the report
and accepts it.

### 1f. The publishable estate

If the corpus engine is a sibling, the corpus half is its recipe and
`[prebuilt]`; this system's package is the report + research recipe +
the corpus recipe reference. The evidence/index/embed are the engine's.
The 95% share requires the engine (a group lend or a local one); the
first report does not. The no-engine report is a document, not an
estate.
The rest of this step describes the fallback if the engine is not
adopted; see `docs/CORPUS_ENGINE_BOUNDARY.md`.

- **The recipe** — id, question, report hash, parent, embed space,
  evidence manifest, sources with retrieval times/hashes/licenses,
  custody classes, system version. One file.
- **The bundle** — report.md/report.json/manifest.json, `evidence/`
  (content-addressed chunks with their ids), optional `index/`, README,
  `SHA256SUMS`. Default `mode = "evidence"`; `mode = "sources"` for a
  source whose license forbids bundling, with the report saying what could
  not be bundled.
- **`dr estate publish/install/list/info`** — the HuggingFace dataset
  store first; a local path/URL/tarball the same shape; `HF_TOKEN` from
  the environment, never in the bundle.
- **The contract** — the evidence is the artifact; the index is derived;
  the chunk ids are preserved; a renumbered rebuild is refused; the
  corpus's embed model must match the recipe's; a personal or peer chunk
  refuses to publish without the grant; the source licenses are named.
- **The riff** — an installed estate is read-only; a follow-up cites it;
  the new report names the parent; a child can be published.

**Done:** publish a run; install it on a clean machine from HuggingFace;
every citation resolves; a follow-up cites the installed estate and names
the parent; a personal/peer chunk refuses.

The budget may need a raise for 1f (600–1,200 lines); it is the
operator's, after an economizing pass.

## Step 2 — the svrngs integration (second effort)

### 2a. The card and the need

`kind=research`; the card (`web`, `corpora`, `max_seconds`, `max_rounds`,
`sees_questions`, `one_at_a_time`); the need (`want=research`,
`where=mine|group`, `web`, `corpora`). The only svrngs platform change is
the card field; the `kind` and the pantry adapter are app-level.

### 2b. The lend and the tenant

`svrngs share <port> --kind research --card … --limit 1`; the
`x-svrngs-key` owner; per-owner runs/jobs/shelf/report; the shared corpora
allowlist; the consent cap; no provider `run_dir`; the 409 does not name
another person's run.

### 2c. The report shelf

`apps/research/reports/<run-id>/` in the group's folder; the carried
`apps/research/` page lists and renders; the corpus stays on the machine
that built it. The service's page asks; the shelf keeps.

### 2d. Distribution

The group's page's `get/` with `dr-serve` and `dr` and `SHA256SUMS`; the
`dr-install.sh`; the pantry recipe (`pantry up research`) writes the
config from the live lends; the Podman Quadlet with `Network=host` if an
appliance. Never Docker.

### 2e. The integration demo

Four people, two postures, one report shelf; the page asks; the client
asks; the provider's service; the model/search lends; the tenant; the
report in the folder.

**Done:** the system stands alone; the integration adds the card, the
need, the lend, the shelf and the tenant; no svrngs crate is linked by
the system and no research code is in svrngs. The group's folder carries
the report and recipe, not the evidence or the index; a member installs
the estate from the store and riffs.

## What waits

| Waits | Trigger |
|---|---|
| the group's shared estate recipe/install | a group publishes a report + recipe and a member installs it from the store |
| a queue/fair-share | a second person is refused while a long run is in flight, counted |
| the frontier draft | the operator judges a local report worse than a frontier draft; the local judge and the grant are explicit |
| the phone page | the service page is used from a phone; no-install is the v0 |
| the report shelf | a group wants more than a Markdown file in the folder |
| updates from the group's page | a provider runs an old `dr-serve` after a fix, counted |
| an A2A wrapper | an app delegates a research task to another person's agent, counted |
