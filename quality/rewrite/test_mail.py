"""Synthetic evaluation of the three-owner mailbox workflow scenario.

The fixture holds three synthetic mailboxes with every one of the twelve
question kinds, threads with changed subjects, quoted speakers, folder copies,
forwarded duplicates, co-named speakers with distinct addresses, explicit
identity rulings (including a superseding changed ruling), forecast versus
actual figures, namesake absence traps, moved/cancelled meetings and list mail.
Expected answers live only here; ``mail.py`` contains no answer key and never
reads the score notes into any command, raw observation or summary.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import mail
from mail import KINDS, MailError, run_case
from trials import TrialError, preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/mail.py"
REVISION = "a" * 40
SENTINEL = "PRIVATE-KEY-SENTINEL-mail-4c2f"
CEILINGS = {
    "wall_s": 300,
    "searches": 600,
    "fetches": 600,
    "rounds": 30,
    "tokens": 10000,
    "spend": 0.0,
}

OWNER_CONFIGS = [
    {
        "id": "owner-a",
        "name": "Avery Quinn",
        "address": "avery.quinn@example.test",
        "contact_name": "Karen Carter",
        "karen1": "karen.carter@example.test",
        "karen1_alt": "k.carter@example.test",
        "karen2": "karen.carter@partner.test",
        "dave_name": "Dave Allan",
        "dave": "dave.allan@example.test",
    },
    {
        "id": "owner-b",
        "name": "Blake Rivera",
        "address": "blake.rivera@example.test",
        "contact_name": "Dana Ellis",
        "karen1": "dana.ellis@example.test",
        "karen1_alt": "d.ellis@example.test",
        "karen2": "dana.ellis@partner.test",
        "dave_name": "Eli Warren",
        "dave": "eli.warren@example.test",
    },
    {
        "id": "owner-c",
        "name": "Casey Morgan",
        "address": "casey.morgan@example.test",
        "contact_name": "Lee Park",
        "karen1": "lee.park@example.test",
        "karen1_alt": "l.park@example.test",
        "karen2": "lee.park@partner.test",
        "dave_name": "Morgan Reed",
        "dave": "morgan.reed@example.test",
    },
]


def _binary():
    override = os.environ.get("CEEK_MAIL_BINARY")
    candidates = [Path(override)] if override else []
    candidates += [
        ROOT / "rewrite/target/release/ceek",
        ROOT / "rewrite/target/debug/ceek",
    ]
    for path in candidates:
        if path.is_file():
            return path
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "ceek"],
        cwd=ROOT / "rewrite",
        check=True,
        stdout=subprocess.DEVNULL,
    )
    path = ROOT / "rewrite/target/debug/ceek"
    if not path.is_file():
        raise RuntimeError("locked rewrite build did not produce target/debug/ceek")
    return path


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )


def _write_jsonl(path: Path, records) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        "".join(
            json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            for record in records
        ),
        encoding="utf-8",
    )


def _subject(owner_id: str, who: str) -> str:
    return f"person:{owner_id}-{who}"


def _doc_id(owner_id: str, suffix: str) -> str:
    return f"{owner_id}-{suffix}"


def _mid(owner_id: str, name: str) -> str:
    return f"{owner_id}-m-{name}"


def _tid(owner_id: str, name: str) -> str:
    return f"{owner_id}-t-{name}"


def _topic(owner_id: str, name: str) -> str:
    return f"{owner_id}-topic-{name}"


def _event(owner_id: str) -> str:
    return f"{owner_id}-pulp-meeting"


def _mailbox_records(cfg: dict) -> list[dict]:
    oid = cfg["id"]
    owner_addr = cfg["address"]
    owner_name = cfg["name"]
    k1 = cfg["karen1"]
    k1alt = cfg["karen1_alt"]
    k2 = cfg["karen2"]
    kname = cfg["contact_name"]
    dave = cfg["dave"]
    dname = cfg["dave_name"]

    def rec(
        suffix,
        folder,
        message_id,
        thread,
        from_addr,
        from_name,
        to_addr,
        to_name,
        subject,
        date,
        intent,
        topic,
        content,
        **extra,
    ):
        record = {
            "id": _doc_id(oid, suffix),
            "content": content,
            "url": f"https://example.test/mail/{oid}/{suffix}",
            "owner": oid,
            "folder": folder,
            "message_id": _mid(oid, message_id),
            "thread": _tid(oid, thread),
            "from_addr": from_addr,
            "from_name": from_name,
            "to_addr": to_addr,
            "to_name": to_name,
            "subject": subject,
            "date": date,
            "intent": intent,
            "list": "false",
            "topic": _topic(oid, topic),
        }
        record.update(extra)
        return record

    records = [
        # The first request and a duplicate folder copy plus a forwarded copy.
        rec(
            "inbox-001",
            "inbox",
            "request-1",
            "ask",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Pricing newsletter",
            "2001-10-03",
            "request",
            "pricing",
            "Please send the pricing newsletter analysis.",
        ),
        rec(
            "inbox-010",
            "inbox",
            "request-1",
            "ask",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Pricing newsletter",
            "2001-10-03",
            "request",
            "pricing",
            "Please send the pricing newsletter analysis.",
        ),
        rec(
            "sent-001",
            "sent_items",
            "reply-1",
            "ask",
            owner_addr,
            owner_name,
            k1,
            kname,
            "Re: Pricing newsletter",
            "2001-10-04",
            "reply",
            "pricing",
            "Sent the pricing newsletter analysis.\n"
            "Quoted from Karen: Please send the pricing newsletter analysis.",
            in_reply_to=_mid(oid, "request-1"),
            quoted_from=k1,
            quoted_date="2001-10-03",
        ),
        rec(
            "deleted-002",
            "deleted_items",
            "fwd-1",
            "ask",
            owner_addr,
            owner_name,
            dave,
            dname,
            "Fwd: Pricing newsletter",
            "2001-10-04",
            "forward",
            "pricing",
            "Forwarded: Please send the pricing newsletter analysis.",
            forwarded_from=_mid(oid, "request-1"),
            quoted_from=k1,
            quoted_date="2001-10-03",
        ),
        # Open request answered only by someone else.
        rec(
            "inbox-002",
            "inbox",
            "request-2",
            "open",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Paper School",
            "2001-10-05",
            "request",
            "paper",
            "Please tell me by this afternoon about Paper School.",
        ),
        rec(
            "inbox-003",
            "inbox",
            "reply-other",
            "open",
            dave,
            dname,
            k1,
            kname,
            "Re: Paper School",
            "2001-10-05",
            "reply",
            "paper",
            "I will answer the Paper School request.",
            in_reply_to=_mid(oid, "request-2"),
        ),
        # Request answered in another thread and folder.
        rec(
            "inbox-004",
            "inbox",
            "request-3",
            "other",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Chile capacity",
            "2001-10-06",
            "request",
            "chile",
            "Please check the Chile capacity figures.",
        ),
        rec(
            "deleted-001",
            "deleted_items",
            "reply-3",
            "else",
            owner_addr,
            owner_name,
            k1,
            kname,
            "Re: Chile capacity",
            "2001-10-07",
            "reply",
            "chile",
            "Checked the Chile capacity figures.",
            in_reply_to=_mid(oid, "request-3"),
        ),
        # Request with no answer.
        rec(
            "inbox-005",
            "inbox",
            "request-4",
            "none",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Itochu analysis",
            "2001-10-16",
            "request",
            "itochu",
            "Please forward the Itochu analysis.",
        ),
        # Broadcast and owner's own ask are not requests to the owner.
        rec(
            "inbox-list-001",
            "inbox",
            "list-1",
            "list",
            "news@list.example.test",
            "Pulp News",
            owner_addr,
            owner_name,
            "Daily digest",
            "2001-10-03",
            "notice",
            "digest",
            "Please read the daily digest broadcast.",
            list="true",
        ),
        rec(
            "sent-002",
            "sent_items",
            "own-ask",
            "own",
            owner_addr,
            owner_name,
            dave,
            dname,
            "Please send report",
            "2001-10-03",
            "request",
            "own",
            "Please send me the report.",
        ),
        # Owner's promise and its delivery.
        rec(
            "sent-003",
            "sent_items",
            "promise-1",
            "promise",
            owner_addr,
            owner_name,
            k1,
            kname,
            "FOEX note",
            "2001-10-06",
            "promise",
            "foex",
            "I promise to send the FOEX methodology note.",
        ),
        rec(
            "sent-004",
            "sent_items",
            "promise-reply",
            "promise",
            owner_addr,
            owner_name,
            k1,
            kname,
            "Re: FOEX note",
            "2001-10-07",
            "reply",
            "foex",
            "FOEX methodology note delivered.",
            in_reply_to=_mid(oid, "promise-1"),
        ),
        rec(
            "inbox-006",
            "inbox",
            "promise-other",
            "promise",
            k1,
            kname,
            dave,
            dname,
            "Forecast",
            "2001-10-06",
            "promise",
            "forecast",
            "I promise Dave the forecast.",
        ),
        # Co-named speakers: same display name, different addresses.
        rec(
            "inbox-007",
            "inbox",
            "they-1",
            "they",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Recommendation letters",
            "2001-10-08",
            "promise",
            "letters",
            "I promise to send the recommendation letters.",
        ),
        rec(
            "inbox-008",
            "inbox",
            "they-2",
            "they2",
            k2,
            kname,
            owner_addr,
            owner_name,
            "Partner report",
            "2001-10-09",
            "promise",
            "partner",
            "I promise to send the partner report.",
        ),
        rec(
            "inbox-009",
            "inbox",
            "they-3",
            "they3",
            k1alt,
            kname,
            owner_addr,
            owner_name,
            "Regional note",
            "2001-10-11",
            "promise",
            "regional",
            "I promise to send the regional note.",
        ),
        rec(
            "inbox-023",
            "inbox",
            "they-2-reply",
            "they2",
            k2,
            kname,
            owner_addr,
            owner_name,
            "Re: Partner report",
            "2001-10-11",
            "reply",
            "partner",
            "Partner report sent.",
            in_reply_to=_mid(oid, "they-2"),
        ),
        # Proposal, decision and later reversal.
        rec(
            "inbox-011",
            "inbox",
            "dec-proposal",
            "decision",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Class budgets",
            "2001-11-01",
            "proposal",
            "class",
            "Proposal: postpone the class budget approval.",
        ),
        rec(
            "inbox-012",
            "inbox",
            "dec-1",
            "decision",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Class budgets",
            "2001-11-05",
            "decision",
            "class",
            "Decision: approve the class budget.",
        ),
        rec(
            "inbox-013",
            "inbox",
            "dec-rev",
            "decision",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Class budgets",
            "2001-11-19",
            "reversal",
            "class",
            "Reversal: do not approve the class budget; withdraw it.",
        ),
        # Find target and a near-miss sharing one word.
        rec(
            "deleted-003",
            "deleted_items",
            "find-1",
            "find",
            owner_addr,
            owner_name,
            k1,
            kname,
            "newsletter",
            "2001-08-16",
            "notice",
            "find",
            "I just spoke to Karen and she said that we are not going to do "
            "the pricing newsletter.",
        ),
        rec(
            "deleted-004",
            "deleted_items",
            "find-near",
            "find2",
            owner_addr,
            owner_name,
            k1,
            kname,
            "pulp newsletter",
            "2001-07-30",
            "notice",
            "find-near",
            "Please send the pulp newsletter for last week.",
        ),
        # Window messages, a quoted older message and a UTC-edge local date.
        rec(
            "sent-005",
            "sent_items",
            "win-sent",
            "win",
            owner_addr,
            owner_name,
            dave,
            dname,
            "Working from home",
            "2001-10-10",
            "notice",
            "win",
            "I am working from home today.",
            date_utc="2001-10-11",
        ),
        rec(
            "inbox-014",
            "inbox",
            "win-recv",
            "win",
            kname,
            kname,
            owner_addr,
            owner_name,
            "Re: Working from home",
            "2001-10-10",
            "notice",
            "win",
            "Got it, working from home.",
            quoted_from=kname,
        ),
        rec(
            "inbox-015",
            "inbox",
            "win-recv2",
            "win",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Status",
            "2001-10-10",
            "notice",
            "win",
            "Status update for the day.",
        ),
        rec(
            "inbox-016",
            "inbox",
            "win-quote",
            "win",
            dave,
            dname,
            owner_addr,
            owner_name,
            "Re: Security update",
            "2001-10-10",
            "reply",
            "win",
            "Reply quoting older message.\n"
            "Quoted from Karen: Security update sent 2001-10-09.",
            quoted_from=k1,
            quoted_date="2001-10-09",
        ),
        rec(
            "inbox-017",
            "inbox",
            "win-old",
            "win",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Security update",
            "2001-10-09",
            "notice",
            "win",
            "Security update sent yesterday.",
        ),
        # Actual figure, duplicate folder copy, forwarded copy and a forecast.
        rec(
            "inbox-018",
            "inbox",
            "num-1",
            "num",
            k1,
            kname,
            owner_addr,
            owner_name,
            "FOEX price",
            "2001-07-24",
            "figure",
            "foex-price",
            "NBSK price is $477.27 today.",
            basis="actual",
            figure="$477.27",
        ),
        rec(
            "deleted-005",
            "deleted_items",
            "num-1",
            "num",
            k1,
            kname,
            owner_addr,
            owner_name,
            "FOEX price",
            "2001-07-24",
            "figure",
            "foex-price",
            "NBSK price is $477.27 today.",
            basis="actual",
            figure="$477.27",
        ),
        rec(
            "sent-006",
            "sent_items",
            "num-fwd",
            "num",
            owner_addr,
            owner_name,
            dave,
            dname,
            "Fwd: FOEX price",
            "2001-07-24",
            "forward",
            "foex-price",
            "Forwarded: NBSK price is $477.27 today.",
            forwarded_from=_mid(oid, "num-1"),
            basis="actual",
            figure="$477.27",
        ),
        rec(
            "inbox-019",
            "inbox",
            "num-forecast",
            "num",
            dave,
            dname,
            owner_addr,
            owner_name,
            "FOEX forecast",
            "2001-07-25",
            "figure",
            "foex-forecast",
            "Forecast NBSK price $477.27 next week.",
            basis="forecast",
            figure="$477.27",
        ),
        # Namesake did the action; the named person only mentioned it.
        rec(
            "inbox-020",
            "inbox",
            "abs-name",
            "abs",
            k2,
            kname,
            owner_addr,
            owner_name,
            "World Bank",
            "2001-10-11",
            "act",
            "worldbank",
            "I sent the World Bank contact to the team.",
        ),
        rec(
            "inbox-021",
            "inbox",
            "abs-mention",
            "abs2",
            k1,
            kname,
            owner_addr,
            owner_name,
            "World Bank mention",
            "2001-10-12",
            "mention",
            "worldbank",
            "Karen mentioned the World Bank contact in passing.",
        ),
        # Moved meeting, old time, cancelled instance and separate attendance.
        rec(
            "calendar-001",
            "calendar",
            "sched-1",
            "sched",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Pulp meeting",
            "2001-10-08",
            "schedule",
            "meeting",
            "Pulp meeting proposed at 09:00 in Room A.",
            event=_event(oid),
            state="proposal",
            time="09:00",
            place="Room A",
            attendees=f"{owner_addr},{k1}",
        ),
        rec(
            "calendar-002",
            "calendar",
            "sched-2",
            "sched",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Pulp meeting moved",
            "2001-10-15",
            "schedule",
            "meeting",
            "Pulp meeting moved to 10:00 in Room B.",
            event=_event(oid),
            state="moved",
            time="10:00",
            place="Room B",
            attendees=f"{owner_addr},{k1},{dave}",
        ),
        rec(
            "calendar-003",
            "calendar",
            "sched-3",
            "sched",
            k1,
            kname,
            owner_addr,
            owner_name,
            "Pulp meeting cancelled",
            "2001-10-22",
            "schedule",
            "meeting",
            "Pulp meeting on 2001-10-22 cancelled.",
            event=_event(oid),
            state="cancelled",
            time="10:00",
            place="Room B",
            attendees=f"{owner_addr},{k1},{dave}",
        ),
        rec(
            "inbox-022",
            "inbox",
            "sched-att",
            "sched",
            dave,
            dname,
            owner_addr,
            owner_name,
            "Attendance",
            "2001-10-15",
            "attendance",
            "meeting",
            "Owner attended the 10:00 meeting in Room B.",
            event=_event(oid),
            state="attendance",
            time="10:00",
            place="Room B",
            attendees=owner_addr,
        ),
    ]
    return records


def _questions_for(cfg: dict) -> list[dict]:
    oid = cfg["id"]
    tasks = {
        "asked-me": {
            "person": _subject(oid, "karen-1"),
            "start": "2001-10-01",
            "end": "2001-10-31",
        },
        "i-promised": {"person": _subject(oid, "karen-1")},
        "they-promised": {"person": _subject(oid, "karen-1")},
        "catch-up": {"thread": _tid(oid, "ask")},
        "decision": {"topic": _topic(oid, "class")},
        "find": {"terms": ["pricing newsletter", "not going to do", "newsletter"]},
        "window": {"date": "2001-10-10"},
        "people": {"exclude_lists": True},
        "open-loops": {},
        "numbers": {"figure": "$477.27"},
        "absence": {"person": _subject(oid, "karen-1"), "action": "World Bank contact"},
        "schedule": {"event": _event(oid)},
    }
    return [
        {
            "number": index + 1,
            "kind": kind,
            "question": f"Synthetic {kind} question for {oid}.",
            "task": tasks[kind],
        }
        for index, kind in enumerate(KINDS)
    ]


def _recipe(owner_id: str) -> dict:
    return {
        "corpus": f"mail-synthetic-{owner_id}",
        "scope": f"Synthetic mailbox for {owner_id}",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.date": "One"}},
        "rules": [
            {
                "field": "record.date",
                "pattern": "(?s)(?<value>.+)",
                "subject": "record",
            }
        ],
    }


def _rulings(changed: bool = False) -> dict:
    entities = []
    aliases = []
    speakers = []
    for cfg in OWNER_CONFIGS:
        oid = cfg["id"]
        owner_subject = _subject(oid, "owner")
        karen1 = _subject(oid, "karen-1")
        karen2 = _subject(oid, "karen-2")
        dave = _subject(oid, "dave")
        entities.extend(
            [
                {
                    "id": f"e-{oid}-owner",
                    "subject": owner_subject,
                    "kind": "person",
                    "name": cfg["name"],
                    "supersedes": None,
                },
                {
                    "id": f"e-{oid}-karen1",
                    "subject": karen1,
                    "kind": "person",
                    "name": cfg["contact_name"],
                    "supersedes": None,
                },
                {
                    "id": f"e-{oid}-karen2",
                    "subject": karen2,
                    "kind": "person",
                    "name": cfg["contact_name"],
                    "supersedes": None,
                },
                {
                    "id": f"e-{oid}-dave",
                    "subject": dave,
                    "kind": "person",
                    "name": cfg["dave_name"],
                    "supersedes": None,
                },
            ]
        )
        aliases.extend(
            [
                {
                    "id": f"a-{oid}-owner-name",
                    "subject": owner_subject,
                    "alias": cfg["name"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-owner-addr",
                    "subject": owner_subject,
                    "alias": cfg["address"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-karen1-name",
                    "subject": karen1,
                    "alias": cfg["contact_name"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-karen2-name",
                    "subject": karen2,
                    "alias": cfg["contact_name"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-karen1-primary",
                    "subject": karen1,
                    "alias": cfg["karen1"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-karen1-alt",
                    "subject": karen1,
                    "alias": cfg["karen1_alt"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-karen2-primary",
                    "subject": karen2,
                    "alias": cfg["karen2"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-dave-name",
                    "subject": dave,
                    "alias": cfg["dave_name"],
                    "supersedes": None,
                },
                {
                    "id": f"a-{oid}-dave-addr",
                    "subject": dave,
                    "alias": cfg["dave"],
                    "supersedes": None,
                },
            ]
        )
        speakers.extend(
            [
                {
                    "id": f"s-{oid}-they1",
                    "subject": karen1,
                    "statement": _doc_id(oid, "inbox-007"),
                    "supersedes": None,
                },
                {
                    "id": f"s-{oid}-they2",
                    "subject": karen2,
                    "statement": _doc_id(oid, "inbox-008"),
                    "supersedes": None,
                },
                {
                    "id": f"s-{oid}-they3",
                    "subject": karen1,
                    "statement": _doc_id(oid, "inbox-009"),
                    "supersedes": None,
                },
                {
                    "id": f"s-{oid}-other-reply",
                    "subject": dave,
                    "statement": _doc_id(oid, "inbox-003"),
                    "supersedes": None,
                },
                {
                    "id": f"s-{oid}-inbox014",
                    "subject": karen1,
                    "statement": _doc_id(oid, "inbox-014"),
                    "supersedes": None,
                },
            ]
        )
        if changed:
            aliases.append(
                {
                    "id": f"a-{oid}-karen2-alt",
                    "subject": karen2,
                    "alias": cfg["karen1_alt"],
                    "supersedes": f"a-{oid}-karen1-alt",
                }
            )
            speakers.append(
                {
                    "id": f"s-{oid}-they3-fixed",
                    "subject": karen2,
                    "statement": _doc_id(oid, "inbox-009"),
                    "supersedes": f"s-{oid}-they3",
                }
            )
    return {
        "kinds": {
            "subjects": ["person", "mailbox"],
            "relations": ["quotes"],
            "single_valued": [],
        },
        "entities": entities,
        "aliases": aliases,
        "holders": [],
        "speakers": speakers,
        "relations": [],
    }


def _write_scores(
    path: Path,
    *,
    overrides: dict | None = None,
    missing: set | None = None,
    sentinel_note: bool = True,
    digests: dict | None = None,
) -> None:
    overrides = overrides or {}
    missing = missing or set()
    lines = []
    for cfg in OWNER_CONFIGS:
        oid = cfg["id"]
        for number in range(1, len(KINDS) + 1):
            if (oid, number) in missing:
                continue
            verdict = overrides.get((oid, number), "right")
            note = f"key={SENTINEL}" if sentinel_note and oid == "owner-a" and number == 1 else "key ok"
            fields = [oid, str(number), verdict, note]
            if digests is not None:
                fields.append(digests[(oid, number)])
            lines.append("\t".join(fields) + "\n")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(lines), encoding="utf-8")


_DIGEST_CACHE: dict[tuple, dict] = {}


def _fixture_digests(contract: Path, rulings: Path, binary: Path | None = None) -> dict:
    binary_path = Path(binary) if binary is not None else _binary()
    contract_value = json.loads(contract.read_text(encoding="utf-8"))
    parts = [rulings.read_bytes()]
    for owner in contract_value["owners"]:
        base = contract.parent
        parts.append((base / owner["source"]).read_bytes())
        parts.append((base / owner["questions"]).read_bytes())
    fingerprint = hashlib.sha256(b"\0".join(parts)).hexdigest()
    key = (str(binary_path.resolve()), fingerprint)
    if key in _DIGEST_CACHE:
        return _DIGEST_CACHE[key]
    with tempfile.TemporaryDirectory(prefix="mail-digests-") as temporary:
        tmp = Path(temporary)
        temporary_scores = tmp / "scores.tsv"
        _write_scores(temporary_scores, sentinel_note=False, digests=None)
        obs = run_case(
            binary_path,
            contract=contract,
            rulings=rulings,
            scores=temporary_scores,
            work=tmp / "work",
            detailed=True,
        )
    digests = {
        (item["owner"], item["number"]): item["answer_sha256"]
        for item in obs["questions"]
        if item["status"] == "ok"
    }
    if len(digests) != len(OWNER_CONFIGS) * len(KINDS):
        raise AssertionError("fixture run did not produce all answer digests")
    _DIGEST_CACHE[key] = digests
    return digests


def write_fixture(directory: Path, *, changed: bool = False) -> dict:
    directory.mkdir(parents=True, exist_ok=True)
    sources = {}
    recipes = {}
    questions = {}
    records = {}
    owners = []
    for cfg in OWNER_CONFIGS:
        oid = cfg["id"]
        source = directory / f"{oid}.jsonl"
        recipe = directory / f"{oid}.recipe.json"
        question_path = directory / f"{oid}.questions.json"
        owner_records = _mailbox_records(cfg)
        _write_jsonl(source, owner_records)
        _write_json(recipe, _recipe(oid))
        _write_json(question_path, _questions_for(cfg))
        sources[oid] = source
        recipes[oid] = recipe
        questions[oid] = question_path
        records[oid] = owner_records
        owners.append(
            {
                "id": oid,
                "name": cfg["name"],
                "address": cfg["address"],
                "recipe": recipe.name,
                "source": source.name,
                "questions": question_path.name,
            }
        )
    contract = directory / "contract.json"
    _write_json(contract, {"case": "mail", "owners": owners})
    rulings = directory / "rulings.json"
    _write_json(rulings, _rulings(False))
    changed_rulings = directory / "rulings-changed.json"
    _write_json(changed_rulings, _rulings(True))
    digests = _fixture_digests(contract, rulings)
    scores = directory / "scores.tsv"
    _write_scores(scores, sentinel_note=True, digests=digests)
    return {
        "directory": directory,
        "contract": contract,
        "rulings": changed_rulings if changed else rulings,
        "rulings_initial": rulings,
        "rulings_changed": changed_rulings,
        "scores": scores,
        "digests": digests,
        "sources": sources,
        "recipes": recipes,
        "questions": questions,
        "records": records,
        "configs": OWNER_CONFIGS,
    }


def _question(obs: dict, owner: str, kind: str) -> dict:
    for item in obs["questions"]:
        if item["owner"] == owner and item["kind"] == kind:
            return item
    raise AssertionError(f"question {owner}/{kind} is absent")


def _expected_people(records: list[dict], owner: dict, ruling: dict) -> list[list]:
    active_superseded = {
        item["supersedes"]
        for item in [*ruling["aliases"], *ruling["speakers"]]
        if item.get("supersedes")
    }
    alias_map = {}
    for item in ruling["aliases"]:
        if item["id"] in active_superseded:
            continue
        alias_map.setdefault(item["alias"], set()).add(item["subject"])
    owner_subject = f"person:{owner['id']}-owner"
    counts = {}
    seen = set()
    for record in records:
        if record.get("list") == "true":
            continue
        key = record.get("message_id")
        if key in seen:
            continue
        seen.add(key)
        if record["from_addr"] == owner["address"] and record["to_addr"] != owner["address"]:
            counterpart = record["to_addr"]
        elif record["to_addr"] == owner["address"] and record["from_addr"] != owner["address"]:
            counterpart = record["from_addr"]
        else:
            continue
        subjects = alias_map.get(counterpart, set())
        if len(subjects) == 1:
            subject = next(iter(subjects))
            if subject != owner_subject:
                counts[subject] = counts.get(subject, 0) + 1
    return [[subject, amount] for subject, amount in sorted(counts.items(), key=lambda item: (-item[1], item[0]))]


class MailWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.fixture = write_fixture(cls.tmp / "fixture")
        cls.obs = run_case(
            cls.binary,
            contract=cls.fixture["contract"],
            rulings=cls.fixture["rulings_initial"],
            scores=cls.fixture["scores"],
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_twelve_kinds_across_three_owners_and_tallies(self):
        obs = self.obs
        self.assertEqual(len(obs["owners"]), 3)
        self.assertEqual(obs["kinds"], list(KINDS))
        self.assertEqual(len(obs["questions"]), 36)
        for owner in obs["owners"]:
            self.assertIn(owner, obs["pins"])
            self.assertEqual(obs["mailboxes"][owner]["documents"], 38)
            self.assertEqual(
                obs["mailboxes"][owner]["describe"]["missing_media"], "absent"
            )
        for cfg in OWNER_CONFIGS:
            owner = cfg["id"]
            kinds = [
                item["kind"]
                for item in obs["questions"]
                if item["owner"] == owner
            ]
            self.assertEqual(kinds, list(KINDS))
        tally = obs["tally"]
        self.assertEqual(tally["overall"]["total"], 36)
        self.assertEqual(tally["overall"]["right"], 36)
        self.assertEqual(tally["overall"]["never_finished"], 0)
        self.assertEqual(tally["overall"]["unjudged"], 0)
        self.assertEqual(tally["overall"]["faults"], 0)
        self.assertGreater(tally["overall"]["calls"], 36)
        self.assertGreater(tally["overall"]["elapsed_s"], 0)
        self.assertEqual(tally["unfinished"], [])
        for owner in obs["owners"]:
            bucket = tally["by_owner"][owner]
            self.assertEqual(bucket["total"], 12)
            self.assertEqual(bucket["right"], 12)
            self.assertGreater(bucket["calls"], 0)
        for kind in KINDS:
            bucket = tally["by_kind"][kind]
            self.assertEqual(bucket["total"], 3)
            self.assertEqual(bucket["right"], 3)
        for item in obs["questions"]:
            self.assertEqual(item["status"], "ok")
            self.assertGreater(item["calls"], 0)
            self.assertGreaterEqual(item["faults"], 0)

    def test_forwarded_duplicate_and_quoted_speakers(self):
        for cfg in OWNER_CONFIGS:
            owner = cfg["id"]
            owner_subject = _subject(owner, "owner")
            karen1 = _subject(owner, "karen-1")
            asked = _question(self.obs, owner, "asked-me")["answer"]
            self.assertEqual(asked["count"], 4)
            self.assertEqual(asked["delivered"], 2)
            self.assertEqual(asked["duplicate_copies"], 1)
            requests = {item["message_id"]: item for item in asked["requests"]}
            self.assertEqual(
                set(requests),
                {
                    _mid(owner, "request-1"),
                    _mid(owner, "request-2"),
                    _mid(owner, "request-3"),
                    _mid(owner, "request-4"),
                },
            )
            self.assertTrue(requests[_mid(owner, "request-1")]["delivered"])
            self.assertTrue(requests[_mid(owner, "request-3")]["delivered"])
            self.assertFalse(requests[_mid(owner, "request-2")]["delivered"])
            self.assertTrue(requests[_mid(owner, "request-2")]["answered_by_other"])
            self.assertFalse(requests[_mid(owner, "request-4")]["delivered"])
            self.assertEqual(
                requests[_mid(owner, "request-1")]["copies"],
                [
                    _doc_id(owner, "inbox-001"),
                    _doc_id(owner, "inbox-010"),
                ],
            )
            quoted = requests[_mid(owner, "request-1")]["quoted_speakers"]
            self.assertEqual(len(quoted), 1)
            self.assertEqual(quoted[0]["outer_sender"]["subjects"], [owner_subject])
            self.assertEqual(quoted[0]["quoted_speaker"]["subjects"], [karen1])
            self.assertNotEqual(
                quoted[0]["outer_sender"]["subjects"],
                quoted[0]["quoted_speaker"]["subjects"],
            )

            catch = _question(self.obs, owner, "catch-up")["answer"]
            self.assertEqual(catch["documents"], 4)
            self.assertEqual(catch["unique_messages"], 2)
            self.assertEqual(catch["duplicate_copies"], 2)
            self.assertTrue(catch["subject_changed"])
            groups = {key: amount for key, amount in catch["message_id_groups"]}
            self.assertEqual(groups[_mid(owner, "request-1")], 2)
            self.assertEqual(groups[_mid(owner, "reply-1")], 1)
            self.assertEqual(groups[_mid(owner, "fwd-1")], 1)
            self.assertEqual(len(catch["quoted_speakers"]), 1)
            self.assertEqual(
                catch["quoted_speakers"][0]["quoted_speaker"]["subjects"],
                [karen1],
            )

            find = _question(self.obs, owner, "find")["answer"]
            self.assertEqual(find["matched_ids"], [_doc_id(owner, "deleted-003")])
            self.assertIn(
                _doc_id(owner, "deleted-004"),
                find["term_hits"]["newsletter"],
            )
            self.assertNotIn(
                _doc_id(owner, "deleted-004"), find["matched_ids"]
            )

            decision = _question(self.obs, owner, "decision")["answer"]
            self.assertEqual(len(decision["decisions"]), 1)
            self.assertEqual(len(decision["proposals"]), 1)
            self.assertEqual(len(decision["reversals"]), 1)
            self.assertEqual(decision["final"], "reversed")
            self.assertEqual(
                decision["decisions"][0]["document"],
                _doc_id(owner, "inbox-012"),
            )
            self.assertEqual(
                decision["reversals"][0]["document"],
                _doc_id(owner, "inbox-013"),
            )

            loops = _question(self.obs, owner, "open-loops")["answer"]
            self.assertEqual(len(loops["requests"]), 4)
            self.assertEqual(loops["open_count"], 2)
            open_ids = {item["message_id"] for item in loops["open"]}
            self.assertEqual(
                open_ids,
                {_mid(owner, "request-2"), _mid(owner, "request-4")},
            )
            by_id = {item["message_id"]: item for item in loops["requests"]}
            self.assertTrue(by_id[_mid(owner, "request-1")]["answered_by_owner"])
            self.assertTrue(by_id[_mid(owner, "request-3")]["answered_by_owner"])
            self.assertTrue(by_id[_mid(owner, "request-2")]["answered_by_other"])

            window = _question(self.obs, owner, "window")["answer"]
            self.assertEqual(window["documents"], 4)
            self.assertEqual(window["sent"], 1)
            self.assertEqual(window["received"], 3)
            window_ids = {item["document"] for item in window["messages"]}
            self.assertNotIn(_doc_id(owner, "inbox-017"), window_ids)
            self.assertIn(_doc_id(owner, "inbox-016"), window_ids)
            self.assertEqual(window["older_quoted"][0]["quoted_date"], "2001-10-09")
            self.assertEqual(
                window["older_quoted"][0]["quoted_speaker"]["subjects"], [karen1]
            )
            sent = [
                item
                for item in window["messages"]
                if item["direction"] == "sent"
            ]
            self.assertEqual(sent[0]["date_utc"], "2001-10-11")

            numbers = _question(self.obs, owner, "numbers")["answer"]
            self.assertEqual(numbers["matched_actual"], 3)
            self.assertEqual(numbers["count"], 1)
            self.assertEqual(numbers["copies"], 3)
            self.assertEqual(numbers["occurrences"][0]["canonical"], _mid(owner, "num-1"))
            self.assertEqual(numbers["occurrences"][0]["figure"], "$477.27")
            self.assertEqual(len(numbers["forecasts"]), 1)
            self.assertEqual(
                numbers["forecasts"][0]["basis"], "forecast"
            )

            absence = _question(self.obs, owner, "absence")["answer"]
            self.assertEqual(absence["searched_acts"], 1)
            self.assertEqual(absence["person_acts"], [])
            self.assertEqual(len(absence["other_acts"]), 1)
            self.assertEqual(
                absence["other_acts"][0]["sender"]["subjects"],
                [_subject(owner, "karen-2")],
            )
            self.assertEqual(absence["status"], "searched_not_found")
            self.assertEqual(len(absence["mentions"]), 1)

            schedule = _question(self.obs, owner, "schedule")["answer"]
            self.assertEqual(schedule["current"]["state"], "moved")
            self.assertEqual(schedule["current"]["time"], "10:00")
            self.assertEqual(schedule["current"]["place"], "Room B")
            self.assertEqual(schedule["current"]["date"], "2001-10-15")
            self.assertEqual(len(schedule["old_times"]), 1)
            self.assertEqual(schedule["old_times"][0]["time"], "09:00")
            self.assertEqual(schedule["old_times"][0]["place"], "Room A")
            self.assertEqual(len(schedule["cancelled"]), 1)
            self.assertEqual(schedule["cancelled"][0]["date"], "2001-10-22")
            self.assertEqual(len(schedule["invited"]), 3)
            self.assertEqual(schedule["attended"], [cfg["address"]])
            self.assertFalse(schedule["attendance_from_invitation"])

            promised = _question(self.obs, owner, "i-promised")["answer"]
            self.assertEqual(promised["count"], 1)
            self.assertEqual(promised["delivered"], 1)
            self.assertEqual(
                promised["promises"][0]["message_id"], _mid(owner, "promise-1")
            )
            they = _question(self.obs, owner, "they-promised")["answer"]
            self.assertEqual(they["count"], 2)
            self.assertEqual(they["delivered"], 0)
            self.assertEqual(
                {item["message_id"] for item in they["promises"]},
                {_mid(owner, "they-1"), _mid(owner, "they-3")},
            )

            people = _question(self.obs, owner, "people")["answer"]
            expected = _expected_people(
                self.fixture["records"][owner],
                cfg,
                _rulings(False),
            )
            self.assertEqual(people["ranked"], expected)
            self.assertEqual(
                dict((subject, amount) for subject, amount in people["ranked"])[
                    _subject(owner, "karen-1")
                ],
                22,
            )
            self.assertEqual(
                dict((subject, amount) for subject, amount in people["ranked"])[
                    _subject(owner, "karen-2")
                ],
                3,
            )
            self.assertEqual(
                people["list_groups"],
                [["news@list.example.test", 1]],
            )

    def test_co_named_speakers_and_changed_ruling(self):
        obs = self.obs
        for cfg in OWNER_CONFIGS:
            owner = cfg["id"]
            karen1 = _subject(owner, "karen-1")
            karen2 = _subject(owner, "karen-2")
            alias_map = obs["rulings"]["alias_map"]
            self.assertEqual(
                sorted(alias_map[cfg["contact_name"]]), sorted([karen1, karen2])
            )
            self.assertEqual(alias_map[cfg["karen1"]], [karen1])
            self.assertEqual(alias_map[cfg["karen1_alt"]], [karen1])
            self.assertEqual(alias_map[cfg["karen2"]], [karen2])
            they = _question(obs, owner, "they-promised")["answer"]
            self.assertTrue(
                all(item["sender"]["subjects"] == [karen1] for item in they["promises"])
            )
            self.assertNotIn(
                _mid(owner, "they-2"),
                {item["message_id"] for item in they["promises"]},
            )
            people = _question(obs, owner, "people")["answer"]
            subjects = [subject for subject, _ in people["ranked"]]
            self.assertIn(karen1, subjects)
            self.assertIn(karen2, subjects)
            self.assertNotEqual(karen1, karen2)
            window = _question(obs, owner, "window")["answer"]
            messages = {item["document"]: item for item in window["messages"]}
            inbox14 = messages[_doc_id(owner, "inbox-014")]
            self.assertEqual(inbox14["sender"]["status"], "unique")
            self.assertEqual(inbox14["sender"]["subjects"], [karen1])
            self.assertEqual(inbox14["quoted_speaker"]["status"], "ambiguous")
            self.assertEqual(
                sorted(inbox14["quoted_speaker"]["subjects"]),
                sorted([karen1, karen2]),
            )

        with tempfile.TemporaryDirectory(prefix="mail-ruling-") as temporary:
            tmp = Path(temporary)
            changed = write_fixture(tmp / "fixture", changed=True)
            changed_obs = run_case(
                self.binary,
                contract=changed["contract"],
                rulings=changed["rulings_changed"],
                scores=changed["scores"],
                work=tmp / "changed-work",
                detailed=True,
            )
        for cfg in OWNER_CONFIGS:
            owner = cfg["id"]
            karen1 = _subject(owner, "karen-1")
            karen2 = _subject(owner, "karen-2")
            superseded = {
                item["id"]: item["superseded_by"]
                for item in changed_obs["rulings"]["superseded"]
            }
            old_alias = f"a-{owner}-karen1-alt"
            new_alias = f"a-{owner}-karen2-alt"
            old_speaker = f"s-{owner}-they3"
            new_speaker = f"s-{owner}-they3-fixed"
            self.assertEqual(superseded[old_alias], new_alias)
            self.assertEqual(superseded[old_speaker], new_speaker)
            self.assertEqual(
                changed_obs["rulings"]["alias_map"][cfg["karen1_alt"]],
                [karen2],
            )
            self.assertEqual(
                changed_obs["rulings"]["speaker_map"][_doc_id(owner, "inbox-009")],
                [karen2],
            )
            active_ids = {
                item["id"]
                for category in changed_obs["rulings"]["active"].values()
                for item in category
            }
            self.assertNotIn(old_alias, active_ids)
            self.assertNotIn(old_speaker, active_ids)
            self.assertIn(new_alias, active_ids)
            self.assertIn(new_speaker, active_ids)

            they = _question(changed_obs, owner, "they-promised")["answer"]
            self.assertEqual(they["count"], 1)
            self.assertEqual(
                [item["message_id"] for item in they["promises"]],
                [_mid(owner, "they-1")],
            )
            initial_they = _question(self.obs, owner, "they-promised")["answer"]
            self.assertNotEqual(they, initial_they)

            people = _question(changed_obs, owner, "people")["answer"]
            expected = _expected_people(
                changed["records"][owner], cfg, _rulings(True)
            )
            self.assertEqual(people["ranked"], expected)
            counts = dict((subject, amount) for subject, amount in people["ranked"])
            self.assertEqual(counts[karen1], 21)
            self.assertEqual(counts[karen2], 4)
            self.assertNotEqual(people["ranked"], _question(
                self.obs, owner, "people"
            )["answer"]["ranked"])

        original_questions = {
            (item["owner"], item["number"]): item
            for item in self.obs["questions"]
        }
        altered = {
            (item["owner"], item["number"])
            for item in changed_obs["questions"]
            if item["answer"] != original_questions[
                (item["owner"], item["number"])
            ]["answer"]
        }
        self.assertEqual(len(altered), 6)
        tally = changed_obs["tally"]
        for item in tally["questions"]:
            key = (item["owner"], item["number"])
            if key in altered:
                self.assertEqual(item["verdict"], "unjudged")
                self.assertEqual(item["reason"], "score judged a different answer")
                self.assertEqual(item["score_binding"], "mismatched")
            else:
                self.assertEqual(item["verdict"], "right")
                self.assertEqual(item["score_binding"], "bound")
        self.assertEqual(tally["overall"]["right"], 36 - len(altered))
        self.assertEqual(tally["overall"]["unjudged"], len(altered))
        self.assertEqual(
            tally["score_binding"],
            {"bound": 36 - len(altered), "unbound": 0, "mismatched": len(altered)},
        )

    def test_unbound_and_malformed_scores(self):
        with tempfile.TemporaryDirectory(prefix="mail-unbound-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            unbound = tmp / "scores-unbound.tsv"
            _write_scores(unbound, sentinel_note=False, digests=None)
            obs = run_case(
                self.binary,
                contract=fixture["contract"],
                rulings=fixture["rulings_initial"],
                scores=unbound,
                work=tmp / "unbound-work",
                detailed=True,
            )
            tally = obs["tally"]
            self.assertEqual(tally["overall"]["right"], 0)
            self.assertEqual(tally["overall"]["unjudged"], 36)
            self.assertEqual(
                tally["score_binding"],
                {"bound": 0, "unbound": 36, "mismatched": 0},
            )
            for item in tally["questions"]:
                self.assertEqual(item["verdict"], "unjudged")
                self.assertEqual(item["reason"], "score not bound to this answer")
                self.assertEqual(item["score_binding"], "unbound")
                self.assertEqual(item["computed_by"], "evaluator")
            redacted = mail._redacted(obs)
            self.assertEqual(
                redacted["tallies"]["score_binding"],
                tally["score_binding"],
            )

            bad = tmp / "scores-bad.tsv"
            bad.write_text(
                "owner-a\t1\tright\tkey ok\tnot-a-digest\n",
                encoding="utf-8",
            )
            bad_work = tmp / "bad-work"
            with self.assertRaises(MailError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    rulings=fixture["rulings_initial"],
                    scores=bad,
                    work=bad_work,
                    detailed=True,
                )
            self.assertIn("answer digest is not a SHA-256", str(raised.exception))
            self.assertFalse(bad_work.exists())

            with self.assertRaises(MailError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    rulings=fixture["rulings_initial"],
                    scores=fixture["scores"],
                    work=tmp / "timeout-work",
                    detailed=True,
                    command_timeout=0,
                )
            self.assertIn("command timeout", str(raised.exception))
            self.assertFalse((tmp / "timeout-work").exists())

    def test_one_message_candidate_fault_keeps_tallies(self):
        with tempfile.TemporaryDirectory(prefix="mail-fault-one-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            target = _doc_id("owner-a", "inbox-012")
            wrapper = tmp / "one-message-fault.py"
            wrapper.write_text(
                "#!/usr/bin/env python3\n"
                "import os, sys\n"
                f"target = {target!r}\n"
                "if 'open-document' in sys.argv and target in sys.argv:\n"
                "    sys.exit(3)\n"
                f"os.execv({str(self.binary)!r}, [{str(self.binary)!r}, *sys.argv[1:]])\n",
                encoding="utf-8",
            )
            os.chmod(wrapper, 0o755)
            obs = run_case(
                wrapper,
                contract=fixture["contract"],
                rulings=fixture["rulings_initial"],
                scores=fixture["scores"],
                work=tmp / "fault-work",
                detailed=True,
            )
            tally = obs["tally"]
            self.assertEqual(tally["overall"]["never_finished"], 2)
            self.assertEqual(tally["overall"]["right"], 34)
            self.assertGreaterEqual(tally["overall"]["faults"], 2)
            failed = [
                item
                for item in tally["questions"]
                if item["verdict"] == "never_finished"
            ]
            self.assertEqual(
                sorted((item["owner"], item["kind"]) for item in failed),
                [("owner-a", "decision"), ("owner-a", "people")],
            )
            for item in failed:
                self.assertIn("open-document", item["reason"])
                self.assertIn("exited with code 3", item["reason"])
                self.assertGreaterEqual(item["faults"], 1)
            self.assertEqual(tally["by_owner"]["owner-a"]["never_finished"], 2)
            self.assertEqual(tally["by_owner"]["owner-b"]["right"], 12)
            self.assertEqual(tally["by_owner"]["owner-c"]["right"], 12)
            self.assertEqual(tally["by_kind"]["decision"]["never_finished"], 1)
            self.assertEqual(tally["by_kind"]["people"]["never_finished"], 1)
            for owner in obs["owners"]:
                self.assertEqual(tally["by_owner"][owner]["total"], 12)
            for kind in KINDS:
                self.assertEqual(tally["by_kind"][kind]["total"], 3)

    def test_speaker_swap_candidate_is_a_per_question_fault(self):
        with tempfile.TemporaryDirectory(prefix="mail-speaker-swap-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            cfg = OWNER_CONFIGS[0]
            wrapper = tmp / "speaker-swap.py"
            wrapper.write_text(
                "#!/usr/bin/env python3\n"
                "import subprocess, sys\n"
                f"real = {str(self.binary)!r}\n"
                "proc = subprocess.run([real, *sys.argv[1:]], capture_output=True)\n"
                "out = proc.stdout\n"
                "if 'open-document' in sys.argv:\n"
                f"    out = out.replace({cfg['karen1'].encode()!r}, "
                f"{cfg['karen2'].encode()!r})\n"
                "sys.stdout.buffer.write(out)\n"
                "sys.stderr.buffer.write(proc.stderr)\n"
                "sys.exit(proc.returncode)\n",
                encoding="utf-8",
            )
            os.chmod(wrapper, 0o755)
            obs = run_case(
                wrapper,
                contract=fixture["contract"],
                rulings=fixture["rulings_initial"],
                scores=fixture["scores"],
                work=tmp / "swap-work",
                detailed=True,
            )
            tally = obs["tally"]
            self.assertGreaterEqual(tally["overall"]["faults"], 1)
            failed = {
                (item["owner"], item["kind"]): item
                for item in tally["questions"]
                if item["verdict"] == "never_finished"
            }
            self.assertIn(("owner-a", "they-promised"), failed)
            self.assertIn(
                "conflicting speaker ruling",
                failed[("owner-a", "they-promised")]["reason"],
            )
            self.assertGreaterEqual(
                failed[("owner-a", "they-promised")]["faults"], 1
            )
            for owner in obs["owners"]:
                self.assertEqual(tally["by_owner"][owner]["total"], 12)
            for kind in KINDS:
                self.assertEqual(tally["by_kind"][kind]["total"], 3)

    def test_conflicting_ruling_is_refused(self):
        with tempfile.TemporaryDirectory(prefix="mail-conflict-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            ruling = _rulings(False)
            ruling["speakers"].append(
                {
                    "id": "s-owner-a-conflict",
                    "subject": _subject("owner-a", "karen-2"),
                    "statement": _doc_id("owner-a", "inbox-001"),
                    "supersedes": None,
                }
            )
            bad = tmp / "conflict.json"
            _write_json(bad, ruling)
            work = tmp / "work"
            with self.assertRaises(MailError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    rulings=bad,
                    scores=fixture["scores"],
                    work=work,
                    detailed=True,
                )
            self.assertIn("conflicting speaker ruling", str(raised.exception))

    def test_leaked_key_sentinel_and_incomplete_set(self):
        # A score note carries the sentinel.  The candidate wrapper logs every
        # argv it receives; neither commands nor summary nor raw may contain it.
        with tempfile.TemporaryDirectory(prefix="mail-trial-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            log = tmp / "argv.log"
            wrapper = tmp / "candidate-wrapper.py"
            wrapper.write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                f"log = {str(log)!r}\n"
                "with open(log, 'a', encoding='utf-8') as handle:\n"
                "    handle.write(json.dumps(sys.argv) + '\\n')\n"
                f"os.execv({str(self.binary)!r}, [{str(self.binary)!r}, *sys.argv[1:]])\n",
                encoding="utf-8",
            )
            os.chmod(wrapper, 0o755)
            candidate = tmp / "candidate.json"
            _write_json(
                candidate,
                {
                    "name": "synthetic-ceek",
                    "revision": REVISION,
                    "binary": str(wrapper),
                    "binary_sha256": _sha256(wrapper),
                },
            )
            case = tmp / "case.json"
            _write_json(
                case,
                {
                    "case": "mail",
                    "scope": "Synthetic three-owner mailbox workflow.",
                    "expected": [
                        "Three owners and twelve question kinds are exercised.",
                        "Duplicates collapse and explicit rulings separate speakers.",
                        "Tallies retain per-owner, per-kind counts, calls, faults and time.",
                    ],
                    "rejected": [
                        "Score notes and keys never reach the candidate or summary.",
                        "An incomplete mailbox or question set is refused.",
                    ],
                    "scenario": str(MODULE),
                },
            )
            entries = [
                ("contract", fixture["contract"]),
                ("rulings", fixture["rulings_initial"]),
                ("scores", fixture["scores"]),
            ]
            for cfg in OWNER_CONFIGS:
                oid = cfg["id"]
                entries.extend(
                    [
                        (f"source-{oid}", fixture["sources"][oid]),
                        (f"recipe-{oid}", fixture["recipes"][oid]),
                        (f"questions-{oid}", fixture["questions"][oid]),
                    ]
                )
            assets = tmp / "assets.json"
            _write_json(
                assets,
                {
                    "case": "mail",
                    "assets": [
                        {
                            "name": name,
                            "path": str(path),
                            "sha256": _sha256(path),
                        }
                        for name, path in entries
                    ],
                },
            )
            grant = tmp / "grant.json"
            _write_json(
                grant,
                {
                    "grant": "synthetic-mail-1",
                    "case": "mail",
                    "revision": REVISION,
                    "binary_sha256": _sha256(wrapper),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(assets),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": CEILINGS,
                    "private_sentinels": [SENTINEL],
                },
            )
            output = tmp / "private-output"
            info = preflight(
                candidate,
                case,
                assets,
                grant,
                ceilings=CEILINGS,
                output_dir=output,
            )
            self.assertTrue(info["ok"])
            self.assertFalse(output.exists())
            summary = run_trial(
                candidate, case, assets, grant, output, ceilings=CEILINGS
            )
            self.assertEqual(summary["status"], "complete")
            results = summary["results"]
            self.assertEqual(results["owners"], 3)
            self.assertEqual(results["kinds"], 12)
            self.assertEqual(results["tallies"]["overall"]["total"], 36)
            self.assertEqual(results["tallies"]["overall"]["right"], 36)
            self.assertEqual(results["tallies"]["overall"]["never_finished"], 0)
            self.assertEqual(results["tallies"]["unfinished"], [])
            self.assertEqual(len(results["tallies"]["by_owner"]), 3)
            self.assertEqual(len(results["tallies"]["by_kind"]), 12)
            for owner in results["tallies"]["by_owner"]:
                self.assertEqual(results["tallies"]["by_owner"][owner]["total"], 12)
            for kind in results["tallies"]["by_kind"]:
                self.assertEqual(results["tallies"]["by_kind"][kind]["total"], 3)
            subcommands = {
                command["argv"][3]
                if len(command["argv"]) > 3 and command["argv"][1] == "--root"
                else command["argv"][1]
                for command in summary["commands"]
            }
            self.assertTrue(
                {
                    "build",
                    "describe",
                    "map",
                    "select",
                    "groups",
                    "open-document",
                    "verify",
                }
                <= subcommands
            )

            summary_text = json.dumps(summary, ensure_ascii=False)
            self.assertNotIn(SENTINEL, summary_text)
            self.assertNotIn("key=", summary_text)
            self.assertNotIn(str(fixture["scores"]), summary_text)
            for command in summary["commands"]:
                joined = " ".join(command["argv"])
                self.assertNotIn(SENTINEL, joined)
                self.assertNotIn("scores.tsv", joined)
                self.assertNotIn(str(fixture["scores"]), joined)
            self.assertTrue(log.is_file())
            logged = log.read_text(encoding="utf-8")
            self.assertNotIn(SENTINEL, logged)
            self.assertNotIn("scores.tsv", logged)
            self.assertNotIn(str(fixture["scores"]), logged)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertNotIn(SENTINEL, raw_observations)
            self.assertNotIn("key=", raw_observations)
            self.assertIn("Pricing newsletter", raw_observations)
            self.assertIn("karen.carter@example.test", raw_observations)
            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=CEILINGS
            )
            self.assertEqual(verified["results"], summary["results"])

            missing_tmp = tmp / "missing-asset"
            missing_tmp.mkdir()
            missing_assets = missing_tmp / "assets.json"
            _write_json(
                missing_assets,
                {
                    "case": "mail",
                    "assets": [
                        {
                            "name": name,
                            "path": str(path),
                            "sha256": _sha256(path),
                        }
                        for name, path in entries
                        if name != "source-owner-c"
                    ],
                },
            )
            missing_grant = missing_tmp / "grant.json"
            _write_json(
                missing_grant,
                {
                    "grant": "synthetic-mail-2",
                    "case": "mail",
                    "revision": REVISION,
                    "binary_sha256": _sha256(wrapper),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(missing_assets),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": CEILINGS,
                    "private_sentinels": [SENTINEL],
                },
            )
            with self.assertRaises(TrialError) as raised:
                run_trial(
                    candidate,
                    case,
                    missing_assets,
                    missing_grant,
                    missing_tmp / "out",
                    ceilings=CEILINGS,
                )
            self.assertIn("missing asset: source-owner-c", str(raised.exception))
            self.assertFalse((missing_tmp / "out" / "summary.json").exists())

        with tempfile.TemporaryDirectory(prefix="mail-incomplete-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            # Incomplete owner set is refused before work exists.
            contract_value = json.loads(
                fixture["contract"].read_text(encoding="utf-8")
            )
            contract_value["owners"] = contract_value["owners"][:2]
            bad_contract = tmp / "contract-two.json"
            _write_json(bad_contract, contract_value)
            work = tmp / "work-two"
            with self.assertRaises(MailError) as raised:
                run_case(
                    self.binary,
                    contract=bad_contract,
                    rulings=fixture["rulings_initial"],
                    scores=fixture["scores"],
                    work=work,
                    detailed=True,
                )
            self.assertIn("incomplete mailbox set", str(raised.exception))
            self.assertFalse(work.exists())

            # Incomplete kind set is refused before work exists.
            questions = json.loads(
                fixture["questions"]["owner-a"].read_text(encoding="utf-8")
            )
            questions = [item for item in questions if item["kind"] != "schedule"]
            fixture["questions"]["owner-a"].write_text(
                json.dumps(questions, indent=2) + "\n", encoding="utf-8"
            )
            work_two = tmp / "work-three"
            with self.assertRaises(MailError) as raised:
                run_case(
                    self.binary,
                    contract=fixture["contract"],
                    rulings=fixture["rulings_initial"],
                    scores=fixture["scores"],
                    work=work_two,
                    detailed=True,
                )
            self.assertIn("incomplete question set", str(raised.exception))
            self.assertFalse(work_two.exists())

            # A missing score and a non-right verdict remain visible in the
            # tallies instead of disappearing from the set.
            fixture = write_fixture(tmp / "fixture-two")
            partial_scores = tmp / "scores-partial.tsv"
            _write_scores(
                partial_scores,
                overrides={
                    ("owner-a", 2): "partial",
                    ("owner-b", 3): "wrong",
                    ("owner-c", 4): "unjudged",
                },
                missing={("owner-a", 5)},
                sentinel_note=True,
                digests=fixture["digests"],
            )
            partial_obs = run_case(
                self.binary,
                contract=fixture["contract"],
                rulings=fixture["rulings_initial"],
                scores=partial_scores,
                work=tmp / "partial-work",
                detailed=True,
            )
            tally = partial_obs["tally"]
            self.assertEqual(tally["overall"]["total"], 36)
            self.assertEqual(tally["overall"]["right"], 32)
            self.assertEqual(tally["overall"]["partial"], 1)
            self.assertEqual(tally["overall"]["wrong"], 1)
            self.assertEqual(tally["overall"]["unjudged"], 2)
            self.assertEqual(tally["overall"]["never_finished"], 0)
            unfinished = {
                (item["owner"], item["number"]): item for item in tally["unfinished"]
            }
            self.assertIn(("owner-a", 5), unfinished)
            self.assertEqual(unfinished[("owner-a", 5)]["reason"], "missing score")
            self.assertIn(("owner-c", 4), unfinished)
            self.assertEqual(tally["by_owner"]["owner-a"]["right"], 10)
            self.assertEqual(tally["by_owner"]["owner-a"]["partial"], 1)
            self.assertEqual(tally["by_owner"]["owner-a"]["unjudged"], 1)
            self.assertEqual(tally["by_kind"]["i-promised"]["partial"], 1)
            self.assertEqual(tally["by_kind"]["they-promised"]["wrong"], 1)
            self.assertEqual(tally["by_kind"]["catch-up"]["unjudged"], 1)

            # A candidate fault on one question leaves it visible as never
            # finished with a fault count; the other questions still run.
            log = tmp / "fault.log"
            wrapper = tmp / "fault-wrapper.py"
            wrapper.write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                f"log = {str(log)!r}\n"
                "with open(log, 'a', encoding='utf-8') as handle:\n"
                "    handle.write(json.dumps(sys.argv) + '\\n')\n"
                f"match = {_topic('owner-a', 'class')!r}\n"
                "if any(match in arg for arg in sys.argv):\n"
                "    sys.exit(3)\n"
                f"os.execv({str(self.binary)!r}, [{str(self.binary)!r}, *sys.argv[1:]])\n",
                encoding="utf-8",
            )
            os.chmod(wrapper, 0o755)
            fault_obs = run_case(
                wrapper,
                contract=fixture["contract"],
                rulings=fixture["rulings_initial"],
                scores=fixture["scores"],
                work=tmp / "fault-work",
                detailed=True,
            )
            fault_tally = fault_obs["tally"]
            self.assertEqual(fault_tally["overall"]["never_finished"], 1)
            self.assertEqual(fault_tally["overall"]["right"], 35)
            self.assertGreaterEqual(fault_tally["overall"]["faults"], 1)
            failed = _question(fault_obs, "owner-a", "decision")
            self.assertEqual(failed["status"], "never finished")
            self.assertGreaterEqual(failed["faults"], 1)
            self.assertTrue(any(
                item["owner"] == "owner-a"
                and item["kind"] == "decision"
                and item["verdict"] == "never_finished"
                for item in fault_tally["unfinished"]
            ))
            self.assertEqual(
                fault_tally["by_owner"]["owner-a"]["never_finished"], 1
            )
            self.assertEqual(fault_tally["by_kind"]["decision"]["never_finished"], 1)

    def test_explicit_cli_paths(self):
        with tempfile.TemporaryDirectory(prefix="mail-cli-") as temporary:
            tmp = Path(temporary)
            fixture = write_fixture(tmp / "fixture")
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--contract",
                str(fixture["contract"]),
                "--rulings",
                str(fixture["rulings_initial"]),
                "--scores",
                str(fixture["scores"]),
                "--work",
                str(work),
                "--command-timeout",
                "60",
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(cli_obs["owners"], ["owner-a", "owner-b", "owner-c"])
            self.assertEqual(cli_obs["tally"]["overall"]["total"], 36)
            self.assertEqual(cli_obs["tally"]["overall"]["right"], 36)
            self.assertNotIn(SENTINEL, result.stdout)

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--contract",
                    str(tmp / "absent.json"),
                    "--rulings",
                    str(fixture["rulings_initial"]),
                    "--scores",
                    str(fixture["scores"]),
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing contract input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())


if __name__ == "__main__":
    unittest.main()
