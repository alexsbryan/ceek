# Audit of the SEP scale and mail binding repairs

Row `REVIEW-audit-workflows-repair`. This audit checks the two repair rows
ordered by [the workflows audit](workflows.md): `mail-bind` (`6ca7b6a`, B1,
defects 6, 7 and the mail part of 12) and `sep-scale` (`3c99a8c`, B2,
defects 3 and 4 and the sep part of 12). It reruns that audit's Appendix B
sep and mail sections and Appendix C. It runs a new integrated reproducer
and plants 26 faults in disposable copies. **This audit gives no case
credit.** No model, judge, network, private corpus or registered input was
used. Only this file was changed.

**Verdict: failed at `38c4ca7` on one routed blocker, R1.** B1 is closed: in
every run, a stale, unbound, swapped or unfinished score was never counted
right. B2 is closed as far as labels and credit go. No SEP count is credited
to the candidate unless a candidate command returned it, and a killed
command is named with its limit and never passes. But the registered scale
still does not finish through the candidate. On the debug binary, `claims`
was killed at 300 s, and the trial entry point fixes the per-command limit at
60 s, which is less than the 128 s `build`. So **the granted SEP data trial
would still fail by timeout** (R1). Defects 3, 4, 6 and 7 are closed.
Defects 8–11 still stand with their owners. Four new non-blocking defects
(14–17) are listed below. **The SEP trial should not run until R1 is
repaired or ruled on. The mail trial is not blocked by this audit.**

## Revision and inputs

The audit ran from the repository root at
`38c4ca76b916a94875e3441a89f6a4c8ea771e80` (tree
`b0411a97c965966461994981bf6b8eed1a5ae49d`) with a clean working tree.
`git diff --stat 8149441..HEAD` touches only `sep.py`, `mail.py`, their two
tests and `workflows.md`. The Rust source is unchanged since the re-audit.

| File | SHA-256 at `38c4ca7` |
| --- | --- |
| `quality/rewrite/sep.py` | `e28f3ac64b1233c2afd6b43deed99ec63cc6b217fbf64e6649dfbdee2b698b42` |
| `quality/rewrite/mail.py` | `0f3329c81a447fc681ef25363da94ed65716d462489ce91d722d39fe707150c6` |
| `quality/rewrite/test_sep.py` | `70130a3df96c1843628f453517a3a2db515a30e45bcb05df4c8a19a5a9079b38` |
| `quality/rewrite/test_mail.py` | `ae514ebc873301ebb518d778aca1cac6e8cf3a3b02ced4b8e98642796898d779` |
| `quality/rewrite/trials.py`, `clients.py`, `research.py` | unchanged; same hashes as in [workflows.md](workflows.md) |
| `rewrite/target/debug/ceek` (built by `cargo xtask rewrite`) | `e774249d57caee14118f3fabec0f7b7739189a25f7e98d5db29097ee7a21a2db`, the same as both earlier runs |

Scripts were saved under `/tmp/wfr/scripts/` and run from the repository
root with `python3 -I`. `repro.py`, `scale.py`, `plant.py` and
`plant_labels.py` are byte-identical copies of the workflows audit's
scripts. `labels.py` differs in one step, described in Appendix D. Every
input comes from the row tests' fixture writers (`_small_frozen`,
`_large_frozen`, `_fresh_fixture`, `_modified_tour`,
`test_mail.write_fixture`) or from the checked-in
`tutorial/sep/tour/chinese-room.tsv`.

