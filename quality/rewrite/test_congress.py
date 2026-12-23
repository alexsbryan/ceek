"""Synthetic evaluation of the Congress record workflow scenario.

The fixture holds trades and floor speeches for three members, missing and
blank owners, several group pages, a dated Khanna speech, Khanna trades in
five issuers held by several owners, Carter speeches with no exact declared
drug-price term but nearby word matches, and a known metadata key outside a
match.  Expected answers live only here; ``congress.py`` contains no answer
key.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from congress import CongressError, registered_prepared_sha256, run_case
from trials import preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/congress.py"
REVISION = "a" * 40
REGISTERED_PREPARED = (
    "ab7713fedb68b101b23c1e5144a62f13d24c88462de79058b9832480e5221703"
)


def _binary():
    override = os.environ.get("CEEK_CONGRESS_BINARY")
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


def _trade(
    document,
    *,
    member_id,
    common_name,
    issuer,
    owner=...,
    date,
    scanned="no",
):
    record = {
        "id": document,
        "kind": "trade",
        "date": date,
        "transaction_date": date,
        "title": f"Trade: {common_name} {issuer} ({date})",
        "content": (
            f"Periodic transaction report {document}: a purchase of {issuer} "
            f"held by owner [{owner if owner is not ... else 'not given'}], "
            f"traded on {date}."
        ),
        "url": f"https://example.test/{document}",
        "member_id": member_id,
        "common_name": common_name,
        "issuer": issuer,
        "transaction_date": date,
        "scanned_form": scanned,
    }
    if owner is not ...:
        record["owner"] = owner
    return record


def _speech(document, *, member_id, common_name, date, title, content):
    return {
        "id": document,
        "kind": "speech",
        "date": date,
        "title": title,
        "content": content,
        "url": f"https://example.test/{document}",
        "member_id": member_id,
        "common_name": common_name,
    }


def _records():
    records = [
        _trade(
            "trade-k1",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="APPLE",
            owner="spouse",
            date="2025-01-10",
            scanned="yes",
        ),
        _trade(
            "trade-k2",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="APPLE",
            owner="dependent child",
            date="2025-01-10",
        ),
        _trade(
            "trade-k3",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="ALPHABET",
            owner="member",
            date="2025-02-01",
        ),
        _trade(
            "trade-k4",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="NVIDIA",
            owner="spouse",
            date="2025-02-01",
        ),
        _trade(
            "trade-k5",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="BROADCOM",
            owner="joint",
            date="2025-03-15",
        ),
        _trade(
            "trade-k6",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="TESLA",
            owner="",
            date="2025-03-15",
        ),
        _trade(
            "trade-k7",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="TESLA",
            date="2025-03-16",
        ),
        _trade(
            "trade-k8",
            member_id="K001",
            common_name="Ro Khanna",
            issuer="MICROSOFT",
            owner="member",
            date="2025-04-01",
        ),
        _trade(
            "trade-a1",
            member_id="E001",
            common_name="Ada Example",
            issuer="APPLE",
            owner="member",
            date="2025-01-11",
        ),
        _trade(
            "trade-c1",
            member_id="C001",
            common_name="Buddy Carter",
            issuer="TESLA",
            owner="member",
            date="2025-02-02",
        ),
        _speech(
            "speech-k1",
            member_id="K001",
            common_name="Ro Khanna",
            date="2025-06-10",
            title="TAXING THE TRILLION-DOLLAR COMPANIES",
            content=(
                "Apple, Google, Invidia (Nvidia), Broadcom, and Tesla are "
                "named in this synthetic floor speech."
            ),
        ),
        _speech(
            "speech-k2",
            member_id="K001",
            common_name="Ro Khanna",
            date="2025-06-11",
            title="ANOTHER FLOOR SPEECH",
            content="Apple and Nvidia are mentioned on another day.",
        ),
        _speech(
            "speech-a1",
            member_id="E001",
            common_name="Ada Example",
            date="2025-06-10",
            title="SYNTHETIC REMARKS",
            content=(
                "Apple, Google, Invidia, Broadcom, and Tesla. "
                "Part D drug prices are also mentioned."
            ),
        ),
        _speech(
            "speech-c1",
            member_id="C001",
            common_name="Buddy Carter",
            date="2025-01-05",
            title="HEALTH CARE",
            content=(
                "We should lower the cost of a prescription drug for families."
            ),
        ),
        _speech(
            "speech-c2",
            member_id="C001",
            common_name="Buddy Carter",
            date="2025-02-05",
            title="MEDICARE",
            content="medication and savings matter for seniors.",
        ),
        _speech(
            "speech-c3",
            member_id="C001",
            common_name="Buddy Carter",
            date="2025-03-05",
            title="PHARMACY",
            content=(
                "The pharmacy benefit manager discussed generic options."
            ),
        ),
        _speech(
            "speech-c4",
            member_id="C001",
            common_name="Buddy Carter",
            date="2025-04-05",
            title="ENERGY",
            content="The price of fuel and cheaper energy.",
        ),
    ]
    return records


def _recipe():
    return {
        "corpus": "congress-synthetic",
        "scope": "Synthetic Congress trades and floor speech for the workflow",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.kind": "One"}},
        "rules": [],
    }


def write_fixture(directory: Path) -> dict[str, Path]:
    directory.mkdir(parents=True, exist_ok=True)
    prepared = directory / "congress-119.jsonl"
    recipe = directory / "congress.recipe.json"
    _write_jsonl(prepared, _records())
    _write_json(recipe, _recipe())
    return {"prepared": prepared, "recipe": recipe}


class CongressWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.paths = write_fixture(cls.tmp / "fixture")
        cls.digest = _sha256(cls.paths["prepared"])
        cls.obs = run_case(
            cls.binary,
            prepared=cls.paths["prepared"],
            recipe=cls.paths["recipe"],
            expected_sha256=cls.digest,
            page_size=2,
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_reconciles_totals_pages_groups_and_missing_values(self):
        obs = self.obs
        self.assertTrue(obs["prepared"]["matches"])
        self.assertEqual(obs["prepared"]["sha256"], self.digest)
        self.assertEqual(obs["pins"]["built"], obs["pins"]["current"])
        self.assertEqual(obs["describe"]["corpus"], "congress-synthetic")
        self.assertEqual(obs["describe"]["missing_media"], "absent")

        kinds = obs["kind_groups"]
        self.assertEqual(kinds["matched"], 17)
        self.assertEqual(kinds["missing"], 0)
        self.assertEqual(kinds["total_groups"], 2)
        self.assertEqual(kinds["counts"], {"speech": 7, "trade": 10})
        self.assertEqual(sum(kinds["counts"].values()) + kinds["missing"], 17)

        members = obs["trading_members"]
        self.assertEqual(members["matched"], 10)
        self.assertEqual(members["missing"], 0)
        self.assertEqual(members["total_groups"], 3)
        self.assertEqual(members["pages"], 2)
        self.assertEqual(members["counts"], {"C001": 1, "E001": 1, "K001": 8})
        self.assertEqual(
            sum(members["counts"].values()) + members["missing"], members["matched"]
        )

        khanna_issuers = obs["khanna_trades"]["issuer_groups"]
        self.assertEqual(khanna_issuers["matched"], 8)
        self.assertEqual(khanna_issuers["missing"], 0)
        self.assertEqual(khanna_issuers["total_groups"], 6)
        self.assertEqual(khanna_issuers["pages"], 3)
        self.assertEqual(
            khanna_issuers["counts"],
            {
                "ALPHABET": 1,
                "APPLE": 2,
                "BROADCOM": 1,
                "MICROSOFT": 1,
                "NVIDIA": 1,
                "TESLA": 2,
            },
        )

        self.assertEqual(
            obs["missing_values"],
            {
                "kind": 0,
                "trading_members": 0,
                "khanna_issuer": 0,
                "khanna_owner": 1,
                "khanna_date": 0,
            },
        )

    def test_khanna_speech_trades_dates_and_multiple_owners(self):
        speech = self.obs["khanna_speech"]
        self.assertEqual(speech["date_total"], 1)
        self.assertEqual(speech["ids"], ["speech-k1"])
        self.assertEqual(len(speech["speeches"]), 1)
        found = speech["speeches"][0]
        self.assertEqual(found["date"], "2025-06-10")
        self.assertEqual(found["common_name"], "Ro Khanna")
        self.assertIn("TRILLION", found["title"])
        self.assertIn("Apple", found["excerpt"])
        self.assertIn("Invidia", found["excerpt"])
        self.assertTrue(all(found["companies_present"].values()))
        self.assertTrue(all(item["total"] == 1 for item in speech["term_hits"]))

        trades = self.obs["khanna_trades"]
        self.assertEqual(trades["total"], 7)
        self.assertEqual(
            [item["issuer"] for item in trades["issuers"]],
            ["APPLE", "ALPHABET", "NVIDIA", "BROADCOM", "TESLA"],
        )
        self.assertEqual(
            {item["issuer"]: item["total"] for item in trades["issuers"]},
            {
                "APPLE": 2,
                "ALPHABET": 1,
                "NVIDIA": 1,
                "BROADCOM": 1,
                "TESLA": 2,
            },
        )
        self.assertEqual(
            trades["owner_counts"],
            {
                "": 1,
                "dependent child": 1,
                "joint": 1,
                "member": 1,
                "spouse": 2,
            },
        )
        self.assertEqual(trades["owner_missing"], 1)
        self.assertEqual(trades["owner_blank"], 1)
        self.assertEqual(
            trades["date_counts"],
            {
                "2025-01-10": 2,
                "2025-02-01": 2,
                "2025-03-15": 2,
                "2025-03-16": 1,
            },
        )
        self.assertEqual(trades["date_missing"], 0)
        self.assertEqual(len(trades["trades"]), 7)
        by_id = {item["document"]: item for item in trades["trades"]}
        self.assertIsNone(by_id["trade-k7"]["owner"])
        self.assertEqual(by_id["trade-k6"]["owner"], "")
        self.assertEqual(by_id["trade-k1"]["owner"], "spouse")
        self.assertEqual(by_id["trade-k1"]["date"], "2025-01-10")
        self.assertEqual(by_id["trade-k4"]["issuer"], "NVIDIA")
        self.assertEqual(
            sum(trades["owner_counts"].values()) + trades["owner_missing"],
            trades["total"],
        )
        self.assertEqual(
            sum(trades["date_counts"].values()) + trades["date_missing"],
            trades["total"],
        )

    def test_carter_scope_nearby_true_zero_unknown_and_partial_search(self):
        carter = self.obs["carter"]
        self.assertEqual(carter["full"]["total"], 4)
        self.assertEqual(carter["full"]["returned"], 4)
        self.assertEqual(carter["full"]["ids"], [
            "speech-c1",
            "speech-c2",
            "speech-c3",
            "speech-c4",
        ])
        self.assertEqual(carter["limited"]["total"], 4)
        self.assertEqual(carter["limited"]["returned"], 1)
        self.assertEqual(len(carter["limited"]["ids"]), 1)
        self.assertTrue(carter["limited"]["matched_exceeds_returned"])
        self.assertEqual(carter["searched"], 4)
        self.assertEqual(len(carter["term_hits"]), 13)
        self.assertTrue(carter["all_terms_zero"])
        self.assertTrue(all(item["total"] == 0 for item in carter["term_hits"]))
        self.assertTrue(all(item["ids"] == [] for item in carter["term_hits"]))
        self.assertEqual(carter["nearby_count"], 2)
        self.assertEqual(
            [item["document"] for item in carter["nearby"]],
            ["speech-c1", "speech-c2"],
        )
        first = carter["nearby"][0]
        self.assertTrue(first["drug_terms"])
        self.assertTrue(first["price_terms"])
        self.assertIn("drug", first["drug_terms"])
        self.assertIn("cost", first["price_terms"])
        self.assertIn("cost", first["excerpt"])
        second = carter["nearby"][1]
        self.assertIn("medication", second["drug_terms"])
        self.assertIn("savings", second["price_terms"])

        true_zero = self.obs["true_zero"]
        self.assertEqual(true_zero["total"], 0)
        self.assertEqual(true_zero["ids"], [])
        self.assertTrue(true_zero["is_zero"])
        self.assertFalse(true_zero["refused"])

        unknown = self.obs["unknown_key"]
        self.assertNotEqual(unknown["exit"], 0)
        self.assertTrue(unknown["refused"])
        self.assertIn("unknown", unknown["message"].lower())

    def test_changed_digest_and_invalid_pin_refused_before_work(self):
        self.assertEqual(registered_prepared_sha256(), REGISTERED_PREPARED)
        wrong = "0" * 64
        work = self.tmp / "never-wrong-digest"
        with self.assertRaises(CongressError) as caught:
            run_case(
                self.binary,
                prepared=self.paths["prepared"],
                recipe=self.paths["recipe"],
                expected_sha256=wrong,
                work=work,
            )
        message = str(caught.exception)
        self.assertIn("digest mismatch", message)
        self.assertIn(wrong, message)
        self.assertFalse(work.exists())

        bad = self.tmp / "never-bad-pin"
        with self.assertRaises(CongressError) as caught:
            run_case(
                self.binary,
                prepared=self.paths["prepared"],
                recipe=self.paths["recipe"],
                expected_sha256="not-a-digest",
                work=bad,
            )
        self.assertIn("expected digest", str(caught.exception))
        self.assertFalse(bad.exists())

        missing = self.tmp / "never-missing-input"
        with self.assertRaises(CongressError) as caught:
            run_case(
                self.binary,
                prepared=self.tmp / "absent.jsonl",
                recipe=self.paths["recipe"],
                expected_sha256=self.digest,
                work=missing,
            )
        self.assertIn("missing prepared input", str(caught.exception))
        self.assertFalse(missing.exists())

    def test_explicit_cli_paths_and_trials_redaction(self):
        with tempfile.TemporaryDirectory(prefix="congress-cli-") as temporary:
            tmp = Path(temporary)
            paths = write_fixture(tmp / "fixture")
            digest = _sha256(paths["prepared"])
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--prepared",
                str(paths["prepared"]),
                "--recipe",
                str(paths["recipe"]),
                "--expected-sha256",
                digest,
                "--page-size",
                "2",
                "--work",
                str(work),
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(cli_obs["kind_groups"]["matched"], 17)
            self.assertEqual(cli_obs["trading_members"]["pages"], 2)
            self.assertEqual(cli_obs["khanna_trades"]["total"], 7)
            self.assertEqual(cli_obs["carter"]["nearby_count"], 2)
            self.assertIn("Ro Khanna", json.dumps(cli_obs))

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--prepared",
                    str(tmp / "absent.jsonl"),
                    "--recipe",
                    str(paths["recipe"]),
                    "--expected-sha256",
                    digest,
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing prepared input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())

        with tempfile.TemporaryDirectory(prefix="congress-trial-") as temporary:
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
                    "case": "congress",
                    "scope": "Synthetic Congress totals, groups and member joins.",
                    "expected": [
                        "All group pages reconcile totals and surface missing values.",
                        "Khanna's speech and trades join on issuer, date and owner.",
                    ],
                    "rejected": [
                        "A changed prepared digest is refused before any work.",
                        "An unknown key is refused and a limited page cannot prove absence.",
                    ],
                    "scenario": str(MODULE),
                },
            )
            expected = tmp / "expected-sha256.txt"
            expected.write_text(self.digest + "\n", encoding="utf-8")
            assets = tmp / "assets.json"
            _write_json(
                assets,
                {
                    "case": "congress",
                    "assets": [
                        {
                            "name": name,
                            "path": str(path),
                            "sha256": _sha256(path),
                        }
                        for name, path in (
                            ("prepared", self.paths["prepared"]),
                            ("recipe", self.paths["recipe"]),
                            ("expected-sha256", expected),
                        )
                    ],
                },
            )
            ceilings = {
                "wall_s": 120,
                "searches": 300,
                "fetches": 100,
                "rounds": 5,
                "tokens": 4000,
                "spend": 0.0,
            }
            grant = tmp / "grant.json"
            _write_json(
                grant,
                {
                    "grant": "synthetic-congress-1",
                    "case": "congress",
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
            results = summary["results"]
            self.assertEqual(results["kind_groups"]["matched"], 17)
            self.assertEqual(results["trading_members"]["total_groups"], 3)
            self.assertEqual(results["khanna_trades"]["total"], 7)
            self.assertEqual(results["khanna_trades"]["owner_missing"], 1)
            self.assertEqual(results["carter"]["nearby_count"], 2)
            self.assertTrue(results["true_zero"]["is_zero"])
            self.assertTrue(results["unknown_key"]["refused"])
            self.assertLessEqual(summary["usage"]["searches"], ceilings["searches"])
            self.assertLessEqual(summary["usage"]["fetches"], ceilings["fetches"])

            results_text = json.dumps(results, ensure_ascii=False)
            for raw_value in (
                "Ro Khanna",
                "Buddy Carter",
                "Ada Example",
                "2025-06-10",
                "Apple",
                "Invidia",
                "ALPHABET",
                "spouse",
                "dependent child",
                "drug",
                "prescription",
                "HEALTH CARE",
                "speech-k1",
                "trade-k1",
                "https://example.test",
            ):
                self.assertNotIn(raw_value, results_text)
            raw_names = {entry["name"] for entry in summary["raw"]}
            self.assertIn("observations.json", raw_names)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertIn("Ro Khanna", raw_observations)
            self.assertIn("Invidia", raw_observations)
            self.assertIn("HEALTH CARE", raw_observations)

            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=ceilings
            )
            self.assertEqual(verified["results"], summary["results"])


if __name__ == "__main__":
    unittest.main()
