"""Offline SEP reading replay and fresh unseen extraction scenario.

This module is a scenario owner for :mod:`trials`.  It keeps two readings
separate:

* **Frozen reading replay** reads one explicit frozen reading artifact
  (``ceek-sep-reading/1``).  It validates the artifact's entries, regions,
  claims, holders and rejection links, counts them, and -- when a tour is
  supplied -- builds a candidate root from the frozen reading and traces every
  tour sentence through the public candidate commands ``build``, ``claims``,
  ``ask --query``, ``groups`` and ``read``.  The live ``claims`` projection is
  the source of holders and exact citations.  A wrong holder or altered token
  is reported as a named tour fault; a stale revision or missing relationship
  is refused before a result is returned.
* **Fresh unseen extraction** builds a separate candidate root from an
  explicit JSONL source and a recipe declaring claim types and a ref relation
  to an entity type.  It answers with the public ``ask --query`` command,
  reopens each claim citation with ``read``, and refuses unresolved holder
  relations by name.  The fresh root, source digest and pin stay separate from
  the frozen reading.

A frozen replay with no tour and no pin counts the artifact in Python only.
Its result says ``candidate: "never_ran"`` and ``counts_computed_by:
"evaluator"``; only ``candidate_counts`` from a replay with ``candidate:
"ran"`` are the candidate's.  The registered 178,002 claims, 1,769 entries, 21
regions and 3,064 rejection links are credited to the candidate only from
``candidate_counts`` assembled from candidate command replies, and a wrapped
candidate that disagrees on a count or a holder is refused or flagged.

Every candidate command runs under an explicit per-command limit.  The
``--command-timeout`` option (default 60 s) applies to ``replay``, ``fresh``,
``run`` and ``scale``; under ``trials.py`` the trial's remaining ``wall_s``
caps it further.  A command killed at its limit is a candidate failure naming
the command and the limit, never a pass.

Opt-in scale timing (outside the gate)
--------------------------------------

On 2026-12-23, ``python3 quality/rewrite/sep.py scale --binary
rewrite/target/debug/ceek --frozen LARGE --work WORK --command-timeout 300``
timed the public candidate commands on the 178,002-claim synthetic reading
written by ``test_sep._large_frozen``.  The binary's SHA-256 was
``84a4b32f1b1dbe388b2cf8463ce5a3269591e9e3736ddbecd8c27d34b045345e``.  Its
``pin.json`` pinned revision
``64e978ea8f439b4332cfb06977f528115e8e3804698c367a4634e405d4df63f4``.  The
commands were:

* ``ceek --root WORK/root build WORK/frozen-recipe.json WORK/frozen-source.jsonl``
* ``ceek --root WORK/root ask --query '{"target_type": "view", "aggregate": "none"}' --at WORK/pin.json --limit 1``
* ``ceek --root WORK/root ask --query '{"target_type": "rejection", "aggregate": "none"}' --at WORK/pin.json --limit 1``
* ``ceek --root WORK/root groups --field kind=entry --by entry --limit 1``
* ``ceek --root WORK/root groups --field kind=entry --by region --limit 1``
* ``ceek --root WORK/root claims --at WORK/pin.json``

| Candidate command | Result | Seconds |
| --- | --- | --- |
| ``build`` | finished | 161.095408 |
| ``ask --query`` view | finished, total 178002 | 64.657958 |
| ``ask --query`` rejection | finished, total 3064 | 65.301155 |
| ``groups --by entry`` | finished, 1769 groups | 64.713676 |
| ``groups --by region`` | finished, 21 groups | 64.914170 |
| ``claims`` | blocker: killed at the 300 s limit | 300.012836 |

The ``claims`` step did not finish: it is routed as a blocker naming the
candidate command ``claims`` and that it ran 300.012836 s, so the full
``claims`` projection at the registered scale remains unjudged.  The other
five steps finished inside the 300 s limit and returned the registered counts.

Expected case answers and tour tokens belong in evaluation code, never in this
module.  The frozen reading artifact, the tour file and the fresh source and
recipe are explicit input paths.

Run from the repository root with explicit paths::

    python3 quality/rewrite/sep.py run \\
        --binary rewrite/target/debug/ceek \\
        --frozen /tmp/case/frozen-reading.json \\
        --tour /tmp/case/tour.tsv \\
        --fresh-source /tmp/case/unseen.jsonl \\
        --fresh-recipe /tmp/case/fresh-recipe.json \\
        --work /tmp/case/work

The same module also has ``replay`` and ``fresh`` subcommands for one side at
a time, and the opt-in ``scale`` subcommand for timing.  When called as a
trial scenario, ``run(ctx)`` writes the detailed observations to the private
raw directory and returns only counts, pins, digests and fault kinds so raw
sentences, quotes, holders and identifiers do not enter the redacted summary.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import re
import subprocess
import sys
import time
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError

FROZEN_FORMAT = "ceek-sep-reading/1"
ALL_LIMIT = 1_000_000
_SHA256 = re.compile(r"[0-9a-f]{64}")


class SepError(TrialError):
    """A scenario input, candidate command or check did not hold."""


def _command_timeout_value(value, label: str = "command timeout") -> float:
    if (
        isinstance(value, bool)
        or not isinstance(value, (int, float))
        or not math.isfinite(value)
        or value <= 0
    ):
        raise SepError(f"{label} must be a positive finite number")
    return float(value)


def _seconds_text(value: float) -> str:
    return f"{value:g}"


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

    def __call__(self, argv, *, cwd=None, env=None, timeout=None, check=True):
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
            raise SepError("candidate command timed out") from None
        except OSError as error:
            raise SepError(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise SepError(f"candidate command exited with code {result.returncode}")
        return result


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    return _sha256_bytes(path.read_bytes())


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
        raise SepError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise SepError(f"cannot read {label} input") from None
    try:
        parsed = json.loads(
            text,
            object_pairs_hook=_reject_duplicates,
            parse_constant=_reject_constant,
        )
    except (ValueError, RecursionError):
        raise SepError(f"{label} input is not valid JSON") from None
    if not isinstance(parsed, dict):
        raise SepError(f"{label} input must contain an object")
    return parsed, path.resolve()


def _input_path(value, label: str) -> Path:
    path = Path(value)
    if not path.is_file():
        raise SepError(f"missing {label} input")
    return path.resolve()


def _text(value, label: str) -> str:
    if type(value) is not str or not value.strip():
        raise SepError(f"{label} must be a nonempty string")
    return value


def _identifier(value, label: str) -> str:
    if type(value) is str and value.strip():
        return value
    if type(value) is int:
        return str(value)
    raise SepError(f"{label} must be a nonempty string or integer")


def _pin(value, label: str) -> dict:
    if not isinstance(value, dict):
        raise SepError(f"{label} must be an object")
    if set(value) != {"version", "corpus", "revision"}:
        raise SepError(f"{label} must carry version, corpus and revision")
    version = value.get("version")
    if type(version) is not int or version != 1:
        raise SepError(f"{label} version must be 1")
    corpus = _text(value.get("corpus"), f"{label} corpus")
    revision = _text(value.get("revision"), f"{label} revision")
    if not _SHA256.fullmatch(revision):
        raise SepError(f"{label} revision must be 64 lowercase hexadecimal digits")
    return {"version": version, "corpus": corpus, "revision": revision}


def _validate_frozen(value: dict) -> dict:
    """Validate one ``ceek-sep-reading/1`` artifact and count its records."""
    fmt = _text(value.get("format"), "frozen format")
    if fmt != FROZEN_FORMAT:
        raise SepError(f"unsupported frozen reading format {fmt}")
    corpus = _text(value.get("corpus"), "frozen corpus")

    raw_entries = value.get("entries")
    if not isinstance(raw_entries, list) or not raw_entries:
        raise SepError("frozen reading entries must be a nonempty list")
    entries: list[dict] = []
    entry_ids: set[str] = set()
    for position, raw in enumerate(raw_entries, 1):
        if not isinstance(raw, dict):
            raise SepError(f"frozen entry {position} is not an object")
        ident = _identifier(raw.get("id"), f"frozen entry {position} id")
        if ident in entry_ids:
            raise SepError(f"frozen reading repeats entry id {ident}")
        entry_ids.add(ident)
        title = _text(raw.get("title"), f"frozen entry {ident} title")
        region = _identifier(raw.get("region"), f"frozen entry {ident} region")
        entries.append({"id": ident, "title": title, "region": region})

    raw_regions = value.get("regions")
    if not isinstance(raw_regions, list) or not raw_regions:
        raise SepError("frozen reading regions must be a nonempty list")
    regions: list[dict] = []
    region_ids: set[str] = set()
    for position, raw in enumerate(raw_regions, 1):
        if not isinstance(raw, dict):
            raise SepError(f"frozen region {position} is not an object")
        ident = _identifier(raw.get("id"), f"frozen region {position} id")
        if ident in region_ids:
            raise SepError(f"frozen reading repeats region id {ident}")
        region_ids.add(ident)
        name = _text(raw.get("name"), f"frozen region {ident} name")
        region_entries = None
        if "entries" in raw:
            if not isinstance(raw["entries"], list):
                raise SepError(f"frozen region {ident} entries must be a list")
            region_entries = [
                _identifier(item, f"frozen region {ident} entry")
                for item in raw["entries"]
            ]
        regions.append({"id": ident, "name": name, "entries": region_entries})

    for region in regions:
        if region["entries"] is None:
            continue
        for ident in region["entries"]:
            if ident not in entry_ids:
                raise SepError(
                    f"missing relationship: region {region['id']} names missing entry {ident}"
                )
    for entry in entries:
        if entry["region"] not in region_ids:
            raise SepError(
                f"missing relationship: entry {entry['id']} names missing region {entry['region']}"
            )

    raw_claims = value.get("claims")
    if not isinstance(raw_claims, list) or not raw_claims:
        raise SepError("frozen reading claims must be a nonempty list")
    claims: list[dict] = []
    claim_ids: set[str] = set()
    for position, raw in enumerate(raw_claims, 1):
        if not isinstance(raw, dict):
            raise SepError(f"frozen claim {position} is not an object")
        ident = _identifier(raw.get("id"), f"frozen claim {position} id")
        if ident in claim_ids:
            raise SepError(f"frozen reading repeats claim id {ident}")
        claim_ids.add(ident)
        entry = _identifier(raw.get("entry"), f"frozen claim {ident} entry")
        if entry not in entry_ids:
            raise SepError(
                f"missing relationship: claim {ident} names missing entry {entry}"
            )
        holder = raw.get("holder")
        if type(holder) is not str or not holder.strip():
            raise SepError(f"missing relationship: claim {ident} has no holder")
        stance = _text(raw.get("stance"), f"frozen claim {ident} stance")
        quote = _text(raw.get("quote"), f"frozen claim {ident} quote")
        if any("\t" in text or "\r" in text or "\n" in text for text in (holder, stance, quote)):
            raise SepError(
                f"frozen claim {ident} holder, stance or quote cannot contain a tab or newline"
            )
        citation_at = None
        if "citation" in raw:
            citation = raw["citation"]
            if not isinstance(citation, dict):
                raise SepError(f"frozen claim {ident} citation must be an object")
            if "at" in citation:
                citation_at = _pin(citation["at"], f"frozen claim {ident} citation at")
        claims.append(
            {
                "id": ident,
                "entry": entry,
                "holder": holder,
                "stance": stance,
                "quote": quote,
                "citation_at": citation_at,
            }
        )

    raw_rejections = value.get("rejections")
    if not isinstance(raw_rejections, list):
        raise SepError("frozen reading rejections must be a list")
    rejections: list[dict] = []
    rejection_ids: set[str] = set()
    for position, raw in enumerate(raw_rejections, 1):
        if not isinstance(raw, dict):
            raise SepError(f"frozen rejection {position} is not an object")
        if "id" in raw:
            ident = _identifier(raw.get("id"), f"frozen rejection {position} id")
        else:
            ident = str(position)
        if ident in rejection_ids:
            raise SepError(f"frozen reading repeats rejection id {ident}")
        rejection_ids.add(ident)
        from_id = _identifier(raw.get("from"), f"frozen rejection {ident} from")
        to_id = _identifier(raw.get("to"), f"frozen rejection {ident} to")
        if from_id not in claim_ids:
            raise SepError(
                f"missing relationship: rejection {ident} names missing claim {from_id}"
            )
        if to_id not in claim_ids:
            raise SepError(
                f"missing relationship: rejection {ident} names missing claim {to_id}"
            )
        rejections.append({"id": ident, "from": from_id, "to": to_id})

    expected_revision = None
    expected_at = None
    if "revision" in value:
        expected_revision = _text(value["revision"], "frozen reading revision")
        if not _SHA256.fullmatch(expected_revision):
            raise SepError(
                "frozen reading revision must be 64 lowercase hexadecimal digits"
            )
    if "at" in value:
        expected_at = _pin(value["at"], "frozen reading at")
        if expected_revision is not None and expected_revision != expected_at["revision"]:
            raise SepError("stale revision: frozen reading pins disagree")
        expected_revision = expected_at["revision"]

    return {
        "format": fmt,
        "corpus": corpus,
        "entries": entries,
        "regions": regions,
        "claims": claims,
        "rejections": rejections,
        "expected_revision": expected_revision,
        "expected_at": expected_at,
    }


def _load_tour(path) -> list[dict]:
    tour_path = _input_path(path, "tour")
    try:
        text = tour_path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise SepError("cannot read tour input") from None
    sentences: list[dict] = []
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        if "\t" not in line:
            raise SepError(f"tour line {number} has no citation column")
        sentence, raw_citations = line.split("\t", 1)
        if not sentence.strip():
            raise SepError(f"tour line {number} has an empty sentence")
        citations = []
        for raw in raw_citations.split("|"):
            raw = raw.strip()
            if not raw:
                raise SepError(f"tour line {number} has an empty citation")
            holder, separator, token = raw.partition(":")
            if not separator or not holder.strip() or not token:
                raise SepError(
                    f"tour line {number} citation must be holder:token"
                )
            citations.append({"holder": holder.strip(), "token": token})
        if not citations:
            raise SepError(f"tour line {number} cites no claim")
        sentences.append({"line": number, "text": sentence, "citations": citations})
    if not sentences:
        raise SepError("tour input has no sentences")
    return sentences


def _fresh_schema(recipe_value: dict, claim_type) -> tuple[str, list[tuple[str, str]]]:
    types = recipe_value.get("types")
    if not isinstance(types, list):
        raise SepError("fresh recipe has no types list")
    claim_types = []
    entity_types = set()
    for position, decl in enumerate(types, 1):
        if not isinstance(decl, dict):
            raise SepError(f"fresh recipe type {position} is not an object")
        name = _text(decl.get("name"), f"fresh recipe type {position} name")
        kind = decl.get("kind")
        if kind == "claim":
            claim_types.append(decl)
        elif kind == "entity":
            entity_types.add(name)
        else:
            raise SepError(f"fresh recipe type {name} has unknown kind")
    names = [decl["name"] for decl in claim_types]
    if claim_type is None:
        if len(names) != 1:
            raise SepError(
                "fresh recipe must declare exactly one claim type or name --fresh-type"
            )
        chosen = claim_types[0]
        claim_type = chosen["name"]
    else:
        if claim_type not in names:
            raise SepError(f"fresh recipe has no claim type {claim_type}")
        chosen = next(decl for decl in claim_types if decl["name"] == claim_type)
    relations = []
    attributes = chosen.get("attributes")
    if not isinstance(attributes, list):
        raise SepError(f"fresh claim type {claim_type} has no attributes list")
    for attribute in attributes:
        if not isinstance(attribute, dict):
            raise SepError(f"fresh claim type {claim_type} attribute is not an object")
        if attribute.get("type") == "ref":
            target = attribute.get("of")
            if target not in entity_types:
                raise SepError(
                    f"fresh claim type {claim_type} ref names unknown entity type"
                )
            relations.append(
                (
                    _text(attribute.get("name"), f"fresh claim type {claim_type} attribute"),
                    target,
                )
            )
    if not relations:
        raise SepError(
            f"fresh claim type {claim_type} has no ref relation to an entity type"
        )
    return claim_type, relations


def _frozen_candidate_recipe(corpus: str) -> dict:
    line = r"(?m)^(?<value>[^\t\r\n]+)\t(?<holder>[^\t\r\n]+)\t(?<stance>[^\t\r\n]+)$"
    return {
        "corpus": corpus,
        "scope": "Frozen SEP reading replay",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"view.statement": "Many"}},
        "rules": [
            {
                "field": "view.statement",
                "pattern": line,
                "subject": "${holder}",
            }
        ],
        "types": [
            {
                "name": "view",
                "kind": "claim",
                "attributes": [
                    {"name": "value", "type": "text"},
                    {"name": "holder", "type": "text"},
                    {"name": "stance", "type": "text"},
                ],
                "rules": [{"id": "view-line", "pattern": line}],
            },
            {
                "name": "rejection",
                "kind": "claim",
                "attributes": [
                    {"name": "from", "type": "text"},
                    {"name": "to", "type": "text"},
                ],
                "rules": [
                    {
                        "id": "rejection-line",
                        "pattern": r"(?m)^(?<from>[^\t\r\n]+)\t(?<to>[^\t\r\n]+)$",
                    }
                ],
            },
        ],
    }


def _write_frozen_inputs(frozen: dict, work: Path) -> tuple[Path, Path, str]:
    work.mkdir(parents=True, exist_ok=True)
    by_entry: dict[str, list[dict]] = {entry["id"]: [] for entry in frozen["entries"]}
    for claim in sorted(frozen["claims"], key=lambda item: item["id"]):
        by_entry[claim["entry"]].append(claim)
    records = []
    for entry in sorted(frozen["entries"], key=lambda item: item["id"]):
        lines = [
            f"{claim['quote']}\t{claim['holder']}\t{claim['stance']}"
            for claim in by_entry[entry["id"]]
        ]
        content = "\n".join(lines) if lines else "(no claims)"
        records.append(
            {
                "id": f"entry:{entry['id']}",
                "content": content,
                "url": f"https://sep.example/entries/{entry['id']}",
                "kind": "entry",
                "entry": entry["id"],
                "entry_title": entry["title"],
                "region": entry["region"],
            }
        )
    rejection_lines = [
        f"{rejection['from']}\t{rejection['to']}"
        for rejection in frozen["rejections"]
    ]
    records.append(
        {
            "id": "__rejections__",
            "content": "\n".join(rejection_lines) if rejection_lines else "(no rejections)",
            "url": "https://sep.example/rejections",
            "kind": "rejection",
        }
    )
    source = work / "frozen-source.jsonl"
    source.write_text(
        "".join(
            json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            for record in records
        ),
        encoding="utf-8",
    )
    recipe = work / "frozen-recipe.json"
    recipe.write_text(
        json.dumps(_frozen_candidate_recipe(frozen["corpus"]), indent=2) + "\n",
        encoding="utf-8",
    )
    return source, recipe, _sha256_file(source)


class _Scenario:
    def __init__(self, binary, work: Path, command, charge, command_timeout=60.0):
        self.binary = Path(binary)
        self.work = work
        self.command = command
        self._charge = charge or (lambda key, amount=1: None)
        self.command_timeout = _command_timeout_value(command_timeout)

    def charge(self, key: str, amount=1) -> None:
        self._charge(key, amount)

    def raw(self, args, *, label: str, charge=None):
        if charge is not None:
            self.charge(charge)
        argv = [str(self.binary), *[str(arg) for arg in args]]
        try:
            return self.command(
                argv,
                cwd=self.work,
                env=_clean_env(),
                timeout=self.command_timeout,
                check=False,
            )
        except TrialError as error:
            if "timed out" in str(error).lower():
                raise SepError(
                    f"candidate command {label} was killed at limit "
                    f"{_seconds_text(self.command_timeout)}s"
                ) from None
            raise

    def json(self, args, *, label: str, charge=None):
        result = self.raw(args, label=label, charge=charge)
        if result.returncode != 0:
            raise SepError(f"candidate command {label} exited with code {result.returncode}")
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise SepError(f"candidate command {label} returned invalid JSON") from None


def _prepare_work(value) -> Path:
    work = Path(value)
    if work.exists():
        if not work.is_dir() or any(work.iterdir()):
            raise SepError("work directory must be new or empty")
    return work


def _require_binary(binary) -> Path:
    path = Path(binary)
    if not path.is_file():
        raise SepError("candidate binary is missing")
    if not os.access(path, os.X_OK):
        raise SepError("candidate binary is not executable")
    return path.resolve()


def _check_pin(reply, pin: dict, label: str) -> None:
    at = reply.get("at") if isinstance(reply, dict) else None
    if not isinstance(at, dict):
        raise SepError(f"{label} returned no pin")
    if at != pin:
        raise SepError(f"stale revision: {label} returned a different pin")


def _check_expected_pin(frozen: dict, pin: dict) -> None:
    expected_revision = frozen["expected_revision"]
    if expected_revision is not None and expected_revision != pin["revision"]:
        raise SepError(
            f"stale revision: frozen reading expects {expected_revision}, built {pin['revision']}"
        )
    expected_at = frozen["expected_at"]
    if expected_at is not None and expected_at != pin:
        raise SepError("stale revision: frozen reading pin does not match the built root")
    for claim in frozen["claims"]:
        citation_at = claim["citation_at"]
        if citation_at is not None and citation_at != pin:
            raise SepError(
                f"stale revision: claim {claim['id']} citation pin does not match the built root"
            )


def _trace_tour(
    scenario: _Scenario,
    root: Path,
    pin_file: Path,
    pin: dict,
    sentences: list[dict],
    work: Path,
) -> dict:
    reply = scenario.json(
        ["--root", str(root), "claims", "--at", str(pin_file)],
        label="claims",
        charge="searches",
    )
    _check_pin(reply, pin, "claims")
    claims = reply.get("claims")
    if not isinstance(claims, list):
        raise SepError("claims returned no claim list")
    view_claims = []
    for claim in claims:
        if not isinstance(claim, dict):
            raise SepError("claims returned a malformed claim")
        fact = claim.get("fact")
        citation = claim.get("citation")
        quote = claim.get("quote")
        ident = claim.get("id")
        if (
            not isinstance(fact, dict)
            or not isinstance(citation, dict)
            or type(quote) is not str
            or type(ident) is not str
        ):
            raise SepError("claims returned a malformed claim")
        if fact.get("field") == "view.statement":
            view_claims.append(claim)

    faults: list[dict] = []
    rows: list[dict] = []
    total_citations = 0
    resolved = 0
    citation_index = 0
    for sentence_index, sentence in enumerate(sentences):
        traced_citations = []
        for citation_index_in_sentence, cite in enumerate(sentence["citations"]):
            total_citations += 1
            holder = cite["holder"]
            token = cite["token"]
            candidates = [
                claim
                for claim in view_claims
                if isinstance(claim["fact"].get("value"), str)
                and claim["fact"]["value"].startswith(token)
            ]
            if not candidates:
                faults.append(
                    {
                        "kind": "altered_token",
                        "sentence": sentence_index,
                        "citation": citation_index_in_sentence,
                        "claimed_holder": holder,
                        "token": token,
                    }
                )
                traced_citations.append(
                    {
                        "holder": holder,
                        "token": token,
                        "resolved": False,
                        "fault": "altered_token",
                    }
                )
                continue
            matching = [
                claim
                for claim in candidates
                if claim["fact"].get("subject") == holder
            ]
            if not matching:
                actual = sorted(
                    {
                        claim["fact"].get("subject")
                        for claim in candidates
                        if isinstance(claim["fact"].get("subject"), str)
                    }
                )
                faults.append(
                    {
                        "kind": "wrong_holder",
                        "sentence": sentence_index,
                        "citation": citation_index_in_sentence,
                        "claimed_holder": holder,
                        "actual_holders": actual,
                        "token": token,
                    }
                )
                traced_citations.append(
                    {
                        "holder": holder,
                        "token": token,
                        "resolved": False,
                        "fault": "wrong_holder",
                        "actual_holders": actual,
                    }
                )
                continue
            matching.sort(key=lambda item: item["id"])
            if len(matching) > 1:
                ambiguous_ids = [item["id"] for item in matching]
                faults.append(
                    {
                        "kind": "ambiguous_token",
                        "sentence": sentence_index,
                        "citation": citation_index_in_sentence,
                        "claimed_holder": holder,
                        "token": token,
                        "matching_claims": ambiguous_ids,
                    }
                )
                traced_citations.append(
                    {
                        "holder": holder,
                        "token": token,
                        "resolved": False,
                        "fault": "ambiguous_token",
                        "matching_claims": ambiguous_ids,
                    }
                )
                continue
            chosen = matching[0]
            citation = chosen["citation"]
            if citation.get("at") != pin:
                raise SepError(
                    f"stale revision: claim {chosen['id']} citation pin does not match the reading pin"
                )
            citation_file = work / f"citation-{citation_index:04d}.json"
            citation_index += 1
            citation_file.write_text(
                json.dumps(citation, ensure_ascii=False, sort_keys=True) + "\n",
                encoding="utf-8",
            )
            passage = scenario.json(
                ["--root", str(root), "read", str(citation_file)],
                label="read",
                charge="fetches",
            )
            reopened = passage.get("quote")
            if type(reopened) is not str or reopened != chosen["quote"]:
                faults.append(
                    {
                        "kind": "citation_mismatch",
                        "sentence": sentence_index,
                        "citation": citation_index_in_sentence,
                        "claimed_holder": holder,
                        "token": token,
                    }
                )
                traced_citations.append(
                    {
                        "holder": holder,
                        "token": token,
                        "resolved": False,
                        "fault": "citation_mismatch",
                    }
                )
                continue
            resolved += 1
            traced_citations.append(
                {
                    "holder": holder,
                    "token": token,
                    "resolved": True,
                    "claim_id": chosen["id"],
                    "claim_holder": chosen["fact"]["subject"],
                    "claim_value": chosen["fact"]["value"],
                    "quote": chosen["quote"],
                    "citation": citation,
                    "reopened_quote": reopened,
                }
            )
        rows.append(
            {
                "sentence": sentence_index,
                "text": sentence["text"],
                "citations": traced_citations,
            }
        )

    fault_counts = dict(Counter(fault["kind"] for fault in faults))
    return {
        "status": "flagged" if faults else "traced",
        "sentences": len(sentences),
        "citations": total_citations,
        "resolved": resolved,
        "faults": faults,
        "fault_counts": fault_counts,
        "rows": rows,
        "ok": not faults,
    }


def _redact_frozen(observations: dict) -> dict:
    tour = observations["tour"]
    return {
        "pin": observations["pin"],
        "candidate": observations["candidate"],
        "counts_computed_by": observations["counts_computed_by"],
        "counts": dict(observations["counts"]),
        "candidate_counts": (
            dict(observations["candidate_counts"])
            if observations["candidate_counts"] is not None
            else None
        ),
        "counts_match": observations["counts_match"],
        "source_sha256": observations["source_sha256"],
        "recipe_sha256": observations["recipe_sha256"],
        "tour": {
            "status": tour["status"],
            "sentences": tour["sentences"],
            "citations": tour["citations"],
            "resolved": tour["resolved"],
            "fault_counts": dict(tour["fault_counts"]),
            "fault_kinds": sorted(tour["fault_counts"]),
            "ok": tour["ok"],
        },
        "ok": observations["ok"],
    }


def replay_frozen(
    binary,
    *,
    frozen,
    work,
    tour=None,
    verify_candidate=None,
    command=None,
    charge=None,
    command_timeout: float = 60.0,
    detailed: bool = False,
) -> dict:
    """Replay one explicit frozen reading and optionally trace a tour.

    ``frozen`` is the explicit ``ceek-sep-reading/1`` artifact and ``tour`` an
    optional explicit TSV of sentences with ``holder:token`` citations.  The
    artifact is validated and counted before any candidate work directory is
    created.  When a tour is supplied, a candidate root is built from the
    frozen reading and every sentence is traced through the public ``claims``
    view, reopening each chosen citation with ``read``.  ``verify_candidate``
    defaults to whether a tour or an expected pin was supplied; when true
    without a tour it still builds and compares candidate counts.
    ``command_timeout`` is the per-command limit in seconds; under trials it is
    also capped by the trial's remaining ``wall_s``.
    """
    binary_path = _require_binary(binary)
    timeout = _command_timeout_value(command_timeout)
    frozen_value, _ = _load_json(frozen, "frozen reading")
    frozen_data = _validate_frozen(frozen_value)
    sentences = _load_tour(tour) if tour is not None else None
    has_expected_pin = (
        frozen_data["expected_revision"] is not None
        or frozen_data["expected_at"] is not None
        or any(claim["citation_at"] is not None for claim in frozen_data["claims"])
    )
    if verify_candidate is None:
        verify_candidate = sentences is not None or has_expected_pin
    work_path = _prepare_work(work)

    counts = {
        "claims": len(frozen_data["claims"]),
        "entries": len(frozen_data["entries"]),
        "regions": len(frozen_data["regions"]),
        "rejections": len(frozen_data["rejections"]),
    }
    if not verify_candidate and sentences is None:
        # rewrite/audits/workflows.md B2: these counts are Python's reading of
        # the artifact.  No candidate command ran, so the candidate is
        # labelled never_ran and its counts stay unjudged (None).
        observations = {
            "pin": None,
            "candidate": "never_ran",
            "counts_computed_by": "evaluator",
            "counts": counts,
            "candidate_counts": None,
            "counts_match": None,
            "source_sha256": None,
            "recipe_sha256": None,
            "tour": {
                "status": "not_requested",
                "sentences": 0,
                "citations": 0,
                "resolved": 0,
                "faults": [],
                "fault_counts": {},
                "rows": [],
                "ok": True,
            },
            "ok": True,
        }
        return observations if detailed else _redact_frozen(observations)

    work_path.mkdir(parents=True, exist_ok=True)
    source, recipe, source_digest = _write_frozen_inputs(frozen_data, work_path)
    root = work_path / "root"
    local = _LocalCommand()
    scenario = _Scenario(binary_path, work_path, command or local, charge, timeout)
    pin = _pin(
        scenario.json(
            [
                "--root",
                str(root),
                "build",
                str(recipe),
                str(source),
            ],
            label="build",
            charge="rounds",
        ),
        "build",
    )
    _check_expected_pin(frozen_data, pin)
    pin_file = work_path / "pin.json"
    pin_file.write_text(json.dumps(pin, sort_keys=True) + "\n", encoding="utf-8")

    view_query = json.dumps({"target_type": "view", "aggregate": "none"})
    view_reply = scenario.json(
        [
            "--root",
            str(root),
            "ask",
            "--query",
            view_query,
            "--at",
            str(pin_file),
            "--limit",
            "1",
        ],
        label="ask-view",
        charge="searches",
    )
    _check_pin(view_reply, pin, "ask-view")
    claim_total = view_reply.get("total")
    if type(claim_total) is not int or claim_total < 0:
        raise SepError("ask-view returned an invalid total")

    rejection_query = json.dumps({"target_type": "rejection", "aggregate": "none"})
    rejection_reply = scenario.json(
        [
            "--root",
            str(root),
            "ask",
            "--query",
            rejection_query,
            "--at",
            str(pin_file),
            "--limit",
            "1",
        ],
        label="ask-rejection",
        charge="searches",
    )
    _check_pin(rejection_reply, pin, "ask-rejection")
    rejection_total = rejection_reply.get("total")
    if type(rejection_total) is not int or rejection_total < 0:
        raise SepError("ask-rejection returned an invalid total")

    entry_groups = scenario.json(
        [
            "--root",
            str(root),
            "groups",
            "--field",
            "kind=entry",
            "--by",
            "entry",
            "--limit",
            "1",
        ],
        label="groups-entries",
        charge="searches",
    )
    _check_pin(entry_groups, pin, "groups-entries")
    entry_count = entry_groups.get("total_groups")
    if type(entry_count) is not int or entry_count < 0:
        raise SepError("groups-entries returned an invalid total")
    if (
        entry_groups.get("matched") != counts["entries"]
        or entry_groups.get("missing") != 0
        or entry_count != counts["entries"]
    ):
        raise SepError(
            "frozen reading entry groups do not match candidate: "
            f"reading {counts['entries']}, candidate matched "
            f"{entry_groups.get('matched')} missing {entry_groups.get('missing')} "
            f"groups {entry_count}"
        )

    region_groups = scenario.json(
        [
            "--root",
            str(root),
            "groups",
            "--field",
            "kind=entry",
            "--by",
            "region",
            "--limit",
            "1",
        ],
        label="groups-regions",
        charge="searches",
    )
    _check_pin(region_groups, pin, "groups-regions")
    region_count = region_groups.get("total_groups")
    if type(region_count) is not int or region_count < 0:
        raise SepError("groups-regions returned an invalid total")
    if (
        region_groups.get("matched") != counts["entries"]
        or region_groups.get("missing") != 0
        or region_count != counts["regions"]
    ):
        raise SepError(
            "frozen reading region groups do not match candidate: "
            f"reading {counts['regions']}, candidate matched "
            f"{region_groups.get('matched')} missing {region_groups.get('missing')} "
            f"groups {region_count}"
        )

    candidate_counts = {
        "claims": claim_total,
        "entries": entry_count,
        "regions": region_count,
        "rejections": rejection_total,
    }
    counts_match = candidate_counts == counts
    if not counts_match:
        raise SepError(
            "frozen reading counts do not match candidate: "
            f"reading {counts}, candidate {candidate_counts}"
        )

    if sentences is None:
        tour_observations = {
            "status": "not_requested",
            "sentences": 0,
            "citations": 0,
            "resolved": 0,
            "faults": [],
            "fault_counts": {},
            "rows": [],
            "ok": True,
        }
    else:
        tour_observations = _trace_tour(
            scenario, root, pin_file, pin, sentences, work_path
        )

    observations = {
        "pin": pin,
        "candidate": "ran",
        "counts_computed_by": "evaluator",
        "counts": counts,
        "candidate_counts": candidate_counts,
        "counts_match": counts_match,
        "source_sha256": source_digest,
        "recipe_sha256": _sha256_file(recipe),
        "tour": tour_observations,
        "ok": tour_observations["ok"],
    }
    if detailed:
        return observations
    return _redact_frozen(observations)


def _redact_fresh(observations: dict) -> dict:
    return {
        "pin": observations["pin"],
        "claim_type": observations["claim_type"],
        "source_sha256": observations["source_sha256"],
        "recipe_sha256": observations["recipe_sha256"],
        "total": observations["total"],
        "returned": observations["returned"],
        "relations": [
            {
                "attribute": item["attribute"],
                "other_type": item["other_type"],
                "matched": item["matched"],
            }
            for item in observations["relations"]
        ],
        "citations": observations["citations"],
        "reopened": observations["reopened"],
        "ok": observations["ok"],
    }


def extract_fresh(
    binary,
    *,
    source,
    recipe,
    work,
    claim_type=None,
    limit: int = ALL_LIMIT,
    command=None,
    charge=None,
    command_timeout: float = 60.0,
    detailed: bool = False,
) -> dict:
    """Read previously unseen text through the public candidate query command.

    ``source`` is an explicit JSONL source and ``recipe`` an explicit recipe
    declaring claim types and a ref relation to an entity type.  The fresh
    root is built under ``work`` and every returned citation is reopened with
    ``read``.  A holder relation that does not resolve for every claim is
    refused as ``missing relationship``.  ``command_timeout`` is the
    per-command limit in seconds; under trials it is also capped by the
    trial's remaining ``wall_s``.
    """
    binary_path = _require_binary(binary)
    timeout = _command_timeout_value(command_timeout)
    source_path = _input_path(source, "fresh source")
    recipe_path = _input_path(recipe, "fresh recipe")
    recipe_value, _ = _load_json(recipe_path, "fresh recipe")
    claim_type, relations = _fresh_schema(recipe_value, claim_type)
    if type(limit) is not int or limit <= 0:
        raise SepError("fresh limit must be a positive integer")
    source_digest = _sha256_file(source_path)
    recipe_digest = _sha256_file(recipe_path)
    work_path = _prepare_work(work)
    work_path.mkdir(parents=True, exist_ok=True)
    root = work_path / "root"
    local = _LocalCommand()
    scenario = _Scenario(binary_path, work_path, command or local, charge, timeout)
    pin = _pin(
        scenario.json(
            [
                "--root",
                str(root),
                "build",
                str(recipe_path),
                str(source_path),
            ],
            label="build",
            charge="rounds",
        ),
        "build",
    )
    pin_file = work_path / "pin.json"
    pin_file.write_text(json.dumps(pin, sort_keys=True) + "\n", encoding="utf-8")

    query = {"target_type": claim_type, "aggregate": "none"}
    count_reply = scenario.json(
        [
            "--root",
            str(root),
            "ask",
            "--query",
            json.dumps(query),
            "--at",
            str(pin_file),
            "--limit",
            "1",
        ],
        label="ask-fresh",
        charge="searches",
    )
    _check_pin(count_reply, pin, "ask-fresh")
    total = count_reply.get("total")
    if type(total) is not int or total < 0:
        raise SepError("ask-fresh returned an invalid total")
    rows_reply = scenario.json(
        [
            "--root",
            str(root),
            "ask",
            "--query",
            json.dumps(query),
            "--at",
            str(pin_file),
            "--limit",
            str(limit),
        ],
        label="ask-fresh-rows",
        charge="searches",
    )
    _check_pin(rows_reply, pin, "ask-fresh-rows")
    if rows_reply.get("total") != total:
        raise SepError("ask-fresh-rows total changed between queries")
    rows = rows_reply.get("rows")
    if not isinstance(rows, list):
        raise SepError("ask-fresh-rows returned no rows")
    if total > limit or len(rows) != total:
        raise SepError(
            f"fresh query page is truncated: returned {len(rows)} of {total}"
        )

    relation_results = []
    for attribute, target in relations:
        relation_query = {
            "target_type": claim_type,
            "relations": [
                {
                    "relation": f"{claim_type}.{attribute}",
                    "other_type": target,
                }
            ],
            "aggregate": "none",
        }
        relation_reply = scenario.json(
            [
                "--root",
                str(root),
                "ask",
                "--query",
                json.dumps(relation_query),
                "--at",
                str(pin_file),
                "--limit",
                "1",
            ],
            label="ask-fresh-relation",
            charge="searches",
        )
        _check_pin(relation_reply, pin, "ask-fresh-relation")
        matched = relation_reply.get("total")
        if type(matched) is not int or matched < 0:
            raise SepError("ask-fresh-relation returned an invalid total")
        if matched != total:
            raise SepError(
                f"missing relationship: fresh claim relation {claim_type}.{attribute} "
                f"resolves for {matched} of {total} claims"
            )
        relation_results.append(
            {
                "attribute": attribute,
                "other_type": target,
                "matched": matched,
            }
        )

    observed_rows = []
    citation_count = 0
    reopened_count = 0
    for row_index, row in enumerate(rows):
        if not isinstance(row, dict):
            raise SepError("ask-fresh-rows returned a malformed row")
        ident = row.get("id")
        attributes = row.get("attributes")
        citations = row.get("citations")
        if (
            type(ident) is not str
            or not isinstance(attributes, dict)
            or not isinstance(citations, list)
            or not citations
        ):
            raise SepError("ask-fresh-rows returned a malformed row")
        reopened = []
        for citation_index, citation in enumerate(citations):
            citation_count += 1
            if not isinstance(citation, dict):
                raise SepError("ask-fresh-rows returned a malformed citation")
            if citation.get("at") != pin:
                raise SepError(
                    f"stale revision: fresh claim {ident} citation pin does not match the build pin"
                )
            citation_file = work_path / f"citation-{row_index:04d}-{citation_index:04d}.json"
            citation_file.write_text(
                json.dumps(citation, ensure_ascii=False, sort_keys=True) + "\n",
                encoding="utf-8",
            )
            passage = scenario.json(
                ["--root", str(root), "read", str(citation_file)],
                label="read",
                charge="fetches",
            )
            quote = passage.get("quote")
            if type(quote) is not str:
                raise SepError("read returned no quote")
            if _sha256_bytes(quote.encode("utf-8")) != citation.get("quote_hash"):
                raise SepError(f"fresh claim {ident} citation quote hash mismatch")
            reopened_count += 1
            reopened.append(quote)
        observed_rows.append(
            {
                "id": ident,
                "attributes": attributes,
                "citations": citations,
                "reopened": reopened,
            }
        )

    observations = {
        "pin": pin,
        "claim_type": claim_type,
        "source_sha256": source_digest,
        "recipe_sha256": recipe_digest,
        "total": total,
        "returned": len(observed_rows),
        "relations": relation_results,
        "citations": citation_count,
        "reopened": reopened_count,
        "rows": observed_rows,
        "ok": True,
    }
    if detailed:
        return observations
    return _redact_fresh(observations)


def _redact_combined(observations: dict) -> dict:
    return {
        "frozen": _redact_frozen(observations["frozen"]),
        "fresh": _redact_fresh(observations["fresh"]),
        "separate": dict(observations["separate"]),
        "ok": observations["ok"],
    }


def run_case(
    binary,
    *,
    frozen,
    tour,
    fresh_source,
    fresh_recipe,
    work,
    fresh_type=None,
    fresh_limit: int = ALL_LIMIT,
    command=None,
    charge=None,
    command_timeout: float = 60.0,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run frozen reading replay and fresh unseen extraction separately.

    All inputs are explicit paths.  Frozen replay and fresh extraction use
    separate roots, pins and source digests; the fresh source must not repeat
    the frozen reading source.  ``work`` must be new or empty.  Detailed
    observations are written to ``raw/observations.json`` when ``write_raw`` is
    supplied; the returned summary is redacted unless ``detailed`` is true.
    ``command_timeout`` is the per-command limit in seconds; under trials it is
    also capped by the trial's remaining ``wall_s``.
    """
    binary_path = _require_binary(binary)
    timeout = _command_timeout_value(command_timeout)
    frozen_value, _ = _load_json(frozen, "frozen reading")
    frozen_data = _validate_frozen(frozen_value)
    _load_tour(tour)
    fresh_source_path = _input_path(fresh_source, "fresh source")
    fresh_recipe_path = _input_path(fresh_recipe, "fresh recipe")
    fresh_recipe_value, _ = _load_json(fresh_recipe_path, "fresh recipe")
    _fresh_schema(fresh_recipe_value, fresh_type)
    if type(fresh_limit) is not int or fresh_limit <= 0:
        raise SepError("fresh limit must be a positive integer")
    work_path = _prepare_work(work)

    frozen_observations = replay_frozen(
        binary_path,
        frozen=frozen,
        tour=tour,
        work=work_path / "frozen",
        command=command,
        charge=charge,
        command_timeout=timeout,
        detailed=True,
    )
    fresh_observations = extract_fresh(
        binary_path,
        source=fresh_source_path,
        recipe=fresh_recipe_path,
        work=work_path / "fresh",
        claim_type=fresh_type,
        limit=fresh_limit,
        command=command,
        charge=charge,
        command_timeout=timeout,
        detailed=True,
    )
    distinct_sources = (
        frozen_observations["source_sha256"] != fresh_observations["source_sha256"]
    )
    if not distinct_sources:
        raise SepError("fresh source repeats frozen reading")
    distinct_pins = frozen_observations["pin"] != fresh_observations["pin"]
    if not distinct_pins:
        raise SepError(
            "fresh extraction is not separate from frozen replay: same pin"
        )
    observations = {
        "frozen": frozen_observations,
        "fresh": fresh_observations,
        "separate": {
            "distinct_pins": distinct_pins,
            "distinct_sources": distinct_sources,
            "ok": True,
        },
        "ok": frozen_observations["ok"] and fresh_observations["ok"],
    }
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(observations, ensure_ascii=False, sort_keys=True, indent=2)
            + "\n",
        )
    if detailed:
        return observations
    return _redact_combined(observations)


