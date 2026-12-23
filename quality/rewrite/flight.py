"""Prepare, run, grade and re-verify matched DRB benchmark flights.

This module is the supervisor-side runner between explicit benchmark assets
and the four strict entry points:

- ``drb_inputs.load_frozen_tasks``
- ``drb_pairs.pair_frozen_runs``
- ``drbone.score_frozen_drb1``
- ``drbtwo.score_frozen_drb2``

It never calls a model, a judge or the network itself.  The caller supplies
explicit binary paths and SHA-256 digests, the registered scorer paths and
digests, a read-only retrieval snapshot, frozen model and judge settings,
per-task resource limits, a sentinel list separate from the holdout files and
a scoped grant.  Tests use fake binaries and synthetic fixtures only.

Lifecycle
    ``prepare_flight`` validates every input and writes a frozen plan before
    either arm runs.  It checks the input bytes through ``load_frozen_tasks``
    against the registered pin (DRB-I) or the separately supplied digest
    (DRB-II), hashes every binary, instrument, calibration file and the
    retrieval snapshot, checks that holdout paths are outside the candidate
    roots and snapshot, and checks the grant and optional model probe.  A
    rehearsal grant is recorded and can never be certified.

    ``generate_flight`` runs the candidate, current and optional DRB-II
    Perplexity arm task by task.  Each task gets a fresh root with ``home``,
    ``data``, ``tmp`` and ``run`` directories.  The binary receives only the
    prompt on standard input, the snapshot path, the budget and the model
    settings in argv/environment; holdout paths never enter argv, environment
    or stdin.  Candidate-visible bytes and the report are scanned against the
    sentinel list.  A leak, nonzero exit, missing output, timeout or budget
    breach leaves the task skipped and incomplete, never graded.  Admitted
    reports are copied into the supervisor store and hashed.  A small
    checkpoint stores only task IDs, run IDs, binary/input/report digests,
    costs, outcomes and statuses.  Separate candidate, current and competitor
    ledgers plus one read-only combined ledger snapshot are emitted.

    ``grade_flight`` verifies the frozen plan and admitted artifacts, pairs
    the read-only ledger snapshot with ``pair_frozen_runs``, gives the judge
    only report bytes whose digests equal the frozen index, binds every score
    row to its original task, arm, run ID and report digest, records the
    grading identity (judge, calibration and score-file digests) in a
    supervisor index, scores the same snapshot with the strict scorer, and
    rechecks pairing, bindings, snapshot digest and DRB-II rubric provenance.
    A new grading identity with a new judge and calibration may be authorized
    to regrade unchanged reports without regenerating them; score files and
    provenance for each grading identity stay separate.  A rehearsal result,
    including a regrade under a rehearsal grant, remains
    ``certifiable = False``.

    ``verify_flight`` repeats the artifact, checkpoint, ledger, grading,
    score-file, calibration and result checks on resume or certification.
    ``certify_flight`` refuses rehearsal, incomplete or unverifiable results
    and any flight whose tasks or DRB-I query digest differ from the
    registered ``acceptance.toml`` pin.

    Close comparisons are flagged when a primary score ties or omitting any
    one matched task pair changes the full-set pass/fail decision.  The
    full-set decision itself is never changed.

Grant
    A scoped grant is required before anything is written::

        {
          "id": "grant-...",
          "suite": "drb1" | "drb2",
          "tasks": [pinned task ids],
          "destination": "/absolute/work/root",
          "kind": "rehearsal" | "authorized",
          "authorization": "operator reference",   # required when authorized
          "regrade": false                          # true authorizes a new judge
        }

    ``kind = "authorized"`` additionally requires a read-only ``probe`` callable
    at prepare time returning ``{"ready": true, "model_id": "<frozen id>"}``.
    Flight never starts, wakes, reloads or swaps a model and never falls back
    to another provider or model; a missing or mismatched probe refuses before
    execution.  A rehearsal grant never produces a certifiable result.

Binary protocol
    Each executed arm is an explicit absolute file path with a declared
    SHA-256.  For each pinned task flight runs::

        <binary> --suite SUITE --task ID --arm ARM \
            --snapshot SNAPSHOT --budget JSON --settings JSON

    with the prompt text alone on stdin, a clean environment (``PATH``,
    ``HOME``, ``TMPDIR``, ``SVRNMESH_DATA_DIR``, ``FLIGHT_SUITE``,
    ``FLIGHT_ARM``, ``FLIGHT_TASK``, ``FLIGHT_SNAPSHOT``, ``FLIGHT_BUDGET``,
    ``FLIGHT_SETTINGS``) and a fresh working directory.  The binary writes
    ``report.md`` (UTF-8 report bytes) and ``usage.json`` (a JSON object with
    an ``outcome`` in ``ok``, ``unknown`` or ``blocked`` and a ``cost`` object
    with exactly the trial keys ``searches``, ``fetches``, ``rounds``,
    ``tokens``, ``wall_s`` and ``spend``) in its working directory.  Any cost
    above the frozen per-task limit is a budget breach.

Judge protocol
    ``judge(suite, reports)`` receives a list of report descriptors, each with
    ``task``, ``arm``, ``run_id``, ``report_sha256`` and ``bytes`` for an
    admitted report whose digest matches the frozen index.  It returns:

    - DRB-I: ``{"race": {arm: [rows]}, "fact": {arm: [rows]}}`` where every
      row carries its original ``id``, ``arm``, ``run_id`` and
      ``report_sha256``, plus ``overall_score`` (RACE) or ``counts`` (FACT);
    - DRB-II: ``{"scores": {arm: [rows]}}`` where every row carries its
      original ``id``, ``arm``, ``run_id`` and ``report_sha256``, plus
      ``total_score``.

    Flight never invents binding fields by joining on task ID after grading.
    A row naming another judge is refused.  Score files are written only from
    validated rows, with extra fields stripped.

Standard library only.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import shutil
import signal
import stat
import subprocess
import time
import tomllib
from collections.abc import Mapping
from pathlib import Path

from drb_inputs import load_frozen_tasks
from drb_pairs import PairingError, pair_frozen_runs
from drbone import score_frozen_drb1
from drbtwo import score_frozen_drb2

ACCEPTANCE = Path(__file__).resolve().with_name("acceptance.toml")
SUITES = ("drb1", "drb2")
ARMS = {
    "drb1": ("candidate", "current"),
    "drb2": ("candidate", "current", "perplexity"),
}
REQUIRED_ARMS = ("candidate", "current")
TRIAL_COST_KEYS = ("searches", "fetches", "rounds", "tokens", "wall_s", "spend")
TRIAL_COST_SET = frozenset(TRIAL_COST_KEYS)
_SHA256 = re.compile(r"[0-9a-f]{64}")
_GRADING_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")


class FlightError(ValueError):
    """A safe refusal whose message carries no holdout material."""


# --------------------------------------------------------------------- basics


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _is_digest(value) -> bool:
    return type(value) is str and _SHA256.fullmatch(value) is not None


def _is_int(value) -> bool:
    return type(value) is int


def _is_number(value) -> bool:
    return type(value) in (int, float) and math.isfinite(value) and value >= 0


def _is_text(value) -> bool:
    return type(value) is str and value.strip() != ""


def _is_judge(value) -> bool:
    if _is_text(value):
        return True
    return isinstance(value, Mapping) and bool(value)


def _canonical(value) -> str:
    return json.dumps(
        value, sort_keys=True, ensure_ascii=False, separators=(",", ":"), allow_nan=False
    )


def _json_file_bytes(value) -> bytes:
    return (
        json.dumps(
            value, sort_keys=True, ensure_ascii=False, indent=2, allow_nan=False
        )
        + "\n"
    ).encode("utf-8")


def _check_finite(value, where: str) -> None:
    stack = [value]
    seen = set()
    while stack:
        item = stack.pop()
        if type(item) is float:
            if not math.isfinite(item):
                raise FlightError(f"{where} contains a non-finite number")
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
            stack.extend(item)


def _atomic_write(path: Path, data: bytes, mode: int | None = None) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + f".tmp.{os.getpid()}")
    temporary.write_bytes(data)
    if mode is not None:
        os.chmod(temporary, mode)
    os.replace(temporary, path)


def _write_json(path: Path, value, mode: int | None = None) -> bytes:
    data = _json_file_bytes(value)
    _atomic_write(path, data, mode)
    return data


def _read_json(path: Path, label: str):
    try:
        data = path.read_bytes()
    except OSError:
        raise FlightError(f"missing or unreadable {label}")
    try:
        value = json.loads(
            data.decode("utf-8"),
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise FlightError(f"{label} is not valid JSON")
    except FlightError as error:
        raise FlightError(f"{label} {error}")
    return value


def _reject_constant(_value):
    raise FlightError("contains a non-finite number")


def _finite_float(text):
    value = float(text)
    if not math.isfinite(value):
        raise FlightError("contains a non-finite number")
    return value


def _unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise FlightError("contains a duplicate key")
        result[key] = value
    return result


def _safe_load_tasks(suite, path, manifest, input_sha256):
    result = None
    message = None
    try:
        result = load_frozen_tasks(suite, path, manifest, input_sha256=input_sha256)
    except (OSError, ValueError, TypeError) as error:
        message = str(error)
        result = None
    if message is not None:
        raise FlightError(message)
    return result


def _safe_pair(suite, ledger, manifest, expected):
    pairing = None
    report = None
    message = None
    try:
        pairing = pair_frozen_runs(suite, ledger, manifest, expected=expected)
    except PairingError as error:
        message = str(error)
        report = error.report
    except (OSError, ValueError, TypeError) as error:
        message = str(error)
    if message is not None:
        return None, report, message
    return pairing, None, None


def _safe_score(suite, ledger, instruments, manifest):
    report = None
    message = None
    try:
        if suite == "drb1":
            report = score_frozen_drb1(ledger, instruments, manifest)
        else:
            report = score_frozen_drb2(ledger, instruments, manifest)
    except (OSError, ValueError, TypeError) as error:
        message = str(error)
        report = None
    if message is not None:
        return None, message
    return report, None


# -------------------------------------------------------------------- manifest


def _load_manifest(manifest) -> dict:
    if isinstance(manifest, (str, os.PathLike)):
        try:
            data = Path(manifest).read_bytes()
        except OSError:
            raise FlightError("missing manifest file")
        try:
            value = tomllib.loads(data.decode("utf-8"))
        except (UnicodeDecodeError, tomllib.TOMLDecodeError):
            raise FlightError("manifest is not valid TOML")
    elif isinstance(manifest, Mapping):
        value = manifest
    else:
        raise FlightError("manifest must be a mapping or a TOML path")
    if not isinstance(value, Mapping):
        raise FlightError("manifest must be a mapping or a TOML path")
    return json.loads(_canonical(value))


def _pinned(manifest: Mapping, suite: str) -> tuple[list[int], str | None]:
    cases = manifest.get("case")
    if not isinstance(cases, Mapping) or not isinstance(cases.get(suite), Mapping):
        raise FlightError(f"manifest has no case.{suite} pin")
    pin = cases[suite]
    tasks = pin.get("tasks")
    if not isinstance(tasks, list) or not tasks:
        raise FlightError(f"{suite} pin tasks must be a nonempty list")
    if any(not _is_int(task) for task in tasks):
        raise FlightError(f"{suite} pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise FlightError(f"{suite} pin tasks must not contain duplicates")
    digest = pin.get("query_sha256") if suite == "drb1" else None
    if suite == "drb1" and not _is_digest(digest):
        raise FlightError("drb1 pin query_sha256 must be 64 lowercase hexadecimal digits")
    return list(tasks), digest


# ----------------------------------------------------------------------- grant


def _load_grant(grant, suite: str, tasks: list[int], work_root: Path) -> dict:
    if isinstance(grant, (str, os.PathLike)):
        value = _read_json(Path(grant), "grant")
    elif isinstance(grant, Mapping):
        value = grant
    else:
        value = None
    if not isinstance(value, Mapping):
        raise FlightError("execution requires a scoped grant")
    ident = value.get("id")
    if not _is_text(ident):
        raise FlightError("grant id must be a nonempty string")
    if value.get("suite") != suite:
        raise FlightError("grant suite does not match flight suite")
    if value.get("tasks") != tasks:
        raise FlightError("grant tasks do not match pinned tasks")
    destination = value.get("destination")
    if not isinstance(destination, (str, os.PathLike)):
        raise FlightError("grant destination must be a path")
    if Path(destination).resolve() != work_root.resolve():
        raise FlightError("grant destination does not match work root")
    kind = value.get("kind")
    if kind not in ("rehearsal", "authorized"):
        raise FlightError("grant kind must be rehearsal or authorized")
    authorization = value.get("authorization")
    if kind == "authorized" and not _is_text(authorization):
        raise FlightError("authorized grant requires an authorization reference")
    regrade = value.get("regrade", False)
    if type(regrade) is not bool:
        raise FlightError("grant regrade must be a boolean")
    return {
        "id": ident,
        "suite": suite,
        "tasks": list(tasks),
        "destination": str(work_root.resolve()),
        "kind": kind,
        "authorization": authorization if kind == "authorized" else None,
        "regrade": regrade,
    }


# --------------------------------------------------------------- validation bits


def _check_budgets(budgets) -> dict:
    if not isinstance(budgets, Mapping):
        raise FlightError("budgets must be an object")
    if set(budgets) != TRIAL_COST_SET:
        raise FlightError(
            "budgets must contain exactly searches, fetches, rounds, tokens, wall_s and spend"
        )
    clean = {}
    for key in TRIAL_COST_KEYS:
        value = budgets[key]
        if not _is_number(value):
            raise FlightError(f"budget {key} must be a nonnegative finite number")
        clean[key] = value
    return clean


def _check_settings(model_settings, judge_settings) -> tuple[dict, object]:
    if not isinstance(model_settings, Mapping) or not model_settings:
        raise FlightError("model settings must be a nonempty object")
    _check_finite(model_settings, "model settings")
    clean_model = json.loads(_canonical(model_settings))
    model = clean_model.get("model") or clean_model.get("model_id")
    if not _is_text(model):
        raise FlightError("model settings must name a model")
    if not _is_judge(judge_settings):
        raise FlightError("judge settings must be a nonempty string or object")
    _check_finite(judge_settings, "judge settings")
    clean_judge = json.loads(_canonical(judge_settings))
    return clean_model, clean_judge


def _check_model_probe(probe, model_settings, grant) -> None:
    if probe is None:
        if grant["kind"] == "authorized":
            raise FlightError("authorized flight requires a model identity probe")
        return
    if not callable(probe):
        raise FlightError("model probe must be callable")
    message = None
    answer = None
    try:
        answer = probe(dict(model_settings))
    except Exception as error:  # probe failure is reported as safe text only
        message = str(error)
    if message is not None:
        raise FlightError(f"model probe failed: {message}")
    if not isinstance(answer, Mapping) or answer.get("ready") is not True:
        raise FlightError("model service is not ready")
    expected = model_settings.get("model") or model_settings.get("model_id")
    if answer.get("model_id") != expected:
        raise FlightError("model service identity does not match frozen model settings")


def _resolve_instrument(name, value, digests, *, require_digest=True):
    expected = None
    if isinstance(value, Mapping):
        if "path" not in value:
            raise FlightError(f"missing instrument path: {name}")
        path_value = value.get("path")
        if "sha256" in value:
            expected = value["sha256"]
            if not _is_digest(expected):
                raise FlightError(
                    f"instrument {name} sha256 must be 64 lowercase hexadecimal digits"
                )
    else:
        path_value = value
    if isinstance(digests, Mapping) and name in digests:
        pinned = digests[name]
        if not _is_digest(pinned):
            raise FlightError(
                f"instrument {name} pinned sha256 must be 64 lowercase hexadecimal digits"
            )
        if expected is not None and expected != pinned:
            raise FlightError(f"instrument {name} has conflicting sha256 pins")
        expected = pinned
    if require_digest and expected is None:
        raise FlightError(f"instrument {name} requires a pinned sha256 digest")
    if not isinstance(path_value, (str, os.PathLike)):
        raise FlightError(f"missing instrument: {name}")
    path = Path(path_value).resolve()
    if not path.is_file():
        raise FlightError(f"missing instrument file: {name} ({path})")
    try:
        data = path.read_bytes()
    except OSError:
        raise FlightError(f"missing instrument file: {name} ({path})")
    actual = _sha256(data)
    if expected is not None and actual != expected:
        raise FlightError(
            f"instrument {name} sha256 mismatch: expected {expected}, got {actual}"
        )
    return {"path": str(path), "sha256": actual, "bytes": data}


def _parse_calibration(name: str, data: bytes, judge_settings) -> dict:
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise FlightError(f"instrument {name} is not valid JSON")
    try:
        value = json.loads(
            text,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
            parse_float=_finite_float,
        )
    except json.JSONDecodeError:
        raise FlightError(f"instrument {name} is not valid JSON")
    except FlightError as error:
        raise FlightError(f"instrument {name} {error}")
    if not isinstance(value, dict):
        raise FlightError(f"instrument {name} must be a JSON object")
    if value.get("valid") is not True:
        raise FlightError("instrument calibration is not valid")
    if not _is_judge(value.get("judge")):
        raise FlightError("instrument calibration judge must be a nonempty string or object")
    if _canonical(value.get("judge")) != _canonical(judge_settings):
        raise FlightError("instrument calibration judge does not match judge settings")
    if not _is_digest(value.get("sha256")):
        raise FlightError(
            "instrument calibration sha256 must be 64 lowercase hexadecimal digits"
        )
    return value


def _resolve_binaries(binaries, suite: str) -> dict:
    if not isinstance(binaries, Mapping):
        raise FlightError("binaries must be a mapping")
    allowed = set(ARMS[suite])
    if not set(REQUIRED_ARMS) <= set(binaries):
        raise FlightError("binaries must name candidate and current")
    extra = sorted(set(binaries) - allowed)
    if extra:
        raise FlightError(f"unsupported binary arm: {extra[0]}")
    resolved = {}
    for arm in ARMS[suite]:
        if arm not in binaries:
            continue
        spec = binaries[arm]
        if not isinstance(spec, Mapping):
            raise FlightError(f"{arm} binary must be an object with path and sha256")
        path_value = spec.get("path")
        declared = spec.get("sha256")
        if not isinstance(path_value, (str, os.PathLike)):
            raise FlightError(f"{arm} binary path is missing")
        path = Path(path_value)
        if not path.is_absolute():
            raise FlightError(f"{arm} binary path must be an explicit absolute path")
        if not _is_digest(declared):
            raise FlightError(
                f"{arm} binary sha256 must be 64 lowercase hexadecimal digits"
            )
        path = path.resolve()
        if not path.is_file():
            raise FlightError(f"missing {arm} binary ({path})")
        try:
            data = path.read_bytes()
        except OSError:
            raise FlightError(f"missing {arm} binary ({path})")
        actual = _sha256(data)
        if actual != declared:
            raise FlightError(
                f"{arm} binary sha256 mismatch: expected {declared}, got {actual}"
            )
        resolved[arm] = {"path": str(path), "sha256": actual}
    return resolved


def _snapshot_digest(path: Path) -> str:
    if path.is_file():
        return _sha256(path.read_bytes())
    if not path.is_dir():
        raise FlightError("snapshot is missing")
    digest = hashlib.sha256()
    for child in sorted(path.rglob("*")):
        relative = child.relative_to(path).as_posix()
        if child.is_dir():
            digest.update(b"D" + relative.encode("utf-8") + b"\0")
        elif child.is_file():
            digest.update(
                b"F" + relative.encode("utf-8") + b"\0"
                + _sha256(child.read_bytes()).encode("ascii")
            )
    return digest.hexdigest()


def _check_snapshot(snapshot) -> tuple[Path, str]:
    path = Path(snapshot)
    if not path.exists():
        raise FlightError("snapshot is missing")
    path = path.resolve()
    entries = [path] + list(path.rglob("*")) if path.is_dir() else [path]
    for entry in entries:
        try:
            mode = entry.lstat().st_mode
        except OSError:
            raise FlightError("snapshot is unreadable")
        if mode & 0o222:
            raise FlightError("snapshot must be read-only")
    return path, _snapshot_digest(path)


def _is_inside(child: Path, parent: Path) -> bool:
    try:
        child.relative_to(parent)
        return True
    except ValueError:
        return False


def _check_holdout_isolation(work_root: Path, snapshot: Path, holdout_paths) -> None:
    arms_root = (work_root / "arms").resolve()
    snapshot = snapshot.resolve()
    if _is_inside(snapshot, arms_root) or snapshot == arms_root:
        raise FlightError("snapshot must stay outside the candidate roots")
    for item in holdout_paths:
        path = Path(item).resolve()
        if path == snapshot or _is_inside(path, snapshot):
            raise FlightError("holdout path is inside the candidate snapshot")
        if path == arms_root or _is_inside(path, arms_root):
            raise FlightError("holdout path is inside the candidate roots")


def _validate_sentinels(sentinels) -> list[str]:
    if isinstance(sentinels, (str, bytes)):
        raise FlightError("sentinels must be a sequence of nonempty strings")
    try:
        items = list(sentinels)
    except TypeError:
        raise FlightError("sentinels must be a sequence of nonempty strings")
    for item in items:
        if not _is_text(item):
            raise FlightError("sentinels must be a sequence of nonempty strings")
    return items


def _scan_bytes(data: bytes, sentinels) -> bool:
    return any(item.encode("utf-8") in data for item in sentinels)


def _scan_tree(root: Path, sentinels) -> bool:
    if not sentinels or not root.exists():
        return False
    if root.is_file():
        try:
            return _scan_bytes(root.read_bytes(), sentinels)
        except OSError:
            return False
    for child in root.rglob("*"):
        relative = child.relative_to(root).as_posix()
        if _scan_bytes(relative.encode("utf-8"), sentinels):
            return True
        if child.is_file():
            try:
                if _scan_bytes(child.read_bytes(), sentinels):
                    return True
            except OSError:
                continue
    return False


# -------------------------------------------------------------------- prepare


def prepare_flight(
    work_root,
    suite: str,
    *,
    input_path,
    input_sha256: str,
    binaries,
    instruments,
    snapshot,
    model_settings,
    judge_settings,
    budgets,
    grant,
    sentinels=(),
    holdout_paths=(),
    manifest=ACCEPTANCE,
    probe=None,
) -> dict:
    """Validate all inputs and freeze the supervisor plan before either arm."""
    if suite not in SUITES:
        raise FlightError(f"unknown suite {suite!r}")
    root = Path(work_root).resolve()
    manifest_map = _load_manifest(manifest)
    tasks, registered_query = _pinned(manifest_map, suite)
    grant_map = _load_grant(grant, suite, tasks, root)
    sentinels = _validate_sentinels(sentinels)
    budgets = _check_budgets(budgets)
    model_settings, judge_settings = _check_settings(model_settings, judge_settings)
    _check_model_probe(probe, model_settings, grant_map)

    if not _is_digest(input_sha256):
        raise FlightError("input_sha256 must be 64 lowercase hexadecimal digits")
    input_file = Path(input_path)
    if not input_file.is_file():
        raise FlightError("missing benchmark input file")
    input_file = input_file.resolve()
    try:
        actual_input = _sha256(input_file.read_bytes())
    except OSError:
        raise FlightError("missing benchmark input file")
    if actual_input != input_sha256:
        raise FlightError(
            f"input sha256 mismatch: expected {input_sha256}, got {actual_input}"
        )
    if suite == "drb1" and registered_query != input_sha256:
        raise FlightError("input sha256 does not match the registered query pin")
    pairs = _safe_load_tasks(suite, input_file, manifest_map, input_sha256)
    if [task for task, _prompt in pairs] != tasks:
        raise FlightError(f"{suite} input rows do not match pinned task order")

    if not isinstance(instruments, Mapping):
        raise FlightError("instruments must be a mapping")
    digests = instruments.get("digests")
    if digests is not None and not isinstance(digests, Mapping):
        raise FlightError("instrument digests must be a mapping")
    if suite == "drb1":
        required = ("query", "race_scorer", "fact_scorer", "bars")
    else:
        required = ("tasks_and_rubrics", "scorer", "calibration")
    resolved_instruments = {}
    calibration = None
    perplexity_interval = None
    for name in required:
        if name not in instruments or instruments.get(name) is None:
            raise FlightError(f"missing instrument: {name}")
        resolved = _resolve_instrument(name, instruments[name], digests)
        if name in ("query", "tasks_and_rubrics") and resolved["sha256"] != input_sha256:
            raise FlightError(f"instrument {name} sha256 does not match the input digest")
        resolved_instruments[name] = {
            "path": resolved["path"],
            "sha256": resolved["sha256"],
        }
        if name == "calibration":
            calibration = _parse_calibration("calibration", resolved["bytes"], judge_settings)
    if suite == "drb2":
        intervals = instruments.get("intervals")
        if intervals is not None:
            if not isinstance(intervals, Mapping):
                raise FlightError("intervals must be a mapping")
            unknown = sorted(set(intervals) - {"perplexity"})
            if unknown:
                raise FlightError("flight accepts only the perplexity interval")
            if "perplexity" in intervals:
                interval = intervals["perplexity"]
                if not isinstance(interval, Mapping):
                    raise FlightError("invalid interval for perplexity")
                lower = interval.get("lower")
                upper = interval.get("upper")
                if not (
                    type(lower) in (int, float)
                    and type(upper) in (int, float)
                    and math.isfinite(lower)
                    and math.isfinite(upper)
                    and lower <= upper
                ):
                    raise FlightError("invalid interval for perplexity")
                perplexity_interval = json.loads(_canonical(interval))

    resolved_binaries = _resolve_binaries(binaries, suite)
    snapshot_path, snapshot_sha = _check_snapshot(snapshot)
    holdout = [input_file]
    try:
        for item in holdout_paths:
            holdout.append(Path(item))
    except TypeError:
        raise FlightError("holdout_paths must be a sequence of paths")
    holdout.extend(
        Path(entry["path"]) for entry in resolved_instruments.values()
    )
    _check_holdout_isolation(root, snapshot_path, holdout)

    conditions = {
        "budgets": budgets,
        "judge": judge_settings,
        "settings": model_settings,
    }
    run_ids = {
        arm: {str(task): f"{arm}-{suite}-{task}" for task in tasks}
        for arm in resolved_binaries
    }
    plan = {
        "version": 1,
        "suite": suite,
        "tasks": tasks,
        "manifest": manifest_map,
        "input_path": str(input_file),
        "input_sha256": input_sha256,
        "binaries": resolved_binaries,
        "instruments": resolved_instruments,
        "calibration": calibration,
        "perplexity_interval": perplexity_interval,
        "snapshot": {"path": str(snapshot_path), "sha256": snapshot_sha},
        "holdout_paths": [str(Path(item).resolve()) for item in holdout],
        "model_settings": model_settings,
        "judge_settings": judge_settings,
        "budgets": budgets,
        "conditions": conditions,
        "grant": grant_map,
        "rehearsal": grant_map["kind"] != "authorized",
        "run_ids": run_ids,
    }
    plan_sha = _sha256(_canonical(plan).encode("utf-8"))
    supervisor = root / "supervisor"
    plan_path = supervisor / "plan.json"
    if plan_path.exists():
        existing = _read_json(plan_path, "frozen plan")
        if _canonical(existing) != _canonical(plan):
            raise FlightError("frozen plan does not match existing flight on resume")
        try:
            recorded = (supervisor / "plan.sha256").read_text(encoding="ascii").strip()
        except OSError:
            raise FlightError("missing frozen plan digest")
        if recorded != plan_sha:
            raise FlightError("frozen plan digest mismatch")
        return plan
    supervisor.mkdir(parents=True, exist_ok=True)
    _write_json(plan_path, plan)
    _atomic_write(supervisor / "plan.sha256", (plan_sha + "\n").encode("ascii"))
    return plan


def _load_plan(work_root) -> tuple[Path, dict, str]:
    root = Path(work_root).resolve()
    supervisor = root / "supervisor"
    plan = _read_json(supervisor / "plan.json", "frozen plan")
    if not isinstance(plan, dict):
        raise FlightError("frozen plan must be a JSON object")
    plan_sha = _sha256(_canonical(plan).encode("utf-8"))
    try:
        recorded = (supervisor / "plan.sha256").read_text(encoding="ascii").strip()
    except OSError:
        raise FlightError("missing frozen plan digest")
    if recorded != plan_sha:
        raise FlightError("frozen plan digest mismatch")
    return root, plan, plan_sha


# ------------------------------------------------------------------- artifacts


def _verify_artifacts(root: Path, plan: Mapping) -> dict[int, str]:
    suite = plan["suite"]
    input_path = Path(plan["input_path"])
    if not input_path.is_file():
        raise FlightError("missing benchmark input file")
    try:
        actual = _sha256(input_path.read_bytes())
    except OSError:
        raise FlightError("missing benchmark input file")
    if actual != plan["input_sha256"]:
        raise FlightError("input bytes changed since the frozen plan")
    for arm, spec in plan["binaries"].items():
        path = Path(spec["path"])
        if not path.is_file():
            raise FlightError(f"missing {arm} binary")
        try:
            digest = _sha256(path.read_bytes())
        except OSError:
            raise FlightError(f"missing {arm} binary")
        if digest != spec["sha256"]:
            raise FlightError(f"{arm} binary digest changed since the frozen plan")
    for name, spec in plan["instruments"].items():
        path = Path(spec["path"])
        if not path.is_file():
            raise FlightError(f"missing instrument file: {name}")
        try:
            digest = _sha256(path.read_bytes())
        except OSError:
            raise FlightError(f"missing instrument file: {name}")
        if digest != spec["sha256"]:
            raise FlightError(f"instrument {name} sha256 mismatch since the frozen plan")
    if suite == "drb2" and plan.get("calibration") is not None:
        _parse_calibration(
            "calibration",
            Path(plan["instruments"]["calibration"]["path"]).read_bytes(),
            plan["judge_settings"],
        )
    snapshot = Path(plan["snapshot"]["path"])
    snapshot_path, snapshot_sha = _check_snapshot(snapshot)
    if snapshot_path != Path(plan["snapshot"]["path"]).resolve() or snapshot_sha != plan["snapshot"]["sha256"]:
        raise FlightError("snapshot changed since the frozen plan")
    _check_holdout_isolation(
        root, snapshot_path, plan.get("holdout_paths", [])
    )
    pairs = _safe_load_tasks(
        suite, input_path, plan["manifest"], plan["input_sha256"]
    )
    if [task for task, _prompt in pairs] != plan["tasks"]:
        raise FlightError(f"{suite} input rows do not match pinned task order")
    return {task: prompt for task, prompt in pairs}


# ------------------------------------------------------------------ checkpoint


def _ledger_record(plan: Mapping, arm: str, task: int, entry: Mapping, conditions, calibration):
    run_id = plan["run_ids"][arm][str(task)]
    if entry.get("status") == "final":
        record = {
            "suite": plan["suite"],
            "task": task,
            "arm": arm,
            "run_id": run_id,
            "status": "final",
            "audited": True,
            "report_sha256": entry["report_sha256"],
            "outcome": entry["outcome"],
            "input_sha256": plan["input_sha256"],
            "binary_sha256": plan["binaries"][arm]["sha256"],
            "conditions": conditions,
            "cost": dict(entry["cost"]),
        }
        if plan["suite"] == "drb2":
            record["calibration"] = dict(calibration)
        return record
    return {
        "suite": plan["suite"],
        "task": task,
        "arm": arm,
        "run_id": run_id,
        "status": "skipped",
        "input_sha256": plan["input_sha256"],
        "binary_sha256": plan["binaries"][arm]["sha256"],
    }


def _ledger_bytes(plan: Mapping, checkpoint: Mapping, conditions, calibration, arm=None):
    lines = []
    arms = [arm] if arm is not None else list(plan["binaries"])
    for current_arm in arms:
        for task in plan["tasks"]:
            entry = checkpoint["arms"].get(current_arm, {}).get(str(task))
            if entry is None:
                continue
            record = _ledger_record(
                plan, current_arm, task, entry, conditions, calibration
            )
            lines.append(json.dumps(record, sort_keys=True, ensure_ascii=False) + "\n")
    return "".join(lines).encode("utf-8")


def _write_ledgers(
    root: Path,
    plan: Mapping,
    checkpoint: Mapping,
    *,
    conditions,
    calibration,
    snapshot_path: Path,
    separate_dir: Path | None = None,
) -> tuple[bytes, str]:
    combined = _ledger_bytes(plan, checkpoint, conditions, calibration)
    if separate_dir is not None:
        for arm in plan["binaries"]:
            data = _ledger_bytes(plan, checkpoint, conditions, calibration, arm=arm)
            _atomic_write(separate_dir / f"{arm}.jsonl", data, 0o444)
    _atomic_write(snapshot_path, combined, 0o444)
    return combined, _sha256(combined)


def _write_checkpoint(root: Path, checkpoint: Mapping) -> None:
    _write_json(root / "supervisor" / "checkpoint.json", checkpoint)


def _load_checkpoint(root: Path, plan: Mapping, plan_sha: str, *, verify_reports=True):
    path = root / "supervisor" / "checkpoint.json"
    if not path.exists():
        return {
            "plan_sha256": plan_sha,
            "suite": plan["suite"],
            "input_sha256": plan["input_sha256"],
            "arms": {arm: {} for arm in plan["binaries"]},
        }
    checkpoint = _read_json(path, "checkpoint")
    if not isinstance(checkpoint, dict):
        raise FlightError("checkpoint must be a JSON object")
    if checkpoint.get("plan_sha256") != plan_sha:
        raise FlightError("checkpoint does not match the frozen plan")
    if checkpoint.get("suite") != plan["suite"] or checkpoint.get("input_sha256") != plan["input_sha256"]:
        raise FlightError("checkpoint does not match the frozen suite or input")
    arms = checkpoint.get("arms")
    if not isinstance(arms, dict):
        raise FlightError("checkpoint arms must be an object")
    for arm in plan["binaries"]:
        entries = arms.get(arm)
        if not isinstance(entries, dict):
            raise FlightError(f"checkpoint is missing arm {arm}")
        for task in plan["tasks"]:
            entry = entries.get(str(task))
            if entry is None:
                continue
            if not isinstance(entry, dict):
                raise FlightError("checkpoint entry must be an object")
            status = entry.get("status")
            if status == "draft":
                raise FlightError("ungraded draft cannot be graded or resumed")
            if status not in ("final", "skipped"):
                raise FlightError("checkpoint entry has an invalid status")
            run_id = entry.get("run_id")
            if run_id != plan["run_ids"][arm][str(task)]:
                raise FlightError("checkpoint run identity does not match the frozen plan")
            if status == "final":
                if entry.get("binary_sha256") != plan["binaries"][arm]["sha256"]:
                    raise FlightError("checkpoint binary digest does not match the frozen plan")
                if entry.get("input_sha256") != plan["input_sha256"]:
                    raise FlightError("checkpoint input digest does not match the frozen plan")
                if not _is_digest(entry.get("report_sha256")):
                    raise FlightError("checkpoint report digest is invalid")
                cost = entry.get("cost")
                if not isinstance(cost, Mapping) or set(cost) != TRIAL_COST_SET:
                    raise FlightError("checkpoint cost fields are invalid")
                for key in TRIAL_COST_KEYS:
                    if not _is_number(cost[key]):
                        raise FlightError("checkpoint cost fields are invalid")
                if entry.get("outcome") not in ("ok", "unknown", "blocked"):
                    raise FlightError("checkpoint outcome is invalid")
                if verify_reports:
                    report_path = root / "supervisor" / "reports" / arm / f"{task}.md"
                    if not report_path.is_file():
                        raise FlightError("missing admitted report")
                    try:
                        report_bytes = report_path.read_bytes()
                    except OSError:
                        raise FlightError("missing admitted report")
                    if _sha256(report_bytes) != entry["report_sha256"]:
                        raise FlightError("stale resumed report: admitted report digest changed")
                    run_report = root / "arms" / arm / str(task) / "run" / "report.md"
                    if not run_report.is_file():
                        raise FlightError("missing admitted report artifact")
                    try:
                        run_bytes = run_report.read_bytes()
                    except OSError:
                        raise FlightError("missing admitted report artifact")
                    if _sha256(run_bytes) != entry["report_sha256"]:
                        raise FlightError("stale resumed report: run report digest changed")
    return checkpoint


def _verify_generation(root: Path, plan: Mapping, plan_sha: str):
    _verify_artifacts(root, plan)
    checkpoint = _load_checkpoint(root, plan, plan_sha, verify_reports=True)
    expected = _ledger_bytes(
        plan,
        checkpoint,
        plan["conditions"],
        plan.get("calibration"),
    )
    snapshot = root / "supervisor" / "ledger.jsonl"
    if not snapshot.is_file():
        raise FlightError("missing ledger snapshot")
    try:
        actual = snapshot.read_bytes()
    except OSError:
        raise FlightError("missing ledger snapshot")
    if actual != expected:
        raise FlightError("ledger snapshot changed since generation")
    return checkpoint


# ------------------------------------------------------------------ generation


def _clean_env(arm, task, suite, root, snapshot, budgets, model_settings):
    task_root = root / "arms" / arm / str(task)
    return {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(task_root / "home"),
        "TMPDIR": str(task_root / "tmp"),
        "SVRNMESH_DATA_DIR": str(task_root / "data"),
        "FLIGHT_SUITE": suite,
        "FLIGHT_ARM": arm,
        "FLIGHT_TASK": str(task),
        "FLIGHT_SNAPSHOT": str(snapshot),
        "FLIGHT_BUDGET": _canonical(budgets),
        "FLIGHT_SETTINGS": _canonical(model_settings),
    }


def _parse_usage(data: bytes):
    message = None
    value = None
    try:
        text = data.decode("utf-8")
        value = json.loads(
            text,
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
            parse_float=_finite_float,
        )
    except (UnicodeDecodeError, json.JSONDecodeError):
        message = "invalid usage record"
    except FlightError:
        message = "invalid usage record"
    if message is not None:
        return None, message
    if not isinstance(value, dict):
        return None, "invalid usage record"
    cost = value.get("cost")
    if not isinstance(cost, dict) or set(cost) != TRIAL_COST_SET:
        return None, "invalid usage record"
    clean_cost = {}
    for key in TRIAL_COST_KEYS:
        amount = cost[key]
        if not _is_number(amount):
            return None, "invalid usage record"
        clean_cost[key] = amount
    outcome = value.get("outcome", "ok")
    if outcome not in ("ok", "unknown", "blocked"):
        return None, "invalid outcome"
    return {"cost": clean_cost, "outcome": outcome}, None


def generate_flight(work_root, *, sentinels=(), resume: bool = True) -> dict:
    """Run every frozen arm/task, checkpointing and emitting the ledgers."""
    root, plan, plan_sha = _load_plan(work_root)
    sentinels = _validate_sentinels(sentinels)
    prompts = _verify_artifacts(root, plan)
    checkpoint = _load_checkpoint(root, plan, plan_sha, verify_reports=True)
    if not resume and any(checkpoint["arms"][arm] for arm in checkpoint["arms"]):
        raise FlightError("checkpoint exists and resume is disabled")
    grading_index = _load_gradings(root)
    if grading_index.get("active") is not None:
        incomplete = any(
            checkpoint["arms"][arm].get(str(task), {}).get("status") != "final"
            for arm in plan["binaries"]
            for task in plan["tasks"]
        )
        if incomplete:
            raise FlightError("flight is already graded and incomplete tasks cannot be rerun")
        _verify_generation(root, plan, plan_sha)
        snapshot_file = root / "supervisor" / "ledger.jsonl"
        return {
            "suite": plan["suite"],
            "plan_sha256": plan_sha,
            "ledger_sha256": _sha256(snapshot_file.read_bytes()),
            "complete": True,
            "checkpoint": checkpoint,
        }

    supervisor = root / "supervisor"
    snapshot = Path(plan["snapshot"]["path"])
    snapshot_hit = _scan_tree(snapshot, sentinels)
    conditions = plan["conditions"]
    calibration = plan.get("calibration")

    def persist():
        _write_checkpoint(root, checkpoint)
        _write_ledgers(
            root,
            plan,
            checkpoint,
            conditions=conditions,
            calibration=calibration,
            snapshot_path=supervisor / "ledger.jsonl",
            separate_dir=supervisor / "ledgers",
        )

    for arm in plan["binaries"]:
        binary = Path(plan["binaries"][arm]["path"])
        binary_sha = plan["binaries"][arm]["sha256"]
        for task in plan["tasks"]:
            entry = checkpoint["arms"][arm].get(str(task))
            if entry is not None and entry.get("status") == "final":
                continue
            task_root = root / "arms" / arm / str(task)
            if task_root.exists():
                shutil.rmtree(task_root)
            for name in ("home", "data", "tmp", "run"):
                (task_root / name).mkdir(parents=True, exist_ok=True)
            prompt = prompts[task]
            budget_json = _canonical(plan["budgets"])
            settings_json = _canonical(plan["model_settings"])
            argv = [
                str(binary),
                "--suite",
                plan["suite"],
                "--task",
                str(task),
                "--arm",
                arm,
                "--snapshot",
                str(snapshot),
                "--budget",
                budget_json,
                "--settings",
                settings_json,
            ]
            env = _clean_env(
                arm,
                task,
                plan["suite"],
                root,
                snapshot,
                plan["budgets"],
                plan["model_settings"],
            )
            visible = [prompt.encode("utf-8")]
            visible.extend(item.encode("utf-8") for item in argv)
            for key, value in env.items():
                visible.append(key.encode("utf-8"))
                visible.append(value.encode("utf-8"))
            leak = snapshot_hit or any(_scan_bytes(item, sentinels) for item in visible)
            reason = None
            if leak:
                reason = "sentinel leak in candidate input"
            timed_out = False
            returncode = None
            start = time.monotonic()
            if reason is None:
                process = None
                try:
                    process = subprocess.Popen(
                        argv,
                        cwd=str(task_root / "run"),
                        env=env,
                        stdin=subprocess.PIPE,
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        start_new_session=True,
                    )
                    timeout = plan["budgets"]["wall_s"]
                    process.communicate(
                        input=prompt.encode("utf-8"),
                        timeout=timeout if timeout > 0 else None,
                    )
                except subprocess.TimeoutExpired:
                    timed_out = True
                    if process is not None:
                        try:
                            os.killpg(os.getpgid(process.pid), signal.SIGKILL)
                        except OSError:
                            pass
                        process.communicate()
                except OSError:
                    reason = "binary could not be executed"
                if process is not None:
                    returncode = process.returncode
            elapsed = time.monotonic() - start

            if (
                sentinels
                and reason is None
                and task_root.exists()
                and _scan_tree(task_root, sentinels)
            ):
                reason = "sentinel leak in task output"
                shutil.rmtree(task_root, ignore_errors=True)

            report_bytes = None
            if reason is None:
                if timed_out:
                    reason = "timed out"
                elif returncode != 0:
                    reason = "binary exited nonzero"
                else:
                    report_path = task_root / "run" / "report.md"
                    usage_path = task_root / "run" / "usage.json"
                    if not report_path.is_file() or not usage_path.is_file():
                        reason = "missing report or usage"
                    else:
                        try:
                            report_bytes = report_path.read_bytes()
                            usage_bytes = usage_path.read_bytes()
                        except OSError:
                            reason = "missing report or usage"
                        else:
                            if not report_bytes:
                                reason = "empty report"
                            elif _scan_bytes(report_bytes, sentinels) or _scan_bytes(
                                usage_bytes, sentinels
                            ):
                                reason = "sentinel leak in task output"
                                try:
                                    report_path.unlink()
                                    usage_path.unlink()
                                except OSError:
                                    pass
                                report_bytes = None
                            else:
                                usage, error = _parse_usage(usage_bytes)
                                if error is not None:
                                    reason = error
                                else:
                                    cost = usage["cost"]
                                    cost["wall_s"] = max(float(cost["wall_s"]), elapsed)
                                    breach = None
                                    if elapsed > plan["budgets"]["wall_s"]:
                                        breach = "wall_s"
                                    else:
                                        for key in TRIAL_COST_KEYS:
                                            if cost[key] > plan["budgets"][key]:
                                                breach = key
                                                break
                                    if breach is not None:
                                        reason = f"budget breach: {breach}"
                                        report_bytes = None
                                    else:
                                        outcome = usage["outcome"]
                                        report_sha = _sha256(report_bytes)
                                        report_store = (
                                            supervisor / "reports" / arm / f"{task}.md"
                                        )
                                        _atomic_write(report_store, report_bytes)
                                        entry = {
                                            "run_id": plan["run_ids"][arm][str(task)],
                                            "status": "final",
                                            "binary_sha256": binary_sha,
                                            "input_sha256": plan["input_sha256"],
                                            "report_sha256": report_sha,
                                            "cost": cost,
                                            "outcome": outcome,
                                        }
            if entry is None or entry.get("status") != "final" or reason is not None:
                entry = {
                    "run_id": plan["run_ids"][arm][str(task)],
                    "status": "skipped",
                    "binary_sha256": binary_sha,
                    "input_sha256": plan["input_sha256"],
                    "reason": reason or "incomplete",
                }
            checkpoint["arms"][arm][str(task)] = entry
            persist()

    persist()
    complete = all(
        checkpoint["arms"][arm].get(str(task), {}).get("status") == "final"
        for arm in plan["binaries"]
        for task in plan["tasks"]
    )
    return {
        "suite": plan["suite"],
        "plan_sha256": plan_sha,
        "ledger_sha256": _sha256((supervisor / "ledger.jsonl").read_bytes()),
        "complete": complete,
        "checkpoint": checkpoint,
    }


# --------------------------------------------------------------------- grading


def _validate_grading(grading) -> tuple[str, dict]:
    if not isinstance(grading, Mapping):
        raise FlightError("grading identity must be an object")
    ident = grading.get("id")
    if not _is_text(ident) or _GRADING_ID.fullmatch(ident) is None:
        raise FlightError("grading id must be a safe nonempty identifier")
    return ident, dict(grading)


def _expected_bindings(plan, checkpoint, conditions):
    bindings = {}
    for arm in plan["binaries"]:
        for task in plan["tasks"]:
            entry = checkpoint["arms"][arm].get(str(task))
            if entry is not None and entry.get("status") == "final":
                report_sha = entry["report_sha256"]
            else:
                report_sha = _sha256(f"skipped:{arm}:{task}".encode("utf-8"))
            bindings[(arm, task)] = {
                "run_id": plan["run_ids"][arm][str(task)],
                "binary_sha256": plan["binaries"][arm]["sha256"],
                "input_sha256": plan["input_sha256"],
                "conditions": conditions,
                "report_sha256": report_sha,
            }
    return bindings


def _clean_score_rows(suite, result, plan, checkpoint, expected, judge_settings):
    """Validate judge rows and strip unknown fields while keeping bindings."""
    if not isinstance(result, Mapping):
        raise FlightError("judge result must be an object")
    rows_by_arm = {}
    if suite == "drb1":
        for metric in ("race", "fact"):
            mapping = result.get(metric)
            if not isinstance(mapping, Mapping):
                raise FlightError(f"judge result is missing {metric} rows")
            extra = sorted(set(mapping) - set(plan["binaries"]))
            if extra:
                raise FlightError("judge returned rows for an unknown arm")
            for arm in plan["binaries"]:
                rows = mapping.get(arm)
                if not isinstance(rows, list):
                    raise FlightError(f"judge result is missing {metric} rows for {arm}")
                clean = []
                seen = set()
                for row in rows:
                    if not isinstance(row, Mapping):
                        raise FlightError("score row must be an object")
                    task = row.get("id")
                    if not _is_int(task) or task not in plan["tasks"]:
                        raise FlightError("score row has an unpinned task id")
                    if task in seen:
                        raise FlightError(f"score row duplicate task id {task}")
                    seen.add(task)
                    if row.get("arm") != arm:
                        raise FlightError(f"{metric} task {task} arm does not match the expected arm")
                    binding = expected.get((arm, task))
                    if binding is None:
                        raise FlightError(f"{metric} task {task} has no frozen binding")
                    if row.get("run_id") != binding["run_id"]:
                        raise FlightError(
                            f"{metric} task {task} run_id does not match the frozen binding"
                        )
                    if row.get("report_sha256") != binding["report_sha256"]:
                        raise FlightError(
                            f"{metric} task {task} report_sha256 does not match the frozen binding"
                        )
                    if "judge" in row and _canonical(row["judge"]) != _canonical(judge_settings):
                        raise FlightError("score row judge does not match the grading identity")
                    base = {
                        "id": task,
                        "arm": arm,
                        "run_id": row["run_id"],
                        "report_sha256": row["report_sha256"],
                    }
                    if metric == "race":
                        base["overall_score"] = row.get("overall_score")
                    else:
                        counts = row.get("counts")
                        if isinstance(counts, Mapping):
                            base["counts"] = {
                                key: counts.get(key, 0)
                                for key in ("supported", "unsupported", "unknown", "decline", "errors")
                                if key in counts
                            }
                        else:
                            base["counts"] = counts
                    clean.append(base)
                missing = [task for task in plan["tasks"] if task not in seen]
                if missing:
                    raise FlightError(f"{metric} rows missing pinned ids: {missing}")
                rows_by_arm.setdefault(metric, {})[arm] = clean
        return rows_by_arm
    mapping = result.get("scores")
    if not isinstance(mapping, Mapping):
        raise FlightError("judge result is missing scores rows")
    extra = sorted(set(mapping) - set(plan["binaries"]))
    if extra:
        raise FlightError("judge returned rows for an unknown arm")
    for arm in plan["binaries"]:
        rows = mapping.get(arm)
        if not isinstance(rows, list):
            raise FlightError(f"judge result is missing scores rows for {arm}")
        clean = []
        seen = set()
        for row in rows:
            if not isinstance(row, Mapping):
                raise FlightError("score row must be an object")
            task = row.get("id")
            if not _is_int(task) or task not in plan["tasks"]:
                raise FlightError("score row has an unpinned task id")
            if task in seen:
                raise FlightError(f"score row duplicate task id {task}")
            seen.add(task)
            if row.get("arm") != arm:
                raise FlightError(f"scores task {task} arm does not match the expected arm")
            binding = expected.get((arm, task))
            if binding is None:
                raise FlightError(f"scores task {task} has no frozen binding")
            if row.get("run_id") != binding["run_id"]:
                raise FlightError(f"scores task {task} run_id does not match the frozen binding")
            if row.get("report_sha256") != binding["report_sha256"]:
                raise FlightError(
                    f"scores task {task} report_sha256 does not match the frozen binding"
                )
            if "judge" in row and _canonical(row["judge"]) != _canonical(judge_settings):
                raise FlightError("score row judge does not match the grading identity")
            clean.append(
                {
                    "id": task,
                    "arm": arm,
                    "run_id": row["run_id"],
                    "report_sha256": row["report_sha256"],
                    "total_score": row.get("total_score"),
                }
            )
        missing = [task for task in plan["tasks"] if task not in seen]
        if missing:
            raise FlightError(f"scores rows missing pinned ids: {missing}")
        rows_by_arm[arm] = clean
    return rows_by_arm


def _write_score_files(suite, directory: Path, rows_by_arm, plan) -> dict:
    score_files = {}
    if suite == "drb1":
        for metric in ("race", "fact"):
            for arm in plan["binaries"]:
                rows = rows_by_arm[metric][arm]
                try:
                    data = "".join(
                        json.dumps(row, sort_keys=True, ensure_ascii=False, allow_nan=False)
                        + "\n"
                        for row in rows
                    ).encode("utf-8")
                except (TypeError, ValueError):
                    raise FlightError("score row contains a non-finite number")
                name = f"{metric}.{arm}.jsonl"
                path = directory / name
                _atomic_write(path, data, 0o444)
                score_files[name] = {
                    "path": str(path),
                    "sha256": _sha256(data),
                    "bytes": len(data),
                }
    else:
        for arm in plan["binaries"]:
            rows = rows_by_arm[arm]
            try:
                data = "".join(
                    json.dumps(row, sort_keys=True, ensure_ascii=False, allow_nan=False)
                    + "\n"
                    for row in rows
                ).encode("utf-8")
            except (TypeError, ValueError):
                raise FlightError("score row contains a non-finite number")
            name = f"scores.{arm}.jsonl"
            path = directory / name
            _atomic_write(path, data, 0o444)
            score_files[name] = {
                "path": str(path),
                "sha256": _sha256(data),
                "bytes": len(data),
            }
    return score_files


def _instruments_for_scoring(plan, grading_entry):
    suite = plan["suite"]
    instruments = plan["instruments"]
    score_files = grading_entry["score_files"]
    if suite == "drb1":
        result = {
            "query": instruments["query"]["path"],
            "race_scorer": instruments["race_scorer"]["path"],
            "fact_scorer": instruments["fact_scorer"]["path"],
            "bars": instruments["bars"]["path"],
            "digests": {
                name: instruments[name]["sha256"]
                for name in ("query", "race_scorer", "fact_scorer", "bars")
            },
            "race": {
                arm: score_files[f"race.{arm}.jsonl"]["path"]
                for arm in plan["binaries"]
            },
            "fact": {
                arm: score_files[f"fact.{arm}.jsonl"]["path"]
                for arm in plan["binaries"]
            },
        }
        return result
    result = {
        "tasks_and_rubrics": instruments["tasks_and_rubrics"]["path"],
        "scorer": instruments["scorer"]["path"],
        "calibration": grading_entry["calibration"]["path"],
        "digests": {
            "tasks_and_rubrics": instruments["tasks_and_rubrics"]["sha256"],
            "scorer": instruments["scorer"]["sha256"],
            "calibration": grading_entry["calibration"]["sha256"],
        },
        "scores": {
            arm: score_files[f"scores.{arm}.jsonl"]["path"]
            for arm in plan["binaries"]
        },
    }
    if plan.get("perplexity_interval") is not None:
        result["intervals"] = {"perplexity": plan["perplexity_interval"]}
    return result


def _check_report_bindings(report, suite, expected):
    if suite == "drb1":
        for arm in ("candidate", "current"):
            rows = report["arms"][arm]["tasks"]
            for row in rows:
                binding = expected.get((arm, row["id"]))
                if binding is None:
                    raise FlightError("scored row has no frozen binding")
                if (
                    row.get("report_sha256") != binding["report_sha256"]
                    or row.get("run_id") != binding["run_id"]
                    or row.get("arm") != arm
                ):
                    raise FlightError("scored row binding does not match the frozen index")
    else:
        for comparison in report["comparisons"].values():
            for arm, summary in comparison["arms"].items():
                for row in summary["tasks"]:
                    binding = expected.get((arm, row["id"]))
                    if binding is None:
                        raise FlightError("scored row has no frozen binding")
                    if (
                        row.get("report_sha256") != binding["report_sha256"]
                        or row.get("run_id") != binding["run_id"]
                        or row.get("arm") != arm
                    ):
                        raise FlightError("scored row binding does not match the frozen index")


def _sensitivity_drb1(report, tasks):
    candidate = {row["id"]: row for row in report["arms"]["candidate"]["tasks"]}
    current = {row["id"]: row for row in report["arms"]["current"]["tasks"]}
    full = bool(report["comparison"]["qualifies"])
    metrics = report["comparison"]["metrics"]
    tie = any(
        metrics[name]["delta"] == 0
        for name in ("race", "citation_accuracy")
        if metrics[name]["delta"] is not None
    )

    def decision(subset):
        if not subset:
            return False
        race_c = sum(candidate[t]["race_overall"] for t in subset) / len(subset)
        race_u = sum(current[t]["race_overall"] for t in subset) / len(subset)
        sup_c = sum(candidate[t]["supported"] for t in subset)
        uns_c = sum(candidate[t]["unsupported"] for t in subset)
        sup_u = sum(current[t]["supported"] for t in subset)
        uns_u = sum(current[t]["unsupported"] for t in subset)
        cit_c = sup_c / (sup_c + uns_c) if sup_c + uns_c else None
        cit_u = sup_u / (sup_u + uns_u) if sup_u + uns_u else None
        cov_c = sum(1 for t in subset if candidate[t]["outcome"] != "blocked") / len(subset)
        cov_u = sum(1 for t in subset if current[t]["outcome"] != "blocked") / len(subset)
        unk_c_num = sum(candidate[t]["unknown"] for t in subset)
        unk_u_num = sum(current[t]["unknown"] for t in subset)
        den_c = sup_c + uns_c + unk_c_num
        den_u = sup_u + uns_u + unk_u_num
        unk_c = unk_c_num / den_c if den_c else 0.0
        unk_u = unk_u_num / den_u if den_u else 0.0
        if cit_c is None or cit_u is None:
            return False
        return (
            race_c >= race_u
            and cit_c >= cit_u
            and cov_c >= cov_u
            and unk_c <= unk_u
        )

    flips = []
    for task in tasks:
        subset = [item for item in tasks if item != task]
        if len(subset) == len(tasks):
            continue
        if decision(subset) != full:
            flips.append(task)
    return {
        "method": "omit one matched pair and recompute the four DRB-I metrics",
        "tie": tie,
        "flips": flips,
        "close": tie or bool(flips),
        "full_qualifies": full,
    }


def _sensitivity_drb2(report, tasks):
    comparison = report["comparisons"]["current"]
    rows = {row["id"]: row for row in comparison["tasks"]}
    full = bool(comparison["qualifies"])
    tie = report["comparison"]["metrics"]["total_score"]["delta"] == 0

    def decision(subset):
        if not subset:
            return False
        cand_mean = sum(rows[t]["candidate"] for t in subset) / len(subset)
        opp_mean = sum(rows[t]["opponent"] for t in subset) / len(subset)
        cand_blocked = sum(
            1 for t in subset if rows[t]["candidate_outcome"] == "blocked"
        ) / len(subset)
        opp_blocked = sum(
            1 for t in subset if rows[t]["opponent_outcome"] == "blocked"
        ) / len(subset)
        return cand_mean >= opp_mean and cand_blocked <= opp_blocked

    flips = []
    for task in tasks:
        subset = [item for item in tasks if item != task]
        if len(subset) == len(tasks):
            continue
        if decision(subset) != full:
            flips.append(task)
    return {
        "method": "omit one matched draw and recompute TotalScore and blocked rate",
        "tie": tie,
        "flips": flips,
        "close": tie or bool(flips),
        "full_qualifies": full,
    }


def _verify_grading_entry(root: Path, plan, plan_sha, checkpoint, grading_id, entry):
    if not isinstance(entry, Mapping):
        raise FlightError("grading index entry must be an object")
    if entry.get("grading_id") != grading_id:
        raise FlightError("grading index identity mismatch")
    judge = entry.get("judge")
    if not _is_judge(judge):
        raise FlightError("grading index judge is invalid")
    conditions = entry.get("conditions")
    if not isinstance(conditions, Mapping):
        raise FlightError("grading index conditions are invalid")
    expected = _expected_bindings(plan, checkpoint, conditions)
    if entry.get("report_digests") != {
        f"{arm}:{task}": expected[(arm, task)]["report_sha256"]
        for arm in plan["binaries"]
        for task in plan["tasks"]
        if checkpoint["arms"][arm].get(str(task), {}).get("status") == "final"
    }:
        raise FlightError("grading report digests do not match the admitted reports")
    score_files = entry.get("score_files")
    if not isinstance(score_files, Mapping) or not score_files:
        raise FlightError("grading index is missing score files")
    for name, spec in score_files.items():
        if not isinstance(spec, Mapping):
            raise FlightError("grading score file entry is invalid")
        path = Path(spec.get("path", ""))
        if not path.is_file():
            raise FlightError(f"missing grading score file: {name}")
        try:
            data = path.read_bytes()
        except OSError:
            raise FlightError(f"missing grading score file: {name}")
        if _sha256(data) != spec.get("sha256"):
            raise FlightError(f"grading score file digest changed: {name}")
    if plan["suite"] == "drb2":
        calibration = entry.get("calibration")
        if not isinstance(calibration, Mapping):
            raise FlightError("grading index is missing calibration")
        path = Path(calibration.get("path", ""))
        if not path.is_file():
            raise FlightError("missing calibration instrument")
        try:
            data = path.read_bytes()
        except OSError:
            raise FlightError("missing calibration instrument")
        if _sha256(data) != calibration.get("sha256"):
            raise FlightError("calibration sha256 mismatch")
        _parse_calibration("calibration", data, judge)
    ledger_snapshot = entry.get("ledger_snapshot")
    if not isinstance(ledger_snapshot, Mapping):
        raise FlightError("grading index is missing the ledger snapshot")
    snapshot_path = Path(ledger_snapshot.get("path", ""))
    if not snapshot_path.is_file():
        raise FlightError("missing grading ledger snapshot")
    try:
        snapshot_bytes = snapshot_path.read_bytes()
    except OSError:
        raise FlightError("missing grading ledger snapshot")
    if _sha256(snapshot_bytes) != ledger_snapshot.get("sha256"):
        raise FlightError("grading ledger snapshot changed")
    result_path = root / "supervisor" / "gradings" / grading_id / "result.json"
    if not result_path.is_file():
        raise FlightError("missing grading result")
    try:
        result_bytes = result_path.read_bytes()
    except OSError:
        raise FlightError("missing grading result")
    if _sha256(result_bytes) != entry.get("result_sha256"):
        raise FlightError("grading result digest changed")
    try:
        stored = json.loads(
            result_bytes.decode("utf-8"),
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise FlightError("grading result is not valid JSON")
    except FlightError as error:
        raise FlightError(f"grading result {error}")
    pairing, partial, message = _safe_pair(
        plan["suite"], snapshot_path, plan["manifest"], expected
    )
    if message is not None:
        raise FlightError(message)
    instruments = _instruments_for_scoring(plan, entry)
    scored, message = _safe_score(
        plan["suite"], snapshot_path, instruments, plan["manifest"]
    )
    if message is not None:
        raise FlightError(message)
    if scored["pairing"] != pairing:
        raise FlightError("scored pairing does not match the frozen pairing")
    _check_report_bindings(scored, plan["suite"], expected)
    if plan["suite"] == "drb2" and scored["provenance"]["rubrics_sha256"] != plan["input_sha256"]:
        raise FlightError("scored rubrics provenance does not match the input digest")
    if stored.get("grading_id") != grading_id:
        raise FlightError("grading result identity mismatch")
    if _canonical(stored.get("grading", {}).get("judge")) != _canonical(judge):
        raise FlightError("grading result judge mismatch")
    if stored.get("report", {}).get("comparison") != scored.get("comparison"):
        raise FlightError("stored comparison does not match rescored comparison")
    if stored.get("report", {}).get("pairing") != scored.get("pairing"):
        raise FlightError("stored pairing does not match rescored pairing")
    if stored.get("qualifies") != (
        scored["comparison"]["qualifies"] if plan["suite"] == "drb1" else scored["qualifies"]
    ):
        raise FlightError("stored verdict does not match rescored verdict")
    if stored.get("ledger_sha256") != ledger_snapshot["sha256"]:
        raise FlightError("grading result ledger digest mismatch")
    return stored


def _load_gradings(root: Path):
    path = root / "supervisor" / "gradings.json"
    if not path.exists():
        return {"active": None, "gradings": {}}
    value = _read_json(path, "grading index")
    if (
        not isinstance(value, dict)
        or not isinstance(value.get("gradings"), dict)
        or value.get("active") is not None and not isinstance(value.get("active"), str)
    ):
        raise FlightError("grading index is malformed")
    return value


def _save_gradings(root: Path, index: Mapping) -> None:
    _write_json(root / "supervisor" / "gradings.json", index)


def grade_flight(
    work_root,
    *,
    grading,
    judge,
    grant=None,
    calibration=None,
    judge_settings=None,
) -> dict:
    """Grade or regrade admitted reports under one grading identity."""
    if not callable(judge):
        raise FlightError("judge must be callable")
    root, plan, plan_sha = _load_plan(work_root)
    checkpoint = _verify_generation(root, plan, plan_sha)
    grading_id, grading_map = _validate_grading(grading)
    index = _load_gradings(root)
    supervisor = root / "supervisor"

    existing = index["gradings"].get(grading_id)
    if existing is not None:
        if judge_settings is not None:
            requested = judge_settings
        elif "judge" in grading_map:
            requested = grading_map["judge"]
        else:
            requested = existing.get("judge")
        if not _is_judge(requested):
            raise FlightError("judge settings must be a nonempty string or object")
        _check_finite(requested, "judge settings")
        if _canonical(requested) != _canonical(existing.get("judge")):
            raise FlightError("grading identity judge changed")
        if calibration is not None:
            resolved = _resolve_instrument("calibration", calibration, None)
            if plan["suite"] != "drb2":
                raise FlightError("unexpected calibration instrument")
            if _sha256(resolved["bytes"]) != existing["calibration"]["sha256"]:
                raise FlightError("grading identity calibration changed")
        result = _verify_grading_entry(
            root, plan, plan_sha, checkpoint, grading_id, existing
        )
        active_result = root / "supervisor" / "result.json"
        if index.get("active") == grading_id and active_result.is_file():
            try:
                active_bytes = active_result.read_bytes()
            except OSError:
                raise FlightError("missing active result")
            if _sha256(active_bytes) != existing.get("result_sha256"):
                raise FlightError("active result digest changed")
        else:
            index["active"] = grading_id
            _save_gradings(root, index)
            _atomic_write(active_result, _json_file_bytes(result))
        return result

    prior = bool(index["gradings"])
    regrade_grant = None
    if prior:
        if grant is None:
            raise FlightError("regrading requires an authorized grant")
        regrade_grant = _load_grant(
            grant, plan["suite"], plan["tasks"], root
        )
        if not regrade_grant["regrade"]:
            raise FlightError("regrading requires a grant with regrade enabled")
    # A rehearsal regrade grant (the Qwen4 judge path) keeps its grading a
    # rehearsal even on an authorized flight (runners.md B1).
    rehearsal = plan["rehearsal"] or (
        regrade_grant is not None and regrade_grant["kind"] != "authorized"
    )
    if judge_settings is not None:
        requested_judge = judge_settings
    elif "judge" in grading_map:
        requested_judge = grading_map["judge"]
    else:
        requested_judge = plan["judge_settings"]
    if not _is_judge(requested_judge):
        raise FlightError("judge settings must be a nonempty string or object")
    _check_finite(requested_judge, "judge settings")
    requested_judge = json.loads(_canonical(requested_judge))
    if not prior and _canonical(requested_judge) != _canonical(plan["judge_settings"]):
        raise FlightError("initial grading judge does not match frozen judge settings")

    if plan["suite"] == "drb2":
        if calibration is not None:
            resolved = _resolve_instrument("calibration", calibration, None)
            calibration_path = resolved["path"]
            calibration_sha = resolved["sha256"]
            calibration_object = _parse_calibration(
                "calibration", resolved["bytes"], requested_judge
            )
            if not prior and (
                calibration_path != plan["instruments"]["calibration"]["path"]
                or calibration_sha != plan["instruments"]["calibration"]["sha256"]
            ):
                raise FlightError("initial grading calibration changed")
        else:
            if prior and _canonical(requested_judge) != _canonical(plan["judge_settings"]):
                raise FlightError("new judge requires a calibration instrument")
            calibration_path = plan["instruments"]["calibration"]["path"]
            calibration_sha = plan["instruments"]["calibration"]["sha256"]
            calibration_object = plan["calibration"]
            if calibration_object is None:
                raise FlightError("missing calibration instrument")
        calibration_entry = {"path": calibration_path, "sha256": calibration_sha}
        ledger_calibration = calibration_object
    else:
        if calibration is not None:
            raise FlightError("unexpected calibration instrument")
        calibration_entry = None
        ledger_calibration = None

    conditions = {
        "budgets": plan["budgets"],
        "judge": requested_judge,
        "settings": plan["model_settings"],
    }
    grading_dir = supervisor / "gradings" / grading_id
    grading_dir.mkdir(parents=True, exist_ok=True)
    expected = _expected_bindings(plan, checkpoint, conditions)
    if prior or _canonical(requested_judge) != _canonical(plan["judge_settings"]) or plan["suite"] == "drb2":
        ledger_snapshot_path = grading_dir / "ledger.jsonl"
        _, snapshot_sha = _write_ledgers(
            root,
            plan,
            checkpoint,
            conditions=conditions,
            calibration=ledger_calibration,
            snapshot_path=ledger_snapshot_path,
            separate_dir=grading_dir / "ledgers",
        )
    else:
        ledger_snapshot_path = supervisor / "ledger.jsonl"
        snapshot_sha = _sha256(ledger_snapshot_path.read_bytes())

    pairing, partial, message = _safe_pair(
        plan["suite"], ledger_snapshot_path, plan["manifest"], expected
    )
    if message is not None:
        result = {
            "suite": plan["suite"],
            "complete": False,
            "pinned_ids": plan["tasks"],
            "plan_sha256": plan_sha,
            "grading_id": grading_id,
            "pairing": partial,
            "reason": message,
            "rehearsal": rehearsal,
            "certifiable": False,
        }
        _atomic_write(supervisor / "result.json", _json_file_bytes(result))
        return result
    if _sha256(ledger_snapshot_path.read_bytes()) != snapshot_sha:
        raise FlightError("ledger snapshot changed during pairing")

    reports = []
    report_digests = {}
    for arm in plan["binaries"]:
        for task in plan["tasks"]:
            entry = checkpoint["arms"][arm].get(str(task))
            if entry is None or entry.get("status") != "final":
                continue
            binding = expected[(arm, task)]
            path = supervisor / "reports" / arm / f"{task}.md"
            try:
                report_bytes = path.read_bytes()
            except OSError:
                raise FlightError("missing admitted report")
            if _sha256(report_bytes) != binding["report_sha256"]:
                raise FlightError("report bytes do not match the frozen digest")
            report_digests[f"{arm}:{task}"] = binding["report_sha256"]
            reports.append(
                {
                    "suite": plan["suite"],
                    "task": task,
                    "arm": arm,
                    "run_id": binding["run_id"],
                    "report_sha256": binding["report_sha256"],
                    "bytes": report_bytes,
                }
            )
    message = None
    judged = None
    try:
        judged = judge(plan["suite"], reports)
    except Exception as error:
        message = str(error)
    if message is not None:
        raise FlightError(f"judge failed: {message}")
    rows = _clean_score_rows(
        plan["suite"], judged, plan, checkpoint, expected, requested_judge
    )
    score_files = _write_score_files(plan["suite"], grading_dir, rows, plan)
    grading_entry = {
        "grading_id": grading_id,
        "suite": plan["suite"],
        "judge": requested_judge,
        "conditions": conditions,
        "calibration": calibration_entry,
        "score_files": score_files,
        "report_digests": report_digests,
        "ledger_snapshot": {
            "path": str(ledger_snapshot_path),
            "sha256": snapshot_sha,
        },
        "rehearsal": rehearsal,
    }
    instruments = _instruments_for_scoring(plan, grading_entry)
    scored, message = _safe_score(
        plan["suite"], ledger_snapshot_path, instruments, plan["manifest"]
    )
    if message is not None:
        raise FlightError(message)
    if _sha256(ledger_snapshot_path.read_bytes()) != snapshot_sha:
        raise FlightError("ledger snapshot changed during scoring")
    if scored["pairing"] != pairing:
        raise FlightError("scored pairing does not match the frozen pairing")
    _check_report_bindings(scored, plan["suite"], expected)
    if plan["suite"] == "drb2" and scored["provenance"]["rubrics_sha256"] != plan["input_sha256"]:
        raise FlightError("scored rubrics provenance does not match the input digest")
    if plan["suite"] == "drb1":
        qualifies = bool(scored["comparison"]["qualifies"])
        verdict = "met" if qualifies else "failed"
        sensitivity = _sensitivity_drb1(scored, plan["tasks"])
    else:
        qualifies = bool(scored["qualifies"])
        verdict = scored["verdict"]
        sensitivity = _sensitivity_drb2(scored, plan["tasks"])
    result = {
        "suite": plan["suite"],
        "complete": True,
        "pinned_ids": plan["tasks"],
        "plan_sha256": plan_sha,
        "ledger_sha256": snapshot_sha,
        "grading_id": grading_id,
        "grading": grading_entry,
        "pairing": pairing,
        "report": scored,
        "qualifies": qualifies,
        "verdict": verdict,
        "tie": bool(scored["tie"] if plan["suite"] == "drb2" else scored["comparison"]["tie"]),
        "sensitivity": sensitivity,
        "close": bool(sensitivity["close"]),
        "rehearsal": rehearsal,
        "certifiable": not rehearsal,
    }
    result_bytes = _json_file_bytes(result)
    result_sha = _sha256(result_bytes)
    grading_entry["result_sha256"] = result_sha
    index["gradings"][grading_id] = grading_entry
    index["active"] = grading_id
    _atomic_write(grading_dir / "result.json", result_bytes)
    _atomic_write(supervisor / "result.json", result_bytes)
    _save_gradings(root, index)
    return result


def regrade_flight(work_root, *, grading, judge, grant, calibration=None, judge_settings=None) -> dict:
    """Score unchanged audited reports under a new authorized grading identity."""
    return grade_flight(
        work_root,
        grading=grading,
        judge=judge,
        grant=grant,
        calibration=calibration,
        judge_settings=judge_settings,
    )


# ---------------------------------------------------------------- verification


def verify_flight(work_root, *, sentinels=()) -> dict:
    """Recheck artifacts, reports, ledgers, gradings and score files."""
    sentinels = _validate_sentinels(sentinels)
    root, plan, plan_sha = _load_plan(work_root)
    checkpoint = _verify_generation(root, plan, plan_sha)
    index = _load_gradings(root)
    active = index.get("active")
    if active is None or active not in index["gradings"]:
        raise FlightError("flight has no graded result")
    for grading_id, entry in index["gradings"].items():
        _verify_grading_entry(root, plan, plan_sha, checkpoint, grading_id, entry)
    result_path = root / "supervisor" / "result.json"
    if not result_path.is_file():
        raise FlightError("missing active result")
    result_bytes = result_path.read_bytes()
    active_entry = index["gradings"][active]
    if _sha256(result_bytes) != active_entry.get("result_sha256"):
        raise FlightError("active result digest changed")
    try:
        result = json.loads(
            result_bytes.decode("utf-8"),
            parse_constant=_reject_constant,
            object_pairs_hook=_unique_object,
        )
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise FlightError("active result is not valid JSON")
    except FlightError as error:
        raise FlightError(f"active result {error}")
    if result.get("grading_id") != active:
        raise FlightError("active result grading identity mismatch")
    if sentinels and _scan_tree(root, sentinels):
        raise FlightError("sentinel leak in flight artifacts")
    return result


def certify_flight(work_root, *, sentinels=()) -> dict:
    """Return a verified result only when it is complete and not a rehearsal."""
    result = verify_flight(work_root, sentinels=sentinels)
    if result.get("rehearsal") or not result.get("certifiable"):
        raise FlightError("rehearsal result cannot be certified")
    if not result.get("complete"):
        raise FlightError("incomplete flight cannot be certified")
    # prepare_flight accepts any manifest so synthetic flights can rehearse;
    # only the registered pin can be certified (runners.md B2).
    _root, plan, _sha = _load_plan(work_root)
    tasks, query = _pinned(_load_manifest(ACCEPTANCE), plan["suite"])
    if plan["tasks"] != tasks or (plan["suite"] == "drb1" and plan["input_sha256"] != query):
        raise FlightError("flight does not use the registered acceptance pin")
    return result


def run_flight(
    work_root,
    suite: str,
    *,
    input_path,
    input_sha256: str,
    binaries,
    instruments,
    snapshot,
    model_settings,
    judge_settings,
    budgets,
    grant,
    sentinels=(),
    holdout_paths=(),
    manifest=ACCEPTANCE,
    probe=None,
    grading=None,
    judge=None,
) -> dict:
    """Prepare, generate and optionally grade one matched flight."""
    prepare_flight(
        work_root,
        suite,
        input_path=input_path,
        input_sha256=input_sha256,
        binaries=binaries,
        instruments=instruments,
        snapshot=snapshot,
        model_settings=model_settings,
        judge_settings=judge_settings,
        budgets=budgets,
        grant=grant,
        sentinels=sentinels,
        holdout_paths=holdout_paths,
        manifest=manifest,
        probe=probe,
    )
    generated = generate_flight(work_root, sentinels=sentinels)
    if judge is None:
        return generated
    if grading is None:
        grading = {"id": "grading-1"}
    return grade_flight(work_root, grading=grading, judge=judge)
