# The two-system plan — operationalizing the charter

> The charter is `docs/TWO_SYSTEMS.md`; this is the milestone map. The
> **execution** is `docs/EUTROPIA_CAMPAIGN.md` (draft): one campaign
> repository, the scaffold/de-risk/extrude method, the orders and the
> laws. The port map is `docs/PORT_MANIFEST.md`: the campaign lifts the
> loop, the corpus/understanding code and the stores; the new code is the
> seam. The doctrine is §2.1: a closed, done core and an evolving
> periphery. The gates are `docs/GATES.md`; the layout is
> `docs/LAYOUT.md`; the wire is `docs/PROTOCOL.md`. The DR execution
> detail is `PLAN.md`; the U detail is `docs/PLAN_UNDERSTANDING.md`.

## 0. The operating model

Three repositories, two cores, one protocol:

- `deep-research` — the DR core, the host, the service, the client, the page.
- `understanding` — the U core, the service, the CLI, and the peripheral
  stores, packs, passes and authoring as separate crates.
- `corpus-protocol` — the only shared code: the wire types, the client
  and the version. No runtime, store, model or engine.

The core is **closed**; the periphery is **open**. The plan ends the
core's roadmap at P7 (`core-v1`); P8 is the periphery's roadmap; P9 is
svrngs.

The control is the invariant matrix in `GATES.md`: every invariant has a
test, a plant, and a milestone. A gate passes only when its plant has
failed. The proof is the demo; the budget is the size gate; the freeze
is a signed deliverable.

**One decider per question:** `TWO_SYSTEMS.md` for the boundary;
`PROTOCOL.md` for the wire; `GATES.md` for the invariants; this plan for
the order; `LAYOUT.md` for dependencies; `PLAN.md` /
`PLAN_UNDERSTANDING.md` for each system's execution. The operator holds
the budgets, the trust floor, the freeze and every raise.

## 1. P0 — the founding decisions (docs only)

No code moves until these are signed:

1. **The repos and crates** (`LAYOUT.md`): the two systems and the
   protocol; the core never links a periphery crate; the DR never links
   U; the only shared crate is `corpus-protocol`.
2. **The protocol v0** (`PROTOCOL.md`): the read surface the DR uses
   (`capabilities`, open/info/search/chunks/records/query/status). The
   admin (build/enrich/snapshot/install) stays U's CLI/service; the DR's
   run never builds a corpus. The wire is versioned and read-only for the
   DR.
3. **The core surface** (`TWO_SYSTEMS.md` §2.1): the closed set of
   types, operations, refusals and ports, per system.
4. **The gates** (`GATES.md`): DR-1..12, U-1..12, X-1..10; the size,
   no-link and plugin gates; the freeze checklist.
5. **The first demo** (§3, P3): the walking skeleton. The golden demo
   is P6.
6. **The budgets**: U core **30,000** product; DR core **21,000** (the
   first budget; the charter says ~20,000); protocol **≤2,000**; the
   periphery separate. Tests apart; a raise is the operator's after an
   economizing pass.
7. **The owners**: one owner per track (U, DR, protocol); the periphery
   owners named as they start; the operator signs the freeze.

**Deliverables:** `PROTOCOL.md`, `LAYOUT.md`, `GATES.md`,
`PLAN_UNDERSTANDING.md`, this plan; the `README`/`AGENTS`/`PLAN`
pointers. **Gate:** the operator signs the seven; the protocol v0 is
frozen; no code.

## 2. The milestone map

| # | Track | Deliverable | Gate | Core budget |
|---|---|---|---|---:|
| P0 | docs | the founding decisions | the operator signs; no code | — |
| P1 | U | the language + in-memory doubles + the fixture corpus | U-1..U-12 (the ones the fixture holds); the plugin test; the no-link; the size | ≤30k |
| P2 | DR | the loop + the gate + the report + a stub corpus | DR-1..DR-12 (the ones the stub holds); the no-link; the size | ≤21k |
| P3 | both | the walking skeleton: U core + DR core + the protocol + the fixture | X-1..X-10 at skeleton level; the protocol conformance; the first demo | no new core |
| P4 | U periphery | the real stores, source/content, first pass, service, prebuilt | the plugin test; the U gates with the real stores; the prebuilt; the service | U fixed |
| P5 | DR | the live corpus client, search/fetch/models, the routes/page | the DR gates with the real corpus; the egress; the 20-minute setup | DR fixed |
| P6 | both | the golden corpus + report; the prebuilt on a clean store; the mismatches | the X gates; the protocol conformance; the golden demo | no new core |
| P7 | both | `core-v1` | the freeze checklist; the tags; the core roadmap ends | final |
| P8 | periphery | the passes/domains, authoring, analysis, code, update, sharding, sync, PII, assets, inference, stores | each own budget; the plugin test; the core fixed | — |
| P9 | svrngs | the card/need/pantry/shelf/tenant | the group demo; no code link | — |

