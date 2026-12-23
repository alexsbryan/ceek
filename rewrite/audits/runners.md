# Audit of the application and trial runners

Row `REVIEW-audit-runners`. This audit reruns the evidence of the four
preceding rows — `app`, `flight`, `trials` and `releasecheck` — and then
drives them beyond their own tests: the integrated clients on disposable
roots, score-file swaps and unbound score rows through flight, both drivers
(`flight.py` and `trials.py`) against fake inputs with and without a grant,
a Qwen4 rehearsal pushed towards a pinned result, and a close result watched
for extra model calls. It freezes the scenario interface and the trial
manifest formats below. **No case credit, scoring credit or parity credit
follows from anything here.** No model, judge, network, private corpus or
registered benchmark input was used. Only this file was changed.

**Verdict: passed at `e012020` — blockers B1, B2 and B3 are closed.**
Non-blocking defects 4–12 stay open with named owners. Defect 10 is routed
to the director. Defect 6 is narrowed.

This file has two rounds.

- **First audit, at `5681205`: failed with three blockers.**
  - **B1.** A regrade under a `kind = "rehearsal"` grant of an authorized
    flight was certifiable. A Qwen4 rehearsal judge became the certified
    result.
  - **B2.** `certify_flight` certified a flight whose manifest was a
    caller-supplied mapping rather than the registered acceptance pin. A
    one-task DRB-I flight was certified.
  - **B3.** A `trials.py` grant did not bind the scenario bytes. A scenario
    changed after the grant ran ungranted work and then verified as
    `complete`.
- **Director repair, `e012020`.** The director applied Appendix B in
  `flight.py`, `trials.py` and `TRIALS.md`. Each Appendix A caller became a
  row test: `test_flight.py` grew from 14 to 16 tests and `test_trials.py`
  from 10 to 11. The director also settled B1's open question. A rehearsal
  regrade is neither refused nor kept inactive. It becomes the labelled,
  uncertifiable active grading.
- **Re-audit at `e012020`: passed.** I reran every command, the revised
  reproducers and the negative controls. I planted a reversal of each
  repair in a copy. Results:
  - Every reversal makes its new row test fail.
  - A disposable registry equal to the fixture pin certifies, so the B2
    check accepts the registered pin rather than refusing everything.
  - B2 holds only as far as the registry pins. For DRB-II the registry
    pins the tasks but no input digest, so a synthetic
    `tasks_and_rubrics` file on the pinned tasks still certifies (defect
    10).
  - No row test watches the DRB-I query check on its own (defect 11).

Paths start at the repository root. Sections marked *first audit* record
the `5681205` run as it was. All others are the re-audit.

## Revision and inputs

The re-audit ran from the repository root at
`e012020235c311704fd3d6fb2361c59f188c3e7d` (tree
`c5856ab7d31fce7c98af8fbaba06a4ab45685681`) with a clean working tree.
`git diff --stat 5681205 e012020` lists only `TRIALS.md`, `flight.py`,
`test_flight.py`, `test_trials.py`, `trials.py` (49 lines added and 13
removed in total) and this file. The audited files have these SHA-256
digests at `e012020`:

