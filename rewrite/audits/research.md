# Audit: research and evaluation (REVIEW-audit-research)

Audited at lane commit `36573db2be559ae634b2ed62ae742f47f4742011` on
2026-12-22. The audit covers the four contracts before this row in
`ralph/next/ceek-breadth/STATE.md`: actions, investigate, drbone and drbtwo.
Paths are relative to `rewrite/crates/` unless they start at the repository
root.

Re-verified at lane commit `fcd80b71ec778cd32e8f6746ba00780ec9f63506`
(`fcd80b7`, "Director: repair research audit B1 in investigate") on
2026-12-22. See "Re-verification at fcd80b7" below.

**Verdict: passed. The one blocking defect, B1 in `ceek/src/investigate.rs`,
was repaired at `fcd80b7`, and finding 2 was repaired with it.** In a fresh
disposable copy of `fcd80b7`, the unchanged reproducer passes 4/4, B1 probe
included, and investigate passes 10/10. Four planted mutants against the
repair and the two resume guards each fail the investigate row test.
Findings 3–11 do not block. Each names the row that should take it.

- **B1 (blocking; repaired at `fcd80b7`).** The investigation's acquisition cursor looks up a
  child's gaps by target position: `gaps.get(cursor.target_index)` at
  `investigate.rs:1154`. But `Estate::follow_up` lists only the targets that
  are still unresolved (`ceek-research/src/estate.rs:271-312`). If an earlier
  target is answered locally, the indices no longer line up. Example: targets
  `[record.cost, record.fee]`, where two local origins answer `record.cost`.
  The only web search went to `record.cost`, which was already answered. A
  page was fetched for it and yielded zero rows. The real `record.fee` gap
  was never searched. The run finished and exported without complaint. This
  breaks "survey first, plan from gaps" (`case.reuse`) and the budget and gap
  checks in `case.research`. It also spends paid web budget on a target that
  needs none. At `fcd80b7` the cursor and `verify_state` both find a gap by
  the target's scope (`searchable_gap`, `investigate.rs:1222`). Replay
  refuses a committed search whose target had no gap
  (`investigate.rs:1625`).

The rest of the audit, at `36573db`, passed or held, with these results:

- **Commands.** All four row tests passed: actions 9, investigate 8, drbone 11
  and drbtwo 12. The Python suite passed (64 tests). `cargo xtask rewrite`
  passed on its second run. The first run failed once in an unrelated
  `refresh` test (finding 11).
- **Interrupted investigation.** The run was interrupted after its web search
  and again after its first judge call. Each search, fetch and judge call
  happened exactly once. A changed judge was refused. Replay refused a forged
  debit whose checksum had been recomputed. Export, `verify_report` and
  offline reuse all worked.
- **Holdout material.** Neither scoring adapter leaks it. Sentinels in
  prompts, rubrics, references, ledger extras, judge objects, conditions and
  score rows never reached a report or an error message. No product crate
  reads DRB material.
- **Ties and one worse metric.** In both suites a tie qualifies. Making any
  single metric worse fails the comparison, even when every other metric
  improves.
- **Mutants.** Nine were planted. All nine were caught by this audit's
  checks. Four of them survived the row's own test: findings 2, 5 and 10.
  At `fcd80b7`, the two finding-2 mutants are caught by the investigate row
  test.

## Re-verification at fcd80b7

**What moved.** `git diff --stat 36573db fcd80b7` lists only this file
(from the audit commit), `ceek/src/investigate.rs` (+25−4) and
`ceek/tests/investigate.rs` (+182−0), per `git show --numstat fcd80b7`. No
test line was removed, so the existing tests are unchanged. No core crate,
manifest or lockfile moved, and neither did any other row's files.

**A fresh copy.** The lane tree was clean at `fcd80b7`.
`python3 -I /tmp/research-audit/scripts/setup_copy.py <lane root>
/tmp/research-audit/fresh` made a new copy, which was then built from
scratch. `investigate.rs` there hashes identically to the lane's
(`88568d76…e2b963`). The reproducer below was copied in unchanged (SHA-256
`ffd7d23a…0b42d4`, the same as in the first pass).

| Command (from) | Result |
| --- | --- |
| `cargo test --offline --locked -p ceek --test zz_research --test investigate -- --nocapture` (fresh copy) | **passed**: investigate 10, zz_research 4. The B1 probe passes (output below). |
| `python3 -I …/mutate.py <fresh> apply inv-debits`, then `cargo test --offline --locked --no-fail-fast -p ceek --test investigate --test zz_research` | **caught** by the row test: `web_search_goes_to_the_gap_not_the_target_at_its_position` at `investigate.rs:1308` (`unwrap_err()` on `Ok`). Also `zz_research.rs:312`. |
| the same with `inv-judge-identity` | **caught** by the row test: `changed_judge_is_refused_on_resume` at `investigate.rs:1355` (`unwrap_err()` on `Ok(RunStatus { finished: true, … })`). Also `zz_research.rs:270`. |
| the same with `mutate_b1.py … b1-positional` (the cursor looks the gap up by position again) | **caught**: `investigate.rs:1278` and `zz_research.rs:375`, both `left: [record.cost]`, `right: [record.fee]`. This is the original B1 failure. |
| the same with `mutate_b1.py … b1-replay-guard` (`verify_state` skips the "had no gap" check) | **caught** by the row test: `investigate.rs:1298` (`unwrap_err()` on `Ok`). zz_research passed 4/4, because it never forges a search target. |
| `diff -r --exclude=target --exclude=zz_research.rs <lane>/rewrite /tmp/research-audit/fresh/rewrite` after every restore | no output |
| the fresh-copy test command again, after the restores | passed: 10 + 4 |
| `cargo test --locked --offline -p ceek --test actions --test investigate` (lane `rewrite/`) | passed: 9 + 10 |
| `python3 -m unittest discover -s quality/rewrite -p test_drbone.py` (root) | passed: 11 |
| `python3 -m unittest discover -s quality/rewrite -p test_drbtwo.py` (root) | passed: 12 |
| `cargo xtask rewrite` (root) | **passed**: exit 0, 44 `test result: ok` lines, 0 `FAILED`, final line `passed` |

The B1 probe's output in the fresh copy at `fcd80b7` (transport requests
shortened):

```
B1 result=Ok((true, false)) targets=[record.cost, record.fee]
   gaps=["record.fee: SearchedNotFound, 0 unread"] searched=["record.fee"]
   fetched_rows=1 calls=2
   urls=[POST provider.example.test, GET docs.example.test]
```

The one search now goes to `record.fee`, the target with the gap, and the
fetched page yields its row. In the first pass, the search went to
`record.cost` and yielded 0 rows.

`mutate_b1.py` (SHA-256 `c9b6e536…f23495`) is reproduced in full at the end
of this document. It works the same way as `mutate.py`, which is unchanged.
The finding-11 flake did not recur in this run.

## Ledger

| Row | Unit commit | Paths touched (all owned) | Signature | Source / test lines (claimed = measured) |
| --- | --- | --- | --- | --- |
| actions | `cf4e5ad` | `ceek/src/api.rs`, `ceek/src/api/journal.rs`, `ceek/src/main.rs`, `ceek/tests/actions.rs` | `Host::dispatch(&self, u32, Request) -> HostResult<Reply>`; `Request::{Verify, Prove, Falsify, Correction, Corrections, …}`; `journal::history(&Store, &Path) -> Result<CorrectionHistoryReply>` | +1764−7 / +1980 |
| investigate | `f555e03` | `ceek/src/lib.rs`, `ceek/src/investigate.rs`, `ceek/src/model.rs`, `ceek/tests/investigate.rs` | `Investigation::{begin, resume, run, verify, export, verify_report, reuse}`; traits `Model`, `Judge`; `Step`, `State`, `InvestigationReport` | +2146−1 / +1189 |
| drbone | `58fbb6e` | `quality/rewrite/drbone.py`, `quality/rewrite/test_drbone.py` | `score_drb1(ledger, instruments, manifest=None, *, p4="could-not-judge") -> dict`; CLI exit 0 or 2 | +898 / +609 |
| drbtwo | `923454c` | `quality/rewrite/drbtwo.py`, `quality/rewrite/test_drbtwo.py` | `score_drb2(ledger, instruments, manifest=None) -> dict`; CLI exit 0 or 2 | +897 / +778 |

Line counts come from `git show --numstat <c>`. Each matches its commit
body. Each row's files are byte-identical at HEAD to its unit commit:
`git diff --stat <c> HEAD -- <paths>` printed nothing for all four. Here
HEAD is the audited `36573db`. At `fcd80b7`, investigate's two `ceek` files
differ from `f555e03` by the B1 repair only (see above).

`git diff --stat aaac2e3 HEAD` lists only these 12 files and the queue's
`STATE.md`. The same command limited to the five core and corpus crates
(`corpus-protocol`, `ceek-records`, `ceek-evidence`, `ceek-research`,
`ceek-corpus`), the manifests and the lockfile printed nothing. The no_std
cores did not move.

