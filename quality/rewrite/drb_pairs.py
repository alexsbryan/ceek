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
    one record for a ``(suite, task, arm)`` triple.  Lines split only on LF
    with one optional trailing CR; raw Unicode line separators inside JSON
    strings are ordinary characters.  Duplicate keys at any nesting level,
    blank lines and duplicate triples are refused.  Unknown extra fields are
    ignored and never copied into a report or an error message.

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
        ``pair_runs`` accepts the legacy rehearsal key ``usd`` as well;
        ``pair_frozen_runs`` accepts only the trial vocabulary ``searches``,
        ``fetches``, ``rounds``, ``tokens``, ``wall_s`` and ``spend``.
    ``calibration`` (DRB-II only)
        Object with ``valid`` exactly ``true``, a nonempty ``judge`` equal to
        ``conditions.judge``, and ``sha256`` as 64 lowercase hexadecimal
        digits.  It is required on every final DRB-II record and must match
        between paired arms.

    An optional boolean ``budget_breach`` must be absent or ``false``.  No
    non-finite number is accepted anywhere in a record, including conditions,
    settings, calibration or extra fields, whether parsed from JSON (overflow
    such as ``1e400``) or supplied in a mapping.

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

Frozen pairing
    ``pair_frozen_runs(suite, ledger, manifest, *, expected)`` binds a ledger
    to a supervisor-owned execution plan before pairing.  ``expected`` is a
    mapping keyed by ``(arm, task)`` whose values fix ``run_id``,
    ``binary_sha256``, ``input_sha256``, ``conditions`` and
    ``report_sha256``.  For the separate DRB-II Perplexity arm,
    ``binary_sha256`` carries the frozen source artifact digest.  Each final
    ledger record must carry the matching ``binary_sha256`` and match every
    frozen field for its exact arm and task.  Every ledger record identity must
    appear in ``expected`` and every frozen identity must have a ledger record;
    a skipped record leaves the pair incomplete while an absent record is a
    binding refusal.  Absent or extra identities, swaps across tasks or arms,
    changed digests, non-finite values and costs outside the trial vocabulary
    are refused.  Each ledger record is parsed once, and the same pairing
    report shape is returned.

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
TRIAL_COST_KEYS = frozenset(("searches", "fetches", "rounds", "tokens", "wall_s", "spend"))
_REHEARSAL_COST_KEYS = TRIAL_COST_KEYS | frozenset(("usd",))
_FROZEN_FIELDS = ("run_id", "binary_sha256", "input_sha256", "conditions", "report_sha256")


class _Failure(Exception):
    """A safe validation refusal whose message never carries input values."""

    def __init__(self, message):
        super().__init__(message)
        self.message = message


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
    if type(value) is int:
        return value >= 0
    return type(value) is float and math.isfinite(value) and value >= 0


def _is_text(value) -> bool:
    return type(value) is str and value.strip() != ""


def _is_judge(value) -> bool:
    if _is_text(value):
        return True
    return isinstance(value, Mapping) and bool(value)


def _read_manifest(path) -> Mapping:
    try:
        with open(path, "rb") as handle:
            data = handle.read()
        return tomllib.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError):
        raise _Failure("manifest is not valid TOML") from None


def _pin(suite: str, manifest) -> Mapping:
    if suite not in SUITES:
        raise _Failure("unknown suite")
    if manifest is None:
        manifest = _read_manifest(ACCEPTANCE)
    elif isinstance(manifest, (str, os.PathLike)):
        manifest = _read_manifest(manifest)
    if not isinstance(manifest, Mapping):
        raise _Failure("manifest must be a mapping or a TOML path")
    cases = manifest.get("case")
    if not isinstance(cases, Mapping) or not isinstance(cases.get(suite), Mapping):
        raise _Failure(f"manifest has no case.{suite} pin")
    return cases[suite]