## 3. The first demo — the walking skeleton (P3)

A fixture corpus, the two cores and the protocol. It proves the language
and the boundary before the real stores, sources, passes or models:

- **U:** 10 fixture documents, a 3-term ontology, a recipe, a
  `DocumentPass` (title/summary), an in-memory `IndexStore`/`RecordStore`,
  a snapshot.
- **DR:** the loop with a stub `ResearchPort`, a stub draft and a local
  stub judge; the question has two claims; one passes, one is
  could-not-judge; the report; the citations.
- **The boundary:** the DR opens the `CorpusRef`, searches, reads the
  chunks/records, queries; a citation resolves; a mismatched embed, a
  missing chunk and an ungrounded claim refuse; the no-link gate; the
  protocol conformance.
- **The verdict:** the demo is recorded in `demo/two-systems/`; the
  report, the run dir and the corpus are the artifacts; the claims show
  passed, could-not-judge and failed, never defaulted.

The skeleton is not the product. It is the cheapest way to discover a
wrong port or a wrong wire before the real adapters exist.

The **golden demo** (P6) repeats it with a real small corpus: real
extraction/index/read, a real pass, a real local model, the prebuilt on
a clean store, a follow-up that names the parent.

## 4. The milestone detail

### P1 — the U language

- The core: `corpus`, `recipe`, `ontology`, `records`, `reader`, `pass`,
  `query`, `snapshot`, `ports`, `errors`.
- The in-memory `IndexStore`/`RecordStore`/`SnapshotStore` are test
  doubles, not product; the real stores are P4.
- The fixture corpus and the `DocumentPass` prove the pass/reader port.
- The U gates the fixture can hold: U-1..U-9, U-11, U-12; U-4 with the
  in-memory snapshot; U-10 (the publish classes) at P4.
- The plugin test: replace the in-memory store or the pass; no core code.
- The no-link gate; the size gate; the fixture demo.
- **Exit:** the fixture builds, searches, enriches, queries, snapshots
  and refuses a mismatch; the core surface is the §2.1 set; ≤30k.

### P2 — the DR core

- The fork and inventory per `PLAN.md` 1a–1c; the three provider roles
  (judge/embed/draft); the host config; the loop; the gate; the report;
  the run dir; the `ResearchPort` with a stub corpus.
- The DR gates the stub/egress hold: DR-1..DR-12; the live-corpus rows
  (DR-7, DR-8) re-run at P3/P5.
- The no-link gate; the size gate (≤21k); the fixture report.
- **Exit:** a two-claim report with a passed and a could-not-judge; the
  citations; the run resumes; the judge is local; the frontier draft is
  gated by the local judge; ≤21k.

### P3 — the walking skeleton

- The U core + the DR core over the protocol; the fixture corpus.
- The X gates the skeleton holds: X-1..X-4, X-6..X-10; X-5 (the
  publish/licences) at P6; the protocol conformance; the demo.
- **Exit:** the demo in §3; no new core code; both cores within budget.

### P4 — the U adapters and the service

- The `Index/Search Store` (the `corpus-index` port), the `Record/Read
  Store` (the `atlas-reader` port), the `SnapshotStore` (HF/local), the
  source/content packs, the first real pass, `corpus-serve` and the
  admin CLI.
- The plugin test: each adapter/pass is new code outside the core; the
  core surface is unchanged.
- The U gates with the real stores; the prebuilt/install; the service
  answers the protocol; U-10 (the publish classes/licences).
- **Exit:** a real recipe builds a corpus; the real stores search/read;
  the pass writes typed records; the prebuilt installs on a clean store;
  the U core stays ≤30k.

### P5 — the DR live port

- The real corpus client; the search/fetch/draft/embed; the consent and
  egress; the routes and the page; the run dir; the three roles.
- The DR gates with the real corpus; the egress; the report; the
  citations; the 20-minute provider setup.
- **Exit:** a real run over the real corpus; every claim gated; the
  citations resolve; a failed source is named; the judge is local; the
  DR core stays ≤21k.

### P6 — the cross-system

- The golden corpus/report; the prebuilt on a clean store; the embed/
  ontology/version/renumber mismatches; the follow-up/parent; the
  licences/custody; the X gates; the protocol conformance.
