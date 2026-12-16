# The lift plan — the live corpus engine, the line, the clients

**The plan, 2026-10-21.** The 30k core re-derivation is deferred. The
product is the **live slice** of the corpus engine at commonwealth-ai
`4b029d3d0`, lifted and cut at a service line. The DR and zoracite are
clients of the line. The full 245k is the whole engine; the live slice is
~130–160k; the core is an internal extraction for later.

## 0. Step one: the faithful port (operator, 2026-10-22)

Step one is a faithful port of what exists that keeps serving today's use
cases: deep research reports, and zoracite through svrn's OICP routes. The
shape in `TWO_SYSTEMS.md` — the protocol of §2 below, store ports, the
evidence split, the judge/draft split, the no-link gate — is step two,
patient refactoring after step one closes. Where a fork is between faithful
and tidy, faithful wins: lift upstream's code and tests, do not redesign.

Step one is done when all five hold, each a command:

1. **All tests run green**: `cargo xtask gate` (format + the whole
   workspace's tests, host-kit included).
2. **No test lost without a reason**: `scripts/port_census.py --check` —
   every upstream test of lifted code is in the port or on
   `quality/cut-tests.toml` naming the dropped code it tested.
3. **No unexplained edit**: `scripts/port_census.py --check-diffs` — every
   lifted file is upstream's apart from its provenance line, or has a reason
   on `quality/port-diffs.toml`.
4. **zoracite sees no difference**: its live suite and ledger, run with no
   zoracite change against svrn at `4b029d3d0` and against the port, give the
   same ledger.
5. **Deep research passes the same drill**: the P5 poisoned-source drill
   (`upstream/research/deep-research/demo/p5`) gives the same verdicts from
   the port as from svrn; then one real question gives a checked report.

The serving surface is a small host (`ceek-serve`) mounting upstream
`sovereign-daemon`'s handlers for those routes over a slim state (the
engine, install progress, a model client at `SOVEREIGN_DAEMON_URL`, a fixed
manifest, local-token auth, no mesh peers), with upstream's own route e2e
tests as its acceptance. Inference stays svrn's, over HTTP.

The port carries no mesh (operator, 2026-10-22): svrngs lends a service
across machines and eutropia distributes code work, which replace most of
what the mesh did. A handler's mesh fan-out, peer preference or membership
read is dropped and named, never ported; a test that needs a peer goes on
`quality/cut-tests.toml` with that reason. The svrn baseline for bar 4 is
`quality/baselines/svrn-4b029d3d0/`.

## 1. The source and the live slice

Lift the **live** modules, not the whole engine. The live slice is the
corpus, the stores, the source, the atlas/records, the evidence and the
first passes:

| Live | Source | Product |
|---|---|---:|
| Corpus index / read model | `shared/crates/corpus-index` | 16,129 |
| Pipeline / engine | `corpus-engine/src/engine` | ~11k |
| Recipe, registry, snapshot | `corpus-engine/src/{recipe*,registry,snapshot*}` | ~10k |
| Chunkers / filters (simple) | `corpus-engine/src/{chunkers,filters}` | ~3k |
| Acquisition / extraction | `corpus-engine/src/{acquirers,extractors}` | ~20k |
| Atlas / records / read | `corpus-engine-atlas-reader`, `understanding-vocab`, `understanding-atlas` typed | ~30–40k |
| Evidence | `svrn` `evidence`/`quote-align`/`ask` + the DR's gate/quote-align | ~10–15k |
| First passes | the `AtlasPass` (or `FieldModelPass`) + `document_read` | ~10–20k |
| Service | the new `corpus-serve`/`evidence-serve` | ~5k |

**Drop:** the authoring/CLI (`sovereign-pipeline` 40k), the **old** code
intelligence (`corpus-engine-scip` 13k + `enrichment/code_intel` 2k; E1
reimagines it on the live ontology), the update/sharding/notes/PII/asset
(~10k), the old field model/atlas/pipeline generations, the testing/
harness, the `gym` product build. The 245k is the whole; the live is the
use cases.

## 2. The line

The line is the **service/protocol**, not the internal core:

- **U corpus protocol** — the reads the corpus needs (search, text/span,
  documents, records/atoms, scope, name/digest) and the **library scope**
  (install, progress, publish). The read-only DR scope and the library
  zoracite scope are grants, not the protocol's identity.
- **Evidence protocol** — `verify`, `align`, `write`, `capabilities`; the
  verifier identity, the library digest, the scope/span, the verdicts, the
  alignment, the reading.
- **The service** — `corpus-serve` and `evidence-serve` around the lifted
  code; the existing `svrn` OICP is the prior art for the line.
- **The clients** — the DR (report) and zoracite (the platform app); the
  adapters are `dr-live` and `zoracite-adapter-u`/`-evidence`.