def _tasks(suite: str, pin: Mapping) -> list[int]:
    tasks = pin.get("tasks")
    if not isinstance(tasks, list) or not tasks:
        raise _Failure(f"{suite} pin tasks must be a nonempty list")
    if any(not _is_int(task) for task in tasks):
        raise _Failure(f"{suite} pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise _Failure(f"{suite} pin tasks must not contain duplicates")
    return list(tasks)


def _pinned_input(suite: str, pin: Mapping) -> str | None:
    if suite == "drb1":
        digest = pin.get("query_sha256")
        if not _is_digest(digest):
            raise _Failure("drb1 pin query_sha256 must be 64 lowercase hexadecimal digits")
        return digest
    for key in ("input_sha256", "tasks_sha256", "rubrics_sha256"):
        if key in pin:
            digest = pin[key]
            if not _is_digest(digest):
                raise _Failure(f"drb2 pin {key} must be 64 lowercase hexadecimal digits")
            return digest
    return None


def _reject_constant(_value):
    raise _Failure("non-finite number")


def _finite_float(text):
    value = float(text)
    if not math.isfinite(value):
        raise _Failure("non-finite number")
    return value


def _check_finite(value, where: str) -> None:
    stack = [value]
    seen = set()
    while stack:
        item = stack.pop()
        if type(item) is float:
            if not math.isfinite(item):
                raise _Failure(f"{where} contains a non-finite number")
        elif isinstance(item, Mapping):
            ident = id(item)
            if ident not in seen:
                seen.add(ident)
                stack.extend(item.values())
        elif isinstance(item, (list, tuple)):
            ident = id(item)
            if ident not in seen:
                seen.add(ident)
                stack.extend(item)
        elif isinstance(item, (set, frozenset)):
            for entry in item:
                stack.append(entry)


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise _Failure("has duplicate key")
        result[key] = value
    return result


def _parse_line(line: str, number: int) -> dict:
    message = None
    record = None
    try:
        record = json.loads(
            line,
            object_pairs_hook=_unique_object,
            parse_constant=_reject_constant,
            parse_float=_finite_float,
        )
    except _Failure as error:
        message = f"ledger line {number} {error.message}"
    except json.JSONDecodeError:
        message = f"ledger line {number} is not valid JSON"
    except ValueError:
        message = f"ledger line {number} contains a non-finite number"
    if message is not None:
        line = None
        record = None
        raise _Failure(message)
    if not isinstance(record, dict):
        line = None
        record = None
        raise _Failure(f"ledger line {number} must be an object")
    return record


def _decode_ledger(data: bytes):
    try:
        return data.decode("utf-8"), None
    except UnicodeDecodeError:
        return None, "ledger is not valid UTF-8"


def _load_records(ledger) -> list[tuple[int, Mapping]]:
    if isinstance(ledger, (str, os.PathLike)):
        data = Path(ledger).read_bytes()
        text, error = _decode_ledger(data)
        if error is not None:
            data = None
            raise _Failure(error)
        lines = text.split("\n")
        if lines and lines[-1] == "":
            lines.pop()
        records = []
        for number, line in enumerate(lines, 1):
            if line.endswith("\r"):
                line = line[:-1]
            if not line.strip():
                raise _Failure(f"ledger line {number} is empty")
            records.append((number, _parse_line(line, number)))
        return records
    if isinstance(ledger, Mapping):
        raise _Failure("ledger must be a JSONL path or an iterable of records")
    try:
        iterator = iter(ledger)
    except TypeError:
        raise _Failure("ledger must be a JSONL path or an iterable of records") from None
    records = []
    for number, record in enumerate(iterator, 1):
        if not isinstance(record, Mapping):
            raise _Failure(f"ledger record {number} must be an object")
        records.append((number, record))
    return records


def _conditions(value, where: str) -> dict:
    if not isinstance(value, Mapping):
        raise _Failure(f"{where} conditions must be an object")
    budgets = value.get("budgets")
    if not isinstance(budgets, Mapping) or not budgets:
        raise _Failure(f"{where} conditions.budgets must be a nonempty object")
    for key, amount in budgets.items():
        if not isinstance(key, str) or not _KEY.fullmatch(key):
            raise _Failure(f"{where} budget keys must be lowercase identifiers")
        if not _is_number(amount):
            raise _Failure(
                f"{where} conditions.budgets values must be nonnegative finite numbers"
            )
    if not _is_judge(value.get("judge")):
        raise _Failure(
            f"{where} conditions.judge must be a nonempty string or object"
        )
    if not isinstance(value.get("settings"), Mapping):
        raise _Failure(f"{where} conditions.settings must be an object")
    return dict(value)


def _cost(value, where: str, allowed_keys) -> dict:
    if not isinstance(value, Mapping) or not value:
        raise _Failure(f"{where} cost must be a nonempty object")
    for key, amount in value.items():
        if not isinstance(key, str) or not _KEY.fullmatch(key):
            raise _Failure(f"{where} cost keys must be lowercase identifiers")
        if key not in allowed_keys:
            raise _Failure(f"{where} cost contains a key outside the allowed vocabulary")
        if not _is_number(amount):
            raise _Failure(
                f"{where} cost values must be nonnegative finite numbers"
            )
    return dict(value)


def _calibration(value, judge, number: int) -> dict:
    if value is None:
        raise _Failure(f"ledger line {number} is missing calibration")
    if not isinstance(value, Mapping):
        raise _Failure(f"ledger line {number} calibration must be an object")
    if value.get("valid") is not True:
        raise _Failure(f"ledger line {number} calibration is not valid")
    calibration_judge = value.get("judge")
    if not _is_judge(calibration_judge):
        raise _Failure(
            f"ledger line {number} calibration.judge must be a nonempty string or object"
        )
    if _canonical(calibration_judge) != _canonical(judge):
        raise _Failure(f"ledger line {number} calibration judge does not match conditions judge")
    if not _is_digest(value.get("sha256")):
        raise _Failure(
            f"ledger line {number} calibration.sha256 must be 64 lowercase hexadecimal digits"
        )
    return dict(value)


def _validate_record(
    number: int,
    raw: Mapping,
    suite: str,
    pinned: set[int],
    pinned_input: str | None,
    cost_keys,
) -> dict:
    if not isinstance(raw, Mapping):
        raise _Failure(f"ledger line {number} must be an object")
    _check_finite(raw, f"ledger line {number}")
    if raw.get("suite") != suite:
        raise _Failure(f"ledger line {number} suite does not match requested suite")
    task = raw.get("task")
    if not _is_int(task):
        raise _Failure(f"ledger line {number} task must be an integer")
    if task not in pinned:
        raise _Failure(f"ledger line {number} unpinned task id {task}")
    arm = raw.get("arm")
    if not isinstance(arm, str) or arm not in ARMS[suite]:
        raise _Failure(f"ledger line {number} arm must be one of {', '.join(ARMS[suite])}")
    run_id = raw.get("run_id")
    if not _is_text(run_id):
        raise _Failure(f"ledger line {number} run_id must be a nonempty string")
    status = raw.get("status")
    if status not in STATUSES:
        raise _Failure(f"ledger line {number} status must be final, draft or skipped")
    if status == "draft":
        raise _Failure(f"ledger line {number} task {task} arm {arm} is a stale draft")
    if status == "skipped":
        return {
            "line": number,
            "task": task,
            "arm": arm,
            "run_id": run_id,
            "status": "skipped",
        }

    if raw.get("audited") is not True:
        raise _Failure(f"ledger line {number} task {task} arm {arm} final run is not audited")
    report_digest = raw.get("report_sha256")
    if not _is_digest(report_digest):
        raise _Failure(
            f"ledger line {number} task {task} arm {arm} report_sha256 must be "
            "64 lowercase hexadecimal digits"
        )
    outcome = raw.get("outcome")
    if outcome not in OUTCOMES:
        raise _Failure(
            f"ledger line {number} task {task} arm {arm} outcome must be ok, unknown or blocked"
        )
    input_digest = raw.get("input_sha256")
    if not _is_digest(input_digest):
        raise _Failure(
            f"ledger line {number} task {task} arm {arm} input_sha256 must be "
            "64 lowercase hexadecimal digits"
        )
    if pinned_input is not None and input_digest != pinned_input:
        raise _Failure(f"ledger line {number} input digest does not match the {suite} pin")
    conditions = _conditions(raw.get("conditions"), f"ledger line {number}")
    cost = _cost(raw.get("cost"), f"ledger line {number}", cost_keys)
    if "budget_breach" in raw:
        if type(raw["budget_breach"]) is not bool:
            raise _Failure(f"ledger line {number} budget_breach must be a boolean")
        if raw["budget_breach"]:
            raise _Failure(f"ledger line {number} task {task} arm {arm} records a budget breach")
    for key, amount in cost.items():
        limit = conditions["budgets"].get(key)
        if limit is not None and amount > limit:
            raise _Failure(f"ledger line {number} task {task} arm {arm} cost exceeds budget")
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
            raise _Failure(
                f"conditions differ for task {task} between {arm_a} and {arm_b}"
            )
        if first["calibration"] is not None or second["calibration"] is not None:
            if _canonical(first["calibration"]) != _canonical(second["calibration"]):
                raise _Failure(
                    f"calibration differs for task {task} between {arm_a} and {arm_b}"
                )
        if first["run_id"] == second["run_id"]:
            raise _Failure(
                f"run identity reused for task {task} between {arm_a} and {arm_b}"
            )
        if first["report_sha256"] == second["report_sha256"]:
            raise _Failure(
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


def _validate_loaded(suite: str, loaded, manifest, cost_keys, *, pin=None):
    if suite not in SUITES:
        raise _Failure("unknown suite")
    if pin is None:
        pin = _pin(suite, manifest)
    tasks = _tasks(suite, pin)
    pinned = set(tasks)
    pinned_input = _pinned_input(suite, pin)

    entries = []
    seen: dict[tuple[int, str], dict] = {}
    for number, raw in loaded:
        entry = _validate_record(number, raw, suite, pinned, pinned_input, cost_keys)
        key = (entry["task"], entry["arm"])
        if key in seen:
            raise _Failure(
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
                raise _Failure(f"run identity reused across arms {arm_a} and {arm_b}")

    final_entries = [entry for entry in entries if entry["status"] == "final"]
    if final_entries:
        first_input = final_entries[0]["input_sha256"]
        for entry in final_entries[1:]:
            if entry["input_sha256"] != first_input:
                raise _Failure(
                    f"input digest differs for task {entry['task']} arm {entry['arm']}"
                )
    cost_keys_by_arm: dict[str, set[str]] = {}
    for entry in final_entries:
        keys = set(entry["cost"])
        arm = entry["arm"]
        if arm in cost_keys_by_arm and cost_keys_by_arm[arm] != keys:
            raise _Failure(f"cost fields differ within arm {arm}")
        cost_keys_by_arm[arm] = keys
    return tasks, entries, seen


def _build_report(suite: str, tasks: list[int], entries: list[dict], seen: dict) -> dict:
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


def _pair_runs_impl(suite: str, ledger, manifest=None) -> dict:
    loaded = _load_records(ledger)
    tasks, entries, seen = _validate_loaded(suite, loaded, manifest, _REHEARSAL_COST_KEYS)
    return _build_report(suite, tasks, entries, seen)


def _expected_bindings(suite: str, expected, pinned: set[int]) -> dict:
    if not isinstance(expected, Mapping):
        raise _Failure("expected must be a mapping")
    bindings = {}
    for key, value in expected.items():
        if not isinstance(key, tuple) or len(key) != 2:
            raise _Failure("expected keys must be (arm, task) pairs")
        arm, task = key
        if not isinstance(arm, str) or arm not in ARMS[suite]:
            raise _Failure("expected arm is not allowed for this suite")
        if not _is_int(task) or task not in pinned:
            raise _Failure("expected task is not pinned for this suite")
        if key in bindings:
            raise _Failure("duplicate expected identity")
        if not isinstance(value, Mapping):
            raise _Failure("expected value must be an object")
        _check_finite(value, "expected entry")
        for field in _FROZEN_FIELDS:
            if field not in value:
                raise _Failure(f"expected value is missing {field}")
        run_id = value["run_id"]
        if not _is_text(run_id):
            raise _Failure("expected run_id must be a nonempty string")
        binary = value["binary_sha256"]
        if not _is_digest(binary):
            raise _Failure("expected binary_sha256 must be 64 lowercase hexadecimal digits")
        input_digest = value["input_sha256"]
        if not _is_digest(input_digest):
            raise _Failure("expected input_sha256 must be 64 lowercase hexadecimal digits")
        report_digest = value["report_sha256"]
        if not _is_digest(report_digest):
            raise _Failure("expected report_sha256 must be 64 lowercase hexadecimal digits")
        conditions = _conditions(value["conditions"], "expected entry")
        bindings[key] = {
            "run_id": run_id,
            "binary_sha256": binary,
            "input_sha256": input_digest,
            "conditions": conditions,
            "report_sha256": report_digest,
        }
    return bindings


def _pair_frozen_runs_impl(suite: str, ledger, manifest, expected) -> dict:
    if suite not in SUITES:
        raise _Failure("unknown suite")
    loaded = _load_records(ledger)
    pin = _pin(suite, manifest)
    tasks = _tasks(suite, pin)
    pinned = set(tasks)
    bindings = _expected_bindings(suite, expected, pinned)
    validated_tasks, entries, seen = _validate_loaded(
        suite, loaded, manifest, TRIAL_COST_KEYS, pin=pin
    )

    matched = set()
    for (number, raw), entry in zip(loaded, entries):
        key = (entry["arm"], entry["task"])
        if key not in bindings:
            raise _Failure(
                f"ledger line {number} task {entry['task']} arm {entry['arm']} "
                "has no frozen binding"
            )
        if entry["status"] != "final":
            continue
        binding = bindings[key]
        arm = entry["arm"]
        task = entry["task"]
        binary = raw.get("binary_sha256")
        if not _is_digest(binary):
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} binary_sha256 must be "
                "64 lowercase hexadecimal digits"
            )
        if binary != binding["binary_sha256"]:
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} binary digest "
                "does not match frozen binding"
            )
        if entry["run_id"] != binding["run_id"]:
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} run identity "
                "does not match frozen binding"
            )
        if entry["input_sha256"] != binding["input_sha256"]:
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} input digest "
                "does not match frozen binding"
            )
        if _canonical(entry["conditions"]) != _canonical(binding["conditions"]):
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} conditions "
                "do not match frozen binding"
            )
        if entry["report_sha256"] != binding["report_sha256"]:
            raise _Failure(
                f"ledger line {number} task {task} arm {arm} report digest "
                "does not match frozen binding"
            )
        matched.add(key)

    for key in bindings:
        if key in matched:
            continue
        arm, task = key
        if (task, arm) in seen:
            continue
        raise _Failure(
            f"frozen binding for task {task} arm {arm} has no ledger record"
        )
    return _build_report(suite, validated_tasks, entries, seen)


