# Can a smaller ceek still do the whole demo?

**Try a clean-sheet rewrite on five documents.** Make Deep Research finish a second investigation using only evidence the first one saved. Remove access to the original corpus, its index and the web. Change a source mid-run. This tests the hardest boundary before rebuilding the rest of the product.

The [independent workspace](../rewrite/README.md) implements the first four [acceptance cases](../quality/rewrite/acceptance.toml) with typed local research. Its four decision and protocol crates use `no_std` with `alloc`. The [local model test](../rewrite/README.md#read-with-a-local-model) exercises the same reader interface on Falkirk and Wessex without extraction patterns. The nine broader parity cases and two benchmark cases remain open. The current binary stays available as a control for this alternative to refactoring in place.

**First result.** After a process kill at checkpoint one, the resumed run matched the uninterrupted run with five searches and five fetches. The follow-up recovered four facts from saved sources alone. All four were single-origin, so the controller withheld a pass. A separate two-origin control passed. This establishes the local mechanics. The broader quality decision still needs the comparisons below.

## First break

Create an independent Cargo workspace with **zero dependencies on today's ceek crates**. DR owns `ResearchPort`. Its corpus client speaks only the read side of the [protocol](PROTOCOL.md). Understanding alone opens a snapshot.

```rust
fn open(want: &CorpusRef) -> Result<Snapshot, Refusal>;
fn query(at: &Snapshot, q: Query) -> Result<Answer, Refusal>;
fn reopen(at: &Snapshot, pin: Citation) -> Result<Passage, Refusal>;
```

Write the clients first. Run `cargo check --workspace --all-targets` until the implementations satisfy them. Keep compile failures for querying by name alone, importing a corpus writer into DR or treating a valid citation as a supported claim.

Pin the actual bytes per corpus, including recipe, revision, ontology, graph, coverage, embedding space and scope. One writer stages immutable layers, verifies them and atomically advances a manifest. A stale graph cannot establish absence. A copied source retains its identity and custody.

## The first four cases

1. **Build and reopen.** Read five fictional Port Falkirk files. Distinguish the £214,000 contract from the £223,400 final cost. Rebuild the index offline and reopen all four target passages.
2. **Interrupt and reuse.** Ask about construction, cost and early ridership. Survey locally, acquire against gaps, kill after checkpoint one and resume at round two. Reconcile every debit. At close, the host passes permitted original sources to Understanding for a new corpus. Ask that corpus alone for final cost, opening passengers, engineer and electrification cost. Never count duplicate sources or generated reports as independent confirmation.
3. **Prove the reader.** Run fresh extraction, identity resolution and typed queries across two domains with one declared pass. Separately reinstall a v1 Wessex package offline. Recover both gold rows and explain the negative answer from all 20 documents.
4. **Change a source.** Test changed text and changed metadata with identical text. Flag affected receipts, compare kept answers and reopen old revisions. Interrupt publication at each step. Concurrent reads and research must stay on one complete revision or refuse.

Extract only the raw inputs from the predecessor checkout with this command.

```sh
git -C ../commonwealth-ai archive --format=zip \
  ea3a689895203d0cac282889b833616d7293f8a8:research/deep-research/demo/demo11/source > falkirk.zip
```

**Measured on ceek 0.1.2.** In an empty root with `xtask embed-double 1024`, `tool documents` found four terms in four files. After `rebuild` the JSON was byte-identical and `tool read` reopened each span and token. No model ran. `tool check` reported zero citation faults for both £223,400 and the false £223,401 citing the same passage. It rejected an invented document.

Keep citation integrity and semantic support separate through every adapter. The historical follow-up draft recovered all four facts, yet all 27 judgments were `could not judge` (`demo/demo11/bars.md`). Require a genuinely corroborated positive control too, so abstaining on everything cannot pass.

## One binary, six required crates

The [charter](TWO_SYSTEMS.md) allows only shared protocol and identity types. I would redistribute the proposed 84k lines to keep ontology and research policy out of that shared package.

| Package | Target | Responsibility |
|---|---:|---|
| `corpus-protocol` | 2k | IDs, custody, version handshake, reads and refusals |
| `ceek-records` | 23k | Pure ontology, pass contract, resolution, traversal, coverage and history decisions |
| `ceek-evidence` | 7k | Understanding's citation, alignment and verification logic |
| `ceek-corpus` | 22k | Recipes, sources, reader execution, one Parquet layout, rebuildable index, refresh and distribution |
| `ceek-research` | 12k | Pure controller, budgets, admission, local claim decisions, checkpoints and reports |
| `ceek` | 14k | Model, web and run adapters, typed dispatch, CLI, MCP, chat, pages and `serve` |
| `ceek-code` | 4k | Optional symbol indexing. The llama.cpp tutorial uses text rules and GitHub relations. |

Only the host links both systems. It supplies verification evidence to DR's independent claim judge. CLI, MCP, chat and HTTP translate into the same typed operations. Keep one v1 schema per artifact, from recipe to receipt to run directory, and one supported corpus protocol version. Preserve the public client contracts.

Use the existing storage and parsing libraries. Add domains through ontology data, prompts and rules on one reader and resolver. Drop the old enrichment generations, recipe variants, compatibility readers and child-output parser.

**80k required, 84k with symbols, under 100k overall** is a hypothesis. The supplied estimate for reader, resolution and validation alone is 43.6k today. Measure after the four cases. Count shipping Rust, client code, SQL and executable templates, including generated logic once. Report prompts, data, tests and third-party bytes separately. Keep core limits of 30k for Understanding and 20k for DR wherever decisions move. Stop expanding if the forecast reaches 100k or a new domain needs a separate engine.

## Reproduce the demo

Drive live commands, clients and pages from the [tutorial](TUTORIAL.md). The [film](../demo/film/README.md) includes recorded outputs.

| Case | What must survive |
|---|---|
| QUIC | Seoul decisions across mail and minutes, limits on absence, sentence receipts, live map, one-word correction and restoration |
| llama.cpp | Source defaults, issue joins and five query shapes. Repeating 1,000/1,000 needs the independent row 42 audit materials missing here. |
| Congress | Khanna's 110 trades and Carter's scoped absence. The film's 500 trade groups total 17,963 against 17,967 stated. Reconcile with the [pinned input](../tutorial/congress/prep.sh). |
| City Hall | Repeated refresh, hotel and Chamber joins. Recover the separate consumer's nine dated feeds and independent join results. |
| SEP | Repackage the pinned reading, navigate 178,002 claims and check all nine sentences against holders. Evaluate fresh extraction separately. |

Include the mail game, service refusals, poisoned sources and clean-root round trip in the manifest. Compare incremental update cost, peak memory, latency and citation equality across sizes. Preserve existing tests, [evidence rules](EVIDENCE_START_HERE.md) and [footprint and recall limits](../quality/lean.toml).

## Deep Research needs a fresh baseline

In `commonwealth-ai@ea3a68989` under `research/deep-research/` I checked 20 DRB-I file checksums, four DRB-II vendor checksums and all 16 comparator source/report pairs. I recomputed the first three rows from stored results.

| History | Interpretation |
|---|---|
| DRB-I T7a, `drb/overall-derivation/flights/race-20260820T151943/t7a` | **15.6783/100 RACE** on nine partial reports before sampler pinning. The search cap left task 95 unrun. |
| DRB-I `demo/demo9/score-hybrid.json` | **40 unsupported / 112 judged**, five unknown. The historical fabrication criterion failed. |
| DRB-I pinned Perplexity and AIQ reports | **43.2555** and **55.1110** on ten tasks. Both measure external systems. |
| Later experiments | Exclude the **44.40** composite. Six tasks contained their own answer material (`adversarial/pre-registration.md`, 24 August correction). **52.3282** at `ba87c1eca` is one fixed evidence set. |
| DRB-II `drb2/` | Eight selected tasks. Calibration log ends at exit 134. No completed scored report found. Tasks and rubrics are external. |

Compare current and candidate binaries on identical clean source replays first. Isolate reference answers and graders from retrieval. Then generate fresh reports with explicit web consent, declared model locations and an approved spend limit. Check final rendered claims, provenance, gaps, refused requests and secret-free artifacts. Record model versions, sampling, costs and failures.

- **DRB-I.** Use all ten questions at 12 searches, 12 fetches and three rounds per task. Allow for up to 120 searches per arm. Repeat a judge control. Pair RACE quality scores by task and report FACT citation accuracy, effective citations, unknowns, coverage and cost separately. Preserve the original `quality/initiative-bars.toml` `dr-verdict` procedure for claims against it.
- **DRB-II.** Recover rubrics and calibrate. Preserve the eight-task comparison to Perplexity, 10,000 paired task bootstrap draws and blocked rates. A wholly positive TotalScore interval passes, an upper bound at or below zero fails, otherwise the result is inconclusive. No scored run is `never ran`. Compare against current ceek separately.

## Switch once

Proceed past the first four cases only with fresh extraction, real positive and negative judgments and measured room under budget. Require reproducible demo results, no unsupported passes on controls and a green `cargo xtask gate`. Add size and dependency checks there after observing planted violations fail. For paired quality comparisons I propose no decline in mean RACE, citation accuracy, effective citations or coverage at equal budget. Report uncertainty. Missing evidence leaves parity open.

Rebuild packages from sources or offline exports. Issue new tokens. Keep old receipts and checkpoints readable with the old binary and its untouched root. Switch binary and root together once the operator accepts that break. Rollback selects the old pair.

For strict clean-room separation, provide implementers only the new contract, raw inputs and public behavior. Keep baseline capture and grading independent. This design review used existing source and history.