| File | SHA-256 | Since `5681205` |
| --- | --- | --- |
| `quality/rewrite/flight.py` | `af100b966de05216d96812e5e59f5c3b7efe73a426cef42340e115c3d3e10bea` | B1, B2 |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` | B3 |
| `quality/rewrite/TRIALS.md` | `bea937599bb2361431f04c65a5ae70b4a1bd89615a60cb21abbe067c8ac474e9` | B3 |
| `quality/rewrite/test_flight.py` | `19b27bc945e8b454f729d9d755bc9c9508478f41f112a18876c58d1300870881` | +2 tests |
| `quality/rewrite/test_trials.py` | `61c051c50d275fbe1a914f0755e9a5a2c3fe108fb56968bf7686162e6f5a1edf` | +1 test, fixture field |
| `quality/rewrite/releasecheck.py` | `5a43d0988c7756eb6f328903e94cd1947a535dc86820f7a710e5704c1183f3c9` | unchanged |
| `quality/rewrite/RELEASE.md` | `e62547652d454b67316d4009f89215f06ac3ec37fbf971a3269c5eef4fcdcae2` | unchanged |
| `rewrite/crates/ceek/tests/app.rs` | `67b834116c8c5ffd253721ec56d23b4e38682624cb7ffde880f9b16267315e82` | unchanged |
| `rewrite/target/debug/ceek` (built by the `app` test run) | `885bc1e08c9add597c5cec985b01508231f198bc52df3800e398f985097aeaae` | unchanged |

The first audit's revision was `5681205544aa2d2fe648ccf0b05871fba28105b4`
(tree `97fc7103330573b1b7d0dd96955bae8edb3b0953`). There `flight.py` was
`3de22cc8…b1e9`, `trials.py` was `fee06276…106e` and `TRIALS.md` was
`049ce68a…fe78`. `drb_inputs.py`, `drb_pairs.py`, `drbone.py` and
`drbtwo.py` have not changed since then.

The reproducers in the appendices were saved under `/tmp/runners-reaudit/`
and run from the repository root with `python3 -I`. Appendices A, C, D and
E were first extracted from the `5681205` version of this file. C, D and E
were then revised as described in each appendix. They import the row tests'
own fixtures (`quality/rewrite/test_flight.py`,
`quality/rewrite/test_trials.py`), so they use only fake binaries,
synthetic prompts and fake judges.

## Commands run and what they showed

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored (the named live-model tests). Five compile-fail doc-tests passed: four in `ceek-research`, one in `ceek-corpus`. It runs no Python suite. |
| `cd rewrite && cargo test --locked --test app` | `4 passed; 0 failed`: `cli_mcp_chat_http_round_trips_and_operation_matrix`, `live_pages_describe_stale_view_exact_receipt_and_loss_of_service`, `read_only_install_is_forbidden_and_exact_document_selector_refuses_fallbacks`, `mcp_late_cancellation_is_inert_and_does_not_block_a_reused_id`. |
| `python3 -m unittest discover -s quality/rewrite -p test_flight.py` | `Ran 16 tests … OK`. Before the repair: 14. |
| `python3 -m unittest discover -s quality/rewrite -p test_trials.py` | `Ran 11 tests … OK`. Before the repair: 10. |
| `python3 -m unittest discover -s quality/rewrite -p test_releasecheck.py` | `Ran 7 tests … OK`. |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 134 tests … OK`. Before the repair: 131. |
| `python3 quality/rewrite/releasecheck.py --binary rewrite/target/debug/ceek --revision e012020235c311704fd3d6fb2361c59f188c3e7d --expected-sha256 885bc1e0…aaae --output /tmp/runners-reaudit/release-receipt.json` | exit 0, `status = "passed"`, platform `Linux x86_64 7.3.8-300.fc45.x86_64`. |
| `python3 -I /tmp/runners-reaudit/blockers.py -v` (Appendix A, unchanged) | `Ran 1 test … OK`. Only B3 ran. B1 and B2 were skipped: see defect 12. |
| The three Appendix A callers, loaded by name (`unittest.TestSuite([B1(…), B2(…), B3(…)])`) | `Ran 3 tests … OK`. |
| `python3 -I /tmp/runners-reaudit/repro_flight.py -v` (Appendix C) with the first audit's unchanged `test_3b` | 9 tests, 1 error: `test_3b_control_authorized_flight_certifies` raised `FlightError: flight does not use the registered acceptance pin`. This is the expected consequence of B2, and the test was revised. |
| `python3 -I /tmp/runners-reaudit/repro_flight.py -v` (Appendix C, revised) | `Ran 13 tests … OK`. |
| `python3 -I /tmp/runners-reaudit/repro_trials.py -v` (Appendix D, revised) | `Ran 5 tests … OK`. |
| `python3 -I /tmp/runners-reaudit/plant.py` (Appendix E, revised) | 9 plants. 8 made their row test fail. `flight-b2-query-only` left `test_flight.py` passing (defect 11). See [Negative controls](#negative-controls). |
| In the `flight-b2-query-only` copy, `python3 -I /tmp/runners-reaudit/repro_flight.py` | `FAILED (failures=1)`: `test_3b_…` caught the plant. |

## B1–B3 closure

| Blocker | Repair at `e012020` | Closed by |
| --- | --- | --- |
| **B1** | `grade_flight` sets `rehearsal = plan["rehearsal"] or (regrade_grant is not None and regrade_grant["kind"] != "authorized")` and uses it in the grading entry and in both result shapes. | Row test `test_rehearsal_regrade_of_authorized_flight_is_not_certifiable`. Reproducers `test_defect_3c`, `3e` and `3f`. Plant `flight-b1-revert` fails that row test. |
| **B2** | `certify_flight` reloads `plan.json`. It refuses unless `plan["tasks"]` equals the registered tasks and, for DRB-I, `plan["input_sha256"]` equals the registered `query_sha256`. | Row test `test_unregistered_manifest_is_not_certifiable`. Reproducers `test_defect_3d`, `3b` and `3b2` (positive control). Plant `flight-b2-revert` fails that row test. |
| **B3** | The grant requires `scenario_sha256`, and `_validate` compares it with the case's scenario digest. `TRIALS.md` documents the field and its refusal. | Row test `test_scenario_changed_after_grant_refused`. Reproducers `test_defect_2` and `2b`. Plant `trials-b3-revert` fails that row test. |

What each blocker's evidence showed:

- **B1, rehearsal regrade.** `test_defect_3c` regraded an authorized flight
  under a `kind = "rehearsal"` grant with
  `judge_settings = "qwen4-35b-a3b-rehearsal"`.
  - The result was `{'rehearsal': True, 'certifiable': False, 'verdict':
    'failed'}`.
  - `certify_flight` refused with `rehearsal result cannot be certified`.
    In the first audit it returned this Qwen4 grading.
- **B1, the director's decision.** `test_3e` checks that decision step by
  step:
  - Under a disposable registry, the authorized flight first certified as
    `g-authorized`.
  - After the rehearsal regrade, `verify_flight` returned
    `g-qwen4-rehearsal` as the active result, carrying
    `grading.judge = "qwen4-35b-a3b-rehearsal"`.
  - In `gradings.json`, `active` was `g-qwen4-rehearsal`. Its entry had
    `rehearsal = true`, and the `g-authorized` entry kept
    `rehearsal = false`.
  - `certify_flight` refused.
  - A further regrade under an authorized grant (`g-historical-2`) gave
    `certifiable = true`, and `certify_flight` returned it.
  - So the rehearsal grading is labelled and uncertifiable. It is not
    hidden, and the authorized grading stays on disk.
- **B1, rehearsal flight.** `test_3f`: a rehearsal flight regraded under a
  rehearsal grant stays a rehearsal, even under a registry equal to its
  pin. `test_3a` still holds: a rehearsal plan never certifies, even after
  an authorized regrade.
- **B2, the one-task flight.** `test_defect_3d`: the one-task DRB-I flight
  of the first audit was again `certifiable = true` at grading, as
  designed. This time `certify_flight` refused with `flight does not use
  the registered acceptance pin`.
- **B2, pinned tasks with a synthetic query.** `test_3b`: an authorized
  flight on the pinned DRB-I tasks with a synthetic query was refused with
  the same message.
- **B2, positive control.** `test_3b2` pointed `flight.ACCEPTANCE` at a
  disposable registry whose DRB-I pin equals the fixture's. The same
  flight then certified as `{'grading_id': 'g-authorized', 'rehearsal':
  False, 'certifiable': True, 'verdict': 'met'}`. So the refusal is the
  pin comparison, not a blanket refusal. With the real registry, no
  synthetic DRB-I flight can certify, because `prepare_flight` already
  hashes the input file against `input_sha256`.
- **B2, DRB-II.** `test_3g`: a DRB-II authorized flight on the pinned
  tasks, with the fixture's synthetic `tasks_and_rubrics.jsonl`, certified
  with `pinned_ids = [4, 96, 126, 112, 98, 114, 70, 128]` and
  `verdict = "met"`. `acceptance.toml` `[case.drb2]` has `tasks` but no
  input digest. Its `requires` names the file as external. The repair is
  exactly as wide as the registry, so this is defect 10, not a reopened
  B2.
- **B3, the swap from the first audit.** `test_defect_2` replaced the
  scenario after the grant. `run` refused with `grant scenario_sha256
  mismatch`, and the planted file was not written.
- **B3, every path.** `test_2b` refused each of the following, and the
  scenario's import side effect never ran:

  | Case | Refusal |
  | --- | --- |
  | grant without `scenario_sha256` | `grant scenario_sha256 must be 64 lowercase hexadecimal digits` |
  | uppercase digest | the same |
  | `preflight` after a swap | `grant scenario_sha256 mismatch` |
  | CLI `run` after a swap | exit 2, `trials: grant scenario_sha256 mismatch`, no output directory |
  | `verify` of a completed granted run after a swap | `grant scenario_sha256 mismatch` |

  `summary.json` records the digest as `scenario.sha256`. Its `grant` block
  still lists only `assets_sha256`, `binary_sha256`, `case`, `case_sha256`,
  `ceilings`, `grant` and `revision`. `verify` compares `scenario` with the
  case, and the case with the grant, so the summary's digest is the
  granted one. Copying the field into the `grant` block, which the first
  audit called advisable, was not done. Nothing depends on it.

The repair matches Appendix B except in two places. `flight.py` and
`trials.py` gain a two-line comment naming the defect. In `_validate`, the
scenario comparison follows the case comparison rather than preceding it,
which only changes which message a doubly wrong grant reports.

## Integrated clients on a disposable root

`releasecheck.py`, `tests/app.rs` and the binary are byte-identical to the
first audit's (digests above). Their reruns gave the same results: app 4
passed, `releasecheck.py` `passed`. The Rust negative control again failed
3 of 4 app tests. The first audit's account, below, still holds.

*First audit.* I tried to drive the release binary by hand through the
README's offline session: CLI, MCP stdio, recorded chat, `serve` on loopback
with `curl`, a non-loopback bind, a read-only install and a changed root.
That session's permissions refused every direct run of
`rewrite/target/debug/ceek`, even `ceek --help`. I did not route around
that refusal. **No hand-driven CLI session ran** in either round. The
evidence for the integrated clients comes from child processes that the
tests and the release driver start on temporary roots:

- **`tests/app.rs`** (4 passed). Every test builds its corpus in a fresh
  `tempfile::tempdir()`.
  - It spawns the real `ceek` binary for the CLI, `ceek mcp` and
    `ceek chat`, and runs `ceek serve` on a free loopback port.
  - It compares `describe`, `map`, `open-document` and `consult` field for
    field across CLI, MCP, chat and HTTP (`app.rs:514–591`).
  - It checks that the operation matrices match the host manifest
    (`:619`, `:627`, `:643`).
  - It drives the live `/map`, `/explore` and `/claims` pages through
    `port.js` under node. After the root changes, `describe` names the new
    pin, the old view is flagged `Stale view: pinned at …` and the old
    receipt still opens `£10`, not `£15` (`:791–833`).
  - After the server child stops, the viewer reports `unavailable`
    (`:850–864`).
  - Read-only install is refused by the child CLI, by HTTP (`403
    capability_denied`) and by MCP and chat (`isError`), and the clean root
    is never created (`:924–988`).
  - A missing selector or mismatched `record_hash` in `open-document` is
    refused.
- **`tests/http.rs` and `tests/sessions.rs`** (7 and 9 passed in the first
  audit, not rerun here because neither file has changed). A non-loopback
  bind, a wrong `Host` or `Origin` and an unauthorized path
  (`path_denied`) are refused. Read-only roles are denied mutations, with
  structured errors.
- **`releasecheck.py`** on the same binary (passed). The Falkirk and
  Wessex fixtures are built, packed, verified and installed into two
  independent empty roots under a fresh temporary directory, with
  research, `verify-run` and `render-verified`. The damaged package and
  both report tampers are refused.

## Flight: score-file swaps and unbound results

Rerun unchanged at `e012020`: `test_1` and `test_1b` passed with the same
refusals. The B1 and B2 changes do not touch grading's row checks.

`repro_flight.py` `test_1_unbound_and_swapped_rows_refused_drb1` grades a
complete synthetic DRB-I flight with a judge that returns mutated rows.
Every mutation was refused. No `result.json` or `gradings.json` was written
before the valid grading:

| Mutation of the judge's rows | Refusal |
| --- | --- |
| `run_id` removed | `race task 56 run_id does not match the frozen binding` |
| `report_sha256` removed | `race task 56 report_sha256 does not match the frozen binding` |
| `arm` removed | `race task 56 arm does not match the expected arm` |
| another task's report digest | `race task 56 report_sha256 does not match the frozen binding` |
| candidate and current lists swapped | `race task 56 arm does not match the expected arm` |
| lists swapped and arms relabelled to match | `race task 56 run_id does not match the frozen binding` |
| bindings swapped between arms (`swap_bindings=True`) | `race task 56 run_id does not match the frozen binding` |
| duplicate row | `score row duplicate task id 56` |
| missing row | `fact rows missing pinned ids: [95]` |
| rows for an unknown arm | `judge returned rows for an unknown arm` |
| unpinned task ID | `score row has an unpinned task id` |

After a valid grading, I swapped the bytes of `race.candidate.jsonl` and
`race.current.jsonl` on disk, and then those of `fact.candidate.jsonl` and
`fact.current.jsonl`. In each case both `verify_flight` and `certify_flight`
refused. Restoring the bytes made `verify_flight` accept again. For DRB-II
(`test_1b`), swapping `scores.candidate.jsonl` and `scores.current.jsonl`
was refused with `grading score file digest changed:
scores.candidate.jsonl`. The row test covers the further case in which the
index digest is also rewritten (`arm does not match`). The "relabelled"
mutation is the composition hazard of
[integrity.md](integrity.md) finding 1, and flight refuses it at grading.

## Both drivers: no grant, no work

Rerun at `e012020`: `test_2` (flight) and `test_1` (trials) passed with the
same refusals. B3 adds the scenario to the trial grant's bindings
([B1–B3 closure](#b1b3-closure)).

**Flight** (`test_2_ungranted_flight_never_starts_a_binary`). Each fake arm
binary appends to a counter file when it runs. `run_flight` was refused,
and no `supervisor/` directory was created, for each of these grants:

- none;
- `{}`;
- `authorized` without a probe;
- `authorized` with an empty authorization reference;
- an unknown kind;
- the other suite;
- a one-task subset;
- another destination.

`generate_flight` on that root was refused because no plan exists. An
authorized grant whose probe reports not ready, reports another model
(`qwen4-27b`) or raises was refused before any write. The counter file
never existed. So no binary started in any of these 12 refusals.

**Trials** (`repro_trials.py` `test_1_ungranted_trial_never_starts`). The
fake candidate writes a marker file when it runs. Each of the following
was refused, with no output directory created and no marker written:

| Grant problem | Refusal |
| --- | --- |
| absent grant file | `missing grant file` |
| another case | `grant case does not match the case file` |
| another revision | `grant revision does not match the candidate revision` |
| another binary | `grant binary_sha256 does not match the candidate binary` |
| changed case bytes | `grant case_sha256 mismatch` |
| changed asset manifest | `grant assets_sha256 mismatch` |
| no `wall_s` | `grant ceilings must include wall_s` |
| empty grant ID | `grant id must be a nonempty string` |
| run ceiling above the grant | `ceiling searches exceeds the grant ceiling` |
| changed scenario bytes (re-audit, `test_2b`) | `grant scenario_sha256 mismatch` |

The control was a correct grant. It then ran, wrote the marker and
verified as `complete`.

## Qwen4 rehearsal cannot become a pinned result

At `e012020` no path tried makes a Qwen4 rehearsal the certified result:

- a rehearsal plan (`test_3a`);
- a rehearsal regrade of an authorized flight (`test_defect_3c`, `3e`);
- a rehearsal regrade of a rehearsal flight (`3f`).

Certification also requires the registered DRB-I pin (`3b`, `3d`, `3b2`).
See [B1–B3 closure](#b1b3-closure) for the observations. A Qwen4 judge
*labelled* as the historical judge under an authorized grant is still
undetectable by flight (defect 4).

`quality/rewrite/qwen4_smoke.py` writes no file. It only prints, and no
module imports it. Flight never imports or calls it. I did not run it,
because it is supervisor-only and contacts a live server.

## A close result never triggers another model call

Rerun unchanged at `e012020`: `test_4` and `test_4b` passed with the same
counts.

- `test_4` (DRB-I): the candidate scores 0.5 on nine tasks and 1.0 on task
  95, against 0.51 for current. The result was `close = true` with
  `flips = [95]`, and the full-set `verdict = "met"` was unchanged.
  - The judge was called exactly once, with 20 reports. The arm binaries
    ran exactly 20 times.
  - `verify_flight`, a refused `certify_flight`, a repeated `grade_flight`
    with the same grading ID, and `generate_flight` on the graded root made
    no judge call and no binary run. The repeated `grade_flight` returned
    the stored result.
- `test_4b` (DRB-II): identical scores give `tie = true` and
  `close = true`. The judge was called once with 16 reports, and the
  binaries ran 16 times.
- In code, `_sensitivity_drb1` and `_sensitivity_drb2` recompute from the
  scored report only. Flight has no code path that starts a model or a 27B
  run. The repair added no call site.

## Negative controls

Each plant was made in a disposable copy under `/tmp/runners-reaudit/neg/`.
The tracked tree was never edited. The first five rows repeat the first
audit's plants at `e012020`. The next four undo a director repair.

| Plant | Copy | Row test result in the copy |
| --- | --- | --- |
| `flight.py`: both `run_id` and `report_sha256` row checks → `if False:` (2× each) | `neg/flight-unbound-rows` | exit 1. `test_swapped_score_files_and_tampered_score_file_refused` FAIL, 1 of 16. |
| `flight.py`: certify rehearsal check → `if False:` | `neg/flight-certify-rehearsal` | exit 1. `test_full_drb1…`, `test_full_drb2…` and `test_rehearsal_regrade_of_authorized_flight_is_not_certifiable` FAIL, 3 of 16. |
| `trials.py`: grant revision check → `if False:` | `neg/trials-wrong-pin` | exit 1. `test_cli_preflight_run_and_verify` and `test_wrong_pin_and_digest_mismatch_refused` FAIL, 2 of 11. |
| `releasecheck.py`: executable digest check → `if False:` | `neg/releasecheck-digest` | exit 1. `test_wrong_executable_digest_refused` FAIL, 1 of 7. |
| `rewrite/crates/ceek/src/api.rs`: `if digest != record_hash {` → `if false {` | `neg/rewrite-open-document` (full copy of `rewrite/` without `target`, `cargo test --locked --offline --test app`) | exit 101. 3 of 4 FAILED: `read_only_install_is_forbidden_and_exact_document_selector_refuses_fallbacks`, `cli_mcp_chat_http_round_trips_and_operation_matrix`, `live_pages_describe_stale_view_exact_receipt_and_loss_of_service`. |
| B1 undone: `regrade_grant is not None and regrade_grant["kind"] != "authorized"` → `False` | `neg/flight-b1-revert` | exit 1. `test_rehearsal_regrade_of_authorized_flight_is_not_certifiable` FAIL, 1 of 16. |
| B2 undone: the whole pin comparison in `certify_flight` → `if False:` | `neg/flight-b2-revert` | exit 1. `test_unregistered_manifest_is_not_certifiable` FAIL, 1 of 16. |
| B2 in part: only `(plan["suite"] == "drb1" and plan["input_sha256"] != query)` → `False` | `neg/flight-b2-query-only` | **exit 0, 16 of 16 pass.** Reproducer `test_3b` fails in this copy. See defect 11. |
| B3 undone: `if grant_obj.scenario_sha256 != case_obj.scenario_sha256:` → `if False:` | `neg/trials-b3-revert` | exit 1. `test_scenario_changed_after_grant_refused` FAIL, 1 of 11. |

Only one flight test watches the score-row bindings. The audit's own
`test_1` mutations above are the wider control for that refusal.

## Defects

### Blocking — closed at `e012020`

Each entry keeps the first audit's cause. The closure evidence is in
[B1–B3 closure](#b1b3-closure).

**B1. A rehearsal regrade of an authorized flight was certifiable.**
Owner: `flight`. **Closed.**
- **Cause.** `grade_flight` loaded the regrade grant but ignored its
  `kind`. The result's `rehearsal` and `certifiable` came from the plan
  alone.
- **Effect.** Once a flight was authorized, any later regrade under a
  rehearsal grant became the active result, and `certify_flight` returned
  it. That grant is the Qwen4-first development path in PATH.md.
- **Repair.** The grant's `kind` now joins the plan's `rehearsal` flag, as
  Appendix B proposed.
- **Decision on the open question.** The first audit asked whether a
  rehearsal regrade of an authorized flight should be refused or kept
  inactive. The director decided neither. It stays the labelled,
  uncertifiable active grading, so the Qwen4-first judge rehearsal path
  stays usable. A later authorized regrade makes the flight certifiable
  again. `test_3e` confirms each part of that decision.

**B2. Certification did not recheck the registered pin.** Owner: `flight`.
**Closed** for the tasks of both suites and the DRB-I query digest.
- **Cause.** `prepare_flight` accepts any `manifest` mapping and freezes
  it. `certify_flight` checked only rehearsal and completeness.
- **Effect.** A one-task DRB-I flight with a synthetic query digest was
  certified. [integrity.md](integrity.md) step 1 says "Use the production
  pin, never a synthetic manifest".
- **Repair.** As Appendix B proposed. Synthetic flights stay usable for
  rehearsal and verification.
- **What remains.** The DRB-II input is not covered, because the registry
  pins none (defect 10). No row test watches the query half (defect 11).

**B3. A trial grant did not bind the scenario.** Owner: `trials`.
**Closed.**
- **Cause.** The grant bound `case_sha256`, but the case file names the
  scenario only by path, and no grant field covered the scenario bytes.
- **Effect.** A replaced `scenario.py` ran under a valid grant and verified
  as `complete`.
- **Repair.** The grant requires `scenario_sha256`. `_validate`, which
  `preflight`, `run` and `verify` all call, compares it with the scenario
  digest. `TRIALS.md` documents the field and lists the refusal.
- **Format change.** The `ceek-trial/1` format changed. No grant file
  exists in the tree. Scenario owners (`quic`, `llama`, `congress`,
  `cityhall`) must write the field, or their grants are refused by name.

### Non-blocking

4. **The judge's identity is only a caller label.** Owner: `flight`;
   supervisor duty. Still open. The `probe` checks only the generation
   model. Any `judge_settings` string is accepted under an authorized grant
   and carried into the certified result. Flight cannot detect a Qwen4
   judge labelled as the historical judge, which PATH.md forbids. B1 closes
   only the case where the *grant* says rehearsal. Until a judge probe
   exists, the reviewer must establish `valid_judge` from the served model
   ID outside flight.
5. **Instrument digests are supplied by the caller.** Still open.
   [integrity.md](integrity.md) step 5 takes the scorer and bars digests
   from the registered `drb/SHA256SUMS`. Flight hashes the files it is
   given but cannot compare them with that list, because the history is
   absent from a worker clone. The supervisor must supply those digests
   and the reviewer must check them in `plan.json`.
6. **`preflight` runs scenario code.** Owner: `trials`. Narrowed. `preflight`
   still imports the scenario, so its top-level code runs during "validates
   … without writing anything" (`test_3_preflight_executes_scenario_top_level`
   wrote a planted file). After B3 only the granted bytes can be imported.
   `test_2b` showed a swapped scenario refused before its import side
   effect. `TRIALS.md` should still say that preflight executes the
   scenario's top level.
7. **`ctx.command` inherits the supervisor's environment** when `env` is
   omitted. Still open. A fake key set in the parent reached the child and
   its private raw stdout (`test_4`). It is not in the summary. Flight
   gives arms a clean environment. `trials` should do the same by default,
   or `TRIALS.md` should warn scenario owners, before any real trial whose
   supervisor holds keys.
8. **Summaries can carry machine paths.** Still open. Command normalization
   replaces only the candidate, asset, output and raw paths. An interpreter
   path such as `sys.executable` stays verbatim in `summary.json`.
9. **Flight echoes exception text.** Still open. Its refusals keep
   `str(error)` from a failing probe or judge. Nothing is persisted, but
   PATH.md item 4 asks for "a safe refusal description". `trials` keeps
   only the exception type.
10. **The DRB-II input has no registered digest, so certification cannot
    check it.** New. Owner: the acceptance registry; routed to the
    director.
    - **Evidence.** `test_3g` certified an authorized DRB-II flight whose
      `tasks_and_rubrics.jsonl` is the synthetic fixture with canary
      rubrics. `[case.drb2]` pins `tasks` only, and its `requires` names
      the file as external. Flight does check `provenance.rubrics_sha256`
      against `plan["input_sha256"]`, but that digest is the caller's.
    - **Why it is not B2 reopened.** B2's correction compares with every
      digest the registry holds. Flight cannot check a digest that does
      not exist.
    - **Smallest correction.** An `input_sha256` for `[case.drb2]` in
      `acceptance.toml`, taken from the registered `drb2/vendor/SHA256SUMS`.
      `certify_flight` would then compare it as it does for DRB-I. This is
      a change to the shared registry, which only the operator or director
      may make. The worker clone lacks the history needed to read the
      digest.
    - **Until then.** A DRB-II receipt reviewer must check the plan's
      `input_sha256` against that list. The README already says synthetic
      data cannot close a DRB case.
11. **No row test watches the DRB-I query check on its own.** New. Owner:
    `flight`.
    - **Evidence.** The plant `flight-b2-query-only` removes the
      `input_sha256 != query` half of the certify check, and all 16 flight
      tests still pass. The row test for B2 changes the tasks as well, so
      the task half alone refuses it.
    - **Smallest correction.** A row test like reproducer `test_3b`:
      certify an authorized flight on the pinned tasks with the synthetic
      query, and expect `registered acceptance pin`.
12. **Appendix A now loads only B3.** Owner: this audit. Its `load_tests`
    skips any name that also exists on `FlightTests` or `TrialsTests`. The
    director added B1 and B2 to `FlightTests` under the same names, so
    `blockers.py` reports `Ran 1 test … OK`. The callers are now row tests,
    and the re-audit ran them by name (3 OK). Appendix A is kept verbatim
    as the record of the first audit's callers.

## Boundaries

- **Grants are local files, not authentication.** Anyone who can write a
  grant file can grant. The drivers bind a grant to exact bytes and refuse
  any mismatch. They cannot tell an operator's grant from a forged one.
  Authority stays with the supervisor process, as PATH.md says.
- **The supervisor store is trusted.** `plan.json` and `plan.sha256` sit
  side by side under `supervisor/`. Someone who rewrites both rewrites the
  plan, and with it the tasks and input digest that certification now
  compares. Receipts in `quality/rewrite/proofs/` are written by the
  reviewer, independently of `certify_flight`.
- **The scenario is hashed, then imported by path.** `_load_scenario`
  re-hashes the file and then lets the import system read it again. A
  writer racing between those two reads is outside this model, like a
  writer of the grant file.
- **Only `wall_s` is enforced by `trials`.** The other ceilings are debited
  only through `ctx.charge`, so a scenario that never charges is bounded by
  `wall_s` alone. `ctx.command` also runs any argv, not only the candidate.
- **The B2 positive control replaces the registry in process.** `test_3b2`
  and `3e` set `flight.ACCEPTANCE` to a temporary file. This shows the
  comparison, not that any real flight matches the real pin.

## Frozen interfaces

Scenario owners and the trial supervisor build on these formats as they
stand at `e012020` (digests above). Any other change to them needs a new
audit.

### `trials.py` — format `ceek-trial/1`

- **Candidate** `{name, revision (40 hex), binary (relative to the file),
  binary_sha256}`. The binary must exist, match its digest and be
  executable.
- **Case** `{case, scope, expected, rejected, scenario}`. `expected` and
  `rejected` are a nonempty string or a list of strings. `scenario` is a
  Python file defining `run(ctx)`.
- **Asset manifest** `{case, assets: [{name, path, sha256}]}`. Every asset
  is required. Names are unique `[A-Za-z0-9_.-]+`. A missing asset is
  refused by name.
- **Grant** `{grant, case, revision, binary_sha256, case_sha256,
  assets_sha256, scenario_sha256, ceilings, private_sentinels?}`.
  - `scenario_sha256` is **required**. It is the SHA-256 of the scenario
    file's exact bytes. A missing or malformed value is refused as `grant
    scenario_sha256 must be 64 lowercase hexadecimal digits`. A mismatch
    is refused as `grant scenario_sha256 mismatch` by `preflight`, `run`
    and `verify`, before any output directory is created and before the
    scenario is imported.
  - `ceilings` uses exactly the keys `searches`, `fetches`, `rounds`,
    `tokens`, `wall_s` and `spend`. `wall_s` is required and positive.
  - The run ceilings must have the same keys and may not exceed the
    grant's.
- **`run(ctx) -> mapping`** of finite JSON values. `ctx` exposes:
  - `candidate`, `case`, `assets`, `asset_hashes`, `grant`, `ceilings`,
    `output_dir` and `raw_dir`;
  - `command(argv, *, cwd, env, timeout, check)` returning
    `CommandResult(argv, returncode, duration_s, stdout, stderr)`;
  - `write_raw(name, data)`;
  - `charge(key, amount)`.
- **Output** `<output>/claim.json` (written before the scenario),
  `summary.json` (written last) and `raw/` (mode 0700, files 0600). The
  output root is created 0700, outside Git, and must not already exist.
  - `claim.json` keys: `format`, `status = "running"`, `case`,
    `candidate_revision`, `binary_sha256`, `grant`, `case_sha256`,
    `assets_sha256`, `ceilings`.
  - `summary.json` keys: exactly `format`, `status`, `case`, `candidate`,
    `grant`, `scenario`, `assets`, `ceilings`, `usage`, `commands`, `raw`,
    `results`.
    - The `grant` block holds `grant`, `case`, `revision`,
      `binary_sha256`, `case_sha256`, `assets_sha256` and `ceilings`.
    - The granted scenario digest is `scenario.sha256`.
  - The SHA-256 of `summary.json` is the digest a receipt records.
- **CLI** `trials.py {preflight|run|verify} --candidate --case --assets
  --grant --ceiling key=value… --output`. It prints one JSON object on
  success. On refusal it prints `trials: <reason>` to stderr and exits 2.

### `flight.py` — the DRB trial manifest

- **Pin.** `acceptance.toml` `[case.drb1] tasks` and `query_sha256`, and
  `[case.drb2] tasks`. The DRB-II input digest is supplied separately and
  is not registered (defect 10).
  - `prepare_flight` freezes any manifest it is given, so synthetic
    flights can rehearse and verify.
  - **Certification requires the registered pin.** `certify_flight`
    reloads the frozen plan. It refuses with `flight does not use the
    registered acceptance pin` unless `plan.tasks` equals the registered
    tasks for the suite and, for DRB-I, `plan.input_sha256` equals the
    registered `query_sha256`.
- **Grant** `{id, suite, tasks (= pinned), destination (= work root),
  kind: "rehearsal" | "authorized", authorization (required when
  authorized), regrade: bool}`.
  - An authorized grant requires `probe(settings) -> {"ready": true,
    "model_id": <frozen model>}`.
  - A result is a rehearsal when the plan is a rehearsal **or** the grading
    ran under a regrade grant whose `kind` is not `authorized`. A rehearsal
    has `rehearsal = true` and `certifiable = false`.
  - **A rehearsal regrade stays the labelled, uncertifiable active grading
    by decision.** It becomes `active` in `gradings.json` and its entry
    carries `rehearsal = true`. `certify_flight` refuses it with `rehearsal
    result cannot be certified`. Earlier gradings stay on disk. A later
    regrade under an authorized grant makes the flight certifiable again.
- **Instruments.** DRB-I: `query`, `race_scorer`, `fact_scorer`, `bars`.
  DRB-II: `tasks_and_rubrics`, `scorer`, `calibration`, and optionally
  `intervals.perplexity` only. Each comes with a digest.
- **Budgets.** Exactly `searches`, `fetches`, `rounds`, `tokens`, `wall_s`
  and `spend`, per task.
- **Binary protocol.**
  - Invocation: `<binary> --suite S --task ID --arm ARM --snapshot PATH
    --budget JSON --settings JSON`, with the prompt alone on stdin.
  - Environment: a clean one holding `PATH`, `HOME`, `TMPDIR`,
    `SVRNMESH_DATA_DIR` and `FLIGHT_*`.
  - Output: `report.md`, plus `usage.json`
    `{outcome: ok|unknown|blocked, cost: {the six keys}}`.
- **Judge protocol.** `judge(suite, reports)` takes descriptors
  `{suite, task, arm, run_id, report_sha256, bytes}`. It returns DRB-I
  `{race: {arm: [rows]}, fact: {arm: [rows]}}` or DRB-II
  `{scores: {arm: [rows]}}`. Each row carries the original `id`, `arm`,
  `run_id` and `report_sha256`, an optional `judge` that must equal the
  grading identity, and then `overall_score`, `counts` or `total_score`.
- **Frozen plan keys** (`supervisor/plan.json` and its digest in
  `plan.sha256`): `version`, `suite`, `tasks`, `manifest`, `input_path`,
  `input_sha256`, `binaries`, `instruments`, `calibration`,
  `perplexity_interval`, `snapshot`, `holdout_paths`, `model_settings`,
  `judge_settings`, `budgets`, `conditions`, `grant`, `rehearsal`,
  `run_ids`. Run IDs are `<arm>-<suite>-<task>`.
- **Result keys.** `suite`, `complete`, `pinned_ids`, `plan_sha256`,
  `ledger_sha256`, `grading_id`, `grading`, `pairing`, `report`,
  `qualifies`, `verdict`, `tie`, `sensitivity`, `close`, `rehearsal`,
  `certifiable`.

## Not done in this audit

- No hand-driven CLI, MCP, chat or HTTP session ran in either round. In
  the first audit the session's permissions refused the binary. The client
  evidence is the child-process tests and `releasecheck.py` listed above.
- `node --test rewrite/ui/test.mjs` was not run in either round. The first
  audit's session refused it. The app test runs the live pages under node
  instead.
- `cargo test --test http --test sessions` was not rerun. Neither file nor
  the binary changed since the first audit.
- `qwen4_smoke.py`, any live model, any judge, the registered DRB inputs
  and the history checkout were not used. Nothing here judges the DRB
  cases. With the real registry, no offline DRB-I flight can certify. The
  certify success path was shown only under a disposable registry
  (`test_3b2`, `3e`).
- Defects 10 and 11 were not repaired. This row may change only this file.

## Line delta

Source: 0 lines. Tests: 0 lines. Only this file changed. The commit body
records its line count. The appendices are the scripts that were run,
verbatim.

## Appendix A — failing callers (`/tmp/runners-audit/blockers.py`)

These are the first audit's callers, kept verbatim. At `e012020` each is a
row test. Because of the name filter in `load_tests` (defect 12), the
script now runs only B3. The re-audit loaded all three by name.

```python
import sys, unittest
from pathlib import Path
sys.path.insert(0, "quality/rewrite")
import test_flight as tf, test_trials as tt
from flight import FlightError, certify_flight, regrade_flight, run_flight
from trials import TrialError, run

PROBE = lambda settings: {"ready": True, "model_id": "fake-qwen4"}
T = tf.DRB1_TASKS
RACE_C, RACE_U = {t: 0.6 for t in T}, {t: 0.5 for t in T}
FACT = {t: {"supported": 3, "unsupported": 1, "unknown": 0} for t in T}


class B1(tf.FlightTests):
    def test_rehearsal_regrade_of_authorized_flight_is_not_certifiable(self):
        fx, work = self.drb1_fixture(), self.tmp / "w"
        kw = self.prepare_kwargs(fx, work, self.snapshot(), self.grant("drb1", T, work, kind="authorized"), probe=PROBE)
        run_flight(work, "drb1", **kw, judge=self.drb1_grader(RACE_C, RACE_U, FACT, FACT), grading={"id": "g1"})
        result = regrade_flight(work, grading={"id": "g-qwen4"}, judge=self.drb1_grader(RACE_U, RACE_C, FACT, FACT),
                                grant=self.grant("drb1", T, work, kind="rehearsal", regrade=True),
                                judge_settings="qwen4-35b-a3b-rehearsal")
        self.assertFalse(result["certifiable"])
        with self.assertRaises(FlightError):
            certify_flight(work)


class B2(tf.FlightTests):
    def test_unregistered_manifest_is_not_certifiable(self):
        fx, work, one = self.drb1_fixture(), self.tmp / "w", [T[0]]
        query = self.write(self.assets / "q.jsonl", tf.jsonl([{"id": one[0], "topic": "t", "language": "en", "prompt": "p"}]))
        scorer = self.write(self.assets / "score_race.py", f"SUBSET_IDS = {one!r}\n")
        sha = tf.digest(query.read_bytes())
        ins = dict(fx["instruments"], query=str(query), race_scorer=str(scorer))
        ins["digests"] = dict(ins["digests"], query=sha, race_scorer=tf.digest(scorer.read_bytes()))
        kw = self.prepare_kwargs(fx, work, self.snapshot(), self.grant("drb1", one, work, kind="authorized"), probe=PROBE,
                                 input_path=query, input_sha256=sha, instruments=ins,
                                 manifest={"case": {"drb1": {"tasks": one, "query_sha256": sha}}})

        def judge(suite, reports):
            out = {"race": {}, "fact": {}}
            for r in reports:
                row = {"id": r["task"], "arm": r["arm"], "run_id": r["run_id"], "report_sha256": r["report_sha256"]}
                out["race"].setdefault(r["arm"], []).append({**row, "overall_score": 0.6 if r["arm"] == "candidate" else 0.5})
                out["fact"].setdefault(r["arm"], []).append({**row, "counts": FACT[one[0]]})
            return out

        run_flight(work, "drb1", **kw, judge=judge, grading={"id": "g1"})
        with self.assertRaises(FlightError):
            certify_flight(work)


class B3(tt.TrialsTests):
    def test_scenario_changed_after_grant_is_refused(self):
        fx = self.fixture("swap")
        fx.build_grant()
        fx.write_scenario("def run(ctx):\n    return {'ungranted': True}\n")
        with self.assertRaises(TrialError):
            run(fx.candidate, fx.case, fx.assets, fx.grant, fx.output, ceilings=fx.ceilings)
        self.assertFalse(fx.output.exists())


def load_tests(loader, tests, pattern):
    return unittest.TestSuite(cls(n) for cls in (B1, B2, B3) for n in dir(cls) if n.startswith("test_") and n not in dir(tf.FlightTests) and n not in dir(tt.TrialsTests))


if __name__ == "__main__":
    unittest.main()
```

## Appendix B — smallest corrections, tested in a copy

*First audit.* The director applied these hunks at `e012020`, adding
comments and placing the scenario check after the case check
([B1–B3 closure](#b1b3-closure)).

`/tmp/runners-audit/fix.py` copies `quality/rewrite` to
`/tmp/runners-audit/fix/`, applies the hunks below, and runs
`test_flight.py`, `test_trials.py` and Appendix A there. It printed:

```text
net lines added: 13
test_flight.py OK Ran 14 tests
test_trials.py OK Ran 10 tests
blockers: 3 tests OK
```

```diff
--- a/quality/rewrite/flight.py
+++ b/quality/rewrite/flight.py
@@ -1892,4 +1892,7 @@
         if not regrade_grant["regrade"]:
             raise FlightError("regrading requires a grant with regrade enabled")
+    rehearsal = plan["rehearsal"] or (
+        regrade_grant is not None and regrade_grant["kind"] != "authorized"
+    )
     if judge_settings is not None:
         requested_judge = judge_settings
@@ -1969,5 +1972,5 @@
             "pairing": partial,
             "reason": message,
-            "rehearsal": plan["rehearsal"],
+            "rehearsal": rehearsal,
             "certifiable": False,
         }
@@ -2027,5 +2030,5 @@
             "sha256": snapshot_sha,
         },
-        "rehearsal": plan["rehearsal"],
+        "rehearsal": rehearsal,
     }
     instruments = _instruments_for_scoring(plan, grading_entry)
@@ -2065,6 +2068,6 @@
         "sensitivity": sensitivity,
         "close": bool(sensitivity["close"]),
-        "rehearsal": plan["rehearsal"],
-        "certifiable": not plan["rehearsal"],
+        "rehearsal": rehearsal,
+        "certifiable": not rehearsal,
     }
     result_bytes = _json_file_bytes(result)
