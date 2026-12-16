# The eutropia campaign — the two systems as a queue

**Resumed 2026-10-23 as L6, on `main` (operator: "the point of this is to
build generalized tooling").** This is the 30k core extraction
`docs/LIFT_PLAN.md` names L6, "an internal refactor of the live slice",
started now. Its source is this repository's live crates (`sovereign-core`,
`corpus-engine`, `oicp-client`, …, which `ceek-serve` and `ceek-enrich` run),
not commonwealth-ai: each row **moves** a unit out of its live crate into
its campaign crate, behaviour preserved, points every caller at the new
home and deletes the old site in the same row, so no unit has two homes
and every landing is on the path the product runs. The queue branch
carries `main` (merged 2026-10-23); its landings reach `main` by the
operator's merge of `eutropia/core`.
The boundary is `docs/TWO_SYSTEMS.md`; the milestone map is
`docs/TWO_SYSTEMS_PLAN.md`.

## 0. What changes, and what does not

The boundary survives. The invariants survive. What changes is how the work
is cut, sequenced and held:

| The plan | The campaign |
|---|---|
| P0 — the founding decisions | `s0-repo` and `s2-change`; the operator's acts |
| P1 + P2 — the two cores | `s1-skeleton`: the frames + the tracer |
| P3 — the walking skeleton | the **tracer** demo |
| P4 + P5 — the adapters and live port | `r1-derisk` lanes, then the extrusion orders |
| P6 — the golden | `g1-golden` |
| P7 — `core-v1` | `f1-freeze` |
| P8 + P9 — the periphery and svrngs | the next campaign; out of this one |

The P0–P9 plan stays as the **milestone map and the risk source**. The
campaign is the **execution**: one queue, one repository, one gate, the
orders as rows, the laws as the operator's ratified statements.

## 1. The campaign repository (one; confirmed)

The operator confirmed **one campaign repository**, with the two systems as
separate crates. The previous plan's three repositories would have meant
three queues and cross-repo rows, which eutropia's queue does not carry:

```text
<campaign>/
  crates/
    corpus-protocol/      the shared wire types, the client, the version
    u-core/               the U language: corpus, recipe, ontology, records,
                           reader, pass, query, snapshot, ports, refusals
    u-index/              the Index/Search Store (the corpus-index port)
    u-read/               the Record/Read Store (the atlas-reader port)
    u-source/             the source/content packs (shared with DR)
    u-pass-*/             the pass packs
    u-serve/              the protocol server; composes the core + periphery
    u-cli/                the admin: build, enrich, snapshot, install
    dr-wire/              the research wire types
    dr-core/              the loop, the gate, the report, the run dir
    dr-live/              the corpus client, search/fetch/models, the host
    dr-serve/             the routes, the jobs, the page
    dr-cli/               the `dr` client
  xtask/                  roles, doors, names, laws, reds, plants, freeze,
                           change, notbuilt
  quality/                ROLES.toml, laws.toml, DOORS.tsv, notbuilt.toml,
                           frame/
  orders/                 the orders
  demo/                   the tracer, the de-risk, the golden, the plants
  spec/ONTOLOGY.md        the change rule, the lifecycles, the laws table
  ralph/next/<label>/     the queue: STATE.md and queue.toml
```

The roles gate is the no-link gate:

- `u-core` and `dr-core` are separate roles; each may depend on
  `corpus-protocol` and its own wire/types, never on the other's core.
- `corpus-protocol` depends on nothing in the workspace but the foundation.
- The **foundation** (operator, 2026-10-23) is plain types both systems use
  and neither owns: ids, hashes, errors, the model messages (the live
  `kernel-types`, and the slices of `oicp-types` and `sovereign-contracts`
  both reach). It depends on nothing; every role may depend on it. It
  carries no logic of either system, so it is not a channel between them.
- The stores, source, passes and live port are `adapter`; they depend on
  their own core and the protocol, never on the other system.
- The services and CLIs are `app`; they compose their own system.
- The `xtask` is backstage.