Each commit body names a failing command, a passing command, skipped proof
and the delta. investigate's failing caller was a planted removal of the
replay audit comparison. drbone's was its first synthetic run, with 6
errors. drbtwo's was a `NotImplementedError` stub. actions' was a compile
failure followed by a forced `graph_recorded` mutant.

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo xtask rewrite` (root), first run | **failed**: 1 target, `-p ceek --test refresh`, at `incremental_builds_reuse_checkpoints_and_refresh_rereads_every_document` (`refresh.rs:84`): `corpus writer is busy … operation would block`. actions (9) and investigate (8) passed in this run. See finding 11. |
| `cargo test --locked --offline -p ceek --test refresh` (`rewrite/`) | passed: 4 tests |
| `cargo xtask rewrite` (root), second run | **passed**: 44 `test result: ok` lines, 0 `FAILED`, final line `passed` |
| `cargo test --locked --offline -p ceek --test actions --test investigate` (`rewrite/`) | passed: 9 + 8 |
| `python3 -m unittest discover -s quality/rewrite -p test_drbone.py` (root) | passed: 11 |
| `python3 -m unittest discover -s quality/rewrite -p test_drbtwo.py` (root) | passed: 12 |
| `python3 -m unittest discover -s quality/rewrite` (root) | passed: 64 |
| `python3 -I /tmp/research-audit/scripts/drb_audit.py <lane root>` | passed: 18 audit checks (listed below) |
| `cargo test --offline --locked -p ceek --test zz_research` (copy) | 3 passed, 1 failed. The failure is the B1 probe: `zz_research.rs:375`, `left: [record.cost]`, `right: [record.fee]`. |
| `cargo clippy --offline --locked -p ceek --test zz_research -- -D warnings` (copy) | passed |
| B1 repair candidate applied in the copy (`mutate.py … apply fix-b1`), then `cargo test … --test zz_research --test investigate` | passed: 3 + 8, so the B1 probe passes. Restored afterwards. |
| `grep -rniE "drb\|rubric\|quality/rewrite\|holdout\|perplexity" rewrite/crates --include=*.rs -l` | only `ceek/tests/portable.rs`, which calls `verify_layers.py`. No product code reads DRB material. |
| `grep -nE "import (urllib\|socket\|http\|subprocess)\|requests\|open\(.*['\"]w\|write_text\|write_bytes\|os\.system" quality/rewrite/drbone.py quality/rewrite/drbtwo.py` | no output: neither adapter makes a network call, starts a subprocess or writes a file |
| `diff -r --exclude=target --exclude=zz_research.rs <lane>/rewrite /tmp/research-audit/copy/rewrite` and `diff -r --exclude=__pycache__ <lane>/quality/rewrite /tmp/research-audit/copy/quality/rewrite` | no output after every mutant was restored |

Setting up the copy: `python3 -I /tmp/research-audit/scripts/setup_copy.py
<lane root> /tmp/research-audit/copy` ran `shutil.copytree` on `rewrite/`,
including `target`, and on `quality/rewrite/`. Three files are reproduced in
full at the end of this document:

- the reproducer `crates/ceek/tests/zz_research.rs`, which was added only to
  the copy: 463 lines, SHA-256 `ffd7d23a…0b42d4`;
- `drb_audit.py`: SHA-256 `dbc10ec6…b3df`;
- `mutate.py`: SHA-256 `6deabd84…0ffb`.

## The integrated reproducer

`interrupted_investigation_resumes_once_and_replays` uses a synthetic estate
with two origins: `doc-a` and `doc-b` each contain "Record A/B cost £10". A
fake web transport serves "External record fee £55". The model proposes
`sq-fee` and then `sq-cost`. The judge is a recorded `Supported` judge.
Budgets are 6 searches, 4 fetches and 2 rounds. Acquisition allows 2
searches and 2 fetches.

| Step | Observed |
| --- | --- |
| 1. Interrupt after the web search | 1 transport call. `acquisition_spent == (1, 0)`. Targets `[record.fee, record.cost]`. Gaps `["record.fee: SearchedNotFound, 0 unread"]`. Searched `record.fee`. |
| 2. Resume, fetch, interrupt after the first judge call | 1 transport call (the fetch). 1 judge call. `acquisition_spent == (1, 1)`. 1 decision recorded. |
| 3. Resume with a different judge | Refused: `judge identity changed during investigation`. The other judge was called 0 times. |
| 4. Resume with the recorded judge | 0 transport calls, so 2 in total. Judge calls total 3, one per witness pair. Model calls total 2. `d-cost` is `Passed` (two distinct origins). `d-fee` is `CouldNotJudge` (one origin). One child. `export` and `verify_report` succeed. |
| 5. Reuse | The saved corpus answers `record.fee = £55`. Still 0 transport calls. |
| 6. Forged debit | `acquisition_spent` was reset to `(0, 0)` and the checksum recomputed. `resume` loads it. `verify` refuses: `acquisition debits do not match committed steps`. `export` refuses too. |
| 7. Judge-less resume of a copy paused at step 2 | Finishes and exports. 1 decision. `d-cost` is `NeverRan` ("missing judge decision"). `d-fee` is `CouldNotJudge`. Both subquestions are unresolved. `parent.judge` is still `recorded-judge` (finding 4). |

Steps 1 and 4 order the subquestions fee first, so the gap is the first
target and B1 does not apply. With the order reversed, the probe
`probe_gap_index_when_first_target_is_answered_locally` shows B1.

Two more probes:

- `probe_forged_judge_decision_with_consistent_checksum` covers finding 3.
- `forged_correction_witness_is_refused_at_its_pin` covers finding 5. It
  passes at HEAD and is the only check that catches the
  `actions-journal-verify` mutant.

## DRB adapters: holdout material, ties and one worse metric

`drb_audit.py` reuses the row tests' fixture builders. It runs only its own
`audit_*` methods, 9 per suite, against the lane and then against the copy.

| Check | DRB-I (`drbone`) | DRB-II (`drbtwo`) |
| --- | --- | --- |
| Tie | All four metrics have `delta == 0` and qualify. `tie` and `qualifies` are true. | Per-draw totals are equal: `tie` and `met`, with recomputed paired interval `[0.0, 0.0]`. Equal blocked rates (one blocked draw per arm) also qualify. |
| One worse metric | Each run fails `qualifies`, and only the worsened metric is flagged. One extra unsupported claim on one task fails while RACE rises from 0.4 to 0.9. One extra unknown fails `unknown_rate`. One blocked task fails `coverage`. A RACE drop of `1e-12` on one task fails `race`. | A total of `49.999` on one draw fails `total_score` while the candidate's blocked rate is lower. One blocked draw fails `blocked_rate` while the total is higher (60 against 50). A Perplexity win never rescues a control loss. |
| Holdout sentinel | The sentinel was placed in prompt text, ledger extras, judge objects, condition settings, RACE and FACT row extras. It is absent from the JSON report and from the score-range and incomplete-pair refusals. | The sentinel was placed in task text, rubric, reference, Perplexity report fields, ledger extras, settings and score row extras. It is absent from the report and from the non-finite score refusal. |
| CLI | A synthetic query against the production pin exits 2 with empty stdout: `sha256 mismatch`. | (the row test covers it) |

What each report does echo:

- **DRB-I:** the instrument paths and digests, the scorer constants, the
  key names of `bars.json`, and its `aiq_on_our_ruler` competitor numbers
  under `historical_competitor`. The competitor numbers are labelled and are
  never used in the comparison.
- **DRB-II:** the instrument paths and digests, the scorer constants and the
  calibration digest.

Neither report echoes a prompt, a rubric, a judge or any extra field.

## Negative controls

Each mutant was planted with `python3 -I /tmp/research-audit/scripts/mutate.py
/tmp/research-audit/copy apply <id>`, run, then restored byte-for-byte from
its saved original.

| # | Mutant | Planted change | Caught by this audit | Row test |
| --- | --- | --- | --- | --- |
| 1 | inv-debits | `verify_state` skips the debit comparison (`if false && …`) | `zz_research.rs:312`: the forged debit verifies | **survived** at `36573db`: investigate 8/8 passed (finding 2). Caught at `fcd80b7`: `investigate.rs:1308`. |
| 2 | inv-judge-identity | the judge identity check is disabled (`&& false`) | `zz_research.rs:270`: a changed judge runs | **survived** at `36573db`: investigate 8/8 passed (finding 2). Caught at `fcd80b7`: `investigate.rs:1355`. |
| 3 | inv-save-after-pause | `run` returns on pause before `save_checkpoint` | `zz_research.rs:255`: the resume repeats the search, and the fake refuses the unexpected call | caught: `interrupt_before_and_after_fetch…` at `investigate.rs:603` |
| 4 | actions-journal-verify | `history` skips `verify_recorded` | `zz_research.rs:420`: a forged witness is accepted | **survived**: actions 9/9 and the whole `-p ceek` suite (finding 5) |
| 5 | one-tie | `at_least` uses `>` | 5 audit checks fail, including the tie | caught: `test_tie_qualifies` |
| 6 | one-unknown-direction | `unknown_rate` becomes `at_least` | `audit_one_worse_unknown_rate_fails` | **survived**: drbone 11/11 passed (finding 10) |
| 7 | two-blocked-direction | `blocked_rate` becomes `at_least` | 2 audit checks | caught: `test_tie_qualifies_and_one_worse_metric_fails` |
| 8 | two-echo-rows | score provenance copies the first score row | `audit_holdout_sentinels…` (DRB-II) | caught: `test_eight_synthetic_draws…` |
| — | fix-b1 (repair candidate) | look the gap up by target scope | the B1 probe passes, along with investigate 8/8 | — |
| 9 | b1-positional (at `fcd80b7`, `mutate_b1.py`) | the cursor's `searchable_gap` call becomes `gaps.get(cursor.target_index).is_none()` | `zz_research.rs:375`: the search goes to `record.cost` | caught: `web_search_goes_to_the_gap…` at `investigate.rs:1278` |
| 10 | b1-replay-guard (at `fcd80b7`, `mutate_b1.py`) | `verify_state` skips the "had no gap" check (`if false && …`) | not caught: the reproducer never forges a search target | caught: `web_search_goes_to_the_gap…` at `investigate.rs:1298` |

At `36573db`, the `probe_gap_index…` test failed under every Rust mutant,
because B1 was present. That failure was not counted as catching a mutant.
At `fcd80b7`, mutants 1, 2, 9 and 10 were planted in the fresh copy. There,
the probe passes unless mutant 9 is planted.

## Findings

### B1 (blocking, routed to the director, `ceek/src/investigate.rs`; repaired at `fcd80b7`): a gap is looked up by target position in a list of unresolved targets only

**Status: repaired at `fcd80b7`.** The repair is `searchable_gap`
(`investigate.rs:1222`). It uses the scope-prefix lookup proposed below, and
it also skips a gap whose search budget is exhausted. The cursor uses it at
`investigate.rs:1155`. `verify_state` uses it at `investigate.rs:1625` to
refuse "committed search target had no gap". In a fresh copy of `fcd80b7`,
`cargo test --offline --locked -p ceek --test zz_research --test
investigate -- --nocapture` passed 4 + 10 and printed:

```
B1 result=Ok((true, false)) targets=[record.cost, record.fee]
   gaps=["record.fee: SearchedNotFound, 0 unread"] searched=["record.fee"]
   fetched_rows=1 calls=2
