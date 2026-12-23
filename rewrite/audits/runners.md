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

**Verdict: failed — three blocking defects, routed to the director.**

- **B1.** A regrade under a `kind = "rehearsal"` grant of an authorized
  flight is certifiable. A Qwen4 rehearsal judge became the certified
  result.
- **B2.** `certify_flight` certifies a flight whose manifest is a
  caller-supplied mapping rather than the registered acceptance pin. A
  one-task DRB-I flight was certified.
- **B3.** A `trials.py` grant does not bind the scenario bytes. A scenario
  changed after the grant ran ungranted work and then verified as
  `complete`.

Each blocker has a failing caller (Appendix A) and a smallest correction,
13 net lines in total. In a disposable copy, those corrections make all
three callers pass and leave `test_flight.py` (14) and `test_trials.py` (10)
passing (Appendix B). Everything else the row asks for held: every score
swap and unbound row was refused, ungranted work never started a binary,
and a close result made no further model or judge call.

Paths start at the repository root.

## Revision and inputs

All commands were run from the repository root at
`5681205544aa2d2fe648ccf0b05871fba28105b4` (tree
`97fc7103330573b1b7d0dd96955bae8edb3b0953`), the `releasecheck` landing,
with a clean working tree. The audited files have these SHA-256 digests at
that revision:

| File | SHA-256 |
| --- | --- |
| `quality/rewrite/flight.py` | `3de22cc8a1ea7249a3c3717e1854f276e63560feaa96f9f4a1e60db88c64b1e9` |
| `quality/rewrite/trials.py` | `fee0627616794245d9ad5f1bcfde3c8013d837a2bbf8a2dee71bb98c9631106e` |
| `quality/rewrite/TRIALS.md` | `049ce68af41ea67359124edecf681cfc53da62958c351ec8ddc2249d4402fe78` |
| `quality/rewrite/releasecheck.py` | `5a43d0988c7756eb6f328903e94cd1947a535dc86820f7a710e5704c1183f3c9` |
| `quality/rewrite/RELEASE.md` | `e62547652d454b67316d4009f89215f06ac3ec37fbf971a3269c5eef4fcdcae2` |
| `rewrite/crates/ceek/tests/app.rs` | `67b834116c8c5ffd253721ec56d23b4e38682624cb7ffde880f9b16267315e82` |
| `quality/rewrite/drb_inputs.py` | `6f39269e61688db6abd7773d615c5107f1f5581785da395c582ae4585ebf9403` |
| `quality/rewrite/drb_pairs.py` | `aae0468906a9ea855e6d998ae7d1eeebfb4856f2930da7daa78125939d299c0f` |
| `quality/rewrite/drbone.py` | `dbcc6d787b08a8dab3cb40013da8ed58bef56b3a6997466beeeec30676c31329` |
| `quality/rewrite/drbtwo.py` | `ab8f2005dcd66ab2d9a83f90af20bb6f71ffbb0b7c32bc0046db394457b51160` |
| `rewrite/target/debug/ceek` (built by the `app` test run) | `885bc1e08c9add597c5cec985b01508231f198bc52df3800e398f985097aeaae` |

The reproducers in the appendices were saved under `/tmp/runners-audit/`
and run from the repository root with `python3 -I`. They import the row
tests' own fixtures (`quality/rewrite/test_flight.py`,
`quality/rewrite/test_trials.py`), so they use only fake binaries, synthetic
prompts and fake judges.