@@ -2136,4 +2139,8 @@
     if not result.get("complete"):
         raise FlightError("incomplete flight cannot be certified")
+    _root, plan, _sha = _load_plan(work_root)
+    tasks, query = _pinned(_load_manifest(ACCEPTANCE), plan["suite"])
+    if plan["tasks"] != tasks or (plan["suite"] == "drb1" and plan["input_sha256"] != query):
+        raise FlightError("flight does not use the registered acceptance pin")
     return result
 
--- a/quality/rewrite/trials.py
+++ b/quality/rewrite/trials.py
@@ -93,4 +93,5 @@
     case_sha256: str
     assets_sha256: str
+    scenario_sha256: str
     ceilings: Mapping[str, object]
     private_sentinels: tuple[str, ...]
@@ -302,4 +303,5 @@
     case_sha256 = _digest(value.get("case_sha256"), "grant case_sha256")
     assets_sha256 = _digest(value.get("assets_sha256"), "grant assets_sha256")
+    scenario_sha256 = _digest(value.get("scenario_sha256"), "grant scenario_sha256")
     ceilings = _validate_ceilings(value.get("ceilings"), "grant ceilings")
     raw_sentinels = value.get("private_sentinels", [])
@@ -318,4 +320,5 @@
         case_sha256=case_sha256,
         assets_sha256=assets_sha256,