```

The row test `web_search_goes_to_the_gap_not_the_target_at_its_position`
carries the probe. It fails when the positional lookup is restored (mutant
9) or the replay guard is removed (mutant 10). The firmer repair, a gap
decision owned by `ceek-research`, was not made. The prefix format is still
copied, and the row test fails if it drifts (doc comment at
`investigate.rs:1215-1221`).

The text below records the defect as found at `36573db`.

**Reproducer.** `probe_gap_index_when_first_target_is_answered_locally`
(copy, `cargo test --offline --locked -p ceek --test zz_research`) prints:

```
B1 result=Ok((true, false)) targets=[record.cost, record.fee]
   gaps=["record.fee: SearchedNotFound, 0 unread"] searched=["record.cost"]
   fetched_rows=0 calls=2
```

It then fails at `zz_research.rs:375` with `left: [record.cost]`,
`right: [record.fee]`.

**Cause.** `Estate::follow_up` pushes one gap string for each unresolved
target only (`estate.rs:271-312`). `acquisition_step` reads
`gaps.get(cursor.target_index)` (`investigate.rs:1154`):

- Target 0 (`record.cost`, answered locally) picks up the fee gap's string
  and is searched.
- Target 1 (`record.fee`) gets `None` and is skipped.

The fetched page is queried with the wrong target. It is admitted but
contributes no row. The fee gap stays unanswered while the search and fetch
budgets are debited. `verify_state` replays the estate outcome. It never
checks that each committed search's target was itself a gap, so replay
accepts the run.

**Smallest correction** (inside `investigate.rs`; verified in the copy,
where the B1 probe and investigate 8/8 pass). Replace the positional lookup
with a lookup by the target's scope:

```rust
let gap = {
    let t = &targets[cursor.target_index];
    let mut key = t.field.clone();
    if let Some(s) = &t.subject { key.push_str(&format!(" subject {s:?}")); }
    if let Some(v) = &t.value { key.push_str(&format!(" value {v:?}")); }
    key.push(':');
    gaps.iter().find(|g| g.starts_with(&key)).cloned()
};
```

This copies the format of the crate-private `ceek_research::gaps::scope`.
A firmer repair puts the decision in one place. Either export `scope`, or
have `EstateOutcome` expose a per-target gap. Both are changes to
`ceek-research`, so the director must authorise them. `verify_state` should
also refuse a committed search whose target had no gap. The repair should
add the probe to `ceek/tests/investigate.rs`.

### 2 (non-blocking, routed to the B1 repair; repaired at `fcd80b7`): two resume guards have no row test

At `36573db`, mutants 1 and 2 survived `cargo test --test investigate`:

- the forged-debit refusal in `verify_state`;
- the changed-judge refusal in `advance`.

The reproducer catches both (steps 3 and 6). The B1 repair can add these
two cases to `ceek/tests/investigate.rs` at the same time.

**Status: repaired at `fcd80b7`.** In the fresh copy, `cargo test --offline
--locked --no-fail-fast -p ceek --test investigate --test zz_research` was
run once under each mutant:

- Under mutant 1, the row test failed in
  `web_search_goes_to_the_gap_not_the_target_at_its_position`, at
  `investigate.rs:1308`: ``called `Result::unwrap_err()` on an `Ok` value:
  ()``. This is the forged-debit case.
- Under mutant 2, it failed in `changed_judge_is_refused_on_resume`, at
  `investigate.rs:1355`: ``called `Result::unwrap_err()` on an `Ok` value:
  RunStatus { finished: true, paused: false }``.

Both pass once the copy is restored (investigate 10/10).

### 3 (non-blocking, boundary, route to `research`): judge decisions are trusted from the checkpoint

The checkpoint checksum is an unkeyed SHA-256 of the state. Replay
recomputes the audit from `state.decisions` but cannot re-derive a judge's
answer. `probe_forged_judge_decision_with_consistent_checksum` takes a run
whose judge said `Contradicted`, where the claim is `Failed`. It flips every
recorded decision to `Supported`, copies the matching audit and recomputes
the checksum. `resume` and then `export` produce `Passed`.

The facts still occur verbatim at their reopened spans. What is forged is
the semantic support only. This is an inherent trust boundary, not a replay
bug. The `research` row should state it in its rendered package. It should
also keep each judge transcript digest outside the run directory if
`case.research` requires reviewers to detect an edited verdict.

### 4 (non-blocking, route to `research`): a judge-less finish still names the earlier judge

Step 7: after one judged pair, the run resumed with `judge = None`. It
finished with `d-cost` at `NeverRan` ("missing judge decision"). The claim
itself is named, not silent, and no `Passed` appears. The parent report's
`judge` field still says `recorded-judge`, though, and gives no count of
unjudged pairs. A reader of `parent.judge` alone would think the judge
covered the run.

### 5 (non-blocking, route to `endpoints`, the next owner of the host API): forged correction witnesses are untested

`journal::history` reopens every recorded witness at its own pin
(`verify_recorded`). Mutant 4 removes that call, and the whole `-p ceek`
suite still passes. The actions test forges only `correction.previous`,
which `validate_entry` already refuses on shape.
`forged_correction_witness_is_refused_at_its_pin` changes one witness's
`quote_hash` at the same pin. At HEAD it is refused with `correction does not
match its pin`. Under the mutant it is accepted. The behaviour is correct;
only the proof is missing.

### 6 (non-blocking, route to `flight` before any DRB pass): score rows are not bound to the paired reports

Both adapters key RACE, FACT and TotalScore rows by task ID alone. If the
candidate and current score files are swapped, the verdict flips with no
refusal:

- DRB-I fails, then qualifies.
- DRB-II fails, then is met.

Both reports still print each arm's ledger `report_sha256` next to the
swapped scores. This is the scorer-side counterpart of `holdout.md`
finding 1, which covers pairing. `flight` must emit scores that carry the
graded report's `report_sha256`. Alternatively, the adapters could require
that field and match it against the ledger. That change belongs to the
`drbone` and `drbtwo` owners.

### 7 (non-blocking, route to `flight`): DRB-I accepts scorer instruments without a digest

`drbtwo` requires an explicit SHA-256 for its rubric file and its scorer.
`drbone` checks only the query digest. `race_scorer`, `fact_scorer` and
`bars` are accepted without a digest. Changing `COST_PROXY` from 1.45 to 0.01
in a synthetic `drb-score.py` flipped dr-verdict P1 from `met` to `failed`
with no refusal. The changed digest appears only in provenance. `flight`
must pass digests from the registered `drb/SHA256SUMS`, or the `drbone`
owner must make them mandatory, as `drbtwo` does.

### 8 (non-blocking, route to `flight` and `REVIEW-cert-drb2`): the original Perplexity interval is shown, not reproduced

`drbtwo` checks only the shape of a historical interval. A recorded
`[-1000, -999]` was accepted next to a recomputed `[10, 10]`. DONE.md asks
to "reproduce the separate Perplexity comparison with its original paired
interval". Nothing in the adapter does that comparison. The certifying
reviewer must, or `flight` must refuse a disagreement beyond a stated
tolerance.

### 9 (non-blocking, route to `flight`): the calibration instrument is optional

Without `instruments["calibration"]`, `drbtwo` relies on each ledger
record's own `calibration.valid == true` and its digest. The report then
prints `provenance.calibration.valid: true` with no calibration instrument
listed. `flight` should always pass the calibration file so that "valid
calibration" is checked rather than asserted.

### 10 (non-blocking, route to `drbone`'s next owner): no DRB-I row test makes a single metric worse

Mutant 6 reversed the `unknown_rate` requirement, and all 11 drbone tests
still passed. Only `audit_one_worse_unknown_rate_fails` caught it. The DRB-II
row test does have such a case, and it caught mutant 7.

### 11 (non-blocking, route to the director, owners of `ceek-corpus/src/store.rs` and `ceek/tests/refresh.rs`): an intermittent "writer is busy" failure in the root check

The first `cargo xtask rewrite` failed at `refresh.rs:84` with `corpus writer
is busy … operation would block`. That test runs single-threaded builds in
its own temporary directory. The isolated rerun and a second full run
passed.

**Unconfirmed hypothesis.** The cause may be `std::fs::File::try_lock`
(flock) combined with a concurrent `Command` spawn in the same test binary
(`refresh.rs:379`). A child process holds a duplicate of the lock
descriptor until it calls exec, which would keep a just-released lock held
for a moment. `investigate.rs:496` uses the same pattern. A recurrence would
fail the landing gate for reasons unrelated to the change being landed.

## Boundaries and what was not proved

- **Synthetic inputs only.** No live model, judge, web provider,
  registered DRB input, scorer, rubric or private corpus was used. Nothing
  here is evidence for `case.research`, `case.drb1` or `case.drb2`, and no
  receipt was written.
- **The scoring adapters' scope.** They combine recorded scores. They do not
  run RACE, FACT or the DRB-II judge, so the scores' correctness rests on the
  supervised trial and the certifying review.
- **Exception objects.** `holdout.md` finding 2 also applies to `drbone` and
  `drbtwo`. They raise `… from None` on parse errors, so
  `error.__context__` can still hold raw input. Only `str(error)` was
  checked here.
- **Unexercised host operations.** actions' verify, prove, falsify, join,
  align and publish were rerun only through their row test.
- **Mutant coverage.** Only mutant 4 touched actions source.
- **Wasm.** The Wasm check of the four cores was not rerun. None of their
  sources changed since `aaac2e3`; see the ledger.

## Scope and delta

This commit adds only `rewrite/audits/research.md`. It changes no source or
test lines. The reproducer, `drb_audit.py`, `mutate.py` and
`setup_copy.py` stayed outside the tree, in `/tmp/research-audit/`. Each
file used in a check is reproduced below. `setup_copy.py` is the 16-line
`copytree` described under "Commands run".

The re-verification commit also changes only `rewrite/audits/research.md`
and no source or test lines. `mutate_b1.py` and the fresh copy stayed in
`/tmp/research-audit/`.


## The reproducer: `crates/ceek/tests/zz_research.rs` (copy only)

```rust
//! REVIEW-audit-research integrated reproducer (disposable copy only).
//!
//! 1. An investigation interrupted after its web search and again after its
//!    first judge call resumes with every debit and judge call made once, a
//!    changed judge refused, a judge-less resume observed, export and reuse.
//! 2. A forged debit with a recomputed checksum is refused by replay.
//! 3. Probes: a gap list indexed by target position (finding B1) and judge
//!    decisions trusted from the checkpoint (finding 3).
use ceek::acquisition::{
    Acquirer, Budget as AcquisitionBudget, Grant, Provider, ReleaseClass, Transport,
    TransportError, TransportRequest, TransportResponse,
};
use ceek::investigate::{
    CHECKPOINT_FILE, Config, DraftRequest, Investigation, Judge, LocalSource, Model, State, Step,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_research::{Budget, DraftClaim, Ontology, ProposedSubquestion, ResearchPort, Verdict};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Custody, Fact, Passage, Query, Read, Refusal, SemanticSupport,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    fs,
    path::Path,
    rc::Rc,
};