The split into two repositories is a **deployment option**, not an
execution need. The crates are already isolated; the roles gate holds the
boundary; the protocol is the only crate the two systems talk through, and
the foundation the only plain types they share. The campaign runs one
queue because eutropia's queue is per repository, and the cross-system
dependency is a row dependency, not a cross-repo one.

## 1.1 The port, not a greenfield

The campaign is a **refactoring campaign with a new boundary**, not a
greenfield and, since 2026-10-23, not a port. The engine, the loop, the
stores, the passes and the source packs are this repository's live crates,
lifted from commonwealth-ai `4b029d3d0` by `docs/LIFT_PLAN.md`'s L1-L5.
They are **moved**, not copied or regenerated:

- a moved file keeps its `ported from commonwealth-ai <path>@<commit>`
  line, and its pair in `scripts/ports.py` takes the campaign crate's path
  as its destination; the live crate's file is deleted in the same row and
  its callers use the new home (a re-export at the old path only while a
  caller outside this repository needs it, named where it stands); the
  edition, rustfmt policy and clippy allowances stay upstream's until a
  change replaces them;
- the rows landed before 2026-10-23 copied commonwealth-ai's files beside
  the live ones; `cec-dedup-dr` pointed the live callers at the copies and
  deleted the live originals (`docs/PORT_INVENTORY.md`, "One home"), and a
  unit found in two homes is a move not finished. One residue waits on
  the operator: the contract slice dr-core carries is still a copy of
  `sovereign-contracts`/`kernel-types`/`oicp-types`, which the U's live
  crates link;
- the port keeps behaviour first: the inherited tests come with the code,
  and a behaviour change is a later row that says what changed;
- the fork map is `docs/PORT_MANIFEST.md`; the exact S0 table — source
  unit, destination crate, **lift / adapt / replace / drop**, the tests,
  the order — is `docs/PORT_INVENTORY.md`; the operator reviews it at `s0`
  before any code moves; the inventory outranks the plan;
- the new code is the **seam**: the two-system boundary, the read-only
  protocol, the roles and gates, the host config/doctor/setup, the three
  model roles, the plugin test, the services and pages. That is the
  generative share, about **10–15k of the campaign's ~75–90k**, not the
  bulk;
- the de-risk lanes run the **ported tests first**; a lane measures a seam
  or a UX, not a reimplementation of the engine;
- `scripts/ports.py` lists the source/destination pairs; a `port` gate
  refuses a source file without the provenance and a source file absent
  from the manifest. The `drop` list is named, with why.

The scaffold's frame is therefore **discovered** from the source and
lifted, not invented: the closed sets, tokens, refs, verbs and config keys
are the existing ones, pinned. The only new frame is the seam.

The **queue** is the campaign's `ralph/next/<label>/`; its `queue.toml`
names `cargo xtask gate` as the land check; the `merge-check` runs the
gate. The campaign is the first real queue for `dev/eutropia` once its
tracer is ready; until then, ralph runs the same orders. The campaign
never links eutropia; it runs on it.

## 2. Step 0 — the scaffold

The scaffold fixes the frame once: the crates and roles, every closed set,
the tokens, the refs, the verbs, the config keys, the gates and the
instruments. It builds the **thinnest real path through every adapter**;
everything else returns a typed `NotBuilt`, and every demo exits 3 until
its layer lands.

### `s0-repo` — the frame, the gates, the queue