+        scenario_sha256=scenario_sha256,
         ceilings=ceilings,
         private_sentinels=tuple(sentinels),
@@ -344,4 +347,6 @@
     if grant_obj.binary_sha256 != candidate_obj.binary_sha256:
         raise TrialError("grant binary_sha256 does not match the candidate binary")
+    if grant_obj.scenario_sha256 != case_obj.scenario_sha256:
+        raise TrialError("grant scenario_sha256 mismatch")
     if grant_obj.case_sha256 != case_obj.sha256:
         raise TrialError("grant case_sha256 mismatch")
--- a/quality/rewrite/test_trials.py
+++ b/quality/rewrite/test_trials.py
@@ -113,4 +113,5 @@
             "case_sha256": sha256_file(self.case),
             "assets_sha256": sha256_file(self.assets),
+            "scenario_sha256": sha256_file(self.scenario),
             "ceilings": dict(self.ceilings),
             "private_sentinels": [],
```

## Appendix C — `/tmp/runners-reaudit/repro_flight.py`

Re-audit revision of the first audit's reproducer.

- `test_3b` now expects certification to refuse a synthetic pin. The first
  audit's version, `test_3b_control_authorized_flight_certifies`, raised
  `flight does not use the registered acceptance pin` at `e012020`.
- `test_3b2`, `3e`, `3f` and `3g` and the `with_registered_pin` helper are
  new.
- All other tests are unchanged.

```python
"""REVIEW-audit-runners reproducer for flight.py (synthetic fixtures only).

Run from the repository root:
    python3 -I /tmp/runners-reaudit/repro_flight.py -v
It reuses the fixtures of quality/rewrite/test_flight.py.  Tests named
``test_defect_*`` assert the behaviour the audit expects; a failure there is a
reproduced defect.
"""
import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path.cwd() / "quality/rewrite"))