fn recipe(corpus: &str) -> Recipe {
    serde_json::from_value(json!({
        "corpus": corpus,
        "scope": "Synthetic research audit records",
        "custody": "Personal",
        "split_headings": false,
        "ontology": { "fields": { "record.cost": "One", "record.fee": "One" } },
        "rules": [
            { "field": "record.cost", "pattern": "cost (?<value>£[0-9]+)", "subject": "record" },
            { "field": "record.fee", "pattern": "fee (?<value>£[0-9]+)", "subject": "record" }
        ]
    }))
    .unwrap()
}

fn build_local(dir: &Path, corpus: &str, records: &[(&str, &str, &str)]) -> Snapshot {
    fs::create_dir_all(dir).unwrap();
    let recipe = recipe(corpus);
    let path = dir.join("records.jsonl");
    let mut body = String::new();
    for (id, content, url) in records {
        body.push_str(&serde_json::to_string(&json!({"id": id, "content": content, "url": url})).unwrap());
        body.push('\n');
    }
    fs::write(&path, body).unwrap();
    let docs = recipe.sources(&path).unwrap();
    Store::new(dir.join("store")).build(&recipe, docs).unwrap()
}

struct Port<'a>(&'a Snapshot);
impl Read for Port<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.0.query(q)
    }
    fn reopen(&self, pin: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(pin)
    }
}
impl ResearchPort for Port<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

fn subquestion(id: &str, targets: Vec<Query>) -> ProposedSubquestion {
    ProposedSubquestion { id: id.into(), text: format!("{id}?"), targets }
}

