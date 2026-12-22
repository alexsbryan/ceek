# Integrity of the four strict DRB entry points before flight

Row `REVIEW-audit-integrity`. This audit drives all four strict entry points
named in [PATH.md's DRB contract](../../quality/rewrite/PATH.md#drb-contract)
together, from synthetic fixtures built here and not taken from the row tests:

- `drb_inputs.load_frozen_tasks`
- `drb_pairs.pair_frozen_runs`
- `drbone.score_frozen_drb1`
- `drbtwo.score_frozen_drb2`

It reproduces the original swap failures from
[research.md](research.md) finding 6 and [holdout.md](holdout.md) finding 1
through the rehearsal APIs. It then shows that the strict path refuses each
of them before any qualifying comparison. It plants missing hash checks and
a reversed unknown-rate comparison in disposable copies.

No real benchmark input, scorer, judge, model or network was used. **No case
credit, scoring credit or parity credit follows from anything here.** Only
this file was changed.

**Verdict: no bypass found.** When flight calls the four entry points on the
same bytes, in the order given in
[Strict calls required of flight](#strict-calls-required-of-flight), the
strict path refused every poisoned flight and accepted both valid flights.
The accepted metrics equal an independent recomputation. Seven findings
remain, and none of them blocks `flight`:

- Finding 1 is a composition rule that flight must follow: the scorers alone
  cannot detect a ledger relabelled consistently with its score rows.
- Findings 2–4 and 6 are small repairs for the `drbone` and `drbtwo`
  owners. Finding 3 is the most important of them. Flight's text-only error
  rule (holdout requirement 2) covers it in the meantime.
- Findings 5 and 7 are flight duties.

Paths in this file start at the repository root.

## Commands run and what they showed

All commands were run from the repository root at
`042ffabe1a39688575e608c87f8116db3b25526c` (`042ffab`, "eutropia: drb2-guard
done") on 2026-12-22, with Python 3.15.2. The four scripts are reproduced
verbatim at the end of this file. `T` is any fresh directory outside the
tree.

```sh
T=$(mktemp -d)
awk -v open='```python integrity-probe' '$0 == open {f=1; next} /^```$/ {f=0} f' rewrite/audits/integrity.md > "$T/probe.py"
awk -v open='```python integrity-frames' '$0 == open {f=1; next} /^```$/ {f=0} f' rewrite/audits/integrity.md > "$T/frames.py"
awk -v open='```python integrity-plant' '$0 == open {f=1; next} /^```$/ {f=0} f' rewrite/audits/integrity.md > "$T/plant.py"
awk -v open='```python integrity-mutants' '$0 == open {f=1; next} /^```$/ {f=0} f' rewrite/audits/integrity.md > "$T/mutants.py"
python3 -m unittest discover -s quality/rewrite
python3 -m unittest discover -s quality/rewrite -p 'test_drb*.py'
python3 -I "$T/probe.py" quality/rewrite
python3 -I "$T/frames.py" quality/rewrite
python3 -I "$T/mutants.py" "$PWD" "$T/work"
awk '/^```python holdout-probe$/{f=1;next} /^```$/{f=0} f' rewrite/audits/holdout.md > "$T/holdout-probe.py"
python3 -I "$T/holdout-probe.py" quality/rewrite
awk 'NR>939 && NR<1234' rewrite/audits/research.md > "$T/drb_audit.py"   # the drb_audit.py block
python3 -I "$T/drb_audit.py" "$PWD"
```

| Command | Result |
| --- | --- |
| `unittest discover -s quality/rewrite` | `Ran 100 tests`, `OK`. The original rehearsal and row tests pass unchanged. |
| `unittest … -p 'test_drb*.py'` | `Ran 83 tests`, `OK`. Run one file at a time, they are `test_drb_inputs.py` 21, `test_drb_pairs.py` 28, `test_drbone.py` 17 and `test_drbtwo.py` 17, all `OK`. |
| `probe.py quality/rewrite` | 128 `ok` lines, `all expectations held`, exit 0. It writes only into a fresh `mktemp` root, which it prints. |
| `frames.py quality/rewrite` | Shows which frames of a strict scorer refusal still hold canaries (finding 3). |
| `mutants.py` | Six plants, each in its own fresh copy of `quality/rewrite`. **Each plant is caught by its owner's row test and by the probe** (table below). The finding-3 repair candidate passes all four DRB test files and clears the frames. |
| research `drb_audit.py` (SHA-256 prefix `dbc10ec6009e`, as recorded there) | `Ran 18 tests`, `OK`. The rehearsal APIs `score_drb1` and `score_drb2` still flip on swapped score files and still accept unpinned scorers, a disjoint interval and a missing calibration. The rows kept that old API on purpose. Only the strict path refuses. |
| holdout probe | Six `ok` lines, then four `FAIL` lines and a stop at `drb1 line 10 contains a duplicate key`. This is expected. Each failure is an assertion of a defect that has since been fixed: holdout finding 2 (exception context), finding 4 (U+2028) and finding 5 (duplicate keys, which now refuse the probe's own fixture). |

## The synthetic flights

The probe builds everything itself under one `mktemp` root. It never calls
the modules' metric code to work out an expected value.

- **DRB-I, ten pinned tasks** `56 … 95`. The query file is written in reverse
  order, with CRLF line ends and raw U+2028 and U+0085 inside every prompt.
  Each `topic` holds a canary. The synthetic manifest carries the file's own
  digest, because the registered query file is absent
  ([inputs.md](inputs.md)). The same file is also offered under the
  production pin, which refuses it.
- **DRB-II, eight pinned draws** `4, 96, 126, 112, 98, 114, 70, 128`, plus the
  unselected records `1, 2, 3, 200`. Every record carries rubric, reference,
  competitor and judge canaries.
- **Arms and identities.** There are three fake binary digests: candidate,
  current, and the Perplexity source artifact. Each (arm, task) has its own
  `run_id` and its own report file, hashed at the time it is written. The
  probe builds the `expected` index from those digests, separately from the
  ledger. Ledger records carry canaries in `conditions.judge`,
  `conditions.settings`, `reference` and `draft_text`. Budgets and costs use
  only the trial vocabulary.
- **Instruments.** These are synthetic `score_race.py`, `drb-score.py`,
  `bars.json`, `drb2-score.py` and `calibration.json` files, each pinned by
  the digest of its exact bytes. Score rows carry `id`, `arm`, `run_id` and
  `report_sha256`, plus a canary in an extra field.
- **Independent checks.** The probe recomputes four values per arm from the
  fixture inputs: DRB-I mean RACE, pooled citation accuracy, coverage and
  unknown rate; and DRB-II mean TotalScore and blocked rate. It also
  recomputes the Perplexity paired bootstrap from the definition in the
  `drbtwo` docstring. The report must equal these values exactly.

## Valid controls, one per suite

| Suite | What ran | Observed |
| --- | --- | --- |
| DRB-I | `load_frozen_tasks`, `pair_frozen_runs`, `score_frozen_drb1` | The ten IDs come back in pinned order, with the separators kept inside the prompts. The pairing is complete and equals the scorer's `pairing`. All four unrounded metrics equal the recomputation, and the flight qualifies. Every task row carries the graded report digest. No canary appears in any output. No file was written. A tie qualifies. One extra unknown claim fails `unknown_rate` alone. |
| DRB-II | `load_frozen_tasks`, `pair_frozen_runs`, `score_frozen_drb2` | The eight draws come back in pinned order. The pairing is complete, with a separate Perplexity entry. Means and blocked rates, including one blocked control draw, equal the recomputation, and the verdict is `met`. The Perplexity interval equals the independent bootstrap and is reported with `used_for_comparison = false`. No canary appears in any output. No file was written. |

## Poisoned flights: original failures and strict refusals

"Rehearsal" means the original API, reproducing the original audit's
failure. "Strict" is the refusal seen through the strict entry point. No
strict refusal message, `__context__` or `__cause__` contained a canary.

| Poison | Rehearsal | Strict |
| --- | --- | --- |
| DRB-I RACE files swapped (0.40 against 0.50) | `score_drb1` qualifies | `score_frozen_drb1`: `race.candidate task 56 arm does not match the expected arm` |
| DRB-I FACT files swapped (5/4 against 8/1) | `score_drb1` qualifies | refused, `arm does not match` |
| DRB-II TotalScore files swapped (40+i against 50+i) | `score_drb2` is `met` | `score_frozen_drb2`: refused, `arm does not match` |
| Perplexity scores given as the control | not reproduced | refused, `arm does not match` |
| Rows exchanged between two tasks, both suites | not reproduced | refused, `… does not match the validated ledger` |
| Unbound row (no `run_id`, or no `report_sha256`) | not reproduced | refused, `… must be a nonempty string` or `… must be 64 lowercase hexadecimal digits` |
| FACT row graded a stale draft of task 69 | not reproduced | refused, `report_sha256 does not match the validated ledger` |
| Per-task run identities swapped on task 69 | `pair_runs` complete | `pair_frozen_runs`: `run identity does not match frozen binding` |
| Every arm label exchanged | `pair_runs` complete | refused, `binary digest does not match frozen binding` |
| Binaries swapped on DRB-I task 78 | `pair_runs` complete | refused, `binary digest` |
| Arms exchanged on DRB-II draw 98; Perplexity record with the control binary | not reproduced | refused, `binary digest does not match frozen binding` |
| Ledger report differs from the supervisor index | not reproduced | refused, `report digest does not match frozen binding` |
| Ledger record with no frozen identity | not reproduced | refused, `has no frozen binding` |
| `usd` cost key | not reproduced | refused, `outside the allowed vocabulary` |
| Scorer or bars without a pin (each of three) | research `drb_audit.py` passes | `instrument … requires a pinned sha256 digest` |
| `COST_PROXY` 1.45 → 0.01, or bars changed, under the old pin | research `drb_audit.py` passes | `fact_scorer sha256 mismatch`, `bars sha256 mismatch` |
| Missing scorer file | not reproduced | `missing instrument file: fact_scorer` |
| Calibration file absent, `valid: false`, or from another run, with true ledger flags | research `drb_audit.py` passes | `missing instrument: calibration`, `calibration is not valid`, `does not match ledger calibration` |
| Perplexity interval `[-1000, -999]`, or two recorded units off | research `drb_audit.py` passes | `does not match recomputed paired interval` |
| DRB-I query under the production pin; wrong or missing predeclared digest | not reproduced | `query_sha256 mismatch`, `input sha256 mismatch`, `input_sha256 must be …` |
| DRB-II task 96 edited; invalid UTF-8 among canaried rubrics | holdout finding 3 | `input sha256 mismatch`; `not valid UTF-8`, with no canary in the frames |
| Duplicate `prompt` key; duplicate ledger key; `NaN` or `1e400` in a ledger; NaN TotalScore | holdout finding 5 | refused, `duplicate key` or `non-finite` |
| DRB-I query edited between hash and parse | not reproduced | refused: `load_tasks` checks the registered pin again |

A one-place Perplexity interval passed, as documented. That is half a unit
of the recorded place, so recorded precision cannot hide a two-unit error.

## The planted mutants

Each plant is one exact replacement in a fresh copy (`plant.py`). The
repository was only read.

| Plant | Owner's row test | Probe |
| --- | --- | --- |
| `inputs-hash`: `load_frozen_tasks` skips the `input_sha256` compare | `test_drb_inputs.py` **2 failures**, including `test_load_frozen_tasks_refuses_edited_drb2_task_or_unselected_rubric` | 2 FAIL: wrong DRB-I digest and edited DRB-II task accepted |
| `pairs-binary`: `pair_frozen_runs` skips the `binary_sha256` compare | `test_drb_pairs.py` **2 failures** (`…_report_and_binary_swaps`, `…_perplexity_binding_swaps`) | 4 FAIL. The binary swap and the Perplexity source swap are accepted with `qualifies=True`. Full arm relabels are still refused, by run identity instead. |
| `drb1-pins`: no scorer or bars pin required | `test_drbone.py` **4 failures** (`test_frozen_valid_control_binds_rows_and_requires_all_digests`) | 3 FAIL: each missing pin accepted |
| `drb1-report`: score rows skip the `report_sha256` compare | `test_drbone.py` **3 failures** (stale run; wrong-task digest for RACE and FACT) | 1 FAIL: the stale FACT row is accepted |
| `drb2-hash`: `drbtwo` instruments are read without a digest compare | `test_drbtwo.py` **2 failures, 1 error** | 1 FAIL: the edited task file is accepted |
| `unknown-reversed`: DRB-I `unknown_rate` is required `at_least` | `test_drbone.py` **1 failure** (`test_frozen_independently_worsens_each_metric_and_ties_pass`) | 1 FAIL: a worse unknown rate qualifies |
| `fix-3` (repair candidate, not a mutant) | all four DRB test files `OK` | Only the two finding-3 lines fail, because the leak they assert is gone |

Research finding 10 (no row test makes a single DRB-I metric worse) is now
covered. The `unknown-reversed` plant is the same mutant as research mutant
6, and this time it is caught.

## Findings

1. **The scorers bind score rows to the ledger they are given, not to the
   frozen plan** (non-blocking; a call rule for `flight`).
   `score_frozen_drb1` and `score_frozen_drb2` take no `expected` index, and
   PATH.md fixes their signatures. Take the honest DRB-I loss, exchange every
   arm label in the ledger, and relabel the score rows to match. The strict
   scorer accepts the result, and it **qualifies**. `pair_frozen_runs`
   refuses the same ledger. Pairing the honest ledger and then grading the
   relabelled one also flips the verdict. Only the composition is strict, so
   flight must pair and score **the same ledger bytes**. Calls 3, 5 and 6
   below require that.
2. **The DRB-II scorer's task file is not tied to the product's input**
   (non-blocking; route to the `drbtwo` owner). `_score_drb2` hashes
   `tasks_and_rubrics`, then reads the file a second time through
   `load_tasks`, which checks no digest for DRB-II. The probe edits the file
   between the two reads, standing in for a concurrent writer. The scorer
   accepts it, and `provenance.rubrics_sha256` names the old bytes. The
   scorer also never compares that digest with the ledger's `input_sha256`.
   A different task file, pinned under its own digest, is accepted.
   Scores do not change, because the scorer reads only IDs from this file.
   The provenance can still name bytes the product never saw. DRB-I is safe:
   its second read is checked again against the registered pin. The smallest
   correction is to call
   `load_frozen_tasks(SUITE, path, manifest, input_sha256=actual)` and
   require `actual` to equal the single ledger `input_sha256`. Until then,
   flight checks the digest itself (call 6).
3. **Scorer refusals keep grading text in their traceback frames**
   (non-blocking for `flight`, which must keep only `str(error)`; route the
   repair to the `drbone` and `drbtwo` owners). PATH.md item 4 says "Retain
   only a safe refusal description on error." The messages and exception
   chains are clean. The frames are not:
   - In `drbone`, `_score_drb1`, `_frozen_race_rows` and `_row_binding` hold
     the score rows' extra text (32, 10 and 1 canaries).
   - In `drbtwo`, `_score_drb2` holds the whole tasks-and-rubrics file,
     including the competitor and rubric text of **unselected** records
     (`CANARY-COMP-1`; 57 canaries).

   This is holdout finding 2 again, one layer up. Refusals from
   `load_frozen_tasks` and `pair_frozen_runs` are clean. The repair
   candidate `fix-3` wraps both public strict entry points the way
   `pair_frozen_runs` does: catch, keep the message, drop references and
   raise outside the handler, keeping `PairingError.report`. All four DRB
   test files pass with it, and `frames.py` then finds no canary in either
   module's frames.
4. **The calibration and bars JSON accept duplicate keys** (non-blocking;
   `drbtwo` and `drbone` owners). A calibration file containing
   `"valid": false, "valid": true` is accepted, and the last value wins.
   Both files are pinned by digest, so only a supervisor-pinned file can
   carry this. The smallest correction is to pass the existing
   `_reject_duplicate_keys` hook in `_load_json_object`.
5. **dr-verdict P1 cannot be judged on the strict path** (non-blocking;
   `flight`, and the director if P1 is wanted). P1 reads only a `usd` cost.
   `pair_frozen_runs` refuses `usd` because the trial vocabulary uses
   `spend`, so under trial costs P1 is always `never-ran` and dr-verdict
   cannot be `met`. The scorer names this; nothing is substituted. The four
   parity metrics in DONE.md do not use dr-verdict. `score_frozen_drb1`
   pairs with the rehearsal vocabulary and still accepts `usd`. That is
   harmless when flight runs `pair_frozen_runs` first. Flight must report P1
   as `never-ran` and never relabel `spend` as `usd`.
6. **A control interval is shown but never reproduced** (non-blocking;
   `drbtwo` owner). `intervals.current = [-1000, -999]` is accepted and
   reported as `historical_interval`. DONE.md requires only the Perplexity
   interval. Flight should pass no current interval. Otherwise the scorer
   should either refuse one or reproduce it.
7. **Score rows carry no grading identity** (non-blocking; `flight`).
   Score rows that name another judge are graded, because extra fields are
   ignored. The binding proves which report was graded, not who graded it.
   PATH.md lets a newly authorized judge regrade unchanged reports, so flight
   must keep the judge, the calibration and the score-file digest for each
   grading run in its supervisor index. It must pass a scorer only the score
   files of the grading identity that the report names.

The earlier findings now stand as follows.

- **Research:** findings 6, 7, 9 and 10 are closed on the strict path.
  Finding 8 is closed for Perplexity. The rehearsal APIs still show all of
  them, by design.
- **Holdout:** findings 1, 3, 4, 5 and 6 are closed on the strict path.
  Finding 2 is closed in `drb_inputs`, but returns in the scorers as finding
  3 above.

## Strict calls required of flight

Only this sequence was shown strict. Each step's refusal ends the flight or
the resumed check. Flight keeps only `str(error)` and never retries with
another file.

1. **Inputs, before either arm.** Take the digest from an independent
   source. For DRB-I that is the registered `query_sha256` in
   `quality/rewrite/acceptance.toml`. For DRB-II it is the separately
   supplied file digest. Call
   `load_frozen_tasks(suite, path, "quality/rewrite/acceptance.toml",
   input_sha256=digest)` and pass only its `(id, prompt)` pairs onward. Use
   the production pin, never a synthetic manifest.
2. **Freeze the plan.** Before either arm runs, record
   `expected[(arm, task)] = {run_id, binary_sha256, input_sha256: digest,
   conditions}`, with `binary_sha256` taken from the actual binaries and from
   the Perplexity source artifact. At report admission, add `report_sha256`
   from the actual bytes. Keep this index outside the ledger and outside
   every candidate root.
3. **Pair one snapshot.** Read the ledger bytes once, record their SHA-256,
   and write a private read-only snapshot. Call
   `pair_frozen_runs(suite, snapshot, manifest, expected=expected)`.
4. **Grade the indexed bytes.** Give the judge only report bytes whose
   digest equals `expected[...]["report_sha256"]`. Write each RACE, FACT or
   TotalScore row with the task `id`, `arm`, `run_id` and `report_sha256`
   from that call. Record the grading identity with the digest of each
   score file (finding 7).
5. **Score the same snapshot.**
   - DRB-I: `score_frozen_drb1(snapshot, instruments, manifest)`, with
     `digests` for `query`, `race_scorer`, `fact_scorer` and `bars` taken
     from the registered `drb/SHA256SUMS`.
   - DRB-II: `score_frozen_drb2(snapshot, instruments, manifest)`, with
     `digests` for `tasks_and_rubrics` (equal to the step 1 digest), `scorer`
     and `calibration`, and `intervals` holding only `perplexity`.
6. **Recheck before admitting a result.** Check all of the following:
   - the snapshot still hashes to the recorded digest;
   - `report["pairing"] == pairing`;
   - every task row's `report_sha256` equals `expected`;
   - for DRB-II, `report["provenance"]["rubrics_sha256"] == digest`
     (finding 2).

   Report P1 as the scorer states it (finding 5).
7. **Resume and certification.** Repeat steps 1, 3, 5 and 6 against the
   actual artifacts. Never fall back to `load_tasks`, `pair_runs`,
   `score_drb1` or `score_drb2`.

## Not done in this audit

- `flight.py` does not exist yet. The call sequence above is a requirement
  that has not been demonstrated.
- No registered query, DRB-II task file, historical scorer or judge was
  read. The DRB-I production pin was exercised only as a refusal. The
  Perplexity bootstrap was checked against the `drbtwo` docstring's
  definition, not against the historical `drb2-score.py`.
- The concurrent edits in finding 2 and in the DRB-I control were simulated
  by wrapping `load_tasks` inside the probe process, not by a real second
  writer.
- The repairs for findings 2–4 and 6 belong to the owners of `drbone.py` and
  `drbtwo.py`. This row may not change those files.

## Line delta

Source: 0 lines. Tests: 0 lines. This file is new; the commit body records
its line count. The four scripts below are part of this file.

## Probe

Takes the directory holding the four modules and `acceptance.toml`.

```python integrity-probe
"""Integrity probe: drive all four strict DRB entry points end to end.

Usage: python3 -I probe.py <dir holding drb_inputs.py, drb_pairs.py,
drbone.py, drbtwo.py and acceptance.toml>

Builds its own synthetic ten-task DRB-I and eight-draw DRB-II flights in a
fresh temporary root, recomputes every expected metric without calling the
modules' math, then runs one valid flight and the poisoned variants per
suite.  Prints one line per expectation and exits 1 on any FAIL.
"""
import copy
import hashlib
import json
import random
import re
import sys
import tempfile
import traceback
from pathlib import Path

MOD = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(MOD))
import drb_inputs  # noqa: E402
import drb_pairs  # noqa: E402
import drbone  # noqa: E402
import drbtwo  # noqa: E402

CANARY = re.compile(r"CANARY-[A-Z]+-[0-9A-Z]+")
ROOT = Path(tempfile.mkdtemp(prefix="integrity-"))
FAILS = []


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def line(status, name, detail=""):
    print(f"{status:7} {name}" + (f" -- {detail}" if detail else ""))
    if status == "FAIL":
        FAILS.append(name)


def check(name, condition, detail=""):
    line("ok" if condition else "FAIL", name, "" if condition else detail)


def dump(value) -> str:
    return json.dumps(value, sort_keys=True, ensure_ascii=False)


def frames_leak(error) -> bool:
    text = "".join(traceback.TracebackException.from_exception(error, capture_locals=True).format())
    return CANARY.search(text) is not None


def chain_leak(error) -> bool:
    seen = error
    while seen is not None:
        if CANARY.search(str(seen)):
            return True
        for attr in ("doc", "object"):
            if CANARY.search(str(getattr(seen, attr, ""))):
                return True
        seen = seen.__context__ or seen.__cause__
    return False


def refused(name, fn, needle):
    """``fn`` must raise ValueError naming ``needle`` and no canary."""
    try:
        value = fn()
    except ValueError as error:
        message = str(error)
        check(f"{name}: refused", needle in message, f"message {message!r}")
        check(f"{name}: message and chain carry no canary", not chain_leak(error))
        return error
    line("FAIL", f"{name}: refused", f"accepted, qualifies={qualifies_of(value)}")
    return None


def qualifies_of(report):
    if isinstance(report, dict):
        if "comparison" in report and isinstance(report["comparison"], dict):
            return report["comparison"].get("qualifies")
        return report.get("complete")
    return None


def write(rel: str, data) -> Path:
    path = ROOT / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    if isinstance(data, str):
        data = data.encode("utf-8")
    path.write_bytes(data)
    return path


def jsonl(rows) -> str:
    return "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows)


def listing():
    return sorted(str(p.relative_to(ROOT)) for p in ROOT.rglob("*"))


# ------------------------------------------------------------------ fixtures
TASKS1 = [56, 58, 59, 62, 65, 69, 78, 83, 90, 95]
TASKS2 = [4, 96, 126, 112, 98, 114, 70, 128]
BUDGETS = {"searches": 12, "fetches": 40, "rounds": 3, "tokens": 120000, "wall_s": 900, "spend": 1.5}
COST = {"searches": 9, "fetches": 31, "rounds": 3, "tokens": 64000, "wall_s": 610, "spend": 0.7}
JUDGE = {"name": "synthetic-judge-v1", "note": "CANARY-JUDGE-1"}
SETTINGS = {"temperature": 0, "seed": 7, "note": "CANARY-SET-1"}
BIN = {
    "candidate": sha(b"fake candidate binary"),
    "current": sha(b"fake current binary"),
    "perplexity": sha(b"frozen perplexity source artifact"),
}


def conditions():
    return {"budgets": dict(BUDGETS), "judge": dict(JUDGE), "settings": dict(SETTINGS)}


def report_digest(suite, arm, task, version="final"):
    data = f"{suite} {arm} task {task} {version} report body".encode()
    write(f"{suite}/reports/{arm}-{task}-{version}.md", data)
    return sha(data)


def make_records(suite, arms, tasks, input_sha, outcomes, cost=COST, calibration=None):
    records, expected = [], {}
    for arm in arms:
        for task in tasks:
            digest = report_digest(suite, arm, task)
            record = {
                "suite": suite, "task": task, "arm": arm, "run_id": f"{arm}-{task}",
                "status": "final", "audited": True, "report_sha256": digest,
                "outcome": outcomes.get((arm, task), "ok"), "input_sha256": input_sha,
                "conditions": conditions(), "cost": dict(cost), "binary_sha256": BIN[arm],
                "reference": f"CANARY-REF-{task}", "draft_text": f"CANARY-DRAFT-{task}",
            }
            if calibration is not None:
                record["calibration"] = copy.deepcopy(calibration)
            records.append(record)
            expected[(arm, task)] = {
                "run_id": record["run_id"], "binary_sha256": BIN[arm], "input_sha256": input_sha,
                "conditions": conditions(), "report_sha256": digest,
            }
    return records, expected


def drb1_query():
    rows = [
        {"id": t, "topic": f"CANARY-TOPIC-{t}", "language": "en",
         "prompt": f"Synthetic DRB-I prompt {t}\u2028second line\u0085third"}
        for t in reversed(TASKS1)
    ]
    data = jsonl(rows).replace("\n", "\r\n").encode("utf-8")
    path = write("drb1/query.subset.jsonl", data)
    return path, sha(data)


def drb1_instruments(cost_proxy=1.45):
    race = write("drb1/score_race.py", f"SUBSET_IDS = {TASKS1!r}\n")
    fact = write(
        "drb1/drb-score.py",
        "REFERENCE_PRIMARY = 0.1737\nREFERENCE_SECONDARY = 0.2499\n"
        f"COST_PROXY = {cost_proxy}\nBOOTSTRAP_SEED_STRING = \"integrity-audit-seed\"\nBOOTSTRAP_N = 500\n",
    )
    bars = write("drb1/bars.json", '{"synthetic": true}\n')
    return race, fact, bars


def drb1_scores(records, race, fact):
    rows_race, rows_fact = {}, {}
    for arm in ("candidate", "current"):
        by_task = {r["task"]: r for r in records if r["arm"] == arm}
        rows_race[arm] = [
            {"id": t, "arm": arm, "run_id": by_task[t]["run_id"], "report_sha256": by_task[t]["report_sha256"],
             "overall_score": race[arm][t], "article": f"CANARY-DRAFT-{t}"}
            for t in TASKS1
        ]
        rows_fact[arm] = [
            {"id": t, "arm": arm, "run_id": by_task[t]["run_id"], "report_sha256": by_task[t]["report_sha256"],
             "counts": dict(zip(("supported", "unsupported", "unknown"), fact[arm][t])),
             "claims": f"CANARY-RUB-{t}"}
            for t in TASKS1
        ]
    return rows_race, rows_fact


class Drb1:
    """One synthetic DRB-I flight written to disk."""

    def __init__(self, tag, race, fact, outcomes=None):
        self.query, self.query_sha = drb1_query()
        self.manifest = {"case": {"drb1": {"tasks": list(TASKS1), "query_sha256": self.query_sha}}}
        self.records, self.expected = make_records("drb1", ("candidate", "current"), TASKS1,
                                                   self.query_sha, outcomes or {})
        self.race_scorer, self.fact_scorer, self.bars = drb1_instruments()
        self.race_rows, self.fact_rows = drb1_scores(self.records, race, fact)
        self.tag = tag
        self.write()

    def write(self):
        self.ledger = write(f"drb1/{self.tag}/ledger.jsonl", jsonl(self.records))
        self.files = {}
        for kind, rows in (("race", self.race_rows), ("fact", self.fact_rows)):
            for arm in rows:
                self.files[(kind, arm)] = write(f"drb1/{self.tag}/{kind}-{arm}.jsonl", jsonl(rows[arm]))

    def instruments(self, digests=True, swap=None):
        inst = {
            "query": self.query, "race_scorer": self.race_scorer, "fact_scorer": self.fact_scorer,
            "bars": self.bars,
            "race": {arm: self.files[("race", arm)] for arm in ("candidate", "current")},
            "fact": {arm: self.files[("fact", arm)] for arm in ("candidate", "current")},
        }
        if swap:
            inst[swap]["candidate"], inst[swap]["current"] = inst[swap]["current"], inst[swap]["candidate"]
        if digests:
            inst["digests"] = {
                "query": self.query_sha,
                "race_scorer": sha(self.race_scorer.read_bytes()),
                "fact_scorer": sha(self.fact_scorer.read_bytes()),
                "bars": sha(self.bars.read_bytes()),
            }
        return inst

    def strict(self, inst=None, ledger=None):
        tasks = drb_inputs.load_frozen_tasks("drb1", self.query, self.manifest, input_sha256=self.query_sha)
        pairing = drb_pairs.pair_frozen_runs("drb1", ledger or self.ledger, self.manifest, expected=self.expected)
        report = drbone.score_frozen_drb1(ledger or self.ledger, inst or self.instruments(), self.manifest)
        return tasks, pairing, report


def expected_drb1(race, fact, outcomes=None):
    """Independent recomputation of the four DRB-I metrics per arm."""
    outcomes = outcomes or {}
    out = {}
    for arm in ("candidate", "current"):
        s = sum(fact[arm][t][0] for t in TASKS1)
        u = sum(fact[arm][t][1] for t in TASKS1)
        k = sum(fact[arm][t][2] for t in TASKS1)
        out[arm] = {
            "race": sum(race[arm][t] for t in TASKS1) / len(TASKS1),
            "citation_accuracy": s / (s + u),
            "coverage": sum(outcomes.get((arm, t), "ok") != "blocked" for t in TASKS1) / len(TASKS1),
            "unknown_rate": k / (s + u + k),
        }
    c, r = out["candidate"], out["current"]
    qualifies = (c["race"] >= r["race"] and c["citation_accuracy"] >= r["citation_accuracy"]
                 and c["coverage"] >= r["coverage"] and c["unknown_rate"] <= r["unknown_rate"])
    return out, qualifies


def uniform(value, tasks):
    return {t: value for t in tasks}


# DRB-II -------------------------------------------------------------------
SEED2 = "integrity-audit-drb2-seed"
N2 = 400
LEVEL2 = 0.95


def drb2_rubrics(edit=None):
    rows = []
    for idx in [1, 2, 3] + list(reversed(TASKS2)) + [200]:
        task = f"Synthetic DRB-II draw {idx} task text"
        if edit == idx:
            task += " (edited)"
        rows.append({
            "idx": idx,
            "content": {"task": task, "rubric": f"CANARY-RUB-{idx}", "reference_answer": f"CANARY-REF-{idx}"},
            "perplexity_report": f"CANARY-COMP-{idx}", "judge": f"CANARY-JUDGE-{idx}",
        })
    return jsonl(rows).encode("utf-8")


def independent_interval(differences, n=N2, seed_string=SEED2, level=LEVEL2):
    """The docstring's historical paired bootstrap, written from its definition."""
    rng = random.Random(int(hashlib.sha256(seed_string.encode()).hexdigest()[:8], 16))
    means = sorted(sum(differences[rng.randrange(len(differences))] for _ in differences) / len(differences)
                   for _ in range(n))
    alpha = (1 - level) / 2
    return means[int(alpha * n)], means[int((1 - alpha) * n) - 1]


class Drb2:
    def __init__(self, tag, totals, outcomes=None, perplexity=True):
        data = drb2_rubrics()
        self.rubrics = write(f"drb2/{tag}/tasks_and_rubrics.jsonl", data)
        self.input_sha = sha(data)
        self.manifest = {"case": {"drb2": {"tasks": list(TASKS2)}}}
        cal_bytes = json.dumps({"valid": True, "judge": JUDGE, "sha256": sha(b"calibration run 1")}).encode()
        self.calibration_file = write(f"drb2/{tag}/calibration.json", cal_bytes)
        self.calibration = json.loads(cal_bytes)
        arms = ("candidate", "current", "perplexity") if perplexity else ("candidate", "current")
        self.records, self.expected = make_records("drb2", arms, TASKS2, self.input_sha, outcomes or {},
                                                   calibration=self.calibration)
        self.scorer = write(
            f"drb2/{tag}/drb2-score.py",
            f"SELECTED_IDS = {TASKS2!r}\nBOOTSTRAP_N = {N2}\nBOOTSTRAP_SEED_STRING = {SEED2!r}\n"
            f"INTERVAL_LEVEL = {LEVEL2}\n",
        )
        self.totals = totals
        self.tag = tag
        self.arms = arms
        self.score_rows = {}
        for arm in arms:
            by_task = {r["task"]: r for r in self.records if r["arm"] == arm}
            self.score_rows[arm] = [
                {"id": t, "arm": arm, "run_id": by_task[t]["run_id"],
                 "report_sha256": by_task[t]["report_sha256"], "total_score": totals[arm][t],
                 "rubric": f"CANARY-RUB-{t}"}
                for t in TASKS2
            ]
        self.write()

    def write(self):
        self.ledger = write(f"drb2/{self.tag}/ledger.jsonl", jsonl(self.records))
        self.files = {arm: write(f"drb2/{self.tag}/scores-{arm}.jsonl", jsonl(rows))
                      for arm, rows in self.score_rows.items()}

    def interval(self, places=2):
        diffs = [self.totals["candidate"][t] - self.totals["perplexity"][t] for t in TASKS2]
        lo, hi = independent_interval(diffs)
        return {"lower": round(lo, places), "upper": round(hi, places), "level": LEVEL2}

    def instruments(self, swap=None, calibration=True, interval=None):
        inst = {
            "tasks_and_rubrics": self.rubrics, "scorer": self.scorer,
            "scores": {arm: self.files[arm] for arm in self.arms},
            "digests": {"tasks_and_rubrics": self.input_sha, "scorer": sha(self.scorer.read_bytes())},
        }
        if calibration:
            inst["calibration"] = self.calibration_file
            inst["digests"]["calibration"] = sha(self.calibration_file.read_bytes())
        if "perplexity" in self.arms:
            inst["intervals"] = {"perplexity": interval or self.interval()}
        if swap:
            a, b = swap
            inst["scores"][a], inst["scores"][b] = inst["scores"][b], inst["scores"][a]
        return inst

    def strict(self, inst=None, ledger=None):
        tasks = drb_inputs.load_frozen_tasks("drb2", self.rubrics, self.manifest, input_sha256=self.input_sha)
        pairing = drb_pairs.pair_frozen_runs("drb2", ledger or self.ledger, self.manifest, expected=self.expected)
        report = drbtwo.score_frozen_drb2(ledger or self.ledger, inst or self.instruments(), self.manifest)
        return tasks, pairing, report


def expected_drb2(totals, opponent, outcomes=None):
    outcomes = outcomes or {}
    mean = {arm: sum(totals[arm][t] for t in TASKS2) / len(TASKS2) for arm in ("candidate", opponent)}
    blocked = {arm: sum(outcomes.get((arm, t)) == "blocked" for t in TASKS2) / len(TASKS2)
               for arm in ("candidate", opponent)}
    qualifies = mean["candidate"] >= mean[opponent] and blocked["candidate"] <= blocked[opponent]
    return mean, blocked, qualifies


def main():
    # ======================================================== DRB-I valid
    race_win = {"candidate": uniform(0.55, TASKS1), "current": uniform(0.50, TASKS1)}
    race_win["candidate"][69] = 0.61
    fact_win = {"candidate": uniform((8, 1, 1), TASKS1), "current": uniform((7, 2, 1), TASKS1)}
    f1 = Drb1("valid", race_win, fact_win)
    before = listing()
    tasks, pairing, report = f1.strict()
    check("drb1 valid: load_frozen_tasks returns the ten pinned ids in order",
          [t for t, _ in tasks] == TASKS1)
    check("drb1 valid: raw U+2028/U+0085 stay inside the prompt",
          all("\u2028" in p and "\u0085" in p for _, p in tasks))
    check("drb1 valid: pair_frozen_runs complete", pairing["complete"] is True)
    want, want_q = expected_drb1(race_win, fact_win)
    got = {arm: {m: report["arms"][arm][m] for m in want[arm]} for arm in want}
    check("drb1 valid: unrounded metrics equal independent recomputation", got == want, dump(got))
    check("drb1 valid: qualifies as independently computed",
          report["comparison"]["qualifies"] is want_q is True)
    check("drb1 valid: score rows keep the graded report digests",
          all(row["report_sha256"] == f1.expected[(arm, row["id"])]["report_sha256"]
              for arm in ("candidate", "current") for row in report["arms"][arm]["tasks"]))
    check("drb1 valid: no canary in tasks, pairing or report",
          not CANARY.search(dump([tasks, pairing, report])))
    check("drb1 valid: strict calls wrote no files", listing() == before)
    check("drb1 valid: pairing from pair_frozen_runs equals the scorer's pairing",
          pairing == report["pairing"])
    check("drb1 valid: trial vocabulary leaves dr-verdict P1 never-ran (finding 5)",
          report["dr_verdict"]["p1"]["verdict"] == "never-ran")

    # tie
    tie = Drb1("tie", {"candidate": uniform(0.5, TASKS1), "current": uniform(0.5, TASKS1)},
               {"candidate": uniform((6, 2, 1), TASKS1), "current": uniform((6, 2, 1), TASKS1)})
    _, _, rep = tie.strict()
    check("drb1 tie qualifies", rep["comparison"]["qualifies"] is True and rep["comparison"]["tie"] is True)

    # Only the unknown rate is worse.
    unk = {"candidate": uniform((6, 2, 1), TASKS1), "current": uniform((6, 2, 1), TASKS1)}
    unk["candidate"][95] = (6, 2, 2)
    worse = Drb1("unknown", {"candidate": uniform(0.5, TASKS1), "current": uniform(0.5, TASKS1)}, unk)
    _, _, rep = worse.strict()
    flags = {m: v["qualifies"] for m, v in rep["comparison"]["metrics"].items()}
    check("drb1 one more unknown claim fails only unknown_rate",
          flags == {"race": True, "citation_accuracy": True, "coverage": True, "unknown_rate": False}
          and rep["comparison"]["qualifies"] is False, dump(flags))

    # ======================================================== DRB-I poisoned
    race_loss = {"candidate": uniform(0.40, TASKS1), "current": uniform(0.50, TASKS1)}
    fact_eq = {"candidate": uniform((7, 2, 1), TASKS1), "current": uniform((7, 2, 1), TASKS1)}
    loss = Drb1("loss", race_loss, fact_eq)
    _, _, honest = loss.strict()
    check("drb1 honest loss fails", honest["comparison"]["qualifies"] is False)
    rehearsal = drbone.score_drb1(loss.ledger, loss.instruments(swap="race"), loss.manifest)
    check("drb1 research F6 reproduced: rehearsal score_drb1 qualifies after swapping RACE files",
          rehearsal["comparison"]["qualifies"] is True)
    refused("drb1 swapped RACE files", lambda: drbone.score_frozen_drb1(
        loss.ledger, loss.instruments(swap="race"), loss.manifest), "arm does not match")

    fact_loss = {"candidate": uniform((5, 4, 1), TASKS1), "current": uniform((8, 1, 1), TASKS1)}
    floss = Drb1("factloss", {"candidate": uniform(0.5, TASKS1), "current": uniform(0.5, TASKS1)}, fact_loss)
    rehearsal = drbone.score_drb1(floss.ledger, floss.instruments(swap="fact"), floss.manifest)
    check("drb1 research F6 reproduced: rehearsal score_drb1 qualifies after swapping FACT files",
          rehearsal["comparison"]["qualifies"] is True)
    error = refused("drb1 swapped FACT files", lambda: drbone.score_frozen_drb1(
        floss.ledger, floss.instruments(swap="fact"), floss.manifest), "arm does not match")
    if error is not None:
        check("drb1 scorer refusal frames hold grading text (finding 3)", frames_leak(error))

    # Swapped arm labels inside the score rows, values exchanged too.
    relabel = copy.deepcopy(loss)
    for arm, other in (("candidate", "current"), ("current", "candidate")):
        relabel.race_rows[arm] = [dict(row, overall_score=race_loss[other][row["id"]]) for row in loss.race_rows[arm]]
    relabel.tag = "relabel-values"
    relabel.write()
    _, _, rep = relabel.strict()
    check("drb1 control: exchanging only the values is a different honest flight",
          rep["comparison"]["qualifies"] is True)

    # Unbound row, stale report, swapped task.
    unbound = copy.deepcopy(loss)
    del unbound.race_rows["candidate"][3]["run_id"]
    unbound.tag = "unbound"
    unbound.write()
    refused("drb1 unbound RACE row", lambda: drbone.score_frozen_drb1(
        unbound.ledger, unbound.instruments(), unbound.manifest), "run_id must be")
    stale = copy.deepcopy(loss)
    stale.fact_rows["candidate"][5]["report_sha256"] = report_digest("drb1", "candidate", 69, "draft")
    stale.tag = "stale"
    stale.write()
    refused("drb1 FACT row graded a stale draft", lambda: drbone.score_frozen_drb1(
        stale.ledger, stale.instruments(), stale.manifest), "report_sha256 does not match")
    swapped_task = copy.deepcopy(loss)
    a, b = swapped_task.race_rows["candidate"][0], swapped_task.race_rows["candidate"][1]
    a["id"], b["id"] = b["id"], a["id"]
    swapped_task.tag = "swaptask"
    swapped_task.write()
    refused("drb1 RACE rows swapped between two tasks", lambda: drbone.score_frozen_drb1(
        swapped_task.ledger, swapped_task.instruments(), swapped_task.manifest), "does not match the validated ledger")

    # Holdout F1: identities.
    swap69 = copy.deepcopy(loss)
    for r in swap69.records:
        if r["task"] == 69:
            r["run_id"] = "current-69" if r["arm"] == "candidate" else "candidate-69"
    swap69.tag = "swap69"
    swap69.write()
    check("drb1 holdout F1 reproduced: pair_runs accepts swapped per-task identities",
          drb_pairs.pair_runs("drb1", swap69.ledger, swap69.manifest)["complete"] is True)
    refused("drb1 swapped run identities on task 69", lambda: drb_pairs.pair_frozen_runs(
        "drb1", swap69.ledger, swap69.manifest, expected=swap69.expected), "run identity does not match")

    flipped = copy.deepcopy(loss)
    for r in flipped.records:
        r["arm"] = "current" if r["arm"] == "candidate" else "candidate"
    for kind in ("race_rows", "fact_rows"):
        rows = getattr(flipped, kind)
        rows["candidate"], rows["current"] = (
            [dict(row, arm="candidate") for row in rows["current"]],
            [dict(row, arm="current") for row in rows["candidate"]],
        )
    flipped.tag = "flipped"
    flipped.write()
    check("drb1 holdout F1 reproduced: pair_runs accepts every arm label exchanged",
          drb_pairs.pair_runs("drb1", flipped.ledger, flipped.manifest)["complete"] is True)
    refused("drb1 every arm label exchanged", lambda: drb_pairs.pair_frozen_runs(
        "drb1", flipped.ledger, flipped.manifest, expected=flipped.expected), "binary digest does not match")
    alone = drbone.score_frozen_drb1(flipped.ledger, flipped.instruments(), flipped.manifest)
    check("drb1 finding 1: score_frozen_drb1 alone accepts a consistently relabelled flight",
          alone["comparison"]["qualifies"] is True)
    # Same-bytes hazard: pair one ledger, grade another.
    good = drb_pairs.pair_frozen_runs("drb1", loss.ledger, loss.manifest, expected=loss.expected)
    graded = drbone.score_frozen_drb1(flipped.ledger, flipped.instruments(), flipped.manifest)
    check("drb1 finding 1: pairing one ledger and grading another flips the verdict",
          good["complete"] and graded["comparison"]["qualifies"] is True)

    bin_swap = copy.deepcopy(loss)
    for r in bin_swap.records:
        if r["task"] == 78:
            r["binary_sha256"] = BIN["current"] if r["arm"] == "candidate" else BIN["candidate"]
    bin_swap.tag = "binswap"
    bin_swap.write()
    check("drb1 holdout F1 reproduced: pair_runs ignores swapped binaries",
          drb_pairs.pair_runs("drb1", bin_swap.ledger, bin_swap.manifest)["complete"] is True)
    error = refused("drb1 swapped binaries on task 78", lambda: drb_pairs.pair_frozen_runs(
        "drb1", bin_swap.ledger, bin_swap.manifest, expected=bin_swap.expected), "binary digest")
    if error is not None:
        check("drb1 pair_frozen_runs refusal frames carry no canary", not frames_leak(error))

    rep_swap = copy.deepcopy(loss)
    rep_swap.expected[("candidate", 90)]["report_sha256"] = report_digest("drb1", "candidate", 90, "regenerated")
    refused("drb1 ledger report differs from the supervisor index", lambda: drb_pairs.pair_frozen_runs(
        "drb1", rep_swap.ledger, rep_swap.manifest, expected=rep_swap.expected), "report digest does not match")
    dropped = copy.deepcopy(loss)
    del dropped.expected[("current", 65)]
    refused("drb1 ledger record with no frozen identity", lambda: drb_pairs.pair_frozen_runs(
        "drb1", dropped.ledger, dropped.manifest, expected=dropped.expected), "no frozen binding")
    usd = copy.deepcopy(loss)
    for r in usd.records:
        r["cost"] = {"usd": 0.4}
    usd.tag = "usd"
    usd.write()
    refused("drb1 cost key outside the trial vocabulary", lambda: drb_pairs.pair_frozen_runs(
        "drb1", usd.ledger, usd.manifest, expected=usd.expected), "outside the allowed vocabulary")
    check("drb1 finding 5: score_frozen_drb1 still accepts the rehearsal usd key",
          drbone.score_frozen_drb1(usd.ledger, usd.instruments(), usd.manifest)["complete"] is True)

    # Research F7: instruments.
    inst = loss.instruments()
    del inst["digests"]["fact_scorer"]
    refused("drb1 fact_scorer without a pinned digest", lambda: drbone.score_frozen_drb1(
        loss.ledger, inst, loss.manifest), "requires a pinned sha256")
    inst = loss.instruments()
    del inst["digests"]["race_scorer"]
    refused("drb1 race_scorer without a pinned digest", lambda: drbone.score_frozen_drb1(
        loss.ledger, inst, loss.manifest), "requires a pinned sha256")
    inst = loss.instruments()
    del inst["digests"]["bars"]
    refused("drb1 bars without a pinned digest", lambda: drbone.score_frozen_drb1(
        loss.ledger, inst, loss.manifest), "requires a pinned sha256")
    pinned = loss.instruments()
    drb1_instruments(cost_proxy=0.01)
    refused("drb1 COST_PROXY changed under its pinned digest", lambda: drbone.score_frozen_drb1(
        loss.ledger, pinned, loss.manifest), "fact_scorer sha256 mismatch")
    drb1_instruments()
    loss.bars.write_text('{"synthetic": false}\n')
    refused("drb1 bars changed under its pinned digest", lambda: drbone.score_frozen_drb1(
        loss.ledger, pinned, loss.manifest), "bars sha256 mismatch")
    drb1_instruments()
    missing = loss.instruments()
    missing["fact_scorer"] = ROOT / "drb1" / "absent.py"
    refused("drb1 missing scorer file", lambda: drbone.score_frozen_drb1(
        loss.ledger, missing, loss.manifest), "missing instrument file: fact_scorer")

    # Inputs.
    refused("drb1 query under the production pin", lambda: drb_inputs.load_frozen_tasks(
        "drb1", loss.query, MOD / "acceptance.toml", input_sha256=loss.query_sha), "query_sha256 mismatch")
    refused("drb1 wrong predeclared input digest", lambda: drb_inputs.load_frozen_tasks(
        "drb1", loss.query, loss.manifest, input_sha256=sha(b"other")), "input sha256 mismatch")
    refused("drb1 missing predeclared digest", lambda: drb_inputs.load_frozen_tasks(
        "drb1", loss.query, loss.manifest, input_sha256=None), "input_sha256 must be")
    dup = write("drb1/dup.jsonl", '{"id": 56, "topic": "t", "language": "en", "prompt": "CANARY-DRAFT-DUP", '
                '"prompt": "p"}\n')
    error = refused("drb1 duplicate prompt key", lambda: drb_inputs.load_frozen_tasks(
        "drb1", dup, {"case": {"drb1": {"tasks": [56], "query_sha256": sha(dup.read_bytes())}}},
        input_sha256=sha(dup.read_bytes())), "duplicate key")
    if error is not None:
        check("drb1 input refusal frames carry no canary", not frames_leak(error))
    # Same bytes: the query is re-read after hashing; a concurrent edit is refused.
    original = drbone.load_tasks

    def edited_query(*args, **kwargs):
        loss.query.write_bytes(loss.query.read_bytes().replace(b"prompt 56", b"prompt 56!"))
        return original(*args, **kwargs)

    drbone.load_tasks = edited_query
    try:
        refused("drb1 query edited between hash and parse", lambda: drbone.score_frozen_drb1(
            loss.ledger, loss.instruments(), loss.manifest), "sha256 mismatch")
    finally:
        drbone.load_tasks = original
        drb1_query()

    # Ledger poison.
    nan = write("drb1/nan.jsonl", loss.ledger.read_text().replace('"spend": 0.7', '"spend": NaN', 1))
    refused("drb1 non-finite ledger cost (strict pairing)", lambda: drb_pairs.pair_frozen_runs(
        "drb1", nan, loss.manifest, expected=loss.expected), "non-finite")
    refused("drb1 non-finite ledger cost (strict scoring)", lambda: drbone.score_frozen_drb1(
        nan, loss.instruments(), loss.manifest), "non-finite")
    dupl = write("drb1/dupkey.jsonl", loss.ledger.read_text().replace('"audited": true', '"audited": true, "audited": true', 1))
    refused("drb1 duplicate ledger key (strict scoring)", lambda: drbone.score_frozen_drb1(
        dupl, loss.instruments(), loss.manifest), "duplicate key")

    # ======================================================== DRB-II valid
    totals = {
        "candidate": {t: 52.0 + i * 0.75 for i, t in enumerate(TASKS2)},
        "current": {t: 50.0 + i * 0.5 for i, t in enumerate(TASKS2)},
        "perplexity": {t: 47.0 + (i % 3) * 1.25 for i, t in enumerate(TASKS2)},
    }
    blocked = {("current", 112): "blocked"}
    f2 = Drb2("valid", totals, outcomes=blocked)
    before = listing()
    tasks, pairing, report = f2.strict()
    check("drb2 valid: load_frozen_tasks returns the eight draws in pinned order",
          [t for t, _ in tasks] == TASKS2)
    check("drb2 valid: pair_frozen_runs complete with a separate Perplexity pairing",
          pairing["complete"] and set(pairing["comparisons"]) == {"current", "perplexity"})
    mean, rate, want_q = expected_drb2(totals, "current", blocked)
    cmp = report["comparison"]
    check("drb2 valid: TotalScore means and blocked rates equal independent recomputation",
          cmp["arms"]["candidate"]["mean_total_score"] == mean["candidate"]
          and cmp["arms"]["current"]["mean_total_score"] == mean["current"]
          and cmp["arms"]["candidate"]["blocked_rate"] == rate["candidate"]
          and cmp["arms"]["current"]["blocked_rate"] == rate["current"])
    check("drb2 valid: verdict met as independently computed", report["verdict"] == "met" and want_q)
    lo, hi = independent_interval([totals["candidate"][t] - totals["perplexity"][t] for t in TASKS2])
    comp = report["competitor"]
    check("drb2 valid: Perplexity interval equals the independent bootstrap",
          (comp["paired_interval"]["lower"], comp["paired_interval"]["upper"]) == (lo, hi))
    check("drb2 valid: Perplexity reported separately", comp["used_for_comparison"] is False
          and report["competitor_reported"] is True)
    check("drb2 valid: no canary in tasks, pairing or report",
          not CANARY.search(dump([tasks, pairing, report])))
    check("drb2 valid: strict calls wrote no files", listing() == before)
    check("drb2 valid: pairing from pair_frozen_runs equals the scorer's pairing", pairing == report["pairing"])

    # ======================================================== DRB-II poisoned
    loss_totals = {
        "candidate": {t: 40.0 + i for i, t in enumerate(TASKS2)},
        "current": {t: 50.0 + i for i, t in enumerate(TASKS2)},
        "perplexity": {t: 30.0 + i for i, t in enumerate(TASKS2)},
    }
    l2 = Drb2("loss", loss_totals)
    _, _, honest = l2.strict()
    check("drb2 honest loss fails", honest["verdict"] == "failed")
    plain = Drb2("loss-rehearsal", loss_totals, perplexity=False)
    reh = plain.instruments(swap=("candidate", "current"), calibration=False)
    check("drb2 research F6 reproduced: rehearsal score_drb2 is met after swapping score files",
          drbtwo.score_drb2(plain.ledger, reh, plain.manifest)["verdict"] == "met")
    error = refused("drb2 swapped TotalScore files", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, l2.instruments(swap=("candidate", "current")), l2.manifest), "arm does not match")
    if error is not None:
        check("drb2 scorer refusal frames hold grading text (finding 3)", frames_leak(error))
    refused("drb2 Perplexity scores fill the control slot", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, l2.instruments(swap=("current", "perplexity")), l2.manifest), "arm does not match")
    st = copy.deepcopy(l2)
    a, b = st.score_rows["candidate"][0], st.score_rows["candidate"][1]
    a["id"], b["id"] = b["id"], a["id"]
    st.tag = "swaptask"
    st.write()
    refused("drb2 TotalScore rows swapped between two draws", lambda: drbtwo.score_frozen_drb2(
        st.ledger, st.instruments(), st.manifest), "does not match the validated ledger")
    ub = copy.deepcopy(l2)
    del ub.score_rows["current"][2]["report_sha256"]
    ub.tag = "unbound"
    ub.write()
    refused("drb2 unbound TotalScore row", lambda: drbtwo.score_frozen_drb2(
        ub.ledger, ub.instruments(), ub.manifest), "report_sha256 must be")

    # Research F9: calibration.
    refused("drb2 calibration file absent despite valid ledger flags", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, l2.instruments(calibration=False), l2.manifest), "missing instrument: calibration")
    bad_cal = copy.deepcopy(l2)
    bad_cal.calibration_file = write("drb2/loss/calibration-invalid.json",
                                     json.dumps(dict(l2.calibration, valid=False)))
    refused("drb2 invalid calibration file under true ledger flags", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, bad_cal.instruments(), l2.manifest), "calibration is not valid")
    other_cal = copy.deepcopy(l2)
    other_cal.calibration_file = write("drb2/loss/calibration-other.json",
                                       json.dumps(dict(l2.calibration, sha256=sha(b"other run"))))
    refused("drb2 calibration file from another run", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, other_cal.instruments(), l2.manifest), "does not match ledger calibration")
    dup_cal = copy.deepcopy(l2)
    dup_cal.calibration_file = write(
        "drb2/loss/calibration-dup.json",
        json.dumps(l2.calibration)[:-1] + ', "valid": false, "valid": true}')
    check("drb2 finding 4: a calibration file repeating \"valid\" is accepted under its own pin",
          drbtwo.score_frozen_drb2(l2.ledger, dup_cal.instruments(), l2.manifest)["complete"] is True)

    # Research F8: intervals.
    refused("drb2 impossible historical Perplexity interval", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, l2.instruments(interval={"lower": -1000.0, "upper": -999.0}), l2.manifest),
        "does not match recomputed")
    shifted = l2.interval()
    shifted["lower"] = round(shifted["lower"] - 0.02, 2)
    refused("drb2 Perplexity interval off by two recorded units", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, l2.instruments(interval=shifted), l2.manifest), "does not match recomputed")
    one_place = l2.interval(places=1)
    check("drb2 Perplexity interval recorded to one place is accepted",
          drbtwo.score_frozen_drb2(l2.ledger, l2.instruments(interval=one_place), l2.manifest)["complete"])
    wide = l2.instruments()
    wide["intervals"]["current"] = {"lower": -1000.0, "upper": -999.0}
    check("drb2 finding 6: an impossible control interval is shown, not reproduced",
          drbtwo.score_frozen_drb2(l2.ledger, wide, l2.manifest)["comparison"]["historical_interval"]["lower"] == -1000.0)

    # Holdout F1 / identities on DRB-II.
    flip2 = copy.deepcopy(l2)
    for r in flip2.records:
        if r["task"] == 98 and r["arm"] in ("candidate", "current"):
            r["arm"] = "current" if r["arm"] == "candidate" else "candidate"
    flip2.tag = "flip98"
    flip2.write()
    refused("drb2 arms exchanged on draw 98", lambda: drb_pairs.pair_frozen_runs(
        "drb2", flip2.ledger, flip2.manifest, expected=flip2.expected), "binary digest does not match")
    perp = copy.deepcopy(l2)
    for r in perp.records:
        if r["arm"] == "perplexity" and r["task"] == 70:
            r["binary_sha256"] = BIN["current"]
    perp.tag = "perpsrc"
    perp.write()
    refused("drb2 Perplexity record not from the frozen source artifact", lambda: drb_pairs.pair_frozen_runs(
        "drb2", perp.ledger, perp.manifest, expected=perp.expected), "binary digest does not match")

    # Inputs.
    edited = write("drb2/edited.jsonl", drb2_rubrics(edit=96))
    error = refused("drb2 edited task text under the predeclared digest", lambda: drb_inputs.load_frozen_tasks(
        "drb2", edited, l2.manifest, input_sha256=l2.input_sha), "input sha256 mismatch")
    bad_utf8 = write("drb2/bad.jsonl", drb2_rubrics() + b"\xff\n")
    error = refused("drb2 invalid UTF-8 with canaried unselected rubrics", lambda: drb_inputs.load_frozen_tasks(
        "drb2", bad_utf8, l2.manifest, input_sha256=sha(bad_utf8.read_bytes())), "not valid UTF-8")
    if error is not None:
        check("drb2 input refusal frames carry no canary", not frames_leak(error))
    refused("drb2 edited task file handed to the strict scorer", lambda: drbtwo.score_frozen_drb2(
        l2.ledger, dict(l2.instruments(), tasks_and_rubrics=edited), l2.manifest), "sha256 mismatch")
    other = l2.instruments()
    other["tasks_and_rubrics"] = edited
    other["digests"]["tasks_and_rubrics"] = sha(edited.read_bytes())
    rep = drbtwo.score_frozen_drb2(l2.ledger, other, l2.manifest)
    check("drb2 finding 2: the scorer's task file need not be the ledger's input",
          rep["complete"] and rep["provenance"]["rubrics_sha256"] != l2.input_sha)

    # Same bytes: the task file is hashed, then re-read by load_tasks unhashed.
    original2 = drbtwo.load_tasks
    pristine = l2.rubrics.read_bytes()

    def edited_rubrics(*args, **kwargs):
        l2.rubrics.write_bytes(drb2_rubrics(edit=96))
        return original2(*args, **kwargs)

    drbtwo.load_tasks = edited_rubrics
    try:
        rep = drbtwo.score_frozen_drb2(l2.ledger, l2.instruments(), l2.manifest)
        check("drb2 finding 2: task file edited between hash and parse is accepted under the old digest",
              rep["provenance"]["rubrics_sha256"] == l2.input_sha != sha(l2.rubrics.read_bytes()))
    finally:
        drbtwo.load_tasks = original2
        l2.rubrics.write_bytes(pristine)

    # Ledger poison.
    nan2 = write("drb2/nan.jsonl", l2.ledger.read_text().replace(
        '"spend": 0.7', '"spend": 1e400', 1))
    refused("drb2 overflowing ledger cost (strict pairing)", lambda: drb_pairs.pair_frozen_runs(
        "drb2", nan2, l2.manifest, expected=l2.expected), "non-finite")
    refused("drb2 overflowing ledger cost (strict scoring)", lambda: drbtwo.score_frozen_drb2(
        nan2, l2.instruments(), l2.manifest), "non-finite")
    nan_score = copy.deepcopy(l2)
    nan_score.score_rows["candidate"][4]["total_score"] = float("nan")
    nan_score.tag = "nanscore"
    nan_score.write()
    refused("drb2 NaN TotalScore", lambda: drbtwo.score_frozen_drb2(
        nan_score.ledger, nan_score.instruments(), nan_score.manifest), "non-finite")
    # Finding 7: the grading identity is not bound to score rows.
    other_judge = copy.deepcopy(l2)
    for arm in other_judge.score_rows:
        for row in other_judge.score_rows[arm]:
            row["judge"] = "qwen4-rehearsal-judge"
    other_judge.tag = "otherjudge"
    other_judge.write()
    rep = drbtwo.score_frozen_drb2(other_judge.ledger, other_judge.instruments(), other_judge.manifest)
    check("drb2 finding 7: score rows naming another judge are graded under the ledger judge",
          rep["complete"] is True)

    print(f"root {ROOT}")
    if FAILS:
        print(f"{len(FAILS)} FAIL")
        return 1
    print("all expectations held")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
```

## Frame inspection

Imports the probe from its own directory and names the frames that keep canaries after a strict scorer refusal (finding 3). Its `<module>` lines are the helper's own globals, which hold the probe's fixture constants. They are not frames of the module under test.

```python integrity-frames
"""Name the frames and canaries a strict scorer refusal keeps (finding 3)."""
import re
import runpy
import sys
import traceback
from pathlib import Path

sys.argv = ["probe", sys.argv[1]]
ns = runpy.run_path(str(Path(__file__).resolve().with_name("probe.py")), run_name="probe_lib")
CANARY = re.compile(r"CANARY-[A-Z]+-[0-9A-Z]+")
import drbone  # noqa: E402
import drbtwo  # noqa: E402

T1, T2, uniform = ns["TASKS1"], ns["TASKS2"], ns["uniform"]


def show(label, error):
    tb = traceback.TracebackException.from_exception(error, capture_locals=True)
    for frame in tb.stack:
        hits = sorted({m for v in (frame.locals or {}).values() for m in CANARY.findall(v)})
        print(label, frame.name, len(hits), hits[:3])


f = ns["Drb1"]("frames", {"candidate": uniform(0.4, T1), "current": uniform(0.5, T1)},
               {"candidate": uniform((7, 2, 1), T1), "current": uniform((7, 2, 1), T1)})
try:
    drbone.score_frozen_drb1(f.ledger, f.instruments(swap="race"), f.manifest)
except ValueError as error:
    show("drbone", error)
g = ns["Drb2"]("frames", {a: {t: 40.0 for t in T2} for a in ("candidate", "current", "perplexity")})
try:
    drbtwo.score_frozen_drb2(g.ledger, g.instruments(swap=("candidate", "current")), g.manifest)
except ValueError as error:
    show("drbtwo", error)
```

## Planting script

Applies one exact, unique replacement to a disposable copy, or the finding-3 repair candidate.

```python integrity-plant
"""Plant one mutant (or the finding-3 repair) in a disposable copy.

Usage: python3 -I plant.py <copy of quality/rewrite> <id>
Each entry is an exact string replacement that must match exactly once.
"""
import sys
from pathlib import Path

PLANTS = {
    # Missing hash check: the strict loader stops comparing input_sha256.
    "inputs-hash": ("drb_inputs.py", [(
        "    if input_sha256 is not None and actual != input_sha256:\n",
        "    if False:\n",
    )]),
    # Missing hash check: strict pairing stops comparing binary_sha256.
    "pairs-binary": ("drb_pairs.py", [(
        '        if binary != binding["binary_sha256"]:\n',
        "        if False:\n",
    )]),
    # Missing hash check: strict DRB-I no longer requires scorer and bars pins.
    "drb1-pins": ("drbone.py", [(
        '            require_digest=frozen and name in ("race_scorer", "fact_scorer", "bars"),\n',
        "            require_digest=False,\n",
    )]),
    # Missing hash check: strict DRB-I score rows stop comparing report_sha256.
    "drb1-report": ("drbone.py", [(
        '    if bound["report_sha256"] != report:\n        raise ValueError(\n'
        '            f"{label} task {task} report_sha256 does not match the validated ledger"\n',
        '    if False:\n        raise ValueError(\n'
        '            f"{label} task {task} report_sha256 does not match the validated ledger"\n',
    )]),
    # Missing hash check: DRB-II instruments are read without comparing digests.
    "drb2-hash": ("drbtwo.py", [(
        "    if expected is not None and actual != expected:\n",
        "    if False:\n",
    )]),
    # Reversed unknown-rate comparison in DRB-I.
    "unknown-reversed": ("drbone.py", [(
        '            summaries["current"]["unknown_rate"],\n            "at_most",\n',
        '            summaries["current"]["unknown_rate"],\n            "at_least",\n',
    )]),
    # Candidate repair for finding 3, not a mutant: keep only the message.
    "fix-3": None,
}

WRAP = '''    message = None
    kind = ValueError
    report = None
    try:
        return {call}
    except PairingError as error:
        message, report = str(error), error.report
    except InstrumentError as error:
        message, kind = str(error), InstrumentError
    except ValueError as error:
        message = str(error)
    ledger = instruments = manifest = None
    if report is not None:
        raise PairingError(message, report=report)
    raise kind(message)
'''


def main():
    root = Path(sys.argv[1])
    ident = sys.argv[2]
    if ident == "fix-3":
        edits = [
            ("drbone.py", "from drb_pairs import pair_runs\n", "from drb_pairs import PairingError, pair_runs\n"),
            ("drbtwo.py", "from drb_pairs import pair_runs\n", "from drb_pairs import PairingError, pair_runs\n"),
            ("drbone.py", "    return _score_drb1(ledger, instruments, manifest, p4=p4, frozen=True)\n",
             WRAP.format(call="_score_drb1(ledger, instruments, manifest, p4=p4, frozen=True)")),
            ("drbtwo.py", "    return _score_drb2(ledger, instruments, manifest, frozen=True)\n",
             WRAP.format(call="_score_drb2(ledger, instruments, manifest, frozen=True)")),
        ]
    else:
        name, pairs = PLANTS[ident]
        edits = [(name, old, new) for old, new in pairs]
    for name, old, new in edits:
        path = root / name
        text = path.read_text()
        if text.count(old) != 1:
            raise SystemExit(f"{ident}: anchor in {name} matched {text.count(old)} times")
        path.write_text(text.replace(old, new))
    print(f"planted {ident}")


if __name__ == "__main__":
    main()
```

## Mutant runner

Copies `quality/rewrite` to `<work>/<id>/quality/rewrite` for each plant (the row tests find `acceptance.toml` by that layout), plants, and runs the owner's row test and the probe.

```python integrity-mutants
"""Run every plant in its own disposable copy of quality/rewrite.

Usage: python3 -I mutants.py <repo root> <work dir>
For each plant: fresh copy, plant, run the owner's row test and the probe,
print both exit codes and the first failures.  The repository is only read.
"""
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SPECS = [
    ("inputs-hash", "test_drb_inputs.py"),
    ("pairs-binary", "test_drb_pairs.py"),
    ("drb1-pins", "test_drbone.py"),
    ("drb1-report", "test_drbone.py"),
    ("drb2-hash", "test_drbtwo.py"),
    ("unknown-reversed", "test_drbone.py"),
    ("fix-3", None),
]


def run(argv):
    done = subprocess.run(argv, capture_output=True, text=True)
    return done.returncode, done.stdout + done.stderr


def main():
    repo, work = Path(sys.argv[1]), Path(sys.argv[2])
    work.mkdir(parents=True, exist_ok=True)
    py = sys.executable
    status = 0
    for ident, test in SPECS:
        shutil.rmtree(work / ident, ignore_errors=True)
        copy = work / ident / "quality" / "rewrite"
        shutil.copytree(repo / "quality" / "rewrite", copy)
        code, out = run([py, "-I", str(HERE / "plant.py"), str(copy), ident])
        if code:
            print(out)
            return 3
        if test is None:
            for name in ("test_drb_inputs.py", "test_drb_pairs.py", "test_drbone.py", "test_drbtwo.py"):
                code, out = run([py, "-m", "unittest", "discover", "-s", str(copy), "-p", name])
                print(f"== {ident}: {name} exit {code} ({out.strip().splitlines()[-1]})")
            code, out = run([py, "-I", str(HERE / "frames.py"), str(copy)])
            print("\n".join(l for l in out.splitlines() if l.startswith(("drbone", "drbtwo"))))
            code, out = run([py, "-I", str(HERE / "probe.py"), str(copy)])
            fails = [l for l in out.splitlines() if l.startswith("FAIL")]
            print(f"   probe exit {code} ({len(fails)} FAIL)")
            print("\n".join("   " + l for l in fails))
            continue
        ucode, uout = run([py, "-m", "unittest", "discover", "-s", str(copy), "-p", test])
        pcode, pout = run([py, "-I", str(HERE / "probe.py"), str(copy)])
        ufail = [l for l in uout.splitlines() if l.startswith(("FAIL:", "ERROR:"))]
        pfail = [l for l in pout.splitlines() if l.startswith("FAIL")]
        print(f"== {ident}: {test} exit {ucode} ({uout.strip().splitlines()[-1]}, "
              f"{len(ufail)} failing); probe exit {pcode} ({len(pfail)} FAIL)")
        for l in ufail:
            print("   " + l)
        for l in pfail:
            print("   " + l)
        if ucode == 0 or pcode == 0:
            status = 1
    return status


if __name__ == "__main__":
    raise SystemExit(main())
```
