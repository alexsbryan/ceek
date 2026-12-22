"""Bind a final DRB-I flight to the historical pinned instruments.

This module is a local, offline adapter between ``drb_pairs.py`` and the
historical DRB-I instruments.  It never calls a model, a judge or the
network.  Standard library only.

Pins and instruments
    ``manifest`` is a parsed ``acceptance.toml`` mapping, a path to it, or
    ``None`` to read ``quality/rewrite/acceptance.toml``.  The pin lives at
    ``manifest["case"]["drb1"]`` and supplies the ordered ten ``tasks`` and
    the registered raw prompt digest ``query_sha256``.

    ``instruments`` is an explicit mapping of pinned instrument paths (or
    ``{"path": ..., "sha256": ...}`` descriptors, or a ``digests`` mapping
    of expected SHA-256 values).  Required keys:

    - ``query``: the raw ``query.subset.jsonl`` prompt file.  Its bytes must
      hash to the registered ``query_sha256`` and its rows must contain
      exactly ``id``, ``topic``, ``language`` and ``prompt`` for the pinned
      IDs (validated through ``drb_inputs.load_tasks``).
    - ``race_scorer``: the historical ``score_race.py`` instrument.  Its
      module-level ``SUBSET_IDS`` must equal the pinned task list.
    - ``fact_scorer``: the historical ``drb-score.py`` instrument.  Its
      module-level constants are read and preserved:
      ``REFERENCE_PRIMARY``, ``REFERENCE_SECONDARY``, ``COST_PROXY``,
      ``BOOTSTRAP_SEED_STRING`` and ``BOOTSTRAP_N``.
    - ``bars``: the historical ``bars.json`` instrument (JSON object).
    - ``race``: per-arm recorded RACE results.  A mapping with required arms
      ``candidate`` and ``current``; each value is a path to a JSONL file
      (the historical ``raw_results.jsonl`` shape) or JSON object with a
      ``tasks``/``rows`` list, or an iterable of row mappings.  Each row
      needs an integer ``id`` and a finite ``overall_score`` in [0, 1].
    - ``fact``: per-arm recorded FACT counts with the same arm keys.  Each
      row needs an integer ``id`` and nonnegative integer counts for
      ``supported``, ``unsupported`` and ``unknown``; optional ``decline``
      and ``errors`` default to zero.  Counts may be under ``counts`` (the
      historical score JSON shape) or directly on the row.

    An optional competitor may be supplied separately as
    ``instruments["competitor"] = {"label": ..., "race": ..., "fact": ...}``
    or as one extra arm named ``competitor`` or ``perplexity`` in both
    ``race`` and ``fact``.  Competitor numbers are reported in their own
    section and never fill the current control or enter the comparison.

    A missing instrument file, a missing scorer, a missing score input, an
    invalid pin or a digest mismatch raises ``InstrumentError`` (a
    ``ValueError`` subclass) with a named message.  A missing path passed
    directly as a score input is also an ``InstrumentError``.

Pairing and scoring
    ``ledger`` is a final paired DRB-I run ledger (JSONL path or iterable),
    validated by ``drb_pairs.pair_runs``.  All ten pinned tasks must be
    complete final pairs with equal conditions; drafts, missing pairs,
    unequal budgets and wrong input digests are refused there before any
    score is combined.

    The historical DRB-I definitions are preserved, not replaced:

    - RACE: per-task ``overall_score`` ratio, summarized as the unrounded
      simple mean over the ten pinned tasks (also shown on the historical
      x100 display scale).
    - FACT citation accuracy: the historical *pooled* definition
      ``supported / (supported + unsupported)`` summed over all tasks.
      Unknown, decline and error rows are excluded from that denominator.
      The paper's per-task mean (Eq 4-5, zero for a task with no judged
      pairs) is reported separately as a descriptive secondary value; it is
      never substituted for the pooled primary.
    - Coverage: the fraction of pinned tasks with a final audited non-blocked
      outcome (``ok`` or ``unknown``).  The fraction of tasks with at least
      one judged FACT pair is also reported as ``judged_task_coverage``.
    - Unknown rate: ``unknown / (supported + unsupported + unknown)`` using
      the same denominator rule for both arms.
    - Costs: the per-arm cost objects totaled separately from the pairing
      report; ``usd`` per task is used only for the historical P1 leg and
      is never guessed from another cost key.
    - ``dr-verdict``: the historical definition from
      ``quality/initiative-bars.toml``: ship iff P4 AND P2 AND P1.  P2 is
      the historical pooled fabrication rate against the primary reference
      with the historical seeded cluster bootstrap (10,000 resamples over
      tasks) and the four verdicts met/failed/could-not-judge/never-ran.
      P1 is ``max(arm mean cost per task) < COST_PROXY``.  P4 is carried
      from the historical t1h measurement, not re-measured here, so it
      defaults to ``could-not-judge`` unless the caller explicitly supplies
      a four-verdict ``p4`` value.

    The returned report carries the instrument digests, scorer constants,
    query digest, pairing report and score-input provenance.  Extra fields
    on ledger or score rows are ignored and never echoed, so grading text
    cannot leak through this boundary.

Frozen scoring
    ``score_frozen_drb1(ledger, instruments, manifest=None)`` is the strict
    entry point for a flight.  It keeps the instrument shapes and metric math
    of ``score_drb1``, but every RACE and FACT row must also carry the
    original grading binding fields ``arm``, ``run_id`` and
    ``report_sha256``.  Each row is matched against the validated final
    ledger record for its (arm, task) before any summary or verdict is
    calculated; a swapped, unbound or stale score row is refused with
    ``ValueError`` instead of borrowing the ledger digest.  The digest of
    ``race_scorer``, ``fact_scorer`` and ``bars`` must be pinned
    independently through ``instruments["digests"]`` or a ``{"path",
    "sha256"}`` descriptor; a missing pin raises ``InstrumentError`` and a
    changed instrument fails its digest check.  The query bytes are still
    verified against the registered ``query_sha256``.  The old
    ``score_drb1`` rehearsal API is unchanged and remains unbound.

CLI
    ``python3 quality/rewrite/drbone.py <ledger.jsonl> --query ... --race-scorer
    ... --fact-scorer ... --bars ... --race candidate=... --race current=...
    --fact candidate=... --fact current=...`` reads the production
    ``acceptance.toml`` pin, writes one JSON report to stdout and exits 0.
    Any validation or I/O failure writes a short message to stderr, writes
    nothing to stdout and exits 2.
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
from pathlib import Path

from drb_inputs import load_tasks
from drb_pairs import pair_runs

ACCEPTANCE = Path(__file__).resolve().with_name("acceptance.toml")
SUITE = "drb1"
ARMS = ("candidate", "current")
VERDICTS = ("met", "failed", "could-not-judge", "never-ran")
_SHA256 = re.compile(r"[0-9a-f]{64}")
_REQUIRED_FACT_CONSTANTS = (
    "REFERENCE_PRIMARY",
    "REFERENCE_SECONDARY",
    "COST_PROXY",
    "BOOTSTRAP_SEED_STRING",
    "BOOTSTRAP_N",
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
        raise ValueError("manifest has no case.drb1 pin")
    return cases[SUITE]


def _pinned(manifest: Mapping) -> tuple[list[int], str]:
    pin = _pin(manifest)
    tasks = pin.get("tasks")
    if not isinstance(tasks, list) or not tasks:
        raise ValueError("drb1 pin tasks must be a nonempty list")
    if any(not _is_int(task) for task in tasks):
        raise ValueError("drb1 pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise ValueError("drb1 pin tasks must not contain duplicates")
    digest = pin.get("query_sha256")
    if not _is_digest(digest):
        raise ValueError("drb1 pin query_sha256 must be 64 lowercase hexadecimal digits")
    return list(tasks), digest


def _resolve_instrument(
    name: str, value, digests: Mapping | None, *, require_digest: bool = False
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
        raise InstrumentError(f"instrument {name} requires a pinned sha256 digest")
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


def _check_task_id(row: Mapping, number: int, label: str) -> int:
    task = row.get("id")
    if not _is_int(task):
        raise ValueError(f"{label} row {number} id must be an integer")
    return task


def _race_rows(source, tasks: list[int], label: str) -> tuple[dict[int, float], dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    scores: dict[int, float] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = _check_task_id(row, number, label)
        if task in scores:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        score = row.get("overall_score")
        if not _is_number(score) or not (0.0 <= score <= 1.0):
            raise ValueError(f"{label} task {task} overall_score must be a finite number in [0, 1]")
        scores[task] = float(score)
    missing = [task for task in tasks if task not in scores]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return scores, provenance


def _fact_rows(source, tasks: list[int], label: str) -> tuple[dict[int, dict], dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    counts_by_task: dict[int, dict] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = _check_task_id(row, number, label)
        if task in counts_by_task:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        counts = row.get("counts")
        if counts is None:
            counts = row
        if not isinstance(counts, Mapping):
            raise ValueError(f"{label} task {task} counts must be an object")
        clean = {}
        for key in ("supported", "unsupported", "unknown"):
            value = counts.get(key)
            if not _is_int(value) or value < 0:
                raise ValueError(f"{label} task {task} {key} must be a nonnegative integer")
            clean[key] = value
        for key in ("decline", "errors"):
            value = counts.get(key, 0)
            if not _is_int(value) or value < 0:
                raise ValueError(f"{label} task {task} {key} must be a nonnegative integer")
            clean[key] = value
        counts_by_task[task] = clean
    missing = [task for task in tasks if task not in counts_by_task]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return counts_by_task, provenance


def _reject_duplicate_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise _DuplicateKey("duplicate key")
        result[key] = value
    return result


def _load_ledger_records(ledger) -> list[Mapping]:
    """Read a ledger once for strict scoring without splitting on Unicode lines."""
    if isinstance(ledger, (str, os.PathLike)):
        data = Path(ledger).read_bytes()
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            text = None
        if text is None:
            raise ValueError("ledger is not valid UTF-8")
        lines = text.split("\n")
        if lines and lines[-1] == "":
            lines.pop()
        records = []
        for number, line in enumerate(lines, 1):
            if line.endswith("\r"):
                line = line[:-1]
            if not line.strip():
                raise ValueError(f"ledger line {number} is empty")
            try:
                record = json.loads(
                    line,
                    parse_constant=_reject_constant,
                    object_pairs_hook=_reject_duplicate_keys,
                )
            except json.JSONDecodeError:
                record = None
                error = f"ledger line {number} is not valid JSON"
            except _DuplicateKey:
                record = None
                error = f"ledger line {number} contains a duplicate key"
            except ValueError:
                record = None
                error = f"ledger line {number} contains a non-finite number"
            else:
                error = None
            if error is not None:
                raise ValueError(error)
            if not isinstance(record, dict):
                raise ValueError(f"ledger line {number} must be an object")
            records.append(record)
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
        records.append(record)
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
        if task in pinned and arm in ARMS:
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
    if type(run_id) is not str or not run_id.strip():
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


def _competitor_binding(
    row: Mapping, label: str, task: int, expected_arm: str, index: Mapping
) -> dict:
    arm = row.get("arm")
    if arm != expected_arm:
        raise ValueError(f"{label} task {task} arm does not match the competitor label")
    run_id = row.get("run_id")
    if type(run_id) is not str or not run_id.strip():
        raise ValueError(f"{label} task {task} run_id must be a nonempty string")
    report = row.get("report_sha256")
    if not _is_digest(report):
        raise ValueError(
            f"{label} task {task} report_sha256 must be 64 lowercase hexadecimal digits"
        )
    for compared in ARMS:
        bound = index.get((compared, task))
        if bound is None:
            continue
        if bound["run_id"] == run_id or bound["report_sha256"] == report:
            raise ValueError(
                f"{label} task {task} reuses a binding from compared arm {compared}"
            )
    return {"arm": arm, "run_id": run_id, "report_sha256": report}


def _frozen_race_rows(
    source, tasks: list[int], label: str, arm: str, index: Mapping
) -> tuple[dict[int, float], dict, dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    scores: dict[int, float] = {}
    bindings: dict[int, dict] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = _check_task_id(row, number, label)
        if task in scores:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        score = row.get("overall_score")
        if not _is_number(score) or not (0.0 <= score <= 1.0):
            raise ValueError(
                f"{label} task {task} overall_score must be a finite number in [0, 1]"
            )
        bindings[task] = _row_binding(row, label, task, arm, index)
        scores[task] = float(score)
    missing = [task for task in tasks if task not in scores]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return scores, provenance, bindings


def _frozen_fact_rows(
    source, tasks: list[int], label: str, arm: str, index: Mapping
) -> tuple[dict[int, dict], dict, dict]:
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    counts_by_task: dict[int, dict] = {}
    bindings: dict[int, dict] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = _check_task_id(row, number, label)
        if task in counts_by_task:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        counts = row.get("counts")
        if counts is None:
            counts = row
        if not isinstance(counts, Mapping):
            raise ValueError(f"{label} task {task} counts must be an object")
        clean = {}
        for key in ("supported", "unsupported", "unknown"):
            value = counts.get(key)
            if not _is_int(value) or value < 0:
                raise ValueError(
                    f"{label} task {task} {key} must be a nonnegative integer"
                )
            clean[key] = value
        for key in ("decline", "errors"):
            value = counts.get(key, 0)
            if not _is_int(value) or value < 0:
                raise ValueError(
                    f"{label} task {task} {key} must be a nonnegative integer"
                )
            clean[key] = value
        bindings[task] = _row_binding(row, label, task, arm, index)
        counts_by_task[task] = clean
    missing = [task for task in tasks if task not in counts_by_task]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return counts_by_task, provenance, bindings


def _frozen_competitor_rows(
    source, tasks: list[int], label: str, arm: str, index: Mapping, kind: str
):
    rows, provenance = _load_score_source(source, label)
    pinned = set(tasks)
    bindings: dict[int, dict] = {}
    if kind == "race":
        values: dict[int, float] = {}
        for number, row in enumerate(rows, 1):
            if not isinstance(row, Mapping):
                raise ValueError(f"{label} row {number} must be an object")
            task = _check_task_id(row, number, label)
            if task in values:
                raise ValueError(f"{label} duplicate task id {task}")
            if task not in pinned:
                raise ValueError(f"{label} unpinned task id {task}")
            score = row.get("overall_score")
            if not _is_number(score) or not (0.0 <= score <= 1.0):
                raise ValueError(
                    f"{label} task {task} overall_score must be a finite number in [0, 1]"
                )
            bindings[task] = _competitor_binding(row, label, task, arm, index)
            values[task] = float(score)
        missing = [task for task in tasks if task not in values]
        if missing:
            raise ValueError(f"{label} missing pinned ids: {missing}")
        return values, provenance, bindings
    counts_by_task: dict[int, dict] = {}
    for number, row in enumerate(rows, 1):
        if not isinstance(row, Mapping):
            raise ValueError(f"{label} row {number} must be an object")
        task = _check_task_id(row, number, label)
        if task in counts_by_task:
            raise ValueError(f"{label} duplicate task id {task}")
        if task not in pinned:
            raise ValueError(f"{label} unpinned task id {task}")
        counts = row.get("counts")
        if counts is None:
            counts = row
        if not isinstance(counts, Mapping):
            raise ValueError(f"{label} task {task} counts must be an object")
        clean = {}
        for key in ("supported", "unsupported", "unknown"):
            value = counts.get(key)
            if not _is_int(value) or value < 0:
                raise ValueError(
                    f"{label} task {task} {key} must be a nonnegative integer"
                )
            clean[key] = value
        for key in ("decline", "errors"):
            value = counts.get(key, 0)
            if not _is_int(value) or value < 0:
                raise ValueError(
                    f"{label} task {task} {key} must be a nonnegative integer"
                )
            clean[key] = value
        bindings[task] = _competitor_binding(row, label, task, arm, index)
        counts_by_task[task] = clean
    missing = [task for task in tasks if task not in counts_by_task]
    if missing:
        raise ValueError(f"{label} missing pinned ids: {missing}")
    return counts_by_task, provenance, bindings


def historical_verdict(lo, hi, reference):
    """The historical four-verdict decision against a fixed reference line."""
    if lo is None or hi is None:
        return "could-not-judge"
    if hi < reference:
        return "met"
    if lo >= reference:
        return "failed"
    return "could-not-judge"


def _bootstrap_seed(seed_string: str) -> int:
    return int(hashlib.sha256(seed_string.encode()).hexdigest()[:8], 16)


def cluster_bootstrap(tasks: list[int], counts: Mapping[int, dict], n: int, seed: int):
    """Historical cluster bootstrap over tasks; returns (lo, hi, dropped)."""
    rng = random.Random(seed)
    per_task = [
        (counts[task]["supported"], counts[task]["unsupported"]) for task in tasks
    ]
    rates = []
    dropped = 0
    for _ in range(n):
        sup = uns = 0
        for _draw in range(len(per_task)):
            s, u = per_task[rng.randrange(len(per_task))]
            sup += s
            uns += u
        if sup + uns == 0:
            dropped += 1
            continue
        rates.append(uns / (sup + uns))
    if not rates:
        return None, None, dropped
    rates.sort()
    lo = rates[int(0.025 * len(rates))]
    hi = rates[int(0.975 * len(rates)) - 1]
    return lo, hi, dropped


def _summary(
    tasks: list[int],
    race: Mapping[int, float],
    fact: Mapping[int, dict],
    outcomes: Mapping[int, str] | None,
    costs: Mapping | None,
) -> dict:
    supported = sum(fact[task]["supported"] for task in tasks)
    unsupported = sum(fact[task]["unsupported"] for task in tasks)
    unknown = sum(fact[task]["unknown"] for task in tasks)
    decline = sum(fact[task]["decline"] for task in tasks)
    errors = sum(fact[task]["errors"] for task in tasks)
    judged = supported + unsupported
    if judged > 0:
        pooled_fabrication = unsupported / judged
        pooled_citation_accuracy = supported / judged
    else:
        pooled_fabrication = None
        pooled_citation_accuracy = None
    per_task_acc = []
    for task in tasks:
        s = fact[task]["supported"]
        u = fact[task]["unsupported"]
        per_task_acc.append(s / (s + u) if s + u > 0 else 0.0)
    paper_mean_accuracy = sum(per_task_acc) / len(tasks) if tasks else None
    paper_mean_fabrication = (
        1.0 - paper_mean_accuracy if paper_mean_accuracy is not None else None
    )
    unknown_denominator = supported + unsupported + unknown
    unknown_rate = unknown / unknown_denominator if unknown_denominator else 0.0
    race_mean = sum(race[task] for task in tasks) / len(tasks) if tasks else None
    if outcomes is None:
        coverage = None
    else:
        covered = sum(1 for task in tasks if outcomes.get(task) != "blocked")
        coverage = covered / len(tasks) if tasks else 0.0
    judged_tasks = sum(1 for task in tasks if fact[task]["supported"] + fact[task]["unsupported"] > 0)
    judged_task_coverage = judged_tasks / len(tasks) if tasks else 0.0
    cost_total = dict(costs) if costs is not None else None
    mean_cost_usd = None
    if cost_total is not None and _is_number(cost_total.get("usd")) and tasks:
        mean_cost_usd = cost_total["usd"] / len(tasks)
    task_rows = []
    for task in tasks:
        entry = {
            "id": task,
            "race_overall": race[task],
            "supported": fact[task]["supported"],
            "unsupported": fact[task]["unsupported"],
            "unknown": fact[task]["unknown"],
            "decline": fact[task]["decline"],
            "errors": fact[task]["errors"],
        }
        if outcomes is not None:
            entry["outcome"] = outcomes.get(task)
        task_rows.append(entry)
    return {
        "task_count": len(tasks),
        "race": race_mean,
        "race_x100": race_mean * 100.0 if race_mean is not None else None,
        "citation_accuracy": pooled_citation_accuracy,
        "fabrication": pooled_fabrication,
        "pooling": "pooled supported/(supported+unsupported) over all tasks",
        "paper_mean_citation_accuracy": paper_mean_accuracy,
        "paper_mean_fabrication": paper_mean_fabrication,
        "coverage": coverage,
        "judged_task_coverage": judged_task_coverage,
        "unknown_rate": unknown_rate,
        "unknowns": unknown,
        "counts": {
            "supported": supported,
            "unsupported": unsupported,
            "unknown": unknown,
            "decline": decline,
            "errors": errors,
        },
        "costs": cost_total,
        "mean_cost_usd": mean_cost_usd,
        "tasks": task_rows,
    }


def _metric(candidate, current, requirement: str) -> dict:
    if candidate is None or current is None:
        qualifies = False
        delta = None
    else:
        qualifies = candidate >= current if requirement == "at_least" else candidate <= current
        delta = candidate - current
    return {
        "requirement": requirement,
        "candidate": candidate,
        "current": current,
        "delta": delta,
        "qualifies": qualifies,
    }


def _combine_verdicts(verdicts: list[str]) -> str:
    if any(value == "failed" for value in verdicts):
        return "failed"
    if all(value == "met" for value in verdicts):
        return "met"
    if all(value == "never-ran" for value in verdicts):
        return "never-ran"
    return "could-not-judge"


def _score_drb1(
    ledger, instruments, manifest=None, *, p4: str = "could-not-judge", frozen: bool = False
) -> dict:
    if p4 not in VERDICTS:
        raise ValueError(f"p4 must be one of {', '.join(VERDICTS)}")
    if not isinstance(instruments, Mapping):
        raise InstrumentError("missing instruments mapping")
    if manifest is None:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
    elif isinstance(manifest, (str, os.PathLike)):
        with open(manifest, "rb") as handle:
            manifest = tomllib.load(handle)
    tasks, query_pin = _pinned(manifest)
    digests = instruments.get("digests")

    required = ("query", "race_scorer", "fact_scorer", "bars")
    resolved = {}
    for name in required:
        if name not in instruments or instruments.get(name) is None:
            raise InstrumentError(f"missing instrument: {name}")
        path, data, actual = _resolve_instrument(
            name,
            instruments[name],
            digests,
            require_digest=frozen and name in ("race_scorer", "fact_scorer", "bars"),
        )
        resolved[name] = (path, data, actual)

    fact_constants = _module_constants("fact_scorer", resolved["fact_scorer"][1], _REQUIRED_FACT_CONSTANTS)
    race_constants = _module_constants("race_scorer", resolved["race_scorer"][1], ("SUBSET_IDS",))
    if race_constants["SUBSET_IDS"] != tasks:
        raise InstrumentError("instrument race_scorer SUBSET_IDS does not match the drb1 pin")
    for key in ("REFERENCE_PRIMARY", "REFERENCE_SECONDARY", "COST_PROXY"):
        if not _is_number(fact_constants[key]):
            raise InstrumentError(f"instrument fact_scorer constant {key} must be a number")
    if not isinstance(fact_constants["BOOTSTRAP_SEED_STRING"], str) or not fact_constants["BOOTSTRAP_SEED_STRING"]:
        raise InstrumentError("instrument fact_scorer constant BOOTSTRAP_SEED_STRING must be a nonempty string")
    if not _is_int(fact_constants["BOOTSTRAP_N"]) or fact_constants["BOOTSTRAP_N"] <= 0:
        raise InstrumentError("instrument fact_scorer constant BOOTSTRAP_N must be a positive integer")
    bars = _load_json_object("bars", resolved["bars"][1])

    try:
        query_rows = load_tasks(SUITE, resolved["query"][0], manifest)
    except OSError:
        raise InstrumentError("missing instrument file: query") from None
    if [task for task, _prompt in query_rows] != tasks:
        raise ValueError("drb1 query rows do not match the pinned task order")

    bindings = None
    try:
        if frozen:
            records = _load_ledger_records(ledger)
            pairing = pair_runs(SUITE, records, manifest)
            bindings = _binding_index(records, tasks)
        else:
            pairing = pair_runs(SUITE, ledger, manifest)
    except OSError as error:
        raise ValueError(f"ledger missing: {error.filename}") from None

    race_map = instruments.get("race")
    fact_map = instruments.get("fact")
    if not isinstance(race_map, Mapping) or not race_map:
        raise InstrumentError("missing score input: race")
    if not isinstance(fact_map, Mapping) or not fact_map:
        raise InstrumentError("missing score input: fact")
    for arm in ARMS:
        if arm not in race_map or race_map.get(arm) is None:
            raise InstrumentError(f"missing score input: race.{arm}")
        if arm not in fact_map or fact_map.get(arm) is None:
            raise InstrumentError(f"missing score input: fact.{arm}")

    competitor_spec = instruments.get("competitor")
    competitor_label = None
    competitor_race_source = None
    competitor_fact_source = None
    if competitor_spec is not None:
        if not isinstance(competitor_spec, Mapping):
            raise InstrumentError("competitor must be a mapping with race and fact")
        if competitor_spec.get("race") is None or competitor_spec.get("fact") is None:
            raise InstrumentError("missing score input: competitor.race/fact")
        competitor_label = competitor_spec.get("label") or "competitor"
        if not isinstance(competitor_label, str) or not competitor_label.strip():
            raise ValueError("competitor label must be a nonempty string")
        competitor_race_source = competitor_spec["race"]
        competitor_fact_source = competitor_spec["fact"]
    extra_race = sorted(set(race_map) - set(ARMS))
    extra_fact = sorted(set(fact_map) - set(ARMS))
    if extra_race or extra_fact:
        if competitor_spec is not None:
            raise ValueError("competitor supplied twice")
        if extra_race != extra_fact or len(extra_race) != 1 or extra_race[0] not in ("competitor", "perplexity"):
            raise ValueError("unsupported score arm; only competitor or perplexity may be separate")
        competitor_label = extra_race[0]
        competitor_race_source = race_map[competitor_label]
        competitor_fact_source = fact_map[competitor_label]

    race_by_arm = {}
    fact_by_arm = {}
    race_bindings = {}
    score_provenance = {}
    for arm in ARMS:
        if frozen:
            race_by_arm[arm], race_prov, race_bindings[arm] = _frozen_race_rows(
                race_map[arm], tasks, f"race.{arm}", arm, bindings
            )
            fact_by_arm[arm], fact_prov, _fact_bindings = _frozen_fact_rows(
                fact_map[arm], tasks, f"fact.{arm}", arm, bindings
            )
        else:
            race_by_arm[arm], race_prov = _race_rows(race_map[arm], tasks, f"race.{arm}")
            fact_by_arm[arm], fact_prov = _fact_rows(fact_map[arm], tasks, f"fact.{arm}")
        score_provenance[arm] = {"race": race_prov, "fact": fact_prov}
    competitor_race = None
    competitor_fact = None
    if competitor_label is not None:
        if frozen:
            competitor_race, comp_race_prov, _comp_race_bindings = _frozen_competitor_rows(
                competitor_race_source,
                tasks,
                f"race.{competitor_label}",
                competitor_label,
                bindings,
                "race",
            )
            competitor_fact, comp_fact_prov, _comp_fact_bindings = _frozen_competitor_rows(
                competitor_fact_source,
                tasks,
                f"fact.{competitor_label}",
                competitor_label,
                bindings,
                "fact",
            )
        else:
            competitor_race, comp_race_prov = _race_rows(
                competitor_race_source, tasks, f"race.{competitor_label}"
            )
            competitor_fact, comp_fact_prov = _fact_rows(
                competitor_fact_source, tasks, f"fact.{competitor_label}"
            )
        score_provenance[competitor_label] = {
            "race": comp_race_prov,
            "fact": comp_fact_prov,
        }

    comparison = pairing["comparisons"]["current"]
    outcomes = {}
    for arm in ARMS:
        unknown_ids = set(comparison["arms"][arm]["unknown"])
        blocked_ids = set(comparison["arms"][arm]["blocked"])
        outcomes[arm] = {
            task: ("blocked" if task in blocked_ids else "unknown" if task in unknown_ids else "ok")
            for task in tasks
        }
    summaries = {}
    for arm in ARMS:
        summaries[arm] = _summary(
            tasks,
            race_by_arm[arm],
            fact_by_arm[arm],
            outcomes[arm],
            comparison["arms"][arm]["costs"],
        )
        if frozen:
            for row in summaries[arm]["tasks"]:
                bound = race_bindings[arm][row["id"]]
                row["report_sha256"] = bound["report_sha256"]
                row["run_id"] = bound["run_id"]
                row["arm"] = bound["arm"]
        else:
            reports = comparison["reports"][arm]
            for row in summaries[arm]["tasks"]:
                row["report_sha256"] = reports.get(str(row["id"]))

    metrics = {
        "race": _metric(summaries["candidate"]["race"], summaries["current"]["race"], "at_least"),
        "citation_accuracy": _metric(
            summaries["candidate"]["citation_accuracy"],
            summaries["current"]["citation_accuracy"],
            "at_least",
        ),
        "coverage": _metric(
            summaries["candidate"]["coverage"],
            summaries["current"]["coverage"],
            "at_least",
        ),
        "unknown_rate": _metric(
            summaries["candidate"]["unknown_rate"],
            summaries["current"]["unknown_rate"],
            "at_most",
        ),
    }
    qualifies = all(metric["qualifies"] for metric in metrics.values())
    tie = all(metric["delta"] == 0 for metric in metrics.values() if metric["delta"] is not None)
    comparison_report = {
        "control": "current",
        "candidate": "candidate",
        "final_pairs": True,
        "equal_budgets": True,
        "tie": tie,
        "qualifies": qualifies,
        "metrics": metrics,
    }

    seed = _bootstrap_seed(fact_constants["BOOTSTRAP_SEED_STRING"])
    p2_arms = {}
    for arm in ARMS:
        counts = fact_by_arm[arm]
        supported = sum(counts[task]["supported"] for task in tasks)
        unsupported = sum(counts[task]["unsupported"] for task in tasks)
        fabrication = unsupported / (supported + unsupported) if supported + unsupported > 0 else None
        lo, hi, dropped = cluster_bootstrap(
            tasks, counts, fact_constants["BOOTSTRAP_N"], seed
        )
        p2_arms[arm] = {
            "fabrication": fabrication,
            "ci95_lower": lo,
            "ci95_upper": hi,
            "dropped_undefined": dropped,
            "verdict": historical_verdict(lo, hi, fact_constants["REFERENCE_PRIMARY"]),
        }
    p2_verdict = p2_arms["candidate"]["verdict"]

    p1_arms = {}
    for arm in ARMS:
        costs = comparison["arms"][arm]["costs"]
        if _is_number(costs.get("usd")) and tasks:
            p1_arms[arm] = costs["usd"] / len(tasks)
        else:
            p1_arms[arm] = None
    if all(value is None for value in p1_arms.values()):
        p1_verdict = "never-ran"
        max_cost = None
    elif any(value is None for value in p1_arms.values()):
        p1_verdict = "could-not-judge"
        max_cost = None
    else:
        max_cost = max(p1_arms.values())
        p1_verdict = "met" if max_cost < fact_constants["COST_PROXY"] else "failed"

    dr_verdict = {
        "definition": "ship iff P4 AND P2 AND P1",
        "source": "quality/initiative-bars.toml dr-verdict",
        "p4": {
            "verdict": p4,
            "note": "carried from t1h 63/72, not re-measured by this adapter",
        },
        "p2": {
            "arm": "candidate",
            "reference_primary": fact_constants["REFERENCE_PRIMARY"],
            "reference_secondary": fact_constants["REFERENCE_SECONDARY"],
            "bootstrap": {
                "n_resamples": fact_constants["BOOTSTRAP_N"],
                "seed": seed,
                "seed_string": fact_constants["BOOTSTRAP_SEED_STRING"],
            },
            "arms": p2_arms,
            "verdict": p2_verdict,
        },
        "p1": {
            "proxy_usd_per_task": fact_constants["COST_PROXY"],
            "arms": p1_arms,
            "max_mean_cost_usd": max_cost,
            "verdict": p1_verdict,
        },
        "verdict": _combine_verdicts([p4, p2_verdict, p1_verdict]),
    }

    competitor_report = None
    if competitor_label is not None:
        competitor_summary = _summary(
            tasks, competitor_race, competitor_fact, None, None
        )
        competitor_report = {
            "label": competitor_label,
            "reported_separately": True,
            "used_for_comparison": False,
            "metrics": competitor_summary,
        }

    instrument_provenance = {}
    for name in required:
        path, data, actual = resolved[name]
        instrument_provenance[name] = {
            "path": str(path),
            "sha256": actual,
            "bytes": len(data),
        }
    provenance = {
        "suite": SUITE,
        "pinned_ids": tasks,
        "query_sha256": query_pin,
        "ceek": manifest.get("ceek") if isinstance(manifest, Mapping) else None,
        "history": manifest.get("history") if isinstance(manifest, Mapping) else None,
        "history_root": manifest.get("history_root") if isinstance(manifest, Mapping) else None,
        "instruments": instrument_provenance,
        "score_inputs": score_provenance,
        "fact_scorer_constants": fact_constants,
        "race_scorer_subset_ids": race_constants["SUBSET_IDS"],
        "bars_keys": sorted(bars),
    }
    historical_competitor = None
    if isinstance(bars.get("aiq_on_our_ruler"), Mapping):
        historical_competitor = {
            "source": "bars.json aiq_on_our_ruler",
            "subset_10_task": bars["aiq_on_our_ruler"].get("subset_10_task"),
            "task_69": bars["aiq_on_our_ruler"].get("task_69"),
            "per_task": bars["aiq_on_our_ruler"].get("per_task"),
        }

    return {
        "suite": SUITE,
        "complete": True,
        "pinned_ids": tasks,
        "provenance": provenance,
        "pairing": pairing,
        "arms": summaries,
        "comparison": comparison_report,
        "dr_verdict": dr_verdict,
        "references": {
            "primary": {
                "agent": "perplexity-Research",
                "fabrication": fact_constants["REFERENCE_PRIMARY"],
            },
            "secondary": {
                "agent": "openai-deepresearch",
                "fabrication": fact_constants["REFERENCE_SECONDARY"],
            },
            "reported_separately": True,
        },
        "competitor": competitor_report,
        "historical_competitor": historical_competitor,
    }


def score_drb1(ledger, instruments, manifest=None, *, p4: str = "could-not-judge") -> dict:
    """Score a complete final paired DRB-I flight with the historical pins.

    This is the rehearsal API: score rows are keyed by task ID and no digest
    is required for the scorers or bars. See the module docstring for the
    instrument mapping, preserved metric definitions, named refusals and the
    separate competitor section.
    """
    return _score_drb1(ledger, instruments, manifest, p4=p4, frozen=False)


def score_frozen_drb1(ledger, instruments, manifest=None, *, p4: str = "could-not-judge") -> dict:
    """Score a frozen final paired DRB-I flight with bound score rows.

    Every RACE and FACT row must carry its original ``arm``, ``run_id`` and
    ``report_sha256`` and match the validated final ledger record for that
    (arm, task). Both scorers and ``bars`` must carry an independently pinned
    SHA-256 digest; the query bytes are checked against the registered pin.
    The historical metric math and report shape match ``score_drb1``.
    """
    return _score_drb1(ledger, instruments, manifest, p4=p4, frozen=True)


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


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Score a final paired DRB-I flight with historical instruments.")
    parser.add_argument("ledger", help="final paired DRB-I run ledger JSONL")
    parser.add_argument("--query", required=True, help="pinned query.subset.jsonl")
    parser.add_argument("--race-scorer", required=True, help="historical score_race.py")
    parser.add_argument("--fact-scorer", required=True, help="historical drb-score.py")
    parser.add_argument("--bars", required=True, help="historical bars.json")
    parser.add_argument("--race", action="append", default=[], metavar="ARM=PATH")
    parser.add_argument("--fact", action="append", default=[], metavar="ARM=PATH")
    parser.add_argument("--competitor-label", default="competitor")
    parser.add_argument("--p4", choices=VERDICTS, default="could-not-judge")
    args = parser.parse_args(argv)
    try:
        race_map = _arm_paths(args.race, "race")
        fact_map = _arm_paths(args.fact, "fact")
        competitor = None
        extra = sorted(set(race_map) - set(ARMS))
        if extra:
            if len(extra) != 1 or extra[0] not in ("competitor", "perplexity"):
                raise ValueError("only competitor or perplexity may be separate")
            competitor = {
                "label": extra[0],
                "race": race_map[extra[0]],
                "fact": fact_map.get(extra[0]),
            }
        instruments = {
            "query": args.query,
            "race_scorer": args.race_scorer,
            "fact_scorer": args.fact_scorer,
            "bars": args.bars,
            "race": {arm: race_map[arm] for arm in ARMS if arm in race_map},
            "fact": {arm: fact_map[arm] for arm in ARMS if arm in fact_map},
        }
        if competitor is not None:
            instruments["competitor"] = competitor
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
        report = score_drb1(args.ledger, instruments, manifest, p4=args.p4)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"drbone: {error}", file=sys.stderr)
        return 2
    print(json.dumps(report, ensure_ascii=False, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