/// Proposes fixed subquestions, then one draft per field from the evidence
/// it is shown, citing every witness for that field.
struct AutoModel {
    subquestions: Vec<ProposedSubquestion>,
    fields: Vec<(&'static str, &'static str, &'static str)>,
    calls: Cell<usize>,
}
impl Model for AutoModel {
    fn propose_questions(&self, _: &str, _: &Ontology) -> Result<Vec<ProposedSubquestion>, Refusal> {
        self.calls.set(self.calls.get() + 1);
        Ok(self.subquestions.clone())
    }
    fn propose_drafts(&self, request: &DraftRequest<'_>) -> Result<Vec<DraftClaim>, Refusal> {
        self.calls.set(self.calls.get() + 1);
        let mut drafts = Vec::new();
        for (id, sq, field) in &self.fields {
            let rows: Vec<_> = request.evidence.iter().filter(|e| e.row.fact.field == *field).collect();
            if let Some(first) = rows.first() {
                drafts.push(DraftClaim {
                    id: (*id).into(),
                    subquestion: (*sq).into(),
                    fact: first.row.fact.clone(),
                    witnesses: rows.iter().map(|e| e.row.cite.clone()).collect(),
                });
            }
        }
        Ok(drafts)
    }
}

struct FixedJudge {
    id: &'static str,
    support: SemanticSupport,
    calls: Rc<Cell<usize>>,
}
impl Judge for FixedJudge {
    fn identity(&self) -> &str {
        self.id
    }
    fn judge(&self, _: &DraftClaim, _: &Citation, _: &Fact, _: &Passage) -> Result<Option<SemanticSupport>, Refusal> {
        self.calls.set(self.calls.get() + 1);
        Ok(Some(self.support.clone()))
    }
}

#[derive(Clone)]
struct Fake(Rc<RefCell<(Vec<TransportRequest>, VecDeque<TransportResponse>)>>);
impl Fake {
    fn new(replies: Vec<TransportResponse>) -> Self {
        Self(Rc::new(RefCell::new((Vec::new(), replies.into()))))
    }
    fn count(&self) -> usize {
        self.0.borrow().0.len()
    }
    fn urls(&self) -> Vec<String> {
        self.0.borrow().0.iter().map(|r| format!("{r:?}")).collect()
    }
}
impl Transport for Fake {
    fn send(&mut self, request: &TransportRequest) -> Result<TransportResponse, TransportError> {
        let mut state = self.0.borrow_mut();
        state.0.push(request.clone());
        state.1.pop_front().ok_or_else(|| TransportError::new("unexpected fake call"))
    }
}

fn search_reply(url: &str) -> TransportResponse {
    let body = serde_json::to_vec(&json!({"results": [{"url": url, "title": "T", "snippet": "S"}]})).unwrap();
    TransportResponse::new(200, Vec::new(), body)
}
fn page_reply(text: &str) -> TransportResponse {
    TransportResponse::new(200, vec![("Content-Type".into(), "text/plain".into())], text.as_bytes().to_vec())
}

fn acquirer(fake: &Fake, searches: usize, fetches: usize) -> Acquirer {
    Acquirer::new(
        Provider::new("fake-provider", "https://provider.example.test/search").unwrap(),
        Box::new(fake.clone()),
        Some(Grant {
            id: "grant-1".into(),
            provider: "fake-provider".into(),
            scope: "audit".into(),
            release_floor: ReleaseClass::PublicWeb,
            destinations: vec!["provider.example.test".into(), "docs.example.test".into()],
        }),
        AcquisitionBudget { searches, fetches },
    )
    .unwrap()
}

fn config(question: &str) -> Config {
    let mut config = Config::new(question, recipe("config"), Budget { searches: 6, fetches: 4, rounds: 2 });
    config.acquisition_budget = AcquisitionBudget { searches: 2, fetches: 2 };
    config.scope = "audit".into();
    config.release = ReleaseClass::PublicWeb;
    config.search_limit = 3;
    config.hits_per_search = 1;
    config
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn rewrite_state(dir: &Path, edit: impl FnOnce(&mut State)) {
    let path = dir.join(CHECKPOINT_FILE);
    let mut checkpoint: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut state: State = serde_json::from_value(checkpoint["state"].clone()).unwrap();
    edit(&mut state);
    checkpoint["checksum"] = json!(format!("{:x}", Sha256::digest(serde_json::to_vec(&state).unwrap())));
    checkpoint["state"] = serde_json::to_value(&state).unwrap();
    fs::write(&path, serde_json::to_vec(&checkpoint).unwrap()).unwrap();
}

fn two_origin_estate(dir: &Path) -> Snapshot {
    build_local(
        dir,
        "estate",
        &[
            ("doc-a", "Record A cost £10", "https://local.test/a"),
            ("doc-b", "Record B cost £10", "https://local.test/b"),
        ],
    )
}

fn fee_first_model() -> AutoModel {
    AutoModel {
        subquestions: vec![
            subquestion("sq-fee", vec![Query::field("record.fee")]),
            subquestion("sq-cost", vec![Query::field("record.cost")]),
        ],
        fields: vec![("d-fee", "sq-fee", "record.fee"), ("d-cost", "sq-cost", "record.cost")],
        calls: Cell::new(0),
    }
}

#[test]
fn interrupted_investigation_resumes_once_and_replays() {
    let temp = tempfile::tempdir().unwrap();
    let estate = two_origin_estate(&temp.path().join("estate"));
    let port = Port(&estate);
    let sources = vec![LocalSource { port: &port, custody: Custody::Personal }];
    let model = fee_first_model();
    let calls = Rc::new(Cell::new(0));
    let judge = FixedJudge { id: "recorded-judge", support: SemanticSupport::Supported, calls: calls.clone() };
    let run = temp.path().join("run");

    // Pass 1: interrupt right after the committed web search.
    let fake1 = Fake::new(vec![search_reply("https://docs.example.test/fee")]);
    let mut acq1 = acquirer(&fake1, 2, 2);
    let mut inv = Investigation::begin(&run, config("What were the fee and cost?"), &sources).unwrap();
    let status = inv.run(&sources, &model, Some(&judge), &mut acq1, None, |s| matches!(s, Step::Searched { .. })).unwrap();
    assert!(status.paused && !status.finished);
    assert_eq!(fake1.count(), 1);
    let state = inv.state();
    println!("pass1 targets={:?} gaps={:?}", state.children[0].outcome.child.plan.targets, state.children[0].outcome.gaps);
    assert_eq!(state.acquisition_spent, AcquisitionBudget { searches: 1, fetches: 0 });
    assert_eq!(state.children[0].searches[0].query, Query::field("record.fee"));
    drop(inv);

    // Pass 2: the fetch runs once, then interrupt after the first judge call.
    let fake2 = Fake::new(vec![page_reply("External record fee £55")]);
    let mut acq2 = acquirer(&fake2, 1, 2);
    let mut inv = Investigation::resume(&run, &sources).unwrap();
    let status = inv.run(&sources, &model, Some(&judge), &mut acq2, None, |s| matches!(s, Step::Judged { .. })).unwrap();
    assert!(status.paused && !status.finished);
    assert_eq!(fake2.count(), 1);
    assert_eq!(calls.get(), 1);
    assert_eq!(inv.state().acquisition_spent, AcquisitionBudget { searches: 1, fetches: 1 });
    assert_eq!(inv.state().decisions.len(), 1);
    drop(inv);
    let paused_copy = temp.path().join("paused-copy");
    copy_dir(&run, &paused_copy);

    // A different judge identity is refused at resume; nothing is judged.
    let other_calls = Rc::new(Cell::new(0));
    let other = FixedJudge { id: "other-judge", support: SemanticSupport::Supported, calls: other_calls.clone() };
    let mut none = Acquirer::local_only();
    let mut inv = Investigation::resume(&run, &sources).unwrap();
    let error = inv.run(&sources, &model, Some(&other), &mut none, None, |_| false).unwrap_err();
    assert!(error.to_string().contains("judge identity changed"), "{error}");
    assert_eq!(other_calls.get(), 0);
    drop(inv);

    // Pass 3: the recorded judge finishes the remaining two witness pairs.
    let fake3 = Fake::new(vec![]);
    let mut acq3 = acquirer(&fake3, 0, 1);
    let mut inv = Investigation::resume(&run, &sources).unwrap();
    let status = inv.run(&sources, &model, Some(&judge), &mut acq3, None, |_| false).unwrap();
    assert!(status.finished);
    assert_eq!(fake3.count(), 0);
    assert_eq!(fake1.count() + fake2.count() + fake3.count(), 2);
    assert_eq!(calls.get(), 3, "three witness pairs, each judged once");
    assert_eq!(model.calls.get(), 2, "one proposal and one draft call in total");
    let state = inv.state();
    assert_eq!(state.acquisition_spent, AcquisitionBudget { searches: 1, fetches: 1 });
    let audit = state.audit.as_ref().unwrap();
    let verdict = |id: &str| audit.claims.iter().find(|c| c.draft == id).unwrap().claim.verdict.clone();
    assert_eq!(verdict("d-cost"), Verdict::Passed);
    assert_eq!(verdict("d-fee"), Verdict::CouldNotJudge);
    let report = inv.export(&sources, &temp.path().join("export")).unwrap();
    inv.verify_report(&sources, &report).unwrap();
    println!(
        "pass3 children={} claims={:?} gaps={:?}",
        report.children.len(),
        report.parent.claims.iter().map(|c| (c.draft.clone(), c.claim.verdict.clone())).collect::<Vec<_>>(),
        report.parent.gaps
    );

    // Reuse: the admitted original answers offline in a new corpus.
    let saved = inv.reuse(&sources, &Store::new(temp.path().join("saved"))).unwrap();
    let fee = saved.query(&Query::field("record.fee")).unwrap();
    assert_eq!(fee.rows[0].fact.value, "£55");
    assert_eq!(fake3.count(), 0);
    drop(inv);

    // A forged debit with a recomputed checksum loads, but replay refuses it.
    let forged = temp.path().join("forged-debit");
    copy_dir(&run, &forged);
    rewrite_state(&forged, |s| s.acquisition_spent = AcquisitionBudget::default());
    let inv = Investigation::resume(&forged, &sources).unwrap();
    let error = inv.verify(&sources).unwrap_err();
    assert!(error.to_string().contains("acquisition debits do not match"), "{error}");
    assert!(inv.export(&sources, &temp.path().join("forged-export")).is_err());
    drop(inv);

    // Observation: resume the paused copy with no judge at all.
    let mut none = Acquirer::local_only();
    let mut inv = Investigation::resume(&paused_copy, &sources).unwrap();
    let status = inv.run(&sources, &model, None, &mut none, None, |_| false).unwrap();
    let state = inv.state();
    let unjudged = state.audit.as_ref().unwrap();
    println!(
        "judge-less resume: finished={} judge={:?} decisions={} verdicts={:?} unresolved={:?}",
        status.finished,
        state.judge,
        state.decisions.len(),
        unjudged.claims.iter().map(|c| (c.draft.clone(), c.claim.verdict.clone(), c.claim.reason.clone())).collect::<Vec<_>>(),
        unjudged.unresolved
    );
    assert!(unjudged.claims.iter().all(|c| c.claim.verdict != Verdict::Passed));
    let partial = inv.export(&sources, &temp.path().join("partial-export")).unwrap();
    assert_eq!(partial.parent.judge.as_deref(), Some("recorded-judge"));
}

/// Finding B1: the child's gap list holds only unresolved targets, but the
/// acquisition cursor indexes it by target position.
#[test]
fn probe_gap_index_when_first_target_is_answered_locally() {
    let temp = tempfile::tempdir().unwrap();
    let estate = two_origin_estate(&temp.path().join("estate"));
    let port = Port(&estate);
    let sources = vec![LocalSource { port: &port, custody: Custody::Personal }];
    let model = AutoModel {
        subquestions: vec![
            subquestion("sq-cost", vec![Query::field("record.cost")]),
            subquestion("sq-fee", vec![Query::field("record.fee")]),
        ],
        fields: vec![("d-cost", "sq-cost", "record.cost"), ("d-fee", "sq-fee", "record.fee")],
        calls: Cell::new(0),
    };
    let judge = FixedJudge { id: "recorded-judge", support: SemanticSupport::Supported, calls: Rc::new(Cell::new(0)) };
    let fake = Fake::new(vec![search_reply("https://docs.example.test/fee"), page_reply("External record fee £55")]);
    let mut acq = acquirer(&fake, 2, 2);
    let run = temp.path().join("run");
    let mut inv = Investigation::begin(&run, config("What were the cost and fee?"), &sources).unwrap();
    let result = inv.run(&sources, &model, Some(&judge), &mut acq, None, |_| false);
    let state = inv.state();
    let child = &state.children[0];
    println!(
        "B1 result={:?} targets={:?} gaps={:?} searched={:?} fetched_rows={} calls={} urls={:?}",
        result.as_ref().map(|s| (s.finished, s.paused)),
        child.outcome.child.plan.targets,
        child.outcome.gaps,
        child.searches.iter().map(|s| s.query.field.clone()).collect::<Vec<_>>(),
        child.fetches.iter().map(|f| f.rows.len()).sum::<usize>(),
        fake.count(),
        fake.urls()
    );
    assert_eq!(child.outcome.child.plan.targets[0], Query::field("record.cost"));
    assert_eq!(child.outcome.gaps.len(), 1);
    assert!(child.outcome.gaps[0].starts_with("record.fee"));
    // Expected: one web search for the record.fee gap. Observed below.
    let searched: Vec<_> = child.searches.iter().map(|s| s.query.clone()).collect();
    assert_eq!(searched, vec![Query::field("record.fee")], "web search spent on a locally answered target");
}

/// Finding 4: a journal witness forged to quote different text at the same
/// pin must be refused by `Corrections`; the actions row test only forges
/// `previous`, which shape validation already catches.
#[test]
fn forged_correction_witness_is_refused_at_its_pin() {
    use ceek::api::{Capability, CorrectionInput, EvidenceStatement, Host, PROTOCOL_VERSION, Request};
    let temp = tempfile::tempdir().unwrap();
    let cwd = temp.path();
    let estate = two_origin_estate(&cwd.join("estate"));
    let root = cwd.join("estate").join("store");
    let cite = estate.query(&Query::field("record.cost")).unwrap().rows[0].cite.clone();
    let statement = EvidenceStatement {
        text: "Record A cost £20.".into(),
        claim: Some(Fact { subject: "record".into(), field: "record.cost".into(), value: "£20".into() }),
        claim_id: None,
        holder: None,
        witnesses: vec![cite.clone()],
    };
    let input = CorrectionInput {
        statement_index: 0,
        statement,
        corrected: "Record A cost £10.".into(),
        reason: "matches the reopened witness".into(),
        witnesses: vec![cite.clone()],
    };
    let input_path = cwd.join("correction.json");
    fs::write(&input_path, serde_json::to_vec(&input).unwrap()).unwrap();
    let journal = cwd.join("corrections.json");
    Host::new(Capability::Writer)
        .allowing(cwd)
        .dispatch(PROTOCOL_VERSION, Request::Correction { root: root.clone(), journal: journal.clone(), at: None, input: input_path })
        .unwrap();
    let read = |j: &Path| {
        Host::new(Capability::ReadOnly)
            .allowing(cwd)
            .dispatch(PROTOCOL_VERSION, Request::Corrections { root: root.clone(), journal: j.to_path_buf() })
    };
    read(&journal).unwrap();
    let mut forged: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    let fake = format!("{:x}", Sha256::digest("cost £999".as_bytes()));
    forged["entries"][0]["correction"]["witnesses"][0]["quote_hash"] = json!(fake);
    fs::write(&journal, serde_json::to_vec(&forged).unwrap()).unwrap();
    let error = read(&journal).unwrap_err();
    assert!(format!("{error:#}").contains("correction does not match its pin"), "{error:#}");
}

/// Finding 3: judge decisions are external inputs recorded in the
/// checkpoint. Replay recomputes the audit from them but cannot re-derive them.
#[test]
fn probe_forged_judge_decision_with_consistent_checksum() {
    let temp = tempfile::tempdir().unwrap();
    let estate = two_origin_estate(&temp.path().join("estate"));
    let port = Port(&estate);
    let sources = vec![LocalSource { port: &port, custody: Custody::Personal }];
    let model = AutoModel {
        subquestions: vec![subquestion("sq-cost", vec![Query::field("record.cost")])],
        fields: vec![("d-cost", "sq-cost", "record.cost")],
        calls: Cell::new(0),
    };
    let run_with = |dir: &Path, support: SemanticSupport| {
        let judge = FixedJudge { id: "recorded-judge", support, calls: Rc::new(Cell::new(0)) };
        let mut acq = Acquirer::local_only();
        let mut inv = Investigation::begin(dir, config("What did the record cost?"), &sources).unwrap();
        inv.run(&sources, &model, Some(&judge), &mut acq, None, |_| false).unwrap();
        inv.state().clone()
    };
    let honest = run_with(&temp.path().join("supported"), SemanticSupport::Supported);
    let contradicted_dir = temp.path().join("contradicted");
    let contradicted = run_with(&contradicted_dir, SemanticSupport::Contradicted);
    assert_eq!(honest.audit.as_ref().unwrap().claims[0].claim.verdict, Verdict::Passed);
    assert_eq!(contradicted.audit.as_ref().unwrap().claims[0].claim.verdict, Verdict::Failed);

    rewrite_state(&contradicted_dir, |s| {
        for decision in &mut s.decisions {
            decision.support = SemanticSupport::Supported;
        }
        s.audit = honest.audit.clone();
    });
    let inv = Investigation::resume(&contradicted_dir, &sources).unwrap();
    let outcome = inv.export(&sources, &temp.path().join("forged-judge-export"));
    println!(
        "forged judge decision: export={:?}",
        outcome.as_ref().map(|r| r.parent.claims[0].claim.verdict.clone()).map_err(|e| e.to_string())
    );
    assert_eq!(outcome.unwrap().parent.claims[0].claim.verdict, Verdict::Passed);
}
```

## The DRB checks: `drb_audit.py`

```python
"""REVIEW-audit-research: synthetic DRB-I and DRB-II adapter checks.

Run from the repository root:
    python3 -I /tmp/research-audit/scripts/drb_audit.py <repo-root>

Reuses the row tests' fixture builders, runs only the audit_* methods below.
Each method asserts the behaviour the audit observed; methods named
audit_finding_* pin a gap the audit reports, not a desired behaviour.
"""

import copy
import io
import json
import sys
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

ROOT = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(ROOT / "quality/rewrite"))

import drbone  # noqa: E402
import drbtwo  # noqa: E402
import test_drbone as t1  # noqa: E402
import test_drbtwo as t2  # noqa: E402

SENTINEL = "HOLDOUT-SENTINEL-7f3a"


def dump(report):
    return json.dumps(report, ensure_ascii=False, sort_keys=True)


class AuditDrbOne(t1.DrbOneTests):
    def audit_tie_qualifies_on_all_four_metrics(self):
        race = {task: 0.4 + i * 0.013 for i, task in enumerate(t1.DRB1_TASKS)}
        fact = t1.uniform_fact(7, 2, 1)
        ledger, inst, manifest, _, _ = self.build(
            race_candidate=race, race_current=dict(race), fact_candidate=fact, fact_current=copy.deepcopy(fact)
        )
        report = drbone.score_drb1(ledger, inst, manifest)
        cmp = report["comparison"]
        self.assertTrue(cmp["tie"])
        self.assertTrue(cmp["qualifies"])
        self.assertEqual(sorted(cmp["metrics"]), ["citation_accuracy", "coverage", "race", "unknown_rate"])
        for metric in cmp["metrics"].values():
            self.assertEqual(metric["delta"], 0)
            self.assertTrue(metric["qualifies"])