## Commands run and what they showed

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 215 Rust tests passed, 0 failed, 2 ignored. |
| `python3 -m unittest discover -s quality/rewrite -p test_sep.py` | `Ran 13 tests in 4.051s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_mail.py` | `Ran 9 tests in 44.385s … OK` |
| `python3 -I /tmp/wfr/scripts/repro.py /tmp/wfr/repro mail sep` (workflows Appendix B) | exit 0. See "Appendix B rerun". |
| `python3 quality/rewrite/sep.py scale --binary rewrite/target/debug/ceek --frozen /tmp/wfr/repro/sep/large/large-frozen.json --work /tmp/wfr/scale-work --command-timeout 300` (workflows Appendix C, through the new opt-in command) | exit 2, stderr `sep: blocker: candidate command claims ran 300.16923s: candidate command claims was killed at limit 300s`. See "Scale". |
| `python3 -I /tmp/wfr/scripts/repair.py /tmp/wfr/repair2` (Appendix E, the integrated reproducer) | exit 1. 10 of 12 checks passed. The two failures are defect 14 and R1. |
| `python3 -I /tmp/wfr/scripts/labels.py /tmp/wfr/labels-clean` | exit 0, all 12 label checks passed. |
| `python3 -I /tmp/wfr/scripts/plant_repair.py /tmp/wfr/plants2` (Appendix F) | control passed both row tests, all labels and all but the same two repair checks. 20 of 26 plants failed their row test. The six that passed are listed in bold under "Plants": four are defects 15 and 16, and two are harmless. |
| `python3 -I /tmp/wfr/scripts/plant.py /tmp/wfr/plantsA clients-cli-substituted clients-install-cli-substituted` | both `Ran 8 tests … OK`, so defect 8 stands. |
| `python3 -I /tmp/wfr/scripts/repro.py /tmp/wfr/repro-research research` | `identical_drill_results: true`, so defect 10 stands. |
| `python3 -I /tmp/wfr/scripts/mail_timeout.py /tmp/wfr/mail-timeout` | With `--command-timeout 1` and an `open-document` that sleeps 3 s: exit 0, `never_finished` 36, `right` 0, faults 36, reason `candidate command timed out` (defect 16). |

The first `repair.py` run (`/tmp/wfr/repair`) and the first plant run
(`/tmp/wfr/plants`, stopped after three plants) had bugs in the checkers
themselves. `-I` dropped the module directory for CLI subprocesses, the
trial summary key is `results`, `trials.py` refuses an output directory
inside a copy, and `labels.py` assumed four-column fixture scores. The
scripts were fixed and both were rerun into new directories. Only the rerun
results are reported.

## Appendix B rerun (sep and mail)

| Check | At `8149441` | At `38c4ca7` |
| --- | --- | --- |
| mail `changed_ruling_same_scores` | right 36 / 36 both times | original right 36; changed rulings **right 30, unjudged 6**. The six differing answers are `people` and `they-promised` for each owner. |
| mail `candidate_speaker_swap_same_scores` | `MailError` aborted the whole run | Run completes: right 25, unjudged 9, never finished 2, faults 2. Owner-a's `they-promised` changed from two promises to none and is not counted right. |
| sep `scale_through_candidate` | `candidate command timed out` after 61.0 s | `SepError: candidate command build was killed at limit 60s` after 61.0 s. The command and limit are named. |
| sep `scale_default_summary` | `never_ran`, evaluator, `candidate_counts: null`, `ok: true` | unchanged |
| sep `reading_holder_swapped` | `ok: false`, `wrong_holder: 1`, 11 of 12 resolved | unchanged |
| sep `ambiguous_token` (`The`) | `ok: true`, resolved silently | **`ok: false`, `ambiguous_token: 1`**, not resolved |
| sep `truncated_token` (`W`) | `ok: true`, resolved to the same claim | unchanged. Only one claim by the holder starts with `W`. Prefix matching is by design ("opening words"), and defect 3 covered only tokens that match more than one claim. |

## Scale (Appendix C rerun)

Run on the same 178,002-claim synthetic reading. Pin revision
`64e978ea8f439b4332cfb06977f528115e8e3804698c367a4634e405d4df63f4` matches
the `sep.py` docstring. Each command had a 300 s limit.

| Candidate command | `sep.py` docstring (lane binary `84a4b32f…`) | This audit (binary `e774249d…`) |
| --- | --- | --- |
| `build` | 161.095408 s | 128.180802 s |
| `ask --query` view | 64.657958 s, 178002 | 58.562675 s, 178002 |
| `ask --query` rejection | 65.301155 s, 3064 | 59.262989 s, 3064 |
| `groups --by entry` | 64.713676 s, 1769 | 57.461787 s, 1769 |
| `groups --by region` | 64.914170 s, 21 | 59.585793 s, 21 |
| `claims --at pin.json` | killed at 300.012836 s | killed at 300.16923 s |

