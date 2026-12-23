"""Synthetic mailbox workflow: three owners, twelve question kinds, explicit
speaker rulings, duplicate handling and per-owner/per-kind tallies.

This module is a scenario owner for :mod:`trials`.  It accepts explicit input
paths for a contract naming three mailboxes (one prepared JSONL source, one
recipe and one questions file per owner), an explicit identity-rulings file,
an evaluation-side ``scores.tsv`` and a candidate ``ceek`` binary.  Only public
candidate commands are used: ``build``, ``describe``, ``map``, ``select``,
``groups``, ``open-document`` and ``verify``.  Expected answers live only in
the evaluation tests; neither questions nor this module carry them.

The scenario records positive observations and rejection evidence:

* all twelve question kinds across three owners, using candidate selection,
  grouping, exact document reopening and statement reopening;
* threads with changed subjects, quoted speakers distinct from the outer
  sender, folder copies and forwarded duplicates collapsed by canonical
  message identity;
* explicit identity rulings separating co-named speakers and owners, with
  superseded decisions retained and a changed ruling changing resolution.
  The public CLI has no ruling-admission command, so rulings are supplied as
  an explicit scenario input and applied to candidate-returned metadata.
  Rulings are checked against the prepared JSONL source records before any
  candidate command runs, so an inconsistent ruling input is refused while a
  candidate reply that contradicts a valid speaker ruling is a per-question
  candidate fault;
* per-owner, per-kind tallies with right/partial/wrong/unjudged/never finished
  verdicts, unfinished questions, candidate faults, calls and elapsed time;
* keys and score notes kept out of every candidate command, raw observation
  and redacted summary.

The answers are computed here, by the evaluator, from candidate ``select``,
``groups`` and ``open-document`` replies: speaker resolution, duplicate
collapse and all twelve question kinds are Python.  Every question entry and
the rulings block say ``computed_by: "evaluator"``.  Each finished question
carries ``answer_sha256``, the SHA-256 of its answer as canonical JSON (sorted
keys, no spaces, UTF-8).  ``scores.tsv`` takes an optional fifth column with
that digest.  A verdict whose digest differs judged another answer, so it
counts as ``unjudged`` with reason ``score judged a different answer``; a
verdict with no digest is also ``unjudged``, with reason ``score not bound to
this answer``.  ``tally.score_binding`` counts bound, unbound and mismatched
verdicts, so no unbound or stale score is counted right
(``rewrite/audits/workflows.md`` B1).

Candidate commands have an explicit ``--command-timeout`` in seconds
(default 60) on the CLI and the same keyword on :func:`run_case`; a trial
context also caps it by the grant's remaining ``wall_s``.

Run from the repository root with explicit paths::

    python3 quality/rewrite/mail.py run \\
        --binary rewrite/target/debug/ceek \\
        --contract /tmp/case/contract.json \\
        --rulings /tmp/case/rulings.json \\
        --scores /tmp/case/scores.tsv \\
        --work /tmp/case/work \\
        --command-timeout 60

The command prints one detailed JSON observation object to stdout.  When
called as a trial scenario, ``run(ctx)`` writes detailed observations to the
private raw directory and returns only counts, pins, hashes, flags and tallies
so raw message text, addresses, names and score notes never enter the
redacted summary.
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import math
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError

KINDS = (
    "asked-me",
    "i-promised",
    "they-promised",
    "catch-up",
    "decision",
    "find",
    "window",
    "people",
    "open-loops",
    "numbers",
    "absence",
    "schedule",
)
OWNER_COUNT = 3
ALL_LIMIT = 1_000_000
DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
NAME_RE = re.compile(r"[A-Za-z0-9_.-]+")
VERDICTS = ("right", "partial", "wrong", "unjudged")
CONTRACT_KEYS = {"case", "owners"}
OWNER_KEYS = {"id", "name", "address", "recipe", "source", "questions"}
QUESTION_KEYS = {"number", "kind", "question", "task"}
RULING_KEYS = {
    "kinds",
    "entities",
    "aliases",
    "holders",
    "speakers",
    "relations",
}
KINDS_KEYS = {"subjects", "relations", "single_valued"}
DECISION_FIELDS = {
    "entities": {"id", "subject", "kind", "name", "supersedes"},
    "aliases": {"id", "subject", "alias", "supersedes"},
    "holders": {"id", "subject", "claim", "supersedes"},
    "speakers": {"id", "subject", "statement", "supersedes"},
    "relations": {"id", "kind", "from", "to", "supersedes"},
}


class MailError(TrialError):
    """A scenario input, ruling, candidate command or refusal check failed."""


class _CandidateFault(Exception):
    """A per-question candidate failure or malformed reply."""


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
            raise _CandidateFault("candidate command timed out") from None
        except OSError as error:
            raise _CandidateFault(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise _CandidateFault(
                f"candidate command exited with code {result.returncode}"
            )
        return result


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
        raise MailError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise MailError(f"cannot read {label} input") from None
    try:
        parsed = json.loads(
            text,
            object_pairs_hook=_reject_duplicates,
            parse_constant=_reject_constant,
        )
    except (ValueError, RecursionError):
        raise MailError(f"{label} input is not valid JSON") from None
    return parsed, path.resolve()


def _text(value, label: str) -> str:
    if type(value) is not str or not value.strip():
        raise MailError(f"{label} must be a nonempty string")
    return value


def _date(value, label: str) -> str:
    text = _text(value, label)
    if not DATE_RE.fullmatch(text):
        raise MailError(f"{label} must be a YYYY-MM-DD date")
    try:
        datetime.date.fromisoformat(text)
    except ValueError:
        raise MailError(f"{label} is not a valid date") from None
    return text


def _resolve_path(base: Path, value, label: str) -> Path:
    text = _text(value, label)
    path = Path(text)
    if not path.is_absolute():
        path = base.parent / path
    return path.resolve()


def _validate_task(kind: str, value, label: str) -> dict:
    if not isinstance(value, dict):
        raise MailError(f"{label} task must be an object")

    def allow(*keys):
        unknown = set(value) - set(keys)
        if unknown:
            raise MailError(f"{label} task has an unknown field")
        return keys

    task = {}
    if kind == "asked-me":
        allow("person", "start", "end")
        task["person"] = _text(value.get("person"), f"{label} person")
        if ("start" in value) != ("end" in value):
            raise MailError(f"{label} task needs both start and end")
        if "start" in value:
            start = _date(value["start"], f"{label} start")
            end = _date(value["end"], f"{label} end")
            if start > end:
                raise MailError(f"{label} start is after end")
            task["start"] = start
            task["end"] = end
    elif kind in ("i-promised", "they-promised"):
        allow("person")
        task["person"] = _text(value.get("person"), f"{label} person")
    elif kind == "catch-up":
        allow("thread")
        task["thread"] = _text(value.get("thread"), f"{label} thread")
    elif kind == "decision":
        allow("topic")
        task["topic"] = _text(value.get("topic"), f"{label} topic")
    elif kind == "find":
        allow("terms")
        terms = value.get("terms")
        if not isinstance(terms, list) or not terms:
            raise MailError(f"{label} terms must be a nonempty list")
        task["terms"] = [
            _text(term, f"{label} term {index + 1}")
            for index, term in enumerate(terms)
        ]
    elif kind == "window":
        allow("date")
        task["date"] = _date(value.get("date"), f"{label} date")
    elif kind == "people":
        allow("exclude_lists")
        exclude = value.get("exclude_lists", True)
        if type(exclude) is not bool:
            raise MailError(f"{label} exclude_lists must be a boolean")
        task["exclude_lists"] = exclude
    elif kind == "open-loops":
        allow("person")
        if "person" in value:
            task["person"] = _text(value.get("person"), f"{label} person")
    elif kind == "numbers":
        allow("figure")
        task["figure"] = _text(value.get("figure"), f"{label} figure")
    elif kind == "absence":
        allow("person", "action")
        task["person"] = _text(value.get("person"), f"{label} person")
        task["action"] = _text(value.get("action"), f"{label} action")
    elif kind == "schedule":
        allow("event")
        task["event"] = _text(value.get("event"), f"{label} event")
    else:
        raise MailError(f"{label} has unknown kind {kind}")
    return task


def _validate_questions(value, owner: str, path: Path) -> list[dict]:
    if not isinstance(value, list):
        raise MailError(f"questions for {owner} must be a list")
    questions = []
    seen_kinds = set()
    seen_numbers = set()
    for index, entry in enumerate(value):
        label = f"questions {owner}[{index}]"
        if not isinstance(entry, dict):
            raise MailError(f"{label} must be an object")
        unknown = set(entry) - QUESTION_KEYS
        if unknown:
            raise MailError(f"{label} has an unknown field")
        missing = QUESTION_KEYS - set(entry)
        if missing:
            raise MailError(f"{label} is missing a field")
        number = entry.get("number")
        if type(number) is not int or not (1 <= number <= len(KINDS)):
            raise MailError(f"{label} number must be between 1 and {len(KINDS)}")
        if number in seen_numbers:
            raise MailError(f"questions for {owner} repeat number {number}")
        seen_numbers.add(number)
        kind = entry.get("kind")
        if kind not in KINDS:
            raise MailError(f"{label} has unknown kind {kind!r}")
        if kind in seen_kinds:
            raise MailError(f"questions for {owner} repeat kind {kind}")
        seen_kinds.add(kind)
        question = _text(entry.get("question"), f"{label} question")
        task = _validate_task(kind, entry.get("task"), label)
        questions.append(
            {
                "number": number,
                "kind": kind,
                "question": question,
                "task": task,
            }
        )
    missing_kinds = [kind for kind in KINDS if kind not in seen_kinds]
    if missing_kinds:
        raise MailError(
            f"incomplete question set: {owner} is missing kind {missing_kinds[0]}"
        )
    if len(seen_numbers) != len(KINDS):
        raise MailError(f"incomplete question set: {owner} does not cover 12 questions")
    questions.sort(key=lambda item: item["number"])
    return questions


def _validate_contract(value, path: Path) -> dict:
    if not isinstance(value, dict):
        raise MailError("contract must be an object")
    unknown = set(value) - CONTRACT_KEYS
    if unknown:
        raise MailError("contract has an unknown field")
    if value.get("case") not in (None, "mail"):
        raise MailError("contract case must be mail")
    owners_value = value.get("owners")
    if not isinstance(owners_value, list):
        raise MailError("contract.owners must be a list")
    if len(owners_value) != OWNER_COUNT:
        raise MailError(
            f"incomplete mailbox set: expected {OWNER_COUNT} owners, got {len(owners_value)}"
        )
    owners = {}
    addresses = set()
    for index, entry in enumerate(owners_value):
        label = f"contract.owners[{index}]"
        if not isinstance(entry, dict):
            raise MailError(f"{label} must be an object")
        unknown = set(entry) - OWNER_KEYS
        if unknown:
            raise MailError(f"{label} has an unknown field")
        missing = OWNER_KEYS - set(entry)
        if missing:
            raise MailError(f"{label} is missing a field")
        ident = _text(entry.get("id"), f"{label}.id")
        if not NAME_RE.fullmatch(ident):
            raise MailError(f"{label}.id is not a safe identifier")
        if ident in owners:
            raise MailError(f"duplicate mailbox owner {ident}")
        name = _text(entry.get("name"), f"{label}.name")
        address = _text(entry.get("address"), f"{label}.address")
        if address in addresses:
            raise MailError(f"duplicate mailbox address for {ident}")
        addresses.add(address)
        recipe = _resolve_path(path, entry.get("recipe"), f"{ident} recipe")
        source = _resolve_path(path, entry.get("source"), f"{ident} source")
        questions_path = _resolve_path(
            path, entry.get("questions"), f"{ident} questions"
        )
        if not recipe.is_file():
            raise MailError(f"missing mailbox {ident}: recipe file")
        if not source.is_file():
            raise MailError(f"missing mailbox {ident}: source file")
        questions_value, questions_resolved = _load_json(
            questions_path, f"questions {ident}"
        )
        questions = _validate_questions(questions_value, ident, questions_resolved)
        owners[ident] = {
            "id": ident,
            "name": name,
            "address": address,
            "recipe": recipe,
            "source": source,
            "questions_path": questions_resolved,
            "questions": questions,
        }
    return {"case": "mail", "owners": owners}


def _validate_rulings(value, path: Path) -> dict:
    if not isinstance(value, dict):
        raise MailError("rulings must be an object")
    unknown = set(value) - RULING_KEYS
    if unknown:
        raise MailError("rulings have an unknown field")
    missing = RULING_KEYS - set(value)
    if missing:
        raise MailError("rulings are missing a required field")
    kinds_value = value.get("kinds")
    if not isinstance(kinds_value, dict) or set(kinds_value) != KINDS_KEYS:
        raise MailError("rulings.kinds must name subjects, relations and single_valued")
    kinds = {}
    for key in ("subjects", "relations", "single_valued"):
        items = kinds_value.get(key)
        if not isinstance(items, list) or any(
            type(item) is not str or not item.strip() for item in items
        ):
            raise MailError(f"rulings.kinds.{key} must be a list of names")
        if len(set(items)) != len(items):
            raise MailError(f"rulings.kinds.{key} repeats a name")
        kinds[key] = list(items)
    if not set(kinds["single_valued"]) <= set(kinds["relations"]):
        raise MailError("rulings single_valued names an undeclared relation")

    all_ids = set()
    active_lists = {}
    superseded_by = {}
    for category, fields in DECISION_FIELDS.items():
        items = value.get(category)
        if not isinstance(items, list):
            raise MailError(f"rulings.{category} must be a list")
        decisions = []
        for index, entry in enumerate(items):
            label = f"rulings.{category}[{index}]"
            if not isinstance(entry, dict):
                raise MailError(f"{label} must be an object")
            unknown = set(entry) - fields
            if unknown:
                raise MailError(f"{label} has an unknown field")
            required = fields - {"supersedes"}
            if required - set(entry):
                raise MailError(f"{label} is missing a field")
            ident = _text(entry.get("id"), f"{label}.id")
            if ident in all_ids:
                raise MailError(f"ruling repeats id {ident}")
            all_ids.add(ident)
            supersedes = entry.get("supersedes")
            if supersedes is not None:
                supersedes = _text(supersedes, f"{label}.supersedes")
                if supersedes == ident:
                    raise MailError(f"ruling {ident} supersedes itself")
            item = dict(entry)
            item["supersedes"] = supersedes
            for field in fields - {"id", "supersedes"}:
                if field in ("kind",):
                    item[field] = _text(entry.get(field), f"{label}.{field}")
                else:
                    item[field] = _text(entry.get(field), f"{label}.{field}")
            if category == "entities":
                if item["kind"] not in kinds["subjects"]:
                    raise MailError(f"{label} names an undeclared subject kind")
                if not item["subject"].startswith(item["kind"] + ":"):
                    raise MailError(f"{label} subject does not start with its kind")
            elif category == "relations":
                if item["kind"] not in kinds["relations"]:
                    raise MailError(f"{label} names an undeclared relation kind")
            decisions.append(item)
        active_lists[category] = decisions

    # Supersedes must name an existing decision of the same category, and no
    # cycle may remain.
    by_category = {
        category: {item["id"]: item for item in items}
        for category, items in active_lists.items()
    }
    for category, items in active_lists.items():
        for item in items:
            target = item["supersedes"]
            if target is None:
                continue
            if target not in by_category[category]:
                raise MailError(
                    f"ruling {item['id']} supersedes unknown {category} decision {target}"
                )
            if target in superseded_by:
                raise MailError(f"ruling {target} is superseded more than once")
            superseded_by[target] = item["id"]
    for category, items in active_lists.items():
        for item in items:
            seen = set()
            current = item
            while current["supersedes"] is not None:
                if current["id"] in seen:
                    raise MailError("ruling supersedes cycle")
                seen.add(current["id"])
                current = by_category[category][current["supersedes"]]
            if current["id"] in seen:
                raise MailError("ruling supersedes cycle")

    entities = {item["subject"]: item for item in active_lists["entities"]}
    for category in ("aliases", "holders", "speakers"):
        for item in active_lists[category]:
            if item["subject"] not in entities:
                raise MailError(
                    f"ruling {item['id']} names unknown subject {item['subject']}"
                )
    for item in active_lists["relations"]:
        for field in ("from", "to"):
            if item[field] not in entities:
                raise MailError(
                    f"ruling {item['id']} names unknown subject {item[field]}"
                )

    active = {}
    superseded = []
    for category, items in active_lists.items():
        active[category] = [
            item for item in items if item["id"] not in superseded_by
        ]
        for item in items:
            if item["id"] in superseded_by:
                superseded.append(
                    {
                        "id": item["id"],
                        "category": category,
                        "superseded_by": superseded_by[item["id"]],
                    }
                )
    superseded.sort(key=lambda item: (item["category"], item["id"]))

    alias_map: dict[str, set[str]] = {}
    for item in active["aliases"]:
        alias_map.setdefault(item["alias"], set()).add(item["subject"])
    speaker_map: dict[str, set[str]] = {}
    for item in active["speakers"]:
        speaker_map.setdefault(item["statement"], set()).add(item["subject"])

    return {
        "path": path,
        "kinds": kinds,
        "entities": entities,
        "active": active,
        "superseded": superseded,
        "alias_map": {
            alias: sorted(subjects) for alias, subjects in alias_map.items()
        },
        "speaker_map": {
            statement: sorted(subjects)
            for statement, subjects in speaker_map.items()
        },
        "active_count": sum(len(items) for items in active.values()),
    }


def _source_senders(contract: dict) -> dict[str, str]:
    """Map prepared JSONL record ids to their sender addresses."""
    senders = {}
    for owner_id in sorted(contract["owners"]):
        source = contract["owners"][owner_id]["source"]
        try:
            text = source.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            raise MailError(f"cannot read mailbox {owner_id} source") from None
        for index, line in enumerate(text.splitlines(), 1):
            if not line.strip():
                continue
            try:
                record = json.loads(line, object_pairs_hook=_reject_duplicates)
            except (ValueError, RecursionError):
                raise MailError(
                    f"mailbox {owner_id} source line {index} is not valid JSON"
                ) from None
            if not isinstance(record, dict):
                raise MailError(
                    f"mailbox {owner_id} source line {index} must be an object"
                )
            identifier = record.get("id")
            if type(identifier) is not str or not identifier:
                raise MailError(
                    f"mailbox {owner_id} source line {index} has no id"
                )
            if identifier in senders:
                raise MailError(f"mailbox {owner_id} source repeats id {identifier}")
            senders[identifier] = record.get("from_addr")
    return senders


def _validate_speaker_rulings(rulings: dict, contract: dict) -> None:
    """Refuse a speaker ruling that contradicts its source sender address."""
    senders = _source_senders(contract)
    for item in rulings["active"]["speakers"]:
        statement = item["statement"]
        if statement not in senders:
            continue
        from_alias = _resolve_alias(rulings, senders[statement])
        if (
            from_alias["status"] == "unique"
            and from_alias["subjects"][0] != item["subject"]
        ):
            raise MailError(
                f"conflicting speaker ruling for {statement}: "
                f"{item['subject']} disagrees with address alias"
            )


def _command_timeout(value) -> float:
    if (
        isinstance(value, bool)
        or not isinstance(value, (int, float))
        or not math.isfinite(value)
        or value <= 0
    ):
        raise MailError("command timeout must be a positive finite number")
    return float(value)


def _resolve_alias(rulings: dict, value) -> dict:
    if value is None:
        return {"status": "unknown", "subjects": []}
    subjects = rulings["alias_map"].get(value, [])
    if not subjects:
        return {"status": "unknown", "subjects": []}
    if len(subjects) == 1:
        return {"status": "unique", "subjects": list(subjects)}
    return {"status": "ambiguous", "subjects": list(subjects)}


def _resolve_speaker(rulings: dict, document_id: str, from_addr) -> dict:
    from_speaker = rulings["speaker_map"].get(document_id, [])
    from_alias = _resolve_alias(rulings, from_addr)
    if from_speaker:
        if len(from_speaker) > 1:
            return {"status": "ambiguous", "subjects": list(from_speaker)}
        subject = from_speaker[0]
        if (
            from_alias["status"] == "unique"
            and from_alias["subjects"][0] != subject
        ):
            raise _CandidateFault(
                f"conflicting speaker ruling for {document_id}: "
                f"{subject} disagrees with address alias"
            )
        return {"status": "unique", "subjects": [subject]}
    return from_alias


def _load_scores(path, owners: dict) -> dict:
    score_path = Path(path)
    if not score_path.is_file():
        raise MailError("missing scores input")
    try:
        text = score_path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise MailError("cannot read scores input") from None
    scores = {}
    known = {
        (owner, question["number"])
        for owner, info in owners.items()
        for question in info["questions"]
    }
    lines = text.splitlines()
    for index, line in enumerate(lines, 1):
        if not line.strip():
            continue
        parts = line.split("\t")
        if index == 1 and parts[:3] == ["owner", "question", "verdict"]:
            continue
        if len(parts) < 3:
            raise MailError(f"scores line {index} must have owner, question and verdict")
        owner = _text(parts[0], f"scores line {index} owner")
        if owner not in owners:
            raise MailError(f"scores line {index} names unknown owner")
        try:
            number = int(parts[1])
        except ValueError:
            raise MailError(f"scores line {index} question is not an integer") from None
        verdict = _text(parts[2], f"scores line {index} verdict")
        if verdict not in VERDICTS:
            raise MailError(f"scores line {index} has unknown verdict {verdict}")
        key = (owner, number)
        if key not in known:
            raise MailError(f"scores line {index} names unknown question")
        if key in scores:
            raise MailError(f"scores line {index} repeats a question")
        # The optional note column is evaluation-side only.  It is never kept,
        # logged or copied into any observation.
        # The optional fifth column binds the verdict to the answer it judged
        # (rewrite/audits/workflows.md B1).
        digest = parts[4].strip() if len(parts) > 4 else ""
        if digest and not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise MailError(f"scores line {index} answer digest is not a SHA-256")
        scores[key] = {"verdict": verdict, "answer_sha256": digest or None}
    return scores


def _answer_sha256(answer) -> str:
    canonical = json.dumps(
        answer, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    )
    return hashlib.sha256(canonical.encode("utf-8")).hexdigest()


class _Scenario:
    def __init__(self, binary, work: Path, command, charge, write_raw, command_timeout):
        self.binary = Path(binary)
        self.work = work
        self.command = command
        self.command_timeout = command_timeout
        self._charge_fn = charge or (lambda key, amount=1: None)
        self._write_raw = write_raw
        self._doc_cache: dict[tuple, dict] = {}
        self._open_cache: dict[tuple, dict] = {}
        self.total_calls = 0
        self.question_calls = 0
        self.question_faults = 0
        self.in_question = False

    def start_question(self) -> None:
        self.in_question = True
        self.question_calls = 0
        self.question_faults = 0

    def end_question(self) -> tuple[int, int]:
        calls = self.question_calls
        faults = self.question_faults
        self.in_question = False
        return calls, faults

    def charge(self, key: str, amount=1) -> None:
        self._charge_fn(key, amount)

    def fault(self, count: int = 1) -> None:
        if self.in_question:
            self.question_faults += count
        else:
            self.question_faults += count

    def raw(self, args, *, label: str, charge: str | None = None):
        self.total_calls += 1
        if self.in_question:
            self.question_calls += 1
        if charge is not None:
            self.charge(charge)
        argv = [str(self.binary), *[str(arg) for arg in args]]
        try:
            result = self.command(
                argv,
                cwd=self.work,
                env=_clean_env(),
                timeout=self.command_timeout,
                check=False,
            )
        except TrialError as error:
            message = str(error)
            if "timed out" in message or "could not start" in message:
                raise _CandidateFault(message) from None
            raise
        return result

    def json(self, args, *, label: str, charge: str | None = None):
        try:
            result = self.raw(args, label=label, charge=charge)
        except _CandidateFault:
            self.fault()
            raise
        if result.returncode != 0:
            self.fault()
            raise _CandidateFault(
                f"candidate command {label} exited with code {result.returncode}"
            )
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            self.fault()
            raise _CandidateFault(
                f"candidate command {label} returned invalid JSON"
            ) from None

    def write_raw(self, name: str, data) -> None:
        if self._write_raw is not None:
            self._write_raw(name, data)


class _Mailbox:
    """One built mailbox root with its pin, map and cached exact reads."""

    def __init__(self, scenario: _Scenario, owner: dict, root: Path, pin_file: Path):
        self.scenario = scenario
        self.owner = owner
        self.id = owner["id"]
        self.root = root
        self.pin_file = pin_file
        self.pin = None
        self.describe = None
        self.map = None
        self.map_by_id = {}
        self._doc_cache = {}

    def build(self) -> None:
        pin = self.scenario.json(
            [
                "--root",
                str(self.root),
                "build",
                str(self.owner["recipe"]),
                str(self.owner["source"]),
            ],
            label="build",
            charge="rounds",
        )
        describe = self.scenario.json(
            ["--root", str(self.root), "describe"],
            label="describe",
            charge="searches",
        )
        if describe.get("current") != pin:
            raise MailError(f"mailbox {self.id} describe does not match its build pin")
        map_reply = self.scenario.json(
            [
                "--root",
                str(self.root),
                "map",
                "--group-by",
                "thread",
                "--time-by",
                "date",
            ],
            label="map",
            charge="searches",
        )
        if map_reply.get("at") != pin:
            raise MailError(f"mailbox {self.id} map does not match its build pin")
        self.pin = pin
        self.describe = describe
        self.map = map_reply
        self.map_by_id = {}
        for item in map_reply.get("documents", []):
            identifier = item.get("document")
            if type(identifier) is not str or not identifier:
                raise MailError(f"mailbox {self.id} map has a document without id")
            if identifier in self.map_by_id:
                raise MailError(f"mailbox {self.id} map repeats document {identifier}")
            self.map_by_id[identifier] = item
        self.pin_file.parent.mkdir(parents=True, exist_ok=True)
        self.pin_file.write_text(
            json.dumps(pin, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
            encoding="utf-8",
        )

    def select(self, fields: dict | None = None, contains: str | None = None) -> dict:
        args = ["--root", str(self.root), "select"]
        for key in sorted(fields or {}):
            args.extend(["--field", f"{key}={fields[key]}"])
        if contains is not None:
            args.extend(["--contains", contains])
        args.extend(["--limit", str(ALL_LIMIT)])
        reply = self.scenario.json(args, label="select", charge="searches")
        if reply.get("at") != self.pin:
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} select returned a different pin")
        total = reply.get("total")
        ids = reply.get("ids")
        if type(total) is not int or not isinstance(ids, list):
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} select returned an invalid page")
        if len(ids) != total:
            self.scenario.fault()
            raise _CandidateFault(
                f"mailbox {self.id} selection page is truncated: "
                f"returned {len(ids)} of {total}"
            )
        return reply

    def groups(self, fields: dict | None, by: str) -> dict:
        args = ["--root", str(self.root), "groups"]
        for key in sorted(fields or {}):
            args.extend(["--field", f"{key}={fields[key]}"])
        args.extend(["--by", by, "--offset", "0", "--limit", str(ALL_LIMIT)])
        reply = self.scenario.json(args, label="groups", charge="searches")
        if reply.get("at") != self.pin:
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} groups returned a different pin")
        counts = reply.get("counts")
        total_groups = reply.get("total_groups")
        if type(total_groups) is not int or not isinstance(counts, list):
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} groups returned an invalid page")
        if len(counts) != total_groups:
            self.scenario.fault()
            raise _CandidateFault(
                f"mailbox {self.id} group page is truncated: "
                f"returned {len(counts)} of {total_groups}"
            )
        return reply

    def open(self, document: str) -> dict:
        key = (self.id, document)
        if key in self._doc_cache:
            return self._doc_cache[key]
        map_doc = self.map_by_id.get(document)
        if map_doc is None:
            self.scenario.fault()
            raise _CandidateFault(
                f"mailbox {self.id} opened document outside its map: {document}"
            )
        reply = self.scenario.json(
            [
                "--root",
                str(self.root),
                "open-document",
                "--at",
                str(self.pin_file),
                document,
                map_doc["record_hash"],
            ],
            label="open-document",
            charge="fetches",
        )
        if reply.get("at") != self.pin or reply.get("document") != document:
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} exact read returned wrong pin")
        if reply.get("record_hash") != map_doc["record_hash"]:
            self.scenario.fault()
            raise _CandidateFault(f"mailbox {self.id} exact read returned wrong hash")
        self._doc_cache[key] = reply
        return reply

    def verify_quote(self, document: str, reply: dict) -> dict:
        quote = reply.get("quote")
        citation = reply.get("citation")
        if not quote or not isinstance(citation, dict):
            self.scenario.fault()
            return {"ok": False, "reason": "document has no finding to verify"}
        statement = {"text": quote, "witnesses": [citation]}
        path = self.scenario.work / "verify-statements"
        path.mkdir(parents=True, exist_ok=True)
        file_path = path / f"{self.id}-{len(list(path.iterdir()))}.json"
        file_path.write_text(
            json.dumps([statement], ensure_ascii=False, sort_keys=True) + "\n",
            encoding="utf-8",
        )
        try:
            verify_reply = self.scenario.json(
                [
                    "--root",
                    str(self.root),
                    "verify",
                    str(file_path),
                    "--at",
                    str(self.pin_file),
                ],
                label="verify",
                charge="searches",
            )
        except _CandidateFault as error:
            # A failed check is a recorded fault, not a lost answer.  The
            # scenario's JSON helper already counted the command failure.
            return {"ok": False, "reason": str(error)}
        statements = verify_reply.get("statements", [])
        if verify_reply.get("at") != self.pin or len(statements) != 1:
            self.scenario.fault()
            return {"ok": False, "reason": "verify returned wrong shape"}
        result = statements[0]
        reopened = result.get("reopening") == "reopened"
        witnesses = result.get("witnesses", [])
        quote_ok = (
            bool(witnesses)
            and witnesses[0].get("quote") == quote
            and witnesses[0].get("citation") == "Reopened"
        )
        if not (reopened and quote_ok):
            self.scenario.fault()
            return {"ok": False, "reason": "verify did not reopen the exact quote"}
        return {"ok": True, "quote": quote, "support": result.get("support")}


def _doc_view(scenario: _Scenario, mailbox: _Mailbox, rulings: dict, document: str) -> dict:
    reply = mailbox.open(document)
    metadata = reply.get("metadata", {})
    try:
        sender = _resolve_speaker(rulings, document, metadata.get("from_addr"))
    except _CandidateFault:
        scenario.fault()
        raise
    recipient = _resolve_alias(rulings, metadata.get("to_addr"))
    quoted = None
    if metadata.get("quoted_from"):
        quoted = _resolve_alias(rulings, metadata.get("quoted_from"))
    view = {
        "document": document,
        "origin": reply.get("origin"),
        "record_hash": reply.get("record_hash"),
        "text_hash": reply.get("text_hash"),
        "text": reply.get("text"),
        "quote": reply.get("quote"),
        "citation": reply.get("citation"),
        "metadata": metadata,
        "sender": sender,
        "recipient": recipient,
        "quoted_speaker": quoted,
        "quoted_resolution": (
            _resolve_alias(rulings, metadata.get("quoted_from"))
            if metadata.get("quoted_from")
            else None
        ),
    }
    return view


def _is_subject(resolution: dict | None, subject: str) -> bool:
    return bool(
        resolution
        and resolution.get("status") == "unique"
        and resolution.get("subjects") == [subject]
    )


def _dedupe_docs(views: list[dict]) -> list[dict]:
    groups = {}
    for view in views:
        metadata = view["metadata"]
        canonical = (
            metadata.get("forwarded_from")
            or metadata.get("message_id")
            or view["document"]
        )
        groups.setdefault(canonical, []).append(view)
    result = []
    for canonical in sorted(groups):
        entries = sorted(
            groups[canonical],
            key=lambda view: (
                bool(view["metadata"].get("forwarded_from")),
                view["document"],
            ),
        )
        representative = entries[0]
        result.append(
            {
                "canonical": canonical,
                "copies": sorted(view["document"] for view in entries),
                "copy_count": len(entries),
                "view": representative,
            }
        )
    return result


def _resolve_reply(scenario: _Scenario, mailbox: _Mailbox, rulings: dict, message_id: str) -> list[dict]:
    reply = mailbox.select(
        {"in_reply_to": message_id, "intent": "reply", "list": "false"}
    )
    views = []
    for document in reply["ids"]:
        view = _doc_view(scenario, mailbox, rulings, document)
        views.append(view)
    return views


def _question_asked_me(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select(
        {"to_addr": mailbox.owner["address"], "intent": "request", "list": "false"}
    )
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    requests = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        if not _is_subject(view["sender"], task["person"]):
            continue
        if "start" in task:
            date = metadata.get("date", "")
            if not (task["start"] <= date <= task["end"]):
                continue
        message_id = metadata.get("message_id")
        replies = _resolve_reply(scenario, mailbox, rulings, message_id)
        owner_replies = [
            item
            for item in replies
            if _is_subject(
                item["sender"], f"person:{mailbox.owner['id']}-owner"
            )
        ]
        other_replies = [
            item
            for item in replies
            if not _is_subject(
                item["sender"], f"person:{mailbox.owner['id']}-owner"
            )
        ]
        quoted_speakers = []
        for item in replies:
            if item.get("quoted_speaker"):
                quoted_speakers.append(
                    {
                        "document": item["document"],
                        "outer_sender": item["sender"],
                        "quoted_speaker": item["quoted_speaker"],
                    }
                )
        requests.append(
            {
                "canonical": entry["canonical"],
                "copies": entry["copies"],
                "copy_count": entry["copy_count"],
                "document": view["document"],
                "message_id": message_id,
                "date": metadata.get("date"),
                "topic": metadata.get("topic"),
                "sender": view["sender"],
                "quoted_speaker": view["quoted_speaker"],
                "delivered": bool(owner_replies),
                "delivery_documents": [item["document"] for item in owner_replies],
                "answered_by_other": bool(other_replies),
                "quoted_speakers": quoted_speakers,
                "text": view["text"],
            }
        )
    requests.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    return {
        "kind": "asked-me",
        "requests": requests,
        "count": len(requests),
        "delivered": sum(1 for item in requests if item["delivered"]),
        "duplicate_copies": sum(item["copy_count"] - 1 for item in requests),
    }


def _question_promised(scenario, mailbox, rulings, question, *, owner_speaks: bool):
    task = question["task"]
    owner_subject = f"person:{mailbox.owner['id']}-owner"
    if owner_speaks:
        reply = mailbox.select(
            {
                "from_addr": mailbox.owner["address"],
                "intent": "promise",
                "list": "false",
            }
        )
    else:
        reply = mailbox.select(
            {
                "to_addr": mailbox.owner["address"],
                "intent": "promise",
                "list": "false",
            }
        )
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    promises = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        if owner_speaks:
            if not _is_subject(view["sender"], owner_subject):
                continue
            if not _is_subject(view["recipient"], task["person"]):
                continue
            counterpart = view["recipient"]
        else:
            if not _is_subject(view["sender"], task["person"]):
                continue
            if not _is_subject(view["recipient"], owner_subject):
                continue
            counterpart = view["sender"]
        message_id = metadata.get("message_id")
        replies = _resolve_reply(scenario, mailbox, rulings, message_id)
        expected_sender = owner_subject if owner_speaks else task["person"]
        delivered_replies = [
            item for item in replies if _is_subject(item["sender"], expected_sender)
        ]
        promises.append(
            {
                "canonical": entry["canonical"],
                "copies": entry["copies"],
                "copy_count": entry["copy_count"],
                "document": view["document"],
                "message_id": message_id,
                "date": metadata.get("date"),
                "topic": metadata.get("topic"),
                "sender": view["sender"],
                "recipient": counterpart,
                "delivered": bool(delivered_replies),
                "delivery_documents": [
                    item["document"] for item in delivered_replies
                ],
                "text": view["text"],
            }
        )
    promises.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    kind = "i-promised" if owner_speaks else "they-promised"
    return {
        "kind": kind,
        "promises": promises,
        "count": len(promises),
        "delivered": sum(1 for item in promises if item["delivered"]),
        "subjects": sorted(
            {
                item["sender"]["subjects"][0]
                for item in promises
                if item["sender"].get("status") == "unique"
            }
        ),
    }


def _question_catch_up(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select({"thread": task["thread"]})
    grouping = mailbox.groups({"thread": task["thread"]}, "message_id")
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    unique = _dedupe_docs(views)
    messages = []
    for entry in unique:
        view = entry["view"]
        metadata = view["metadata"]
        messages.append(
            {
                "canonical": entry["canonical"],
                "copies": entry["copies"],
                "copy_count": entry["copy_count"],
                "document": view["document"],
                "date": metadata.get("date"),
                "subject": metadata.get("subject"),
                "intent": metadata.get("intent"),
                "sender": view["sender"],
                "quoted_speaker": view["quoted_speaker"],
                "text": view["text"],
            }
        )
    messages.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    subjects = {item["subject"] for item in messages}
    return {
        "kind": "catch-up",
        "thread": task["thread"],
        "documents": len(reply["ids"]),
        "message_id_groups": grouping.get("counts"),
        "unique_messages": len(messages),
        "duplicate_copies": len(reply["ids"]) - len(messages),
        "subject_changed": len(subjects) > 1,
        "quoted_speakers": [
            {
                "document": item["document"],
                "outer_sender": item["sender"],
                "quoted_speaker": item["quoted_speaker"],
            }
            for item in messages
            if item.get("quoted_speaker")
        ],
        "messages": messages,
    }


def _question_decision(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select({"topic": task["topic"]})
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    decisions = []
    proposals = []
    reversals = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        item = {
            "canonical": entry["canonical"],
            "document": view["document"],
            "date": metadata.get("date"),
            "intent": metadata.get("intent"),
            "sender": view["sender"],
            "text": view["text"],
        }
        if metadata.get("intent") == "decision":
            decisions.append(item)
        elif metadata.get("intent") == "proposal":
            proposals.append(item)
        elif metadata.get("intent") == "reversal":
            reversals.append(item)
    decisions.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    proposals.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    reversals.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    final = "reversed" if reversals and (
        not decisions or (reversals[-1]["date"] or "") >= (decisions[-1]["date"] or "")
    ) else ("decided" if decisions else "none")
    return {
        "kind": "decision",
        "topic": task["topic"],
        "decisions": decisions,
        "proposals": proposals,
        "reversals": reversals,
        "final": final,
    }


def _question_find(scenario, mailbox, rulings, question):
    task = question["task"]
    term_hits = {}
    term_views = {}
    for term in task["terms"]:
        reply = mailbox.select(contains=term)
        term_hits[term] = list(reply["ids"])
        for document in reply["ids"]:
            if document not in term_views:
                term_views[document] = _doc_view(
                    scenario, mailbox, rulings, document
                )
    common = None
    for term in task["terms"]:
        ids = set(term_hits[term])
        common = ids if common is None else common & ids
    matched_ids = sorted(common or set())
    matches = []
    for document in matched_ids:
        view = term_views[document]
        metadata = view["metadata"]
        matches.append(
            {
                "document": document,
                "message_id": metadata.get("message_id"),
                "date": metadata.get("date"),
                "subject": metadata.get("subject"),
                "sender": view["sender"],
                "text": view["text"],
                "quoted_speaker": view["quoted_speaker"],
            }
        )
    return {
        "kind": "find",
        "terms": task["terms"],
        "term_hits": term_hits,
        "matched_ids": matched_ids,
        "matches": matches,
    }


def _question_window(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select({"date": task["date"]})
    grouping = mailbox.groups({"date": task["date"]}, "folder")
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    owner_subject = f"person:{mailbox.owner['id']}-owner"
    messages = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        direction = (
            "sent" if _is_subject(view["sender"], owner_subject) else "received"
        )
        messages.append(
            {
                "canonical": entry["canonical"],
                "document": view["document"],
                "date": metadata.get("date"),
                "date_utc": metadata.get("date_utc"),
                "folder": metadata.get("folder"),
                "direction": direction,
                "sender": view["sender"],
                "recipient": view["recipient"],
                "quoted_date": metadata.get("quoted_date"),
                "quoted_speaker": view["quoted_speaker"],
                "subject": metadata.get("subject"),
                "text": view["text"],
            }
        )
    messages.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    return {
        "kind": "window",
        "date": task["date"],
        "documents": len(reply["ids"]),
        "folders": grouping.get("counts"),
        "sent": sum(1 for item in messages if item["direction"] == "sent"),
        "received": sum(1 for item in messages if item["direction"] == "received"),
        "older_quoted": [
            {
                "document": item["document"],
                "date": item["date"],
                "quoted_date": item["quoted_date"],
                "quoted_speaker": item["quoted_speaker"],
            }
            for item in messages
            if item["quoted_date"] and item["quoted_date"] != task["date"]
        ],
        "messages": messages,
    }


def _question_people(scenario, mailbox, rulings, question):
    task = question["task"]
    owner_subject = f"person:{mailbox.owner['id']}-owner"
    owner_addr = mailbox.owner["address"]
    exclude = task["exclude_lists"]
    fields = {"list": "false"} if exclude else {}
    reply = mailbox.select(fields)
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    counts = {}
    unresolved = {}
    seen_messages = set()
    for view in views:
        metadata = view["metadata"]
        message_key = metadata.get("message_id") or view["document"]
        if message_key in seen_messages:
            continue
        seen_messages.add(message_key)
        from_addr = metadata.get("from_addr")
        to_addr = metadata.get("to_addr")
        if from_addr == owner_addr and to_addr and to_addr != owner_addr:
            counterpart = to_addr
        elif to_addr == owner_addr and from_addr and from_addr != owner_addr:
            counterpart = from_addr
        else:
            continue
        resolution = _resolve_alias(rulings, counterpart)
        if (
            resolution["status"] == "unique"
            and resolution["subjects"][0] != owner_subject
        ):
            subject = resolution["subjects"][0]
            counts[subject] = counts.get(subject, 0) + 1
        else:
            unresolved[counterpart] = unresolved.get(counterpart, 0) + 1
    list_groups = mailbox.groups({"list": "true"}, "from_addr")
    ranked = sorted(counts.items(), key=lambda item: (-item[1], item[0]))
    return {
        "kind": "people",
        "exclude_lists": exclude,
        "documents": len(reply["ids"]),
        "ranked": [[subject, amount] for subject, amount in ranked],
        "list_groups": list_groups.get("counts"),
        "unresolved": [
            [value, amount] for value, amount in sorted(unresolved.items())
        ],
    }


def _question_open_loops(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select(
        {"to_addr": mailbox.owner["address"], "intent": "request", "list": "false"}
    )
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    owner_subject = f"person:{mailbox.owner['id']}-owner"
    requests = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        if "person" in task and not _is_subject(view["sender"], task["person"]):
            continue
        message_id = metadata.get("message_id")
        replies = _resolve_reply(scenario, mailbox, rulings, message_id)
        owner_replies = [
            item for item in replies if _is_subject(item["sender"], owner_subject)
        ]
        other_replies = [
            item for item in replies if not _is_subject(item["sender"], owner_subject)
        ]
        requests.append(
            {
                "canonical": entry["canonical"],
                "document": view["document"],
                "message_id": message_id,
                "date": metadata.get("date"),
                "topic": metadata.get("topic"),
                "sender": view["sender"],
                "answered_by_owner": bool(owner_replies),
                "answered_by_other": bool(other_replies),
                "open": not owner_replies,
                "text": view["text"],
            }
        )
    requests.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    open_items = [item for item in requests if item["open"]]
    return {
        "kind": "open-loops",
        "requests": requests,
        "open": open_items,
        "open_count": len(open_items),
    }


def _question_numbers(scenario, mailbox, rulings, question):
    task = question["task"]
    figure = task["figure"]
    actual = mailbox.select({"basis": "actual"}, contains=figure)
    forecast = mailbox.select({"basis": "forecast"}, contains=figure)
    actual_views = [
        _doc_view(scenario, mailbox, rulings, document) for document in actual["ids"]
    ]
    occurrences = []
    for entry in _dedupe_docs(actual_views):
        view = entry["view"]
        metadata = view["metadata"]
        occurrences.append(
            {
                "canonical": entry["canonical"],
                "copies": entry["copies"],
                "copy_count": entry["copy_count"],
                "document": view["document"],
                "date": metadata.get("date"),
                "sender": view["sender"],
                "basis": metadata.get("basis"),
                "figure": metadata.get("figure"),
                "text": view["text"],
            }
        )
    forecast_views = [
        _doc_view(scenario, mailbox, rulings, document)
        for document in forecast["ids"]
    ]
    forecasts = [
        {
            "canonical": entry["canonical"],
            "document": entry["view"]["document"],
            "date": entry["view"]["metadata"].get("date"),
            "sender": entry["view"]["sender"],
            "basis": entry["view"]["metadata"].get("basis"),
        }
        for entry in _dedupe_docs(forecast_views)
    ]
    return {
        "kind": "numbers",
        "figure": figure,
        "matched_actual": len(actual["ids"]),
        "occurrences": occurrences,
        "count": len(occurrences),
        "copies": sum(item["copy_count"] for item in occurrences),
        "forecasts": forecasts,
    }


def _question_absence(scenario, mailbox, rulings, question):
    task = question["task"]
    action = task["action"]
    acts = mailbox.select({"intent": "act"}, contains=action)
    mentions = mailbox.select({"intent": "mention"}, contains=action)
    act_views = [
        _doc_view(scenario, mailbox, rulings, document) for document in acts["ids"]
    ]
    person_acts = []
    other_acts = []
    for entry in _dedupe_docs(act_views):
        view = entry["view"]
        if _is_subject(view["sender"], task["person"]):
            person_acts.append(
                {
                    "document": view["document"],
                    "date": view["metadata"].get("date"),
                    "text": view["text"],
                }
            )
        else:
            other_acts.append(
                {
                    "document": view["document"],
                    "sender": view["sender"],
                    "date": view["metadata"].get("date"),
                }
            )
    mention_views = [
        _doc_view(scenario, mailbox, rulings, document)
        for document in mentions["ids"]
    ]
    person_mentions = []
    for entry in _dedupe_docs(mention_views):
        view = entry["view"]
        if _is_subject(view["sender"], task["person"]):
            person_mentions.append(
                {
                    "document": view["document"],
                    "date": view["metadata"].get("date"),
                    "text": view["text"],
                }
            )
    return {
        "kind": "absence",
        "person": task["person"],
        "action": action,
        "searched_acts": acts["total"],
        "person_acts": person_acts,
        "other_acts": other_acts,
        "status": "searched_not_found" if not person_acts else "found",
        "mentions": person_mentions,
    }


def _question_schedule(scenario, mailbox, rulings, question):
    task = question["task"]
    reply = mailbox.select({"event": task["event"]})
    grouping = mailbox.groups({"event": task["event"]}, "state")
    views = [_doc_view(scenario, mailbox, rulings, document) for document in reply["ids"]]
    events = []
    for entry in _dedupe_docs(views):
        view = entry["view"]
        metadata = view["metadata"]
        attendees = [
            item for item in (metadata.get("attendees") or "").split(",") if item
        ]
        events.append(
            {
                "canonical": entry["canonical"],
                "document": view["document"],
                "date": metadata.get("date"),
                "state": metadata.get("state"),
                "time": metadata.get("time"),
                "place": metadata.get("place"),
                "attendees": attendees,
                "sender": view["sender"],
                "text": view["text"],
            }
        )
    events.sort(key=lambda item: (item["date"] or "", item["canonical"]))
    scheduled = [
        item for item in events if item["state"] in ("proposal", "moved", "confirmed")
    ]
    cancelled = [item for item in events if item["state"] == "cancelled"]
    attendance = [item for item in events if item["state"] == "attendance"]
    current = scheduled[-1] if scheduled else None
    old = scheduled[:-1]
    invited = current["attendees"] if current else []
    attended = sorted(
        {
            attendee
            for item in attendance
            for attendee in item["attendees"]
        }
    )
    return {
        "kind": "schedule",
        "event": task["event"],
        "state_groups": grouping.get("counts"),
        "events": events,
        "current": current,
        "old_times": [
            {
                "document": item["document"],
                "date": item["date"],
                "time": item["time"],
                "place": item["place"],
                "state": item["state"],
            }
            for item in old
        ],
        "cancelled": [
            {"document": item["document"], "date": item["date"]}
            for item in cancelled
        ],
        "invited": invited,
        "attended": attended,
        "attendance_from_invitation": bool(
            attended and attended == invited
        ),
    }


_DISPATCH = {
    "asked-me": _question_asked_me,
    "i-promised": lambda s, m, r, q: _question_promised(
        s, m, r, q, owner_speaks=True
    ),
    "they-promised": lambda s, m, r, q: _question_promised(
        s, m, r, q, owner_speaks=False
    ),
    "catch-up": _question_catch_up,
    "decision": _question_decision,
    "find": _question_find,
    "window": _question_window,
    "people": _question_people,
    "open-loops": _question_open_loops,
    "numbers": _question_numbers,
    "absence": _question_absence,
    "schedule": _question_schedule,
}


def _summarize_answer(answer: dict | None) -> dict:
    if not answer:
        return {}
    kind = answer.get("kind")
    if kind == "asked-me":
        return {
            "count": answer["count"],
            "delivered": answer["delivered"],
            "duplicate_copies": answer["duplicate_copies"],
        }
    if kind in ("i-promised", "they-promised"):
        return {
            "count": answer["count"],
            "delivered": answer["delivered"],
            "subject_count": len(answer["subjects"]),
        }
    if kind == "catch-up":
        return {
            "documents": answer["documents"],
            "unique_messages": answer["unique_messages"],
            "duplicate_copies": answer["duplicate_copies"],
            "subject_changed": answer["subject_changed"],
            "quoted_speakers": len(answer["quoted_speakers"]),
        }
    if kind == "decision":
        return {
            "decisions": len(answer["decisions"]),
            "proposals": len(answer["proposals"]),
            "reversals": len(answer["reversals"]),
            "final": answer["final"],
        }
    if kind == "find":
        return {
            "terms": len(answer["terms"]),
            "term_hit_counts": {
                term: len(ids) for term, ids in answer["term_hits"].items()
            },
            "matched": len(answer["matched_ids"]),
        }
    if kind == "window":
        return {
            "documents": answer["documents"],
            "sent": answer["sent"],
            "received": answer["received"],
            "older_quoted": len(answer["older_quoted"]),
        }
    if kind == "people":
        return {
            "ranked_count": len(answer["ranked"]),
            "top_count": answer["ranked"][0][1] if answer["ranked"] else 0,
            "list_groups": len(answer["list_groups"] or []),
            "unresolved": len(answer["unresolved"]),
        }
    if kind == "open-loops":
        return {
            "requests": len(answer["requests"]),
            "open": answer["open_count"],
        }
    if kind == "numbers":
        return {
            "matched_actual": answer["matched_actual"],
            "occurrences": answer["count"],
            "copies": answer["copies"],
            "forecasts": len(answer["forecasts"]),
        }
    if kind == "absence":
        return {
            "searched_acts": answer["searched_acts"],
            "person_acts": len(answer["person_acts"]),
            "other_acts": len(answer["other_acts"]),
            "status": answer["status"],
            "mentions": len(answer["mentions"]),
        }
    if kind == "schedule":
        return {
            "states": len(answer["state_groups"] or []),
            "events": len(answer["events"]),
            "old_times": len(answer["old_times"]),
            "cancelled": len(answer["cancelled"]),
            "invited": len(answer["invited"]),
            "attended": len(answer["attended"]),
            "attendance_from_invitation": answer["attendance_from_invitation"],
        }
    return {}


def _empty_tally_bucket() -> dict:
    return {
        "total": 0,
        "right": 0,
        "partial": 0,
        "wrong": 0,
        "unjudged": 0,
        "never_finished": 0,
        "calls": 0,
        "faults": 0,
        "elapsed_s": 0.0,
    }


def _add_bucket(bucket: dict, record: dict) -> None:
    bucket["total"] += 1
    bucket[record["verdict"]] += 1
    bucket["calls"] += record["calls"]
    bucket["faults"] += record["faults"]
    bucket["elapsed_s"] = round(bucket["elapsed_s"] + record["elapsed_s"], 6)


def _tally(question_records: list[dict], scores: dict) -> dict:
    by_owner = {}
    by_kind = {}
    overall = _empty_tally_bucket()
    unfinished = []
    output_questions = []
    bindings = {"bound": 0, "unbound": 0, "mismatched": 0}
    for record in question_records:
        owner = record["owner"]
        kind = record["kind"]
        key = (owner, record["number"])
        answer_digest = record.get("answer_sha256")
        binding = None
        if record["status"] != "ok":
            verdict = "never_finished"
            reason = record["reason"] or "candidate command failed"
        elif key not in scores:
            verdict = "unjudged"
            reason = "missing score"
        else:
            score = scores[key]
            verdict = score["verdict"]
            reason = None
            if score["answer_sha256"] is None:
                binding = "unbound"
                verdict = "unjudged"
                reason = "score not bound to this answer"
            elif score["answer_sha256"] != answer_digest:
                binding = "mismatched"
                verdict = "unjudged"
                reason = "score judged a different answer"
            else:
                binding = "bound"
            if verdict == "unjudged" and reason is None:
                reason = "judged unjudged"
        if binding is not None:
            bindings[binding] += 1
        entry = {
            "owner": owner,
            "number": record["number"],
            "kind": kind,
            "status": record["status"],
            "computed_by": "evaluator",
            "answer_sha256": answer_digest,
            "score_binding": binding,
            "verdict": verdict,
            "calls": record["calls"],
            "faults": record["faults"],
            "elapsed_s": record["elapsed_s"],
            "reason": reason,
            "summary": record.get("summary", {}),
        }
        output_questions.append(entry)
        owner_bucket = by_owner.setdefault(owner, _empty_tally_bucket())
        kind_bucket = by_kind.setdefault(kind, _empty_tally_bucket())
        _add_bucket(owner_bucket, entry)
        _add_bucket(kind_bucket, entry)
        _add_bucket(overall, entry)
        if verdict in ("never_finished", "unjudged"):
            unfinished.append(
                {
                    "owner": owner,
                    "number": record["number"],
                    "kind": kind,
                    "verdict": verdict,
                    "reason": reason,
                }
            )
    return {
        "by_owner": {owner: by_owner[owner] for owner in sorted(by_owner)},
        "by_kind": {kind: by_kind[kind] for kind in KINDS if kind in by_kind},
        "overall": overall,
        "unfinished": unfinished,
        "score_binding": bindings,
        "questions": output_questions,
    }


def _execute(
    binary,
    contract: dict,
    rulings: dict,
    scores: dict,
    work: Path,
    command,
    charge,
    write_raw,
    command_timeout,
):
    scenario = _Scenario(
        binary, work, command, charge, write_raw, command_timeout
    )
    mailboxes = {}
    for owner_id in sorted(contract["owners"]):
        owner = contract["owners"][owner_id]
        mailbox = _Mailbox(
            scenario,
            owner,
            work / "mailboxes" / owner_id,
            work / "pins" / f"{owner_id}.json",
        )
        mailbox.build()
        mailboxes[owner_id] = mailbox

    # Questions are evaluated with no access to the score file or its notes.
    records = []
    observations = []
    for owner_id in sorted(contract["owners"]):
        owner = contract["owners"][owner_id]
        mailbox = mailboxes[owner_id]
        for question in owner["questions"]:
            scenario.start_question()
            started = time.monotonic()
            status = "ok"
            reason = None
            answer = None
            try:
                answer = _DISPATCH[question["kind"]](
                    scenario, mailbox, rulings, question
                )
                # Reopen the first cited document through the public check
                # command; a failed check is recorded as a fault.
                documents = _answer_documents(question["kind"], answer)
                if documents:
                    document = documents[0]
                    view = _doc_view(scenario, mailbox, rulings, document)
                    mailbox.verify_quote(document, view)
            except _CandidateFault as fault:
                status = "never finished"
                reason = str(fault)
            elapsed = round(time.monotonic() - started, 6)
            calls, faults = scenario.end_question()
            summary = _summarize_answer(answer) if status == "ok" else {}
            record = {
                "owner": owner_id,
                "number": question["number"],
                "kind": question["kind"],
                "status": status,
                "reason": reason,
                "calls": calls,
                "faults": faults,
                "elapsed_s": elapsed,
                "summary": summary,
                "answer_sha256": _answer_sha256(answer) if status == "ok" else None,
            }
            records.append(record)
            observations.append(
                {
                    "owner": owner_id,
                    "number": question["number"],
                    "kind": question["kind"],
                    "question": question["question"],
                    "task": question["task"],
                    "status": status,
                    "reason": reason,
                    "calls": calls,
                    "faults": faults,
                    "elapsed_s": elapsed,
                    "computed_by": "evaluator",
                    "answer_sha256": record["answer_sha256"],
                    "answer": answer,
                }
            )

    tally = _tally(records, scores)
    detailed = {
        "case": "mail",
        "owners": sorted(contract["owners"]),
        "kinds": list(KINDS),
        "pins": {owner_id: mailbox.pin for owner_id, mailbox in mailboxes.items()},
        "mailboxes": {
            owner_id: {
                "pin": mailbox.pin,
                "documents": len(mailbox.map_by_id),
                "describe": mailbox.describe,
                "map": mailbox.map,
            }
            for owner_id, mailbox in mailboxes.items()
        },
        "rulings": {
            "computed_by": "evaluator",
            "active": rulings["active"],
            "superseded": rulings["superseded"],
            "entities": rulings["entities"],
            "kinds": rulings["kinds"],
            "alias_map": rulings["alias_map"],
            "speaker_map": rulings["speaker_map"],
        },
        "questions": observations,
        "tally": tally,
    }
    return detailed


def _answer_documents(kind: str, answer: dict) -> list[str]:
    if kind == "asked-me":
        return [item["document"] for item in answer["requests"]]
    if kind in ("i-promised", "they-promised"):
        return [item["document"] for item in answer["promises"]]
    if kind == "catch-up":
        return [item["document"] for item in answer["messages"]]
    if kind == "decision":
        return [
            item["document"]
            for item in [*answer["decisions"], *answer["reversals"]]
        ]
    if kind == "find":
        return list(answer["matched_ids"])
    if kind == "window":
        return [item["document"] for item in answer["messages"]]
    if kind == "open-loops":
        return [item["document"] for item in answer["requests"]]
    if kind == "numbers":
        return [item["document"] for item in answer["occurrences"]]
    if kind == "absence":
        return [
            item["document"]
            for item in [*answer["person_acts"], *answer["mentions"]]
        ]
    if kind == "schedule":
        return [item["document"] for item in answer["events"]]
    return []


def _redacted(detailed: dict) -> dict:
    tally = detailed["tally"]
    return {
        "case": "mail",
        "owners": len(detailed["owners"]),
        "kinds": len(detailed["kinds"]),
        "pins": {
            owner: value.get("revision")
            for owner, value in detailed["pins"].items()
        },
        "mailboxes": {
            owner: {
                "documents": info["documents"],
                "corpus": info["describe"].get("corpus"),
                "missing_media": info["describe"].get("missing_media"),
            }
            for owner, info in detailed["mailboxes"].items()
        },
        "rulings": {
            "computed_by": detailed["rulings"]["computed_by"],
            "active": sum(len(items) for items in detailed["rulings"]["active"].values()),
            "superseded": len(detailed["rulings"]["superseded"]),
            "entities": len(detailed["rulings"]["entities"]),
            "alias_count": len(detailed["rulings"]["alias_map"]),
            "speaker_count": len(detailed["rulings"]["speaker_map"]),
        },
        "tallies": {
            "by_owner": tally["by_owner"],
            "by_kind": tally["by_kind"],
            "overall": tally["overall"],
            "unfinished": tally["unfinished"],
            "score_binding": tally["score_binding"],
        },
        "questions": tally["questions"],
    }


def run_case(
    binary,
    *,
    contract,
    rulings,
    scores,
    work,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
    command_timeout=60.0,
) -> dict:
    """Run the synthetic three-owner mailbox case against ``binary``.

    ``contract``, ``rulings`` and ``scores`` are explicit input paths.  ``work``
    must be a new or empty directory; all roots, pins and verify statements live
    beneath it.  ``command``, ``charge`` and ``write_raw`` default to local
    subprocess execution and no-ops; a trial scenario passes the context's
    methods instead.  ``command_timeout`` bounds each candidate command in
    seconds.  ``detailed`` returns raw observations for the explicit
    scenario CLI and tests; otherwise the result is redacted and detailed
    observations are written through ``write_raw`` when supplied.
    """
    timeout = _command_timeout(command_timeout)
    if not Path(binary).is_file():
        raise MailError("candidate binary is missing")
    if not os.access(binary, os.X_OK):
        raise MailError("candidate binary is not executable")
    contract_value, contract_path = _load_json(contract, "contract")
    contract_data = _validate_contract(contract_value, contract_path)
    rulings_value, rulings_path = _load_json(rulings, "rulings")
    rulings_data = _validate_rulings(rulings_value, rulings_path)
    _validate_speaker_rulings(rulings_data, contract_data)
    score_data = _load_scores(scores, contract_data["owners"])
    work_path = Path(work)
    if work_path.exists():
        if not work_path.is_dir() or any(work_path.iterdir()):
            raise MailError("work directory must be new or empty")
    else:
        work_path.mkdir(parents=True)
    local = _LocalCommand(work_path)
    detailed_obs = _execute(
        binary,
        contract_data,
        rulings_data,
        score_data,
        work_path,
        command or local,
        charge,
        write_raw,
        timeout,
    )
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(detailed_obs, ensure_ascii=False, sort_keys=True, indent=2)
            + "\n",
        )
    if detailed:
        return detailed_obs
    return _redacted(detailed_obs)


def run(ctx):
    """Trial scenario entry point using only the context's public surface."""
    for required in ("contract", "rulings", "scores"):
        if required not in ctx.assets:
            raise MailError(f"missing asset: {required}")
    contract_value, contract_path = _load_json(ctx.assets["contract"], "contract")
    contract = _validate_contract(contract_value, contract_path)
    for owner_id, owner in contract["owners"].items():
        for logical, key in (
            (f"source-{owner_id}", "source"),
            (f"recipe-{owner_id}", "recipe"),
            (f"questions-{owner_id}", "questions_path"),
        ):
            if logical not in ctx.assets:
                raise MailError(f"missing asset: {logical}")
            if Path(ctx.assets[logical]).resolve() != owner[key]:
                raise MailError(f"asset path mismatch: {logical}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise MailError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        contract=ctx.assets["contract"],
        rulings=ctx.assets["rulings"],
        scores=ctx.assets["scores"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="run the synthetic mailbox scenario")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--contract", required=True)
    run_parser.add_argument("--rulings", required=True)
    run_parser.add_argument("--scores", required=True)
    run_parser.add_argument("--work", required=True)
    run_parser.add_argument("--command-timeout", type=float, default=60.0)
    args = parser.parse_args(argv)
    try:
        result = run_case(
            args.binary,
            contract=args.contract,
            rulings=args.rulings,
            scores=args.scores,
            work=args.work,
            detailed=True,
            command_timeout=args.command_timeout,
        )
    except TrialError as error:
        print(f"mail: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