    def _one_worse(self, **kwargs):
        ledger, inst, manifest, _, _ = self.build(**kwargs)
        return drbone.score_drb1(ledger, inst, manifest)["comparison"]

    def audit_one_worse_citation_accuracy_fails_despite_better_race(self):
        fact_current = t1.uniform_fact(3, 1, 0)
        fact_candidate = copy.deepcopy(fact_current)
        fact_candidate[t1.DRB1_TASKS[4]]["unsupported"] = 2  # one more unsupported
        cmp = self._one_worse(
            race_candidate=t1.uniform_race(0.9),
            race_current=t1.uniform_race(0.4),
            fact_candidate=fact_candidate,
            fact_current=fact_current,
        )
        self.assertFalse(cmp["qualifies"])
        self.assertFalse(cmp["tie"])
        flags = {name: m["qualifies"] for name, m in cmp["metrics"].items()}
        self.assertEqual(flags, {"race": True, "citation_accuracy": False, "coverage": True, "unknown_rate": True})
        self.assertLess(cmp["metrics"]["citation_accuracy"]["delta"], 0)

    def audit_one_worse_unknown_rate_fails(self):
        fact_current = t1.uniform_fact(3, 1, 1)
        fact_candidate = copy.deepcopy(fact_current)
        fact_candidate[t1.DRB1_TASKS[0]]["unknown"] = 2
        cmp = self._one_worse(
            race_candidate=t1.uniform_race(0.5),
            race_current=t1.uniform_race(0.5),
            fact_candidate=fact_candidate,
            fact_current=fact_current,
        )
        flags = {name: m["qualifies"] for name, m in cmp["metrics"].items()}
        self.assertEqual(flags, {"race": True, "citation_accuracy": True, "coverage": True, "unknown_rate": False})
        self.assertFalse(cmp["qualifies"])