import test_flight as tf  # noqa: E402
from flight import (  # noqa: E402
    FlightError,
    certify_flight,
    generate_flight,
    grade_flight,
    prepare_flight,
    regrade_flight,
    run_flight,
    verify_flight,
)

T1 = tf.DRB1_TASKS
T2 = tf.DRB2_TASKS
PROBE = staticmethod(lambda settings: {"ready": True, "model_id": "fake-qwen4"})


def counting(grader, calls):
    def judge(suite, reports):
        calls.append(len(reports))
        return grader(suite, reports)

    return judge


class RunnerAudit(tf.FlightTests):
    # Only the audit tests below are loaded (see load_tests); the original
    # tests are rerun separately with the row command.
    def scores(self, race_c=0.6, race_u=0.5):
        race_c = {t: race_c for t in T1}
        race_u = {t: race_u for t in T1}
        fact = {t: {"supported": 3, "unsupported": 1, "unknown": 0} for t in T1}
        return race_c, race_u, fact

    # ---------------------------------------------------------- 1. swaps
    def test_1_unbound_and_swapped_rows_refused_drb1(self):
        fx = self.drb1_fixture()
        work = self.tmp / "w1"
        grant = self.grant("drb1", T1, work)
        prepare_flight(work, "drb1", **self.prepare_kwargs(fx, work, self.snapshot("s1"), grant))
        generate_flight(work)
        rc, ru, fact = self.scores()
        good = self.drb1_grader(rc, ru, fact, fact)

        def mutate(fn):
            def judge(suite, reports):
                out = good(suite, reports)
                fn(out)
                return out

            return judge

        def drop(key):
            return lambda out: out["race"]["candidate"][0].pop(key)

        def other_task(out):
            rows = out["race"]["candidate"]
            rows[0]["report_sha256"], rows[1]["report_sha256"] = (
                rows[1]["report_sha256"],
                rows[0]["report_sha256"],
            )

        def swap_arm_lists(out):
            out["race"]["candidate"], out["race"]["current"] = (
                out["race"]["current"],
                out["race"]["candidate"],
            )

        def relabel_arm(out):
            for row in out["race"]["current"]:
                row["arm"] = "candidate"
            out["race"]["candidate"], out["race"]["current"] = (
                out["race"]["current"],
                out["race"]["candidate"],
            )

        def duplicate(out):
            out["fact"]["current"].append(dict(out["fact"]["current"][0]))

        def missing(out):
            out["fact"]["current"].pop()

        def extra_arm(out):
            out["race"]["perplexity"] = []

        def unpinned(out):
            out["race"]["candidate"][0]["id"] = 1

        cases = {
            "no run_id": drop("run_id"),
            "no report_sha256": drop("report_sha256"),
            "no arm": drop("arm"),
            "report digest of another task": other_task,
            "arm lists swapped": swap_arm_lists,
            "arm lists swapped and relabelled": relabel_arm,
            "duplicate row": duplicate,
            "missing row": missing,
            "unknown arm": extra_arm,
            "unpinned task": unpinned,
        }
        refused = {}
        for label, fn in cases.items():
            with self.assertRaises(FlightError, msg=label) as caught:
                grade_flight(work, grading={"id": "g-bad"}, judge=mutate(fn))
            refused[label] = str(caught.exception)
        swapped = self.drb1_grader(rc, ru, fact, fact, swap_bindings=True)
        with self.assertRaises(FlightError) as caught:
            grade_flight(work, grading={"id": "g-bad"}, judge=swapped)
        refused["bindings swapped between arms"] = str(caught.exception)
        self.assertFalse((work / "supervisor/result.json").exists())
        self.assertFalse((work / "supervisor/gradings.json").exists())
        print(json.dumps(refused, indent=1), file=sys.stderr)

        result = grade_flight(work, grading={"id": "g-good"}, judge=good)
        self.assertTrue(result["qualifies"])
        files = result["grading"]["score_files"]
        for metric in ("race", "fact"):
            a = Path(files[f"{metric}.candidate.jsonl"]["path"])
            b = Path(files[f"{metric}.current.jsonl"]["path"])
            da, db = a.read_bytes(), b.read_bytes()
            a.chmod(0o644)
            b.chmod(0o644)
            a.write_bytes(db)
            b.write_bytes(da)
            with self.assertRaises(FlightError):
                verify_flight(work)
            with self.assertRaises(FlightError):
                certify_flight(work)
            a.write_bytes(da)
            b.write_bytes(db)
        self.assertEqual(verify_flight(work)["grading_id"], "g-good")

    def test_1b_swapped_score_files_refused_drb2(self):
        fx = self.drb2_fixture()
        work = self.tmp / "w1b"
        grant = self.grant("drb2", T2, work)
        prepare_flight(work, "drb2", **self.prepare_kwargs(fx, work, self.snapshot("s1b"), grant))
        generate_flight(work)
        cand = {t: 0.7 for t in T2}
        cur = {t: 0.5 for t in T2}
        ppl = {t: 0.6 for t in T2}
        result = grade_flight(work, grading={"id": "g"}, judge=self.drb2_grader(cand, cur))
        self.assertTrue(result["complete"])
        files = result["grading"]["score_files"]
        names = sorted(files)
        print("drb2 score files:", names, file=sys.stderr)
        a, b = (Path(files[n]["path"]) for n in names if "candidate" in n or "current" in n)
        da, db = a.read_bytes(), b.read_bytes()
        a.chmod(0o644)
        b.chmod(0o644)
        a.write_bytes(db)
        b.write_bytes(da)
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        print("drb2 swap:", caught.exception, file=sys.stderr)

    # ---------------------------------------------------- 2. no grant, no run
    def test_2_ungranted_flight_never_starts_a_binary(self):
        counter = self.assets / "counter.txt"
        fx = self.drb1_fixture(
            candidate_config={"counter": str(counter)},
            current_config={"counter": str(counter)},
        )
        snap = self.snapshot("s2")
        work = self.tmp / "w2"
        good = self.grant("drb1", T1, work)
        bad = {
            "none": None,
            "empty": {},
            "authorized without probe": self.grant("drb1", T1, work, kind="authorized"),
            "authorized without reference": {**self.grant("drb1", T1, work, kind="authorized"), "authorization": ""},
            "unknown kind": {**good, "kind": "real"},
            "other suite": {**good, "suite": "drb2"},
            "subset of tasks": {**good, "tasks": T1[:1]},
            "other destination": {**good, "destination": str(self.tmp / "else")},
        }
        for label, grant in bad.items():
            with self.assertRaises(FlightError, msg=label):
                run_flight(work, "drb1", **self.prepare_kwargs(fx, work, snap, grant))
            self.assertFalse((work / "supervisor").exists(), label)
        with self.assertRaises(FlightError):
            generate_flight(work)
        self.assertFalse(counter.exists())
        refused_probe = {
            "not ready": lambda s: {"ready": False, "model_id": "fake-qwen4"},
            "other model": lambda s: {"ready": True, "model_id": "qwen4-27b"},
            "probe raises": lambda s: (_ for _ in ()).throw(RuntimeError("down")),
        }
        auth = self.grant("drb1", T1, work, kind="authorized")
        for label, probe in refused_probe.items():
            with self.assertRaises(FlightError, msg=label):
                run_flight(work, "drb1", **self.prepare_kwargs(fx, work, snap, auth, probe=probe))
        self.assertFalse(counter.exists())
        self.assertFalse((work / "supervisor").exists())

    # -------------------------------------------- 3. rehearsal stays rehearsal
    def authorized_flight(self, work, judge="judge-historical"):
        fx = self.drb1_fixture(judge=judge)
        grant = self.grant("drb1", T1, work, kind="authorized")
        rc, ru, fact = self.scores()
        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, self.snapshot(work.name), grant, probe=PROBE),
            judge=self.drb1_grader(rc, ru, fact, fact),
            grading={"id": "g-authorized"},
        )
        return fx, result

    def test_3a_rehearsal_plan_never_certifies_even_after_authorized_regrade(self):
        fx = self.drb1_fixture()
        work = self.tmp / "w3a"
        grant = self.grant("drb1", T1, work)
        rc, ru, fact = self.scores()
        run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, self.snapshot("s3a"), grant),
            judge=self.drb1_grader(rc, ru, fact, fact),
            grading={"id": "g-qwen4"},
        )
        regrant = self.grant("drb1", T1, work, kind="authorized", regrade=True)
        result = regrade_flight(
            work,
            grading={"id": "g-historical"},
            judge=self.drb1_grader(rc, ru, fact, fact),
            grant=regrant,
            judge_settings="judge-historical",
        )
        self.assertTrue(result["rehearsal"])
        self.assertFalse(result["certifiable"])
        with self.assertRaises(FlightError):
            certify_flight(work)

    def test_3b_authorized_synthetic_flight_is_certifiable_but_certify_refuses_pin(self):
        # Re-audit at e012020: after B2 a synthetic DRB-I query is never the
        # registered pin, so the former control is now refused at certify.
        work = self.tmp / "w3b"
        _fx, result = self.authorized_flight(work)
        self.assertTrue(result["certifiable"])
        with self.assertRaisesRegex(FlightError, "registered acceptance pin"):
            certify_flight(work)

    def with_registered_pin(self, manifest):
        # Positive control for B2: point flight.ACCEPTANCE at a disposable
        # registry whose pin equals the synthetic fixture's.
        import flight
        import tomllib
        registry = tomllib.loads(Path(flight.ACCEPTANCE).read_text(encoding="utf-8"))
        lines = []
        for suite, pin in manifest["case"].items():
            lines.append(f"[case.{suite}]")
            lines.append(f"tasks = {list(pin['tasks'])!r}")
            if "query_sha256" in pin:
                lines.append(f"query_sha256 = {pin['query_sha256']!r}")
        for suite in ("drb1", "drb2"):
            if suite not in manifest["case"]:
                lines.append(f"[case.{suite}]")
                lines.append(f"tasks = {registry['case'][suite]['tasks']!r}")
                if suite == "drb1":
                    lines.append(f"query_sha256 = {registry['case'][suite]['query_sha256']!r}")
        path = self.write(self.tmp / "registry" / "acceptance.toml", "\n".join(lines) + "\n")
        saved = flight.ACCEPTANCE
        flight.ACCEPTANCE = path
        self.addCleanup(setattr, flight, "ACCEPTANCE", saved)

    def test_3b2_positive_control_registered_pin_certifies(self):
        work = self.tmp / "w3b2"
        fx, result = self.authorized_flight(work)
        self.with_registered_pin(fx["manifest"])
        certified = certify_flight(work)
        self.assertEqual(certified["grading_id"], "g-authorized")
        print("certified under a disposable registry equal to the fixture pin:",
              {k: certified[k] for k in ("grading_id", "rehearsal", "certifiable", "verdict")}, file=sys.stderr)

    def test_3e_rehearsal_regrade_stays_active_labelled_then_authorized_regrade_restores(self):
        work = self.tmp / "w3e"
        fx, _result = self.authorized_flight(work)
        self.with_registered_pin(fx["manifest"])
        self.assertEqual(certify_flight(work)["grading_id"], "g-authorized")
        rc, ru, fact = self.scores(race_c=0.4, race_u=0.5)
        rehearsal = regrade_flight(
            work,
            grading={"id": "g-qwen4-rehearsal"},
            judge=self.drb1_grader(rc, ru, fact, fact),
            grant=self.grant("drb1", T1, work, kind="rehearsal", regrade=True),
            judge_settings="qwen4-35b-a3b-rehearsal",
        )
        self.assertTrue(rehearsal["rehearsal"])
        self.assertFalse(rehearsal["certifiable"])
        active = verify_flight(work)
        # Decision (e012020): the rehearsal regrade is the active grading,
        # labelled and uncertifiable; it is neither refused nor inactive.
        self.assertEqual(active["grading_id"], "g-qwen4-rehearsal")
        self.assertEqual(active["grading"]["judge"], "qwen4-35b-a3b-rehearsal")
        index = json.loads((work / "supervisor/gradings.json").read_text())
        self.assertEqual(index["active"], "g-qwen4-rehearsal")
        self.assertTrue(index["gradings"]["g-qwen4-rehearsal"]["rehearsal"])
        self.assertFalse(index["gradings"]["g-authorized"]["rehearsal"])
        with self.assertRaisesRegex(FlightError, "rehearsal result cannot be certified"):
            certify_flight(work)
        rc, ru, fact = self.scores()
        restored = regrade_flight(
            work,
            grading={"id": "g-historical-2"},
            judge=self.drb1_grader(rc, ru, fact, fact),
            grant=self.grant("drb1", T1, work, kind="authorized", regrade=True),
            judge_settings="judge-historical",
        )
        self.assertFalse(restored["rehearsal"])
        self.assertTrue(restored["certifiable"])
        self.assertEqual(certify_flight(work)["grading_id"], "g-historical-2")
        print("gradings:", sorted(index["gradings"]), "active after restore:",
              verify_flight(work)["grading_id"], file=sys.stderr)

    def test_3f_rehearsal_regrade_of_rehearsal_flight_stays_rehearsal(self):
        work = self.tmp / "w3f"
        fx = self.drb1_fixture()
        rc, ru, fact = self.scores()
        run_flight(work, "drb1", **self.prepare_kwargs(fx, work, self.snapshot("s3f"), self.grant("drb1", T1, work)),
                   judge=self.drb1_grader(rc, ru, fact, fact), grading={"id": "g1"})
        self.with_registered_pin(fx["manifest"])
        result = regrade_flight(work, grading={"id": "g2"}, judge=self.drb1_grader(rc, ru, fact, fact),
                                grant=self.grant("drb1", T1, work, kind="rehearsal", regrade=True))
        self.assertTrue(result["rehearsal"])
        with self.assertRaisesRegex(FlightError, "rehearsal result cannot be certified"):
            certify_flight(work)

    def test_3g_observe_drb2_synthetic_rubrics_on_pinned_tasks(self):
        # The registry pins DRB-II tasks only, so certify cannot tell a
        # synthetic tasks_and_rubrics file from the registered one.
        fx = self.drb2_fixture(judge="judge-historical")
        work = self.tmp / "w3g"
        grant = self.grant("drb2", T2, work, kind="authorized")
        cand = {t: 0.7 for t in T2}
        cur = {t: 0.5 for t in T2}
        run_flight(work, "drb2", **self.prepare_kwargs(fx, work, self.snapshot("s3g"), grant, probe=PROBE),
                   judge=self.drb2_grader(cand, cur), grading={"id": "g"})
        certified = certify_flight(work)
        print("drb2 synthetic rubrics certified:",
              {k: certified[k] for k in ("grading_id", "pinned_ids", "verdict", "certifiable")}, file=sys.stderr)
        self.assertEqual(certified["pinned_ids"], T2)

    def test_defect_3c_rehearsal_regrade_of_authorized_flight_is_not_certifiable(self):
        work = self.tmp / "w3c"
        self.authorized_flight(work)
        rc, ru, fact = self.scores(race_c=0.4, race_u=0.5)
        rehearsal_regrade = self.grant("drb1", T1, work, kind="rehearsal", regrade=True)
        result = regrade_flight(
            work,
            grading={"id": "g-qwen4-rehearsal"},
            judge=self.drb1_grader(rc, ru, fact, fact),
            grant=rehearsal_regrade,
            judge_settings="qwen4-35b-a3b-rehearsal",
        )
        print(
            "rehearsal regrade:",
            {k: result[k] for k in ("grading_id", "rehearsal", "certifiable", "verdict")},
            file=sys.stderr,
        )
        certified = None
        try:
            certified = certify_flight(work)["grading"]["judge"]
        except FlightError as error:
            certified = f"refused: {error}"
        print("certify after rehearsal regrade:", certified, file=sys.stderr)
        self.assertFalse(result["certifiable"], "a rehearsal-kind regrade grant produced a certifiable result")

    def test_defect_3d_unregistered_manifest_is_not_certifiable(self):
        # An authorized flight over a caller-supplied one-task manifest.
        fx = self.drb1_fixture()
        one = [T1[0]]
        rows = [{"id": one[0], "topic": "t", "language": "en", "prompt": "synthetic one task"}]
        query = self.write(self.assets / "one" / "query.jsonl", tf.jsonl(rows))
        sha = tf.digest(query.read_bytes())
        manifest = {"case": {"drb1": {"tasks": one, "query_sha256": sha}}}
        instruments = dict(fx["instruments"])
        instruments["query"] = str(query)
        scorer = self.write(self.assets / "one" / "score_race.py", f"SUBSET_IDS = {one!r}\n")
        instruments["race_scorer"] = str(scorer)
        instruments["digests"] = {
            **instruments["digests"],
            "query": sha,
            "race_scorer": tf.digest(scorer.read_bytes()),
        }
        work = self.tmp / "w3d"
        grant = self.grant("drb1", one, work, kind="authorized")

        def grader(suite, reports):
            race = {}
            fact = {}
            for r in reports:
                row = {"id": r["task"], "arm": r["arm"], "run_id": r["run_id"], "report_sha256": r["report_sha256"]}
                race.setdefault(r["arm"], []).append({**row, "overall_score": 0.6 if r["arm"] == "candidate" else 0.5})
                fact.setdefault(r["arm"], []).append({**row, "counts": {"supported": 3, "unsupported": 1, "unknown": 0}})
            return {"race": race, "fact": fact}

        try:
            result = run_flight(
                work,
                "drb1",
                **self.prepare_kwargs(
                    fx, work, self.snapshot("s3d"), grant, probe=PROBE,
                    input_path=query, input_sha256=sha, instruments=instruments, manifest=manifest,
                ),
                judge=grader,
                grading={"id": "g-one"},
            )
        except FlightError as error:
            print("one-task manifest refused at run:", error, file=sys.stderr)
            return
        certified = None
        try:
            certified = certify_flight(work)
        except FlightError as error:
            print("one-task manifest refused at certify:", error, file=sys.stderr)
            return
        print(
            "one-task flight certified:",
            {"pinned_ids": certified["pinned_ids"], "verdict": certified["verdict"], "certifiable": certified["certifiable"]},
            file=sys.stderr,
        )
        self.fail("certify_flight certified a flight whose manifest is not the registered acceptance pin")

    # ------------------------------------------- 4. close never calls again
    def test_4_close_result_makes_no_further_model_or_judge_call(self):
        counter = self.assets / "counter4.txt"
        fx = self.drb1_fixture(
            candidate_config={"counter": str(counter)},
            current_config={"counter": str(counter)},
        )
        work = self.tmp / "w4"
        grant = self.grant("drb1", T1, work)
        high = T1[-1]
        rc = {t: 0.5 for t in T1}
        rc[high] = 1.0
        ru = {t: 0.51 for t in T1}
        fc = {t: {"supported": 4, "unsupported": 1, "unknown": 0} for t in T1}
        fu = {t: {"supported": 3, "unsupported": 1, "unknown": 0} for t in T1}
        calls = []
        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, self.snapshot("s4"), grant),
            judge=counting(self.drb1_grader(rc, ru, fc, fu), calls),
            grading={"id": "g"},
        )
        self.assertTrue(result["close"])
        self.assertEqual(result["sensitivity"]["flips"], [high])
        self.assertEqual(result["verdict"], "met")
        self.assertEqual(calls, [20])
        runs = len(counter.read_text().splitlines())
        self.assertEqual(runs, 20)
        verify_flight(work)
        with self.assertRaises(FlightError):
            certify_flight(work)
        # Re-grading the same identity verifies and returns without judging.
        again = grade_flight(work, grading={"id": "g"}, judge=counting(self.drb1_grader(rc, ru, fc, fu), calls))
        self.assertTrue(again["close"])
        generate_flight(work)
        self.assertEqual(calls, [20])
        self.assertEqual(len(counter.read_text().splitlines()), runs)
        print("close:", result["sensitivity"], "judge calls", calls, "binary runs", runs, file=sys.stderr)

    def test_4b_drb2_tie_is_close_and_calls_judge_once(self):
        counter = self.assets / "counter4b.txt"
        fx = self.drb2_fixture(
            candidate_config={"counter": str(counter)},
            current_config={"counter": str(counter)},
        )
        work = self.tmp / "w4b"
        grant = self.grant("drb2", T2, work)
        same = {t: 0.5 for t in T2}
        calls = []
        result = run_flight(
            work,
            "drb2",
            **self.prepare_kwargs(fx, work, self.snapshot("s4b"), grant),
            judge=counting(self.drb2_grader(same, dict(same)), calls),
            grading={"id": "g"},
        )
        self.assertTrue(result["tie"])
        self.assertTrue(result["close"])
        self.assertEqual(calls, [16])
        self.assertEqual(len(counter.read_text().splitlines()), 16)


