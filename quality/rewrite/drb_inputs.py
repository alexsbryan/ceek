"""Load frozen DRB prompts without exposing grading material.

The module is the single boundary between benchmark input files and the
product.  ``load_tasks(suite, path, manifest)`` returns an ordered list of
``(integer_id, prompt)`` pairs and nothing else.  ``load_frozen_tasks(suite,
path, manifest, *, input_sha256)`` is the strict entry point: it hashes the
exact bytes it parses against the caller's predeclared ``input_sha256`` for
both suites and also enforces the registered DRB-I ``query_sha256`` pin.

Manifest
    ``manifest`` is either a mapping parsed from ``acceptance.toml`` or a path
    to that TOML file.  The pin lives at ``manifest["case"][suite]``.

DRB-I (``suite == "drb1"``)
    The pin supplies ``tasks`` (the frozen ordered IDs) and ``query_sha256``.
    ``path`` must be the pinned JSONL bytes: its SHA-256 must equal
    ``query_sha256`` before parsing.  Every row must contain exactly ``id``,
    ``topic``, ``language`` and ``prompt``, with an integer ``id`` and
    nonempty strings for the other fields.  All pinned IDs must occur once and
    no unpinned ID may occur.  Only IDs and prompts are returned, in pinned
    order.

DRB-II (``suite == "drb2"``)
    The pin supplies ``tasks`` in draw order.  ``path`` is an explicit
    ``tasks_and_rubrics.jsonl``.  Each record must be an object with an
    integer ``idx``; duplicate ``idx`` values are refused.  Unselected records
    are allowed and ignored.  Each selected record must have an object
    ``content`` with a nonempty string ``content.task``.  Other fields,
    including rubric, reference, judge and competitor text, are never read
    into the result.  The result follows pinned draw order.  The strict entry
    point binds the file bytes to its separately supplied ``input_sha256``.

Parsing
    Both entry points decode strict UTF-8, split JSONL on LF with at most one
    trailing CR, and refuse duplicate object keys at any nesting level.  Raw
    U+2028, U+2029 and U+0085 inside JSON strings are ordinary characters, not
    line separators.

Errors name only line numbers, field names, IDs and digests, never input
values, so a diagnostic cannot carry grading text.  Refusals are raised
outside any active exception and keep no raw input in frame locals, so the
exception object retains no grading material in its context or traceback.
Missing files raise ``OSError``; invalid pins, digests and inputs raise
``ValueError``.

CLI
    ``python3 quality/rewrite/drb_inputs.py <drb1|drb2> <input-file>`` reads
    ``quality/rewrite/acceptance.toml`` as its only production pin and writes
    one JSON object ``{"id": <int>, "prompt": <str>}`` per line to stdout.
    Validation failures write a short message to stderr and exit nonzero.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import tomllib
from collections.abc import Mapping
from pathlib import Path

ACCEPTANCE = Path(__file__).resolve().with_name("acceptance.toml")
SUITES = ("drb1", "drb2")
_DRB1_FIELDS = frozenset(("id", "topic", "language", "prompt"))
_SHA256 = re.compile(r"[0-9a-f]{64}")


class _DuplicateKey(Exception):
    pass


def _reject_duplicates(pairs):
    obj = {}
    for key, value in pairs:
        if key in obj:
            raise _DuplicateKey()
        obj[key] = value
    return obj


def _pin(suite: str, manifest) -> Mapping:
    if suite not in SUITES:
        raise ValueError(f"unknown suite {suite!r}")
    if isinstance(manifest, (str, os.PathLike)):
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
    if any(type(task) is not int for task in tasks):
        raise ValueError(f"{suite} pin tasks must contain only integers")
    if len(set(tasks)) != len(tasks):
        raise ValueError(f"{suite} pin tasks must not contain duplicates")
    return tasks


def _digest(suite: str, pin: Mapping) -> str:
    digest = pin.get("query_sha256")
    if not isinstance(digest, str) or not _SHA256.fullmatch(digest):
        raise ValueError(
            f"{suite} pin query_sha256 must be 64 lowercase hexadecimal digits"
        )
    return digest


def _decode_lines(data: bytes, suite: str):
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return None, f"{suite} input is not valid UTF-8"
    lines = text.split("\n")
    if lines and lines[-1] == "":
        lines.pop()
    parsed = []
    for number, line in enumerate(lines, 1):
        if line.endswith("\r"):
            line = line[:-1]
        if not line.strip():
            return None, f"{suite} line {number} is empty"
        parsed.append((number, line))
    return parsed, None


def _parse_json(line: str, suite: str, number: int):
    try:
        return json.loads(line, object_pairs_hook=_reject_duplicates), None
    except _DuplicateKey:
        return None, f"{suite} line {number} contains a duplicate key"
    except (json.JSONDecodeError, RecursionError):
        return None, f"{suite} line {number} is not valid JSON"


def _parse_drb1(tasks: list[int], data: bytes):
    lines, error = _decode_lines(data, "drb1")
    if error is not None:
        return None, error
    expected = set(tasks)
    prompts: dict[int, str] = {}
    seen: set[int] = set()
    for number, line in lines:
        record, error = _parse_json(line, "drb1", number)
        if error is not None:
            return None, error
        if not isinstance(record, dict):
            return None, f"drb1 line {number} must be an object"
        if set(record) != _DRB1_FIELDS:
            return None, (
                f"drb1 line {number} must contain exactly id, topic, language and prompt"
            )
        task_id = record["id"]
        if type(task_id) is not int:
            return None, f"drb1 line {number} id must be an integer"
        for field in ("topic", "language", "prompt"):
            value = record[field]
            if type(value) is not str or not value.strip():
                return None, f"drb1 line {number} {field} must be a nonempty string"
        if task_id in seen:
            return None, f"drb1 duplicate id {task_id}"
        if task_id not in expected:
            return None, f"drb1 unpinned id {task_id}"
        seen.add(task_id)
        prompts[task_id] = record["prompt"]

    missing = [task_id for task_id in tasks if task_id not in prompts]
    if missing:
        return None, f"drb1 missing pinned ids: {missing}"
    return [(task_id, prompts[task_id]) for task_id in tasks], None


def _parse_drb2(tasks: list[int], data: bytes):
    selected = set(tasks)
    prompts: dict[int, str] = {}
    seen: set[int] = set()
    lines, error = _decode_lines(data, "drb2")
    if error is not None:
        return None, error
    for number, line in lines:
        record, error = _parse_json(line, "drb2", number)
        if error is not None:
            return None, error
        if not isinstance(record, dict):
            return None, f"drb2 line {number} must be an object"
        idx = record.get("idx")
        if type(idx) is not int:
            return None, f"drb2 line {number} idx must be an integer"
        if idx in seen:
            return None, f"drb2 duplicate idx {idx}"
        seen.add(idx)
        if idx not in selected:
            continue
        content = record.get("content")
        if not isinstance(content, dict):
            return None, f"drb2 selected idx {idx} content must be an object"
        task = content.get("task")
        if type(task) is not str or not task.strip():
            return None, (
                f"drb2 selected idx {idx} content.task must be a nonempty string"
            )
        prompts[idx] = task

    missing = [idx for idx in tasks if idx not in prompts]
    if missing:
        return None, f"drb2 missing pinned ids: {missing}"
    return [(idx, prompts[idx]) for idx in tasks], None


def _read_and_parse(suite: str, path, tasks: list[int], *, input_sha256, query_digest):
    data = Path(path).read_bytes()
    actual = hashlib.sha256(data).hexdigest()
    if input_sha256 is not None and actual != input_sha256:
        return None, f"{suite} input sha256 mismatch: expected {input_sha256}, got {actual}"
    if suite == "drb1" and actual != query_digest:
        if input_sha256 is not None:
            return None, (
                f"drb1 query_sha256 mismatch: expected {query_digest}, got {actual}"
            )
        return None, f"drb1 input sha256 mismatch: expected {query_digest}, got {actual}"
    if suite == "drb1":
        return _parse_drb1(tasks, data)
    return _parse_drb2(tasks, data)


def load_tasks(suite: str, path, manifest) -> list[tuple[int, str]]:
    """Return the pinned ``(id, prompt)`` pairs for ``suite``.

    ``manifest`` is a parsed ``acceptance.toml`` mapping or a path to it.
    Raises ``OSError`` when ``path`` or a manifest path is missing and
    ``ValueError`` for any pin, digest or input validation failure.  No
    grading field is ever included in the result or an error message.
    """
    pin = _pin(suite, manifest)
    tasks = _tasks(suite, pin)
    query_digest = _digest(suite, pin) if suite == "drb1" else None
    result, error = _read_and_parse(
        suite, path, tasks, input_sha256=None, query_digest=query_digest
    )
    if error is not None:
        raise ValueError(error)
    return result


def load_frozen_tasks(
    suite: str, path, manifest, *, input_sha256
) -> list[tuple[int, str]]:
    """Return pinned ``(id, prompt)`` pairs bound to the parsed file bytes.

    ``input_sha256`` is the predeclared 64 lowercase hexadecimal digest of the
    exact input file bytes.  For both suites the bytes read are hashed and
    compared before those same bytes are parsed; DRB-I additionally enforces
    the registered ``query_sha256`` pin in ``manifest``.  Any missing or
    malformed pin, digest mismatch or invalid input raises ``ValueError`` with
    a message and retained exception state free of raw input contents.
    """
    pin = _pin(suite, manifest)
    tasks = _tasks(suite, pin)
    if not isinstance(input_sha256, str) or not _SHA256.fullmatch(input_sha256):
        raise ValueError(
            f"{suite} input_sha256 must be 64 lowercase hexadecimal digits"
        )
    query_digest = _digest(suite, pin) if suite == "drb1" else None
    result, error = _read_and_parse(
        suite, path, tasks, input_sha256=input_sha256, query_digest=query_digest
    )
    if error is not None:
        raise ValueError(error)
    return result


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Emit frozen DRB task IDs and prompts.")
    parser.add_argument("suite", choices=SUITES)
    parser.add_argument("path", help="explicit benchmark input file")
    args = parser.parse_args(argv)
    try:
        with open(ACCEPTANCE, "rb") as handle:
            manifest = tomllib.load(handle)
        tasks = load_tasks(args.suite, args.path, manifest)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"drb_inputs: {error}", file=sys.stderr)
        return 2
    for task_id, prompt in tasks:
        print(json.dumps({"id": task_id, "prompt": prompt}, ensure_ascii=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