    def audit_one_worse_coverage_fails(self):
        cmp = self._one_worse(
            race_candidate=t1.uniform_race(0.5),
            race_current=t1.uniform_race(0.5),
            outcomes={("candidate", t1.DRB1_TASKS[3]): "blocked"},
        )
        flags = {name: m["qualifies"] for name, m in cmp["metrics"].items()}
        self.assertEqual(flags, {"race": True, "citation_accuracy": True, "coverage": False, "unknown_rate": True})
        self.assertFalse(cmp["qualifies"])

    def audit_smallest_race_regression_fails(self):
        race_current = t1.uniform_race(0.5)
        race_candidate = dict(race_current)
        race_candidate[t1.DRB1_TASKS[9]] = 0.5 - 1e-12
        cmp = self._one_worse(race_candidate=race_candidate, race_current=race_current)
        self.assertFalse(cmp["metrics"]["race"]["qualifies"])
        self.assertFalse(cmp["qualifies"])

    def audit_holdout_sentinels_never_reach_the_report_or_errors(self):
        query, query_digest = self.write_query(reverse=True)
        # Prompt text carries the sentinel: loaded for ID order, never echoed.
        rows = [json.loads(line) for line in query.read_text().splitlines()]
        for row in rows:
            row["prompt"] = f"{SENTINEL} prompt {row['id']}"
        payload = t1.jsonl(rows)
        query = self.write("query.subset.jsonl", payload)
        query_digest = t1.hashlib.sha256(payload.encode()).hexdigest()
        manifest = self.make_manifest(query_digest)
        records = t1.ledger_records(query_digest)
        for record in records:
            record["reference_report"] = SENTINEL
            record["conditions"]["judge"] = {"name": "judge-v1", "rubric": SENTINEL}
            record["conditions"]["settings"]["note"] = SENTINEL
        ledger = self.write("ledger.jsonl", t1.jsonl(records))
        race_scorer, fact_scorer, bars = self.write_instruments()
        race = [{"id": t, "overall_score": 0.5, "article": SENTINEL} for t in t1.DRB1_TASKS]
        fact = [{"id": t, "counts": {"supported": 1, "unsupported": 0, "unknown": 0}, "claims": SENTINEL} for t in t1.DRB1_TASKS]
        inst = {
            "query": query, "race_scorer": race_scorer, "fact_scorer": fact_scorer, "bars": bars,
            "race": {"candidate": race, "current": copy.deepcopy(race)},
            "fact": {"candidate": fact, "current": copy.deepcopy(fact)},
        }
        report = drbone.score_drb1(ledger, inst, manifest)
        self.assertNotIn(SENTINEL, dump(report))
        # Refusals: a bad score row and a broken pair name no sentinel.
        bad = copy.deepcopy(inst)
        bad["race"]["candidate"][0]["overall_score"] = 2.0
        with self.assertRaises(ValueError) as caught:
            drbone.score_drb1(ledger, bad, manifest)
        self.assertNotIn(SENTINEL, str(caught.exception))
        broken = [r for r in records if not (r["arm"] == "current" and r["task"] == t1.DRB1_TASKS[2])]
        with self.assertRaises(ValueError) as caught:
            drbone.score_drb1(self.write("broken.jsonl", t1.jsonl(broken)), inst, manifest)
        self.assertNotIn(SENTINEL, str(caught.exception))

    def audit_finding_swapped_score_files_are_accepted(self):
        """Score rows are keyed by task ID only, never by report_sha256."""
        ledger, inst, manifest, _, _ = self.build(
            race_candidate=t1.uniform_race(0.4), race_current=t1.uniform_race(0.5)
        )
        honest = drbone.score_drb1(ledger, inst, manifest)
        self.assertFalse(honest["comparison"]["qualifies"])
        inst["race"]["candidate"], inst["race"]["current"] = inst["race"]["current"], inst["race"]["candidate"]
        swapped = drbone.score_drb1(ledger, inst, manifest)
        self.assertTrue(swapped["comparison"]["qualifies"])
        # The per-task rows still carry each arm's own report digest.
        self.assertEqual(
            swapped["arms"]["candidate"]["tasks"][0]["report_sha256"],
            honest["arms"]["candidate"]["tasks"][0]["report_sha256"],
        )

    def audit_finding_unpinned_fact_scorer_changes_dr_verdict(self):
        """No digest is required for race_scorer, fact_scorer or bars."""
        ledger, inst, manifest, _, _ = self.build()
        self.assertNotIn("digests", inst)
        before = drbone.score_drb1(ledger, inst, manifest)["dr_verdict"]["p1"]
        self.write(
            "drb-score.py",
            "REFERENCE_PRIMARY = 0.1737\nREFERENCE_SECONDARY = 0.2499\nCOST_PROXY = 0.01\n"
            'BOOTSTRAP_SEED_STRING = "deep-research-t2b-bootstrap-2026-08-17"\nBOOTSTRAP_N = 10000\n',
        )
        after = drbone.score_drb1(ledger, inst, manifest)["dr_verdict"]["p1"]
        self.assertEqual((before["verdict"], after["verdict"]), ("met", "failed"))

    def audit_cli_refuses_synthetic_query_against_production_pin(self):
        """The CLI reads only the production pin; nothing on stdout on refusal."""
        ledger, inst, manifest, query, _ = self.build(
            race_candidate=t1.uniform_race(0.4), race_current=t1.uniform_race(0.5)
        )
        # CLI reads the production pin; the synthetic query cannot match it.
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = drbone.main([str(ledger), "--query", str(query), "--race-scorer", str(inst["race_scorer"]),
                                "--fact-scorer", str(inst["fact_scorer"]), "--bars", str(inst["bars"])])
        self.assertEqual(code, 2)
        self.assertEqual(out.getvalue(), "")
        self.assertIn("sha256 mismatch", err.getvalue())


class AuditDrbTwo(t2.DrbTwoTests):
    def audit_tie_qualifies(self):
        scores = {task: 40.0 + i * 1.7 for i, task in enumerate(t2.DRB2_TASKS)}
        ledger, inst, manifest, _, _ = self.build(candidate=scores, current=dict(scores))
        report = drbtwo.score_drb2(ledger, inst, manifest)
        self.assertTrue(report["tie"])
        self.assertTrue(report["qualifies"])
        self.assertEqual(report["verdict"], "met")
        self.assertEqual(report["comparison"]["paired_interval"]["lower"], 0.0)
        self.assertEqual(report["comparison"]["paired_interval"]["upper"], 0.0)

    def audit_tie_with_equal_blocked_rates_qualifies(self):
        blocked = {("candidate", t2.DRB2_TASKS[1]): "blocked", ("current", t2.DRB2_TASKS[5]): "blocked"}
        ledger, inst, manifest, _, _ = self.build(candidate=t2.uniform(50.0), current=t2.uniform(50.0), outcomes=blocked)
        report = drbtwo.score_drb2(ledger, inst, manifest)
        self.assertEqual(report["comparison"]["metrics"]["blocked_rate"]["delta"], 0.0)
        self.assertTrue(report["qualifies"])

    def audit_one_worse_total_fails_despite_lower_blocked_rate(self):
        current_scores = t2.uniform(50.0)
        candidate_scores = dict(current_scores)
        candidate_scores[t2.DRB2_TASKS[7]] = 49.999
        ledger, inst, manifest, _, _ = self.build(
            candidate=candidate_scores, current=current_scores,
            outcomes={("current", t2.DRB2_TASKS[0]): "blocked"},
        )
        report = drbtwo.score_drb2(ledger, inst, manifest)
        flags = {n: m["qualifies"] for n, m in report["comparison"]["metrics"].items()}
        self.assertEqual(flags, {"total_score": False, "blocked_rate": True})
        self.assertEqual(report["verdict"], "failed")

    def audit_one_worse_blocked_rate_fails_despite_higher_total(self):
        ledger, inst, manifest, _, _ = self.build(
            candidate=t2.uniform(60.0), current=t2.uniform(50.0),
            outcomes={("candidate", t2.DRB2_TASKS[2]): "blocked"},
        )
        report = drbtwo.score_drb2(ledger, inst, manifest)
        flags = {n: m["qualifies"] for n, m in report["comparison"]["metrics"].items()}
        self.assertEqual(flags, {"total_score": True, "blocked_rate": False})
        self.assertFalse(report["qualifies"])

    def audit_perplexity_win_never_rescues_control_loss(self):
        ledger, inst, manifest, _, _ = self.build(
            candidate=t2.uniform(50.0), current=t2.uniform(51.0), perplexity=t2.uniform(10.0),
            intervals={"perplexity": {"lower": 30.0, "upper": 50.0}},
        )
        report = drbtwo.score_drb2(ledger, inst, manifest)
        self.assertEqual(report["verdict"], "failed")
        self.assertEqual(report["competitor"]["verdict"], "met")
        self.assertFalse(report["competitor"]["used_for_comparison"])

