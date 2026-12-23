"""Synthetic QUIC record workflow: join minutes and mail, verify sentences and
refresh a pinned highlight after an edit.

This module is a scenario owner for :mod:`trials`.  It accepts explicit input
paths for two prepared JSONL corpora (mail and meeting notes), their recipes,
an edited copy of the mail input and a candidate ``ceek`` binary.  It uses
only public candidate commands (``build``, ``describe``, ``map``, ``explore``,
``select``, ``join``, ``claims``, ``open-document``, ``read``, ``verify``,
``keep`` and ``update-journal``) and never reads an input's expected answer.

The scenario records positive observations and rejection evidence:

* a meeting's minutes joined to mail on the live map;
* a limited view of ten documents among a larger match set, with an objection
  outside the first page, so the limited view cannot prove absence;
* source spans for decisions, dates, delays, objections and byte order;
* every extracted claim reopened and checked as a sentence;
* a wrong single-valued date reported as contradicted, not supported;
* absent recordings, transcripts and speech reader named explicitly;
* an edit producing a new revision while the old pin keeps its exact highlight,
  a stale record hash and a stale citation are refused, and the kept-query
  journal flags the old finding; restoring the input returns the original pin.

Run from the repository root with explicit paths::

    python3 quality/rewrite/quic.py run \\
        --binary rewrite/target/debug/ceek \\
        --mail /tmp/case/mail.jsonl \\
        --mail-edited /tmp/case/mail-edited.jsonl \\
        --notes /tmp/case/notes.jsonl \\
        --mail-recipe /tmp/case/mail.recipe.json \\
        --notes-recipe /tmp/case/notes.recipe.json \\
        --work /tmp/case/work

The command prints one detailed JSON observation object to stdout.  When
called as a trial scenario, ``run(ctx)`` writes the detailed observations to
the private raw directory and returns only counts, pins, hashes and flags so
raw corpus text never enters the redacted summary.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError


class QuicError(TrialError):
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
            raise QuicError("candidate command timed out") from None
        except OSError as error:
            raise QuicError(f"candidate command could not start: {type(error).__name__}") from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise QuicError(f"candidate command exited with code {result.returncode}")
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
        raise QuicError(f"missing {label} input")
    return path.resolve()


def _command_label(args) -> str:
    values = [str(arg) for arg in args]
    if len(values) >= 3 and values[0] == "--root":
        return values[2]
    return values[0] if values else "candidate"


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

    def raw(self, args, *, label=None, charge=None):
        if charge is not None:
            self.charge(charge)
        argv = [str(self.binary), *[str(arg) for arg in args]]
        result = self.command(
            argv,
            cwd=self.work,
            env=_clean_env(),
            timeout=60,
            check=False,
        )
        return result

    def json(self, args, *, label=None, charge=None):
        result = self.raw(args, label=label, charge=charge)
        name = label or _command_label(args)
        if result.returncode != 0:
            raise QuicError(f"candidate command {name} exited with code {result.returncode}")
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise QuicError(f"candidate command {name} returned invalid JSON") from None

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


def _map_document(map_reply: dict, document: str) -> dict:
    for item in map_reply.get("documents", []):
        if item.get("document") == document:
            return item
    raise QuicError(f"document {document} is missing from the map projection")


def _claim_observations(scenario: _Scenario, root, root_label, pin, pin_file, map_reply, claims_reply):
    observations = []
    for claim in claims_reply.get("claims", []):
        citation = claim["citation"]
        document = citation["document"]
        map_doc = _map_document(map_reply, document)
        opened = scenario.open_document(
            root,
            root_label,
            pin_file,
            pin["revision"],
            document,
            map_doc["record_hash"],
        )
        text = opened["text"]
        start = citation["start"]
        end = citation["end"]
        highlight_ok = isinstance(start, int) and isinstance(end, int) and text[start:end] == claim["quote"]
        observations.append(
            {
                "root": root_label,
                "field": claim["fact"]["field"],
                "subject": claim["fact"]["subject"],
                "value": claim["fact"]["value"],
                "document": document,
                "date": map_doc.get("time"),
                "origin": claim["origin"],
                "custody": claim["custody"],
                "quote": claim["quote"],
                "start": start,
                "end": end,
                "highlight_ok": highlight_ok,
                "record_hash": map_doc["record_hash"],
                "text_hash": claim["text_hash"],
                "citation": citation,
            }
        )
    return observations


def _verify_claims(scenario: _Scenario, root, root_label, pin_file, claims):
    statements = [
        {
            "text": claim["quote"],
            "claim": {
                "subject": claim["subject"],
                "field": claim["field"],
                "value": claim["value"],
            },
            "witnesses": [claim["citation"]],
        }
        for claim in claims
    ]
    path = _write_json(scenario.work / f"verify-{root_label}.json", statements)
    reply = scenario.json(
        ["--root", str(root), "verify", str(path), "--at", str(pin_file)],
        label="verify",
    )
    results = reply.get("statements", [])
    all_reopened = bool(results) and all(item.get("reopening") == "reopened" for item in results)
    all_supported = bool(results) and all(item.get("support") == "Supported" for item in results)
    witness_quotes_match = True
    for claim, result in zip(claims, results):
        witnesses = result.get("witnesses", [])
        if not witnesses or witnesses[0].get("quote") != claim["quote"]:
            witness_quotes_match = False
    if claims and not (all_reopened and all_supported and witness_quotes_match):
        raise QuicError(f"claims for {root_label} did not all reopen and verify")
    return {
        "all_reopened": all_reopened,
        "all_supported": all_supported,
        "witness_quotes_match": witness_quotes_match,
        "statements": results,
        "coverage": reply.get("coverage"),
        "missing_coverage": reply.get("missing_coverage", []),
    }


def _execute(
    binary,
    *,
    mail,
    mail_edited,
    notes,
    mail_recipe,
    notes_recipe,
    work: Path,
    command,
    charge,
    write_raw,
):
    if work.exists():
        if not work.is_dir() or any(work.iterdir()):
            raise QuicError("work directory must be new or empty")
    else:
        work.mkdir(parents=True)
    scenario = _Scenario(binary, work, command, charge, write_raw)
    mail_root = work / "mail-root"
    notes_root = work / "notes-root"
    pins_dir = work / "pins"
    pins_dir.mkdir()

    # Build two independent roots from explicit prepared-record inputs.
    mail_pin = scenario.json(
        ["--root", str(mail_root), "build", str(mail_recipe), str(mail)],
        label="build",
    )
    notes_pin = scenario.json(
        ["--root", str(notes_root), "build", str(notes_recipe), str(notes)],
        label="build",
    )
    mail_pin_file = _write_json(pins_dir / "mail-initial.json", mail_pin)
    notes_pin_file = _write_json(pins_dir / "notes.json", notes_pin)

    mail_describe = scenario.json(
        ["--root", str(mail_root), "describe"], label="describe"
    )
    notes_describe = scenario.json(
        ["--root", str(notes_root), "describe"], label="describe"
    )
    mail_map = scenario.json(
        [
            "--root",
            str(mail_root),
            "map",
            "--group-by",
            "thread",
            "--time-by",
            "date",
        ],
        label="map",
    )
    notes_map = scenario.json(
        [
            "--root",
            str(notes_root),
            "map",
            "--group-by",
            "meeting",
            "--time-by",
            "date",
        ],
        label="map",
    )
    mail_map_by_id = {item["document"]: item for item in mail_map.get("documents", [])}
    notes_map_by_id = {item["document"]: item for item in notes_map.get("documents", [])}

    # Limited and complete views over the same pinned mail corpus.
    limited = scenario.json(
        [
            "--root",
            str(mail_root),
            "explore",
            "--contains",
            "Seoul",
            "--by",
            "thread",
            "--limit",
            "10",
        ],
        label="explore",
        charge="searches",
    )
    full = scenario.json(
        [
            "--root",
            str(mail_root),
            "select",
            "--contains",
            "Seoul",
            "--limit",
            "10000",
        ],
        label="select",
        charge="searches",
    )
    objection_hits = scenario.json(
        [
            "--root",
            str(mail_root),
            "explore",
            "--contains",
            "Objection:",
            "--limit",
            "10000",
        ],
        label="explore",
        charge="searches",
    )
    byte_order_hits = scenario.json(
        [
            "--root",
            str(mail_root),
            "explore",
            "--contains",
            "Byte order:",
            "--limit",
            "10000",
        ],
        label="explore",
        charge="searches",
    )
    transcript_hits = scenario.json(
        [
            "--root",
            str(notes_root),
            "select",
            "--field",
            "kind=transcript",
            "--limit",
            "10000",
        ],
        label="select",
        charge="searches",
    )
    minutes_hits = scenario.json(
        [
            "--root",
            str(notes_root),
            "select",
            "--field",
            "kind=minutes",
            "--limit",
            "10000",
        ],
        label="select",
        charge="searches",
    )
    join = scenario.json(
        [
            "join",
            str(mail_root),
            str(notes_root),
            "--left-field",
            "meeting",
            "--right-field",
            "meeting",
            "--offset",
            "0",
            "--limit",
            "100000",
        ],
        label="join",
        charge="searches",
    )

    limited_ids = [item["document"] for item in limited.get("documents", [])]
    full_ids = list(full.get("ids", []))
    objection_ids = [item["document"] for item in objection_hits.get("documents", [])]
    minutes_ids = list(minutes_hits.get("ids", []))
    objection_in_limited = any(item in limited_ids for item in objection_ids)
    objection_in_full = bool(objection_ids) and all(item in full_ids for item in objection_ids)
    objection_edges = [
        edge
        for edge in join.get("edges", [])
        if edge.get("left") in objection_ids and edge.get("right") in minutes_ids
    ]

    # Claims and exact source spans from both roots.
    mail_claims_reply = scenario.json(
        ["--root", str(mail_root), "claims"], label="claims"
    )
    notes_claims_reply = scenario.json(
        ["--root", str(notes_root), "claims"], label="claims"
    )
    mail_claims = _claim_observations(
        scenario,
        mail_root,
        "mail",
        mail_pin,
        mail_pin_file,
        mail_map,
        mail_claims_reply,
    )
    notes_claims = _claim_observations(
        scenario,
        notes_root,
        "notes",
        notes_pin,
        notes_pin_file,
        notes_map,
        notes_claims_reply,
    )
    if not all(item["highlight_ok"] for item in [*mail_claims, *notes_claims]):
        raise QuicError("a claim span did not highlight its exact quote")

    mail_verify = _verify_claims(
        scenario, mail_root, "mail", mail_pin_file, mail_claims
    )
    notes_verify = _verify_claims(
        scenario, notes_root, "notes", notes_pin_file, notes_claims
    )

    # A wrong value on a single-valued field must be contradicted, not credited.
    date_claims = [item for item in notes_claims if item["field"] == "record.date"]
    wrong_date = None
    if date_claims:
        base = date_claims[0]
        wrong_statement = {
            "text": base["quote"],
            "claim": {
                "subject": base["subject"],
                "field": base["field"],
                "value": "1999-01-01",
            },
            "witnesses": [base["citation"]],
        }
        wrong_path = _write_json(work / "verify-wrong-date.json", [wrong_statement])
        wrong_reply = scenario.json(
            [
                "--root",
                str(notes_root),
                "verify",
                str(wrong_path),
                "--at",
                str(notes_pin_file),
            ],
            label="verify",
        )
        wrong_result = wrong_reply["statements"][0]
        wrong_date = {
            "support": wrong_result["support"],
            "reopening": wrong_result["reopening"],
            "citation": wrong_result["witnesses"][0]["citation"],
            "claim": wrong_statement["claim"],
            "quote": base["quote"],
        }
        if wrong_date["support"] != "Contradicted":
            raise QuicError("wrong single-valued date was not contradicted")

    # Objection and byte-order observations with exact spans.
    objection = {
        "hits": objection_hits.get("matched", 0),
        "ids": objection_ids,
        "in_limited": objection_in_limited,
        "in_full": objection_in_full,
        "edges": objection_edges,
        "joined_to_minutes": bool(objection_edges),
    }
    objection_claims = [
        item for item in mail_claims if item["field"] == "record.objection"
    ]
    if objection_claims:
        first = objection_claims[0]
        objection.update(
            {
                "document": first["document"],
                "date": first["date"],
                "quote": first["quote"],
                "start": first["start"],
                "end": first["end"],
                "highlight_ok": first["highlight_ok"],
                "origin": first["origin"],
                "custody": first["custody"],
            }
        )
    byte_order = sorted(
        [item for item in mail_claims if item["field"] == "record.byte_order"],
        key=lambda item: (item["date"] or "", item["document"], item["start"]),
    )

    # Missing media and reader scope.
    notes_ask = scenario.json(
        ["--root", str(notes_root), "ask", "record.date"], label="ask"
    )
    reader = notes_ask.get("answer", {}).get("coverage", {}).get("reader")
    media = {
        "describe_missing_media": notes_describe.get("missing_media"),
        "mail_describe_missing_media": mail_describe.get("missing_media"),
        "recordings": "absent"
        if notes_describe.get("missing_media") == "absent"
        else "present",
        "transcripts": "absent" if transcript_hits.get("total") == 0 else "present",
        "transcript_total": transcript_hits.get("total"),
        "transcript_ids": list(transcript_hits.get("ids", [])),
        "speech_reader": "absent"
        if not reader or "speech" not in str(reader).lower()
        else "present",
        "reader": reader,
    }

    # Keep a query, edit the mail input, rebuild and inspect old/new pins.
    byte_order_claims = [
        item for item in mail_claims if item["field"] == "record.byte_order"
    ]
    if not byte_order_claims:
        raise QuicError("no byte-order claim is available for the edit check")
    old_claim = byte_order_claims[0]
    old_document = old_claim["document"]
    old_map_doc = mail_map_by_id[old_document]
    old_record_hash = old_map_doc["record_hash"]
    old_citation = old_claim["citation"]
    old_citation_file = _write_json(work / "old-citation.json", old_citation)
    journal_path = work / "journal.json"
    keep_reply = scenario.json(
        [
            "--root",
            str(mail_root),
            "keep",
            str(journal_path),
            "byte-order",
            "record.byte_order",
            "--subject",
            "record",
        ],
        label="keep",
    )
    old_receipt = keep_reply["kept"][0]["receipt"]

    edited_pin = scenario.json(
        ["--root", str(mail_root), "build", str(mail_recipe), str(mail_edited)],
        label="build",
    )
    if edited_pin == mail_pin:
        raise QuicError("edited mail input produced the same revision")
    edited_pin_file = _write_json(pins_dir / "mail-edited.json", edited_pin)
    describe_after = scenario.json(
        ["--root", str(mail_root), "describe"], label="describe"
    )
    old_map_after = scenario.json(
        [
            "--root",
            str(mail_root),
            "map",
            "--at",
            str(mail_pin_file),
            "--group-by",
            "thread",
            "--time-by",
            "date",
        ],
        label="map",
    )
    new_map_after = scenario.json(
        [
            "--root",
            str(mail_root),
            "map",
            "--group-by",
            "thread",
            "--time-by",
            "date",
        ],
        label="map",
    )
    old_doc_after = _map_document(old_map_after, old_document)
    new_doc_after = _map_document(new_map_after, old_document)
    current_pin = describe_after.get("current")
    stale_view = bool(
        current_pin and old_map_after["at"]["revision"] != current_pin["revision"]
    )

    old_opened = scenario.open_document(
        mail_root,
        "mail",
        mail_pin_file,
        mail_pin["revision"],
        old_document,
        old_record_hash,
        cache=False,
    )
    old_text = old_opened["text"]
    old_start = old_citation["start"]
    old_end = old_citation["end"]
    old_highlight_ok = old_text[old_start:old_end] == old_claim["quote"]

    new_record_hash = new_doc_after["record_hash"]
    new_opened = scenario.open_document(
        mail_root,
        "mail",
        edited_pin_file,
        edited_pin["revision"],
        old_document,
        new_record_hash,
        cache=False,
    )
    new_claims_reply = scenario.json(
        ["--root", str(mail_root), "claims"], label="claims"
    )
    new_claim = next(
        (
            item
            for item in new_claims_reply.get("claims", [])
            if item["fact"]["field"] == "record.byte_order"
            and item["citation"]["document"] == old_document
        ),
        None,
    )
    if new_claim is None:
        raise QuicError("edited document lost its byte-order claim")
    new_text = new_opened["text"]
    new_start = new_claim["citation"]["start"]
    new_end = new_claim["citation"]["end"]
    new_highlight_ok = new_text[new_start:new_end] == new_claim["quote"]

    stale_hash = scenario.raw(
        [
            "--root",
            str(mail_root),
            "open-document",
            "--at",
            str(edited_pin_file),
            old_document,
            old_record_hash,
        ]
    )
    if stale_hash.returncode == 0:
        raise QuicError("stale record hash was accepted at the new pin")
    stale_hash_message = stale_hash.stderr.decode("utf-8", errors="replace").strip()

    stale_statement = {
        "text": old_claim["quote"],
        "claim": {
            "subject": old_claim["subject"],
            "field": old_claim["field"],
            "value": old_claim["value"],
        },
        "witnesses": [old_citation],
    }
    stale_path = _write_json(work / "verify-stale-citation.json", [stale_statement])
    stale_reply = scenario.json(
        [
            "--root",
            str(mail_root),
            "verify",
            str(stale_path),
            "--at",
            str(edited_pin_file),
        ],
        label="verify",
    )
    stale_result = stale_reply["statements"][0]
    stale_witness = stale_result["witnesses"][0]
    if stale_result["reopening"] == "reopened":
        raise QuicError("stale citation reopened at the new pin")
    stale_citation = {
        "reopening": stale_result["reopening"],
        "support": stale_result["support"],
        "citation": stale_witness["citation"],
        "quote": stale_witness.get("quote"),
        "conflicts": stale_result.get("conflicts", []),
    }

    old_read = scenario.json(
        ["--root", str(mail_root), "read", str(old_citation_file)], label="read"
    )
    old_read_matches = old_read.get("quote") == old_claim["quote"]
    if not old_read_matches:
        raise QuicError("old citation did not reopen after the edit")

    update = scenario.json(
        ["--root", str(mail_root), "update-journal", str(journal_path)],
        label="update-journal",
    )
    journal_after = update["journal"]
    kept_after = journal_after["kept"][0]
    finding = next(
        (item for item in journal_after["findings"] if item["receipt"] == old_receipt),
        None,
    )
    journal_changed = bool(update.get("changed"))
    journal_kept_new = kept_after["receipt"]["answer"]["at"] == edited_pin
    journal_flagged = bool(
        finding
        and finding.get("state") == "needs-review"
        and finding.get("source_changed")
        and finding.get("answer_changed")
    )
    if not (journal_changed and journal_kept_new and journal_flagged):
        raise QuicError("journal did not flag the edited source")

    restored_pin = scenario.json(
        ["--root", str(mail_root), "build", str(mail_recipe), str(mail)],
        label="build",
    )
    restore_update = scenario.json(
        ["--root", str(mail_root), "update-journal", str(journal_path)],
        label="update-journal",
    )
    restore_journal = restore_update["journal"]
    restored_kept = restore_journal["kept"][0]["receipt"]
    restored_equals_initial = restored_pin == mail_pin
    restore_cleared = all(
        item["receipt"] != old_receipt for item in restore_journal["findings"]
    )
    if not restored_equals_initial:
        raise QuicError("restoring the original input did not return the original revision")
    if not restore_cleared:
        raise QuicError("restoring the original input did not clear the old finding")

    edit = {
        "old_pin": mail_pin,
        "new_pin": edited_pin,
        "restored_pin": restored_pin,
        "pin_changed": edited_pin != mail_pin,
        "stale_view": stale_view,
        "old_view_at": old_map_after["at"],
        "current_pin": current_pin,
        "old_record_hash": old_record_hash,
        "new_record_hash": new_record_hash,
        "record_hash_changed": old_record_hash != new_record_hash,
        "old_highlight": {
            "quote": old_claim["quote"],
            "start": old_start,
            "end": old_end,
            "highlight_ok": old_highlight_ok,
            "quote_changed": new_claim["quote"] != old_claim["quote"],
        },
        "new_highlight": {
            "quote": new_claim["quote"],
            "start": new_start,
            "end": new_end,
            "highlight_ok": new_highlight_ok,
            "text_hash": new_claim["text_hash"],
        },
        "stale_hash_refused": {
            "exit": stale_hash.returncode,
            "message": stale_hash_message,
            "mismatch": "mismatch" in stale_hash_message.lower(),
        },
        "stale_citation": stale_citation,
        "old_citation_reopened": old_read_matches,
        "old_read_origin": old_read.get("origin"),
        "journal": {
            "changed": journal_changed,
            "kept_pin": kept_after["receipt"]["answer"]["at"],
            "kept_new": journal_kept_new,
            "finding_state": finding.get("state") if finding else None,
            "source_changed": bool(finding and finding.get("source_changed")),
            "answer_changed": bool(finding and finding.get("answer_changed")),
            "flagged": journal_flagged,
        },
        "restore": {
            "pin_equals_initial": restored_equals_initial,
            "kept_pin": restored_kept["answer"]["at"],
            "cleared": restore_cleared,
            "changed": bool(restore_update.get("changed")),
        },
    }

    return {
        "case": "quic",
        "pins": {
            "mail_initial": mail_pin,
            "notes": notes_pin,
            "mail_edited": edited_pin,
            "mail_restored": restored_pin,
        },
        "describe": {"mail": mail_describe, "notes": notes_describe},
        "map": {
            "mail": {
                "at": mail_map.get("at"),
                "documents": len(mail_map.get("documents", [])),
                "groups": len(mail_map.get("groups", [])),
                "missing": mail_map.get("missing"),
            },
            "notes": {
                "at": notes_map.get("at"),
                "documents": len(notes_map.get("documents", [])),
                "groups": len(notes_map.get("groups", [])),
                "missing": notes_map.get("missing"),
            },
        },
        "limited": {
            "at": limited.get("at"),
            "total": limited.get("total"),
            "matched": limited.get("matched"),
            "returned": len(limited_ids),
            "ids": limited_ids,
            "matched_exceeds_returned": (limited.get("matched") or 0)
            > len(limited_ids),
            "objection_in_limited": objection_in_limited,
        },
        "full": {
            "at": full.get("at"),
            "total": full.get("total"),
            "returned": len(full_ids),
            "ids": full_ids,
            "objection_in_full": objection_in_full,
        },
        "join": {
            "left": join.get("left"),
            "right": join.get("right"),
            "total": join.get("total"),
            "left_missing": join.get("left_missing"),
            "right_missing": join.get("right_missing"),
            "left_unmatched": join.get("left_unmatched"),
            "right_unmatched": join.get("right_unmatched"),
            "objection_edges": objection_edges,
            "objection_joined_to_minutes": bool(objection_edges),
        },
        "objection": objection,
        "byte_order": byte_order,
        "byte_order_hits": byte_order_hits.get("matched"),
        "claims": {"mail": mail_claims, "notes": notes_claims},
        "verify": {"mail": mail_verify, "notes": notes_verify},
        "wrong_date": wrong_date,
        "media": media,
        "minutes_ids": minutes_ids,
        "edit": edit,
    }


def _redacted(observations: dict) -> dict:
    claims = observations["claims"]
    all_claims = [*claims["mail"], *claims["notes"]]
    edit = observations["edit"]
    return {
        "case": "quic",
        "pins": {
            name: value.get("revision")
            for name, value in observations["pins"].items()
        },
        "limited": {
            "total": observations["limited"]["total"],
            "matched": observations["limited"]["matched"],
            "returned": observations["limited"]["returned"],
            "matched_exceeds_returned": observations["limited"]["matched_exceeds_returned"],
            "objection_in_limited": observations["limited"]["objection_in_limited"],
        },
        "full": {
            "total": observations["full"]["total"],
            "returned": observations["full"]["returned"],
            "objection_in_full": observations["full"]["objection_in_full"],
        },
        "join": {
            "total": observations["join"]["total"],
            "left_missing": observations["join"]["left_missing"],
            "right_missing": observations["join"]["right_missing"],
            "objection_joined_to_minutes": observations["join"][
                "objection_joined_to_minutes"
            ],
        },
        "objection": {
            "hits": observations["objection"]["hits"],
            "in_limited": observations["objection"]["in_limited"],
            "in_full": observations["objection"]["in_full"],
            "joined_to_minutes": observations["objection"]["joined_to_minutes"],
            "highlight_ok": observations["objection"].get("highlight_ok"),
        },
        "claims": {
            "mail": len(claims["mail"]),
            "notes": len(claims["notes"]),
            "all_highlight": all(item["highlight_ok"] for item in all_claims),
        },
        "verify": {
            "mail_all_reopened": observations["verify"]["mail"]["all_reopened"],
            "mail_all_supported": observations["verify"]["mail"]["all_supported"],
            "notes_all_reopened": observations["verify"]["notes"]["all_reopened"],
            "notes_all_supported": observations["verify"]["notes"]["all_supported"],
            "wrong_date_support": (
                observations["wrong_date"]["support"]
                if observations["wrong_date"]
                else None
            ),
        },
        "media": {
            "describe_missing_media": observations["media"]["describe_missing_media"],
            "recordings": observations["media"]["recordings"],
            "transcripts": observations["media"]["transcripts"],
            "transcript_total": observations["media"]["transcript_total"],
            "speech_reader": observations["media"]["speech_reader"],
            "reader": observations["media"]["reader"],
        },
        "edit": {
            "pin_changed": edit["pin_changed"],
            "stale_view": edit["stale_view"],
            "record_hash_changed": edit["record_hash_changed"],
            "old_highlight_ok": edit["old_highlight"]["highlight_ok"],
            "new_highlight_ok": edit["new_highlight"]["highlight_ok"],
            "stale_hash_refused": edit["stale_hash_refused"]["exit"] != 0,
            "stale_citation_reopening": edit["stale_citation"]["reopening"],
            "old_citation_reopened": edit["old_citation_reopened"],
            "journal_flagged": edit["journal"]["flagged"],
            "restored_equals_initial": edit["restore"]["pin_equals_initial"],
            "restore_cleared": edit["restore"]["cleared"],
        },
    }


def run_case(
    binary,
    *,
    mail,
    mail_edited,
    notes,
    mail_recipe,
    notes_recipe,
    work,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run the synthetic QUIC case against ``binary`` and return observations.

    ``mail``, ``mail_edited``, ``notes``, ``mail_recipe`` and ``notes_recipe``
    are explicit input paths.  ``work`` must be a new or empty directory; all
    roots, pins and journals are written beneath it.  ``command``, ``charge``
    and ``write_raw`` default to local subprocess execution and no-ops; a
    trial scenario passes the context's methods instead.  ``detailed`` returns
    raw observations for the explicit scenario CLI and tests; otherwise the
    result is redacted and detailed observations are written through
    ``write_raw`` when supplied.
    """
    if not Path(binary).is_file():
        raise QuicError("candidate binary is missing")
    if not os.access(binary, os.X_OK):
        raise QuicError("candidate binary is not executable")
    inputs = {
        "mail": _input_path(mail, "mail"),
        "mail-edited": _input_path(mail_edited, "mail-edited"),
        "notes": _input_path(notes, "notes"),
        "mail-recipe": _input_path(mail_recipe, "mail-recipe"),
        "notes-recipe": _input_path(notes_recipe, "notes-recipe"),
    }
    work_path = Path(work)
    if work_path.exists():
        if not work_path.is_dir() or any(work_path.iterdir()):
            raise QuicError("work directory must be new or empty")
    local = _LocalCommand(work_path)
    observations = _execute(
        binary,
        mail=inputs["mail"],
        mail_edited=inputs["mail-edited"],
        notes=inputs["notes"],
        mail_recipe=inputs["mail-recipe"],
        notes_recipe=inputs["notes-recipe"],
        work=work_path,
        command=command or local,
        charge=charge,
        write_raw=write_raw,
    )
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(observations, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        )
    if detailed:
        return observations
    return _redacted(observations)


def run(ctx):
    """Trial scenario entry point using only the context's public surface."""
    required = ("mail", "mail-edited", "notes", "mail-recipe", "notes-recipe")
    for name in required:
        if name not in ctx.assets:
            raise QuicError(f"missing asset: {name}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise QuicError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        mail=ctx.assets["mail"],
        mail_edited=ctx.assets["mail-edited"],
        notes=ctx.assets["notes"],
        mail_recipe=ctx.assets["mail-recipe"],
        notes_recipe=ctx.assets["notes-recipe"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="run the synthetic QUIC scenario")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--mail", required=True)
    run_parser.add_argument("--mail-edited", required=True)
    run_parser.add_argument("--notes", required=True)
    run_parser.add_argument("--mail-recipe", required=True)
    run_parser.add_argument("--notes-recipe", required=True)
    run_parser.add_argument("--work", required=True)
    args = parser.parse_args(argv)
    try:
        result = run_case(
            args.binary,
            mail=args.mail,
            mail_edited=args.mail_edited,
            notes=args.notes,
            mail_recipe=args.mail_recipe,
            notes_recipe=args.notes_recipe,
            work=args.work,
            detailed=True,
        )
    except TrialError as error:
        print(f"quic: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
