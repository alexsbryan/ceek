import copy
import hashlib
import json
import os
import platform
import subprocess
import tempfile
import unittest
from pathlib import Path

from releasecheck import ReleaseRefusal, run_smoke, verify_receipt

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "rewrite/fixtures"
REVISION = "0123456789abcdef0123456789abcdef01234567"


def _binary():
    override = os.environ.get("CEEK_RELEASE_BINARY")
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


def _digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class ReleaseCheckTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls.digest = _digest(cls.binary)
        cls.receipt = run_smoke(
            cls.binary,
            REVISION,
            expected_sha256=cls.digest,
            fixtures=FIXTURES,
        )

    def test_successful_offline_round_trip(self):
        receipt = self.receipt
        self.assertEqual(receipt["version"], 1)
        self.assertEqual(receipt["status"], "passed")
        self.assertEqual(receipt["revision"], REVISION)
        self.assertEqual(receipt["platform"]["system"], platform.system())
        self.assertEqual(receipt["platform"]["machine"], platform.machine())
        self.assertEqual(receipt["binary"]["sha256"], self.digest)
        self.assertEqual(receipt["binary"]["name"], self.binary.name)

        ids = receipt["ids"]
        self.assertEqual(ids["build"]["corpus"], "falkirk")
        self.assertEqual(ids["package"], ids["build"])
        self.assertEqual(ids["citation"]["document"], "act-and-construction.md")
        self.assertEqual(len(ids["citation"]["quote_hash"]), 64)
        self.assertEqual(ids["installs"][0]["answer"]["status"], "Stated")
        self.assertEqual(
            [row["value"] for row in ids["installs"][0]["answer"]["rows"]],
            ["£223,400"],
        )
        self.assertEqual(len(ids["installs"][0]["answer"]["coverage"]["examined"]), 5)
        self.assertEqual(len(ids["research"]["claims"]), 5)
        self.assertTrue(
            all(claim["verdict"] == "CouldNotJudge" for claim in ids["research"]["claims"])
        )
        self.assertEqual(ids["research"]["at"], ids["build"])

        evidence = receipt["evidence"]
        self.assertEqual(
            evidence["check"], {"citation": "Reopened", "support": "Supported"}
        )
        self.assertIn("£223,400", evidence["read"]["quote"])
        self.assertEqual(evidence["read"]["origin"], "falkirk/act-and-construction.md")
        self.assertTrue(evidence["verify_package"]["verified"])
        self.assertEqual(evidence["verify_package"]["at"], ids["build"])
        self.assertTrue(evidence["verify_run"]["verified"])
        self.assertEqual(evidence["verify_run"]["claims"], 5)
        self.assertTrue(evidence["render_verified"]["verified"])
        self.assertEqual(len(evidence["render_verified"]["sha256"]), 64)
        self.assertTrue(evidence["install_ask_matches"])
        self.assertTrue(evidence["independent_installs_equal"])

        wessex = ids["wessex"]
        self.assertEqual(wessex["build"]["corpus"], "wessex")
        self.assertEqual(wessex["package"], wessex["build"])
        self.assertEqual(len(wessex["gold"]["rows"]), 2)
        self.assertEqual(
            sorted(row["subject"] for row in wessex["gold"]["rows"]),
            [
                "Coenwulf gold mancus, Wessex Down 5",
                "Offa gold imitation dinar, Wessex Down 4",
            ],
        )
        self.assertEqual(wessex["absent"]["status"], "SearchedNotFound")
        self.assertEqual(wessex["absent"]["rows"], [])
        self.assertEqual(len(wessex["absent"]["coverage"]["examined"]), 20)

        text = json.dumps(receipt)
        self.assertNotIn("ceek-releasecheck-", text)
        self.assertNotIn(str(ROOT), text)

    def test_stale_report_refused(self):
        refusals = self.receipt["refusals"]
        modified = refusals["modified_report"]
        for command in ("verify_run", "render_verified"):
            self.assertNotEqual(modified[command]["exit"], 0)
            self.assertIn("round 1 does not match replay", modified[command]["message"])
        forged = refusals["forged_report"]
        for command in ("verify_run", "render_verified"):
            self.assertNotEqual(forged[command]["exit"], 0)
            self.assertIn("replay", forged[command]["message"])

    def test_corrupt_layer_refused(self):
        damaged = self.receipt["refusals"]["damaged_package"]
        for command in ("verify_package", "install"):
            self.assertNotEqual(damaged[command]["exit"], 0)
            self.assertIn("document digest mismatch", damaged[command]["message"])

    def test_two_independent_clean_installs(self):
        installs = self.receipt["ids"]["installs"]
        self.assertEqual([entry["label"] for entry in installs], ["clean-1", "clean-2"])
        self.assertEqual(installs[0]["at"], installs[1]["at"])
        self.assertEqual(installs[0]["answer"], installs[1]["answer"])
        self.assertEqual(installs[0]["at"], self.receipt["ids"]["package"])
        self.assertTrue(self.receipt["evidence"]["independent_installs_equal"])

        second = run_smoke(
            self.binary,
            REVISION,
            expected_sha256=self.digest,
            fixtures=FIXTURES,
        )
        self.assertEqual(second, self.receipt)

    def test_missing_binary_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = Path(tmp) / "no-such-ceek"
            with self.assertRaises(ReleaseRefusal) as caught:
                run_smoke(missing, REVISION, fixtures=FIXTURES)
            self.assertEqual(str(caught.exception), f"binary not found: {missing}")

    def test_wrong_executable_digest_refused(self):
        wrong = "0" * 64
        with self.assertRaises(ReleaseRefusal) as caught:
            run_smoke(
                self.binary,
                REVISION,
                expected_sha256=wrong,
                fixtures=FIXTURES,
            )
        message = str(caught.exception)
        self.assertIn("binary digest mismatch", message)
        self.assertIn(wrong, message)
        self.assertIn(self.digest, message)

        tampered = copy.deepcopy(self.receipt)
        tampered["binary"]["sha256"] = wrong
        with self.assertRaises(ReleaseRefusal) as caught:
            verify_receipt(
                tampered,
                self.binary,
                REVISION,
                expected_sha256=self.digest,
            )
        self.assertIn("binary digest mismatch", str(caught.exception))

    def test_verify_receipt_binds_revision(self):
        tampered = copy.deepcopy(self.receipt)
        tampered["revision"] = "f" * 40
        with self.assertRaises(ReleaseRefusal) as caught:
            verify_receipt(tampered, self.binary, REVISION)
        self.assertIn("revision mismatch", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
