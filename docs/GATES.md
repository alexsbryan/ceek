# The gates — the invariants held as tests, not habits

> The invariants are `docs/TWO_SYSTEMS.md` §3.4 (DR), §4.4 (U) and §5.4
> (X). This file is the operational form: every invariant has a test, a
> plant and a milestone. The plan is `docs/TWO_SYSTEMS_PLAN.md`.

## The rule

A gate is passed only when:

1. its test runs on the built code and passes; **and**
2. its **plant** — the input that must make it fail — has failed first.

The commit names the plant. A gate that cannot run is **never-ran**, not
passed. A plant that passes is a red gate, not a green one. The
milestone review reads this file top to bottom; a red or never-ran row
blocks the milestone.

## Deep Research (DR)

| ID | The test | The plant (must fail first) | Milestone |
|---|---|---|---|
| DR-1 | Launch, then resume with a changed charter | Edit a charter field after launch; the resume refuses | P2 |
| DR-2 | Kill mid-run, resume; read the run dir on another machine | Delete a boundary artifact; the resume names it and refuses to invent it | P2 |
| DR-3 | Judge returns an error; the window is empty; a claim is ungated | A judge failure defaults to passed; an empty window becomes passed | P2 |
| DR-4 | A claim with an invented figure; a citation to a missing chunk | The invented figure passes; the missing citation resolves | P2 |
| DR-5 | A report with a failed claim, a could-not-judge, a never-ran, a truncated run | The failed claim is deleted; the truncation is not on page one | P2 |
| DR-6 | A frontier draft gated by the local judge; the same draft twice | The frontier draft is configured as judge; the `doctor` refuses; a frontier key flips a failed claim | P2/P5 |
| DR-7 | A personal chunk with and without the grant; a public-web fetch | A personal chunk reaches the frontier without the grant | P2/P5 |
| DR-8 | The report manifest | The `CorpusRef`/ontology/model/consent/parent is removed; the package refuses; a citation is not U's chunk id | P2 |
| DR-9 | The DR's dependency and port surface | The DR imports a corpus builder/index/enricher; the no-link gate fails | P2 |
| DR-10 | Resume with a different host/config | The changed host resumes silently; the charter/host hash refuses | P2 |
| DR-11 | Publish with and without the package/parent; a child | Publish without the package/parent succeeds; a child does not name the parent | P2 |
| DR-12 | A missing source, model, corpus or judge | A missing source is defaulted to empty; a missing judge is defaulted to passed | P2 |

## Understanding (U)

| ID | The test | The plant (must fail first) | Milestone |
|---|---|---|---|
| U-1 | Build with a recipe; read the corpus identity | Build without a recipe; edit the recipe after the build; the hash does not change | P1 |
| U-2 | Search/query with the stamped embed and with another | The other embed searches; the mismatch is not refused | P1 |
| U-3 | Rebuild and compare chunk ids and content hashes | The rebuild renumbers the chunks and succeeds | P1 |
| U-4 | Install a prebuilt with the same and with a different embed/recipe/sha | A different embedder installs; the sha is not checked | P1/P4 |
| U-5 | Delete the index/records; read the chunks; a record without a citation | The record survives without a chunk citation; the chunk cannot be rebuilt | P1 |
| U-6 | An unknown ontology version/field | The unknown field is accepted and stored | P1 |
| U-7 | A pass registers, runs, checkpoints; a pass writes a verdict | The pass writes a research verdict or another pass's records; the registry accepts a duplicate | P1 |
| U-8 | A record's per-document value, derived/primary, provenance, custody | Any of the four is absent and the record is accepted | P1 |
| U-9 | A read-only query; an answer's model stamp; a write query | The write query mutates; the answer has no model stamp | P1 |
| U-10 | Publish a public-web, a peer and a personal chunk; an unnamed licence | A personal/peer chunk publishes without the grant; the licence is unnamed | P1/P4 |
| U-11 | Build/read on a clean local machine; no platform | A platform dependency is required; the corpus cannot be rebuilt | P1 |
| U-12 | A missing recipe/source/chunk/record/pass/embedder | Any missing input is defaulted silently | P1 |

