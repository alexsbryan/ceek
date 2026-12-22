"""Bind a final DRB-II flight to the calibrated eight-draw scoring protocol.

This module is a local, offline adapter between ``drb_pairs.py`` and the
recorded DRB-II scoring instruments.  It never calls a model, a judge or the
network.  Standard library only.

Pins and instruments
    ``manifest`` is a parsed ``acceptance.toml`` mapping, a path to it, or
    ``None`` to read ``quality/rewrite/acceptance.toml``.  The pin lives at
    ``manifest["case"]["drb2"]`` and supplies the ordered eight ``tasks``.

    ``instruments`` is an explicit mapping.  Required keys:

    - ``tasks_and_rubrics``: the external ``tasks_and_rubrics.jsonl`` file.
      Its bytes must hash to an explicitly supplied SHA-256 pin (descriptor
      ``{"path": ..., "sha256": ...}`` or ``instruments["digests"]
      ["tasks_and_rubrics"]``).  Selected pinned draws are validated through
      ``drb_inputs.load_tasks``; unselected records are ignored.  Rubric text
      is never read into the report or an error message and is never used for
      retrieval.
    - ``scorer``: the historical ``drb2-score.py`` instrument.  Its bytes must
      hash to an explicitly supplied SHA-256 pin.  Its module-level constants
      are read and preserved:

      ``SELECTED_IDS``
          The ordered eight draw IDs; must equal the pinned task list.
      ``BOOTSTRAP_N``
          Positive integer number of paired bootstrap resamples.
      ``BOOTSTRAP_SEED_STRING``
          Nonempty seed string for the historical deterministic bootstrap.
      ``INTERVAL_LEVEL``
          Finite confidence level strictly between zero and one.

    - ``scores``: recorded per-arm scorer output.  A mapping with required
      arms ``candidate`` and ``current``, and an optional ``perplexity`` arm
      when a separate Perplexity comparison exists.  Each value is a path to
      a JSON/JSONL file (a list, or an object with a ``tasks`` or ``rows``
      list) or an iterable of row mappings.  Each row needs an integer ``id``
      from the pinned draws and a finite nonnegative ``total_score``.  Rows
      may arrive in any order; duplicates, unpinned IDs, missing draws and
      non-finite values are refused.  Extra fields are ignored and never
      echoed.

    Optional keys:

    - ``digests``: mapping of instrument names to expected 64 lowercase
      hexadecimal SHA-256 values.  ``tasks_and_rubrics`` and ``scorer`` must
      carry an explicit digest either here or in their descriptor.  A
      ``rubrics_sha256`` value on the DRB-II pin, if present, must agree with
      the tasks-and-rubrics file digest.
    - ``intervals``: mapping of comparison name (``current`` and/or
      ``perplexity``) to a recorded historical paired interval.  Each interval
      is an object with finite numbers ``lower`` and ``upper`` and
      ``lower <= upper``; an optional ``level`` must be strictly between zero
      and one.  When a Perplexity comparison is present, its original paired
      interval is required.
    - ``calibration``: an optional explicit calibration instrument (path or
      descriptor, with an explicit digest).  It must be a JSON object with
      ``valid`` exactly ``true``, the same ``judge`` as the ledger calibration
      and the same 64 hexadecimal ``sha256`` digest.

    Missing or unreadable instrument files, digest mismatches and invalid
    instruments raise ``InstrumentError`` (a ``ValueError`` subclass) with a
    named message that never includes grading material.

Pairing and scoring
    ``ledger`` is a final paired DRB-II run ledger (JSONL path or iterable),
    validated by ``drb_pairs.pair_runs``.  All eight pinned draws must be
    complete final pairs with equal conditions, equal calibration and distinct
    audited report digests.  This adapter additionally requires the complete
    conditions object and calibration object to be identical across all
    final records, so a budget or judge changed together on both arms of one
    draw is refused rather than averaged into the comparison.

    The report keeps candidate against the control (``current``) separate
    from candidate against ``perplexity``.  Per comparison it reports:

    - ``arms``: per-arm ordered per-task rows (``id``, ``total_score``,
      ``outcome``, ``blocked``, ``report_sha256``), unrounded mean
      ``total_score`` over all eight paired draws, ``blocked`` IDs and
      ``blocked_rate`` (blocked pairs divided by paired draws), and separate
      arm costs copied from the pairing report.
    - ``tasks``: per-draw candidate total, opponent total and difference.
    - ``metrics``: unrounded ``total_score`` (``at_least``) and
      ``blocked_rate`` (``at_most``) comparisons.
    - ``paired_mean_difference``: candidate mean minus opponent mean.
    - ``paired_interval``: the historical deterministic paired bootstrap
      interval over per-draw differences, using ``BOOTSTRAP_N``,
      ``BOOTSTRAP_SEED_STRING`` and ``INTERVAL_LEVEL`` from the scorer
      instrument.
    - ``historical_interval``: the validated recorded interval for that
      comparison, or ``None`` when none was supplied for ``current``.
    - ``qualifies``, ``tie`` and ``verdict`` (``met`` when both metrics
      qualify, otherwise ``failed``).

    The control comparison decides the top-level ``qualifies``, ``tie`` and
    ``verdict``.  The Perplexity comparison is always marked
    ``used_for_comparison = false`` and can never fill the control slot; its
    verdict and interval are reported separately and ``competitor_reported``
    records whether it was present.  A Perplexity win is optional.

    A missing pair, skipped task, draft, uncalibrated record, mismatched
    budget, altered draw, missing score, non-finite score or invalid interval
    is refused with ``ValueError`` (``InstrumentError`` for instruments).
    Reports and errors never echo rubric, reference, judge or extra input
    values.

Frozen scoring
    ``score_frozen_drb2(ledger, instruments, manifest=None)`` is the strict
    entry point for a flight.  It keeps the instrument shapes and metric math
    of ``score_drb2``, with these additional requirements:

    - Every TotalScore row must carry its original ``id``, ``arm``,
      ``run_id`` and ``report_sha256`` from the grading call.  Each row is
      matched against the validated final ledger record for its (arm, task)
      before any summary or verdict is calculated.  A swapped, unbound or
      stale row is refused with ``ValueError`` instead of borrowing the
      ledger digest.
    - The actual calibration instrument file is required, not optional, and
      must carry an explicit SHA-256 pin through ``instruments["digests"]
      ["calibration"]`` or a descriptor.  Its JSON object must have
      ``valid`` exactly ``true``, the same ``judge`` and the same
      ``sha256`` as every final ledger record.  A self-asserted ``valid``
      boolean on the ledger is never enough.  The instrument file's pinned
      digest is checked against its exact bytes.
    - When a separate Perplexity comparison is present, its recorded
      historical interval must reproduce the deterministic paired bootstrap
      over the pinned draws using the scorer's ``BOOTSTRAP_N``,
      ``BOOTSTRAP_SEED_STRING`` and ``INTERVAL_LEVEL``.  If the recorded
      interval carries a ``level``, it must equal ``INTERVAL_LEVEL``.
      Bounds are compared with half a unit of the last recorded decimal
      place as tolerance (for example 0.05 for a bound recorded as 9.9 or
      0.005 for 9.95; an integer bound is recorded to the unit).  A tiny
      binary floating-point floor is included when a bound is recorded at
      full float precision, so the tolerance expresses publication rounding
      and is not an absolute tolerance.  An impossible or differently
      defined historical interval is refused with ``InstrumentError``.

    The old ``score_drb2`` rehearsal API is unchanged and remains unbound;
    it still accepts score rows keyed only by task ID and an optional
    calibration instrument.

CLI
    ``python3 quality/rewrite/drbtwo.py <ledger.jsonl> --tasks-and-rubrics
    <file> --scorer <file> --digest NAME=SHA256 ... --scores ARM=PATH ...
    [--interval NAME=LO,HI ...] [--intervals <json>] [--calibration <json>]``
    reads ``quality/rewrite/acceptance.toml`` as its only production pin,
    writes one JSON report to stdout and exits 0.  Any validation or I/O
    failure writes a short message to stderr, writes nothing to stdout and
    exits 2.
"""

