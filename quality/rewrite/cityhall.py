"""Synthetic City Hall nine-feed workflow: refresh twice, preserve source IDs,
trace joined records to their sources, and compare joins with independent
outputs.

This module is a scenario owner for :mod:`trials`.  It accepts explicit paths
to a dated consumer contract, an independent join-results file and a candidate
``ceek`` binary.  The contract names exactly nine feeds, each with its own
recipe and prepared JSONL source, plus the exact joins the consumer expects.
A feed may also name an updated source for a later refresh.

Only public candidate commands are used: ``build --refresh``, ``describe``,
``map``, ``join`` and ``open-document``.  Expected answers are not stored in
this module.  Independent join results are an explicit input: candidate joins
must match them edge for edge, including absent and unmatched counts, or the
scenario refuses with ``independent join mismatch``.

Run from the repository root with explicit paths::

    python3 quality/rewrite/cityhall.py run \\
        --binary rewrite/target/debug/ceek \\
        --contract /tmp/case/contract.json \\
        --independent-joins /tmp/case/independent-joins.json \\
        --work /tmp/case/work

The command prints one detailed JSON observation object to stdout.  When
called as a trial scenario, ``run(ctx)`` writes detailed observations to the
private raw directory and returns only counts, pins, hashes and flags so raw
corpus text and identifiers never enter the redacted summary.
"""

from __future__ import annotations

import argparse
import datetime
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError

FEED_COUNT = 9
JOIN_LIMIT = 1_000_000
DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
NAME_RE = re.compile(r"[A-Za-z0-9_.-]+")
CONTRACT_KEYS = {"consumer", "date", "feeds", "joins", "updated_date"}
FEED_KEYS = {"recipe", "source", "updated_source"}
JOIN_KEYS = {"name", "left", "right", "left_field", "right_field"}
INDEPENDENT_KEYS = {"date", "joins", "updated"}
INDEPENDENT_JOIN_KEYS = {
    "left",
    "right",
    "left_field",
    "right_field",
    "left_missing",
    "right_missing",
    "left_unmatched",
    "right_unmatched",
    "total",
    "edges",
}


class CityhallError(TrialError):
    """A scenario input, candidate command or independent join check failed."""


@dataclass(frozen=True)
class _Result:
    returncode: int
    stdout: bytes
    stderr: bytes


def _clean_env() -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", ""),
        "LC_ALL": "C",
        "LANG": "C",
    }