    def audit_holdout_sentinels_never_reach_the_report_or_errors(self):
        rubric_rows = [
            {"idx": t, "content": {"task": f"{SENTINEL} task {t}", "rubric": SENTINEL, "reference": SENTINEL},
             "perplexity_report": SENTINEL}
            for t in t2.DRB2_TASKS
        ]

        def poison(records):
            for record in records:
                record["reference"] = SENTINEL
                record["conditions"]["settings"]["note"] = SENTINEL

        ledger, inst, manifest, _, _ = self.build(rubric_rows=rubric_rows, mutate_records=poison)
        for arm in ("candidate", "current"):
            for row in inst["scores"][arm]:
                row["rubric"] = SENTINEL
        report = drbtwo.score_drb2(ledger, inst, manifest)
        self.assertNotIn(SENTINEL, dump(report))
        inst["scores"]["candidate"][3]["total_score"] = float("nan")
        with self.assertRaises(ValueError) as caught:
            drbtwo.score_drb2(ledger, inst, manifest)
        self.assertNotIn(SENTINEL, str(caught.exception))

    def audit_finding_swapped_score_files_are_accepted(self):
        ledger, inst, manifest, _, _ = self.build(candidate=t2.uniform(40.0), current=t2.uniform(50.0))
        self.assertFalse(drbtwo.score_drb2(ledger, inst, manifest)["qualifies"])
        s = inst["scores"]
        s["candidate"], s["current"] = s["current"], s["candidate"]
        self.assertTrue(drbtwo.score_drb2(ledger, inst, manifest)["qualifies"])

    def audit_finding_historical_interval_is_not_compared_with_the_recomputed_one(self):
        ledger, inst, manifest, _, _ = self.build(
            candidate=t2.uniform(50.0), current=t2.uniform(45.0), perplexity=t2.uniform(40.0),
            intervals={"perplexity": {"lower": -1000.0, "upper": -999.0}},
        )
        report = drbtwo.score_drb2(ledger, inst, manifest)
        rec = report["competitor"]["paired_interval"]
        hist = report["competitor"]["historical_interval"]
        self.assertEqual((rec["lower"], rec["upper"]), (10.0, 10.0))
        self.assertEqual((hist["lower"], hist["upper"]), (-1000.0, -999.0))  # accepted, disjoint

    def audit_finding_calibration_instrument_is_optional(self):
        ledger, inst, manifest, _, _ = self.build()
        self.assertNotIn("calibration", inst)
        report = drbtwo.score_drb2(ledger, inst, manifest)
        self.assertTrue(report["provenance"]["calibration"]["valid"])
        self.assertNotIn("calibration", report["provenance"]["instruments"])


def main():
    loader = unittest.TestLoader()
    loader.testMethodPrefix = "audit_"
    suite = unittest.TestSuite()
    for case in (AuditDrbOne, AuditDrbTwo):
        suite.addTests(loader.loadTestsFromTestCase(case))
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
```

## The mutants: `mutate.py`

```python
"""Plant or restore one audit mutant in the disposable copy.

Usage: python3 -I mutate.py <copy-root> apply|restore <id>
Each mutant is an exact, unique string replacement. The original file is
saved next to this script under saved/ and restored byte-for-byte.
"""
import shutil
import sys
from pathlib import Path

INV = "rewrite/crates/ceek/src/investigate.rs"
JOURNAL = "rewrite/crates/ceek/src/api/journal.rs"
ONE = "quality/rewrite/drbone.py"
TWO = "quality/rewrite/drbtwo.py"

MUTANTS = {
    # Candidate repair for B1, not a mutant: look the gap up by target scope.
    "fix-b1": (
        INV,
        "            let gap = gaps.get(cursor.target_index).cloned();\n",
        "            let gap = {\n"
        "                let t = &targets[cursor.target_index];\n"
        "                let mut key = t.field.clone();\n"
        "                if let Some(s) = &t.subject { key.push_str(&format!(\" subject {s:?}\")); }\n"
        "                if let Some(v) = &t.value { key.push_str(&format!(\" value {v:?}\")); }\n"
        "                key.push(':');\n"
        "                gaps.iter().find(|g| g.starts_with(&key)).cloned()\n"
        "            };\n",
    ),
    "inv-debits": (
        INV,
        "    if state.acquisition_spent\n        != (AcquisitionBudget {",
        "    if false && state.acquisition_spent\n        != (AcquisitionBudget {",
    ),
    "inv-judge-identity": (
        INV,
        "                        && existing != identity\n",
        "                        && existing != identity\n                        && false\n",
    ),
    "inv-save-after-pause": (
        INV,
        "                Ok(Some(step)) => {\n                    save_checkpoint(&self.dir, &self.state)?;\n                    let finished = self.state.finished;\n                    if pause(&step) {\n",
        "                Ok(Some(step)) => {\n                    let finished = self.state.finished;\n                    if pause(&step) {\n                        return Ok(RunStatus { finished, paused: true });\n                    }\n                    save_checkpoint(&self.dir, &self.state)?;\n                    if false {\n",
    ),
    "actions-journal-verify": (
        JOURNAL,
        "        verify_recorded(store, &recorded)?;\n",
        "        let _ = verify_recorded;\n",
    ),
    "one-tie": (
        ONE,
        'qualifies = candidate >= current if requirement == "at_least" else candidate <= current',
        'qualifies = candidate > current if requirement == "at_least" else candidate <= current',
    ),
    "one-unknown-direction": (
        ONE,
        '            summaries["current"]["unknown_rate"],\n            "at_most",',
        '            summaries["current"]["unknown_rate"],\n            "at_least",',
    ),
    "two-blocked-direction": (
        TWO,
        '            arms[candidate]["blocked_rate"], arms[opponent]["blocked_rate"], "at_most"',
        '            arms[candidate]["blocked_rate"], arms[opponent]["blocked_rate"], "at_least"',
    ),
    "two-echo-rows": (
        TWO,
        "    if isinstance(source, Mapping):\n        return _rows_from_value(source, label), {\"rows\": True}\n    if isinstance(source, (str, bytes)) or source is None:\n        raise InstrumentError(f\"missing score input {label}\")\n    try:\n        rows = list(source)\n    except TypeError:\n        raise InstrumentError(f\"missing score input {label}\") from None\n    return rows, {\"rows\": True}\n",
        "    if isinstance(source, Mapping):\n        return _rows_from_value(source, label), {\"rows\": True}\n    if isinstance(source, (str, bytes)) or source is None:\n        raise InstrumentError(f\"missing score input {label}\")\n    try:\n        rows = list(source)\n    except TypeError:\n        raise InstrumentError(f\"missing score input {label}\") from None\n    return rows, {\"rows\": True, \"first\": dict(rows[0])}\n",
    ),
}


def main():
    root = Path(sys.argv[1]).resolve()
    action, name = sys.argv[2], sys.argv[3]
    rel, old, new = MUTANTS[name]
    path = root / rel
    saved = Path(__file__).resolve().parent / "saved" / name
    if action == "apply":
        text = path.read_text(encoding="utf-8")
        if text.count(old) != 1:
            raise SystemExit(f"{name}: expected one match, found {text.count(old)}")
        saved.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, saved)
        path.write_text(text.replace(old, new), encoding="utf-8")
        print(f"applied {name} to {rel}")
    elif action == "restore":
        shutil.copyfile(saved, path)
        print(f"restored {rel}")
    else:
        raise SystemExit("action must be apply or restore")


if __name__ == "__main__":
    main()
```

## The B1 re-verification mutants: `mutate_b1.py`

```python
"""Plant or restore a mutant against the B1 repair (fcd80b7) in a disposable copy.

Usage: python3 -I mutate_b1.py <copy-root> apply|restore <id>
Same mechanics as mutate.py: one exact, unique replacement; the original is
saved under saved/ and restored byte-for-byte.
"""
import shutil
import sys
from pathlib import Path

INV = "rewrite/crates/ceek/src/investigate.rs"

MUTANTS = {
    # Undo the repair: the cursor looks the gap up by position again.
    "b1-positional": (
        INV,
        "                || !searchable_gap(&targets[cursor.target_index], &gaps);\n",
        "                || gaps.get(cursor.target_index).is_none();\n",
    ),
    # Drop the new replay guard on a committed search without a gap.
    "b1-replay-guard": (
        INV,
        "            if !searchable_gap(target, &child.outcome.gaps) {\n",
        "            if false && !searchable_gap(target, &child.outcome.gaps) {\n",
    ),
}


def main():
    root = Path(sys.argv[1]).resolve()
    action, name = sys.argv[2], sys.argv[3]
    rel, old, new = MUTANTS[name]
    path = root / rel
    saved = Path(__file__).resolve().parent / "saved" / name
    if action == "apply":
        text = path.read_text(encoding="utf-8")
        if text.count(old) != 1:
            raise SystemExit(f"{name}: expected one match, found {text.count(old)}")
        saved.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, saved)
        path.write_text(text.replace(old, new), encoding="utf-8")
        print(f"applied {name} to {rel}")
    elif action == "restore":
        shutil.copyfile(saved, path)
        print(f"restored {rel}")
    else:
        raise SystemExit("action must be apply or restore")


if __name__ == "__main__":
    main()
```
