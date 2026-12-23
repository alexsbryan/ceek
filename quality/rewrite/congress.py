"""Synthetic Congress record workflow: page groups, reconcile totals and join
trades with speeches over one prepared JSONL corpus.

This module is a scenario owner for :mod:`trials`.  It accepts explicit input
paths for one prepared JSONL file and its rewrite recipe, an optional expected
SHA-256 pin, a candidate ``ceek`` binary and a new work directory.  It uses
only public candidate commands (``build``, ``describe``, ``map``, ``select``,
``groups`` and ``open-document``) and never reads an input's expected answer.

The scenario records positive observations and rejection evidence:

* the prepared file's SHA-256 is checked against the registered
  ``case.congress.prepared_sha256`` pin (or an explicit override for a
  synthetic fixture) before any work directory or candidate command exists;
* every group page is read in full, totals stay stable across pages, and
  missing metadata values are surfaced separately from present blank values;
* document kinds, trading members, Khanna's dated speech and Khanna's trades
  in five issuers are reconciled with issuer, date and owner group counts and
  exact per-document map metadata;
* Carter's exact declared term search is scoped to the matched speeches and
  the listed terms, a limited page cannot prove absence, and nearby drug/price
  word matches are shown;
* a known metadata key with no match is a true zero, while an unknown key is
  refused.

Run from the repository root with explicit paths::

    python3 quality/rewrite/congress.py run \\
        --binary rewrite/target/debug/ceek \\
        --prepared /tmp/case/congress-119.jsonl \\
        --recipe /tmp/case/congress.recipe.json \\
        --work /tmp/case/work

The command prints one detailed JSON observation object to stdout.  When
called as a trial scenario, ``run(ctx)`` writes detailed observations to the
private raw directory and returns only counts, pins, digests and flags so raw
corpus text never enters the redacted summary.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError

SHA256_RE = re.compile(r"[0-9a-f]{64}")
ALL_LIMIT = 1_000_000

# Queries from the film's Congress questions (tutorial/congress/questions.sh).
# These are query terms, not expected answers; the expected counts live only
# in the evaluation tests.
COMPANY_TERMS = ("Invidia", "Nvidia", "Apple", "Google", "Broadcom", "Tesla")
KHANNA_ISSUERS = ("APPLE", "ALPHABET", "NVIDIA", "BROADCOM", "TESLA")
# The rewrite's public select matches one case-sensitive literal; these stems
# stand in for the tutorial's trailing-* whole-word groups over that surface.
CARTER_EXACT_TERMS = (
    "drug prices",
    "drug price",
    "drug pricing",
    "drug costs",
    "price gouging",
    "Part D",
    "negotiation",
    "Inflation Reduction Act",
    "pill penalty",
    "EPIC Act",
    "biosimilar",
    "Big Pharma",
    "drug companies",
)
DRUG_STEMS = (
    "drug",
    "drugs",
    "prescription",
    "PBM",
    "pharmacy benefit manager",
    "medication",
    "medicine",
    "insulin",
    "pharmaceutical",
    "generic",
    "340B",
)
PRICE_STEMS = (
    "price",
    "prices",
    "pricing",
    "cost",
    "costs",
    "afford",
    "expensive",
    "cheaper",
    "lower",
    "savings",
    "copay",
)


class CongressError(TrialError):
    """A scenario input, candidate command or refusal check did not hold."""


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
            raise CongressError("candidate command timed out") from None
        except OSError as error:
            raise CongressError(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise CongressError(f"candidate command exited with code {result.returncode}")
        return result


def _write_json(path: Path, value) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )
    return path


def _input_path(value, label: str) -> Path:
    path = Path(value)
    if not path.is_file():
        raise CongressError(f"missing {label} input")
    return path.resolve()


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _validate_digest(value, label: str) -> str:
    if not isinstance(value, str) or not SHA256_RE.fullmatch(value):
        raise CongressError(f"{label} must be 64 lowercase hexadecimal digits")
    return value


def registered_prepared_sha256() -> str:
    """Read the registered Congress prepared-file digest from acceptance.toml."""
    acceptance = Path(__file__).resolve().with_name("acceptance.toml")
    try:
        manifest = tomllib.loads(acceptance.read_text(encoding="utf-8"))
    except (OSError, tomllib.TOMLDecodeError):
        raise CongressError("cannot read acceptance.toml prepared pin") from None
    pin = manifest.get("case", {}).get("congress", {}).get("prepared_sha256")
    if not isinstance(pin, str) or not SHA256_RE.fullmatch(pin):
        raise CongressError(
            "congress prepared_sha256 pin must be 64 lowercase hexadecimal digits"
        )
    return pin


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

    def json(self, args, *, label=None, charge=None):
        result = self.raw(args, charge=charge)
        name = label or (str(args[2]) if len(args) > 2 and args[0] == "--root" else "candidate")
        if result.returncode != 0:
            raise CongressError(
                f"candidate command {name} exited with code {result.returncode}"
            )
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise CongressError(f"candidate command {name} returned invalid JSON") from None

    def open_document(
        self,
        root: Path,
        pin_file: Path,
        pin_revision: str,
        document: str,
        record_hash: str,
        *,
        cache: bool = True,
        charge: str | None = "fetches",
    ) -> dict:
        key = (str(root), pin_revision, document, record_hash)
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


def _select(
    scenario: _Scenario,
    root: Path,
    fields: dict[str, str],
    *,
    contains: str | None = None,
    limit: int = ALL_LIMIT,
) -> dict:
    args = ["--root", str(root), "select"]
    for key, value in fields.items():
        args += ["--field", f"{key}={value}"]
    if contains is not None:
        args += ["--contains", contains]
    args += ["--limit", str(limit)]
    reply = scenario.json(args, label="select", charge="searches")
    total = reply.get("total")
    ids = reply.get("ids")
    if type(total) is not int or total < 0:
        raise CongressError("select returned an invalid total")
    if not isinstance(ids, list) or any(not isinstance(item, str) for item in ids):
        raise CongressError("select returned invalid ids")
    if len(ids) != min(limit, total):
        raise CongressError("select returned an unexpected number of ids")
    if len(set(ids)) != len(ids):
        raise CongressError("select returned duplicate ids")
    return {"at": reply.get("at"), "total": total, "ids": list(ids)}


def _page_groups(
    scenario: _Scenario,
    root: Path,
    fields: dict[str, str],
    by: str,
    page_size: int,
) -> dict:
    if type(page_size) is not int or page_size <= 0:
        raise CongressError("page size must be a positive integer")
    offset = 0
    pages = 0
    counts: dict[str, int] = {}
    matched = missing = total_groups = None
    while True:
        args = ["--root", str(root), "groups"]
        for key, value in fields.items():
            args += ["--field", f"{key}={value}"]
        args += [
            "--by",
            by,
            "--offset",
            str(offset),
            "--limit",
            str(page_size),
        ]
        reply = scenario.json(args, label="groups", charge="searches")
        pages += 1
        page_matched = reply.get("matched")
        page_missing = reply.get("missing")
        page_groups = reply.get("total_groups")
        for name, value in (
            ("matched", page_matched),
            ("missing", page_missing),
            ("total_groups", page_groups),
        ):
            if type(value) is not int or value < 0:
                raise CongressError(f"groups returned an invalid {name}")
        if matched is None:
            matched, missing, total_groups = page_matched, page_missing, page_groups
        elif (page_matched, page_missing, page_groups) != (
            matched,
            missing,
            total_groups,
        ):
            raise CongressError("groups totals changed between pages")
        page = reply.get("counts")
        if not isinstance(page, list):
            raise CongressError("groups returned invalid counts")
        if len(page) > page_size:
            raise CongressError("groups returned a page larger than its limit")
        if total_groups == 0:
            if page:
                raise CongressError("groups returned counts for an empty group set")
            break
        if not page:
            raise CongressError("groups page ended before total_groups")
        for entry in page:
            if (
                not isinstance(entry, list)
                or len(entry) != 2
                or not isinstance(entry[0], str)
                or type(entry[1]) is not int
                or entry[1] < 0
            ):
                raise CongressError("groups returned a malformed count entry")
            key, count = entry
            if key in counts:
                raise CongressError("groups returned a duplicate group key")
            counts[key] = count
            offset += 1
        if offset >= total_groups:
            break
    if len(counts) != total_groups:
        raise CongressError("group pages did not cover every total_groups entry")
    if sum(counts.values()) + missing != matched:
        raise CongressError("group counts and missing do not sum to matched")
    return {
        "matched": matched,
        "missing": missing,
        "total_groups": total_groups,
        "counts": counts,
        "pages": pages,
    }


def _execute(
    binary,
    *,
    prepared: Path,
    recipe: Path,
    prepared_digest: str,
    expected_digest: str,
    page_size: int,
    work: Path,
    command,
    charge,
    write_raw,
):
    work.mkdir(parents=True)
    scenario = _Scenario(binary, work, command, charge, write_raw)
    root = work / "root"
    pins_dir = work / "pins"
    pins_dir.mkdir()

    pin = scenario.json(
        ["--root", str(root), "build", str(recipe), str(prepared)],
        label="build",
    )
    pin_file = _write_json(pins_dir / "built.json", pin)
    describe = scenario.json(["--root", str(root), "describe"], label="describe")
    current = describe.get("current")
    if current != pin:
        raise CongressError("built pin is not the current pin")

    map_reply = scenario.json(
        [
            "--root",
            str(root),
            "map",
            "--group-by",
            "owner",
            "--time-by",
            "transaction_date",
        ],
        label="map",
        charge="searches",
    )
    if map_reply.get("at") != pin:
        raise CongressError("map projection is not at the built pin")
    map_by_id = {
        item["document"]: item for item in map_reply.get("documents", [])
    }

    kind_groups = _page_groups(scenario, root, {}, "kind", page_size)
    trading_members = _page_groups(
        scenario, root, {"kind": "trade"}, "member_id", page_size
    )

    # Khanna's dated floor speech, found through the declared company terms.
    speech_fields = {
        "kind": "speech",
        "common_name": "Ro Khanna",
        "date": "2025-06-10",
    }
    speech_date = _select(scenario, root, speech_fields)
    speech_terms = []
    speech_union: set[str] = set()
    for term in COMPANY_TERMS:
        found = _select(scenario, root, speech_fields, contains=term)
        speech_terms.append({"term": term, "total": found["total"], "ids": found["ids"]})
        speech_union.update(found["ids"])
    speech_ids = sorted(speech_union)
    speeches = []
    for doc_id in speech_ids:
        map_doc = map_by_id.get(doc_id)
        if map_doc is None:
            raise CongressError("speech document is missing from the map")
        opened = scenario.open_document(
            root, pin_file, pin["revision"], doc_id, map_doc["record_hash"]
        )
        text = opened["text"]
        companies_present = {term: term in text for term in COMPANY_TERMS}
        speeches.append(
            {
                "document": doc_id,
                "title": opened["metadata"].get("title", ""),
                "date": opened["metadata"].get("date"),
                "common_name": opened["metadata"].get("common_name"),
                "origin": opened["origin"],
                "record_hash": opened["record_hash"],
                "text_hash": opened["text_hash"],
                "excerpt": text[:300],
                "companies_present": companies_present,
                "all_companies_present": all(companies_present.values()),
            }
        )

    # Khanna's trades in the five issuers, with owners and dates from both
    # paged group counts and exact per-document map metadata.
    khanna_fields = {"kind": "trade", "common_name": "Ro Khanna"}
    issuer_groups = _page_groups(scenario, root, khanna_fields, "issuer", page_size)
    issuers = []
    issuer_totals: dict[str, int] = {}
    per_document_issuer: dict[str, str] = {}
    owner_counts: dict[str, int] = {}
    owner_missing = 0
    date_counts: dict[str, int] = {}
    date_missing = 0
    total_trades = 0
    for issuer in KHANNA_ISSUERS:
        fields = {
            "kind": "trade",
            "common_name": "Ro Khanna",
            "issuer": issuer,
        }
        selected = _select(scenario, root, fields)
        owners = _page_groups(scenario, root, fields, "owner", page_size)
        dates = _page_groups(scenario, root, fields, "transaction_date", page_size)
        expected_count = issuer_groups["counts"].get(issuer, 0)
        if not (
            selected["total"] == owners["matched"] == dates["matched"] == expected_count
        ):
            raise CongressError(f"issuer {issuer} totals disagree across views")
        for key, count in owners["counts"].items():
            owner_counts[key] = owner_counts.get(key, 0) + count
        owner_missing += owners["missing"]
        for key, count in dates["counts"].items():
            date_counts[key] = date_counts.get(key, 0) + count
        date_missing += dates["missing"]
        total_trades += selected["total"]
        issuer_totals[issuer] = selected["total"]
        for doc_id in selected["ids"]:
            if doc_id in per_document_issuer:
                raise CongressError("trade document appears under two issuers")
            per_document_issuer[doc_id] = issuer
        issuers.append(
            {
                "issuer": issuer,
                "total": selected["total"],
                "ids": selected["ids"],
                "owner_groups": owners,
                "date_groups": dates,
            }
        )

    trades = []
    detail_owners: dict[str, int] = {}
    detail_owner_missing = 0
    detail_dates: dict[str, int] = {}
    detail_date_missing = 0
    for doc_id in sorted(per_document_issuer):
        map_doc = map_by_id.get(doc_id)
        if map_doc is None:
            raise CongressError("trade document is missing from the map")
        owner = map_doc.get("group")
        date = map_doc.get("time")
        if owner is None:
            detail_owner_missing += 1
        else:
            detail_owners[owner] = detail_owners.get(owner, 0) + 1
        if date is None:
            detail_date_missing += 1
        else:
            detail_dates[date] = detail_dates.get(date, 0) + 1
        trades.append(
            {
                "document": doc_id,
                "issuer": per_document_issuer[doc_id],
                "date": date,
                "owner": owner,
                "origin": map_doc.get("origin"),
                "record_hash": map_doc.get("record_hash"),
            }
        )
    if (
        detail_owners != owner_counts
        or detail_owner_missing != owner_missing
        or detail_dates != date_counts
        or detail_date_missing != date_missing
    ):
        raise CongressError("per-document trade metadata disagrees with group counts")

    # Carter's exact term search, limited page, and nearby drug/price matches.
    carter_fields = {"kind": "speech", "common_name": "Buddy Carter"}
    carter_limited = _select(scenario, root, carter_fields, limit=1)
    carter_full = _select(scenario, root, carter_fields)
    carter_terms = []
    for term in CARTER_EXACT_TERMS:
        found = _select(scenario, root, carter_fields, contains=term)
        carter_terms.append({"term": term, "total": found["total"], "ids": found["ids"]})
    all_terms_zero = all(item["total"] == 0 for item in carter_terms)

    drug_hits: dict[str, list[str]] = {}
    for term in DRUG_STEMS:
        found = _select(scenario, root, carter_fields, contains=term)
        for doc_id in found["ids"]:
            drug_hits.setdefault(doc_id, []).append(term)
    price_hits: dict[str, list[str]] = {}
    for term in PRICE_STEMS:
        found = _select(scenario, root, carter_fields, contains=term)
        for doc_id in found["ids"]:
            price_hits.setdefault(doc_id, []).append(term)
    nearby_ids = sorted(set(drug_hits) & set(price_hits))
    if not set(nearby_ids) <= set(carter_full["ids"]):
        raise CongressError("nearby match is outside Carter's matched speeches")
    nearby = []
    for doc_id in nearby_ids:
        map_doc = map_by_id.get(doc_id)
        if map_doc is None:
            raise CongressError("nearby speech is missing from the map")
        opened = scenario.open_document(
            root, pin_file, pin["revision"], doc_id, map_doc["record_hash"]
        )
        nearby.append(
            {
                "document": doc_id,
                "title": opened["metadata"].get("title", ""),
                "date": opened["metadata"].get("date"),
                "common_name": opened["metadata"].get("common_name"),
                "drug_terms": sorted(drug_hits[doc_id]),
                "price_terms": sorted(price_hits[doc_id]),
                "excerpt": opened["text"][:300],
                "origin": opened["origin"],
                "record_hash": opened["record_hash"],
                "text_hash": opened["text_hash"],
            }
        )

    # A known key outside the match is a true zero; an unknown key refuses.
    true_zero_fields = {"kind": "speech", "scanned_form": "yes"}
    zero = _select(scenario, root, true_zero_fields, limit=10)
    true_zero = {
        "fields": true_zero_fields,
        "total": zero["total"],
        "ids": zero["ids"],
        "is_zero": zero["total"] == 0 and zero["ids"] == [],
        "refused": False,
    }
    unknown_result = scenario.raw(
        [
            "--root",
            str(root),
            "select",
            "--field",
            "not_a_real_field=x",
            "--limit",
            "1",
        ],
        charge="searches",
    )
    unknown_message = unknown_result.stderr.decode("utf-8", errors="replace").strip()
    unknown_key = {
        "fields": ["not_a_real_field=x"],
        "exit": unknown_result.returncode,
        "message": unknown_message,
        "refused": unknown_result.returncode != 0,
        "mentions_unknown": "unknown" in unknown_message.lower(),
    }

    missing_values = {
        "kind": kind_groups["missing"],
        "trading_members": trading_members["missing"],
        "khanna_issuer": issuer_groups["missing"],
        "khanna_owner": owner_missing,
        "khanna_date": date_missing,
    }

    return {
        "case": "congress",
        "prepared": {
            "sha256": prepared_digest,
            "expected_sha256": expected_digest,
            "matches": prepared_digest == expected_digest,
        },
        "pins": {"built": pin, "current": current},
        "describe": describe,
        "kind_groups": kind_groups,
        "trading_members": trading_members,
        "khanna_speech": {
            "date_total": speech_date["total"],
            "term_hits": speech_terms,
            "ids": speech_ids,
            "speeches": speeches,
        },
        "khanna_trades": {
            "issuer_groups": issuer_groups,
            "issuers": issuers,
            "issuer_totals": issuer_totals,
            "total": total_trades,
            "owner_counts": owner_counts,
            "owner_missing": owner_missing,
            "owner_blank": owner_counts.get("", 0),
            "date_counts": date_counts,
            "date_missing": date_missing,
            "trades": trades,
        },
        "carter": {
            "limited": {
                "total": carter_limited["total"],
                "returned": len(carter_limited["ids"]),
                "ids": carter_limited["ids"],
                "matched_exceeds_returned": carter_limited["total"]
                > len(carter_limited["ids"]),
            },
            "full": {
                "total": carter_full["total"],
                "returned": len(carter_full["ids"]),
                "ids": carter_full["ids"],
            },
            "searched": carter_full["total"],
            "term_hits": carter_terms,
            "all_terms_zero": all_terms_zero,
            "nearby": nearby,
            "nearby_count": len(nearby),
        },
        "true_zero": true_zero,
        "unknown_key": unknown_key,
        "missing_values": missing_values,
    }


def _redacted(observations: dict) -> dict:
    kind = observations["kind_groups"]
    members = observations["trading_members"]
    speech = observations["khanna_speech"]
    trades = observations["khanna_trades"]
    issuers = trades["issuer_groups"]
    carter = observations["carter"]
    return {
        "case": "congress",
        "prepared": {
            "sha256": observations["prepared"]["sha256"],
            "matches": observations["prepared"]["matches"],
        },
        "pins": {
            "built": observations["pins"]["built"].get("revision"),
            "current": (
                observations["pins"]["current"].get("revision")
                if observations["pins"]["current"]
                else None
            ),
        },
        "describe": {
            "missing_media": observations["describe"].get("missing_media"),
            "revision_count": len(observations["describe"].get("revisions", [])),
        },
        "kind_groups": {
            "matched": kind["matched"],
            "missing": kind["missing"],
            "total_groups": kind["total_groups"],
            "pages": kind["pages"],
        },
        "trading_members": {
            "matched": members["matched"],
            "missing": members["missing"],
            "total_groups": members["total_groups"],
            "pages": members["pages"],
        },
        "khanna_speech": {
            "date_total": speech["date_total"],
            "matched": len(speech["ids"]),
            "terms": len(speech["term_hits"]),
            "term_totals": [item["total"] for item in speech["term_hits"]],
            "all_companies_present": all(
                item["all_companies_present"] for item in speech["speeches"]
            )
            if speech["speeches"]
            else False,
        },
        "khanna_trades": {
            "issuer_groups": {
                "matched": issuers["matched"],
                "missing": issuers["missing"],
                "total_groups": issuers["total_groups"],
                "pages": issuers["pages"],
            },
            "issuer_count": len(trades["issuers"]),
            "issuer_totals": [item["total"] for item in trades["issuers"]],
            "total": trades["total"],
            "owners": len(trades["owner_counts"]),
            "owner_missing": trades["owner_missing"],
            "owner_blank": trades["owner_blank"],
            "dates": len(trades["date_counts"]),
            "date_missing": trades["date_missing"],
            "trades": len(trades["trades"]),
        },
        "carter": {
            "limited": {
                "total": carter["limited"]["total"],
                "returned": carter["limited"]["returned"],
                "matched_exceeds_returned": carter["limited"][
                    "matched_exceeds_returned"
                ],
            },
            "full": {
                "total": carter["full"]["total"],
                "returned": carter["full"]["returned"],
            },
            "searched": carter["searched"],
            "terms": len(carter["term_hits"]),
            "all_terms_zero": carter["all_terms_zero"],
            "exact_hits": sum(item["total"] for item in carter["term_hits"]),
            "nearby_count": carter["nearby_count"],
        },
        "true_zero": {
            "total": observations["true_zero"]["total"],
            "is_zero": observations["true_zero"]["is_zero"],
            "refused": observations["true_zero"]["refused"],
        },
        "unknown_key": {
            "exit": observations["unknown_key"]["exit"],
            "refused": observations["unknown_key"]["refused"],
            "mentions_unknown": observations["unknown_key"]["mentions_unknown"],
        },
        "missing_values": dict(observations["missing_values"]),
    }


def run_case(
    binary,
    *,
    prepared,
    recipe,
    work,
    expected_sha256=None,
    page_size=100,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run the synthetic Congress case against ``binary`` and return observations.

    ``prepared`` and ``recipe`` are explicit input paths.  ``expected_sha256``
    defaults to the registered ``case.congress.prepared_sha256`` pin and is
    checked before any work directory exists.  ``work`` must be new or empty;
    all roots and pins are written beneath it.  ``command``, ``charge`` and
    ``write_raw`` default to local subprocess execution and no-ops; a trial
    scenario passes the context's methods instead.  ``detailed`` returns raw
    observations for the explicit scenario CLI and tests; otherwise the result
    is redacted and detailed observations are written through ``write_raw``
    when supplied.
    """
    if not Path(binary).is_file():
        raise CongressError("candidate binary is missing")
    if not os.access(binary, os.X_OK):
        raise CongressError("candidate binary is not executable")
    prepared_path = _input_path(prepared, "prepared")
    recipe_path = _input_path(recipe, "recipe")
    if expected_sha256 is None:
        expected = registered_prepared_sha256()
    else:
        expected = _validate_digest(expected_sha256, "expected digest")
    digest = _sha256_file(prepared_path)
    if digest != expected:
        raise CongressError(
            f"prepared digest mismatch: expected {expected}, got {digest}"
        )
    if type(page_size) is not int or page_size <= 0:
        raise CongressError("page size must be a positive integer")
    work_path = Path(work)
    if work_path.exists():
        if not work_path.is_dir() or any(work_path.iterdir()):
            raise CongressError("work directory must be new or empty")
    local = _LocalCommand(work_path)
    observations = _execute(
        binary,
        prepared=prepared_path,
        recipe=recipe_path,
        prepared_digest=digest,
        expected_digest=expected,
        page_size=page_size,
        work=work_path,
        command=command or local,
        charge=charge,
        write_raw=write_raw,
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
    """Trial scenario entry point using only the context's public surface.

    ``prepared`` and ``recipe`` assets are required.  When an
    ``expected-sha256`` asset is present its text overrides the registered pin
    so a synthetic fixture can bind its own digest; otherwise the registered
    ``case.congress.prepared_sha256`` pin is enforced.
    """
    for name in ("prepared", "recipe"):
        if name not in ctx.assets:
            raise CongressError(f"missing asset: {name}")
    expected = None
    if "expected-sha256" in ctx.assets:
        expected = Path(ctx.assets["expected-sha256"]).read_text(
            encoding="utf-8"
        ).strip()
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise CongressError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        prepared=ctx.assets["prepared"],
        recipe=ctx.assets["recipe"],
        work=work,
        expected_sha256=expected,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="run the synthetic Congress scenario")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--prepared", required=True)
    run_parser.add_argument("--recipe", required=True)
    run_parser.add_argument("--expected-sha256")
    run_parser.add_argument("--page-size", type=int, default=100)
    run_parser.add_argument("--work", required=True)
    args = parser.parse_args(argv)
    try:
        result = run_case(
            args.binary,
            prepared=args.prepared,
            recipe=args.recipe,
            expected_sha256=args.expected_sha256,
            page_size=args.page_size,
            work=args.work,
            detailed=True,
        )
    except TrialError as error:
        print(f"congress: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
