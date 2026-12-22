"""Pair final audited DRB runs before any grading or comparison.

This module is the pairing boundary between a run ledger and the DRB scorers.
It validates that the candidate and current arms ran the same pinned tasks
under the same frozen conditions and returns only task IDs, outcomes, report
digests and costs.  It never computes, returns or implies a quality score.
Standard library only.

Pins
    The production pin is ``quality/rewrite/acceptance.toml``.  ``pair_runs``
    accepts a parsed manifest mapping or a path to that TOML file.  The ordered
    ``case.<suite>.tasks`` list is the complete set of pinned task IDs.  DRB-I
    also requires ``query_sha256``; every final DRB-I record must carry that
    exact ``input_sha256``.  If a DRB-II pin carries ``input_sha256``,
    ``tasks_sha256`` or ``rubrics_sha256``, that digest is enforced the same
    way.  Otherwise all DRB-II records must still agree on one input digest.

Ledger JSONL
    ``ledger`` is either a path to a JSONL file outside product inputs or an
    iterable of record mappings.  Each nonblank line is one JSON object and
    one record for a ``(suite, task, arm)`` triple.  Blank lines and duplicate
    triples are refused.  Unknown extra fields are ignored and never copied
    into a report or an error message.

    Required fields on every record:

    ``suite``
        ``"drb1"`` or ``"drb2"``, matching the requested suite.
    ``task``
        Integer ID from the pinned task list.
    ``arm``
        ``"candidate"`` or ``"current"``.  ``"perplexity"`` is allowed only
        for DRB-II and is always paired separately from the current control.
    ``run_id``
        Nonempty run identity.  A run identity may name one flight within an
        arm across tasks, but the identity sets of different arms must be
        disjoint.  Candidate and current records for one task must also have
        different identities.
    ``status``
        ``"final"``, ``"draft"`` or ``"skipped"``.  A draft is refused.  A
        skipped record marks the task missing in that arm.

    Required fields on a ``"final"`` record:

    ``audited``
        Boolean ``true``.  An unaudited final record is refused.
    ``report_sha256``
        64 lowercase hexadecimal digits for the final audited report.
        Candidate and current (and candidate and perplexity) digests for one
        task must differ so the same report cannot fill both arms.
    ``outcome``
        ``"ok"``, ``"unknown"`` or ``"blocked"``.  Unknown and blocked are
        final task outcomes and are summarized per arm; neither is refused.
    ``input_sha256``
        64 lowercase hexadecimal digits for the task input.  Every final
        record in the suite must carry the same digest, and DRB-I must match
        its registered pin.
    ``conditions``
        Object with three required fields:

        - ``budgets``: nonempty object of lowercase identifier keys mapped to
          finite nonnegative numbers (searches, fetches, rounds, tokens,
          time, spend and so on).
        - ``judge``: nonempty string or nonempty object naming the judge.
        - ``settings``: object of evaluation settings.

        Extra condition fields are allowed.  The complete conditions object
        must be identical between the two arms of every pair.  A measured
        ``cost`` field whose name also occurs in ``budgets`` may not exceed
        that budget.
    ``cost``
        Nonempty object of lowercase identifier keys mapped to finite
        nonnegative numbers.  Each arm must use one consistent key set.
        Costs are totaled separately per arm and never merged across arms.
    ``calibration`` (DRB-II only)
        Object with ``valid`` exactly ``true``, a nonempty ``judge`` equal to
        ``conditions.judge``, and ``sha256`` as 64 lowercase hexadecimal
        digits.  It is required on every final DRB-II record and must match
        between paired arms.

    An optional boolean ``budget_breach`` must be absent or ``false``.

Pairing and refusals
    ``pair_runs(suite, ledger, manifest=None)`` validates every record and
    fails closed with ``ValueError`` (``PairingError`` for an incomplete pair,
    carrying the partial report on ``error.report``) on any of:

    - duplicate, unpinned, wrong-suite or malformed records;
    - a stale draft or unaudited final record;
    - a duplicate run identity across arms or duplicate report digest in a
      pair;
    - mismatched input digests, budgets, judge, settings or calibration;
    - a missing, skipped or otherwise non-final task in either arm, including
      an incomplete optional Perplexity arm when any Perplexity record exists;
    - a recorded or measured budget breach;
    - missing or invalid DRB-II calibration.

    DRB-II always pairs candidate against current.  When Perplexity records
    are present, candidate against Perplexity is returned under a separate
    ``comparisons["perplexity"]`` entry; Perplexity can never fill the
    current slot.

Report
    A complete call returns::

        {
          "suite": "drb1" | "drb2",
          "complete": true,
          "pinned_ids": [...],
          "comparisons": {
            "current": {
              "paired": [...],
              "missing": [],
              "arms": {
                "candidate": {
                  "paired": [...], "missing": [], "skipped": [],
                  "unknown": [...], "blocked": [...], "costs": {...}
                },
                "current": {...}
              },
              "reports": {"candidate": {"<task>": "<sha256>"}, "current": {...}}
            },
            # DRB-II only, and only when Perplexity records are present:
            "perplexity": {...}
          }
        }

    ID lists follow pinned task order.  The partial report attached to an
    incomplete-pair error has the same shape with ``"complete": false`` and
    names the missing IDs.  Errors and reports never echo input values,
    extra fields, judge text or condition contents, so grading material
    cannot leak through this boundary.

CLI
    ``python3 quality/rewrite/drb_pairs.py <drb1|drb2> <ledger.jsonl>`` reads
    ``quality/rewrite/acceptance.toml`` as its only production pin.  On a
    complete valid pairing it writes one JSON report to stdout and exits 0.
    On any validation or I/O failure it writes a short message to stderr,
    writes nothing to stdout and exits 2.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import sys
import tomllib
from collections.abc import Mapping
from pathlib import Path

ACCEPTANCE = Path(__file__).resolve().with_name("acceptance.toml")
SUITES = ("drb1", "drb2")
ARMS = {
    "drb1": ("candidate", "current"),
    "drb2": ("candidate", "current", "perplexity"),
}
STATUSES = ("final", "draft", "skipped")
OUTCOMES = ("ok", "unknown", "blocked")
_SHA256 = re.compile(r"[0-9a-f]{64}")
_KEY = re.compile(r"[a-z][a-z0-9_]*")


class PairingError(ValueError):
    """An incomplete pair.  ``report`` names the paired and missing IDs."""

    def __init__(self, message, report=None):
        super().__init__(message)
        self.report = report


def _canonical(value) -> str:
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def _is_int(value) -> bool:
    return type(value) is int


def _is_digest(value) -> bool:
    return type(value) is str and _SHA256.fullmatch(value) is not None


def _is_number(value) -> bool:
    return type(value) in (int, float) and math.isfinite(value) and value >= 0


def _is_text(value) -> bool:
    return type(value) is str and value.strip() != ""


def _is_judge(value) -> bool:
    if _is_text(value):
        return True
    return isinstance(value, Mapping) and bool(value)


def _pin(suite: str, manifest) -> Mapping:
    if suite not in SUITES:
        raise ValueError(f"unknown suite {suite!r}")
    if manifest is None:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
    elif isinstance(manifest, (str, os.PathLike)):
        with open(manifest, "rb") as handle:
            manifest = tomllib.load(handle)
    if not isinstance(manifest, Mapping):
        raise ValueError("manifest must be a mapping or a TOML path")
    cases = manifest.get("case")
    if not isinstance(cases, Mapping) or not isinstance(cases.get(suite), Mapping):
        raise ValueError(f"manifest has no case.{suite} pin")
    return cases[suite]


def _tasks(suite: str, pin: Mapping) -> list[int]:
    tasks = pin.get("tasks")
    if not isinstance(tasks, list) or not tasks:
        raise ValueError(f"{suite} pin tasks must be a nonempty list")
    if any(not _is_int(task) for task in tasks):
        raise ValueError(f"{suite} pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise ValueError(f"{suite} pin tasks must not contain duplicates")
    return list(tasks)


def _pinned_input(suite: str, pin: Mapping) -> str | None:
    if suite == "drb1":
        digest = pin.get("query_sha256")
        if not _is_digest(digest):
            raise ValueError("drb1 pin query_sha256 must be 64 lowercase hexadecimal digits")
        return digest
    for key in ("input_sha256", "tasks_sha256", "rubrics_sha256"):
        if key in pin:
            digest = pin[key]
            if not _is_digest(digest):
                raise ValueError(f"drb2 pin {key} must be 64 lowercase hexadecimal digits")
            return digest
    return None


def _reject_constant(_value):
    raise ValueError("non-finite number")


def _parse_line(line: str, number: int) -> dict:
    try:
        record = json.loads(line, parse_constant=_reject_constant)
    except json.JSONDecodeError:
        raise ValueError(f"ledger line {number} is not valid JSON") from None
    except ValueError:
        raise ValueError(f"ledger line {number} contains a non-finite number") from None
    if not isinstance(record, dict):
        raise ValueError(f"ledger line {number} must be an object")
    return record


def _load_records(ledger) -> list[tuple[int, Mapping]]:
    if isinstance(ledger, (str, os.PathLike)):
        data = Path(ledger).read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            raise ValueError("ledger is not valid UTF-8") from None
        records = []
        for number, line in enumerate(text.splitlines(), 1):
            if not line.strip():
                raise ValueError(f"ledger line {number} is empty")
            records.append((number, _parse_line(line, number)))
        return records
    if isinstance(ledger, Mapping):
        raise ValueError("ledger must be a JSONL path or an iterable of records")
    try:
        iterator = iter(ledger)
    except TypeError:
        raise ValueError("ledger must be a JSONL path or an iterable of records") from None
    records = []
    for number, record in enumerate(iterator, 1):
        if not isinstance(record, Mapping):
            raise ValueError(f"ledger record {number} must be an object")
        records.append((number, record))
    return records


def _conditions(value, number: int) -> dict:
    if not isinstance(value, Mapping):
        raise ValueError(f"ledger line {number} conditions must be an object")
    budgets = value.get("budgets")
    if not isinstance(budgets, Mapping) or not budgets:
        raise ValueError(f"ledger line {number} conditions.budgets must be a nonempty object")
    for key, amount in budgets.items():
        if not isinstance(key, str) or not _KEY.fullmatch(key):
            raise ValueError(f"ledger line {number} budget keys must be lowercase identifiers")
        if not _is_number(amount):
            raise ValueError(
                f"ledger line {number} conditions.budgets values must be nonnegative finite numbers"
            )
    if not _is_judge(value.get("judge")):
        raise ValueError(
            f"ledger line {number} conditions.judge must be a nonempty string or object"
        )
    if not isinstance(value.get("settings"), Mapping):
        raise ValueError(f"ledger line {number} conditions.settings must be an object")
    return dict(value)


def _cost(value, number: int) -> dict:
    if not isinstance(value, Mapping) or not value:
        raise ValueError(f"ledger line {number} cost must be a nonempty object")
    for key, amount in value.items():
        if not isinstance(key, str) or not _KEY.fullmatch(key):
            raise ValueError(f"ledger line {number} cost keys must be lowercase identifiers")
        if not _is_number(amount):
            raise ValueError(
                f"ledger line {number} cost values must be nonnegative finite numbers"
            )
    return dict(value)


def _calibration(value, judge, number: int) -> dict:
    if value is None:
        raise ValueError(f"ledger line {number} is missing calibration")
    if not isinstance(value, Mapping):
        raise ValueError(f"ledger line {number} calibration must be an object")
    if value.get("valid") is not True:
        raise ValueError(f"ledger line {number} calibration is not valid")
    calibration_judge = value.get("judge")
    if not _is_judge(calibration_judge):
        raise ValueError(
            f"ledger line {number} calibration.judge must be a nonempty string or object"
        )
    if _canonical(calibration_judge) != _canonical(judge):
        raise ValueError(f"ledger line {number} calibration judge does not match conditions judge")
    if not _is_digest(value.get("sha256")):
        raise ValueError(
            f"ledger line {number} calibration.sha256 must be 64 lowercase hexadecimal digits"
        )
    return dict(value)


def _validate_record(
    number: int,
    raw: Mapping,
    suite: str,
    pinned: set[int],
    pinned_input: str | None,
) -> dict:
    if not isinstance(raw, Mapping):
        raise ValueError(f"ledger line {number} must be an object")
    if raw.get("suite") != suite:
        raise ValueError(f"ledger line {number} suite does not match requested suite")
    task = raw.get("task")
    if not _is_int(task):
        raise ValueError(f"ledger line {number} task must be an integer")
    if task not in pinned:
        raise ValueError(f"ledger line {number} unpinned task id {task}")
    arm = raw.get("arm")
    if not isinstance(arm, str) or arm not in ARMS[suite]:
        raise ValueError(f"ledger line {number} arm must be one of {', '.join(ARMS[suite])}")
    run_id = raw.get("run_id")
    if not _is_text(run_id):
        raise ValueError(f"ledger line {number} run_id must be a nonempty string")
    status = raw.get("status")
    if status not in STATUSES:
        raise ValueError(f"ledger line {number} status must be final, draft or skipped")
    if status == "draft":
        raise ValueError(f"ledger line {number} task {task} arm {arm} is a stale draft")
    if status == "skipped":
        return {
            "line": number,
            "task": task,
            "arm": arm,
            "run_id": run_id,
            "status": "skipped",
        }

    if raw.get("audited") is not True:
        raise ValueError(f"ledger line {number} task {task} arm {arm} final run is not audited")
    report_digest = raw.get("report_sha256")
    if not _is_digest(report_digest):
        raise ValueError(
            f"ledger line {number} task {task} arm {arm} report_sha256 must be "
            "64 lowercase hexadecimal digits"
        )
    outcome = raw.get("outcome")
    if outcome not in OUTCOMES:
        raise ValueError(
            f"ledger line {number} task {task} arm {arm} outcome must be ok, unknown or blocked"
        )
    input_digest = raw.get("input_sha256")
    if not _is_digest(input_digest):
        raise ValueError(
            f"ledger line {number} task {task} arm {arm} input_sha256 must be "
            "64 lowercase hexadecimal digits"
        )
    if pinned_input is not None and input_digest != pinned_input:
        raise ValueError(f"ledger line {number} input digest does not match the {suite} pin")
    conditions = _conditions(raw.get("conditions"), number)
    cost = _cost(raw.get("cost"), number)
    if "budget_breach" in raw:
        if type(raw["budget_breach"]) is not bool:
            raise ValueError(f"ledger line {number} budget_breach must be a boolean")
        if raw["budget_breach"]:
            raise ValueError(f"ledger line {number} task {task} arm {arm} records a budget breach")
    for key, amount in cost.items():
        limit = conditions["budgets"].get(key)
        if limit is not None and amount > limit:
            raise ValueError(f"ledger line {number} task {task} arm {arm} cost exceeds budget")
    calibration = None
    if suite == "drb2":
        calibration = _calibration(raw.get("calibration"), conditions["judge"], number)
    return {
        "line": number,
        "task": task,
        "arm": arm,
        "run_id": run_id,
        "status": "final",
        "report_sha256": report_digest,
        "outcome": outcome,
        "input_sha256": input_digest,
        "conditions": conditions,
        "cost": cost,
        "calibration": calibration,
    }


def _comparison(name: str, arms: tuple[str, str], tasks: list[int], seen: dict) -> tuple[dict, list[int]]:
    arm_a, arm_b = arms
    paired: list[int] = []
    missing: list[int] = []

    for task in tasks:
        first = seen.get((task, arm_a))
        second = seen.get((task, arm_b))
        first_final = first is not None and first["status"] == "final"
        second_final = second is not None and second["status"] == "final"
        if not (first_final and second_final):
            missing.append(task)
            continue
        if _canonical(first["conditions"]) != _canonical(second["conditions"]):
            raise ValueError(
                f"conditions differ for task {task} between {arm_a} and {arm_b}"
            )
        if first["calibration"] is not None or second["calibration"] is not None:
            if _canonical(first["calibration"]) != _canonical(second["calibration"]):
                raise ValueError(
                    f"calibration differs for task {task} between {arm_a} and {arm_b}"
                )
        if first["run_id"] == second["run_id"]:
            raise ValueError(
                f"run identity reused for task {task} between {arm_a} and {arm_b}"
            )
        if first["report_sha256"] == second["report_sha256"]:
            raise ValueError(
                f"report digest reused for task {task} between {arm_a} and {arm_b}"
            )
        paired.append(task)

    arms_summary = {}
    reports = {}
    for arm in arms:
        missing_ids: list[int] = []
        skipped_ids: list[int] = []
        unknown_ids: list[int] = []
        blocked_ids: list[int] = []
        costs: dict = {}
        arm_reports: dict = {}
        for task in tasks:
            entry = seen.get((task, arm))
            if entry is not None and entry["status"] == "skipped":
                skipped_ids.append(task)
                missing_ids.append(task)
                continue
            if entry is None or entry["status"] != "final":
                missing_ids.append(task)
                continue
            arm_reports[str(task)] = entry["report_sha256"]
            if entry["outcome"] == "unknown":
                unknown_ids.append(task)
            elif entry["outcome"] == "blocked":
                blocked_ids.append(task)
            for key, amount in entry["cost"].items():
                costs[key] = costs.get(key, 0) + amount
        arms_summary[arm] = {
            "paired": list(paired),
            "missing": missing_ids,
            "unknown": unknown_ids,
            "blocked": blocked_ids,
            "skipped": skipped_ids,
            "costs": costs,
        }
        reports[arm] = arm_reports

    return {
        "paired": paired,
        "missing": missing,
        "arms": arms_summary,
        "reports": reports,
    }, missing


def pair_runs(suite: str, ledger, manifest=None) -> dict:
    """Validate a DRB ledger and return its paired task summary.

    ``suite`` is ``"drb1"`` or ``"drb2"``.  ``ledger`` is a JSONL path or an
    iterable of record mappings.  ``manifest`` is a parsed ``acceptance.toml``
    mapping, a path to it, or ``None`` to read the production pin.

    Raises ``OSError`` when a path is missing and ``ValueError`` for any
    validation or pairing refusal.  An incomplete pair raises
    ``PairingError`` with a partial ``report`` naming paired and missing IDs.
    """
    if suite not in SUITES:
        raise ValueError(f"unknown suite {suite!r}")
    pin = _pin(suite, manifest)
    tasks = _tasks(suite, pin)
    pinned = set(tasks)
    pinned_input = _pinned_input(suite, pin)

    entries = []
    seen: dict[tuple[int, str], dict] = {}
    for number, raw in _load_records(ledger):
        entry = _validate_record(number, raw, suite, pinned, pinned_input)
        key = (entry["task"], entry["arm"])
        if key in seen:
            raise ValueError(
                f"duplicate record for task {entry['task']} arm {entry['arm']}"
            )
        seen[key] = entry
        entries.append(entry)

    run_ids_by_arm: dict[str, set[str]] = {}
    for entry in entries:
        run_ids_by_arm.setdefault(entry["arm"], set()).add(entry["run_id"])
    present_arms = sorted(run_ids_by_arm)
    for index, arm_a in enumerate(present_arms):
        for arm_b in present_arms[index + 1 :]:
            if run_ids_by_arm[arm_a] & run_ids_by_arm[arm_b]:
                raise ValueError(f"run identity reused across arms {arm_a} and {arm_b}")

    final_entries = [entry for entry in entries if entry["status"] == "final"]
    if final_entries:
        first_input = final_entries[0]["input_sha256"]
        for entry in final_entries[1:]:
            if entry["input_sha256"] != first_input:
                raise ValueError(
                    f"input digest differs for task {entry['task']} arm {entry['arm']}"
                )
    cost_keys: dict[str, set[str]] = {}
    for entry in final_entries:
        keys = set(entry["cost"])
        arm = entry["arm"]
        if arm in cost_keys and cost_keys[arm] != keys:
            raise ValueError(f"cost fields differ within arm {arm}")
        cost_keys[arm] = keys

    comparisons = {}
    incomplete: list[tuple[str, list[int]]] = []
    current_report, current_missing = _comparison(
        "current", ("candidate", "current"), tasks, seen
    )
    comparisons["current"] = current_report
    if current_missing:
        incomplete.append(("current", current_missing))
    if suite == "drb2" and any(entry["arm"] == "perplexity" for entry in entries):
        perplexity_report, perplexity_missing = _comparison(
            "perplexity", ("candidate", "perplexity"), tasks, seen
        )
        comparisons["perplexity"] = perplexity_report
        if perplexity_missing:
            incomplete.append(("perplexity", perplexity_missing))

    report = {
        "suite": suite,
        "complete": not incomplete,
        "pinned_ids": tasks,
        "comparisons": comparisons,
    }
    if incomplete:
        detail = "; ".join(f"{name} missing {missing}" for name, missing in incomplete)
        raise PairingError(f"{suite} incomplete pairs: {detail}", report=report)
    return report


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Pair final audited DRB runs.")
    parser.add_argument("suite", choices=SUITES)
    parser.add_argument("ledger", help="explicit JSONL run ledger outside product inputs")
    args = parser.parse_args(argv)
    try:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
        report = pair_runs(args.suite, args.ledger, manifest)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"drb_pairs: {error}", file=sys.stderr)
        return 2
    print(json.dumps(report, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