- The repository, license (the operator's), toolchain, rustfmt, CI.
- The workspace and roles; the `corpus-protocol`; the `xtask` gates
  (`roles`, `doors`, `names`, `notbuilt`, `laws`, `reds`, `plants`,
  `freeze`, `change`), each watched red on a planted violation.
- The queue (`ralph/next/<label>/`, `queue.toml`, the merge check), the
  campaign file (commonwealth-ai's campaign plumbing), the `AGENTS.md`,
  `spec/ONTOLOGY.md`, `quality/`.
- The exact fork list (`docs/PORT_INVENTORY.md`): the source units, the
  destination crates, the lift/adapt/replace/drop stance, the tests and
  the landing order; the operator reviews it before code.
- The operator's name, license, repository and grant.

### `s1-skeleton` — the port, the frames and the tracer

- The **frames are discovered from the source and lifted**. The U frame:
  `CorpusState`, `PassState`, `QueryKind`, `Custody`, `SourceKind`, the
  `Refusal`; the tokens `CorpusId`, `ChunkId`, `RecordId`, `RecipeHash`,
  `EmbedSpace`, `OntologyVersion`, `PrebuiltSha` (content-addressed,
  private fields); the `CorpusRef`, `Recipe`, `Record`, `Query`, `Answer`;
  the verbs `corpus build/enrich/search/snapshot/install/status/doctor`;
  the config keys. The DR frame: `RunState`, `RoundState`, `Event`,
  `Action`, the `Refusal`, the `Verdict` (minted only by the gate),
  `Egress`, the `ReportState`; the tokens `RunId`, `ReportId`, `Citation`
  (minted only by the reader/gate), the `Report` (sealed); the verbs
  `ask/status/report/estate/doctor`; the config keys.
- The **DR loop is the fork**: `deep_research` 26,227 source / 15,042
  product / 11,185 tests; its gate slices; the HTTP/CLI/wire; the tests
  move with it.
- The **U core is the lift**: the ontology, the records/RESOLVE/derived,
  the reader, the pass contract, the typed query, the recipe/snapshot; the
  tests move with them.
- The **protocol** is the new seam: `capabilities`, `open`, `search`,
  `chunks`, `records`, `query`, `status`; the refusals; the version; the
  types lifted from the contracts/vocab where they fit.
- The **fixture and the tracer**: 10 documents, a 3-term ontology, a
  recipe, an in-memory `IndexStore`/`RecordStore`, a `DocumentPass`; the
  DR loop with a stub `ResearchPort`, a stub draft and a local stub judge;
  a question, two claims, one passed and one could-not-judge, the report,
  the citations. The refusals: a mismatched embed, a missing chunk, an
  ungrounded claim.
- Every unbuilt act returns `NotBuilt`; the `notbuilt` ratchet counts it;
  the demos exit 3 until their layer lands.

### `s2-change` — the laws and the frame

- `spec/ONTOLOGY.md`: the change rule, what exists, the identities and
  lifecycles (the corpus, the run), the laws table rendered from
  `quality/laws.toml`.
- `quality/laws.toml`: the **forever invariants**, grouped from the 34
  `GATES.md` rows into ~15 statements (the corpus identity/prebuilt; the
  derived records; the pass; the query/custody/refusals; the DR charter/
  flight recorder; the gate; the judge/egress; the report; the package;
  the cross-system; the no-link; the version). Each law has its
  Held-by (a test, a forgery, or `(to build)`) and a plant.
- `xtask laws`, `xtask reds`, `xtask plants`; `xtask freeze` (the frame's
  closed sets, the tokens, the golden vectors: the recipe keys, the
  `CorpusRef`/report manifests, the protocol vectors, the `status --json`,
  the config keys, the verbs); `xtask change` (Fill, Law, Addition,
  Alteration, Architecture).
- The operator's two acts: ratify the laws' statements and the frame's
  first rendering. From then on, every landing is classified.

## 3. Step 1 — the de-risk

Each risk that would sink the operator's experience gets a **verdict with
its numbers**, against a bar registered before the data. Each lane's first
commit records the risk, the prior measurement, the pass bar, and the
failing input. A failed verdict names the design change, landed before
anything builds on that shape.

### The UX risks

| # | What would sink it | The lane builds | Pass bar (pre-registered) | Failing input (watched red) |
|---|---|---|---|---|
| UX-1 | The provider never reaches a first question in 20 minutes | the host config, `doctor`, the setup, the local model/corpus | a clean machine to a first question ≤20 min, the big download included; every missing resource named | a missing model/endpoint is defaulted; the setup hangs without a named failure |
| UX-2 | The report is prose, not a gated artifact | the real gate, the citations, the local judge, the renderer | every claim one of four verdicts; every citation resolves; an invented figure fails; a source failure named; the judge local | an invented figure passes; a citation to a missing chunk resolves; a frontier key flips a failed claim |
| UX-3 | The estate cannot be installed or re-asked | publish/install, the prebuilt, the follow-up, the parent | install on a clean store; every citation resolves; a follow-up cites it and names the parent; a mismatch refuses | a renumbered rebuild installs; a follow-up cites the old corpus; a personal chunk publishes without the grant |
| UX-4 | The core is not done; every new capability reopens it | a new pass, source, store, domain and corpus through the plugin test | each adds no core code; the change gate reads Fill; the surface diff is empty | a new pass needs a core type; the change gate reads Addition |
| UX-5 | The two systems need a shared runtime | the protocol client/server; the no-link | the DR uses only the protocol; a mismatch refuses; the roles gate passes; no shared U/DR crate | the DR imports U; a shared crate appears; the roles gate fails |

### The architecture risks

| # | What would sink it | The lane builds | Pass bar | Failing input |
|---|---|---|---|---|
| A1 | The U language cannot hold the ontology/records/query at 30k | the U core: the ontology, the records/RESOLVE/derived, the reader, the pass, the query | the fixture corpus and the U laws; the core ≤30k; no store/pass/source in it | the core needs a store/pass; the size/no-link fails |
| A2 | The pass/reader port is the wrong shape | `DocumentPass` then a real pass | a pass writes typed records with no core change; the registry/checkpoint/namespace hold | the real pass needs a new core field/type |
| A3 | The protocol v0 misses what the DR reads | the protocol; the DR client | open/search/chunks/records/query/status suffice for the report; the mismatches refuse | the DR needs a build/enrich/snapshot/install route |
| A4 | The real gate/citations cannot pass on a real corpus | the real gate in `dr-live` | the UX-2 bar on a small real corpus; the same draft gives the same verdicts | the judge is not local; a claim is ungrounded; a citation does not resolve |
| A5 | The prebuilt/embed check is not enough | the snapshot/install | a clean-store install; the embed/ontology/renumber mismatch refuses | a different embedder installs; a renumbered rebuild installs |
| A6 | The real sources/formats break the corpus | the source/content packs (HTML/PDF/office/OCR) | a real recipe builds a corpus from the chosen sources; an unknown format is named | an unknown format is silently dropped |
| A7 | The roles/no-link is only a convention | the roles gate, the names gate | a forbidden edge fails; the protocol is the only shared crate | a forbidden dependency passes |

The lanes run as `r1-derisk`; the ported tests run first, and a lane's bar
is a seam or a UX, not a reimplementation. The measurements are JSON lines
under `bench/r1/<lane>/`; the four verdicts; one run is not a rate. The
failed verdicts change the design first; the campaign stops if UX-1, UX-2,
UX-5, A1, A3 or A4 fail with no answer.

## 4. Step 2 — the extrusions

Each order fills the frame one concern at a time. It adds no crate, edge,
token, enum variant, verb or config key; the change gate must classify its
diff as **Fill**. A wider need is a scaffold amendment, landed in the
design first and ratified by the operator.

| Wave | Orders | Lands (lift/adapt first; seam second) |
|---|---|---|
| 0 | `s0-repo`, `s1-skeleton`, `s2-change` | the repository, the fork list, the frame, the tracer; the laws and the frame ratified |
| 1 | `r1-derisk` | the UX and architecture verdicts; the first real setup, report, install |
| 2 | `u1-stores`, `u2-source`, `d1-live` | the lifted Index/Search and Record/Read stores; the source/content packs; the DR live corpus/models/routes |
| 3 | `u3-pass`, `u4-serve`, `g1-golden` | the lifted first pass; the U service/CLI; the golden corpus/report; the install/follow-up |
| 4 | `f1-freeze` | `core-v1`: the laws held, the sizes, the no-link, the demos, the operator's sign-off |
| 5 | `p1-passes`, `p2-authoring`, `p3-analysis`, `p4-code/update/sharding/sync/PII/assets`, `p5-inference/HF` | the periphery, each its own budget and plugin test |
| 6 | `sv1-svrngs` | the card/need/pantry/shelf/tenant; the group demo |

The campaign's **done-when**: the two cores and the protocol; the first
stores, source and pass; the U service; the DR live port; the golden
corpus/report; the install and follow-up; the ported tests passing with
behaviour preserved; the port pairs in `scripts/ports.py`; the laws held;
`core-v1` frozen; the core's roadmap ended. The **periphery and svrngs are
the next campaign**. The campaign is the core done, not the whole 245k.

**Stop the campaign if:** the U core cannot hold 30k without a design
change; the protocol cannot serve the DR without an admin route; the real
report cannot meet the gate/citations; the two systems need a shared
runtime; or the 20-minute setup cannot be met. Each is a design question
for the operator, not a row.

## 5. The laws, the frame, the freeze

The **forever invariants** are `quality/laws.toml`: the operator's
statements, each held by a test/forgery and a plant. `docs/GATES.md` is the
detailed 34-row matrix; the laws group it into ~15 statements the operator
ratifies. A law's verdict is held, failed, could not judge, or never ran;
a `(to build)` cell is never ran, counted by the `notbuilt` ratchet.

The **frame** is what something outside depends on: the closed sets, the
tokens, the refs, the verbs, the config keys, the wire, the law
statements, the gates. `xtask freeze` snapshots it; `xtask change`
classifies every diff:

- **Fill** — a `NotBuilt` built, a store/source/pass added: no act;
- **Law** — a Held-by filled: no act;
- **Addition / Alteration** — a new closed-set variant, key, verb or
  record field: the operator's frame act;
- **Architecture** — a new crate, role edge or door: the operator's.

The **plugin test** is the change gate's Fill: a new pass, source, store,
domain, model, app or corpus adds no core code. The **freeze** at
`core-v1` is the frame's snapshot and golden vectors; after it, a core
change is an invariant fix or a compatibility-versioned amendment, not a
feature.

## 6. The demos and the operator

The demos: the **tracer** (the fixture corpus and the report, one
machine); the **de-risk** (the first 20-minute setup, the first gated
report, the install/follow-up); the **golden** (a real corpus, a real
report, the prebuilt on a clean store, the follow-up and the parent); the
**freeze** (the laws held, the sizes, the no-link, the operator's
sign-off). A demo exits 3 until its step lands; it reads never-ran, not
failed.

The operator's touchpoints: the campaign name, license and repository;
reviewing the fork list; approving the orders; ratifying the ~15 law
statements and the frame's first rendering; the real data/spend for the
de-risk; the first real report's acceptance; the freeze; the merges. The
agents propose; only a person approves.

## 7. Level of effort

Sized from the measured code, not judgment:

- The two cores + the protocol: U ~30k, DR ~21k, protocol ~2k = ~53k
  product; the first stores/source/pass/service/live port ~20k; the
  golden and the tests; the campaign ~75–90k code.
- **Most of that is lifted, not generated.** The DR loop is 15,042
  product of inherited code; the U core is the ontology/records/reader/
  query lift; the stores, source and first pass are lifts. The generative
  seam is ~10–15k. The port manifest pins the split.
- The rows are therefore not the sibling's ~300-line generation rows:
  ~40–60 port/adapt rows (a directory lift + its tests + the seams),
  ~20–30 seam/gate rows, ~10–15 measurement rows, ~10–15 review/operator
  rows; ~80–120 rows, not 250–300. The manifest pins the count.
- The de-risk's runs are measured time, not code: the setup/report/install
  lanes are hours, the real corpus runs are days, the freeze is a session.
  The wall clock is the queue's; a three-lane pool is weeks, not months.
- The full periphery (the passes/domains, authoring, analysis, code,
  update, sharding, sync, PII, assets, inference, HF) is the next
  campaign; the full corpus engine is ~245k. The campaign is the core and
  the first estate.

## 8. The open decisions

1. **The exact fork list.** `docs/PORT_INVENTORY.md` is the S0 table;
   the per-file expansion inside each unit is the port row's first commit.
   The operator reviews it before code.
2. **The campaign's scope.** Recommended: the core + the first adapters +
   the golden + `core-v1`; the periphery and svrngs are the next campaign.
3. **The names.** The system and campaign names are the operator's;
   `deep-research` and `understanding` are working labels.
4. **The laws' grouping.** Recommended: ~15 statements over the 34
   `GATES.md` rows.
5. **The runner.** `dev/eutropia` once its tracer is ready; ralph runs the
   same orders until then.
6. **The license and the campaign repository.**
