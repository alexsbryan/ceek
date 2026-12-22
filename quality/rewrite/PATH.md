# From the queue to 17 passes

[Done v1](DONE.md) fixes the denominator. Run `scripts/ceek-workers progress` to see landed work and the separate scores per revision. The [live queue](https://github.com/alexsbryan/ceek/blob/eutropia/ceek-breadth/ralph/next/ceek-breadth/STATE.md) holds assignments and landings. [Milestones](milestones.toml) group the work and assign every final proof once. Rows measure delivered scope, with no time estimate implied.

## Working backwards

The [registry](acceptance.toml) supplies all required inputs, behaviors and rejection tests. The table identifies the main producers and the final reviewer suffix after `REVIEW-cert-`. All final reviews depend on `REVIEW-pin`. Independent baseline reviews identify gaps and never transfer credit to a later revision.

| Check | Main work and proof | Reviewer | Additional prerequisite |
| --- | --- | --- | --- |
| falkirk | demo-cli, demos · rebuild five raw documents, reopen four facts and reject a wrong amount on a real span | offline | |
| reuse | replay, wire, estate, demos · interrupt, resume once and refuse a forged checkpoint before writes | offline | |
| revision | refresh, history, actions, demos · preserve old bytes across content and metadata changes, recover every promotion fault | offline | |
| reader | identity, graph, demos · run model reading, reopen Wessex without inference, reject stale resolution | documents | data |
| quic | select, links, quic · map mail to minutes and trace three decisions without converting a sample into absence | records | data |
| llama | retrieval, align, llama · reproduce pinned search, mismatches and cited defaults | records | data |
| congress | jsonl, groups, links, congress · match pinned totals and the speech-to-trade join, including missing values | records | data |
| cityhall | refresh, links, cityhall · replay nine feeds twice and flag missing feeds | records | data |
| sep | graph, sentences, sep · check frozen graph totals and fresh source-level readings | documents | data |
| mail | identity, graph, mail · separate speakers across all mailboxes and keep keys out of inference | documents | data |
| portability | package, retrieval, portable, portability · validate permitted layers independently, reinstall and compare exact reads and recall | portability | data |
| clients | dispatch, actions, endpoints, http, sessions, pages, app, clients · compare four clients, three live views and permission failures | clients | |
| research | gaps, estate, acquisition, questions, investigate, research · verify the six drills, budgets, citations and live web run | research | web |
| drb1 | drb-inputs, drb-pairs, flight, drbone · all ten paired tasks, RACE, pooled FACT, coverage and unknown rate | drb1 | drb1 |
| drb2 | drb-inputs, drb-pairs, flight, drbtwo · eight paired draws, calibrated TotalScore, blocked rate and separate Perplexity interval | drb2 | drb2 |
| architecture | REVIEW-boundaries, matrix · trace shipped commands, Wasm cores, replay, pinned reads, reinstall and tamper refusal | architecture | |
| release | releasecheck, matrix · root gate, locked binaries, empty-root demos and both damage controls on both systems | release | both builds and architecture |

## What runs together

1. The Mac takes two lanes and Fedora takes one. Four independent implementation rows feed each integration audit. One owner touches a shared file at a time. Reviews of inputs, boundaries, control execution and benchmark isolation can overlap the early batches. Two OS-specific rehearsals can overlap the runner audit. Some integration steps serialize by design.
2. The first 72 rows cover implementation, offline runners and qualification. `REVIEW-pin` freezes the clean commit and tree after all blocking defects are resolved. Keep that exact source for both platform builds and all judgments. The pin is row 73 in the 90-row plan.
3. The Mac and Fedora build in parallel with the offline, architecture and client reviews. Release review follows both builds and architecture. These steps can reach 79 of 90 rows and six of 17 checks without restricted trials. The four grants can proceed separately as soon as the pin lands.
4. The data trial unlocks eight checks, web one and each DRB suite one. Six independent reviews cover these 11 checks. `REVIEW-close` runs the final verification. Ship and merge decisions remain with the operator.

## DRB contract

The [research audit](https://github.com/alexsbryan/ceek/blob/596229e95840a760a35a68781d3d6caf100f459d/rewrite/audits/research.md) demonstrated that swapping score files could reverse both comparisons. The [holdout audit](https://github.com/alexsbryan/ceek/blob/596229e95840a760a35a68781d3d6caf100f459d/rewrite/audits/holdout.md) demonstrated that relabelled runs could pass pairing. These audits are on the live branch. Four separate owners implement the following interfaces with synthetic fixtures. Keep existing helpers for rehearsals. Only the strict path may feed a trial, review or receipt.

1. Before either arm starts, `flight` freezes settings, limits, input and instrument digests from independent sources, binary hashes and a unique mapping from each (arm, task) to its run. Use the registered history and a separately supplied DRB-II file digest. Keep secrets, rubrics, references and competitors out of the product inputs, diagnostics and retry state. Pass only the output of `load_frozen_tasks(suite, path, manifest, *, input_sha256)` through the sentinel checks.
2. At final report admission, hash the actual bytes per run. Record the digest in a supervisor-owned index independent of the ledger. `pair_frozen_runs(suite, ledger, manifest, *, expected)` takes that index as a mapping keyed by `(arm, task)`. Each value fixes `run_id`, `binary_sha256`, `input_sha256`, `conditions` and `report_sha256`. Use the frozen source artifact digest in place of a binary for the separate Perplexity arm. Compare all fields to the ledger. The only trial cost keys are `searches`, `fetches`, `rounds`, `tokens`, `wall_s` and `spend`. Keep the existing pairing result shape.
3. Each RACE, FACT and TotalScore row must carry its original task ID, `arm`, `run_id` and `report_sha256` from the grading call. Match each to the validated ledger before calculating any verdict. Never derive the score identity by joining on task ID after grading. Use `score_frozen_drb1(ledger, instruments, manifest=None)` and `score_frozen_drb2(ledger, instruments, manifest=None)` with the existing instrument shapes and all required digests. Use the same validated records throughout. Keep the original metric math, require a real calibration instrument for DRB-II and recompute the historical competitor interval separately.
4. On resume and certification recheck the actual artifacts and refuse mismatches, swaps, omitted bindings, non-finite values and duplicate keys. Never fall back to rehearsal scoring. Retain only a safe refusal description on error. The independent integrity review must reproduce a poisoned case and a valid control through every interface before the runner can land.

## Qwen4 first

On 2026-12-22 the operator chose the Qwen4 already running on Fedora for development and deferred any 27B run. This concerns research and grading only. Leave the worker and audit models alone. Never start, wake, reload or swap a model. Never route a missing model to a different provider.

The supervisor can run [qwen4_smoke.py](qwen4_smoke.py) with a trusted historical checkout. Run one command at a time on Fedora. Use an interpreter with the historical dependencies (`requests` and `tqdm` for DRB-I, Python 3.14+ with `requests` for DRB-II). Each command sends one small synthetic example to the fixed local server on port 28081 and refuses if fewer than two slots look free. This check is advisory. It cannot reserve capacity. No worker runs these commands.

```sh
python3 -IB quality/rewrite/qwen4_smoke.py fact "$HISTORY"
python3 -IB quality/rewrite/qwen4_smoke.py race "$HISTORY"
python3 -IB quality/rewrite/qwen4_smoke.py drb2 "$HISTORY"
```

`HISTORY` points to the registered `research/deep-research` directory. FACT checks a changed number, RACE compares a complete answer to a fragment and DRB-II checks a present and an absent item. The probe uses the historical prompts and grading helpers. It produces no receipt. RACE's historical driver pins a different judge. Keep the Qwen4 rehearsal clearly labelled and never alias it to the historical judge.

For a granted comparison, use identical generation settings and budgets across both arms. Save the audited final reports by hash so a later, separately authorized judge can regrade the same reports without repeating retrieval or generation. Keep judge, calibration, settings and results separate for each run. Report the full comparison first. Flag a close result if a primary score ties or omitting any one matched task pair changes a pass/fail decision. Recompute pooled FACT from the remaining counts. The diagnostic cannot confer credit. Flag invalid calibration separately. Never trigger a 27B run automatically.

## Freeze and trial handoff

Record full lowercase Git hashes in `quality/rewrite/candidate.toml` as `revision` and `tree`, plus the qualification command and result. In every later lane verify the pinned tree and diff against it. Run candidate commands on that exact source, using a disposable clean copy when necessary. Never switch the lane's checkout. After the freeze only queue marks, the pin, the two build records, the four approved summaries, the named receipts and the completion report may change.

Each `rewrite/audits/build-<os>.toml` records `revision`, `binary_sha256`, platform, architecture, commands, install and refusal evidence. Keep the binaries and raw artifacts outside Git. Use the actual target machine. A rehearsal is insufficient.

Each `HUMAN-<trial>` asks for a scoped operator decision. The supervisor presents the exact inputs, rights, destinations, cost limits, judge and outputs that apply. After approval the supervisor runs the pinned handoff driver outside worker sessions. Commit only the permitted summary to `quality/rewrite/evidence/<trial>.toml` with `revision`, `artifact_sha256`, scope, grant reference, commands, results and reproducible evidence references. Use 64 lowercase hexadecimal digits for SHA-256. No secrets, restricted material or raw holdouts. The operator closes that row after the summary is available. A denied or incomplete trial stays open without blocking unrelated reviews.

For DRB, the registered history lives in the separate `commonwealth-ai` repository at the commit and root named in the registry. A worker clone of ceek alone will report it missing. The supervisor can verify those Git objects locally and check the DRB-I prompt digest before a run. The DRB-II task and rubric file is a separate external input. Keep scorers and holdouts outside the product. Use the pinned current ceek control from the registry, matched budgets, full paired audited finals and the exact comparisons in Done v1. No payment, external access or distribution is authorized by this plan.

## Verification and repairs

Run `eutropia queue check ralph/next/ceek-breadth --json` and `python3 quality/rewrite/route.py` against the local plan before publishing. The second checks dependencies, audit spacing, overlapping writers, platform requirements, trial gates and receipt assignments. Run `python3 -m unittest discover -s quality/rewrite` for the planted failures.

Each final reviewer replaces only the assigned [receipts](../../ralph/next/ceek-breadth/README.md#evidence-for-a-case) with fresh evidence on the pin. Inspect the linked artifacts and recompute the result. At the landed queue tip run `python3 quality/rewrite/route.py --signoff`. It checks committed records, scope drift and the one-revision score. It cannot judge the underlying evidence. Keep failures and missing checks visible.

If a requirement fails, stop its dependent review and send the director a minimal reproducer. Add a bounded repair and re-audit before freezing. If the source changes after pinning, preserve previous evidence in Git, issue a new pin and repeat both builds, affected grants and all 17 reviews on that revision. Add replacement rows and update milestone and reviewer assignments together. Keep the v1 criteria fixed.