## Commands run and what they showed

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 203 Rust tests passed, 0 failed, 2 ignored (named live-model tests). Four `ceek-research` compile-fail doc-tests passed. It runs no Python suite. |
| `cd rewrite && cargo test --locked --test app` | `4 passed; 0 failed`: `cli_mcp_chat_http_round_trips_and_operation_matrix`, `live_pages_describe_stale_view_exact_receipt_and_loss_of_service`, `read_only_install_is_forbidden_and_exact_document_selector_refuses_fallbacks`, `mcp_late_cancellation_is_inert_and_does_not_block_a_reused_id`. |
| `cd rewrite && cargo test --locked --test http --test sessions` | `7 passed` and `9 passed`. These include `loopback_only_serves_capabilities_and_stops_on_cancel`, `bad_path_wrong_origin_and_asset_allowlist`, `read_only_install_is_refused_before_io` and `read_only_role_denies_mutations_with_structured_refusals`. |
| `python3 -m unittest discover -s quality/rewrite -p test_flight.py` | `Ran 14 tests … OK`. |
| `python3 -m unittest discover -s quality/rewrite -p test_trials.py` | `Ran 10 tests … OK`. |
| `python3 -m unittest discover -s quality/rewrite -p test_releasecheck.py` | `Ran 7 tests … OK`. |
| `python3 -m unittest discover -s quality/rewrite` | `Ran 131 tests … OK`. |
| `python3 quality/rewrite/releasecheck.py --binary rewrite/target/debug/ceek --revision 5681205544aa2d2fe648ccf0b05871fba28105b4 --expected-sha256 885bc1e0…aaae --output /tmp/runners-audit/release-receipt.json` | exit 0, `status = "passed"`, platform `Linux x86_64 7.3.8-300.fc45`. Refusals recorded: damaged package (`verify-package` and `install`: `document digest mismatch`), modified report (`round 1 does not match replay`) and forged report (`run state does not match replay`). |
| `python3 -I /tmp/runners-audit/repro_flight.py -v` (Appendix C) | 9 tests. 7 pass. The two `test_defect_*` tests fail and reproduce B1 and B2. |
| `python3 -I /tmp/runners-audit/repro_trials.py -v` (Appendix D) | 4 tests. 3 pass. `test_defect_2_scenario_swapped_after_grant_is_refused` fails and reproduces B3. |
| `python3 -I /tmp/runners-audit/blockers.py -v` (Appendix A) | `FAILED (failures=3)`: B1 `True is not false`, B2 `FlightError not raised`, B3 `TrialError not raised`. |
| `python3 -I /tmp/runners-audit/plant.py` (Appendix E) | All five planted violations made their row test fail. See [Negative controls](#negative-controls). |
| `python3 -I /tmp/runners-audit/fix.py` (Appendix B) | In a disposable copy, the corrections add 13 net lines. Results: `test_flight.py OK (14)`, `test_trials.py OK (10)`, `blockers.py OK (3)`. |

## Integrated clients on a disposable root

I tried to drive the release binary by hand through the README's offline
session: CLI, MCP stdio, recorded chat, `serve` on loopback with `curl`, a
non-loopback bind, a read-only install and a changed root. This session's
permissions refused every direct run of `rewrite/target/debug/ceek`, even
`ceek --help`. I did not route around that refusal. **No hand-driven CLI
session ran.** The evidence for the integrated clients comes from child
processes that the tests and the release driver start on temporary roots:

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
- **`tests/http.rs` and `tests/sessions.rs`** (7 and 9 passed). A
  non-loopback bind, a wrong `Host` or `Origin` and an unauthorized path
  (`path_denied`) are refused. Read-only roles are denied mutations, with
  structured errors.
- **`releasecheck.py`** on the same binary (passed). The Falkirk and
  Wessex fixtures are built, packed, verified and installed into two
  independent empty roots under a fresh temporary directory, with
  research, `verify-run` and `render-verified`. The damaged package and
  both report tampers are refused.

The Rust negative control below removes the `record_hash` check. Three of
the four app tests then fail, so these tests do watch the exact-read
refusal.

## Flight: score-file swaps and unbound results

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

The control was a correct grant. It then ran, wrote the marker and
verified as `complete`. **The scenario file is the exception.** Its bytes
are not bound, so ungranted scenario code runs under an otherwise valid
grant (B3).

## Qwen4 rehearsal cannot become a pinned result — except by regrade

- `test_3a`: a rehearsal flight graded under a Qwen4-labelled judge, then
  regraded under a `kind = "authorized"`, `regrade = true` grant with
  `judge-historical`. The result kept `rehearsal = true` and
  `certifiable = false`, and `certify_flight` refused. **Held.**
- `test_3b`, the control: an authorized flight (probe `fake-qwen4` ready)
  graded with `judge-historical` was certified. The certified result still
  rests on synthetic inputs. That is B2.
- `test_defect_3c` (**B1**): the same authorized flight, regraded under a
  grant with `kind = "rehearsal"`, `regrade = true` and
  `judge_settings = "qwen4-35b-a3b-rehearsal"`, returned
  `{'rehearsal': False, 'certifiable': True, 'verdict': 'failed'}`.
  `certify_flight` then returned the Qwen4 grading
  (`grading.judge = "qwen4-35b-a3b-rehearsal"`) as the certified result.
- `test_defect_3d` (**B2**): an authorized flight given
  `manifest = {"case": {"drb1": {"tasks": [56], "query_sha256": <synthetic>}}}`
  and a matching synthetic `score_race.py` (`SUBSET_IDS = [56]`) was
  certified with `pinned_ids = [56]` and `verdict = "met"`. Without the
  matching scorer, prepare refuses (`instrument race_scorer SUBSET_IDS does
  not match the drb1 pin`). That check only compares caller-supplied files
  with each other.

`quality/rewrite/qwen4_smoke.py` writes no file. It only prints, and no
module imports it. Flight never imports or calls it. I did not run it,
because it is supervisor-only and contacts a live server.

## A close result never triggers another model call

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
- In code, `_sensitivity_drb1` and `_sensitivity_drb2`
  (`flight.py:1610–1698`) recompute from the scored report only. Flight
  has no code path that starts a model or a 27B run.

## Negative controls

Each plant was made in a disposable copy under `/tmp/runners-audit/neg/`.
The tracked tree was never edited.

| Plant | Copy | Row test result in the copy |
| --- | --- | --- |
| `flight.py`: both `run_id` and `report_sha256` row checks → `if False:` (2× each) | `neg/flight-unbound-rows` | exit 1. `test_swapped_score_files_and_tampered_score_file_refused` FAIL, 1 of 14. |
| `flight.py`: certify rehearsal check → `if False:` | `neg/flight-certify-rehearsal` | exit 1. `test_full_drb1…` and `test_full_drb2…` FAIL, 2 of 14. |
| `trials.py`: grant revision check → `if False:` | `neg/trials-wrong-pin` | exit 1. `test_cli_preflight_run_and_verify` and `test_wrong_pin_and_digest_mismatch_refused` FAIL, 2 of 10. |
| `releasecheck.py`: executable digest check → `if False:` | `neg/releasecheck-digest` | exit 1. `test_wrong_executable_digest_refused` FAIL, 1 of 7. |
| `rewrite/crates/ceek/src/api.rs`: `if digest != record_hash {` → `if false {` | `neg/rewrite-open-document` (full copy of `rewrite/` without `target`, `cargo test --locked --offline --test app`) | exit 101. 3 of 4 FAILED: `read_only_install_is_forbidden_and_exact_document_selector_refuses_fallbacks`, `cli_mcp_chat_http_round_trips_and_operation_matrix`, `live_pages_describe_stale_view_exact_receipt_and_loss_of_service`. |

Only one flight test watches the score-row bindings. The audit's own
`test_1` mutations above are the wider control for that refusal.

## Defects

### Blocking (route for repair before this audit closes)

**B1. A rehearsal regrade of an authorized flight is certifiable.** Owner:
`flight`.
- **Cause.** `grade_flight` loads the regrade grant (`flight.py:1889`) but
  ignores its `kind`. The result's `rehearsal` and `certifiable` come from
  the plan alone (`:1971`, `:2029`, `:2067–2068`).
- **Effect.** Once a flight was authorized, any later regrade under a
  rehearsal grant — the Qwen4-first development path in PATH.md — becomes
  the active result, and `certify_flight` returns it. PATH.md says to keep
  the Qwen4 rehearsal clearly labelled. The row requires that a Qwen4
  rehearsal cannot become a pinned result.
- **Failing caller.** Appendix A, `B1`.
- **Smallest correction** (Appendix B): set `rehearsal = plan["rehearsal"]
  or (regrade_grant is not None and regrade_grant["kind"] !=
  "authorized")`, and use it for `rehearsal` and `certifiable` in the
  grading entry and both result shapes.
- **Open question for the director.** The correction does not stop the
  rehearsal grading from replacing the authorized one as `active`. Should
  a rehearsal regrade of an authorized flight instead be refused, or kept
  inactive?

**B2. Certification does not recheck the registered pin.** Owner: `flight`.
- **Cause.** `prepare_flight` accepts any `manifest` mapping (`:683`) and
  freezes it into the plan. `certify_flight` (`:2131`) checks only
  rehearsal and completeness.
- **Effect.** A one-task DRB-I flight with a synthetic query digest was
  certified (`test_defect_3d`). [integrity.md](integrity.md) step 1 says
  "Use the production pin, never a synthetic manifest". The drb1 case
  rejects "a single-task score as a complete flight".
- **Failing caller.** Appendix A, `B2`.
- **Smallest correction** (Appendix B): in `certify_flight`, reload the
  plan and refuse unless `plan["tasks"]` equals the tasks from
  `_pinned(_load_manifest(ACCEPTANCE), suite)` and, for DRB-I,
  `plan["input_sha256"]` equals the registered `query_sha256`. Synthetic
  flights stay usable for rehearsal and verification. No existing test
  certifies successfully, so none changes.

**B3. A trial grant does not bind the scenario.** Owner: `trials`.
- **Cause.** The grant binds `case_sha256` over the case file bytes, but
  the case file names the scenario only by path. `_load_case` hashes the
  scenario (`trials.py:252`), but neither `_validate` (`:335`) nor
  `verify` compares that digest with anything granted. The digest is only
  copied into the summary.
- **Effect.** Replacing `scenario.py` after the grant ran new code. The
  run returned `status = "complete"`, `verify` accepted it, and the
  planted file was written. This is ungranted real work under a valid
  grant.
- **Failing caller.** Appendix A, `B3`.
- **Smallest correction** (Appendix B): add a required grant field
  `scenario_sha256`, compare it in `_validate`, add it to the `Grant`
  dataclass and add one line to the `test_trials.py` fixture's
  `build_grant`.
- **Follow-ups.** `TRIALS.md` must document the new field in the same
  commit. Recording it in `summary.json`'s `grant` block is advisable.
  This is a format change. Scenario owners (`quic`, `llama`, `congress`,
  `cityhall`) must write it into their grants.

### Non-blocking

4. **The judge's identity is only a caller label.** Owner: `flight`;
   supervisor duty. The `probe` checks only the generation model. Any
   `judge_settings` string is accepted for an authorized flight and
   carried into the certified result. Flight cannot detect a Qwen4 judge
   labelled as the historical judge, which PATH.md forbids. Until a judge
   probe exists, the reviewer must establish `valid_judge` from the served
   model ID outside flight.
5. **Instrument digests are supplied by the caller.**
   [integrity.md](integrity.md) step 5 takes the scorer and bars digests
   from the registered `drb/SHA256SUMS`. Flight hashes the files it is
   given but cannot compare them with that list, because the history is
   absent from a worker clone. The supervisor must supply those digests
   and the reviewer must check them in `plan.json`. B2's correction covers
   only the tasks and the query.
6. **`preflight` runs scenario code.** Owner: `trials`. `preflight`
   imports the scenario (`trials.py:618`, `exec_module` at `:376`), so its
   top-level code runs during "validates … without writing anything"
   (`test_3_preflight_executes_scenario_top_level` wrote a planted file).
   After B3 that code is at least granted. `TRIALS.md` should say so, or
   preflight should only hash the scenario.
7. **`ctx.command` inherits the supervisor's environment** when `env` is
   omitted (`trials.py:578`). A fake key set in the parent reached the
   child and its private raw stdout (`test_4`). It is not in the summary.
   Flight gives arms a clean environment. `trials` should do the same by
   default, or `TRIALS.md` should warn scenario owners, before any real
   trial whose supervisor holds keys.
8. **Summaries can carry machine paths.** Command normalization replaces
   only the candidate, asset, output and raw paths. An interpreter path
   such as `sys.executable` stays verbatim in `summary.json`.
9. **Flight echoes exception text.** Its refusals keep `str(error)` from a
   failing probe or judge (`flight.py:448`, `:2012`). Nothing is
   persisted, but PATH.md item 4 asks for "a safe refusal description".
   `trials` keeps only the exception type.

## Boundaries

- **Grants are local files, not authentication.** Anyone who can write a
  grant file can grant. The drivers bind a grant to exact bytes and refuse
  any mismatch. They cannot tell an operator's grant from a forged one.
  Authority stays with the supervisor process, as PATH.md says.
- **The supervisor store is trusted.** `plan.json` and `plan.sha256` sit
  side by side under `supervisor/`. Someone who rewrites both rewrites the
  plan. Receipts in `quality/rewrite/proofs/` are written by the reviewer,
  independently of `certify_flight`.
- **Only `wall_s` is enforced by `trials`.** The other ceilings are debited
  only through `ctx.charge`, so a scenario that never charges is bounded by
  `wall_s` alone. `ctx.command` also runs any argv, not only the candidate.

## Frozen interfaces

Scenario owners and the trial supervisor build on these formats as they
stand at `5681205` (digests above), with B3's `scenario_sha256` added once
it is repaired. Any other change to them needs a new audit.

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
  assets_sha256, ceilings, private_sentinels?}`, plus `scenario_sha256`
  after B3.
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
  - The SHA-256 of `summary.json` is the digest a receipt records.
- **CLI** `trials.py {preflight|run|verify} --candidate --case --assets
  --grant --ceiling key=value… --output`. It prints one JSON object on
  success. On refusal it prints `trials: <reason>` to stderr and exits 2.

### `flight.py` — the DRB trial manifest

- **Pin.** `acceptance.toml` `[case.drb1] tasks` and `query_sha256`, and
  `[case.drb2] tasks`. The DRB-II input digest is supplied separately.
  After B2, certification requires the registered pin.
- **Grant** `{id, suite, tasks (= pinned), destination (= work root),
  kind: "rehearsal" | "authorized", authorization (required when
  authorized), regrade: bool}`. An authorized grant requires
  `probe(settings) -> {"ready": true, "model_id": <frozen model>}`. After
  B1, a rehearsal regrade grant yields a rehearsal result.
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

- No hand-driven CLI, MCP, chat or HTTP session ran, because this
  session's permissions refused the binary. The client evidence is the
  child-process tests and `releasecheck.py` listed above.
- `node --test rewrite/ui/test.mjs` was refused by this session's
  permissions. The app test runs the live pages under node instead.
- `qwen4_smoke.py`, any live model, any judge, the registered DRB inputs
  and the history checkout were not used. Nothing here judges the DRB
  cases.
- The corrections in Appendix B were tested only in a disposable copy.
  They belong to the `flight` and `trials` owners, and this row may not
  change those files.

## Line delta

Source: 0 lines. Tests: 0 lines. This file is new. The commit body records
its line count. The appendices are the scripts that were run, verbatim.

## Appendix A — failing callers (`/tmp/runners-audit/blockers.py`)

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

## Appendix C — `/tmp/runners-audit/repro_flight.py`

```python
"""REVIEW-audit-runners reproducer for flight.py (synthetic fixtures only).

Run from the repository root:
    python3 -I /tmp/runners-audit/repro_flight.py -v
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

    def test_3b_control_authorized_flight_certifies(self):
        work = self.tmp / "w3b"
        _fx, result = self.authorized_flight(work)
        self.assertTrue(result["certifiable"])
        self.assertEqual(certify_flight(work)["grading_id"], "g-authorized")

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

## Appendix D — `/tmp/runners-audit/repro_trials.py`

```python
"""REVIEW-audit-runners reproducer for trials.py (synthetic fixtures only).

Run from the repository root:
    python3 -I /tmp/runners-audit/repro_trials.py -v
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

## Appendix E — `/tmp/runners-audit/plant.py`

```python
"""Plant one violation per runner in a disposable copy and run its row test.

Run from the repository root:  python3 -I /tmp/runners-audit/plant.py [name ...]
Each copy lives under /tmp/runners-audit/neg/<name>; the tracked tree is never
edited.  A plant "fires" when the row test in the copy FAILS.
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path.cwd()
BASE = Path("/tmp/runners-audit/neg")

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