- **Exit:** the golden demo; X-1..X-10 green; the no-link; the sizes; no
  new core code.

### P7 — the freeze

- The freeze checklist in `GATES.md`; the U and DR `core-v1` tags; the
  protocol `1.0.0`; the final sizes; the operator's sign-off.
- **Exit:** the core is done. The core's roadmap ends; P8 is the
  periphery's roadmap; P9 is svrngs. A core change after P7 is an
  invariant fix or a compatibility-versioned amendment, not a feature.

## 5. The parallel tracks and the critical path

```text
P0 ─┬─ P1 ─┬─ P3 ────────── P6 ── P7 ── P8
    │      │                │
    └─ P2 ─┘                │
           └─ P4 ── P5 ─────┘
```

- **P1 and P2 in parallel** after P0; the protocol v0 is the sync.
- **P3** needs P1 + P2.
- **P4** can start after P1; **P5** after P2 + P4.
- **P6** needs P3 + P4 + P5; **P7** needs P6.
- **The critical path:** P0 → P1 → P3 → P6 → P7. The U language is the
  long pole; the DR core runs beside it.
- **P8** starts after P7 (some non-core work can start earlier only if it
  touches no core file; the plugin test is the admission). **P9** is the
  second effort.

## 6. The gate control

`GATES.md` is the operational form of the invariants: each row has a
test, a plant and a milestone. A gate is passed only when the plant has
failed on the built code; the commit names the plant. A gate that cannot
run is **never-ran**, not passed. The milestone review reads the matrix
top to bottom; a red or never-ran row blocks the milestone.

The demos are the proof, not the tests: the first demo at P3, the golden
at P6. A demo that cannot run is named, never skipped.

## 7. The size discipline

- U core **30,000** product; DR core **21,000**; protocol **≤2,000**;
  tests apart.
- The size gate runs at every milestone. The core's growth is a finding,
  not a default. A raise is the operator's, only after an economizing
  pass; the raise's commit names the reason, what the pass cut, and why
  the rest could not be found in the code there is.
- The periphery has its own budgets; it never counts against the core.
  If a periphery feature needs core code, it is a core change — a
  version, not a budget line.

## 8. The risks

| # | Risk | Trigger | Mitigation | Owner |
|---|---|---|---|---|
| R1 | The U core lands at 35–40k, not 30k | the P1 size gate | the economizing pass; cut the typed query/reader richness or the in-memory extras; the operator's raise if the invariants need it | U |
| R2 | The pass/reader port is the wrong shape | the P1 fixture pass and the P4 real pass | the thinnest pass first; change the port before P4; a core version if it is structural | U |
| R3 | Protocol v0 misses a method the DR needs | the P3 skeleton | add v0.1 before P3; a protocol version, not a core change | protocol |
| R4 | The three-repo split adds friction | P0/P1 | the path dependency in dev; the pinned tag in release; the no-link gate; the protocol conformance | both |
| R5 | The DR/U source-content sharing is underspecified | P4/P5 | the U's Content Extraction is the first service; the DR's fetch uses it or stays separate; the shared `Source`/`Custody`; the P6 conformance | both |
| R6 | The fork carries the single-provider bug | P2 | the three roles in `PLAN.md` 1c; the DR-6 gate; the local judge | DR |
| R7 | The real store/pass is slower or larger than the slice | P4 | the plugin test; the store/pass budgets; the perf demo; the slice can ship without the full pass | U |
| R8 | The core absorbs a periphery to make a feature pass | any milestone | the plugin test and the no-link gate; the §2.1 surface; the freeze checklist | operator |
| R9 | The freeze drifts into "one more core feature" | P6/P7 | P7 is a signed gate; the core roadmap ends; the periphery is the route | operator |

## 9. The first two weeks

1. **P0:** write `PROTOCOL.md`, `LAYOUT.md`, `GATES.md`,
   `PLAN_UNDERSTANDING.md`; update the pointers; the operator signs; no
   code.
2. **P1/P2:** the two workspaces; the U types/ports and the fixture; the
   DR fork and the stub corpus; the protocol crate; the in-memory
   doubles; the fixture tests.
3. **P3:** the skeleton; the first demo; the X gate pass; the sizes.
4. **The weekly review:** the gate matrix, the demos, the sizes, the
   plants. A red row is the next week's work.

## 10. The done line

P7 is the done line. The core is a closed language/kernel with its
invariants held; the periphery is the roadmap from P8; svrngs is P9. The
core is allowed to be finished; the periphery is allowed to evolve.