## Cross-system (X)

| ID | The test | The plant (must fail first) | Milestone |
|---|---|---|---|
| X-1 | Every report citation opens the chunk in the named corpus/version | A citation points to a missing or renumbered chunk and resolves | P3/P6 |
| X-2 | The report names the recipe hash, embed space and ontology version; U's meta matches | A mismatched version is accepted | P3/P6 |
| X-3 | The package has no index/records; the corpus has no report claims/verdicts | The index is in the package; a claim is in the corpus; both succeed | P3/P6 |
| X-4 | The DR never parses a recipe; U never reads the run dir | A recipe parse appears in the DR; a run-dir read appears in U; the gate fails | P3 |
| X-5 | The shared `Source`/`Custody`; the consent and licences | A personal chunk publishes without the grant; a licence is unnamed | P6 |
| X-6 | The prebuilt/embed/renumber checks | Each mismatch is accepted | P6 |
| X-7 | The dependency graph: only `corpus-protocol` is shared | A shared U/DR crate is added; the no-link gate fails | P3/P6 |
| X-8 | svrngs is external; no group state in either system | A svrngs import or group state appears; the gate fails | P3/P9 |
| X-9 | Separate stores; no shared DB or run dir | A shared DB/run dir is opened; the layout gate fails | P3 |
| X-10 | A corpus/records change is a new version; a report cites it | A corpus is mutated in place and the old report still resolves | P3/P6 |

## The size, no-link and plugin gates

| Gate | The test | The plant (must fail first) | Milestone |
|---|---|---|---|
| Size — U | `understanding-core` product lines ≤ 30,000 | One line over the budget; the gate fails | P1/P4/P7 |
| Size — DR | `dr-core` product lines ≤ 21,000 | One line over; the gate fails | P2/P5/P7 |
| Size — protocol | `corpus-protocol` product lines ≤ 2,000 | One line over; the gate fails | P0/P7 |
| No-link | `cargo tree`/the dependency check: the core links no periphery; the DR links no U; only the protocol is shared | Add a forbidden dependency; the gate fails | P1/P2/P3/P7 |
| Plugin | A new pass, source, store, domain, model, analysis, app or corpus adds no core code; the core surface diff is empty | Add a pass that needs a new core type; the surface diff is non-empty | P1/P4/P7 |
| Perf | The golden corpus builds/searches/reads within the recorded budget | The real store/pass exceeds it; the demo names it | P6 |

The size gate's **economizing pass** is the operator's rule: a raise is
asked only after the pass, and the raise's commit gives the reason, names
what the pass cut, and says why the rest could not be found in the code
there is.

## The demos

**P3 — the walking skeleton.** The fixture corpus; the two cores; the
protocol; two claims (passed, could-not-judge); the citations; the
refusals (mismatched embed, missing chunk, ungrounded claim); the
no-link; the recorded artifact.

**P6 — the golden.** A small real corpus; the real extraction/index/
records; the real pass; the local model; the report; the prebuilt on a
clean store; the follow-up; the parent; the licence/custody; the
mismatches; the X gates.

A demo that cannot run is named; it is never skipped.

## The freeze checklist (`core-v1`, P7)

1. Every DR, U and X row is green, with its plant named in a commit.
2. The no-link gate is green; `corpus-protocol` is the only shared code.
3. The size gates are green: U ≤30,000; DR ≤21,000; protocol ≤2,000;
   the economizing pass recorded; the operator's signature.
4. The demos pass: P3, P6, the prebuilt on a clean store, the
   mismatches, the follow-up/parent.
5. The plugin test holds: a new pass/source/store/domain/model/app/corpus
   adds no core code.
6. The core surface is the `TWO_SYSTEMS.md` §2.1 closed set; the protocol
   is `1.0.0`; the periphery declares the core version it targets.
7. The operator signs the done statement: **the core's roadmap ends; the
   periphery's roadmap begins.** A core change after this is an
   invariant fix or a compatibility-versioned amendment, not a feature.