def measure_scale(
    binary,
    *,
    frozen,
    work,
    command_timeout: float = 60.0,
    command=None,
    charge=None,
) -> dict:
    """Time the public candidate commands on one frozen reading at scale.

    This is an opt-in measurement outside the gate.  It issues ``build``,
    ``ask --query`` for the view and rejection totals, ``groups`` by entry and
    region, and ``claims`` on the supplied frozen reading.  Every command gets
    ``command_timeout`` seconds.  A step that does not finish is recorded as a
    blocker naming the candidate command, its argv and how long it ran; it is
    never reported as a pass.
    """
    binary_path = _require_binary(binary)
    timeout = _command_timeout_value(command_timeout)
    frozen_value, _ = _load_json(frozen, "frozen reading")
    frozen_data = _validate_frozen(frozen_value)
    work_path = _prepare_work(work)
    work_path.mkdir(parents=True, exist_ok=True)
    source, recipe, source_digest = _write_frozen_inputs(frozen_data, work_path)
    root = work_path / "root"
    local = _LocalCommand()
    scenario = _Scenario(binary_path, work_path, command or local, charge, timeout)
    counts = {
        "claims": len(frozen_data["claims"]),
        "entries": len(frozen_data["entries"]),
        "regions": len(frozen_data["regions"]),
        "rejections": len(frozen_data["rejections"]),
    }
    steps: list[dict] = []
    blockers: list[dict] = []
    pin = None

    def argv_for(args) -> list[str]:
        return [str(binary_path), *[str(arg) for arg in args]]

    def add_blocker(name, argv, ran_s, reason):
        blockers.append(
            {
                "candidate_command": name,
                "argv": argv,
                "ran_s": ran_s,
                "reason": reason,
            }
        )

    def attempt(name, args, charge_key):
        started = time.monotonic()
        argv = argv_for(args)
        try:
            reply = scenario.json(args, label=name, charge=charge_key)
        except TrialError as error:
            elapsed = round(time.monotonic() - started, 6)
            steps.append(
                {
                    "step": name,
                    "argv": argv,
                    "seconds": elapsed,
                    "status": "blocker",
                    "error": str(error),
                }
            )
            add_blocker(name, argv, elapsed, str(error))
            return None
        elapsed = round(time.monotonic() - started, 6)
        steps.append(
            {
                "step": name,
                "argv": argv,
                "seconds": elapsed,
                "status": "finished",
            }
        )
        return reply

    build_args = ["--root", str(root), "build", str(recipe), str(source)]
    reply = attempt("build", build_args, "rounds")
    if reply is not None:
        try:
            pin = _pin(reply, "build")
        except SepError as error:
            add_blocker("build", argv_for(build_args), steps[-1]["seconds"], str(error))
    pin_file = work_path / "pin.json"
    if pin is not None:
        pin_file.write_text(json.dumps(pin, sort_keys=True) + "\n", encoding="utf-8")

        def finish_step(name, args, charge_key, observed_key, validate):
            nonlocal steps
            reply = attempt(name, args, charge_key)
            if reply is None:
                return
            value = validate(reply)
            if isinstance(value, SepError):
                steps[-1]["status"] = "blocker"
                steps[-1]["error"] = str(value)
                add_blocker(
                    name,
                    argv_for(args),
                    steps[-1]["seconds"],
                    str(value),
                )
                return
            steps[-1]["observed"] = {observed_key: value}

        view_query = json.dumps({"target_type": "view", "aggregate": "none"})
        finish_step(
            "ask-view",
            [
                "--root",
                str(root),
                "ask",
                "--query",
                view_query,
                "--at",
                str(pin_file),
                "--limit",
                "1",
            ],
            "searches",
            "claims",
            lambda reply: (
                reply.get("total")
                if type(reply.get("total")) is int and reply.get("total") >= 0
                else SepError("ask-view returned an invalid total")
            ),
        )

        rejection_query = json.dumps({"target_type": "rejection", "aggregate": "none"})
        finish_step(
            "ask-rejection",
            [
                "--root",
                str(root),
                "ask",
                "--query",
                rejection_query,
                "--at",
                str(pin_file),
                "--limit",
                "1",
            ],
            "searches",
            "rejections",
            lambda reply: (
                reply.get("total")
                if type(reply.get("total")) is int and reply.get("total") >= 0
                else SepError("ask-rejection returned an invalid total")
            ),
        )

        finish_step(
            "groups-entries",
            [
                "--root",
                str(root),
                "groups",
                "--field",
                "kind=entry",
                "--by",
                "entry",
                "--limit",
                "1",
            ],
            "searches",
            "entries",
            lambda reply: (
                reply.get("total_groups")
                if type(reply.get("total_groups")) is int
                and reply.get("total_groups") >= 0
                else SepError("groups-entries returned an invalid total")
            ),
        )

        finish_step(
            "groups-regions",
            [
                "--root",
                str(root),
                "groups",
                "--field",
                "kind=entry",
                "--by",
                "region",
                "--limit",
                "1",
            ],
            "searches",
            "regions",
            lambda reply: (
                reply.get("total_groups")
                if type(reply.get("total_groups")) is int
                and reply.get("total_groups") >= 0
                else SepError("groups-regions returned an invalid total")
            ),
        )

        def validate_claims(reply):
            claims = reply.get("claims")
            if not isinstance(claims, list):
                return SepError("claims returned no claim list")
            return len(claims)

        finish_step(
            "claims",
            [
                "--root",
                str(root),
                "claims",
                "--at",
                str(pin_file),
            ],
            "searches",
            "claims",
            validate_claims,
        )

    return {
        "binary_sha256": _sha256_file(binary_path),
        "command_timeout_s": timeout,
        "reading": counts,
        "source_sha256": source_digest,
        "recipe_sha256": _sha256_file(recipe),
        "pin": pin,
        "steps": steps,
        "blockers": blockers,
        "ok": not blockers,
    }