from __future__ import annotations

import argparse
import ast
import hashlib
import json
import math
import os
import random
import re
import sys
import tomllib
from collections.abc import Mapping
from decimal import Decimal
from pathlib import Path

from drb_inputs import load_tasks
from drb_pairs import pair_runs

ACCEPTANCE = Path(__file__).resolve().with_name("acceptance.toml")
SUITE = "drb2"
ARMS = ("candidate", "current")
ALL_ARMS = ("candidate", "current", "perplexity")
COMPARISONS = ("current", "perplexity")
_SHA256 = re.compile(r"[0-9a-f]{64}")
_REQUIRED_SCORER_CONSTANTS = (
    "SELECTED_IDS",
    "BOOTSTRAP_N",
    "BOOTSTRAP_SEED_STRING",
    "INTERVAL_LEVEL",
)


class InstrumentError(ValueError):
    """A named refusal for a missing, unreadable or mismatched instrument."""


class _DuplicateKey(ValueError):
    """A JSON object repeated a key at some nesting level."""


def _is_int(value) -> bool:
    return type(value) is int


def _is_number(value) -> bool:
    return type(value) in (int, float) and math.isfinite(value)


def _is_digest(value) -> bool:
    return type(value) is str and _SHA256.fullmatch(value) is not None


def _is_text(value) -> bool:
    return type(value) is str and value.strip() != ""