So the candidate itself returned all four registered counts, but only under
a limit far above the 60 s default. The four counting steps each finish
just under 60 s, and `build` does not. `claims`, which every tour needs,
has not finished in any run. The unlimited `claims` in the first run was
still going after 7.5 minutes. The two binaries were built from the same
Rust source in different lanes and have different hashes (defect 17).

## Repairs, one by one

| Item | Status | Evidence |
| --- | --- | --- |
| **B1** stale or unbound score | **closed** | Appendix E `mail.*`: four-column scores through the CLI give right 0, unjudged 36, reason `score not bound to this answer`. With bound scores and changed rulings, right is 30 and the six mismatched answers are unjudged with `score judged a different answer`. Digests swapped between owner-a questions 1 and 2 give right 34, and both are unjudged. A bound `right` score on a question that never finished stays `never_finished`, with no digest and no binding. Through `trials.run`, the redacted summary reports right 0, `score_binding` unbound 36, `computed_by: "evaluator"` on the rulings and all 36 questions, and no key sentinel. The code path is `mail.py:1815-1836`: only `binding == "bound"` keeps the score's verdict. |
| **B2** SEP credit | **closed** | `replay_frozen` without a tour keeps `never_ran`, `candidate_counts: null` and `pin: null`, both detailed and redacted. With the tour, `candidate_counts` comes only from the `ask`/`groups` replies (`sep.py:1099-1104`). A candidate whose `ask` totals are one higher is refused with `frozen reading counts do not match candidate`. |
| **B2** scale through the candidate | **open → R1** | See "Scale" and R1. |
| **B2** explicit limit, killed command named | **closed on the CLI** | `sep.py run … --command-timeout 0.5` with a sleeping candidate: exit 2, `sep: candidate command build was killed at limit 0.5s`, no traceback, no `ok: true`. Under `trials.run` with `wall_s` 1.5: `candidate command build was killed at limit 1.5s` after 1.51 s. |
| 3 ambiguous token | **closed** | Appendix B rerun and plant `sep-ambiguous-silent`. |
| 4 checks never watched failing | **closed** | Plant `sep-counts-from-reading` now fails `test_wrapped_candidate_disagreeing_on_counts_fails`. Plant `sep-holder-ignored` fails three tests, including the Dennett wrapper. Plant `sep-holder-echo` still passes. That is harmless, because the subject filter (`sep.py:744-748`) makes `claim_holder` equal to the tour holder, and the wrapper test pins the candidate's own subject through that filter. |
| 6 speaker rejections | **closed** | Plant `mail-co-named-conflated` fails `test_co_named_speakers_and_changed_ruling` and `test_forwarded_duplicate_and_quoted_speakers`. Plant `mail-speaker-rulings-ignored` fails two tests, including the co-named test. |
| 7 one-message fault | **closed** | Plants `mail-ruling-fault-aborts-run` and `mail-question-fault-aborts-run` fail their tests. Appendix E: a fault on one message marks only owner-a's `decision` and `people` never finished and keeps owner-b at 12 right. |
| 12, sep part | **closed on the CLI; trial part is R1** | `--command-timeout` on `replay`, `fresh`, `run` and `scale`, pinned by `sep-timeout-fixed` and `sep-kill-unnamed`. |
| 12, mail part | **implemented, never watched failing** (defect 16) | `mail_timeout.py` shows the limit works. Plants `mail-timeout-fixed` and `mail-cli-timeout-dropped` both leave `test_mail.py` passing. |
| 13 labels unpinned | **mostly closed** | 9 of the 11 Appendix D label plants now fail a row test (1 of 11 at `8149441`). `mail-observation-computed-by` and `mail-rulings-computed-by` still pass (defect 15). |

## Plants