def run(ctx) -> dict:
    """Trial scenario entry point using only the context's public surface.

    Required assets are ``frozen``, ``tour``, ``fresh-source`` and
    ``fresh-recipe``.  Detailed observations go to the private raw directory;
    the returned summary carries counts, pins, digests and fault kinds only.
    The per-command limit is the 60 s default, capped by the trial's ``wall_s``
    through ``ctx.command``.
    """
    assets = ctx.assets
    for name in ("frozen", "tour", "fresh-source", "fresh-recipe"):
        if name not in assets:
            raise SepError(f"missing asset: {name}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise SepError("work directory already exists")
    timeout = min(60.0, float(ctx.ceilings["wall_s"]))
    return run_case(
        ctx.candidate.binary,
        frozen=assets["frozen"],
        tour=assets["tour"],
        fresh_source=assets["fresh-source"],
        fresh_recipe=assets["fresh-recipe"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        command_timeout=timeout,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    replay_parser = sub.add_parser("replay", help="replay one frozen reading")
    replay_parser.add_argument("--binary", required=True)
    replay_parser.add_argument("--frozen", required=True)
    replay_parser.add_argument("--tour")
    replay_parser.add_argument("--work", required=True)
    replay_parser.add_argument("--command-timeout", type=float, default=60.0)

    fresh_parser = sub.add_parser("fresh", help="extract claims from unseen text")
    fresh_parser.add_argument("--binary", required=True)
    fresh_parser.add_argument("--source", required=True)
    fresh_parser.add_argument("--recipe", required=True)
    fresh_parser.add_argument("--type")
    fresh_parser.add_argument("--limit", type=int, default=ALL_LIMIT)
    fresh_parser.add_argument("--work", required=True)
    fresh_parser.add_argument("--command-timeout", type=float, default=60.0)

    run_parser = sub.add_parser("run", help="run replay and fresh extraction separately")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--frozen", required=True)
    run_parser.add_argument("--tour", required=True)
    run_parser.add_argument("--fresh-source", required=True)
    run_parser.add_argument("--fresh-recipe", required=True)
    run_parser.add_argument("--fresh-type")
    run_parser.add_argument("--fresh-limit", type=int, default=ALL_LIMIT)
    run_parser.add_argument("--work", required=True)
    run_parser.add_argument("--command-timeout", type=float, default=60.0)

    scale_parser = sub.add_parser(
        "scale", help="time candidate commands on one frozen reading"
    )
    scale_parser.add_argument("--binary", required=True)
    scale_parser.add_argument("--frozen", required=True)
    scale_parser.add_argument("--work", required=True)
    scale_parser.add_argument("--command-timeout", type=float, default=60.0)

    args = parser.parse_args(argv)
    try:
        if args.command == "replay":
            result = replay_frozen(
                args.binary,
                frozen=args.frozen,
                tour=args.tour,
                work=args.work,
                command_timeout=args.command_timeout,
                detailed=True,
            )
            print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
            if not result["ok"]:
                kinds = sorted(result["tour"]["fault_counts"])
                print(
                    f"sep: tour flagged: {', '.join(kind.replace('_', ' ') for kind in kinds)}",
                    file=sys.stderr,
                )
                return 2
            return 0
        if args.command == "fresh":
            result = extract_fresh(
                args.binary,
                source=args.source,
                recipe=args.recipe,
                work=args.work,
                claim_type=args.type,
                limit=args.limit,
                command_timeout=args.command_timeout,
                detailed=True,
            )
            print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
            return 0
        if args.command == "scale":
            result = measure_scale(
                args.binary,
                frozen=args.frozen,
                work=args.work,
                command_timeout=args.command_timeout,
            )
            print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
            for blocker in result["blockers"]:
                print(
                    "sep: blocker: candidate command "
                    f"{blocker['candidate_command']} ran {blocker['ran_s']}s: "
                    f"{blocker['reason']}",
                    file=sys.stderr,
                )
            return 0 if result["ok"] else 2
        result = run_case(
            args.binary,
            frozen=args.frozen,
            tour=args.tour,
            fresh_source=args.fresh_source,
            fresh_recipe=args.fresh_recipe,
            work=args.work,
            fresh_type=args.fresh_type,
            fresh_limit=args.fresh_limit,
            command_timeout=args.command_timeout,
            detailed=True,
        )
    except TrialError as error:
        print(f"sep: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    if not result["ok"]:
        kinds = sorted(result["frozen"]["tour"]["fault_counts"])
        print(
            f"sep: tour flagged: {', '.join(kind.replace('_', ' ') for kind in kinds)}",
            file=sys.stderr,
        )
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
