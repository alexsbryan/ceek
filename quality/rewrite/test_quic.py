"""Synthetic evaluation of the QUIC record workflow scenario.

The fixture holds three Seoul decisions, their list calls and confirmations,
an objection outside the first page of 93 matching messages, a byte-order
question raised before the meeting, and two meeting-note documents with no
recordings, transcripts or speech reader.  Expected answers live only here;
``quic.py`` contains no answer key.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from datetime import date
from pathlib import Path

from quic import run_case
from trials import preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/quic.py"
REVISION = "a" * 40


def _binary():
    override = os.environ.get("CEEK_QUIC_BINARY")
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
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )


def _write_jsonl(path: Path, records) -> None:
    path.write_text(
        "".join(
            json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            for record in records
        ),
        encoding="utf-8",
    )


def _mail_records(edited=False):
    first = (
        "Note: café ☕\n"
        "Byte order: First mention: the document makes no mention of what "
        "endianness the protocol fields use.\n"
        "Seoul pre-meeting list traffic."
    )
    if edited:
        first = first.replace("endianness", "ordering")
    records = [
        {
            "id": "mail-001",
            "content": first,
            "url": "https://example.test/mail-001",
            "date": "2016-09-23",
            "meeting": "97",
            "thread": "byte-order",
            "from": "Lars Eggert",
        },
        {
            "id": "mail-002",
            "content": (
                "Seoul meeting follow-up.\n"
                "Call: Adopt transport draft.\n"
                "Call: Adopt loss recovery draft.\n"
                "Please reply on list."
            ),
            "url": "https://example.test/mail-002",
            "date": "2016-11-16",
            "meeting": "97",
            "thread": "adoption",
            "from": "Mark Nottingham",
        },
        {
            "id": "mail-003",
            "content": (
                "Seoul meeting follow-up.\n"
                "Confirmed: Adopt transport draft.\n"
                "Confirmed: Adopt loss recovery draft.\n"
                "No pushback."
            ),
            "url": "https://example.test/mail-003",
            "date": "2016-11-23",
            "meeting": "97",
            "thread": "adoption",
            "from": "Mark Nottingham",
        },
        {
            "id": "mail-004",
            "content": (
                "Seoul meeting follow-up.\n"
                "Call: Use big-endian byte order.\n"
                "Reply by 2017-01-06."
            ),
            "url": "https://example.test/mail-004",
            "date": "2016-12-21",
            "meeting": "97",
            "thread": "byte-order",
            "from": "Lars Eggert",
        },
        {
            "id": "mail-005",
            "content": (
                "Seoul meeting follow-up.\n"
                "Confirmed: Use big-endian byte order.\n"
                "No disagreement."
            ),
            "url": "https://example.test/mail-005",
            "date": "2017-01-11",
            "meeting": "97",
            "thread": "byte-order",
            "from": "Lars Eggert",
        },
    ]
    for number in range(6, 93):
        records.append(
            {
                "id": f"mail-{number:03d}",
                "content": f"Seoul discussion item {number} with no objection.",
                "url": f"https://example.test/mail-{number:03d}",
                "date": "2016-11-17",
                "meeting": "97",
                "thread": "other",
                "from": "Participant",
            }
        )
    records.append(
        {
            "id": "mail-093",
            "content": (
                "Seoul meeting follow-up.\n"
                "Objection: I object to the big-endian decision; please reopen it."
            ),
            "url": "https://example.test/mail-093",
            "date": "2016-12-22",
            "meeting": "97",
            "thread": "byte-order",
            "from": "Skeptic",
        }
    )
    records.append(
        {
            "id": "other-001",
            "content": "Weekly digest with no matching city name.",
            "url": "https://example.test/other-001",
            "date": "2016-08-01",
            "thread": "digest",
            "from": "Digest",
        }
    )
    return records


def _notes_records():
    return [
        {
            "id": "minutes-97-quic-00.html",
            "kind": "minutes",
            "meeting": "97",
            "date": "2016-11-13",
            "title": "QUIC Working Group Minutes - IETF 97",
            "content": (
                "QUIC Working Group Minutes - IETF 97 — café ☕\n"
                "Session date: 2016-11-15\n"
                "Decision: Adopt transport draft.\n"
                "Decision: Adopt loss recovery draft.\n"
                "Decision: Use big-endian byte order.\n"
                "The chairs will confirm adoption on the mailing list."
            ),
            "url": "https://example.test/minutes-97",
        },
        {
            "id": "chatlog-97-quic-00.json",
            "kind": "chat",
            "meeting": "97",
            "date": "2016-11-15",
            "title": "QUIC working group session chat, meeting 97",
            "content": (
                "15:00 Chair: IETF 97 room decisions recorded in the minutes.\n"
                "15:05 Scribe: No objection recorded in chat."
            ),
            "url": "https://example.test/chatlog-97",
        },
    ]


def _recipe(corpus: str, scope: str):
    return {
        "corpus": corpus,
        "scope": scope,
        "custody": "Personal",
        "split_headings": False,
        "ontology": {
            "fields": {
                "record.date": "One",
                "record.decision": "Many",
                "record.call": "Many",
                "record.confirmation": "Many",
                "record.objection": "Many",
                "record.byte_order": "Many",
            }
        },
        "rules": [
            {
                "field": "record.date",
                "pattern": "Session date: (?<value>[0-9]{4}-[0-9]{2}-[0-9]{2})",
                "subject": "record",
            },
            {
                "field": "record.decision",
                "pattern": "Decision: (?<value>[^\\n]+)",
                "subject": "record",
            },
            {
                "field": "record.call",
                "pattern": "Call: (?<value>[^\\n]+)",
                "subject": "record",
            },
            {
                "field": "record.confirmation",
                "pattern": "Confirmed: (?<value>[^\\n]+)",
                "subject": "record",
            },
            {
                "field": "record.objection",
                "pattern": "Objection: (?<value>[^\\n]+)",
                "subject": "record",
            },
            {
                "field": "record.byte_order",
                "pattern": "Byte order: (?<value>[^\\n]+)",
                "subject": "record",
            },
        ],
    }


def write_fixture(directory: Path) -> dict[str, Path]:
    directory.mkdir(parents=True, exist_ok=True)
    paths = {
        "mail": directory / "mail.jsonl",
        "mail-edited": directory / "mail-edited.jsonl",
        "notes": directory / "notes.jsonl",
        "mail-recipe": directory / "mail.recipe.json",
        "notes-recipe": directory / "notes.recipe.json",
    }
    _write_jsonl(paths["mail"], _mail_records())
    _write_jsonl(paths["mail-edited"], _mail_records(edited=True))
    _write_jsonl(paths["notes"], _notes_records())
    _write_json(
        paths["mail-recipe"],
        _recipe(
            "quic-mail-synthetic",
            "Synthetic QUIC mailing list for the Seoul record workflow",
        ),
    )
    _write_json(
        paths["notes-recipe"],
        _recipe(
            "quic-notes-synthetic",
            "Synthetic QUIC meeting minutes and chat for the Seoul workflow",
        ),
    )
    return paths


class QuicWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.paths = write_fixture(cls.tmp / "fixture")
        cls.obs = run_case(
            cls.binary,
            mail=cls.paths["mail"],
            mail_edited=cls.paths["mail-edited"],
            notes=cls.paths["notes"],
            mail_recipe=cls.paths["mail-recipe"],
            notes_recipe=cls.paths["notes-recipe"],
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_ten_reads_among_93_hits_cannot_rule_out_objection_outside_first_page(self):
        obs = self.obs
        self.assertEqual(obs["limited"]["total"], 94)
        self.assertEqual(obs["limited"]["matched"], 93)
        self.assertEqual(obs["limited"]["returned"], 10)
        self.assertEqual(len(obs["limited"]["ids"]), 10)
        self.assertTrue(obs["limited"]["matched_exceeds_returned"])
        self.assertFalse(obs["limited"]["objection_in_limited"])
        self.assertNotIn("mail-093", obs["limited"]["ids"])

        self.assertEqual(obs["full"]["total"], 93)
        self.assertEqual(obs["full"]["returned"], 93)
        self.assertTrue(obs["full"]["objection_in_full"])
        self.assertIn("mail-093", obs["full"]["ids"])

        objection = obs["objection"]
        self.assertEqual(objection["hits"], 1)
        self.assertEqual(objection["ids"], ["mail-093"])
        self.assertFalse(objection["in_limited"])
        self.assertTrue(objection["in_full"])
        self.assertTrue(objection["joined_to_minutes"])
        self.assertTrue(objection["highlight_ok"])
        self.assertEqual(objection["date"], "2016-12-22")
        self.assertIn("Objection: I object to the big-endian decision", objection["quote"])

        self.assertEqual(obs["minutes_ids"], ["minutes-97-quic-00.html"])
        self.assertEqual(obs["join"]["total"], 186)
        self.assertEqual(obs["join"]["left_missing"], 1)
        self.assertEqual(obs["join"]["right_missing"], 0)
        self.assertTrue(
            any(
                edge["left"] == "mail-093"
                and edge["right"] == "minutes-97-quic-00.html"
                for edge in obs["join"]["objection_edges"]
            )
        )

    def test_three_decisions_dates_delays_byte_order_and_sentence_reopening(self):
        obs = self.obs
        mail_claims = obs["claims"]["mail"]
        notes_claims = obs["claims"]["notes"]
        decisions = [
            item for item in notes_claims if item["field"] == "record.decision"
        ]
        self.assertEqual(
            {item["value"] for item in decisions},
            {
                "Adopt transport draft.",
                "Adopt loss recovery draft.",
                "Use big-endian byte order.",
            },
        )
        self.assertTrue(all(item["highlight_ok"] for item in decisions))
        self.assertTrue(all(item["document"] == "minutes-97-quic-00.html" for item in decisions))

        date_claims = [item for item in notes_claims if item["field"] == "record.date"]
        self.assertEqual(len(date_claims), 1)
        self.assertEqual(date_claims[0]["value"], "2016-11-15")
        self.assertEqual(date_claims[0]["date"], "2016-11-13")
        self.assertTrue(date_claims[0]["highlight_ok"])
        session = date.fromisoformat(date_claims[0]["value"])

        calls = {
            item["value"]: item
            for item in mail_claims
            if item["field"] == "record.call"
        }
        confirmations = {
            item["value"]: item
            for item in mail_claims
            if item["field"] == "record.confirmation"
        }
        decision_values = {item["value"] for item in decisions}
        self.assertEqual(set(calls), decision_values)
        self.assertEqual(set(confirmations), decision_values)
        self.assertEqual(
            {
                value: (date.fromisoformat(item["date"]) - session).days
                for value, item in calls.items()
            },
            {
                "Adopt transport draft.": 1,
                "Adopt loss recovery draft.": 1,
                "Use big-endian byte order.": 36,
            },
        )
        self.assertEqual(
            {
                value: (date.fromisoformat(item["date"]) - session).days
                for value, item in confirmations.items()
            },
            {
                "Adopt transport draft.": 8,
                "Adopt loss recovery draft.": 8,
                "Use big-endian byte order.": 57,
            },
        )
        self.assertTrue(
            all(item["highlight_ok"] for item in [*calls.values(), *confirmations.values()])
        )

        self.assertEqual(len(obs["byte_order"]), 1)
        first = obs["byte_order"][0]
        self.assertEqual(first["date"], "2016-09-23")
        self.assertEqual(first["document"], "mail-001")
        self.assertIn("endianness", first["quote"])
        self.assertTrue(first["highlight_ok"])
        self.assertLess(first["start"], first["end"])
        self.assertEqual(obs["byte_order_hits"], 1)

        for root_name, claims in (("mail", mail_claims), ("notes", notes_claims)):
            self.assertEqual(len(obs["verify"][root_name]["statements"]), len(claims))
            self.assertTrue(obs["verify"][root_name]["all_reopened"])
            self.assertTrue(obs["verify"][root_name]["all_supported"])
            self.assertTrue(obs["verify"][root_name]["witness_quotes_match"])
        self.assertEqual(len(mail_claims), 8)
        self.assertEqual(len(notes_claims), 4)
        self.assertEqual(obs["wrong_date"]["support"], "Contradicted")
        self.assertEqual(obs["wrong_date"]["reopening"], "reopened")

    def test_incomplete_media_and_stale_highlight_after_edit(self):
        obs = self.obs
        media = obs["media"]
        self.assertEqual(media["describe_missing_media"], "absent")
        self.assertEqual(media["mail_describe_missing_media"], "absent")
        self.assertEqual(media["recordings"], "absent")
        self.assertEqual(media["transcripts"], "absent")
        self.assertEqual(media["transcript_total"], 0)
        self.assertEqual(media["transcript_ids"], [])
        self.assertEqual(media["speech_reader"], "absent")
        self.assertEqual(media["reader"], "declared-patterns/1")

        edit = obs["edit"]
        self.assertTrue(edit["pin_changed"])
        self.assertNotEqual(obs["pins"]["mail_initial"], obs["pins"]["mail_edited"])
        self.assertEqual(obs["pins"]["mail_restored"], obs["pins"]["mail_initial"])
        self.assertTrue(edit["stale_view"])
        self.assertEqual(edit["old_view_at"], obs["pins"]["mail_initial"])
        self.assertEqual(edit["current_pin"], obs["pins"]["mail_edited"])
        self.assertTrue(edit["record_hash_changed"])
        self.assertNotEqual(edit["old_record_hash"], edit["new_record_hash"])

        old_highlight = edit["old_highlight"]
        new_highlight = edit["new_highlight"]
        self.assertTrue(old_highlight["highlight_ok"])
        self.assertIn("endianness", old_highlight["quote"])
        self.assertTrue(new_highlight["highlight_ok"])
        self.assertIn("ordering", new_highlight["quote"])
        self.assertTrue(old_highlight["quote_changed"])

        stale_hash = edit["stale_hash_refused"]
        self.assertNotEqual(stale_hash["exit"], 0)
        self.assertTrue(stale_hash["mismatch"])
        self.assertIn("mismatch", stale_hash["message"])
        stale_citation = edit["stale_citation"]
        self.assertIn("failed", stale_citation["reopening"])
        self.assertEqual(stale_citation["support"], "Unassessed")
        self.assertIn("Invalid", stale_citation["citation"])
        self.assertIsNone(stale_citation["quote"])
        self.assertTrue(edit["old_citation_reopened"])

        journal = edit["journal"]
        self.assertTrue(journal["changed"])
        self.assertEqual(journal["kept_pin"], obs["pins"]["mail_edited"])
        self.assertTrue(journal["kept_new"])
        self.assertEqual(journal["finding_state"], "needs-review")
        self.assertTrue(journal["source_changed"])
        self.assertTrue(journal["answer_changed"])
        self.assertTrue(journal["flagged"])
        restore = edit["restore"]
        self.assertTrue(restore["pin_equals_initial"])
        self.assertEqual(restore["kept_pin"], obs["pins"]["mail_initial"])
        self.assertTrue(restore["cleared"])
        self.assertTrue(restore["changed"])

    def test_explicit_cli_paths_and_trials_redaction(self):
        with tempfile.TemporaryDirectory(prefix="quic-cli-") as temporary:
            tmp = Path(temporary)
            paths = write_fixture(tmp / "fixture")
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--mail",
                str(paths["mail"]),
                "--mail-edited",
                str(paths["mail-edited"]),
                "--notes",
                str(paths["notes"]),
                "--mail-recipe",
                str(paths["mail-recipe"]),
                "--notes-recipe",
                str(paths["notes-recipe"]),
                "--work",
                str(work),
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(cli_obs["limited"]["matched"], 93)
            self.assertEqual(cli_obs["limited"]["returned"], 10)
            self.assertFalse(cli_obs["limited"]["objection_in_limited"])
            self.assertNotEqual(cli_obs["edit"]["stale_hash_refused"]["exit"], 0)

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--mail",
                    str(tmp / "absent.jsonl"),
                    "--mail-edited",
                    str(paths["mail-edited"]),
                    "--notes",
                    str(paths["notes"]),
                    "--mail-recipe",
                    str(paths["mail-recipe"]),
                    "--notes-recipe",
                    str(paths["notes-recipe"]),
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing mail input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())

        # Run the same scenario through the trials runner with explicit files.
        with tempfile.TemporaryDirectory(prefix="quic-trial-") as temporary:
            tmp = Path(temporary)
            candidate = tmp / "candidate.json"
            _write_json(
                candidate,
                {
                    "name": "synthetic-ceek",
                    "revision": REVISION,
                    "binary": str(self.binary),
                    "binary_sha256": _sha256(self.binary),
                },
            )
            case = tmp / "case.json"
            _write_json(
                case,
                {
                    "case": "quic",
                    "scope": "Synthetic Seoul decisions across mail and minutes.",
                    "expected": [
                        "A limited page of ten reads among 93 matches cannot prove absence.",
                        "An edit preserves the old highlight and flags the kept query.",
                    ],
                    "rejected": [
                        "A stale record hash or citation is refused.",
                        "Missing recordings, transcripts and speech reader are named.",
                    ],
                    "scenario": str(MODULE),
                },
            )
            assets = tmp / "assets.json"
            _write_json(
                assets,
                {
                    "case": "quic",
                    "assets": [
                        {
                            "name": name,
                            "path": str(self.paths[name]),
                            "sha256": _sha256(self.paths[name]),
                        }
                        for name in (
                            "mail",
                            "mail-edited",
                            "notes",
                            "mail-recipe",
                            "notes-recipe",
                        )
                    ],
                },
            )
            ceilings = {
                "wall_s": 120,
                "searches": 20,
                "fetches": 40,
                "rounds": 5,
                "tokens": 4000,
                "spend": 0.0,
            }
            grant = tmp / "grant.json"
            _write_json(
                grant,
                {
                    "grant": "synthetic-quic-1",
                    "case": "quic",
                    "revision": REVISION,
                    "binary_sha256": _sha256(self.binary),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(assets),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": ceilings,
                    "private_sentinels": [],
                },
            )
            output = tmp / "private-output"
            info = preflight(
                candidate,
                case,
                assets,
                grant,
                ceilings=ceilings,
                output_dir=output,
            )
            self.assertTrue(info["ok"])
            self.assertFalse(output.exists())

            summary = run_trial(
                candidate, case, assets, grant, output, ceilings=ceilings
            )
            self.assertEqual(summary["status"], "complete")
            self.assertEqual(summary["results"]["limited"]["matched"], 93)
            self.assertEqual(summary["results"]["limited"]["returned"], 10)
            self.assertTrue(summary["results"]["full"]["objection_in_full"])
            self.assertEqual(summary["results"]["media"]["transcripts"], "absent")
            self.assertTrue(summary["results"]["edit"]["stale_hash_refused"])
            self.assertTrue(summary["results"]["edit"]["journal_flagged"])
            self.assertLessEqual(summary["usage"]["searches"], ceilings["searches"])
            self.assertLessEqual(summary["usage"]["fetches"], ceilings["fetches"])

            results_text = json.dumps(summary["results"], ensure_ascii=False)
            for raw_value in (
                "Objection:",
                "endianness",
                "2016-11-15",
                "Adopt transport draft",
                "mail-093",
                "minutes-97-quic-00.html",
            ):
                self.assertNotIn(raw_value, results_text)
            raw_names = {entry["name"] for entry in summary["raw"]}
            self.assertIn("observations.json", raw_names)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertIn("Objection:", raw_observations)

            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=ceilings
            )
            self.assertEqual(verified["results"], summary["results"])


if __name__ == "__main__":
    unittest.main()