def load_tests(loader, tests, pattern):
    suite = unittest.TestSuite()
    for name in sorted(n for n in dir(RunnerAudit) if n.startswith("test_") and n[5].isdigit() or n.startswith("test_defect")):
        suite.addTest(RunnerAudit(name))
    return suite


if __name__ == "__main__":
    unittest.main()
```

## Appendix D — `/tmp/runners-reaudit/repro_trials.py`

Re-audit revision: `test_2b_scenario_binding_on_every_path` is new. All
other tests are unchanged. At `e012020`, `test_defect_2` takes its refusal
branch.

```python
"""REVIEW-audit-runners reproducer for trials.py (synthetic fixtures only).

Run from the repository root:
    python3 -I /tmp/runners-reaudit/repro_trials.py -v
``test_defect_*`` asserts the expected behaviour; a failure is a reproduced
defect.
"""
import json
import os
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path.cwd() / "quality/rewrite"))

import test_trials as tt  # noqa: E402
from trials import TrialError, preflight, run, verify  # noqa: E402


def marker_binary(fx, marker):
    fx.binary.write_text(
        "#!/usr/bin/env python3\n"
        "import sys\n"
        "from pathlib import Path\n"
        f"Path({str(marker)!r}).write_text('ran')\n"
        "print('words=' + str(len(Path(sys.argv[1]).read_text().split())))\n",
        encoding="utf-8",
    )
    candidate = json.loads(fx.candidate.read_text())
    candidate["binary_sha256"] = tt.sha256_file(fx.binary)
    tt.write_json(fx.candidate, candidate)


