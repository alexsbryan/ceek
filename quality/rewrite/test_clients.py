"""Synthetic evaluation of the four clients and the three live views.

The fixture is a three-record corpus with Unicode text, a note and a cost in
each record, two authors and two buckets, plus an edited copy whose first
record changes value.  Expected counts and values live only in this verifier;
``clients.py`` contains no answer key.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from clients import run_case
from trials import TrialError, preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/clients.py"
REVISION = "a" * 40
CANARY = "PRIVATE-CANARY-CLIENTS"


def _binary():
    override = os.environ.get("CEEK_CLIENTS_BINARY")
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
    path.write_text(
        "".join(
            json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            for record in records
        ),
        encoding="utf-8",
    )


def _records(edited=False):
    first = "𝔘nïcode 😀 note café <b>bold</b> £10 cost £10"
    if edited:
        first = first.replace("£10", "£15")
    return [
        {
            "id": "doc-a",
            "content": first,
            "url": "https://example.test/doc-a",
            "author": "Ada",
            "bucket": "bucket-a",
            "date": "2026-01-01",
        },
        {
            "id": "doc-b",
            "content": "Second record note plain £20 cost £20",
            "url": "https://example.test/doc-b",
            "author": "Grace",
            "bucket": "bucket-b",
            "date": "2026-01-02",
        },
        {
            "id": "doc-c",
            "content": f"Third record note tram {CANARY} £30 cost £30",
            "url": "https://example.test/doc-c",
            "author": "Ada",
            "bucket": "bucket-a",
            "date": "2026-01-03",
        },
    ]


def _recipe():
    return {
        "corpus": "clients-synthetic",
        "scope": "Synthetic client differential corpus",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.cost": "One", "record.note": "One"}},
        "rules": [
            {
                "field": "record.cost",
                "pattern": "cost (?<value>£[0-9]+)",
                "subject": "record",
            },
            {
                "field": "record.note",
                "pattern": "(?s)note (?<value>.+?) £[0-9]+",
                "subject": "record",
            },
        ],
    }


def write_fixture(directory: Path) -> dict[str, Path]:
    directory.mkdir(parents=True, exist_ok=True)
    paths = {
        "recipe": directory / "recipe.json",
        "records": directory / "records.jsonl",
        "records-edited": directory / "records-edited.jsonl",
    }
    _write_json(paths["recipe"], _recipe())
    _write_jsonl(paths["records"], _records())
    _write_jsonl(paths["records-edited"], _records(edited=True))
    return paths


class ClientsTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.paths = write_fixture(cls.tmp / "fixture")
        cls.obs = run_case(
            cls.binary,
            recipe=cls.paths["recipe"],
            records=cls.paths["records"],
            records_edited=cls.paths["records-edited"],
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_capability_negotiation_and_entire_operation_list_agree(self):
        caps = self.obs["capabilities"]
        operations = caps["operations"]
        self.assertGreaterEqual(caps["operation_count"], 46)
        self.assertEqual(caps["operation_count"], len(operations))
        self.assertEqual(caps["disagreement"], [])
        self.assertEqual(caps["writer_manifest_disagreement"], [])
        self.assertEqual(caps["read_only_manifest_disagreement"], [])
        self.assertEqual(caps["unreachable"], [])
        self.assertEqual(caps["cli_inventory"], sorted(operations))
        self.assertEqual(caps["mcp_inventory"], sorted(operations))
        self.assertEqual(caps["chat_inventory"], sorted(operations))
        self.assertEqual(caps["http_inventory"], sorted(operations))
        self.assertEqual(caps["read_only_unexpected"], [])
        for operation in (
            "build",
            "install",
            "pack",
            "correction",
            "keep-query",
            "update-journal",
            "research",
            "investigate",
        ):
            self.assertIn(operation, caps["read_only_missing"])
        self.assertTrue(caps["writer"]["cli"]["read_only"] is False)
        self.assertTrue(caps["read_only"]["cli"]["read_only"] is True)
        self.assertEqual(caps["writer"]["cli"]["version"], 1)
        self.assertEqual(caps["read_only"]["cli"]["capability"], "read-only")
        for adapter in ("mcp", "chat", "http"):
            self.assertEqual(caps["writer"][adapter], caps["writer"]["cli"])
            self.assertEqual(caps["read_only"][adapter], caps["read_only"]["cli"])
        self.assertEqual(caps["version_disagreement"]["status"], 400)
        self.assertEqual(
            caps["version_disagreement"]["kind"], "unsupported_version"
        )

    def test_differential_operations_and_raw_transport_responses(self):
        differential = self.obs["differential"]
        self.assertEqual(differential["disagreements"], [])
        compared = set(differential["compared"])
        for operation in (
            "recipe-test",
            "progress",
            "search",
            "read",
            "align",
            "verify",
            "consult",
            "prove",
            "falsify",
            "correction",
            "corrections",
            "map",
            "explore",
            "claims",
            "describe",
            "open-document",
            "select",
            "groups",
            "ask",
            "join",
            "rulings",
            "questions",
            "survey",
            "citation-chain",
            "challenge",
            "keep-query",
            "inspect-archive",
            "verify-package",
        ):
            self.assertIn(operation, compared)
            self.assertTrue(
                differential["operations"][operation]["equal"], operation
            )

        transport = self.obs["transport_responses"]
        for adapter in ("cli", "mcp", "chat", "http"):
            for operation in ("ask", "map", "claims", "verify", "consult"):
                self.assertIn(operation, transport[adapter])
        # Raw responses were captured before normalization.
        self.assertIn("£10", transport["cli"]["ask"]["stdout"])
        self.assertIn("structuredContent", transport["mcp"]["ask"]["line"])
        self.assertIn("£10", transport["chat"]["ask"]["response"]["content"])
        self.assertIn("£10", transport["http"]["ask"]["body"])
        self.assertIn("group:bucket:bucket-a", transport["cli"]["map"]["stdout"])
        self.assertIn("£10", transport["http"]["read"]["body"])

    def test_read_only_install_is_refused_through_every_client(self):
        install = self.obs["authority"]["read_only_install"]
        self.assertTrue(install["equal"])
        self.assertFalse(install["root_created"])
        for adapter in ("cli", "mcp", "chat", "http"):
            entry = install["adapters"][adapter]
            self.assertEqual(entry["status"], "error")
            self.assertEqual(entry["kind"], "capability_denied")
            self.assertEqual(entry["capability"], "read-only")
            self.assertEqual(entry["operation"], "install")
            self.assertEqual(
                entry["message"], "read-only capability cannot perform install"
            )

    def test_unauthorized_path_is_denied_before_io(self):
        unauthorized = self.obs["authority"]["unauthorized_path"]
        self.assertEqual(unauthorized["adapters"]["mcp"]["kind"], "path_denied")
        self.assertEqual(unauthorized["adapters"]["chat"]["kind"], "path_denied")
        self.assertEqual(unauthorized["adapters"]["http"]["kind"], "path_denied")
        self.assertTrue(unauthorized["cli_explicit_allowed"])
        self.assertTrue(unauthorized["outside_unchanged"])
        self.assertEqual(
            self.obs["transport_responses"]["http"]["unauthorized"]["status"], 403
        )
        self.assertEqual(
            self.obs["transport_responses"]["mcp"]["unauthorized"]["response"][
                "result"
            ]["structuredContent"]["error"]["code"],
            "path_denied",
        )

    def test_partial_selector_and_missing_original_never_fall_back(self):
        partial = self.obs["authority"]["partial_read"]
        self.assertTrue(partial["all_refused"])
        self.assertTrue(partial["cli_serde_mapped"])
        self.assertFalse(partial["root_created"])
        for adapter in ("cli", "mcp", "chat", "http"):
            self.assertEqual(partial["fields"][adapter], "quote_hash")
            self.assertEqual(
                partial["adapters"][adapter]["kind"], "missing_selector"
            )
        self.assertTrue(partial["adapters"]["cli"]["cli_serde"])

        partial_open = self.obs["authority"]["partial_open_document"]
        self.assertTrue(partial_open["all_refused"])
        self.assertEqual(partial_open["fields"]["http"], "record_hash")
        self.assertEqual(
            partial_open["adapters"]["http"]["kind"], "missing_selector"
        )
        self.assertEqual(
            partial_open["adapters"]["mcp"]["kind"], "invalid_arguments"
        )
        self.assertEqual(
            partial_open["adapters"]["chat"]["kind"], "invalid_arguments"
        )

        self.assertTrue(self.obs["authority"]["mismatch_hash"]["all_refused"])
        for adapter in ("cli", "mcp", "chat", "http"):
            self.assertEqual(
                self.obs["authority"]["mismatch_hash"]["kinds"][adapter],
                "operation",
            )
        self.assertTrue(self.obs["authority"]["missing_document"]["all_refused"])
        for adapter in ("cli", "mcp", "chat", "http"):
            self.assertEqual(
                self.obs["authority"]["missing_document"]["kinds"][adapter],
                "operation",
            )

    def test_live_views_receipt_navigation_and_revision_refresh(self):
        live = self.obs["live_views"]
        for path in ("/map", "/explore", "/claims", "/app.js", "/port.js", "/style.css"):
            self.assertEqual(live["assets"][path]["status"], 200, path)
            self.assertTrue(live["assets"][path]["marker"], path)
        self.assertEqual(live["assets"]["/map"]["content_type"], "text/html; charset=utf-8")
        initial = live["initial"]
        self.assertEqual(initial["map"]["documents"], 3)
        self.assertEqual(initial["map"]["groups"], 2)
        self.assertEqual(initial["explore"]["matched"], 3)
        self.assertEqual(initial["explore"]["documents"], 3)
        self.assertEqual(initial["claims"]["claims"], 6)
        self.assertEqual(initial["describe"]["missing_media"], "absent")
        self.assertTrue(initial["document_receipt"]["highlight_ok"])
        self.assertTrue(initial["document_receipt"]["text_matches_original"])
        self.assertEqual(initial["document_receipt"]["document"], "doc-a")
        self.assertTrue(initial["claim_receipt"]["highlight_ok"])
        self.assertIn("cost £10", initial["claim_receipt"]["quote"])

        edited = live["edited"]
        self.assertTrue(edited["pin_changed"])
        self.assertTrue(edited["restored_equals_initial"])
        self.assertTrue(edited["refreshed_equals_initial"])
        self.assertEqual(
            self.obs["pins"]["edited"]["revision"],
            self.obs["pins"]["edited_alt"]["revision"],
        )
        self.assertEqual(
            self.obs["pins"]["restored"]["revision"],
            self.obs["pins"]["initial"]["revision"],
        )
        self.assertTrue(edited["stale_view"])
        self.assertEqual(
            edited["old_view_at"]["revision"],
            self.obs["pins"]["initial"]["revision"],
        )
        self.assertEqual(
            edited["describe"]["current"]["revision"],
            self.obs["pins"]["edited"]["revision"],
        )
        self.assertEqual(len(edited["describe"]["revisions"]), 2)
        self.assertTrue(edited["old_pin_ok"])
        self.assertTrue(edited["new_pin_ok"])
        self.assertTrue(edited["old_hash_at_new_refused"])
        self.assertTrue(edited["new_hash_at_old_refused"])
        self.assertTrue(edited["delta_changed_document"])
        self.assertIn("document:doc-a", edited["delta"]["changed"])
        self.assertTrue(edited["new_claim_highlight_ok"])
        self.assertIn("£15", edited["new_quote"])

    def test_changed_and_restored_journal_state(self):
        corrections = self.obs["journal"]["corrections"]
        self.assertEqual(corrections["initial"]["state"], "current")
        self.assertFalse(corrections["initial"]["source_changed"])
        self.assertEqual(corrections["after_edit"]["state"], "needs-review")
        self.assertTrue(corrections["after_edit"]["source_changed"])
        self.assertEqual(corrections["restored"]["state"], "current")
        self.assertFalse(corrections["restored"]["source_changed"])

        kept = self.obs["journal"]["kept"]
        self.assertFalse(kept["initial_changed"])
        self.assertEqual(kept["initial_findings"], 0)
        self.assertTrue(kept["after_edit_changed"])
        self.assertEqual(kept["after_edit_finding_state"], "needs-review")
        self.assertTrue(kept["after_edit_source_changed"])
        self.assertTrue(kept["after_edit_answer_changed"])

    def test_explicit_cli_paths_and_trials_redaction(self):
        with tempfile.TemporaryDirectory(prefix="clients-cli-") as temporary:
            tmp = Path(temporary)
            paths = write_fixture(tmp / "fixture")
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--recipe",
                str(paths["recipe"]),
                "--records",
                str(paths["records"]),
                "--records-edited",
                str(paths["records-edited"]),
                "--work",
                str(work),
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(cli_obs["capabilities"]["disagreement"], [])
            self.assertEqual(cli_obs["differential"]["disagreements"], [])
            self.assertTrue(cli_obs["authority"]["read_only_install"]["equal"])

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--recipe",
                    str(paths["recipe"]),
                    "--records",
                    str(tmp / "absent.jsonl"),
                    "--records-edited",
                    str(paths["records-edited"]),
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing records input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())

        # Run the same scenario through the trials runner with explicit files.
        with tempfile.TemporaryDirectory(prefix="clients-trial-") as temporary:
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
                    "case": "clients",
                    "scope": "Synthetic differential clients and live views.",
                    "expected": [
                        "All four adapters expose the entire registered operation list.",
                        "A live view opens exact receipts and keeps an old pin after an edit.",
                    ],
                    "rejected": [
                        "A read-only install, unauthorized path and partial selector refuse.",
                        "A changed record hash or absent document never falls back.",
                    ],
                    "scenario": str(MODULE),
                },
            )
            assets = tmp / "assets.json"
            _write_json(
                assets,
                {
                    "case": "clients",
                    "assets": [
                        {
                            "name": name,
                            "path": str(self.paths[name]),
                            "sha256": _sha256(self.paths[name]),
                        }
                        for name in ("recipe", "records", "records-edited")
                    ],
                },
            )
            ceilings = {
                "wall_s": 240,
                "searches": 500,
                "fetches": 100,
                "rounds": 20,
                "tokens": 100000,
                "spend": 0.0,
            }
            grant = tmp / "grant.json"
            _write_json(
                grant,
                {
                    "grant": "synthetic-clients-1",
                    "case": "clients",
                    "revision": REVISION,
                    "binary_sha256": _sha256(self.binary),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(assets),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": ceilings,
                    "private_sentinels": [CANARY],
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
            results = summary["results"]
            self.assertEqual(results["capabilities"]["disagreement_count"], 0)
            self.assertEqual(results["capabilities"]["unreachable_count"], 0)
            self.assertEqual(results["differential"]["disagreements"], [])
            self.assertTrue(results["authority"]["read_only_install"]["equal"])
            self.assertFalse(results["authority"]["read_only_install"]["root_created"])
            self.assertEqual(
                results["authority"]["partial_read"]["field"], "quote_hash"
            )
            self.assertTrue(results["authority"]["partial_read"]["cli_serde_mapped"])
            self.assertTrue(results["live_views"]["edited"]["stale_view"])
            self.assertEqual(
                results["journal"]["corrections"]["after_edit_state"],
                "needs-review",
            )
            self.assertLessEqual(summary["usage"]["searches"], ceilings["searches"])
            self.assertLessEqual(summary["usage"]["wall_s"], ceilings["wall_s"])

            results_text = json.dumps(results, ensure_ascii=False)
            for raw_value in (
                CANARY,
                "£10",
                "£15",
                "café",
                "doc-a",
                "doc-b",
                "cost £",
                "https://example.test",
                "PRIVATE-CANARY",
            ):
                self.assertNotIn(raw_value, results_text)
            raw_names = {entry["name"] for entry in summary["raw"]}
            self.assertIn("observations.json", raw_names)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertIn(CANARY, raw_observations)
            self.assertIn("transport_responses", raw_observations)
            self.assertIn("£10", raw_observations)
            self.assertIn("doc-a", raw_observations)

            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=ceilings
            )
            self.assertEqual(verified["results"], summary["results"])


if __name__ == "__main__":
    unittest.main()
