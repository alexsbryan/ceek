"""Reproducible, private trial runner with a small scenario interface.

A trial is described by four explicit files: a candidate, a case, an asset
manifest and a grant.  The runner validates those files, enforces the caller's
resource ceilings, runs a scenario module against a synthetic or checked-in
store, keeps raw output only in a private directory outside Git and writes a
separate redacted summary.  ``preflight`` validates without writing anything,
``run`` creates the private directory and executes the scenario, and
``verify`` rechecks the binding, raw artifact digests, ceilings, privacy and
completion of a saved run.

Standard library only.  See TRIALS.md for the file formats, the scenario
interface and a worked example.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import math
import os
import re
import stat
import subprocess
import sys
import time
import tomllib
from collections.abc import Mapping
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FORMAT = "ceek-trial/1"
ALLOWED_CEILINGS = ("searches", "fetches", "rounds", "tokens", "wall_s", "spend")
COUNT_CEILINGS = ("searches", "fetches", "rounds", "tokens")
SHA256 = re.compile(r"[0-9a-f]{64}")
REVISION = re.compile(r"[0-9a-f]{40}")
SAFE_NAME = re.compile(r"[A-Za-z0-9_.-]+")
SAFE_RAW = re.compile(r"[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*")
SUMMARY_KEYS = frozenset(
    {
        "format",
        "status",
        "case",
        "candidate",
        "grant",
        "scenario",
        "assets",
        "ceilings",
        "usage",
        "commands",
        "raw",
        "results",
    }
)


class TrialError(Exception):
    """Fail-closed trial refusal.  Messages never include raw data or secrets."""


class _DuplicateKey(Exception):
    pass


@dataclass(frozen=True)
class Candidate:
    name: str
    revision: str
    binary: Path
    binary_sha256: str


@dataclass(frozen=True)
class Case:
    name: str
    scope: str
    expected: tuple[str, ...]
    rejected: tuple[str, ...]
    scenario: Path
    scenario_sha256: str
    sha256: str


@dataclass(frozen=True)
class Grant:
    grant: str
    case: str
    revision: str
    binary_sha256: str
    case_sha256: str
    assets_sha256: str
    scenario_sha256: str
    ceilings: Mapping[str, object]
    private_sentinels: tuple[str, ...]


@dataclass(frozen=True)
class _Bundle:
    candidate: Candidate
    case: Case
    assets: Mapping[str, Path]
    asset_records: Mapping[str, Mapping[str, object]]
    grant: Grant
    ceilings: Mapping[str, object]
    assets_sha256: str


@dataclass(frozen=True)
class CommandResult:
    argv: tuple[str, ...]
    returncode: int
    duration_s: float
    stdout: bytes
    stderr: bytes


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    return _sha256_bytes(path.read_bytes())


def _reject_duplicates(pairs):
    value = {}
    for key, item in pairs:
        if key in value:
            raise _DuplicateKey()
        value[key] = item
    return value


def _reject_constant(value):
    raise ValueError(f"non-finite constant {value}")


def _load_file(path, role: str):
    file_path = Path(path)
    if not file_path.is_file():
        raise TrialError(f"missing {role} file")
    try:
        data = file_path.read_bytes()
    except OSError:
        raise TrialError(f"cannot read {role} file") from None
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise TrialError(f"{role} file is not valid UTF-8") from None
    suffix = file_path.suffix.lower()
    if suffix not in (".json", ".toml"):
        raise TrialError(f"{role} file must be .json or .toml")
    try:
        if suffix == ".json":
            value = json.loads(
                text,
                object_pairs_hook=_reject_duplicates,
                parse_constant=_reject_constant,
            )
        else:
            value = tomllib.loads(text)
    except (_DuplicateKey, ValueError, RecursionError, tomllib.TOMLDecodeError):
        raise TrialError(f"{role} file is not valid JSON or TOML") from None
    if not isinstance(value, Mapping):
        raise TrialError(f"{role} file must contain an object")
    return value, data


def _text(value, label: str) -> str:
    if type(value) is not str or not value.strip():
        raise TrialError(f"{label} must be a nonempty string")
    return value


def _digest(value, label: str) -> str:
    if type(value) is not str or not SHA256.fullmatch(value):
        raise TrialError(f"{label} must be 64 lowercase hexadecimal digits")
    return value


def _revision(value, label: str) -> str:
    if type(value) is not str or not REVISION.fullmatch(value):
        raise TrialError(f"{label} must be 40 lowercase hexadecimal digits")
    return value


def _string_list(value, label: str) -> tuple[str, ...]:
    if type(value) is str:
        value = [value]
    if not isinstance(value, (list, tuple)) or not value:
        raise TrialError(f"{label} must be a nonempty string or list of strings")
    return tuple(_text(item, f"{label} item") for item in value)


def _resolve(base: Path, value, label: str) -> Path:
    text = _text(value, label)
    path = Path(text)
    if not path.is_absolute():
        path = base.parent / path
    return path.resolve()


def _validate_ceilings(value, label: str) -> dict[str, object]:
    if not isinstance(value, Mapping) or not value:
        raise TrialError(f"{label} must be a nonempty mapping")
    result: dict[str, object] = {}
    for key, amount in value.items():
        if key not in ALLOWED_CEILINGS:
            raise TrialError(f"{label} has unknown key {key!r}")
        if isinstance(amount, bool) or not isinstance(amount, (int, float)):
            raise TrialError(f"{label}.{key} must be a number")
        if not math.isfinite(amount):
            raise TrialError(f"{label}.{key} must be finite")
        if amount < 0:
            raise TrialError(f"{label}.{key} must not be negative")
        if key in COUNT_CEILINGS and type(amount) is not int:
            raise TrialError(f"{label}.{key} must be an integer")
        if key == "wall_s" and amount <= 0:
            raise TrialError(f"{label}.wall_s must be positive")
        result[key] = amount
    if "wall_s" not in result:
        raise TrialError(f"{label} must include wall_s")
    return result


def _load_candidate(path) -> Candidate:
    value, _ = _load_file(path, "candidate")
    name = _text(value.get("name"), "candidate name")
    revision = _revision(value.get("revision"), "candidate revision")
    binary = _resolve(Path(path), value.get("binary"), "candidate binary")
    binary_sha256 = _digest(value.get("binary_sha256"), "candidate binary_sha256")
    if not binary.is_file():
        raise TrialError("candidate binary is missing")
    if _sha256_file(binary) != binary_sha256:
        raise TrialError("candidate binary digest mismatch")
    if not os.access(binary, os.X_OK):
        raise TrialError("candidate binary is not executable")
    return Candidate(name, revision, binary, binary_sha256)


def _load_case(path) -> Case:
    value, data = _load_file(path, "case")
    name = _text(value.get("case"), "case name")
    scope = _text(value.get("scope"), "case scope")
    expected = _string_list(value.get("expected"), "case expected")
    rejected = _string_list(value.get("rejected"), "case rejected")
    scenario = _resolve(Path(path), value.get("scenario"), "case scenario")
    if not scenario.is_file():
        raise TrialError("case scenario is missing")
    scenario_sha256 = _sha256_file(scenario)
    return Case(
        name=name,
        scope=scope,
        expected=expected,
        rejected=rejected,
        scenario=scenario,
        scenario_sha256=scenario_sha256,
        sha256=_sha256_bytes(data),
    )


def _load_assets(path, case_name: str):
    value, data = _load_file(path, "assets")
    manifest_case = _text(value.get("case"), "assets case")
    if manifest_case != case_name:
        raise TrialError("assets case does not match the case file")
    items = value.get("assets")
    if not isinstance(items, list):
        raise TrialError("assets must be a list")
    assets: dict[str, Path] = {}
    records: dict[str, dict[str, object]] = {}
    for index, item in enumerate(items):
        if not isinstance(item, Mapping):
            raise TrialError(f"asset {index} must be an object")
        name = _text(item.get("name"), f"asset {index} name")
        if not SAFE_NAME.fullmatch(name) or name in (".", ".."):
            raise TrialError(f"asset {index} name is invalid")
        if name in assets:
            raise TrialError(f"duplicate asset name {name}")
        asset_path = _resolve(Path(path), item.get("path"), f"asset {name} path")
        digest = _digest(item.get("sha256"), f"asset {name} sha256")
        if not asset_path.is_file():
            raise TrialError(f"missing asset: {name}")
        size = asset_path.stat().st_size
        if _sha256_file(asset_path) != digest:
            raise TrialError(f"asset digest mismatch: {name}")
        assets[name] = asset_path
        records[name] = {"sha256": digest, "bytes": size}
    ordered = dict(sorted(assets.items()))
    ordered_records = dict(sorted(records.items()))
    return ordered, ordered_records, data


def _load_grant(path) -> Grant:
    value, _ = _load_file(path, "grant")
    grant_id = _text(value.get("grant"), "grant id")
    case = _text(value.get("case"), "grant case")
    revision = _revision(value.get("revision"), "grant revision")
    binary_sha256 = _digest(value.get("binary_sha256"), "grant binary_sha256")
    case_sha256 = _digest(value.get("case_sha256"), "grant case_sha256")
    assets_sha256 = _digest(value.get("assets_sha256"), "grant assets_sha256")
    scenario_sha256 = _digest(value.get("scenario_sha256"), "grant scenario_sha256")
    ceilings = _validate_ceilings(value.get("ceilings"), "grant ceilings")
    raw_sentinels = value.get("private_sentinels", [])
    if not isinstance(raw_sentinels, list):
        raise TrialError("grant private_sentinels must be a list")
    sentinels: list[str] = []
    for index, item in enumerate(raw_sentinels):
        sentinel = _text(item, f"grant private_sentinels[{index}]")
        if sentinel not in sentinels:
            sentinels.append(sentinel)
    return Grant(
        grant=grant_id,
        case=case,
        revision=revision,
        binary_sha256=binary_sha256,
        case_sha256=case_sha256,
        assets_sha256=assets_sha256,
        scenario_sha256=scenario_sha256,
        ceilings=ceilings,
        private_sentinels=tuple(sentinels),
    )


def _authorize_ceilings(requested, authorized: Mapping[str, object]):
    checked = _validate_ceilings(requested, "ceilings")
    if set(checked) != set(authorized):
        raise TrialError("ceilings must match the grant's authorized keys")
    for key, amount in checked.items():
        if amount > authorized[key]:
            raise TrialError(f"ceiling {key} exceeds the grant ceiling")
    return checked


def _validate(candidate, case, assets, grant, ceilings) -> _Bundle:
    case_obj = _load_case(case)
    candidate_obj = _load_candidate(candidate)
    assets_map, asset_records, assets_data = _load_assets(assets, case_obj.name)
    grant_obj = _load_grant(grant)
    if grant_obj.case != case_obj.name:
        raise TrialError("grant case does not match the case file")
    if grant_obj.revision != candidate_obj.revision:
        raise TrialError("grant revision does not match the candidate revision")
    if grant_obj.binary_sha256 != candidate_obj.binary_sha256:
        raise TrialError("grant binary_sha256 does not match the candidate binary")
    if grant_obj.case_sha256 != case_obj.sha256:
        raise TrialError("grant case_sha256 mismatch")
    # The case file names the scenario only by path, so its bytes are bound
    # separately (runners.md B3).
    if grant_obj.scenario_sha256 != case_obj.scenario_sha256:
        raise TrialError("grant scenario_sha256 mismatch")
    assets_sha256 = _sha256_bytes(assets_data)
    if grant_obj.assets_sha256 != assets_sha256:
        raise TrialError("grant assets_sha256 mismatch")
    checked_ceilings = _authorize_ceilings(ceilings, grant_obj.ceilings)
    return _Bundle(
        candidate=candidate_obj,
        case=case_obj,
        assets=assets_map,
        asset_records=asset_records,
        grant=grant_obj,
        ceilings=checked_ceilings,
        assets_sha256=assets_sha256,
    )


def _load_scenario(case: Case):
    if not case.scenario.is_file():
        raise TrialError("case scenario is missing")
    if _sha256_file(case.scenario) != case.scenario_sha256:
        raise TrialError("case scenario digest mismatch")
    module_name = f"_ceek_trial_scenario_{case.scenario_sha256[:16]}"
    spec = importlib.util.spec_from_file_location(module_name, case.scenario)
    if spec is None or spec.loader is None:
        raise TrialError("case scenario cannot be loaded")
    module = importlib.util.module_from_spec(spec)
    previous = sys.modules.get(module_name)
    sys.modules[module_name] = module
    try:
        spec.loader.exec_module(module)
    except Exception as exc:
        raise TrialError(f"case scenario failed to load: {type(exc).__name__}") from None
    finally:
        if previous is None:
            sys.modules.pop(module_name, None)
        else:
            sys.modules[module_name] = previous
    run_fn = getattr(module, "run", None)
    if not callable(run_fn):
        raise TrialError("case scenario must define a callable run(ctx)")
    return module


def _resolve_output(output_dir) -> Path:
    path = Path(output_dir)
    resolved = path.resolve()
    if resolved == ROOT or ROOT in resolved.parents:
        raise TrialError("output directory must be outside the repository")
    if path.is_symlink():
        raise TrialError("output directory must not be a symlink")
    if path.exists():
        if not path.is_dir():
            raise TrialError("output directory path is not a directory")
        return path
    if not path.parent.is_dir():
        raise TrialError("output directory parent is missing")
    return path


def _safe_raw_name(name) -> str:
    if type(name) is not str or not SAFE_RAW.fullmatch(name):
        raise TrialError("raw artifact name is invalid")
    if any(part in (".", "..") for part in name.split("/")):
        raise TrialError("raw artifact name is invalid")
    return name


def _write_new_file(path: Path, data: bytes, mode: int = 0o600) -> None:
    flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
    try:
        fd = os.open(path, flags, mode)
    except OSError as exc:
        raise TrialError(f"cannot create {path.name}: {type(exc).__name__}") from None
    try:
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
        os.chmod(path, mode)
    except OSError as exc:
        raise TrialError(f"cannot write {path.name}: {type(exc).__name__}") from None


def _validate_json_value(value, label: str) -> None:
    if value is None or type(value) in (bool, int, str):
        return
    if type(value) is float:
        if not math.isfinite(value):
            raise TrialError(f"{label} must contain finite JSON values")
        return
    if isinstance(value, (list, tuple)):
        for item in value:
            _validate_json_value(item, label)
        return
    if isinstance(value, Mapping):
        for key, item in value.items():
            if type(key) is not str:
                raise TrialError(f"{label} keys must be strings")
            _validate_json_value(item, label)
        return
    raise TrialError(f"{label} must be JSON-serializable")


def _scrub(message: str, sentinels) -> str:
    if any(sentinel in message for sentinel in sentinels):
        return "scenario refused with a private value"
    return message


class TrialContext:
    """The only surface a scenario uses.

    ``candidate``, ``case``, ``assets`` (name -> validated path), ``asset_hashes``,
    ``grant``, ``ceilings``, ``output_dir`` and ``raw_dir`` are read-only views.
    ``command`` runs a subprocess without a shell, captures raw stdout/stderr
    privately and records a normalized command in the summary.  ``write_raw``
    stores raw artifacts privately.  ``charge`` debits a resource against the
    explicit ceiling and refuses as soon as the ceiling is exceeded.
    """

    def __init__(self, bundle: _Bundle, output_dir: Path, raw_dir: Path, started: float):
        self.candidate = bundle.candidate
        self.case = bundle.case
        self.assets = dict(bundle.assets)
        self.asset_hashes = {
            name: record["sha256"] for name, record in bundle.asset_records.items()
        }
        self.grant = bundle.grant
        self.ceilings = dict(bundle.ceilings)
        self.output_dir = output_dir
        self.raw_dir = raw_dir
        self._started = started
        self._usage = {key: 0 for key in bundle.ceilings if key != "wall_s"}
        self._commands: list[dict] = []
        self._raw: list[dict] = []
        replacements = [
            (str(self.candidate.binary), "{candidate}"),
            *((str(path), f"{{asset:{name}}}") for name, path in self.assets.items()),
            (str(self.output_dir), "{output}"),
            (str(self.raw_dir), "{raw}"),
        ]
        self._replacements = sorted(replacements, key=lambda pair: len(pair[0]), reverse=True)

    def _normalize(self, argv) -> tuple[str, ...]:
        normalized = []
        for arg in argv:
            text = str(arg)
            for old, new in self._replacements:
                if old:
                    text = text.replace(old, new)
            normalized.append(text)
        return tuple(normalized)

    def charge(self, key: str, amount=1) -> None:
        if key not in ALLOWED_CEILINGS:
            raise TrialError(f"unknown resource key {key!r}")
        if key == "wall_s":
            raise TrialError("wall_s is measured by the runner")
        if isinstance(amount, bool) or not isinstance(amount, (int, float)):
            raise TrialError(f"charge {key} must be a number")
        if not math.isfinite(amount) or amount < 0:
            raise TrialError(f"charge {key} must be finite and nonnegative")
        if key in COUNT_CEILINGS and type(amount) is not int:
            raise TrialError(f"charge {key} must be an integer")
        new_total = self._usage.get(key, 0) + amount
        limit = self.ceilings.get(key)
        if limit is not None and new_total > limit:
            raise TrialError(f"ceiling exceeded for {key}")
        self._usage[key] = new_total

    def _write_raw(self, name: str, payload: bytes) -> dict:
        name = _safe_raw_name(name)
        target = self.raw_dir / name
        parent = target.parent
        try:
            parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            os.chmod(parent, 0o700)
        except OSError as exc:
            raise TrialError(f"cannot create raw directory: {type(exc).__name__}") from None
        _write_new_file(target, payload, 0o600)
        entry = {
            "name": name,
            "sha256": _sha256_bytes(payload),
            "bytes": len(payload),
        }
        self._raw.append(entry)
        return entry

    def write_raw(self, name: str, data) -> dict:
        if type(data) is str:
            payload = data.encode("utf-8")
        elif isinstance(data, (bytes, bytearray)):
            payload = bytes(data)
        else:
            raise TrialError("raw data must be bytes or text")
        return self._write_raw(name, payload)

    def command(
        self,
        argv,
        *,
        cwd=None,
        env=None,
        timeout=None,
        check: bool = True,
    ) -> CommandResult:
        if isinstance(argv, (str, bytes)) or not isinstance(argv, (list, tuple)):
            raise TrialError("command argv must be a nonempty list of strings")
        args = list(argv)
        if not args or any(type(arg) is not str or arg == "" for arg in args):
            raise TrialError("command argv must be a nonempty list of nonempty strings")
        remaining = self.ceilings["wall_s"] - (time.monotonic() - self._started)
        if remaining <= 0:
            raise TrialError("wall ceiling exceeded")
        if timeout is not None:
            if (
                isinstance(timeout, bool)
                or not isinstance(timeout, (int, float))
                or not math.isfinite(timeout)
                or timeout <= 0
            ):
                raise TrialError("command timeout must be a positive finite number")
            limit = min(float(timeout), remaining)
        else:
            limit = remaining
        normalized = self._normalize(args)
        if env is not None and not isinstance(env, Mapping):
            raise TrialError("command env must be a mapping")
        started = time.monotonic()
        try:
            completed = subprocess.run(
                args,
                cwd=None if cwd is None else str(cwd),
                env=None if env is None else {str(k): str(v) for k, v in env.items()},
                capture_output=True,
                timeout=limit,
                check=False,
            )
        except subprocess.TimeoutExpired:
            raise TrialError("command timed out under the wall ceiling") from None
        except OSError as exc:
            raise TrialError(f"command could not start: {type(exc).__name__}") from None
        duration = time.monotonic() - started
        if time.monotonic() - self._started > self.ceilings["wall_s"]:
            raise TrialError("wall ceiling exceeded")
        index = len(self._commands) + 1
        stdout_name = f"commands/{index:03d}.stdout"
        stderr_name = f"commands/{index:03d}.stderr"
        self._write_raw(stdout_name, completed.stdout)
        self._write_raw(stderr_name, completed.stderr)
        self._commands.append(
            {
                "argv": list(normalized),
                "exit_code": completed.returncode,
                "duration_s": round(duration, 6),
                "stdout_raw": stdout_name,
                "stderr_raw": stderr_name,
            }
        )
        if check and completed.returncode != 0:
            raise TrialError(f"command {index} exited with code {completed.returncode}")
        return CommandResult(
            argv=normalized,
            returncode=completed.returncode,
            duration_s=duration,
            stdout=completed.stdout,
            stderr=completed.stderr,
        )


def preflight(candidate, case, assets, grant, *, ceilings, output_dir=None) -> dict:
    """Validate inputs, grant, ceilings, scenario and optional output target."""
    bundle = _validate(candidate, case, assets, grant, ceilings)
    _load_scenario(bundle.case)
    if output_dir is not None:
        target = _resolve_output(output_dir)
        if target.exists():
            raise TrialError("output directory already exists; duplicate launch refused")
    return {
        "ok": True,
        "case": bundle.case.name,
        "scope": bundle.case.scope,
        "revision": bundle.candidate.revision,
        "binary_sha256": bundle.candidate.binary_sha256,
        "grant": bundle.grant.grant,
        "case_sha256": bundle.case.sha256,
        "assets_sha256": bundle.assets_sha256,
        "scenario_sha256": bundle.case.scenario_sha256,
        "ceilings": dict(bundle.ceilings),
        "assets": sorted(bundle.assets),
    }


def run(candidate, case, assets, grant, output_dir, *, ceilings) -> dict:
    """Preflight, launch once into a new private directory, and write the summary."""
    bundle = _validate(candidate, case, assets, grant, ceilings)
    target = _resolve_output(output_dir)
    if target.exists():
        raise TrialError("output directory already exists; duplicate launch refused")
    module = _load_scenario(bundle.case)
    try:
        target.mkdir(mode=0o700)
    except FileExistsError:
        raise TrialError("output directory already exists; duplicate launch refused") from None
    except OSError as exc:
        raise TrialError(f"cannot create output directory: {type(exc).__name__}") from None
    os.chmod(target, 0o700)
    raw_dir = target / "raw"
    try:
        raw_dir.mkdir(mode=0o700)
        os.chmod(raw_dir, 0o700)
    except OSError as exc:
        raise TrialError(f"cannot create raw directory: {type(exc).__name__}") from None
    claim = {
        "format": FORMAT,
        "status": "running",
        "case": bundle.case.name,
        "candidate_revision": bundle.candidate.revision,
        "binary_sha256": bundle.candidate.binary_sha256,
        "grant": bundle.grant.grant,
        "case_sha256": bundle.case.sha256,
        "assets_sha256": bundle.assets_sha256,
        "ceilings": dict(bundle.ceilings),
    }
    _write_new_file(
        target / "claim.json",
        (json.dumps(claim, sort_keys=True, indent=2) + "\n").encode("utf-8"),
    )
    started = time.monotonic()
    context = TrialContext(bundle, target, raw_dir, started)
    try:
        results = module.run(context)
    except TrialError as exc:
        raise TrialError(_scrub(str(exc), bundle.grant.private_sentinels)) from None
    except Exception as exc:
        raise TrialError(f"scenario failed: {type(exc).__name__}") from None
    wall_s = time.monotonic() - started
    if wall_s > bundle.ceilings["wall_s"]:
        raise TrialError("wall ceiling exceeded")
    if not isinstance(results, Mapping):
        raise TrialError("scenario results must be a mapping")
    _validate_json_value(results, "scenario results")
    try:
        normalized_results = json.loads(
            json.dumps(results, allow_nan=False, ensure_ascii=False)
        )
    except (TypeError, ValueError, RecursionError):
        raise TrialError("scenario results must contain finite JSON values") from None
    if not isinstance(normalized_results, Mapping):
        raise TrialError("scenario results must be a mapping")
    usage = dict(context._usage)
    usage["wall_s"] = round(wall_s, 6)
    for key in bundle.ceilings:
        usage.setdefault(key, 0)
    for key, amount in usage.items():
        limit = bundle.ceilings.get(key)
        if limit is not None and amount > limit:
            raise TrialError(f"ceiling exceeded for {key}")
    summary = {
        "format": FORMAT,
        "status": "complete",
        "case": {
            "name": bundle.case.name,
            "scope": bundle.case.scope,
            "expected": list(bundle.case.expected),
            "rejected": list(bundle.case.rejected),
            "sha256": bundle.case.sha256,
        },
        "candidate": {
            "name": bundle.candidate.name,
            "revision": bundle.candidate.revision,
            "binary_sha256": bundle.candidate.binary_sha256,
        },
        "grant": {
            "grant": bundle.grant.grant,
            "case": bundle.grant.case,
            "revision": bundle.grant.revision,
            "binary_sha256": bundle.grant.binary_sha256,
            "case_sha256": bundle.grant.case_sha256,
            "assets_sha256": bundle.grant.assets_sha256,
            "ceilings": dict(bundle.grant.ceilings),
        },
        "scenario": {"sha256": bundle.case.scenario_sha256},
        "assets": {
            "manifest_sha256": bundle.assets_sha256,
            "items": {
                name: {"sha256": record["sha256"], "bytes": record["bytes"]}
                for name, record in bundle.asset_records.items()
            },
        },
        "ceilings": dict(bundle.ceilings),
        "usage": usage,
        "commands": context._commands,
        "raw": context._raw,
        "results": normalized_results,
    }
    text = json.dumps(summary, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    for sentinel in bundle.grant.private_sentinels:
        if sentinel in text:
            raise TrialError("private sentinel would appear in the summary")
    _write_new_file(target / "summary.json", text.encode("utf-8"))
    return summary


def verify(output_dir, candidate, case, assets, grant, *, ceilings) -> dict:
    """Recheck a saved run against the exact inputs and ceilings."""
    bundle = _validate(candidate, case, assets, grant, ceilings)
    target = _resolve_output(output_dir)
    if not target.is_dir():
        raise TrialError("incomplete trial: output directory is missing")
    if stat.S_IMODE(target.stat().st_mode) & 0o077:
        raise TrialError("output directory is not private")
    summary_path = target / "summary.json"
    if not summary_path.is_file():
        raise TrialError("incomplete trial: summary is missing")
    value, raw_summary = _load_file(summary_path, "summary")
    try:
        summary_text = raw_summary.decode("utf-8")
    except UnicodeDecodeError:
        raise TrialError("summary is not valid UTF-8") from None
    for sentinel in bundle.grant.private_sentinels:
        if sentinel in summary_text:
            raise TrialError("private sentinel appears in the summary")
    if value.get("format") != FORMAT:
        raise TrialError("summary format mismatch")
    if value.get("status") != "complete":
        raise TrialError("incomplete trial: status is not complete")
    if set(value) != SUMMARY_KEYS:
        raise TrialError("summary fields do not match the trial format")

    expected_case = {
        "name": bundle.case.name,
        "scope": bundle.case.scope,
        "expected": list(bundle.case.expected),
        "rejected": list(bundle.case.rejected),
        "sha256": bundle.case.sha256,
    }
    if value["case"] != expected_case:
        raise TrialError("summary case does not match the case file")
    expected_candidate = {
        "name": bundle.candidate.name,
        "revision": bundle.candidate.revision,
        "binary_sha256": bundle.candidate.binary_sha256,
    }
    if value["candidate"] != expected_candidate:
        raise TrialError("summary candidate does not match the candidate file")
    expected_grant = {
        "grant": bundle.grant.grant,
        "case": bundle.grant.case,
        "revision": bundle.grant.revision,
        "binary_sha256": bundle.grant.binary_sha256,
        "case_sha256": bundle.grant.case_sha256,
        "assets_sha256": bundle.grant.assets_sha256,
        "ceilings": dict(bundle.grant.ceilings),
    }
    if value["grant"] != expected_grant:
        raise TrialError("summary grant does not match the grant file")
    expected_assets = {
        "manifest_sha256": bundle.assets_sha256,
        "items": {
            name: {"sha256": record["sha256"], "bytes": record["bytes"]}
            for name, record in bundle.asset_records.items()
        },
    }
    if value["assets"] != expected_assets:
        raise TrialError("summary assets do not match the assets file")
    if value["scenario"] != {"sha256": bundle.case.scenario_sha256}:
        raise TrialError("summary scenario does not match the case file")
    if value["ceilings"] != dict(bundle.ceilings):
        raise TrialError("summary ceilings do not match the ceilings")

    expected_claim = {
        "format": FORMAT,
        "status": "running",
        "case": bundle.case.name,
        "candidate_revision": bundle.candidate.revision,
        "binary_sha256": bundle.candidate.binary_sha256,
        "grant": bundle.grant.grant,
        "case_sha256": bundle.case.sha256,
        "assets_sha256": bundle.assets_sha256,
        "ceilings": dict(bundle.ceilings),
    }
    claim_path = target / "claim.json"
    if not claim_path.is_file():
        raise TrialError("incomplete trial: claim is missing")
    claim, _ = _load_file(claim_path, "claim")
    if claim != expected_claim:
        raise TrialError("claim does not match the trial inputs")

    usage = value["usage"]
    if not isinstance(usage, Mapping) or not usage:
        raise TrialError("summary usage must be a mapping")
    for key, amount in usage.items():
        if key not in ALLOWED_CEILINGS:
            raise TrialError(f"summary usage has unknown key {key!r}")
        if (
            isinstance(amount, bool)
            or not isinstance(amount, (int, float))
            or not math.isfinite(amount)
            or amount < 0
        ):
            raise TrialError(f"summary usage.{key} is invalid")
        if key in COUNT_CEILINGS and type(amount) is not int:
            raise TrialError(f"summary usage.{key} must be an integer")
    for key, limit in bundle.ceilings.items():
        if key not in usage:
            raise TrialError(f"summary usage is missing {key}")
        if usage[key] > limit:
            raise TrialError(f"summary usage exceeds the ceiling for {key}")

    raw_list = value["raw"]
    if not isinstance(raw_list, list):
        raise TrialError("summary raw must be a list")
    raw_dir = target / "raw"
    if not raw_dir.is_dir():
        raise TrialError("incomplete trial: raw directory is missing")
    if stat.S_IMODE(raw_dir.stat().st_mode) & 0o077:
        raise TrialError("raw directory is not private")
    raw_by_name: dict[str, dict] = {}
    for entry in raw_list:
        if not isinstance(entry, Mapping) or set(entry) != {"name", "sha256", "bytes"}:
            raise TrialError("summary raw entry has invalid fields")
        name = _safe_raw_name(entry["name"])
        if name in raw_by_name:
            raise TrialError(f"duplicate raw artifact: {name}")
        digest = _digest(entry["sha256"], f"raw {name} sha256")
        size = entry["bytes"]
        if type(size) is not int or size < 0:
            raise TrialError(f"raw {name} bytes is invalid")
        raw_path = raw_dir / name
        if not raw_path.is_file():
            raise TrialError(f"incomplete trial: raw artifact {name} is missing")
        if raw_path.stat().st_size != size or _sha256_file(raw_path) != digest:
            raise TrialError(f"raw artifact digest mismatch: {name}")
        raw_by_name[name] = entry
    actual_raw: set[str] = set()
    for path in raw_dir.rglob("*"):
        if path.is_file():
            actual_raw.add(path.relative_to(raw_dir).as_posix())
        elif not path.is_dir():
            raise TrialError("raw directory contains an unexpected entry")
    if actual_raw != set(raw_by_name):
        raise TrialError("raw artifacts do not match the summary")

    commands = value["commands"]
    if not isinstance(commands, list):
        raise TrialError("summary commands must be a list")
    for index, command in enumerate(commands):
        if not isinstance(command, Mapping) or set(command) != {
            "argv",
            "exit_code",
            "duration_s",
            "stdout_raw",
            "stderr_raw",
        }:
            raise TrialError(f"summary command {index} has invalid fields")
        argv = command["argv"]
        if (
            not isinstance(argv, list)
            or not argv
            or any(type(arg) is not str or not arg for arg in argv)
        ):
            raise TrialError(f"summary command {index} argv is invalid")
        if type(command["exit_code"]) is not int:
            raise TrialError(f"summary command {index} exit_code is invalid")
        duration = command["duration_s"]
        if (
            isinstance(duration, bool)
            or not isinstance(duration, (int, float))
            or not math.isfinite(duration)
            or duration < 0
        ):
            raise TrialError(f"summary command {index} duration_s is invalid")
        for key in ("stdout_raw", "stderr_raw"):
            name = command[key]
            if type(name) is not str or name not in raw_by_name:
                raise TrialError(
                    f"summary command {index} {key} is not a listed raw artifact"
                )

    results = value["results"]
    if not isinstance(results, Mapping):
        raise TrialError("summary results must be a mapping")
    _validate_json_value(results, "summary results")
    return value


def _parse_ceiling(text: str):
    if "=" not in text:
        raise TrialError("ceiling must be KEY=VALUE")
    key, raw = text.split("=", 1)
    if not key or not raw:
        raise TrialError("ceiling must be KEY=VALUE")
    try:
        if re.fullmatch(r"[+-]?[0-9]+", raw):
            return key, int(raw)
        return key, float(raw)
    except ValueError:
        raise TrialError(f"ceiling {key} must be a number") from None


def _parse_ceilings(values) -> dict:
    ceilings: dict[str, object] = {}
    for text in values:
        key, amount = _parse_ceiling(text)
        if key in ceilings:
            raise TrialError(f"duplicate ceiling {key}")
        ceilings[key] = amount
    return ceilings


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    for name in ("preflight", "run", "verify"):
        sub = subparsers.add_parser(name)
        sub.add_argument("--candidate", required=True)
        sub.add_argument("--case", required=True)
        sub.add_argument("--assets", required=True)
        sub.add_argument("--grant", required=True)
        sub.add_argument("--ceiling", action="append", default=[], metavar="KEY=VALUE")
        sub.add_argument("--output", required=(name != "preflight"))
    args = parser.parse_args(argv)
    try:
        ceilings = _parse_ceilings(args.ceiling)
        if args.command == "preflight":
            result = preflight(
                args.candidate,
                args.case,
                args.assets,
                args.grant,
                ceilings=ceilings,
                output_dir=args.output,
            )
        elif args.command == "run":
            result = run(
                args.candidate,
                args.case,
                args.assets,
                args.grant,
                args.output,
                ceilings=ceilings,
            )
        else:
            result = verify(
                args.output,
                args.candidate,
                args.case,
                args.assets,
                args.grant,
                ceilings=ceilings,
            )
    except TrialError as error:
        print(f"trials: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, sort_keys=True, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