The line is the contract. The OCP is at the line: a new client, analysis
or source should be an adapter/query/recipe, not a rewrite of the live
slice.

## 3. The stages

| Stage | What | Gate |
|---|---|---|
| L0 | the live/drop inventory: the exact files, tests, sizes, the source commit; the operator reviews (`docs/LIVE_INVENTORY.md`) | the inventory reviewed; no code |
| L1 | the lift: the live slice into the campaign workspace; the existing tests; the service skeleton | the inherited tests pass; the service starts; the sizes |
| L2 | the line: the corpus + evidence protocols; the service; the conformance; the existing `svrn` evidence | the line conformance; the mismatches refuse |
| L3 | the DR: the loop fork; the corpus client; the evidence client; the report; the 26k | the DR's tests; the report/citations; the judge local |
| L4 | the zoracite adapter: the U + Evidence clients; the fake/replay; the `EXTENSIBILITY` | the zoracite platform-port conformance; the second user |
| L5 | the first flow: a corpus, a report, a zoracite check, the install/follow-up | the first flow; the second-user freeze |
| E1 | the code-intel extension: the SCIP source pack, the code pass, the code ontology, the code app; the plugin test | after L5; not core; ~5–10k |

The 30k core extraction is **L6**, later, after the product works; it is
an internal refactor of the live slice, not a gate. (Started 2026-10-23 by
the operator, as moves on `main`: `docs/EUTROPIA_CAMPAIGN.md`.) The old
`corpus-engine-scip`/`code_intel` vertical is dropped; the code intel is
reimagined on ontology v1 as E1 (a source pack + pass + ontology + app on
the line). (Reversed 2026-12-04, operator: "Fork": the old vertical is
lifted as it is; `docs/LIVE_INVENTORY.md` §5 says what is lifted.)

## 4. The sizes

- The live slice: ~130–160k product (the table).
- The DR: ~26k source / 15k product.
- The zoracite adapter: the zoracite repo's; not the campaign's.
- The line/service: ~5–10k.
- The total for the use cases: **~170–200k**, not the full 245k.
- The 30k core: a later extraction; the full engine + authoring 245k is
  not the product.

The 30k is the **language**, not the product. The live slice is the
product; the line is the contract; the 30k extraction is a quality goal.

## 5. The gates

- **The existing tests** of the lifted modules are the behaviour gate.
- **The line conformance**: the corpus + evidence protocols; the
  version/embed/ontology/prebuilt/digest mismatches; the scope/span.
- **The DR**: the inherited loop tests; the report; the citations; the
  local judge; the egress.
- **The zoracite second user**: the platform port (search, dereference,
  verify, align, install, progress, capabilities, publish, atoms, write,
  web) against the U + Evidence; the fake/replay; the `EXTENSIBILITY` rows
  close only when both users are served.
- **The first flow**: one corpus, one report, one zoracite check; the
  install/follow-up; the second-user review.

The freeze is after the second user's conformance, not before.

## 6. Eutropia is not needed for this scale

The eutropia campaign (the 13-crate scaffold, the laws, the 34 gates, the
queue, the host configs, the two machines) was sized for the **30k core
re-derivation**, not for the lift. The lift is a **port** with six stages,
not a distributed work queue. Use:

- the existing engine tests;
- the line conformance;
- the operator/worker with the git branch;
- the campaign repo as the home.

The eutropia fixes remain the **tool's** work; they are not a prerequisite
for this project. The campaign's `EUTROPIA_CAMPAIGN.md`, `deploy/`,
`ralph/next/core`, `quality/laws.toml`, `GATES.md` and the 13-crate
scaffold are **deferred**; the 30k core extraction (L6) may reuse them.

## 7. The docs' roles

- `LIFT_PLAN.md` — this plan, the current execution.
- `PORT_INVENTORY.md` / `PORT_MANIFEST.md` — the live/drop inventory.
- `PROTOCOL.md` — the line (the corpus + evidence protocols).
- `TWO_SYSTEMS.md` — the boundary charter; the U/DR/Evidence contexts.
- `OPEN_LAYERS.md` — the open layers, the index as a cache, and the
  footprint and recall held by the gate; §12 is the order of work.
- `ONTOLOGY_LAYERS.md` — the ontology as a companion open layer family:
  the expensive pass output published, keyed to the evidence, and reused.
- `U_CORE_ZORACITE.md` / `U_CORE_INTEGRATION_LESSON.md` — the second-user
  check and the lesson; why the 30k re-derivation is deferred.
- `EUTROPIA_CAMPAIGN.md`, `GATES.md`, `LAYOUT.md`, `quality/laws.toml`,
  `deploy/`, `ralph/next/core` — deferred; the future 30k extraction.