class _LocalCommand:
    """Subprocess command surface matching the trial context's ``command``."""

    def __init__(self, work: Path):
        self.work = work

    def __call__(
        self,
        argv,
        *,
        cwd=None,
        env=None,
        timeout=None,
        check=True,
    ):
        try:
            completed = subprocess.run(
                [str(arg) for arg in argv],
                cwd=None if cwd is None else str(cwd),
                env=None if env is None else {str(k): str(v) for k, v in env.items()},
                capture_output=True,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired:
            raise CityhallError("candidate command timed out") from None
        except OSError as error:
            raise CityhallError(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise CityhallError(
                f"candidate command exited with code {result.returncode}"
            )
        return result


def _write_json(path: Path, value) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )
    return path


def _reject_duplicates(pairs):
    value = {}
    for key, item in pairs:
        if key in value:
            raise ValueError("duplicate key")
        value[key] = item
    return value


def _reject_constant(value):
    raise ValueError("non-finite constant")


def _load_json(value, label: str):
    path = Path(value)
    if not path.is_file():
        raise CityhallError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise CityhallError(f"cannot read {label} input") from None
    try:
        parsed = json.loads(
            text,
            object_pairs_hook=_reject_duplicates,
            parse_constant=_reject_constant,
        )
    except (ValueError, RecursionError):
        raise CityhallError(f"{label} input is not valid JSON") from None
    if not isinstance(parsed, dict):
        raise CityhallError(f"{label} input must contain an object")
    return parsed, path.resolve()


def _text(value, label: str) -> str:
    if type(value) is not str or not value.strip():
        raise CityhallError(f"{label} must be a nonempty string")
    return value


def _date(value, label: str) -> str:
    text = _text(value, label)
    if not DATE_RE.fullmatch(text):
        raise CityhallError(f"{label} must be a YYYY-MM-DD date")
    try:
        datetime.date.fromisoformat(text)
    except ValueError:
        raise CityhallError(f"{label} is not a valid date") from None
    return text


def _resolve_path(base: Path, value, label: str) -> Path:
    text = _text(value, label)
    path = Path(text)
    if not path.is_absolute():
        path = base.parent / path
    return path.resolve()


def _source_ids(path: Path, feed: str) -> list[str]:
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise CityhallError(f"cannot read feed {feed} source") from None
    ids = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip():
            raise CityhallError(f"feed {feed} source line {number} is empty")
        try:
            record = json.loads(
                line,
                object_pairs_hook=_reject_duplicates,
                parse_constant=_reject_constant,
            )
        except (ValueError, RecursionError):
            raise CityhallError(f"feed {feed} source line {number} is invalid JSON") from None
        if not isinstance(record, dict):
            raise CityhallError(f"feed {feed} source line {number} is not an object")
        identifier = record.get("id")
        if type(identifier) is not str or not identifier.strip():
            raise CityhallError(f"feed {feed} source line {number} has no id")
        ids.append(identifier)
    if not ids:
        raise CityhallError(f"feed {feed} source has no records")
    if len(set(ids)) != len(ids):
        raise CityhallError(f"feed {feed} source has duplicate ids")
    return sorted(ids)


def _validate_contract(value, path: Path) -> dict:
    unknown = set(value) - CONTRACT_KEYS
    if unknown:
        raise CityhallError("contract has an unknown field")
    consumer = _text(value.get("consumer"), "contract.consumer")
    date = _date(value.get("date"), "contract.date")
    feeds_value = value.get("feeds")
    if not isinstance(feeds_value, dict):
        raise CityhallError("contract.feeds must be an object")
    if len(feeds_value) != FEED_COUNT:
        raise CityhallError(f"contract must declare exactly {FEED_COUNT} feeds")
    feeds = {}
    for name in sorted(feeds_value):
        if type(name) is not str or not NAME_RE.fullmatch(name):
            raise CityhallError("contract has an invalid feed name")
        entry = feeds_value[name]
        if not isinstance(entry, dict):
            raise CityhallError(f"feed {name} entry must be an object")
        unknown = set(entry) - FEED_KEYS
        if unknown:
            raise CityhallError(f"feed {name} has an unknown field")
        recipe = _resolve_path(path, entry.get("recipe"), f"feed {name} recipe")
        if not recipe.is_file():
            raise CityhallError(f"missing feed {name}: recipe file")
        source = _resolve_path(path, entry.get("source"), f"feed {name} source")
        if not source.is_file():
            raise CityhallError(f"missing feed {name}: source file")
        updated = None
        if "updated_source" in entry:
            updated = _resolve_path(
                path, entry.get("updated_source"), f"feed {name} updated source"
            )
            if not updated.is_file():
                raise CityhallError(f"missing feed {name}: updated source file")
        feeds[name] = {
            "recipe": recipe,
            "source": source,
            "updated_source": updated,
        }
    joins_value = value.get("joins")
    if not isinstance(joins_value, list) or not joins_value:
        raise CityhallError("contract.joins must be a nonempty list")
    joins = []
    names = set()
    for index, entry in enumerate(joins_value):
        if not isinstance(entry, dict):
            raise CityhallError("contract join entry must be an object")
        unknown = set(entry) - JOIN_KEYS
        if unknown:
            raise CityhallError("contract join has an unknown field")
        name = _text(entry.get("name"), f"contract.joins[{index}].name")
        if name in names:
            raise CityhallError(f"duplicate join name {name}")
        names.add(name)
        left = _text(entry.get("left"), f"join {name} left")
        right = _text(entry.get("right"), f"join {name} right")
        if left not in feeds:
            raise CityhallError(f"join {name} names an unknown left feed")
        if right not in feeds:
            raise CityhallError(f"join {name} names an unknown right feed")
        joins.append(
            {
                "name": name,
                "left": left,
                "right": right,
                "left_field": _text(entry.get("left_field"), f"join {name} left_field"),
                "right_field": _text(
                    entry.get("right_field"), f"join {name} right_field"
                ),
            }
        )
    updates = any(entry["updated_source"] is not None for entry in feeds.values())
    updated_date = None
    if "updated_date" in value:
        updated_date = _date(value.get("updated_date"), "contract.updated_date")
    if updates and updated_date is None:
        raise CityhallError("contract updates require updated_date")
    return {
        "consumer": consumer,
        "date": date,
        "updated_date": updated_date,
        "feeds": feeds,
        "joins": joins,
    }


def _validate_independent_snapshot(value, contract: dict, label: str) -> dict:
    if not isinstance(value, dict):
        raise CityhallError(f"{label} must be an object")
    if set(value) - {"date", "joins"}:
        raise CityhallError(f"{label} has an unknown field")
    date = _date(value.get("date"), f"{label}.date")
    expected_date = (
        contract["updated_date"] if label == "independent.updated" else contract["date"]
    )
    if date != expected_date:
        raise CityhallError(f"{label} date does not match the consumer contract")
    joins_value = value.get("joins")
    if not isinstance(joins_value, dict):
        raise CityhallError(f"{label}.joins must be an object")
    expected_names = {spec["name"] for spec in contract["joins"]}
    if set(joins_value) != expected_names:
        raise CityhallError(f"{label} joins do not match the consumer contract")
    joins = {}
    for spec in contract["joins"]:
        name = spec["name"]
        entry = joins_value[name]
        if not isinstance(entry, dict):
            raise CityhallError(f"{label} join {name} must be an object")
        if set(entry) != INDEPENDENT_JOIN_KEYS:
            raise CityhallError(f"{label} join {name} has missing or unknown fields")
        for field in ("left", "right", "left_field", "right_field"):
            if entry[field] != spec[field]:
                raise CityhallError(
                    f"{label} join {name} does not match the contract field {field}"
                )
        counts = {}
        for field in (
            "left_missing",
            "right_missing",
            "left_unmatched",
            "right_unmatched",
            "total",
        ):
            amount = entry[field]
            if type(amount) is not int or amount < 0:
                raise CityhallError(
                    f"{label} join {name} {field} must be a nonnegative integer"
                )
            counts[field] = amount
        edges_value = entry["edges"]
        if not isinstance(edges_value, list):
            raise CityhallError(f"{label} join {name} edges must be a list")
        edges = []
        seen = set()
        for edge in edges_value:
            if not isinstance(edge, dict) or set(edge) != {"left", "right"}:
                raise CityhallError(f"{label} join {name} has an invalid edge")
            pair = (
                _text(edge.get("left"), f"{label} join {name} edge left"),
                _text(edge.get("right"), f"{label} join {name} edge right"),
            )
            if pair in seen:
                raise CityhallError(f"{label} join {name} has a duplicate edge")
            seen.add(pair)
            edges.append(pair)
        if counts["total"] != len(edges):
            raise CityhallError(
                f"{label} join {name} total does not equal its full edge list"
            )
        joins[name] = {
            "spec": spec,
            **counts,
            "edges": sorted(edges),
        }
    return {"date": date, "joins": joins}


def _validate_independent(value, contract: dict) -> dict:
    unknown = set(value) - INDEPENDENT_KEYS
    if unknown:
        raise CityhallError("independent joins have an unknown field")
    current = _validate_independent_snapshot(
        {"date": value.get("date"), "joins": value.get("joins")},
        contract,
        "independent",
    )
    updates = any(
        entry["updated_source"] is not None for entry in contract["feeds"].values()
    )
    if updates:
        if "updated" not in value:
            raise CityhallError("independent joins must include the updated snapshot")
        updated = _validate_independent_snapshot(
            value["updated"], contract, "independent.updated"
        )
    else:
        if "updated" in value:
            raise CityhallError("unexpected updated independent joins")
        updated = None
    return {"current": current, "updated": updated}


class _Scenario:
    def __init__(self, binary, work: Path, command, charge, write_raw):
        self.binary = Path(binary)
        self.work = work
        self.command = command
        self._charge = charge or (lambda key, amount=1: None)
        self._write_raw = write_raw
        self._doc_cache: dict[tuple, dict] = {}

    def charge(self, key: str, amount=1) -> None:
        self._charge(key, amount)

    def raw(self, args, *, charge=None):
        if charge is not None:
            self.charge(charge)
        argv = [str(self.binary), *[str(arg) for arg in args]]
        return self.command(
            argv,
            cwd=self.work,
            env=_clean_env(),
            timeout=60,
            check=False,
        )

    def json(self, args, *, label: str, charge=None):
        result = self.raw(args, charge=charge)
        if result.returncode != 0:
            raise CityhallError(
                f"candidate command {label} exited with code {result.returncode}"
            )
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise CityhallError(f"candidate command {label} returned invalid JSON") from None

    def open_document(
        self,
        root: Path,
        root_label: str,
        pin_file: Path,
        pin_revision: str,
        document: str,
        record_hash: str,
        *,
        cache: bool = True,
        charge: str | None = "fetches",
    ) -> dict:
        key = (root_label, pin_revision, document, record_hash)
        if cache and key in self._doc_cache:
            return self._doc_cache[key]
        reply = self.json(
            [
                "--root",
                str(root),
                "open-document",
                "--at",
                str(pin_file),
                document,
                record_hash,
            ],
            label="open-document",
            charge=charge,
        )
        if cache:
            self._doc_cache[key] = reply
        return reply

    def write_raw(self, name: str, data) -> None:
        if self._write_raw is not None:
            self._write_raw(name, data)


def _map_ids(reply: dict, feed: str) -> tuple[list[str], dict]:
    documents = reply.get("documents")
    if not isinstance(documents, list):
        raise CityhallError(f"feed {feed} map projection has no documents")
    by_id = {}
    for item in documents:
        if not isinstance(item, dict):
            raise CityhallError(f"feed {feed} map projection has an invalid document")
        identifier = item.get("document")
        if type(identifier) is not str or not identifier:
            raise CityhallError(f"feed {feed} map projection has a document without id")
        if identifier in by_id:
            raise CityhallError(f"feed {feed} map projection repeats document {identifier}")
        if type(item.get("record_hash")) is not str or not item["record_hash"]:
            raise CityhallError(f"feed {feed} map projection has no record hash")
        by_id[identifier] = item
    return sorted(by_id), by_id


def _compare_join(name: str, result: dict, expected: dict, left_pin, right_pin) -> None:
    if result.get("left") != left_pin or result.get("right") != right_pin:
        raise CityhallError(f"independent join mismatch: {name} pins")
    edges_value = result.get("edges")
    if not isinstance(edges_value, list):
        raise CityhallError(f"candidate join {name} returned no edge list")
    actual = []
    for edge in edges_value:
        if not isinstance(edge, dict):
            raise CityhallError(f"candidate join {name} returned an invalid edge")
        left = edge.get("left")
        right = edge.get("right")
        if type(left) is not str or type(right) is not str:
            raise CityhallError(f"candidate join {name} returned an invalid edge")
        actual.append((left, right))
    if len(actual) != len(set(actual)):
        raise CityhallError(f"candidate join {name} repeated an edge")
    for field in (
        "left_missing",
        "right_missing",
        "left_unmatched",
        "right_unmatched",
        "total",
    ):
        if result.get(field) != expected[field]:
            raise CityhallError(f"independent join mismatch: {name} {field}")
    if len(actual) != result["total"]:
        raise CityhallError(f"candidate join {name} did not return every edge")
    if sorted(actual) != expected["edges"]:
        raise CityhallError(f"independent join mismatch: {name} edges")


def _join(
    scenario: _Scenario,
    work: Path,
    join_spec: dict,
    roots: dict,
    pin_files: dict,
    pins: dict,
) -> dict:
    left = join_spec["left"]
    right = join_spec["right"]
    return scenario.json(
        [
            "join",
            str(roots[left]),
            str(roots[right]),
            "--left-field",
            join_spec["left_field"],
            "--right-field",
            join_spec["right_field"],
            "--offset",
            "0",
            "--limit",
            str(JOIN_LIMIT),
            "--left-at",
            str(pin_files[left]),
            "--right-at",
            str(pin_files[right]),
        ],
        label="join",
        charge="searches",
    )


def _trace_document(feed: str, reply: dict) -> dict:
    return {
        "feed": feed,
        "document": reply["document"],
        "origin": reply["origin"],
        "custody": reply["custody"],
        "record_hash": reply["record_hash"],
        "text_hash": reply["text_hash"],
        "metadata": reply.get("metadata", {}),
    }


def _trace_join(
    scenario: _Scenario,
    join_spec: dict,
    result: dict,
    feeds_info: dict,
) -> list[dict]:
    traced = []
    left_feed = join_spec["left"]
    right_feed = join_spec["right"]
    left_info = feeds_info[left_feed]
    right_info = feeds_info[right_feed]
    for edge in result.get("edges", []):
        left_id = edge["left"]
        right_id = edge["right"]
        left_map = left_info["map_by_id"].get(left_id)
        right_map = right_info["map_by_id"].get(right_id)
        if left_map is None or right_map is None:
            raise CityhallError(
                f"join {join_spec['name']} references a document outside its source feed"
            )
        left_doc = scenario.open_document(
            left_info["root"],
            left_feed,
            left_info["pin_file"],
            left_info["pin"]["revision"],
            left_id,
            left_map["record_hash"],
        )
        right_doc = scenario.open_document(
            right_info["root"],
            right_feed,
            right_info["pin_file"],
            right_info["pin"]["revision"],
            right_id,
            right_map["record_hash"],
        )
        traced.append(
            {
                "left": _trace_document(left_feed, left_doc),
                "right": _trace_document(right_feed, right_doc),
            }
        )
    return traced


def _build_feed(
    scenario: _Scenario,
    feed: str,
    root: Path,
    recipe: Path,
    source: Path,
    pin_file: Path,
    *,
    expected_previous: dict | None = None,
) -> dict:
    pin = scenario.json(
        [
            "--root",
            str(root),
            "build",
            str(recipe),
            str(source),
            "--refresh",
        ],
        label="build",
        charge="rounds",
    )
    describe = scenario.json(
        ["--root", str(root), "describe"], label="describe", charge="searches"
    )
    if describe.get("current") != pin:
        raise CityhallError(f"feed {feed} describe does not match its build pin")
    map_reply = scenario.json(
        ["--root", str(root), "map", "--time-by", "date"],
        label="map",
        charge="searches",
    )
    if map_reply.get("at") != pin:
        raise CityhallError(f"feed {feed} map does not match its build pin")
    map_ids, map_by_id = _map_ids(map_reply, feed)
    source_ids = _source_ids(source, feed)
    ids_preserved = map_ids == source_ids
    if not ids_preserved:
        raise CityhallError(f"feed {feed} did not preserve its source ids")
    if len(map_ids) != len(set(map_ids)):
        raise CityhallError(f"feed {feed} contains duplicate document ids")
    if expected_previous is not None:
        if pin == expected_previous["pin"]:
            raise CityhallError(f"feed {feed} update did not change the revision")
    _write_json(pin_file, pin)
    return {
        "root": root,
        "pin": pin,
        "pin_file": pin_file,
        "describe": describe,
        "map": map_reply,
        "map_ids": map_ids,
        "map_by_id": map_by_id,
        "source_ids": source_ids,
        "ids_preserved": ids_preserved,
        "documents": len(map_ids),
    }


def _execute(
    binary,
    contract: dict,
    independent: dict,
    work: Path,
    command,
    charge,
    write_raw,
):
    scenario = _Scenario(binary, work, command, charge, write_raw)
    roots = {name: work / "feeds" / name for name in contract["feeds"]}
    pin_files = {
        name: work / "pins" / f"{name}-initial.json" for name in contract["feeds"]
    }
    pins_dir = work / "pins"
    pins_dir.mkdir()

    initial_feeds = {}
    refresh_records = {}
    for name in sorted(contract["feeds"]):
        feed = contract["feeds"][name]
        root = roots[name]
        pin_file = pin_files[name]
        first = _build_feed(
            scenario,
            name,
            root,
            feed["recipe"],
            feed["source"],
            pin_file,
        )
        second = _build_feed(
            scenario,
            name,
            root,
            feed["recipe"],
            feed["source"],
            pin_file,
        )
        same_pin = first["pin"] == second["pin"]
        if not same_pin:
            raise CityhallError(f"feed {name} repeated refresh changed the snapshot")
        initial_feeds[name] = first
        refresh_records[name] = {
            "pin": first["pin"],
            "refresh_pin": second["pin"],
            "documents": second["documents"],
            "source_ids": second["source_ids"],
            "map_ids": second["map_ids"],
            "ids_preserved": second["ids_preserved"],
            "refresh_same": same_pin,
            "no_duplicates": len(second["map_ids"]) == len(set(second["map_ids"])),
            "describe": second["describe"],
            "map": second["map"],
        }

    joins = {}
    for join_spec in contract["joins"]:
        name = join_spec["name"]
        expected = independent["current"]["joins"][name]
        result = _join(scenario, work, join_spec, roots, pin_files, initial_feeds)
        _compare_join(
            name,
            result,
            expected,
            initial_feeds[join_spec["left"]]["pin"],
            initial_feeds[join_spec["right"]]["pin"],
        )
        traced = _trace_join(scenario, join_spec, result, initial_feeds)
        joins[name] = {
            "spec": join_spec,
            "left": result["left"],
            "right": result["right"],
            "total": result["total"],
            "left_missing": result["left_missing"],
            "right_missing": result["right_missing"],
            "left_unmatched": result["left_unmatched"],
            "right_unmatched": result["right_unmatched"],
            "edges": result["edges"],
            "traced": traced,
            "matched_independent": True,
        }

    update = None
    updated_feeds = {
        name: feed
        for name, feed in contract["feeds"].items()
        if feed["updated_source"] is not None
    }
    if updated_feeds:
        updated_info = {}
        updated_pin_files = dict(pin_files)
        update_feeds_obs = {}
        all_old_readable = True
        all_ids_preserved = True
        all_pin_changed = True
        for name in sorted(contract["feeds"]):
            feed = contract["feeds"][name]
            if name not in updated_feeds:
                updated_info[name] = initial_feeds[name]
                update_feeds_obs[name] = {
                    "updated": False,
                    "pin": initial_feeds[name]["pin"],
                    "previous_pin": initial_feeds[name]["pin"],
                    "pin_changed": False,
                    "documents": initial_feeds[name]["documents"],
                    "ids_preserved": initial_feeds[name]["ids_preserved"],
                    "old_pin_readable": None,
                }
                continue
            pin_file = work / "pins" / f"{name}-updated.json"
            updated = _build_feed(
                scenario,
                name,
                roots[name],
                feed["recipe"],
                feed["updated_source"],
                pin_file,
                expected_previous=initial_feeds[name],
            )
            old_pin_file = pin_files[name]
            old_pin = initial_feeds[name]["pin"]
            old_doc_id = initial_feeds[name]["map_ids"][0]
            old_map_doc = initial_feeds[name]["map_by_id"][old_doc_id]
            old_doc = scenario.open_document(
                roots[name],
                f"{name}-initial",
                old_pin_file,
                old_pin["revision"],
                old_doc_id,
                old_map_doc["record_hash"],
                cache=False,
            )
            old_readable = (
                old_doc.get("at") == old_pin
                and old_doc.get("document") == old_doc_id
                and old_doc.get("record_hash") == old_map_doc["record_hash"]
            )
            if not old_readable:
                raise CityhallError(f"feed {name} old pin did not reopen exactly")
            pin_changed = updated["pin"] != old_pin
            if not pin_changed:
                raise CityhallError(f"feed {name} update did not change the revision")
            if not updated["ids_preserved"]:
                all_ids_preserved = False
            if not pin_changed:
                all_pin_changed = False
            if not old_readable:
                all_old_readable = False
            updated_info[name] = updated
            updated_pin_files[name] = pin_file
            update_feeds_obs[name] = {
                "updated": True,
                "pin": updated["pin"],
                "previous_pin": old_pin,
                "pin_changed": pin_changed,
                "documents": updated["documents"],
                "ids_preserved": updated["ids_preserved"],
                "old_pin_readable": old_readable,
                "old_document": {
                    "document": old_doc["document"],
                    "origin": old_doc["origin"],
                    "record_hash": old_doc["record_hash"],
                },
                "describe": updated["describe"],
            }
        updated_joins = {}
        for join_spec in contract["joins"]:
            name = join_spec["name"]
            expected = independent["updated"]["joins"][name]
            result = _join(
                scenario, work, join_spec, roots, updated_pin_files, updated_info
            )
            _compare_join(
                name,
                result,
                expected,
                updated_info[join_spec["left"]]["pin"],
                updated_info[join_spec["right"]]["pin"],
            )
            updated_joins[name] = {
                "left": result["left"],
                "right": result["right"],
                "total": result["total"],
                "left_missing": result["left_missing"],
                "right_missing": result["right_missing"],
                "left_unmatched": result["left_unmatched"],
                "right_unmatched": result["right_unmatched"],
                "edges": result["edges"],
                "matched_independent": True,
            }
        update = {
            "date": contract["updated_date"],
            "feeds": update_feeds_obs,
            "updated_feeds": sorted(updated_feeds),
            "all_pin_changed": all_pin_changed,
            "all_ids_preserved": all_ids_preserved,
            "all_old_pins_readable": all_old_readable,
            "joins": updated_joins,
        }

    return {
        "case": "cityhall",
        "contract": {
            "consumer": contract["consumer"],
            "date": contract["date"],
            "updated_date": contract["updated_date"],
            "feeds": sorted(contract["feeds"]),
            "joins": [spec["name"] for spec in contract["joins"]],
        },
        "feeds": refresh_records,
        "joins": joins,
        "refresh": {
            "runs": 2,
            "same_pin": all(item["refresh_same"] for item in refresh_records.values()),
            "ids_preserved": all(
                item["ids_preserved"] for item in refresh_records.values()
            ),
            "no_duplicates": all(
                item["no_duplicates"] for item in refresh_records.values()
            ),
        },
        "update": update,
        "independent": {
            "date": independent["current"]["date"],
            "join_count": len(independent["current"]["joins"]),
            "updated_date": (
                independent["updated"]["date"] if independent["updated"] else None
            ),
            "updated_join_count": (
                len(independent["updated"]["joins"])
                if independent["updated"]
                else 0
            ),
        },
    }


def _redacted(observations: dict) -> dict:
    update = observations["update"]
    redacted_update = None
    if update is not None:
        redacted_update = {
            "date": update["date"],
            "updated_feeds": update["updated_feeds"],
            "pin_changed": update["all_pin_changed"],
            "ids_preserved": update["all_ids_preserved"],
            "old_pins_readable": update["all_old_pins_readable"],
            "joins_matched": all(
                item["matched_independent"] for item in update["joins"].values()
            ),
            "joins": {
                name: {
                    "total": item["total"],
                    "left_missing": item["left_missing"],
                    "right_missing": item["right_missing"],
                    "left_unmatched": item["left_unmatched"],
                    "right_unmatched": item["right_unmatched"],
                }
                for name, item in update["joins"].items()
            },
        }
    return {
        "case": "cityhall",
        "contract": {
            "consumer": observations["contract"]["consumer"],
            "date": observations["contract"]["date"],
            "updated_date": observations["contract"]["updated_date"],
            "feed_count": len(observations["contract"]["feeds"]),
            "join_count": len(observations["contract"]["joins"]),
        },
        "feeds": {
            name: {
                "pin": item["pin"].get("revision"),
                "refresh_pin": item["refresh_pin"].get("revision"),
                "documents": item["documents"],
                "ids_preserved": item["ids_preserved"],
                "refresh_same": item["refresh_same"],
            }
            for name, item in observations["feeds"].items()
        },
        "refresh": observations["refresh"],
        "joins": {
            name: {
                "total": item["total"],
                "left_missing": item["left_missing"],
                "right_missing": item["right_missing"],
                "left_unmatched": item["left_unmatched"],
                "right_unmatched": item["right_unmatched"],
                "matched_independent": item["matched_independent"],
                "traced_edges": len(item["traced"]),
            }
            for name, item in observations["joins"].items()
        },
        "update": redacted_update,
        "independent": observations["independent"],
    }


def run_case(
    binary,
    *,
    contract,
    independent_joins,
    work,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run the synthetic City Hall nine-feed case against ``binary``.

    ``contract`` and ``independent_joins`` are explicit input paths.  ``work``
    must be a new or empty directory; all roots, pins and join outputs live
    beneath it.  ``command``, ``charge`` and ``write_raw`` default to local
    subprocess execution and no-ops; a trial scenario passes the context's
    methods instead.  ``detailed`` returns raw observations for the explicit
    scenario CLI and tests; otherwise the result is redacted and detailed
    observations are written through ``write_raw`` when supplied.
    """
    if not Path(binary).is_file():
        raise CityhallError("candidate binary is missing")
    if not os.access(binary, os.X_OK):
        raise CityhallError("candidate binary is not executable")
    contract_value, contract_path = _load_json(contract, "contract")
    contract_data = _validate_contract(contract_value, contract_path)
    independent_value, _ = _load_json(independent_joins, "independent joins")
    independent_data = _validate_independent(independent_value, contract_data)
    work_path = Path(work)
    if work_path.exists():
        if not work_path.is_dir() or any(work_path.iterdir()):
            raise CityhallError("work directory must be new or empty")
    else:
        work_path.mkdir(parents=True)
    local = _LocalCommand(work_path)
    observations = _execute(
        binary,
        contract_data,
        independent_data,
        work_path,
        command or local,
        charge,
        write_raw,
    )
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(observations, ensure_ascii=False, sort_keys=True, indent=2)
            + "\n",
        )
    if detailed:
        return observations
    return _redacted(observations)


def run(ctx):
    """Trial scenario entry point using only the context's public surface."""
    for required in ("contract", "independent-joins"):
        if required not in ctx.assets:
            raise CityhallError(f"missing asset: {required}")
    contract_value, contract_path = _load_json(ctx.assets["contract"], "contract")
    contract = _validate_contract(contract_value, contract_path)
    for name, feed in contract["feeds"].items():
        for logical, key in (
            (f"feed-{name}", "source"),
            (f"recipe-{name}", "recipe"),
        ):
            if logical not in ctx.assets:
                raise CityhallError(f"missing asset: {logical}")
            if Path(ctx.assets[logical]).resolve() != feed[key]:
                raise CityhallError(f"asset path mismatch: {logical}")
        if feed["updated_source"] is not None:
            logical = f"update-{name}"
            if logical not in ctx.assets:
                raise CityhallError(f"missing asset: {logical}")
            if Path(ctx.assets[logical]).resolve() != feed["updated_source"]:
                raise CityhallError(f"asset path mismatch: {logical}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise CityhallError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        contract=ctx.assets["contract"],
        independent_joins=ctx.assets["independent-joins"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="run the synthetic City Hall scenario")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--contract", required=True)
    run_parser.add_argument("--independent-joins", required=True)
    run_parser.add_argument("--work", required=True)
    args = parser.parse_args(argv)
    try:
        result = run_case(
            args.binary,
            contract=args.contract,
            independent_joins=args.independent_joins,
            work=args.work,
            detailed=True,
        )
    except TrialError as error:
        print(f"cityhall: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
