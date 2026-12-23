import copy
import hashlib
import json
import tempfile
import tomllib
import traceback
import unittest
from pathlib import Path

from drbtwo import paired_bootstrap
from flight import (
    FlightError,
    certify_flight,
    generate_flight,
    grade_flight,
    prepare_flight,
    regrade_flight,
    run_flight,
    verify_flight,
)

ROOT = Path(__file__).resolve().parents[2]
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"
PIN = tomllib.loads(ACCEPTANCE.read_text(encoding="utf-8"))["case"]
DRB1_TASKS = PIN["drb1"]["tasks"]
DRB2_TASKS = PIN["drb2"]["tasks"]
BUDGETS = {
    "searches": 12,
    "fetches": 40,
    "rounds": 3,
    "tokens": 120000,
    "wall_s": 30,
    "spend": 1.5,
}
MODEL = {"model": "fake-qwen4", "temperature": 0, "seed": 7}
BASE_COST = {
    "searches": 1,
    "fetches": 2,
    "rounds": 1,
    "tokens": 50,
    "wall_s": 0.0,
    "spend": 0.05,
}


def digest(label):
    if isinstance(label, str):
        label = label.encode("utf-8")
    return hashlib.sha256(label).hexdigest()


def jsonl(rows):
    return "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows)


class FlightTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._cleanup)
        self.tmp = Path(self._tmp.name)
        self.assets = self.tmp / "assets"
        self.assets.mkdir()
        self._binary_count = 0

    def _cleanup(self):
        if self.tmp.exists():
            for path in sorted(self.tmp.rglob("*"), key=lambda item: len(item.parts)):
                try:
                    if path.is_dir():
                        path.chmod(0o755)
                    else:
                        path.chmod(0o644)
                except OSError:
                    pass
            try:
                self.tmp.chmod(0o755)
            except OSError:
                pass
        self._tmp.cleanup()

    def write(self, path, data):
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(data, str):
            path.write_text(data, encoding="utf-8")
        else:
            path.write_bytes(data)
        return path

    def lock_tree(self, root):
        root = Path(root)
        for path in sorted(root.rglob("*"), key=lambda item: len(item.parts), reverse=True):
            if path.is_dir():
                path.chmod(0o555)
            else:
                path.chmod(0o444)
        root.chmod(0o555)
        return root

    def snapshot(self, name="snapshot", extra=None):
        root = self.assets / name
        root.mkdir(parents=True, exist_ok=True)
        self.write(root / "note.md", "safe retrieval note about synthetic records\n")
        for relative, content in (extra or {}).items():
            self.write(root / relative, content)
        return self.lock_tree(root)

    def make_binary(self, config):
        self._binary_count += 1
        path = self.assets / "binaries" / f"fake-{self._binary_count}.py"
        path.parent.mkdir(parents=True, exist_ok=True)
        config_literal = repr(json.dumps(config, ensure_ascii=False))
        script = f'''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

CONFIG = json.loads({config_literal})
args = {{}}
argv = sys.argv[1:]
for index in range(0, len(argv), 2):
    if argv[index].startswith("--") and index + 1 < len(argv):
        args[argv[index]] = argv[index + 1]
task = int(args["--task"])
arm = args["--arm"]
suite = args["--suite"]
key = f"{{arm}}:{{task}}"
counter = CONFIG.get("counter")
if counter:
    with open(counter, "a", encoding="utf-8") as handle:
        handle.write(key + "\\n")
fail = CONFIG.get("fail", [])
flag = CONFIG.get("fail_flag")
if key in fail and (not flag or Path(flag).exists()):
    sys.exit(2)
prompt = sys.stdin.read()
cost = dict(CONFIG.get("cost", {json.dumps(BASE_COST)}))
cost.update(CONFIG.get("costs", {{}}).get(key, {{}}))
outcome = CONFIG.get("outcomes", {{}}).get(key, "ok")
if CONFIG.get("spy"):
    def walk(root):
        lines = []
        base = Path(root)
        if base.exists():
            for child in sorted(base.rglob("*")):
                if child.is_file():
                    try:
                        text = child.read_text(encoding="utf-8", errors="replace")
                    except Exception:
                        text = "<unreadable>"
                    lines.append(child.relative_to(base).as_posix() + "=" + text)
        return lines
    parts = [
        "PROMPT:" + prompt,
        "ARGV:" + json.dumps(sys.argv, ensure_ascii=False),
        "ENV:" + json.dumps(dict(os.environ), sort_keys=True, ensure_ascii=False),
        "CWD:" + os.getcwd(),
        "STDIN:" + prompt,
    ]
    for name in ("HOME", "SVRNMESH_DATA_DIR"):
        parts.append(name + ":" + "|".join(walk(os.environ[name])))
    parts.append("SNAPSHOT:" + "|".join(walk(args["--snapshot"])))
    report = "\\n".join(parts) + "\\n"
else:
    report = f"{{arm}} {{suite}} task {{task}} report\\n"
report += CONFIG.get("leak_reports", {{}}).get(key, "")
Path("report.md").write_text(report, encoding="utf-8")
Path("usage.json").write_text(
    json.dumps({{"cost": cost, "outcome": outcome}}, sort_keys=True),
    encoding="utf-8",
)
'''
        path.write_text(script, encoding="utf-8")
        path.chmod(0o755)
        data = path.read_bytes()
        return {"path": str(path), "sha256": digest(data)}

    def grant(self, suite, tasks, work, kind="rehearsal", regrade=False):
        value = {
            "id": "grant-synthetic",
            "suite": suite,
            "tasks": list(tasks),
            "destination": str(Path(work).resolve()),
            "kind": kind,
            "regrade": regrade,
        }
        if kind == "authorized":
            value["authorization"] = "synthetic-authorization"
        return value

    def drb1_fixture(
        self,
        *,
        candidate_config=None,
        current_config=None,
        spy=False,
        judge="judge-v1",
    ):
        tasks = list(DRB1_TASKS)
        rows = [
            {
                "id": task,
                "topic": f"topic-{task}",
                "language": "en",
                "prompt": f"synthetic DRB1 prompt {task}",
            }
            for task in reversed(tasks)
        ]
        query = self.write(self.assets / "drb1" / "query.subset.jsonl", jsonl(rows))
        query_sha = digest(query.read_bytes())
        manifest = {"case": {"drb1": {"tasks": tasks, "query_sha256": query_sha}}}
        race_scorer = self.write(
            self.assets / "drb1" / "score_race.py", f"SUBSET_IDS = {tasks!r}\n"
        )
        fact_scorer = self.write(
            self.assets / "drb1" / "drb-score.py",
            "\n".join(
                [
                    "REFERENCE_PRIMARY = 0.1737",
                    "REFERENCE_SECONDARY = 0.2499",
                    "COST_PROXY = 1.45",
                    "BOOTSTRAP_SEED_STRING = 'synthetic-drb1-seed'",
                    "BOOTSTRAP_N = 100",
                    "",
                ]
            ),
        )
        bars = self.write(
            self.assets / "drb1" / "bars.json",
            json.dumps({"aiq_on_our_ruler": {"subset_10_task": 0.1}, "synthetic": True}) + "\n",
        )
        instruments = {
            "query": str(query),
            "race_scorer": str(race_scorer),
            "fact_scorer": str(fact_scorer),
            "bars": str(bars),
            "digests": {
                "query": query_sha,
                "race_scorer": digest(race_scorer.read_bytes()),
                "fact_scorer": digest(fact_scorer.read_bytes()),
                "bars": digest(bars.read_bytes()),
            },
        }
        binaries = {}
        for arm, config in (("candidate", candidate_config), ("current", current_config)):
            merged = {"spy": spy, "role": arm}
            merged.update(config or {})
            binaries[arm] = self.make_binary(merged)
        return {
            "suite": "drb1",
            "tasks": tasks,
            "manifest": manifest,
            "input_path": query,
            "input_sha": query_sha,
            "instruments": instruments,
            "binaries": binaries,
            "judge": judge,
        }

    def drb2_fixture(
        self,
        *,
        candidate_config=None,
        current_config=None,
        perplexity_config=None,
        spy=False,
        judge="judge-v1",
        interval=None,
        mutate_rows=None,
    ):
        tasks = list(DRB2_TASKS)
        rows = [
            {
                "idx": task,
                "rubric": f"CANARY-RUB-{task}",
                "reference": f"CANARY-REF-{task}",
                "judge": f"CANARY-JUDGE-{task}",
                "perplexity_report": f"CANARY-COMP-{task}",
                "draft": f"CANARY-DRAFT-{task}",
                "content": {
                    "task": f"synthetic DRB2 prompt {task}",
                    "rubric": [{"item": f"CANARY-RUB-C{task}"}],
                    "reference_answer": f"CANARY-REF-C{task}",
                    "competitor": f"CANARY-COMP-C{task}",
                },
            }
            for task in tasks
        ]
        rows.append(
            {
                "idx": 9999,
                "rubric": "CANARY-UNSELECTED",
                "content": {"task": "unselected canary prompt", "rubric": "CANARY-UNSELECTED"},
            }
        )
        if mutate_rows is not None:
            mutate_rows(rows)
        rubrics = self.write(
            self.assets / "drb2" / "tasks_and_rubrics.jsonl", jsonl(rows)
        )
        rubrics_sha = digest(rubrics.read_bytes())
        scorer = self.write(
            self.assets / "drb2" / "drb2-score.py",
            "\n".join(
                [
                    f"SELECTED_IDS = {tasks!r}",
                    "BOOTSTRAP_N = 200",
                    "BOOTSTRAP_SEED_STRING = 'synthetic-drb2-seed'",
                    "INTERVAL_LEVEL = 0.95",
                    "",
                ]
            ),
        )
        calibration = self.write(
            self.assets / "drb2" / "calibration.json",
            json.dumps(
                {"valid": True, "judge": judge, "sha256": digest("calibration-v1")},
                sort_keys=True,
            )
            + "\n",
        )
        instruments = {
            "tasks_and_rubrics": str(rubrics),
            "scorer": str(scorer),
            "calibration": str(calibration),
            "digests": {
                "tasks_and_rubrics": rubrics_sha,
                "scorer": digest(scorer.read_bytes()),
                "calibration": digest(calibration.read_bytes()),
            },
        }
        if interval is not None:
            instruments["intervals"] = {"perplexity": interval}
        binaries = {}
        for arm, config in (
            ("candidate", candidate_config),
            ("current", current_config),
            ("perplexity", perplexity_config),
        ):
            if arm == "perplexity" and config is None:
                continue
            merged = {"spy": spy, "role": arm}
            merged.update(config or {})
            binaries[arm] = self.make_binary(merged)
        return {
            "suite": "drb2",
            "tasks": tasks,
            "manifest": {"case": {"drb2": {"tasks": tasks}}},
            "input_path": rubrics,
            "input_sha": rubrics_sha,
            "instruments": instruments,
            "binaries": binaries,
            "judge": judge,
        }

    def prepare_kwargs(self, fixture, work, snapshot, grant, **overrides):
        values = {
            "input_path": fixture["input_path"],
            "input_sha256": fixture["input_sha"],
            "binaries": fixture["binaries"],
            "instruments": fixture["instruments"],
            "snapshot": snapshot,
            "model_settings": MODEL,
            "judge_settings": fixture["judge"],
            "budgets": BUDGETS,
            "grant": grant,
            "manifest": fixture["manifest"],
        }
        values.update(overrides)
        return values

    def drb1_grader(
        self,
        race_candidate,
        race_current,
        fact_candidate,
        fact_current,
        *,
        judge_field=None,
        swap_bindings=False,
    ):
        def grade(suite, reports):
            self.assertEqual(suite, "drb1")
            by = {(report["arm"], report["task"]): report for report in reports}
            race = {}
            fact = {}
            for arm in ("candidate", "current"):
                other = "current" if arm == "candidate" else "candidate"
                race[arm] = []
                fact[arm] = []
                for task in DRB1_TASKS:
                    source = by[(other, task)] if swap_bindings else by[(arm, task)]
                    row = {
                        "id": task,
                        "arm": arm,
                        "run_id": source["run_id"],
                        "report_sha256": source["report_sha256"],
                    }
                    if judge_field is not None:
                        row["judge"] = judge_field
                    values = race_candidate if arm == "candidate" else race_current
                    race[arm].append({**row, "overall_score": values[task]})
                    counts = fact_candidate if arm == "candidate" else fact_current
                    fact[arm].append({**row, "counts": dict(counts[task])})
            return {"race": race, "fact": fact}

        return grade

    def drb2_grader(self, candidate, current, perplexity=None, *, judge_field=None):
        def grade(suite, reports):
            self.assertEqual(suite, "drb2")
            by = {(report["arm"], report["task"]): report for report in reports}
            maps = {"candidate": candidate, "current": current}
            if perplexity is not None:
                maps["perplexity"] = perplexity
            scores = {}
            for arm in by_arms(reports):
                scores[arm] = []
                for task in DRB2_TASKS:
                    source = by[(arm, task)]
                    row = {
                        "id": task,
                        "arm": arm,
                        "run_id": source["run_id"],
                        "report_sha256": source["report_sha256"],
                        "total_score": maps[arm][task],
                    }
                    if judge_field is not None:
                        row["judge"] = judge_field
                    scores[arm].append(row)
            return {"scores": scores}

        return grade

    def assert_no_sentinel_in_tree(self, root, sentinels):
        root = Path(root)
        for path in root.rglob("*"):
            if path.is_file():
                data = path.read_bytes()
                for sentinel in sentinels:
                    self.assertNotIn(
                        sentinel.encode("utf-8"),
                        data,
                        f"{sentinel} found in {path}",
                    )

    # ------------------------------------------------------------------ tests

    def test_full_drb1_flight_freezes_before_arms_and_scores(self):
        fx = self.drb1_fixture(spy=True)
        snap = self.snapshot("snap-drb1")
        work = self.tmp / "work-drb1"
        sentinels = ["CANARY-NOT-PRESENT"]
        grant = self.grant("drb1", DRB1_TASKS, work)
        plan = prepare_flight(
            work, "drb1", **self.prepare_kwargs(fx, work, snap, grant, sentinels=sentinels)
        )
        self.assertTrue((work / "supervisor/plan.json").is_file())
        self.assertFalse((work / "arms").exists())
        self.assertTrue(plan["rehearsal"])
        generated = generate_flight(work, sentinels=sentinels)
        self.assertTrue(generated["complete"])
        for arm in ("candidate", "current"):
            self.assertTrue((work / "supervisor/ledgers" / f"{arm}.jsonl").is_file())
        snapshot_file = work / "supervisor/ledger.jsonl"
        self.assertEqual(snapshot_file.stat().st_mode & 0o222, 0)

        race_c = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact_c = {task: {"supported": 4, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        fact_u = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        result = grade_flight(
            work,
            grading={"id": "grading-1"},
            judge=self.drb1_grader(race_c, race_u, fact_c, fact_u),
        )
        self.assertTrue(result["complete"])
        self.assertTrue(result["qualifies"])
        self.assertEqual(result["verdict"], "met")
        self.assertFalse(result["certifiable"])
        self.assertTrue(result["rehearsal"])
        with self.assertRaises(FlightError) as caught:
            certify_flight(work)
        self.assertIn("rehearsal", str(caught.exception))

        checkpoint_text = (work / "supervisor/checkpoint.json").read_text(encoding="utf-8")
        self.assertNotIn("synthetic DRB1 prompt", checkpoint_text)
        self.assertNotIn("judge-v1", checkpoint_text)
        self.assertNotIn("fake-qwen4", checkpoint_text)
        self.assert_no_sentinel_in_tree(work, sentinels)
        report = (work / "supervisor/reports/candidate/56.md").read_text(encoding="utf-8")
        self.assertIn("safe retrieval note", report)
        self.assertNotIn(str(fx["input_path"]), report)
        verified = verify_flight(work)
        self.assertEqual(verified["grading_id"], "grading-1")
        self.assertTrue(verified["qualifies"])

    def test_full_drb2_flight_scores_control_and_perplexity_separately(self):
        candidate = {task: 60.0 + i for i, task in enumerate(DRB2_TASKS)}
        current = {task: 55.0 for task in DRB2_TASKS}
        perplexity = {task: 50.0 for task in DRB2_TASKS}
        differences = [candidate[task] - perplexity[task] for task in DRB2_TASKS]
        seed = int(hashlib.sha256(b"synthetic-drb2-seed").hexdigest()[:8], 16)
        lower, upper = paired_bootstrap(differences, 200, seed, 0.95)
        interval = {
            "lower": lower,
            "upper": upper,
            "level": 0.95,
            "method": "synthetic paired interval",
        }
        fx = self.drb2_fixture(
            spy=True,
            perplexity_config={"spy": True},
            interval=interval,
        )
        snap = self.snapshot("snap-drb2")
        work = self.tmp / "work-drb2"
        sentinels = [
            "CANARY-RUB-4",
            "CANARY-REF-4",
            "CANARY-JUDGE-4",
            "CANARY-COMP-4",
            "CANARY-UNSELECTED",
        ]
        grant = self.grant("drb2", DRB2_TASKS, work)
        result = run_flight(
            work,
            "drb2",
            **self.prepare_kwargs(fx, work, snap, grant, sentinels=sentinels),
            judge=self.drb2_grader(candidate, current, perplexity),
            grading={"id": "grading-1"},
        )
        self.assertTrue(result["complete"])
        self.assertTrue(result["qualifies"])
        self.assertEqual(result["verdict"], "met")
        self.assertTrue(result["report"]["competitor_reported"])
        competitor = result["report"]["competitor"]
        self.assertFalse(competitor["used_for_comparison"])
        self.assertEqual(result["report"]["provenance"]["rubrics_sha256"], fx["input_sha"])
        for arm in ("candidate", "current", "perplexity"):
            self.assertTrue((work / "supervisor/ledgers" / f"{arm}.jsonl").is_file())
        self.assert_no_sentinel_in_tree(work, sentinels)
        checkpoint_text = (work / "supervisor/checkpoint.json").read_text(encoding="utf-8")
        self.assertNotIn("CANARY-RUB", checkpoint_text)
        self.assertNotIn("judge-v1", checkpoint_text)
        with self.assertRaises(FlightError):
            certify_flight(work)

    def test_missing_instrument_refused_before_arms(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-missing")
        work = self.tmp / "work-missing"
        grant = self.grant("drb1", DRB1_TASKS, work)
        instruments = dict(fx["instruments"])
        del instruments["fact_scorer"]
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, grant, instruments=instruments),
            )
        self.assertIn("missing instrument", str(caught.exception))
        self.assertFalse((work / "supervisor").exists())
        missing = dict(fx["instruments"])
        missing["bars"] = str(self.tmp / "absent-bars.json")
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, grant, instruments=missing),
            )
        self.assertIn("missing instrument file", str(caught.exception))
        self.assertFalse((work / "supervisor").exists())

    def test_interrupted_pair_then_resume(self):
        flag = self.write(self.assets / "fail-flag", "fail\n")
        fx = self.drb1_fixture(
            candidate_config={"fail": ["candidate:65"], "fail_flag": str(flag)}
        )
        snap = self.snapshot("snap-interrupt")
        work = self.tmp / "work-interrupt"
        grant = self.grant("drb1", DRB1_TASKS, work)
        race_c = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact_c = {task: {"supported": 4, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        fact_u = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        calls = []

        def grader(suite, reports):
            calls.append(len(reports))
            return self.drb1_grader(race_c, race_u, fact_c, fact_u)(suite, reports)

        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=grader,
            grading={"id": "grading-1"},
        )
        self.assertFalse(result["complete"])
        self.assertIn("65", result["reason"])
        self.assertEqual(calls, [])
        self.assertEqual(result["pairing"]["comparisons"]["current"]["missing"], [65])
        self.assertFalse((work / "supervisor/gradings/grading-1/race.candidate.jsonl").exists())
        checkpoint = json.loads((work / "supervisor/checkpoint.json").read_text())
        self.assertEqual(checkpoint["arms"]["candidate"]["65"]["status"], "skipped")

        flag.unlink()
        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=grader,
            grading={"id": "grading-1"},
        )
        self.assertTrue(result["complete"])
        self.assertTrue(result["qualifies"])
        self.assertTrue(calls)

    def test_wrong_binary_hash_and_changed_binary_refused(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-binary")
        work = self.tmp / "work-binary"
        grant = self.grant("drb1", DRB1_TASKS, work)
        bad = copy.deepcopy(fx["binaries"])
        bad["candidate"]["sha256"] = "0" * 64
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, grant, binaries=bad),
            )
        self.assertIn("candidate binary sha256 mismatch", str(caught.exception))

        work2 = self.tmp / "work-binary2"
        grant2 = self.grant("drb1", DRB1_TASKS, work2)
        prepare_flight(work2, "drb1", **self.prepare_kwargs(fx, work2, snap, grant2))
        binary = Path(fx["binaries"]["candidate"]["path"])
        binary.write_bytes(binary.read_bytes() + b"# tampered\n")
        with self.assertRaises(FlightError) as caught:
            generate_flight(work2)
        self.assertIn("candidate binary digest changed", str(caught.exception))

    def test_over_budget_call_is_incomplete_and_never_graded(self):
        fx = self.drb1_fixture(
            candidate_config={"costs": {"candidate:59": {"searches": 99}}}
        )
        snap = self.snapshot("snap-budget")
        work = self.tmp / "work-budget"
        grant = self.grant("drb1", DRB1_TASKS, work)
        race = {task: 0.6 for task in DRB1_TASKS}
        current = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        calls = []

        def grader(suite, reports):
            calls.append(True)
            return self.drb1_grader(race, current, fact, fact)(suite, reports)

        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=grader,
            grading={"id": "grading-1"},
        )
        self.assertFalse(result["complete"])
        self.assertIn("59", result["reason"])
        self.assertEqual(calls, [])
        checkpoint = json.loads((work / "supervisor/checkpoint.json").read_text())
        entry = checkpoint["arms"]["candidate"]["59"]
        self.assertEqual(entry["status"], "skipped")
        self.assertIn("budget breach", entry["reason"])
        self.assertFalse((work / "supervisor/reports/candidate/59.md").exists())

    def test_leaked_sentinel_and_holdout_isolation(self):
        def leak_prompt(rows):
            for row in rows:
                if row["idx"] == 4:
                    row["content"]["task"] += " CANARY-RUB-IN4"

        fx = self.drb2_fixture(mutate_rows=leak_prompt)
        snap = self.snapshot("snap-leak-prompt")
        work = self.tmp / "work-leak-prompt"
        grant = self.grant("drb2", DRB2_TASKS, work)
        sentinels = ["CANARY-RUB-IN4"]
        candidate = {task: 60.0 for task in DRB2_TASKS}
        current = {task: 50.0 for task in DRB2_TASKS}
        calls = []

        def grader(suite, reports):
            calls.append(True)
            return self.drb2_grader(candidate, current)(suite, reports)

        result = run_flight(
            work,
            "drb2",
            **self.prepare_kwargs(fx, work, snap, grant, sentinels=sentinels),
            judge=grader,
            grading={"id": "grading-1"},
        )
        self.assertFalse(result["complete"])
        self.assertEqual(calls, [])
        checkpoint = json.loads((work / "supervisor/checkpoint.json").read_text())
        for arm in ("candidate", "current"):
            entry = checkpoint["arms"][arm]["4"]
            self.assertEqual(entry["status"], "skipped")
            self.assertIn("sentinel leak in candidate input", entry["reason"])
        self.assert_no_sentinel_in_tree(work, sentinels)

        fx2 = self.drb1_fixture(
            candidate_config={"leak_reports": {"candidate:56": "CANARY-REPORT-LEAK"}}
        )
        snap2 = self.snapshot("snap-leak-report")
        work2 = self.tmp / "work-leak-report"
        grant2 = self.grant("drb1", DRB1_TASKS, work2)
        sentinels2 = ["CANARY-REPORT-LEAK"]
        race = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        calls2 = []

        def grader2(suite, reports):
            calls2.append(True)
            return self.drb1_grader(race, race_u, fact, fact)(suite, reports)

        result2 = run_flight(
            work2,
            "drb1",
            **self.prepare_kwargs(fx2, work2, snap2, grant2, sentinels=sentinels2),
            judge=grader2,
            grading={"id": "grading-1"},
        )
        self.assertFalse(result2["complete"])
        self.assertEqual(calls2, [])
        checkpoint2 = json.loads((work2 / "supervisor/checkpoint.json").read_text())
        self.assertEqual(checkpoint2["arms"]["candidate"]["56"]["status"], "skipped")
        self.assertIn("sentinel leak in task output", checkpoint2["arms"]["candidate"]["56"]["reason"])
        self.assertFalse((work2 / "supervisor/reports/candidate/56.md").exists())
        self.assert_no_sentinel_in_tree(work2, sentinels2)

        # Holdout path placed inside the candidate snapshot is refused before launch.
        fx3 = self.drb2_fixture()
        snap3 = self.assets / "snap-holdout"
        snap3.mkdir(parents=True)
        self.write(snap3 / "note.md", "safe retrieval note\n")
        inside_input = self.write(snap3 / "tasks_and_rubrics.jsonl", fx3["input_path"].read_bytes())
        self.lock_tree(snap3)
        instruments3 = copy.deepcopy(fx3["instruments"])
        instruments3["tasks_and_rubrics"] = str(inside_input)
        instruments3["digests"]["tasks_and_rubrics"] = digest(inside_input.read_bytes())
        work3 = self.tmp / "work-holdout"
        grant3 = self.grant("drb2", DRB2_TASKS, work3)
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work3,
                "drb2",
                **self.prepare_kwargs(
                    fx3,
                    work3,
                    snap3,
                    grant3,
                    input_path=inside_input,
                    input_sha256=digest(inside_input.read_bytes()),
                    instruments=instruments3,
                ),
            )
        self.assertIn("holdout path is inside the candidate snapshot", str(caught.exception))
        self.assertFalse((work3 / "supervisor").exists())

        # Invalid UTF-8 DRB2 input with canaries is a safe text-only refusal.
        fx4 = self.drb2_fixture()
        bad_bytes = fx4["input_path"].read_bytes() + b'{"idx": 9998, "rubric": "CANARY-BAD-UTF8 \xff"}\n'
        fx4["input_path"].write_bytes(bad_bytes)
        bad_sha = digest(bad_bytes)
        instruments4 = copy.deepcopy(fx4["instruments"])
        instruments4["digests"]["tasks_and_rubrics"] = bad_sha
        work4 = self.tmp / "work-utf8"
        grant4 = self.grant("drb2", DRB2_TASKS, work4)
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work4,
                "drb2",
                **self.prepare_kwargs(
                    fx4,
                    work4,
                    self.snapshot("snap-utf8"),
                    grant4,
                    input_sha256=bad_sha,
                    instruments=instruments4,
                ),
            )
        error = caught.exception
        self.assertIn("not valid UTF-8", str(error))
        self.assertIsNone(error.__context__)
        self.assertIsNone(error.__cause__)
        trace = "".join(
            traceback.TracebackException.from_exception(
                error, capture_locals=True
            ).format()
        )
        for text in (str(error), repr(error), repr(error.args), trace):
            self.assertNotIn("CANARY-BAD-UTF8", text)
        self.assertFalse((work4 / "supervisor").exists())

    def test_swapped_score_files_and_tampered_score_file_refused(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-swap")
        work = self.tmp / "work-swap"
        grant = self.grant("drb1", DRB1_TASKS, work)
        prepare_flight(work, "drb1", **self.prepare_kwargs(fx, work, snap, grant))
        generate_flight(work)
        race = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        swapping = self.drb1_grader(race, race_u, fact, fact, swap_bindings=True)
        with self.assertRaises(FlightError) as caught:
            grade_flight(work, grading={"id": "g-swap"}, judge=swapping)
        self.assertIn("does not match the frozen binding", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

        good = self.drb1_grader(race, race_u, fact, fact)
        result = grade_flight(work, grading={"id": "g-good"}, judge=good)
        self.assertTrue(result["complete"])
        candidate_file = Path(result["grading"]["score_files"]["race.candidate.jsonl"]["path"])
        current_file = Path(result["grading"]["score_files"]["race.current.jsonl"]["path"])
        swapped_bytes = current_file.read_bytes()
        candidate_file.chmod(0o644)
        candidate_file.write_bytes(swapped_bytes)
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        self.assertIn("grading score file digest changed", str(caught.exception))

        index_path = work / "supervisor/gradings.json"
        index = json.loads(index_path.read_text(encoding="utf-8"))
        index["gradings"]["g-good"]["score_files"]["race.candidate.jsonl"]["sha256"] = digest(
            swapped_bytes
        )
        index_path.write_text(json.dumps(index), encoding="utf-8")
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        self.assertIn("arm does not match", str(caught.exception))

    def test_changed_calibration_refused_and_new_calibration_regrade(self):
        # Initial invalid calibration is refused at prepare.
        bad_fx = self.drb2_fixture()
        bad_cal = self.write(
            self.assets / "drb2" / "bad-calibration.json",
            json.dumps({"valid": False, "judge": "judge-v1", "sha256": digest("cal")}),
        )
        bad_instruments = copy.deepcopy(bad_fx["instruments"])
        bad_instruments["calibration"] = str(bad_cal)
        bad_instruments["digests"]["calibration"] = digest(bad_cal.read_bytes())
        bad_work = self.tmp / "work-bad-cal"
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                bad_work,
                "drb2",
                **self.prepare_kwargs(
                    bad_fx,
                    bad_work,
                    self.snapshot("snap-bad-cal"),
                    self.grant("drb2", DRB2_TASKS, bad_work),
                    instruments=bad_instruments,
                ),
            )
        self.assertIn("calibration is not valid", str(caught.exception))

        candidate = {task: 60.0 + i for i, task in enumerate(DRB2_TASKS)}
        current = {task: 50.0 for task in DRB2_TASKS}
        fx = self.drb2_fixture()
        snap = self.snapshot("snap-cal")
        work = self.tmp / "work-cal"
        grant = self.grant("drb2", DRB2_TASKS, work)
        grader = self.drb2_grader(candidate, current)
        result = run_flight(
            work,
            "drb2",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=grader,
            grading={"id": "grading-1"},
        )
        self.assertTrue(result["complete"])
        calibration_path = Path(fx["instruments"]["calibration"])
        original = calibration_path.read_bytes()
        calibration_path.write_text(
            json.dumps({"valid": True, "judge": "judge-v1", "sha256": "d" * 64}),
            encoding="utf-8",
        )
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        self.assertIn("calibration sha256 mismatch", str(caught.exception))
        calibration_path.write_bytes(original)

        regrade_grant = self.grant("drb2", DRB2_TASKS, work, regrade=True)
        invalid = self.write(
            self.assets / "drb2" / "cal2.json",
            json.dumps({"valid": False, "judge": "judge-v2", "sha256": digest("cal2")}),
        )
        with self.assertRaises(FlightError) as caught:
            regrade_flight(
                work,
                grading={"id": "g2"},
                judge=grader,
                grant=regrade_grant,
                calibration={"path": str(invalid), "sha256": digest(invalid.read_bytes())},
                judge_settings="judge-v2",
            )
        self.assertIn("calibration is not valid", str(caught.exception))
        wrong_judge = self.write(
            self.assets / "drb2" / "cal3.json",
            json.dumps({"valid": True, "judge": "judge-v1", "sha256": digest("cal3")}),
        )
        with self.assertRaises(FlightError) as caught:
            regrade_flight(
                work,
                grading={"id": "g2"},
                judge=grader,
                grant=regrade_grant,
                calibration={"path": str(wrong_judge), "sha256": digest(wrong_judge.read_bytes())},
                judge_settings="judge-v2",
            )
        self.assertIn("calibration judge does not match", str(caught.exception))
        valid_new = self.write(
            self.assets / "drb2" / "cal4.json",
            json.dumps({"valid": True, "judge": "judge-v2", "sha256": digest("cal4")}),
        )
        regraded = regrade_flight(
            work,
            grading={"id": "g2"},
            judge=grader,
            grant=regrade_grant,
            calibration={"path": str(valid_new), "sha256": digest(valid_new.read_bytes())},
            judge_settings="judge-v2",
        )
        self.assertTrue(regraded["complete"])
        self.assertEqual(regraded["grading"]["judge"], "judge-v2")
        self.assertEqual(regraded["grading"]["calibration"]["sha256"], digest(valid_new.read_bytes()))
        self.assertEqual(verify_flight(work)["grading_id"], "g2")

    def test_stale_resumed_report_and_ungraded_draft_refused(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-stale")
        work = self.tmp / "work-stale"
        grant = self.grant("drb1", DRB1_TASKS, work)
        race = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=self.drb1_grader(race, race_u, fact, fact),
            grading={"id": "grading-1"},
        )
        self.assertTrue(result["complete"])
        report_path = work / "supervisor/reports/candidate/56.md"
        report_path.chmod(0o644)
        report_path.write_bytes(b"stale report bytes\n")
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        self.assertIn("stale resumed report", str(caught.exception))
        with self.assertRaises(FlightError) as caught:
            generate_flight(work)
        self.assertIn("stale resumed report", str(caught.exception))

        fx2 = self.drb1_fixture()
        snap2 = self.snapshot("snap-draft")
        work2 = self.tmp / "work-draft"
        grant2 = self.grant("drb1", DRB1_TASKS, work2)
        prepare_flight(work2, "drb1", **self.prepare_kwargs(fx2, work2, snap2, grant2))
        generate_flight(work2)
        checkpoint_path = work2 / "supervisor/checkpoint.json"
        checkpoint = json.loads(checkpoint_path.read_text(encoding="utf-8"))
        checkpoint["arms"]["candidate"]["56"]["status"] = "draft"
        checkpoint_path.write_text(json.dumps(checkpoint), encoding="utf-8")
        with self.assertRaises(FlightError) as caught:
            grade_flight(
                work2,
                grading={"id": "grading-1"},
                judge=self.drb1_grader(race, race_u, fact, fact),
            )
        self.assertIn("ungraded draft", str(caught.exception))

    def test_flipped_arm_identities_refused(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-flip1")
        work = self.tmp / "work-flip1"
        grant = self.grant("drb1", DRB1_TASKS, work)
        prepare_flight(work, "drb1", **self.prepare_kwargs(fx, work, snap, grant))
        generate_flight(work)
        checkpoint_path = work / "supervisor/checkpoint.json"
        checkpoint = json.loads(checkpoint_path.read_text(encoding="utf-8"))
        checkpoint["arms"]["candidate"]["56"]["binary_sha256"] = fx["binaries"]["current"]["sha256"]
        checkpoint_path.write_text(json.dumps(checkpoint), encoding="utf-8")
        race = {task: 0.6 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        with self.assertRaises(FlightError) as caught:
            grade_flight(
                work,
                grading={"id": "grading-1"},
                judge=self.drb1_grader(race, race_u, fact, fact),
            )
        self.assertIn("binary digest does not match", str(caught.exception))

        fx2 = self.drb1_fixture()
        snap2 = self.snapshot("snap-flip2")
        work2 = self.tmp / "work-flip2"
        grant2 = self.grant("drb1", DRB1_TASKS, work2)
        prepare_flight(work2, "drb1", **self.prepare_kwargs(fx2, work2, snap2, grant2))
        generate_flight(work2)
        ledger_path = work2 / "supervisor/ledger.jsonl"
        lines = ledger_path.read_text(encoding="utf-8").splitlines()
        swapped = []
        for line in lines:
            record = json.loads(line)
            record["arm"] = {
                "candidate": "current",
                "current": "candidate",
            }[record["arm"]]
            swapped.append(json.dumps(record, sort_keys=True))
        ledger_path.chmod(0o644)
        ledger_path.write_text("\n".join(swapped) + "\n", encoding="utf-8")
        with self.assertRaises(FlightError) as caught:
            grade_flight(
                work2,
                grading={"id": "grading-1"},
                judge=self.drb1_grader(race, race_u, fact, fact),
            )
        self.assertIn("ledger snapshot changed", str(caught.exception))

    def test_regrading_without_regeneration_and_judge_isolation(self):
        counter = self.assets / "regrade-counter.txt"
        fx = self.drb1_fixture(
            candidate_config={"counter": str(counter)},
            current_config={"counter": str(counter)},
        )
        snap = self.snapshot("snap-regrade")
        work = self.tmp / "work-regrade"
        grant = self.grant("drb1", DRB1_TASKS, work)
        race_win = {task: 0.6 for task in DRB1_TASKS}
        race_lose = {task: 0.4 for task in DRB1_TASKS}
        race_u = {task: 0.5 for task in DRB1_TASKS}
        fact = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        result1 = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=self.drb1_grader(race_win, race_u, fact, fact),
            grading={"id": "g1"},
        )
        self.assertTrue(result1["qualifies"])
        invocations = len(counter.read_text(encoding="utf-8").splitlines())
        self.assertEqual(invocations, 20)
        reports_before = {
            path.relative_to(work).as_posix(): path.read_bytes()
            for path in (work / "supervisor/reports").rglob("*.md")
        }
        ledger_before = (work / "supervisor/ledger.jsonl").read_bytes()
        regrade_grant = self.grant("drb1", DRB1_TASKS, work, regrade=True)

        with self.assertRaises(FlightError) as caught:
            grade_flight(
                work,
                grading={"id": "g2"},
                judge=self.drb1_grader(race_lose, race_u, fact, fact),
                judge_settings="judge-v2",
            )
        self.assertIn("regrading requires an authorized grant", str(caught.exception))

        result2 = regrade_flight(
            work,
            grading={"id": "g2"},
            judge=self.drb1_grader(race_lose, race_u, fact, fact),
            grant=regrade_grant,
            judge_settings="judge-v2",
        )
        self.assertFalse(result2["qualifies"])
        self.assertEqual(result2["verdict"], "failed")
        self.assertEqual(result2["grading"]["judge"], "judge-v2")
        self.assertEqual(result2["grading"]["report_digests"], result1["grading"]["report_digests"])
        self.assertEqual(len(counter.read_text(encoding="utf-8").splitlines()), invocations)
        reports_after = {
            path.relative_to(work).as_posix(): path.read_bytes()
            for path in (work / "supervisor/reports").rglob("*.md")
        }
        self.assertEqual(reports_after, reports_before)
        self.assertEqual((work / "supervisor/ledger.jsonl").read_bytes(), ledger_before)
        index = json.loads((work / "supervisor/gradings.json").read_text(encoding="utf-8"))
        self.assertEqual(set(index["gradings"]), {"g1", "g2"})
        self.assertEqual(index["gradings"]["g1"]["judge"], "judge-v1")
        self.assertEqual(index["gradings"]["g2"]["judge"], "judge-v2")
        self.assertEqual(index["active"], "g2")
        self.assertEqual(verify_flight(work)["grading_id"], "g2")

        with self.assertRaises(FlightError) as caught:
            grade_flight(
                work,
                grading={"id": "g2"},
                judge=self.drb1_grader(race_win, race_u, fact, fact),
                judge_settings="judge-v3",
            )
        self.assertIn("grading identity judge changed", str(caught.exception))

        bad_judge = self.drb1_grader(
            race_lose, race_u, fact, fact, judge_field="other-judge"
        )
        with self.assertRaises(FlightError) as caught:
            regrade_flight(
                work,
                grading={"id": "g3"},
                judge=bad_judge,
                grant=regrade_grant,
                judge_settings="judge-v3",
            )
        self.assertIn("score row judge does not match", str(caught.exception))

        old_score = Path(result1["grading"]["score_files"]["race.candidate.jsonl"]["path"])
        old_score.chmod(0o644)
        old_score.write_bytes(b"tampered old score file\n")
        with self.assertRaises(FlightError) as caught:
            verify_flight(work)
        self.assertIn("grading score file digest changed", str(caught.exception))

    def test_one_pair_sensitivity_flip_flags_close_without_changing_decision(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-sensitivity")
        work = self.tmp / "work-sensitivity"
        grant = self.grant("drb1", DRB1_TASKS, work)
        high = DRB1_TASKS[-1]
        race_c = {task: 0.5 for task in DRB1_TASKS}
        race_c[high] = 1.0
        race_u = {task: 0.51 for task in DRB1_TASKS}
        fact_c = {task: {"supported": 4, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        fact_u = {task: {"supported": 3, "unsupported": 1, "unknown": 0} for task in DRB1_TASKS}
        result = run_flight(
            work,
            "drb1",
            **self.prepare_kwargs(fx, work, snap, grant),
            judge=self.drb1_grader(race_c, race_u, fact_c, fact_u),
            grading={"id": "grading-1"},
        )
        self.assertTrue(result["complete"])
        self.assertTrue(result["qualifies"])
        self.assertEqual(result["verdict"], "met")
        self.assertTrue(result["close"])
        self.assertFalse(result["sensitivity"]["tie"])
        self.assertEqual(result["sensitivity"]["flips"], [high])
        self.assertEqual(
            result["report"]["comparison"]["metrics"]["race"]["candidate"],
            sum(race_c.values()) / len(DRB1_TASKS),
        )
        self.assertEqual(
            result["report"]["comparison"]["metrics"]["race"]["current"], 0.51
        )

    def test_grant_and_model_probe_refusals(self):
        fx = self.drb1_fixture()
        snap = self.snapshot("snap-grant")
        work = self.tmp / "work-grant"
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, None),
            )
        self.assertIn("scoped grant", str(caught.exception))
        self.assertFalse(work.exists())
        good_grant = self.grant("drb1", DRB1_TASKS, work)
        wrong_destination = dict(good_grant)
        wrong_destination["destination"] = str(self.tmp / "elsewhere")
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, wrong_destination),
            )
        self.assertIn("destination", str(caught.exception))
        wrong_tasks = dict(good_grant)
        wrong_tasks["tasks"] = [1, 2]
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, wrong_tasks),
            )
        self.assertIn("tasks", str(caught.exception))
        auth = self.grant("drb1", DRB1_TASKS, work, kind="authorized")
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(fx, work, snap, auth, probe=None),
            )
        self.assertIn("probe", str(caught.exception))
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(
                    fx,
                    work,
                    snap,
                    auth,
                    probe=lambda settings: {"ready": True, "model_id": "other-model"},
                ),
            )
        self.assertIn("identity does not match", str(caught.exception))
        with self.assertRaises(FlightError) as caught:
            prepare_flight(
                work,
                "drb1",
                **self.prepare_kwargs(
                    fx,
                    work,
                    snap,
                    auth,
                    probe=lambda settings: {"ready": False, "model_id": "fake-qwen4"},
                ),
            )
        self.assertIn("not ready", str(caught.exception))
        self.assertFalse((work / "supervisor").exists())
        plan = prepare_flight(
            work,
            "drb1",
            **self.prepare_kwargs(
                fx,
                work,
                snap,
                auth,
                probe=lambda settings: {"ready": True, "model_id": "fake-qwen4"},
            ),
        )
        self.assertFalse(plan["rehearsal"])

    def test_rehearsal_regrade_of_authorized_flight_is_not_certifiable(self):
        # runners.md B1: a kind=rehearsal regrade grant must label the result
        # a rehearsal, so a Qwen4 judge cannot become the certified result.
        tasks, work = DRB1_TASKS, self.tmp / "w"
        race_c, race_u = {t: 0.6 for t in tasks}, {t: 0.5 for t in tasks}
        fact = {t: {"supported": 3, "unsupported": 1, "unknown": 0} for t in tasks}
        kwargs = self.prepare_kwargs(
            self.drb1_fixture(),
            work,
            self.snapshot(),
            self.grant("drb1", tasks, work, kind="authorized"),
            probe=lambda settings: {"ready": True, "model_id": "fake-qwen4"},
        )
        run_flight(
            work,
            "drb1",
            **kwargs,
            judge=self.drb1_grader(race_c, race_u, fact, fact),
            grading={"id": "g1"},
        )
        result = regrade_flight(
            work,
            grading={"id": "g-qwen4"},
            judge=self.drb1_grader(race_u, race_c, fact, fact),
            grant=self.grant("drb1", tasks, work, kind="rehearsal", regrade=True),
            judge_settings="qwen4-35b-a3b-rehearsal",
        )
        self.assertTrue(result["rehearsal"])
        self.assertFalse(result["certifiable"])
        with self.assertRaisesRegex(FlightError, "rehearsal result cannot be certified"):
            certify_flight(work)

    def test_unregistered_manifest_is_not_certifiable(self):
        # runners.md B2: certification rechecks the registered acceptance pin,
        # so a caller-supplied one-task manifest cannot be certified.
        fx, work, one = self.drb1_fixture(), self.tmp / "w", [DRB1_TASKS[0]]
        query = self.write(
            self.assets / "q.jsonl",
            jsonl([{"id": one[0], "topic": "t", "language": "en", "prompt": "p"}]),
        )
        scorer = self.write(self.assets / "score_race.py", f"SUBSET_IDS = {one!r}\n")
        sha = digest(query.read_bytes())
        instruments = dict(fx["instruments"], query=str(query), race_scorer=str(scorer))
        instruments["digests"] = dict(
            instruments["digests"], query=sha, race_scorer=digest(scorer.read_bytes())
        )
        kwargs = self.prepare_kwargs(
            fx,
            work,
            self.snapshot(),
            self.grant("drb1", one, work, kind="authorized"),
            probe=lambda settings: {"ready": True, "model_id": "fake-qwen4"},
            input_path=query,
            input_sha256=sha,
            instruments=instruments,
            manifest={"case": {"drb1": {"tasks": one, "query_sha256": sha}}},
        )
        counts = {"supported": 3, "unsupported": 1, "unknown": 0}

        def judge(suite, reports):
            out = {"race": {}, "fact": {}}
            for r in reports:
                row = {
                    "id": r["task"],
                    "arm": r["arm"],
                    "run_id": r["run_id"],
                    "report_sha256": r["report_sha256"],
                }
                score = 0.6 if r["arm"] == "candidate" else 0.5
                out["race"].setdefault(r["arm"], []).append({**row, "overall_score": score})
                out["fact"].setdefault(r["arm"], []).append({**row, "counts": counts})
            return out

        result = run_flight(work, "drb1", **kwargs, judge=judge, grading={"id": "g1"})
        self.assertTrue(result["certifiable"])
        with self.assertRaisesRegex(FlightError, "registered acceptance pin"):
            certify_flight(work)


def by_arms(reports):
    result = []
    for report in reports:
        if report["arm"] not in result:
            result.append(report["arm"])
    return result


if __name__ == "__main__":
    unittest.main()