def _canonical(value) -> str:
    return json.dumps(value, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _pin(manifest) -> Mapping:
    if manifest is None:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
    elif isinstance(manifest, (str, os.PathLike)):
        with open(manifest, "rb") as handle:
            manifest = tomllib.load(handle)
    if not isinstance(manifest, Mapping):
        raise ValueError("manifest must be a mapping or a TOML path")
    cases = manifest.get("case")
    if not isinstance(cases, Mapping) or not isinstance(cases.get(SUITE), Mapping):
        raise ValueError("manifest has no case.drb2 pin")
    return cases[SUITE]


def _pinned(manifest: Mapping) -> tuple[list[int], str | None]:
    pin = _pin(manifest)
    tasks = pin.get("tasks")
    if not isinstance(tasks, list) or not tasks:
        raise ValueError("drb2 pin tasks must be a nonempty list")
    if any(not _is_int(task) for task in tasks):
        raise ValueError("drb2 pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise ValueError("drb2 pin tasks must not contain duplicates")
    digest = pin.get("rubrics_sha256")
    if digest is not None and not _is_digest(digest):
        raise ValueError("drb2 pin rubrics_sha256 must be 64 lowercase hexadecimal digits")
    return list(tasks), digest


def _resolve_instrument(
    name: str,
    value,
    digests: Mapping | None,
    *,
    require_digest: bool = False,
) -> tuple[Path, bytes, str]:
    expected = None
    if isinstance(value, Mapping):
        if "path" not in value:
            raise InstrumentError(f"missing instrument path: {name}")
        path_value = value.get("path")
        if "sha256" in value:
            expected = value["sha256"]
            if not _is_digest(expected):
                raise InstrumentError(
                    f"instrument {name} sha256 must be 64 lowercase hexadecimal digits"
                )
    else:
        path_value = value
    if isinstance(digests, Mapping) and name in digests:
        pinned_digest = digests[name]
        if not _is_digest(pinned_digest):
            raise InstrumentError(
                f"instrument {name} pinned sha256 must be 64 lowercase hexadecimal digits"
            )
        if expected is not None and expected != pinned_digest:
            raise InstrumentError(f"instrument {name} has conflicting sha256 pins")
        expected = pinned_digest
    if require_digest and expected is None:
        raise InstrumentError(f"instrument {name} requires an explicit sha256 pin")
    if not isinstance(path_value, (str, os.PathLike)):
        raise InstrumentError(f"missing instrument: {name}")
    path = Path(path_value)
    if not path.is_file():
        raise InstrumentError(f"missing instrument file: {name} ({path})")
    try:
        data = path.read_bytes()
    except OSError:
        raise InstrumentError(f"missing instrument file: {name} ({path})") from None
    actual = _sha256(data)
    if expected is not None and actual != expected:
        raise InstrumentError(
            f"instrument {name} sha256 mismatch: expected {expected}, got {actual}"
        )
    return path, data, actual


def _module_constants(name: str, data: bytes, wanted: tuple[str, ...]) -> dict:
    try:
        source = data.decode("utf-8")
    except UnicodeDecodeError:
        source = None
    if source is None:
        raise InstrumentError(f"instrument {name} is not valid Python")
    try:
        tree = ast.parse(source)
    except SyntaxError:
        tree = None
    if tree is None:
        raise InstrumentError(f"instrument {name} is not valid Python")
    found = {}
    for node in tree.body:
        target = None
        value = None
        if isinstance(node, ast.Assign) and len(node.targets) == 1:
            target, value = node.targets[0], node.value
        elif isinstance(node, ast.AnnAssign) and node.value is not None:
            target, value = node.target, node.value
        if isinstance(target, ast.Name) and target.id in wanted:
            try:
                literal = ast.literal_eval(value)
            except (ValueError, TypeError):
                literal = None
                failed = True
            else:
                failed = False
            if failed:
                raise InstrumentError(
                    f"instrument {name} constant {target.id} is not a literal"
                )
            found[target.id] = literal
    for key in wanted:
        if key not in found:
            raise InstrumentError(f"instrument {name} missing constant {key}")
    return found


def _load_json_object(name: str, data: bytes) -> dict:
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = None
    if text is None:
        raise InstrumentError(f"instrument {name} is not valid JSON")
    try:
        value = json.loads(text)
    except json.JSONDecodeError:
        value = None
        error = f"instrument {name} is not valid JSON"
    else:
        error = None
    if error is not None:
        raise InstrumentError(error)
    if not isinstance(value, dict):
        raise InstrumentError(f"instrument {name} must be a JSON object")
    return value


def _reject_constant(_value):
    raise ValueError("non-finite number")


def _reject_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise _DuplicateKey("duplicate key")
        result[key] = value
    return result


def _parse_jsonl(text: str, label: str) -> list[Mapping]:
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    rows = []
    for number, line in enumerate(lines, 1):
        if line.endswith("\r"):
            line = line[:-1]
        if not line.strip():
            raise ValueError(f"{label} line {number} is empty")
        try:
            record = json.loads(
                line,
                parse_constant=_reject_constant,
                object_pairs_hook=_reject_duplicate_keys,
            )
        except json.JSONDecodeError:
            record = None
            error = f"{label} line {number} is not valid JSON"
        except _DuplicateKey:
            record = None
            error = f"{label} line {number} contains a duplicate key"
        except ValueError:
            record = None
            error = f"{label} line {number} contains a non-finite number"
        else:
            error = None
        if error is not None:
            raise ValueError(error)
        if not isinstance(record, dict):
            raise ValueError(f"{label} line {number} must be an object")
        rows.append(record)
    return rows


def _rows_from_value(value, label: str) -> list[Mapping]:
    if isinstance(value, Mapping):
        if "tasks" in value:
            rows = value["tasks"]
        elif "rows" in value:
            rows = value["rows"]
        else:
            rows = [value]
        if not isinstance(rows, list):
            raise ValueError(f"{label} tasks/rows must be a list")
        return rows
    if isinstance(value, list):
        return value
    raise ValueError(f"{label} must be a list of rows")


def _load_score_source(source, label: str) -> tuple[list[Mapping], dict]:
    if isinstance(source, (str, os.PathLike)):
        path = Path(source)
        if not path.is_file():
            raise InstrumentError(f"missing score input {label} ({path})")
        try:
            data = path.read_bytes()
        except OSError:
            raise InstrumentError(f"missing score input {label} ({path})") from None
        provenance = {"path": str(path), "sha256": _sha256(data), "bytes": len(data)}
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            text = None
        if text is None:
            raise ValueError(f"{label} is not valid UTF-8")
        duplicate = False
        nonfinite = False
        invalid_json = False
        value = None
        try:
            value = json.loads(
                text,
                parse_constant=_reject_constant,
                object_pairs_hook=_reject_duplicate_keys,
            )
        except json.JSONDecodeError:
            invalid_json = True
        except _DuplicateKey:
            duplicate = True
        except ValueError:
            nonfinite = True
        if duplicate:
            raise ValueError(f"{label} contains a duplicate key")
        if nonfinite:
            raise ValueError(f"{label} contains a non-finite number")
        if invalid_json:
            rows = _parse_jsonl(text, label)
        else:
            rows = _rows_from_value(value, label)
        return rows, provenance
    if isinstance(source, Mapping):
        return _rows_from_value(source, label), {"rows": True}
    if isinstance(source, (str, bytes)) or source is None:
        raise InstrumentError(f"missing score input {label}")
    try:
        rows = list(source)
    except TypeError:
        raise InstrumentError(f"missing score input {label}") from None
    return rows, {"rows": True}


def _score_rows(source, tasks: list[int], label: str) -> tuple[dict[int, float], dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    totals: dict[int, float] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = row.get("id")
        if not _is_int(task):
            raise ValueError(f"{label} row {number} id must be an integer")
        if task in totals:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        score = row.get("total_score")
        if not _is_number(score) or score < 0:
            raise ValueError(
                f"{label} task {task} total_score must be a finite nonnegative number"
            )
        totals[task] = float(score)
    missing = [task for task in tasks if task not in totals]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return totals, provenance


def _load_records(ledger) -> list[Mapping]:
    if isinstance(ledger, (str, os.PathLike)):
        data = Path(ledger).read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            text = None
        if text is None:
            raise ValueError("ledger is not valid UTF-8")
        return _parse_jsonl(text, "ledger")
    if isinstance(ledger, Mapping):
        raise ValueError("ledger must be a JSONL path or an iterable of records")
    try:
        iterator = iter(ledger)
    except TypeError:
        iterator = None
    if iterator is None:
        raise ValueError("ledger must be a JSONL path or an iterable of records")
    records = []
    for number, record in enumerate(iterator, 1):
        if not isinstance(record, Mapping):
            raise ValueError(f"ledger record {number} must be an object")
        records.append(dict(record))
    return records


def _binding_index(records: list[Mapping], tasks: list[int]) -> dict:
    """Index validated final ledger records by (arm, task) for score binding."""
    pinned = set(tasks)
    index = {}
    for record in records:
        if not isinstance(record, Mapping) or record.get("status") != "final":
            continue
        task = record.get("task")
        arm = record.get("arm")
        if task in pinned and arm in ALL_ARMS:
            index[(arm, task)] = {
                "run_id": record.get("run_id"),
                "report_sha256": record.get("report_sha256"),
            }
    return index


def _row_binding(row: Mapping, label: str, task: int, expected_arm: str, index: Mapping) -> dict:
    arm = row.get("arm")
    if arm != expected_arm:
        raise ValueError(f"{label} task {task} arm does not match the expected arm")
    run_id = row.get("run_id")
    if not _is_text(run_id):
        raise ValueError(f"{label} task {task} run_id must be a nonempty string")
    report = row.get("report_sha256")
    if not _is_digest(report):
        raise ValueError(
            f"{label} task {task} report_sha256 must be 64 lowercase hexadecimal digits"
        )
    bound = index.get((expected_arm, task))
    if bound is None:
        raise ValueError(f"{label} task {task} has no validated ledger record")
    if bound["run_id"] != run_id:
        raise ValueError(f"{label} task {task} run_id does not match the validated ledger")
    if bound["report_sha256"] != report:
        raise ValueError(
            f"{label} task {task} report_sha256 does not match the validated ledger"
        )
    return {"arm": arm, "run_id": run_id, "report_sha256": report}


def _frozen_score_rows(
    source, tasks: list[int], label: str, arm: str, index: Mapping
) -> tuple[dict[int, float], dict, dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    totals: dict[int, float] = {}
    bindings: dict[int, dict] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = row.get("id")
        if not _is_int(task):
            raise ValueError(f"{label} row {number} id must be an integer")
        if task in totals:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        score = row.get("total_score")
        if not _is_number(score) or score < 0:
            raise ValueError(
                f"{label} task {task} total_score must be a finite nonnegative number"
            )
        bindings[task] = _row_binding(row, label, task, arm, index)
        totals[task] = float(score)
    missing = [task for task in tasks if task not in totals]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return totals, provenance, bindings


def _check_uniformity(records: list[Mapping]) -> tuple[dict, dict]:
    conditions = None
    calibration = None
    for record in records:
        if record.get("status") != "final":
            continue
        current_conditions = record.get("conditions")
        current_calibration = record.get("calibration")
        if conditions is None:
            conditions = current_conditions
        elif _canonical(current_conditions) != _canonical(conditions):
            raise ValueError("conditions differ across tasks")
        if calibration is None:
            calibration = current_calibration
        elif _canonical(current_calibration) != _canonical(calibration):
            raise ValueError("calibration differs across tasks")
    if not isinstance(calibration, Mapping):
        raise ValueError("missing calibration")
    return dict(conditions), dict(calibration)


def _validate_interval(name: str, value) -> dict:
    if not isinstance(value, Mapping):
        raise InstrumentError(f"invalid interval for {name}: must be an object")
    lower = value.get("lower")
    upper = value.get("upper")
    if not _is_number(lower) or not _is_number(upper):
        raise InstrumentError(
            f"invalid interval for {name}: lower and upper must be finite numbers"
        )
    if lower > upper:
        raise InstrumentError(f"invalid interval for {name}: lower exceeds upper")
    clean = {"lower": float(lower), "upper": float(upper)}
    if "level" in value:
        level = value["level"]
        if not _is_number(level) or not (0.0 < level < 1.0):
            raise InstrumentError(
                f"invalid interval for {name}: level must be strictly between zero and one"
            )
        clean["level"] = float(level)
    if "method" in value:
        method = value["method"]
        if not _is_text(method):
            raise InstrumentError(f"invalid interval for {name}: method must be a nonempty string")
        clean["method"] = method
    return clean


def _recorded_tolerance(value) -> float:
    """Half a unit in the last recorded decimal place, plus a binary floor.

    ``Decimal(str(value))`` keeps the precision a JSON number was recorded
    with (for example 9.9 has a 0.1 quantum and 9.95 has a 0.01 quantum).
    An integer is recorded to the unit.  The binary floor only covers float
    representation noise when a bound carries full float precision.
    """
    recorded = Decimal(str(value))
    decimal_half = Decimal(1).scaleb(recorded.as_tuple().exponent) / 2
    try:
        binary_floor = Decimal(str(math.ulp(float(value)) * 4))
    except (OverflowError, ValueError):
        binary_floor = Decimal(0)
    return float(max(decimal_half, binary_floor))


def _matches_recorded_precision(recorded, recomputed) -> bool:
    return abs(float(recorded) - float(recomputed)) <= _recorded_tolerance(recorded)


def _check_reproduced_interval(
    name: str,
    historical: Mapping,
    raw_interval: Mapping,
    paired_interval: Mapping,
    level: float,
) -> None:
    if "level" in historical and float(historical["level"]) != float(level):
        raise InstrumentError(
            f"historical interval for {name} level does not match the scorer instrument"
        )
    if "n_resamples" in raw_interval and raw_interval["n_resamples"] != paired_interval["n_resamples"]:
        raise InstrumentError(
            f"historical interval for {name} n_resamples does not match the scorer instrument"
        )
    if "seed" in raw_interval and raw_interval["seed"] != paired_interval["seed"]:
        raise InstrumentError(
            f"historical interval for {name} seed does not match the scorer instrument"
        )
    if "seed_string" in raw_interval and raw_interval["seed_string"] != paired_interval["seed_string"]:
        raise InstrumentError(
            f"historical interval for {name} seed string does not match the scorer instrument"
        )
    if not _matches_recorded_precision(
        raw_interval["lower"], paired_interval["lower"]
    ) or not _matches_recorded_precision(
        raw_interval["upper"], paired_interval["upper"]
    ):
        raise InstrumentError(
            f"historical interval for {name} does not match recomputed paired interval"
        )


def _bootstrap_seed(seed_string: str) -> int:
    return int(hashlib.sha256(seed_string.encode()).hexdigest()[:8], 16)


def paired_bootstrap(differences: list[float], n: int, seed: int, level: float):
    """Historical deterministic paired bootstrap over draw differences."""
    rng = random.Random(seed)
    size = len(differences)
    means = []
    for _ in range(n):
        total = 0.0
        for _draw in range(size):
            total += differences[rng.randrange(size)]
        means.append(total / size)
    means.sort()
    alpha = (1.0 - level) / 2.0
    lo_index = max(0, min(len(means) - 1, int(alpha * len(means))))
    hi_index = max(0, min(len(means) - 1, int((1.0 - alpha) * len(means)) - 1))
    return means[lo_index], means[hi_index]


def _metric(candidate, opponent, requirement: str) -> dict:
    qualifies = candidate >= opponent if requirement == "at_least" else candidate <= opponent
    return {
        "requirement": requirement,
        "candidate": candidate,
        "opponent": opponent,
        "delta": candidate - opponent,
        "qualifies": qualifies,
    }


def _arm_summary(
    arm: str,
    tasks: list[int],
    totals: Mapping[int, float],
    pairing_comparison: Mapping,
    outcomes: Mapping[int, str],
    bindings: Mapping[int, Mapping] | None = None,
) -> dict:
    arm_pairing = pairing_comparison["arms"][arm]
    reports = pairing_comparison["reports"][arm]
    blocked_ids = list(arm_pairing["blocked"])
    blocked = set(blocked_ids)
    rows = []
    for task in tasks:
        if bindings is None:
            row = {
                "id": task,
                "total_score": totals[task],
                "outcome": outcomes[task],
                "blocked": task in blocked,
                "report_sha256": reports.get(str(task)),
            }
        else:
            bound = bindings[task]
            row = {
                "id": task,
                "total_score": totals[task],
                "outcome": outcomes[task],
                "blocked": task in blocked,
                "arm": bound["arm"],
                "run_id": bound["run_id"],
                "report_sha256": bound["report_sha256"],
            }
        rows.append(row)
    mean = sum(totals[task] for task in tasks) / len(tasks)
    return {
        "paired": list(tasks),
        "missing": list(arm_pairing["missing"]),
        "unknown": list(arm_pairing["unknown"]),
        "blocked": blocked_ids,
        "blocked_rate": len(blocked_ids) / len(tasks),
        "mean_total_score": mean,
        "costs": dict(arm_pairing["costs"]),
        "tasks": rows,
    }


def _comparison_report(
    name: str,
    opponent: str,
    tasks: list[int],
    pairing_comparison: Mapping,
    score_by_arm: Mapping[str, Mapping[int, float]],
    constants: Mapping,
    interval,
    *,
    require_interval: bool,
    bindings_by_arm: Mapping[str, Mapping[int, Mapping]] | None = None,
    reproduce_interval: bool = False,
) -> dict:
    candidate = "candidate"
    outcomes = {}
    for arm in (candidate, opponent):
        arm_pairing = pairing_comparison["arms"][arm]
        unknown = set(arm_pairing["unknown"])
        blocked = set(arm_pairing["blocked"])
        outcomes[arm] = {
            task: ("blocked" if task in blocked else "unknown" if task in unknown else "ok")
            for task in tasks
        }
    bindings_by_arm = bindings_by_arm or {}
    arms = {
        arm: _arm_summary(
            arm,
            tasks,
            score_by_arm[arm],
            pairing_comparison,
            outcomes[arm],
            bindings_by_arm.get(arm),
        )
        for arm in (candidate, opponent)
    }
    differences = [
        score_by_arm[candidate][task] - score_by_arm[opponent][task] for task in tasks
    ]
    paired_rows = []
    for task, difference in zip(tasks, differences):
        paired_rows.append(
            {
                "id": task,
                "candidate": score_by_arm[candidate][task],
                "opponent": score_by_arm[opponent][task],
                "difference": difference,
                "candidate_outcome": outcomes[candidate][task],
                "opponent_outcome": outcomes[opponent][task],
            }
        )
    candidate_mean = arms[candidate]["mean_total_score"]
    opponent_mean = arms[opponent]["mean_total_score"]
    metrics = {
        "total_score": _metric(candidate_mean, opponent_mean, "at_least"),
        "blocked_rate": _metric(
            arms[candidate]["blocked_rate"], arms[opponent]["blocked_rate"], "at_most"
        ),
    }
    qualifies = all(metric["qualifies"] for metric in metrics.values())
    tie = all(metric["delta"] == 0 for metric in metrics.values())
    seed = _bootstrap_seed(constants["BOOTSTRAP_SEED_STRING"])
    lo, hi = paired_bootstrap(
        differences,
        constants["BOOTSTRAP_N"],
        seed,
        constants["INTERVAL_LEVEL"],
    )
    paired_interval = {
        "method": "historical paired bootstrap over draw differences",
        "level": constants["INTERVAL_LEVEL"],
        "lower": lo,
        "upper": hi,
        "n_resamples": constants["BOOTSTRAP_N"],
        "seed": seed,
        "seed_string": constants["BOOTSTRAP_SEED_STRING"],
    }
    historical_interval = None
    if interval is not None:
        historical_interval = _validate_interval(name, interval)
        if reproduce_interval:
            _check_reproduced_interval(
                name,
                historical_interval,
                interval,
                paired_interval,
                constants["INTERVAL_LEVEL"],
            )
    elif require_interval:
        raise InstrumentError(f"missing historical interval: {name}")
    return {
        "name": name,
        "candidate": candidate,
        "opponent": opponent,
        "paired": list(tasks),
        "missing": list(pairing_comparison["missing"]),
        "arms": arms,
        "tasks": paired_rows,
        "metrics": metrics,
        "paired_mean_difference": candidate_mean - opponent_mean,
        "paired_interval": paired_interval,
        "historical_interval": historical_interval,
        "tie": tie,
        "qualifies": qualifies,
        "verdict": "met" if qualifies else "failed",
        "used_for_comparison": name == "current",
    }


def _check_calibration_value(value: Mapping, calibration: Mapping) -> None:
    if value.get("valid") is not True:
        raise InstrumentError("instrument calibration is not valid")
    if value.get("sha256") != calibration.get("sha256"):
        raise InstrumentError("instrument calibration does not match ledger calibration")
    if _canonical(value.get("judge")) != _canonical(calibration.get("judge")):
        raise InstrumentError("instrument calibration judge does not match ledger calibration")


def _check_calibration_records(value: Mapping, records: list[Mapping]) -> None:
    for record in records:
        if record.get("status") != "final":
            continue
        record_calibration = record.get("calibration")
        if not isinstance(record_calibration, Mapping):
            raise ValueError("missing calibration")
        if record_calibration.get("valid") is not True:
            raise ValueError("calibration is not valid")
        if record_calibration.get("sha256") != value.get("sha256"):
            raise InstrumentError(
                "calibration record does not match the calibration instrument"
            )
        if _canonical(record_calibration.get("judge")) != _canonical(value.get("judge")):
            raise InstrumentError(
                "calibration judge does not match the calibration instrument"
            )


def _check_calibration_instrument(
    instruments: Mapping,
    digests: Mapping | None,
    calibration: Mapping,
) -> tuple[Path, bytes, str]:
    path, data, actual = _resolve_instrument(
        "calibration", instruments["calibration"], digests, require_digest=True
    )
    value = _load_json_object("calibration", data)
    _check_calibration_value(value, calibration)
    return path, data, actual


def _score_drb2(ledger, instruments, manifest=None, *, frozen: bool = False) -> dict:
    if not isinstance(instruments, Mapping):
        raise InstrumentError("missing instruments mapping")
    if manifest is None:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
    elif isinstance(manifest, (str, os.PathLike)):
        with open(manifest, "rb") as handle:
            manifest = tomllib.load(handle)
    tasks, pin_rubrics_digest = _pinned(manifest)
    digests = instruments.get("digests")

    required = ("tasks_and_rubrics", "scorer", "calibration") if frozen else (
        "tasks_and_rubrics",
        "scorer",
    )
    resolved = {}
    for name in required:
        if name not in instruments or instruments.get(name) is None:
            raise InstrumentError(f"missing instrument: {name}")
        path, data, actual = _resolve_instrument(
            name, instruments[name], digests, require_digest=True
        )
        resolved[name] = (path, data, actual)
    rubrics_digest = resolved["tasks_and_rubrics"][2]
    if pin_rubrics_digest is not None and rubrics_digest != pin_rubrics_digest:
        raise InstrumentError("tasks_and_rubrics digest does not match the drb2 pin")

    constants = _module_constants(
        "scorer", resolved["scorer"][1], _REQUIRED_SCORER_CONSTANTS
    )
    selected = constants["SELECTED_IDS"]
    if not isinstance(selected, list) or any(not _is_int(task) for task in selected):
        raise InstrumentError("instrument scorer SELECTED_IDS must be a list of integers")
    if selected != tasks:
        raise InstrumentError("instrument scorer SELECTED_IDS does not match the drb2 pin")
    if not _is_int(constants["BOOTSTRAP_N"]) or constants["BOOTSTRAP_N"] <= 0:
        raise InstrumentError("instrument scorer constant BOOTSTRAP_N must be a positive integer")
    if not _is_text(constants["BOOTSTRAP_SEED_STRING"]):
        raise InstrumentError(
            "instrument scorer constant BOOTSTRAP_SEED_STRING must be a nonempty string"
        )
    level = constants["INTERVAL_LEVEL"]
    if not _is_number(level) or not (0.0 < level < 1.0):
        raise InstrumentError(
            "instrument scorer constant INTERVAL_LEVEL must be strictly between zero and one"
        )

    try:
        rubric_rows = load_tasks(SUITE, resolved["tasks_and_rubrics"][0], manifest)
    except OSError:
        raise InstrumentError("missing instrument file: tasks_and_rubrics") from None
    if [task for task, _prompt in rubric_rows] != tasks:
        raise ValueError("drb2 rubric rows do not match the pinned task order")

    try:
        records = _load_records(ledger)
    except OSError as error:
        raise ValueError(f"ledger missing: {error.filename}") from None
    try:
        pairing = pair_runs(SUITE, records, manifest)
    except OSError as error:
        raise ValueError(f"ledger missing: {error.filename}") from None
    _conditions, calibration = _check_uniformity(records)

    if frozen:
        calibration_value = _load_json_object(
            "calibration", resolved["calibration"][1]
        )
        _check_calibration_value(calibration_value, calibration)
        _check_calibration_records(calibration_value, records)
    elif "calibration" in instruments and instruments["calibration"] is not None:
        resolved["calibration"] = _check_calibration_instrument(
            instruments, digests, calibration
        )

    bindings = _binding_index(records, tasks) if frozen else None
    score_map = instruments.get("scores")
    if not isinstance(score_map, Mapping) or not score_map:
        raise InstrumentError("missing score input: scores")
    comparisons_present = list(pairing["comparisons"])
    needed_arms = ["candidate", "current"]
    if "perplexity" in comparisons_present:
        needed_arms.append("perplexity")
    for arm in needed_arms:
        if arm not in score_map or score_map.get(arm) is None:
            raise InstrumentError(f"missing score input: scores.{arm}")
    extra_arms = sorted(set(score_map) - set(needed_arms))
    if extra_arms:
        raise ValueError("unsupported score arm; only candidate, current and perplexity are accepted")

    score_by_arm = {}
    score_provenance = {}
    bindings_by_arm = {}
    for arm in needed_arms:
        if frozen:
            (
                score_by_arm[arm],
                score_provenance[arm],
                bindings_by_arm[arm],
            ) = _frozen_score_rows(
                score_map[arm], tasks, f"scores.{arm}", arm, bindings
            )
        else:
            score_by_arm[arm], score_provenance[arm] = _score_rows(
                score_map[arm], tasks, f"scores.{arm}"
            )

    interval_map = instruments.get("intervals")
    if interval_map is None:
        interval_map = {}
    elif not isinstance(interval_map, Mapping):
        raise InstrumentError("intervals must be a mapping")
    unknown_intervals = sorted(set(interval_map) - set(COMPARISONS))
    if unknown_intervals:
        raise InstrumentError("intervals contains an unknown comparison name")

    comparison_bindings = bindings_by_arm if frozen else None
    comparisons = {}
    current_report = _comparison_report(
        "current",
        "current",
        tasks,
        pairing["comparisons"]["current"],
        score_by_arm,
        constants,
        interval_map.get("current"),
        require_interval=False,
        bindings_by_arm=comparison_bindings,
        reproduce_interval=False,
    )
    comparisons["current"] = current_report
    if "perplexity" in comparisons_present:
        comparisons["perplexity"] = _comparison_report(
            "perplexity",
            "perplexity",
            tasks,
            pairing["comparisons"]["perplexity"],
            score_by_arm,
            constants,
            interval_map.get("perplexity"),
            require_interval=True,
            bindings_by_arm=comparison_bindings,
            reproduce_interval=frozen,
        )

    instrument_provenance = {}
    for name, (path, data, actual) in resolved.items():
        instrument_provenance[name] = {
            "path": str(path),
            "sha256": actual,
            "bytes": len(data),
        }
    provenance = {
        "suite": SUITE,
        "pinned_ids": tasks,
        "ceek": manifest.get("ceek") if isinstance(manifest, Mapping) else None,
        "history": manifest.get("history") if isinstance(manifest, Mapping) else None,
        "history_root": manifest.get("history_root") if isinstance(manifest, Mapping) else None,
        "instruments": instrument_provenance,
        "rubrics_sha256": rubrics_digest,
        "score_inputs": score_provenance,
        "scorer_constants": {
            "SELECTED_IDS": selected,
            "BOOTSTRAP_N": constants["BOOTSTRAP_N"],
            "BOOTSTRAP_SEED_STRING": constants["BOOTSTRAP_SEED_STRING"],
            "INTERVAL_LEVEL": level,
        },
        "calibration": {
            "valid": True,
            "sha256": calibration.get("sha256"),
        },
    }
    perplexity_report = comparisons.get("perplexity")
    return {
        "suite": SUITE,
        "complete": True,
        "pinned_ids": tasks,
        "provenance": provenance,
        "pairing": pairing,
        "comparisons": comparisons,
        "comparison": current_report,
        "qualifies": current_report["qualifies"],
        "tie": current_report["tie"],
        "verdict": current_report["verdict"],
        "competitor_reported": perplexity_report is not None,
        "competitor": perplexity_report,
    }


def score_drb2(ledger, instruments, manifest=None) -> dict:
    """Score a complete final paired DRB-II flight with recorded instruments.

    This is the rehearsal API: score rows are keyed by task ID and the
    calibration instrument is optional. See the module docstring for the
    instrument mapping, pairing refusals, separate control and Perplexity
    comparisons and report shape.
    """
    return _score_drb2(ledger, instruments, manifest, frozen=False)


def score_frozen_drb2(ledger, instruments, manifest=None) -> dict:
    """Score a frozen final paired DRB-II flight with bound score rows.

    Every TotalScore row must carry its original ``arm``, ``run_id`` and
    ``report_sha256`` and match the validated final ledger record for that
    (arm, task). The calibration instrument file is required with an explicit
    SHA-256 pin and must match every ledger record; the recorded Perplexity
    historical interval must reproduce the deterministic paired bootstrap
    within recorded decimal precision. The metric math and report shape match
    ``score_drb2``.
    """
    return _score_drb2(ledger, instruments, manifest, frozen=True)


def _arm_paths(values: list[str], name: str) -> dict:
    result = {}
    for item in values:
        arm, sep, path = item.partition("=")
        if not sep or not arm or not path:
            raise ValueError(f"{name} must be ARM=PATH")
        if arm in result:
            raise ValueError(f"duplicate {name} arm {arm}")
        result[arm] = path
    return result


def _digest_pairs(values: list[str]) -> dict:
    result = {}
    for item in values:
        name, sep, digest = item.partition("=")
        if not sep or not name or not digest:
            raise ValueError("digest must be NAME=SHA256")
        if name in result:
            raise ValueError(f"duplicate digest pin {name}")
        result[name] = digest
    return result


def _interval_pairs(values: list[str]) -> dict:
    result = {}
    for item in values:
        name, sep, raw = item.partition("=")
        if not sep or not name or not raw:
            raise ValueError("interval must be NAME=LOWER,UPPER")
        parts = raw.split(",")
        if len(parts) != 2:
            raise ValueError("interval must be NAME=LOWER,UPPER")
        try:
            lower = float(parts[0])
            upper = float(parts[1])
        except ValueError:
            raise ValueError("interval bounds must be numbers") from None
        if name in result:
            raise ValueError(f"duplicate interval {name}")
        result[name] = {"lower": lower, "upper": upper}
    return result


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        description="Score a final paired DRB-II flight with recorded instruments."
    )
    parser.add_argument("ledger", help="final paired DRB-II run ledger JSONL")
    parser.add_argument("--tasks-and-rubrics", required=True, help="external tasks_and_rubrics.jsonl")
    parser.add_argument("--scorer", required=True, help="historical drb2-score.py instrument")
    parser.add_argument("--scores", action="append", default=[], metavar="ARM=PATH")
    parser.add_argument("--digest", action="append", default=[], metavar="NAME=SHA256")
    parser.add_argument("--interval", action="append", default=[], metavar="NAME=LOWER,UPPER")
    parser.add_argument("--intervals", help="JSON file mapping comparison names to intervals")
    parser.add_argument("--calibration", help="explicit calibration JSON instrument")
    args = parser.parse_args(argv)
    try:
        intervals = _interval_pairs(args.interval)
        if args.intervals:
            with open(args.intervals, "rb") as handle:
                loaded = json.load(handle, parse_constant=_reject_constant)
            if not isinstance(loaded, dict):
                raise ValueError("intervals file must contain a JSON object")
            for name, value in loaded.items():
                if name in intervals:
                    raise ValueError(f"duplicate interval {name}")
                intervals[name] = value
        instruments = {
            "tasks_and_rubrics": args.tasks_and_rubrics,
            "scorer": args.scorer,
            "scores": _arm_paths(args.scores, "scores"),
            "digests": _digest_pairs(args.digest),
        }
        if intervals:
            instruments["intervals"] = intervals
        if args.calibration:
            instruments["calibration"] = args.calibration
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
        report = score_drb2(args.ledger, instruments, manifest)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"drbtwo: {error}", file=sys.stderr)
        return 2
    print(json.dumps(report, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