Each plant ran in a disposable `git archive` copy (Appendix F). "Checkers"
lists the label checks (L) and the repair checks (R) that failed beyond the
control's two standing failures (`sep.scale_count_disagreement_not_ok` and
`trial.sep_trial_limit_above_60_reachable`).

| Plant | Replacement | Row test | Checkers |
| --- | --- | --- | --- |
| control | none | sep OK, mail OK | none |
| `mail-question-computed-by` | tally `"computed_by": "evaluator"` → `"candidate"` | FAILED `test_unbound_and_malformed_scores` | L question; R trial |
| `mail-observation-computed-by` | observation `computed_by` → `"candidate"` | **OK** | L observation |
| `mail-rulings-computed-by` | rulings block `computed_by` → `"candidate"` | **OK** | L rulings; R trial |
| `mail-answer-digest-constant` | `_answer_sha256(answer)` → `_answer_sha256(None)` | FAILED `test_co_named_speakers_and_changed_ruling` | L digest, mismatched; R stale, swapped |
| `mail-mismatch-counted` | mismatch branch → `elif False:` | FAILED `test_co_named_speakers_and_changed_ruling` | L mismatched; R stale, swapped |
| `mail-redacted-binding-dropped` | redacted `score_binding` removed | FAILED (error) `test_unbound_and_malformed_scores` | L unbound; R trial |
| `mail-malformed-digest-accepted` | digest pattern check → `if False:` | FAILED `test_unbound_and_malformed_scores` | L malformed |
| `mail-unbound-counted` | unbound branch keeps the score's verdict (pre-repair) | FAILED `test_unbound_and_malformed_scores` | R unbound CLI, trial |
| `mail-co-named-conflated` | ambiguous alias → first subject | FAILED (2) | none |
| `mail-speaker-rulings-ignored` | `from_speaker = []` | FAILED (2) | none |
| `mail-ruling-fault-aborts-run` | ruling conflict raises `MailError` | FAILED (error) speaker swap | none |
| `mail-question-fault-aborts-run` | per-question `except _CandidateFault` → `ZeroDivisionError` | FAILED (3 errors) | R unfinished |
| `mail-ruling-validation-dropped` | `_validate_speaker_rulings(…)` call removed | FAILED `test_conflicting_ruling_is_refused` | none |
| `mail-timeout-fixed` | `timeout=self.command_timeout` → `timeout=60` | **OK** | none |
| `mail-cli-timeout-dropped` | CLI `command_timeout=args.command_timeout` removed | **OK** | none |
| `sep-never-ran-as-ran` | no-candidate `"never_ran"` → `"ran"` | FAILED `test_no_candidate_replay_is_labelled_never_ran` | L never_ran ×2; R credit ×2 |
| `sep-counts-by-candidate` | no-candidate `counts_computed_by` → `"candidate"` | FAILED (same) | L never_ran ×2 |
| `sep-reading-counts-as-candidate` | no-candidate `candidate_counts` → `dict(counts)` | FAILED (2) | L never_ran ×2; R credit ×2 |
| `sep-redacted-label-forced` | `_redact_frozen` candidate → `"ran"` | FAILED (same) | L never_ran redacted; R credit redacted |
| `sep-ambiguous-silent` | `if len(matching) > 1:` → `if False:` | FAILED `test_ambiguous_token_is_flagged` | none |
| `sep-counts-from-reading` | `candidate_counts = dict(counts)` before the comparison | FAILED `test_wrapped_candidate_disagreeing_on_counts_fails` | R count disagreement |
| `sep-holder-echo` | `claim_holder` → tour holder | **OK** (harmless, see item 4) | none |
| `sep-holder-ignored` | subject filter → `if True` | FAILED (3) | none |
| `sep-timeout-fixed` | `timeout=self.command_timeout` → `timeout=60` | FAILED `test_command_killed_at_explicit_timeout_is_reported_by_name` | R run killed |
| `sep-kill-unnamed` | label dropped from the kill message | FAILED (same) | R run killed, trial wall cap |
| `sep-trial-cap-dropped` | `min(60.0, wall_s)` → `60.0` in `run(ctx)` | **OK** (harmless: `trials.py:563-574` caps by remaining `wall_s` anyway, and R wall cap still passed) | none |