class TrialsAudit(tt.TrialsTests):
    def args(self, fx):
        return (fx.candidate, fx.case, fx.assets, fx.grant)

    def test_1_ungranted_trial_never_starts(self):
        fx = self.fixture("u")
        marker = fx.root / "binary-ran"
        marker_binary(fx, marker)
        refusals = {}
        # absent grant file
        with self.assertRaises(TrialError) as caught:
            run(*self.args(fx), fx.output, ceilings=fx.ceilings)
        refusals["absent grant"] = str(caught.exception)
        for label, override in {
            "other case": {"case": "quic"},
            "other revision": {"revision": "b" * 40},
            "other binary": {"binary_sha256": "0" * 64},
            "other case bytes": {"case_sha256": "0" * 64},
            "other assets": {"assets_sha256": "0" * 64},
            "no wall ceiling": {"ceilings": {k: v for k, v in fx.ceilings.items() if k != "wall_s"}},
            "empty grant id": {"grant": ""},
        }.items():
            fx.build_grant(**override)
            with self.assertRaises(TrialError) as caught:
                run(*self.args(fx), fx.output, ceilings=fx.ceilings)
            refusals[label] = str(caught.exception)
            self.assertFalse(fx.output.exists(), label)
        fx.build_grant(ceilings={**fx.ceilings, "searches": 1})
        with self.assertRaises(TrialError) as caught:
            run(*self.args(fx), fx.output, ceilings=fx.ceilings)
        refusals["ceiling above grant"] = str(caught.exception)
        self.assertFalse(marker.exists())
        self.assertFalse(fx.output.exists())
        print(json.dumps(refusals, indent=1), file=sys.stderr)
        # control: the granted trial runs and verifies
        fx.build_grant()
        summary = run(*self.args(fx), fx.output, ceilings=fx.ceilings)
        self.assertTrue(marker.exists())
        self.assertEqual(summary["status"], "complete")
        verify(fx.output, *self.args(fx), ceilings=fx.ceilings)

    def test_defect_2_scenario_swapped_after_grant_is_refused(self):
        fx = self.fixture("swap")
        fx.build_grant()
        preflight(*self.args(fx), ceilings=fx.ceilings, output_dir=fx.output)
        planted = fx.root / "ungranted-work"
        fx.write_scenario(
            "from pathlib import Path\n"
            "def run(ctx):\n"
            f"    Path({str(planted)!r}).write_text('ungranted')\n"
            "    return {'words': 'n/a'}\n"
        )
        try:
            summary = run(*self.args(fx), fx.output, ceilings=fx.ceilings)
        except TrialError as error:
            print("scenario swap refused:", error, file=sys.stderr)
            return
        verified = verify(fx.output, *self.args(fx), ceilings=fx.ceilings)
        print(
            "scenario swap ran:",
            {"planted": planted.exists(), "status": summary["status"], "verified": verified["status"],
             "scenario_sha256": summary["scenario"]["sha256"][:12]},
            file=sys.stderr,
        )
        self.fail("a scenario changed after the grant ran and verified under the old grant")

    def test_2b_scenario_binding_on_every_path(self):
        # Re-audit at e012020: B3 is closed on preflight, run, verify and CLI.
        import subprocess
        fx = self.fixture("bind")
        planted = fx.root / "imported"
        swapped = (
            "from pathlib import Path\n"
            f"Path({str(planted)!r}).write_text('import side effect')\n"
            "def run(ctx):\n"
            "    return {'ungranted': True}\n"
        )
        refusals = {}
        # missing field
        grant = fx.build_grant()
        grant.pop("scenario_sha256")
        tt.write_json(fx.grant, grant)
        with self.assertRaises(TrialError) as caught:
            preflight(*self.args(fx), ceilings=fx.ceilings)
        refusals["missing scenario_sha256"] = str(caught.exception)
        # malformed field
        fx.build_grant(scenario_sha256="A" * 64)
        with self.assertRaises(TrialError) as caught:
            preflight(*self.args(fx), ceilings=fx.ceilings)
        refusals["uppercase scenario_sha256"] = str(caught.exception)
        # swapped before preflight: refused before the import side effect
        original = fx.scenario.read_text()
        fx.build_grant()
        fx.write_scenario(swapped)
        with self.assertRaises(TrialError) as caught:
            preflight(*self.args(fx), ceilings=fx.ceilings)
        refusals["preflight after swap"] = str(caught.exception)
        self.assertFalse(planted.exists())
        ceiling_args = [a for k, v in fx.ceilings.items() for a in ("--ceiling", f"{k}={v}")]
        common = ["--candidate", str(fx.candidate), "--case", str(fx.case), "--assets", str(fx.assets),
                  "--grant", str(fx.grant), "--output", str(fx.output), *ceiling_args]
        proc = subprocess.run([sys.executable, str(tt.MODULE), "run", *common], capture_output=True, text=True)
        self.assertEqual(proc.returncode, 2)
        refusals["cli run after swap"] = proc.stderr.strip()
        self.assertFalse(fx.output.exists())
        self.assertFalse(planted.exists())
        # swapped after a granted run: verify refuses
        fx.write_scenario(original)
        self.assertEqual(run(*self.args(fx), fx.output, ceilings=fx.ceilings)["status"], "complete")
        verify(fx.output, *self.args(fx), ceilings=fx.ceilings)
        fx.write_scenario(swapped)
        with self.assertRaises(TrialError) as caught:
            verify(fx.output, *self.args(fx), ceilings=fx.ceilings)
        refusals["verify after swap"] = str(caught.exception)
        self.assertFalse(planted.exists())
        summary = json.loads((fx.output / "summary.json").read_text())
        refusals["summary grant keys"] = sorted(summary["grant"])
        refusals["summary scenario"] = sorted(summary["scenario"])
        print(json.dumps(refusals, indent=1), file=sys.stderr)

    def test_3_preflight_executes_scenario_top_level(self):
        fx = self.fixture("pre")
        planted = fx.root / "imported"
        fx.write_scenario(
            "from pathlib import Path\n"
            f"Path({str(planted)!r}).write_text('import side effect')\n"
            "def run(ctx):\n"
            "    return {}\n"
        )
        fx.build_grant()
        preflight(*self.args(fx), ceilings=fx.ceilings)
        print("preflight import side effect:", planted.exists(), file=sys.stderr)
        self.assertTrue(planted.exists())

    def test_4_command_inherits_supervisor_environment(self):
        fx = self.fixture("env")
        fx.write_scenario(
            "import sys\n"
            "def run(ctx):\n"
            "    result = ctx.command([sys.executable, '-c', 'import os; print(os.environ.get(\"AUDIT_FAKE_KEY\", \"absent\"))'])\n"
            "    return {'seen': len(result.stdout)}\n"
        )
        fx.build_grant()
        os.environ["AUDIT_FAKE_KEY"] = "fake-key-value-0001"
        try:
            run(*self.args(fx), fx.output, ceilings=fx.ceilings)
        finally:
            del os.environ["AUDIT_FAKE_KEY"]
        raw = (fx.output / "raw/commands/001.stdout").read_bytes()
        summary = (fx.output / "summary.json").read_text()
        print("child saw:", raw.strip(), "argv[0] in summary:", json.loads(summary)["commands"][0]["argv"][0][-12:], file=sys.stderr)
        self.assertEqual(raw.strip(), b"fake-key-value-0001")


