import hashlib
import json
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from trials import TrialError, preflight, run, verify

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/trials.py"
REV = "a" * 40
SENTINEL = "PRIVATE-SENTINEL-7f3a9c"
CEILINGS = {
    "wall_s": 30,
    "searches": 2,
    "fetches": 4,
    "rounds": 2,
    "tokens": 100,
    "spend": 0.0,
}


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def write_json(path: Path, value) -> None:
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


class TrialFixture:
    """A synthetic store, fake candidate binary, case, assets and scenario."""

    def __init__(self, root: Path):
        self.root = root
        self.root.mkdir(parents=True, exist_ok=True)
        self.store = self.root / "store"
        self.store.mkdir()
        self.asset = self.store / "mail.txt"
        self.asset.write_text("synthetic alpha beta gamma\n", encoding="utf-8")

        self.binary = self.root / "candidate.py"
        self.binary.write_text(
            "#!/usr/bin/env python3\n"
            "import sys\n"
            "from pathlib import Path\n"
            "text = Path(sys.argv[1]).read_text(encoding='utf-8')\n"
            "print('words=' + str(len(text.split())))\n",
            encoding="utf-8",
        )
        self.binary.chmod(0o755)

        self.candidate = self.root / "candidate.json"
        write_json(
            self.candidate,
            {
                "name": "synthetic-candidate",
                "revision": REV,
                "binary": "candidate.py",
                "binary_sha256": sha256_file(self.binary),
            },
        )

        self.assets = self.root / "assets.json"
        self.write_assets(
            [{"name": "mail", "path": "store/mail.txt", "sha256": sha256_file(self.asset)}]
        )

        self.scenario = self.root / "scenario.py"
        self.write_scenario(
            "def run(ctx):\n"
            "    result = ctx.command([str(ctx.candidate.binary), str(ctx.assets['mail'])])\n"
            "    ctx.write_raw('note.txt', 'raw detail\\n')\n"
            "    ctx.charge('searches', 1)\n"
            "    return {'words': result.stdout.decode('utf-8').strip()}\n"
        )

        self.case = self.root / "case.json"
        write_json(
            self.case,
            {
                "case": "synthetic",
                "scope": "Synthetic trial scope",
                "expected": ["A synthetic result is recorded."],
                "rejected": ["A raw private value escapes."],
                "scenario": "scenario.py",
            },
        )

        self.grant = self.root / "grant.json"
        self.output = self.root / "private-output"
        self.ceilings = dict(CEILINGS)

    def write_assets(self, items) -> None:
        write_json(self.assets, {"case": "synthetic", "assets": items})

    def write_scenario(self, source: str) -> None:
        self.scenario.write_text(source, encoding="utf-8")

    def build_grant(self, **overrides) -> dict:
        grant = {
            "grant": "synthetic-grant-1",
            "case": "synthetic",
            "revision": REV,
            "binary_sha256": sha256_file(self.binary),
            "case_sha256": sha256_file(self.case),
            "assets_sha256": sha256_file(self.assets),
            "scenario_sha256": sha256_file(self.scenario),
            "ceilings": dict(self.ceilings),
            "private_sentinels": [],
        }
        grant.update(overrides)
        write_json(self.grant, grant)
        return grant


class TrialsTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def fixture(self, name: str) -> TrialFixture:
        return TrialFixture(self.tmp / name)

    def assert_refused(self, pattern, call, *args, **kwargs):
        with self.assertRaisesRegex(TrialError, pattern):
            call(*args, **kwargs)

    def test_fake_store_preflight_run_and_verify(self):
        f = self.fixture("ok")
        f.build_grant()

        info = preflight(
            f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings, output_dir=f.output
        )
        self.assertTrue(info["ok"])
        self.assertEqual(info["case"], "synthetic")
        self.assertEqual(info["revision"], REV)
        self.assertFalse(f.output.exists())

        summary = run(
            f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings
        )
        self.assertEqual(summary["format"], "ceek-trial/1")
        self.assertEqual(summary["status"], "complete")
        self.assertEqual(summary["case"]["name"], "synthetic")
        self.assertEqual(summary["case"]["scope"], "Synthetic trial scope")
        self.assertEqual(summary["case"]["expected"], ["A synthetic result is recorded."])
        self.assertEqual(summary["case"]["rejected"], ["A raw private value escapes."])
        self.assertEqual(summary["candidate"]["revision"], REV)
        self.assertEqual(summary["candidate"]["binary_sha256"], sha256_file(f.binary))
        self.assertEqual(summary["grant"]["grant"], "synthetic-grant-1")
        self.assertEqual(summary["results"], {"words": "words=4"})
        self.assertEqual(summary["usage"]["searches"], 1)
        self.assertGreaterEqual(summary["usage"]["wall_s"], 0)
        self.assertLessEqual(summary["usage"]["wall_s"], f.ceilings["wall_s"])
        self.assertEqual(len(summary["commands"]), 1)
        self.assertEqual(
            summary["commands"][0]["argv"], ["{candidate}", "{asset:mail}"]
        )
        self.assertEqual(summary["commands"][0]["exit_code"], 0)
        self.assertTrue((f.output / "summary.json").is_file())
        self.assertTrue((f.output / "claim.json").is_file())
        self.assertTrue((f.output / "raw").is_dir())
        self.assertEqual(stat.S_IMODE(f.output.stat().st_mode) & 0o077, 0)
        self.assertEqual(stat.S_IMODE((f.output / "raw").stat().st_mode) & 0o077, 0)

        summary_text = (f.output / "summary.json").read_text(encoding="utf-8")
        self.assertNotIn(str(self.tmp), summary_text)
        self.assertNotIn("synthetic alpha beta gamma", summary_text)
        raw_text = "".join(
            path.read_text(encoding="utf-8")
            for path in (f.output / "raw").rglob("*")
            if path.is_file()
        )
        self.assertIn("raw detail", raw_text)
        self.assertIn("words=4", raw_text)

        verified = verify(
            f.output, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )
        self.assertEqual(verified["results"], summary["results"])

    def test_cli_preflight_run_and_verify(self):
        f = self.fixture("cli")
        f.build_grant()
        ceiling_args = [
            arg
            for key, value in f.ceilings.items()
            for arg in ("--ceiling", f"{key}={value}")
        ]
        common = [
            "--candidate",
            str(f.candidate),
            "--case",
            str(f.case),
            "--assets",
            str(f.assets),
            "--grant",
            str(f.grant),
            "--output",
            str(f.output),
            *ceiling_args,
        ]

        def cli(command):
            return subprocess.run(
                [sys.executable, str(MODULE), command, *common],
                capture_output=True,
                text=True,
                check=False,
            )

        first = cli("preflight")
        self.assertEqual(first.returncode, 0, first.stderr)
        self.assertEqual(json.loads(first.stdout)["ok"], True)
        second = cli("run")
        self.assertEqual(second.returncode, 0, second.stderr)
        summary = json.loads(second.stdout)
        self.assertEqual(summary["status"], "complete")
        third = cli("verify")
        self.assertEqual(third.returncode, 0, third.stderr)
        self.assertEqual(json.loads(third.stdout)["results"], summary["results"])

        f2 = self.fixture("cli-refuse")
        f2.build_grant(revision="b" * 40)
        refused = subprocess.run(
            [
                sys.executable,
                str(MODULE),
                "preflight",
                "--candidate",
                str(f2.candidate),
                "--case",
                str(f2.case),
                "--assets",
                str(f2.assets),
                "--grant",
                str(f2.grant),
                *ceiling_args,
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("revision", refused.stderr)
        self.assertNotIn("Traceback", refused.stderr)

    def test_wrong_pin_and_digest_mismatch_refused(self):
        f = self.fixture("pin")
        f.build_grant(revision="b" * 40)
        self.assert_refused(
            "revision", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )
        self.assert_refused(
            "revision", run, f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings
        )
        self.assertFalse(f.output.exists())

        f = self.fixture("binary")
        f.build_grant()
        f.binary.write_text(f.binary.read_text() + "# changed\n", encoding="utf-8")
        self.assert_refused(
            "binary", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("asset")
        f.build_grant()
        f.asset.write_text("changed store\n", encoding="utf-8")
        self.assert_refused(
            "mail", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("case-digest")
        f.build_grant(case_sha256="0" * 64)
        self.assert_refused(
            "case", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("assets-digest")
        f.build_grant(assets_sha256="0" * 64)
        self.assert_refused(
            "assets", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("binary-digest")
        f.build_grant(binary_sha256="0" * 64)
        self.assert_refused(
            "binary", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("case-name")
        f.build_grant(case="another-case")
        self.assert_refused(
            "case", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("ceilings")
        f.build_grant()
        too_high = dict(f.ceilings, searches=3)
        self.assert_refused(
            "ceiling", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=too_high
        )
        no_wall = dict(f.ceilings)
        no_wall.pop("wall_s")
        self.assert_refused(
            "wall_s", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=no_wall
        )

        f = self.fixture("bad-revision")
        candidate = json.loads(f.candidate.read_text(encoding="utf-8"))
        candidate["revision"] = "not-a-revision"
        write_json(f.candidate, candidate)
        f.build_grant()
        self.assert_refused(
            "revision", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

    def test_duplicate_launch_refused(self):
        f = self.fixture("duplicate")
        counter = self.tmp / "launches.txt"
        f.write_scenario(
            "from pathlib import Path\n"
            "def run(ctx):\n"
            f"    path = Path({str(counter)!r})\n"
            "    count = int(path.read_text()) if path.exists() else 0\n"
            "    path.write_text(str(count + 1))\n"
            "    ctx.charge('searches', 1)\n"
            "    return {'ok': True}\n"
        )
        f.build_grant()
        first = run(f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings)
        self.assert_refused(
            "already exists|duplicate",
            run,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            f.output,
            ceilings=f.ceilings,
        )
        self.assertEqual(counter.read_text(encoding="utf-8"), "1")
        self.assertEqual(
            verify(f.output, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings),
            first,
        )

    def test_absent_grant_and_unauthorized_scope_refused(self):
        f = self.fixture("grant")
        self.assert_refused(
            "grant",
            preflight,
            f.candidate,
            f.case,
            f.assets,
            f.root / "absent-grant.json",
            ceilings=f.ceilings,
        )
        self.assert_refused(
            "grant",
            run,
            f.candidate,
            f.case,
            f.assets,
            f.root / "absent-grant.json",
            f.output,
            ceilings=f.ceilings,
        )
        self.assertFalse(f.output.exists())

        f = self.fixture("scope")
        f.build_grant(case="unauthorized-case")
        self.assert_refused(
            "case", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

        f = self.fixture("grant-id")
        f.build_grant(grant="")
        self.assert_refused(
            "grant", preflight, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings
        )

    def test_private_sentinel_stays_out_of_summary(self):
        f = self.fixture("sentinel")
        f.write_scenario(
            "def run(ctx):\n"
            f"    ctx.write_raw('secret.txt', {SENTINEL!r} + '\\n')\n"
            "    result = ctx.command([str(ctx.candidate.binary), str(ctx.assets['mail'])])\n"
            "    ctx.charge('searches', 1)\n"
            "    return {'words': result.stdout.decode('utf-8').strip()}\n"
        )
        f.build_grant(private_sentinels=[SENTINEL])
        summary = run(
            f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings
        )
        summary_text = (f.output / "summary.json").read_text(encoding="utf-8")
        self.assertNotIn(SENTINEL, summary_text)
        self.assertNotIn(SENTINEL, json.dumps(summary))
        raw_text = "".join(
            path.read_text(encoding="utf-8")
            for path in (f.output / "raw").rglob("*")
            if path.is_file()
        )
        self.assertIn(SENTINEL, raw_text)
        verify(f.output, f.candidate, f.case, f.assets, f.grant, ceilings=f.ceilings)

        leak = self.fixture("leak")
        leak.write_scenario(
            "def run(ctx):\n"
            f"    return {{'leak': {SENTINEL!r}}}\n"
        )
        leak.build_grant(private_sentinels=[SENTINEL])
        with self.assertRaisesRegex(TrialError, "private|sentinel") as caught:
            run(leak.candidate, leak.case, leak.assets, leak.grant, leak.output, ceilings=leak.ceilings)
        self.assertNotIn(SENTINEL, str(caught.exception))
        self.assertFalse((leak.output / "summary.json").exists())
        self.assert_refused(
            "incomplete|summary",
            verify,
            leak.output,
            leak.candidate,
            leak.case,
            leak.assets,
            leak.grant,
            ceilings=leak.ceilings,
        )

        tampered = self.fixture("tampered-summary")
        tampered.build_grant(private_sentinels=[SENTINEL])
        run(
            tampered.candidate,
            tampered.case,
            tampered.assets,
            tampered.grant,
            tampered.output,
            ceilings=tampered.ceilings,
        )
        summary_path = tampered.output / "summary.json"
        data = json.loads(summary_path.read_text(encoding="utf-8"))
        data["results"]["leak"] = SENTINEL
        write_json(summary_path, data)
        self.assert_refused(
            "private|sentinel",
            verify,
            tampered.output,
            tampered.candidate,
            tampered.case,
            tampered.assets,
            tampered.grant,
            ceilings=tampered.ceilings,
        )

    def test_incomplete_run_refused_by_verify(self):
        f = self.fixture("incomplete")
        f.write_scenario(
            "def run(ctx):\n"
            "    ctx.write_raw('partial.txt', 'partial raw data\\n')\n"
            f"    raise RuntimeError('boom {SENTINEL}')\n"
        )
        f.build_grant(private_sentinels=[SENTINEL])
        with self.assertRaisesRegex(TrialError, "scenario failed") as caught:
            run(f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings)
        self.assertNotIn(SENTINEL, str(caught.exception))
        self.assertFalse((f.output / "summary.json").exists())
        self.assertTrue((f.output / "claim.json").is_file())
        self.assert_refused(
            "incomplete|summary",
            verify,
            f.output,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            ceilings=f.ceilings,
        )

        complete = self.fixture("removed-summary")
        complete.build_grant()
        run(
            complete.candidate,
            complete.case,
            complete.assets,
            complete.grant,
            complete.output,
            ceilings=complete.ceilings,
        )
        (complete.output / "summary.json").unlink()
        self.assert_refused(
            "incomplete|summary",
            verify,
            complete.output,
            complete.candidate,
            complete.case,
            complete.assets,
            complete.grant,
            ceilings=complete.ceilings,
        )

        wrong_status = self.fixture("wrong-status")
        wrong_status.build_grant()
        run(
            wrong_status.candidate,
            wrong_status.case,
            wrong_status.assets,
            wrong_status.grant,
            wrong_status.output,
            ceilings=wrong_status.ceilings,
        )
        summary_path = wrong_status.output / "summary.json"
        data = json.loads(summary_path.read_text(encoding="utf-8"))
        data["status"] = "running"
        write_json(summary_path, data)
        self.assert_refused(
            "incomplete|complete",
            verify,
            wrong_status.output,
            wrong_status.candidate,
            wrong_status.case,
            wrong_status.assets,
            wrong_status.grant,
            ceilings=wrong_status.ceilings,
        )

    def test_missing_historical_input_named_and_refused(self):
        f = self.fixture("history")
        assets = json.loads(f.assets.read_text(encoding="utf-8"))
        assets["assets"].append(
            {
                "name": "history_query",
                "path": "history/drb/query.subset.jsonl",
                "sha256": "c" * 64,
            }
        )
        write_json(f.assets, assets)
        f.build_grant()
        self.assert_refused(
            "history_query",
            preflight,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            ceilings=f.ceilings,
        )
        self.assert_refused(
            "history_query",
            run,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            f.output,
            ceilings=f.ceilings,
        )
        self.assertFalse(f.output.exists())

    def test_ceiling_exceeded_timeout_and_raw_tamper_refused(self):
        f = self.fixture("ceiling")
        f.write_scenario(
            "def run(ctx):\n"
            "    ctx.charge('searches', 3)\n"
            "    return {'ok': True}\n"
        )
        f.build_grant()
        self.assert_refused(
            "ceiling|searches",
            run,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            f.output,
            ceilings=f.ceilings,
        )
        self.assertFalse((f.output / "summary.json").exists())

        slow = self.fixture("timeout")
        slow.write_scenario(
            "import sys\n"
            "def run(ctx):\n"
            "    ctx.command([sys.executable, '-c', 'import time; time.sleep(5)'], timeout=0.2)\n"
            "    return {'ok': True}\n"
        )
        slow.build_grant()
        self.assert_refused(
            "timeout|timed out|wall",
            run,
            slow.candidate,
            slow.case,
            slow.assets,
            slow.grant,
            slow.output,
            ceilings=slow.ceilings,
        )

        bad_json = self.fixture("nan")
        bad_json.write_scenario(
            "def run(ctx):\n"
            "    return {'value': float('nan')}\n"
        )
        bad_json.build_grant()
        self.assert_refused(
            "result|finite|JSON",
            run,
            bad_json.candidate,
            bad_json.case,
            bad_json.assets,
            bad_json.grant,
            bad_json.output,
            ceilings=bad_json.ceilings,
        )

        tampered = self.fixture("raw-tamper")
        tampered.build_grant()
        run(
            tampered.candidate,
            tampered.case,
            tampered.assets,
            tampered.grant,
            tampered.output,
            ceilings=tampered.ceilings,
        )
        raw_file = next(
            path
            for path in (tampered.output / "raw").rglob("*")
            if path.is_file()
        )
        raw_file.write_bytes(raw_file.read_bytes() + b"tampered")
        self.assert_refused(
            "raw|digest|sha256|size",
            verify,
            tampered.output,
            tampered.candidate,
            tampered.case,
            tampered.assets,
            tampered.grant,
            ceilings=tampered.ceilings,
        )

    def test_output_directory_must_be_private_and_outside_repository(self):
        f = self.fixture("inside")
        f.build_grant()
        inside = ROOT / "quality/rewrite" / ".trial-private-check"
        self.assert_refused(
            "repository|private",
            preflight,
            f.candidate,
            f.case,
            f.assets,
            f.grant,
            ceilings=f.ceilings,
            output_dir=inside,
        )
        self.assertFalse(inside.exists())

    def test_scenario_changed_after_grant_refused(self):
        # runners.md B3: the grant binds the scenario bytes, so a scenario
        # replaced after the grant cannot run or verify.
        f = self.fixture("swap")
        f.build_grant()
        f.write_scenario("def run(ctx):\n    return {'ungranted': True}\n")
        with self.assertRaisesRegex(TrialError, "grant scenario_sha256 mismatch"):
            run(f.candidate, f.case, f.assets, f.grant, f.output, ceilings=f.ceilings)
        self.assertFalse(f.output.exists())


if __name__ == "__main__":
    unittest.main()