## Defects

### Blocking, routed to the director

**R1. The registered SEP scale still does not finish through the
candidate, and the trial cannot raise the limit.** `sep.py:1732` sets the
trial's per-command limit to `min(60.0, wall_s)`. No case, asset or grant
field can raise it. On the debug binary `build` takes 128–161 s, and the
four counting steps take 57–65 s each. `claims`, which `_trace_tour` calls
once per tour, was killed at 300 s in both measurements. So a granted data
trial on this candidate fails at `build`. That is a visible candidate
failure, not a silent pass. But it spends the grant and cannot give the
nine-sentence navigation that `case.sep` expects. The release binary was
not measured, by `sep-scale` or by this audit.

- **Failing callers:** Appendix E `trial.sep_trial_limit_above_60_reachable`
  records a per-command timeout of `60.0` under a `wall_s` of 3600. The
  scale command above exits 2 with a blocker on `claims` at 300.16923 s.
- **Smallest correction (director's choice, three parts):** (a) in `sep.py`,
  let `run(ctx)` take the per-command limit from an explicit, digest-bound
  trial input, capped by `wall_s`. The 60 s default stays. (b) Before a
  grant, the supervisor or a build row measures the release binary with
  `python3 quality/rewrite/sep.py scale --binary <release ceek> --frozen
  <large> --work <new dir> --command-timeout <N>`. (c) If `claims` still does
  not finish, order a repair of the candidate's `claims` projection at
  scale, owned by the row that owns that command in `rewrite/crates/ceek`, or
  a narrower public query that the tour can use instead. Part (c) is a
  product change and cannot be made in `sep.py`.

### Non-blocking

Numbering continues from [workflows.md](workflows.md).

14. **`sep.py scale` does not compare candidate counts with the reading.**
    `measure_scale` records each `observed` value (`sep.py:1589`) and sets
    `ok` to `not blockers` (`:1712`). A candidate whose `ask` totals are one
    higher gives exit 0, `ok: true`, observed claims 13 against reading 12
    and rejections 2 against 1 (Appendix E
    `sep.scale_count_disagreement_not_ok`). The docstring's "returned the
    registered counts" is true for this binary, as the table above shows,
    but the command does not judge it. Correction: count a mismatch between
    `observed` and `reading` as a blocker. Owner: sep.
15. **Two mail labels are still unpinned.** Planting `computed_by:
    "candidate"` on the observations or on the rulings block leaves
    `test_mail.py` passing. Only the label checker catches them. Correction:
    assert both in `test_unbound_and_malformed_scores`. Owner: mail.
16. **Mail's `--command-timeout` was never watched failing, and a kill is
    not named.** Both timeout plants pass the row test. The unplanted limit
    works (`mail_timeout.py`), but the reason is just `candidate command
    timed out`, with no command or limit, unlike sep. Under trials,
    `mail.py` `run(ctx)` uses the default 60 s with no override, which is the
    same shape as R1 for the real three-mailbox case (unmeasured).
    Correction: a row test with a slow wrapper and a small limit, and a
    fault reason that names the command label and the limit. Owner: mail.
17. **A recorded binary hash identifies a lane build, not the source.** The
    `sep.py` docstring records `84a4b32f…` for the debug binary. This lane's
    `cargo xtask rewrite` built `e774249d…` from the same Rust source. Both
    reached the same pin revision. A timing tied to a binary hash cannot be
    reproduced by hash from another lane. Owner: matrix, which ties
    platform results to source and executable hashes.

### Earlier defects

- **5** still stands: `git grep -l ceek-sep-reading` lists only `sep.py` and
  `workflows.md`. Owner: director, before `HUMAN-data`.
- **8** stands: both CLI-substitution plants pass `test_clients.py`. Owner:
  clients (row landed, no open repair row).
- **9** stands: `rewrite/ui/test.mjs` imports `./app.js` only, and
  `clients.py:1712-1717` checks the pages for the substring `port.js`. Owner:
  clients (no open repair row). `node` was not run.
- **10** stands: the clean source passed as `--poisoned-source` gives
  identical drill results. Owner: research (no open repair row).
- **11** stands: no runner calls `charge("tokens")` or `charge("spend")`.
  Owner: handoff (open row, whose check covers overspend).
- **12**, clients and research parts: `clients.py:397` still uses `timeout=60`
  and `research.py:250` `timeout=120`. Owners: clients and research.

Defects 8, 9, 10 and the clients and research parts of 12 have named owners
whose rows have landed, and no open queue row repairs them. They must be
scheduled before `REVIEW-cert-clients` and `REVIEW-cert-research`, or
recorded there as limits of scope.

## Boundaries

- Debug binary only. Release timing and macOS were not measured. The
  unlimited `claims` time is still unknown.
- Every input was synthetic or checked in. The real SEP layers, Enron
  mailboxes and original `scores.tsv` were neither present nor sought.
- `repair.py`'s mail digests come from a run of the code under test, as in
  the row fixture (`test_mail._fixture_digests`). They show that binding
  works, not that the answers are right. Answer correctness rests on the
  row test's explicit answer assertions and on `labels.py`'s independent
  SHA-256. In a trial the digests come from the judge's scores.
- A no-candidate replay still says `ok: true` next to `candidate:
  "never_ran"`. As the director ordered, a reader must check the label, not
  `ok`.
- Appendix A was not rerun except for the two clients plants. Appendix B's
  clients and gate sections and `node --test rewrite/ui/test.mjs` were not
  run.
- No receipt under `quality/rewrite/proofs/` was written or changed.

## Line delta

This file only: source 0, tests 0.

## Appendix D — label checker

`/tmp/wfr/scripts/labels.py` (SHA-256 `5727c307…`) is the workflows audit's
Appendix D checker with one change. `mail-bind`'s ordered fixture change
makes `write_fixture`'s `scores.tsv` bound, so `mail_unbound` first writes
`scores-four.tsv` with only the first four columns of each line. The control
passes all 12 checks.

## Appendix E — integrated reproducer

`/tmp/wfr/scripts/repair.py OUTDIR [mail|sep|trial]` (SHA-256 `9a5e3667…`)
prints one JSON line per check with `pass` judged by the script, and exits 1
if any check fails.

- `mail`: four-column scores (with the key sentinel note) through `mail.py
  run --command-timeout 60`. Bound scores with the initial and changed
  rulings. Digests swapped between the first two owner-a questions whose
  answers differ. Bound scores with a candidate that exits 3 on
  `open-document` for owner-a `inbox-012`. Four-column scores through
  `trials.run` (`wall_s` 300), reading `results` from the summary.
- `sep`: `replay_frozen` with and without the tour, detailed and redacted. A
  wrapper that adds 1 to every `ask` total, through `replay_frozen` and
  through `sep.py scale`. A candidate that sleeps 5 s, through `sep.py run
  --command-timeout 0.5`.
- `trial`: the sleeping candidate through `trials.run` with `wall_s` 1.5. Then
  `sep.run(ctx)` with a stub context (`wall_s` 3600) whose `command` records
  the first timeout it receives and stops.

## Appendix F — plant runner

`/tmp/wfr/scripts/plant_repair.py OUTDIR [NAME …]` (SHA-256 `158b2dc3…`)
extracts `quality/rewrite` and `tutorial/sep` at `HEAD` with `git archive`
and symlinks the built binary into the copy. It applies one replacement that
must occur exactly once. It then runs the row test with
`CEEK_<ROW>_BINARY`, `labels.py` and `repair.py`'s sections for that row,
writing trial output outside the copy. The 11 label plants are the workflows
audit's Appendix D plants, unchanged. `/tmp/wfr/scripts/mail_timeout.py`
(SHA-256 `909f76b8…`) drives `mail.py run --command-timeout 1` with a
candidate that sleeps 3 s on `open-document`.