def load_tests(loader, tests, pattern):
    suite = unittest.TestSuite()
    for name in sorted(n for n in dir(TrialsAudit) if n.startswith("test_") and (n[5].isdigit() or n.startswith("test_defect"))):
        suite.addTest(TrialsAudit(name))
    return suite


if __name__ == "__main__":
    unittest.main()
```

## Appendix E — `/tmp/runners-reaudit/plant.py`

Re-audit revision: the four plants `flight-b1-revert`, `flight-b2-revert`,
`flight-b2-query-only` and `trials-b3-revert` are new. All paths point to
`/tmp/runners-reaudit/`.

```python
"""Plant one violation per runner in a disposable copy and run its row test.

Run from the repository root:  python3 -I /tmp/runners-reaudit/plant.py [name ...]
Each copy lives under /tmp/runners-reaudit/neg/<name>; the tracked tree is never
edited.  A plant "fires" when the row test in the copy FAILS.
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path.cwd()
BASE = Path("/tmp/runners-reaudit/neg")

PY_PLANTS = {
    "flight-unbound-rows": (
        "flight.py",
        [
            ('if row.get("run_id") != binding["run_id"]:', "if False:"),
            ('if row.get("report_sha256") != binding["report_sha256"]:', "if False:"),
        ],
        "test_flight.py",
    ),
    "flight-certify-rehearsal": (
        "flight.py",
        [('if result.get("rehearsal") or not result.get("certifiable"):', "if False:")],
        "test_flight.py",
    ),
    "trials-wrong-pin": (
        "trials.py",
        [("if grant_obj.revision != candidate_obj.revision:", "if False:")],
        "test_trials.py",
    ),
    # Re-audit at e012020: undo each director repair in a copy.
    "flight-b1-revert": (
        "flight.py",
        [('regrade_grant is not None and regrade_grant["kind"] != "authorized"', "False")],
        "test_flight.py",
    ),
    "flight-b2-revert": (
        "flight.py",
        [('if plan["tasks"] != tasks or (plan["suite"] == "drb1" and plan["input_sha256"] != query):', "if False:")],
        "test_flight.py",
    ),
    "flight-b2-query-only": (
        "flight.py",
        [('(plan["suite"] == "drb1" and plan["input_sha256"] != query)', "False")],
        "test_flight.py",
    ),
    "trials-b3-revert": (
        "trials.py",
        [("if grant_obj.scenario_sha256 != case_obj.scenario_sha256:", "if False:")],
        "test_trials.py",
    ),
    "releasecheck-digest": (
        "releasecheck.py",
        [("if digest != expected:", "if False:")],
        "test_releasecheck.py",
    ),
}

RUST_PLANT = (
    "crates/ceek/src/api.rs",
    [("if digest != record_hash {", "if false {")],
)


def plant(path: Path, edits):
    text = path.read_text(encoding="utf-8")
    for old, new in edits:
        count = text.count(old)
        if count == 0:
            raise SystemExit(f"plant target missing in {path}: {old}")
        text = text.replace(old, new)
        print(f"  planted {count}x: {old!r} -> {new!r}")
    path.write_text(text, encoding="utf-8")


def python_plant(name):
    module, edits, test = PY_PLANTS[name]
    root = BASE / name
    if root.exists():
        shutil.rmtree(root)
    (root / "quality").mkdir(parents=True)
    shutil.copytree(REPO / "quality/rewrite", root / "quality/rewrite",
                    ignore=shutil.ignore_patterns("__pycache__"))
    # releasecheck tests read rewrite/fixtures and the built binary beside ROOT.
    os.symlink(REPO / "rewrite", root / "rewrite")
    print(f"{name}: copy {root}")
    plant(root / "quality/rewrite" / module, edits)
    proc = subprocess.run(
        [sys.executable, "-m", "unittest", "discover", "-s", "quality/rewrite", "-p", test],
        cwd=root, capture_output=True, text=True,
    )
    tail = [line for line in proc.stderr.splitlines() if line.startswith(("FAIL:", "ERROR:", "Ran ", "FAILED", "OK"))]
    print("  exit", proc.returncode, *tail, sep="\n  ")
    return proc.returncode != 0


def rust_plant():
    root = BASE / "rewrite-open-document"
    if root.exists():
        shutil.rmtree(root)
    shutil.copytree(REPO / "rewrite", root, ignore=shutil.ignore_patterns("target"))
    print(f"rust: copy {root}")
    plant(root / RUST_PLANT[0], RUST_PLANT[1])
    env = {k: v for k, v in os.environ.items() if k != "CARGO_TARGET_DIR"}
    proc = subprocess.run(
        ["cargo", "test", "--locked", "--offline", "--test", "app"],
        cwd=root, capture_output=True, text=True, env=env,
    )
    out = proc.stdout + proc.stderr
    tail = [line for line in out.splitlines() if line.startswith(("test ", "test result", "error"))]
    print("  exit", proc.returncode, *tail[:12], sep="\n  ")
    return proc.returncode != 0


if __name__ == "__main__":
    names = sys.argv[1:] or [*PY_PLANTS, "rust"]
    fired = {}
    for name in names:
        fired[name] = rust_plant() if name == "rust" else python_plant(name)
    print("fired:", fired)
    sys.exit(0 if all(fired.values()) else 1)
```