def pair_runs(suite: str, ledger, manifest=None) -> dict:
    """Validate a DRB ledger and return its paired task summary.

    ``suite`` is ``"drb1"`` or ``"drb2"``.  ``ledger`` is a JSONL path or an
    iterable of record mappings.  ``manifest`` is a parsed ``acceptance.toml``
    mapping, a path to it, or ``None`` to read the production pin.

    JSONL splits only on LF with one optional trailing CR, and duplicate keys
    at any nesting level are refused.  Raises ``OSError`` when a path is
    missing and ``ValueError`` for any validation or pairing refusal.  An
    incomplete pair raises ``PairingError`` with a partial ``report`` naming
    paired and missing IDs.  Only a safe refusal description is retained.
    """
    message = None
    report = None
    incomplete = False
    try:
        return _pair_runs_impl(suite, ledger, manifest)
    except PairingError as error:
        message = str(error)
        report = error.report
        incomplete = True
    except _Failure as error:
        message = error.message
    suite = None
    ledger = None
    manifest = None
    if message is not None:
        if incomplete:
            raise PairingError(message, report=report)
        raise ValueError(message)


def pair_frozen_runs(suite: str, ledger, manifest=None, *, expected) -> dict:
    """Bind a ledger to a supervisor-owned frozen execution plan, then pair.

    ``expected`` is a mapping keyed by ``(arm, task)`` whose values fix
    ``run_id``, ``binary_sha256``, ``input_sha256``, ``conditions`` and
    ``report_sha256``.  For the separate DRB-II Perplexity arm,
    ``binary_sha256`` carries the frozen source artifact digest.  Every final
    ledger record must match its exact arm and task binding, every frozen
    identity must have a final ledger record, and trial costs may use only
    ``searches``, ``fetches``, ``rounds``, ``tokens``, ``wall_s`` and
    ``spend``.  Each ledger record is read once; duplicate JSON keys and
    ambiguous line splitting are refused by the shared parser.  Returns the
    same report shape as ``pair_runs`` and retains only safe diagnostics.
    """
    message = None
    report = None
    incomplete = False
    try:
        return _pair_frozen_runs_impl(suite, ledger, manifest, expected)
    except PairingError as error:
        message = str(error)
        report = error.report
        incomplete = True
    except _Failure as error:
        message = error.message
    suite = None
    ledger = None
    manifest = None
    expected = None
    if message is not None:
        if incomplete:
            raise PairingError(message, report=report)
        raise ValueError(message)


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
