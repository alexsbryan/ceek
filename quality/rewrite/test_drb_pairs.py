import copy
import hashlib
import json
import subprocess
import sys
import tempfile
import tomllib
import traceback
import unittest
from pathlib import Path

from drb_pairs import PairingError, pair_frozen_runs, pair_runs

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/drb_pairs.py"
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"
PIN = tomllib.loads(ACCEPTANCE.read_text(encoding="utf-8"))["case"]
DRB1_TASKS = PIN["drb1"]["tasks"]
DRB1_QUERY = PIN["drb1"]["query_sha256"]
DRB2_TASKS = PIN["drb2"]["tasks"]
DRB2_INPUT = "b" * 64
CALIBRATION = {"valid": True, "judge": "judge-v1", "sha256": "c" * 64}


def digest(label):
    return hashlib.sha256(label.encode("utf-8")).hexdigest()


def base_conditions():
    return {
        "budgets": {
            "searches": 12,
            "fetches": 12,
            "rounds": 3,
            "tokens": 10000,
            "time_s": 600,
            "spend_usd": 1.0,
        },
        "judge": "judge-v1",
        "settings": {"model": "synthetic-model", "temperature": 0},
    }


def record(suite, task, arm, **overrides):
    data = {
        "suite": suite,
        "task": task,
        "arm": arm,
        "run_id": f"{suite}-{arm}-run",
        "status": "final",
        "audited": True,
        "report_sha256": digest(f"{suite}-{arm}-{task}-report"),
        "outcome": "ok",
        "input_sha256": DRB1_QUERY if suite == "drb1" else DRB2_INPUT,
        "conditions": base_conditions(),
        "cost": {"usd": 0.25, "tokens": 200, "searches": 2, "fetches": 1},
    }
    if suite == "drb2":
        data["calibration"] = dict(CALIBRATION)
    data.update(overrides)
    return data


def make_records(suite, arms=("candidate", "current"), outcomes=None):
    tasks = DRB1_TASKS if suite == "drb1" else DRB2_TASKS
    outcomes = outcomes or {}
    records = []
    for arm in arms:
        for index, task in enumerate(tasks):
            rec = record(suite, task, arm)
            rec["outcome"] = outcomes.get((arm, task), "ok")
            rec["cost"] = {
                "usd": 0.1 * (index + 1) + (0.05 if arm == "candidate" else 0.0),
                "tokens": 100 + index,
                "searches": 2,
                "fetches": 1,
            }
            records.append(rec)
    return records


def jsonl(records):
    return "".join(json.dumps(record, ensure_ascii=False) + "\n" for record in records)


class DrbPairsTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write(self, records, name="ledger.jsonl"):
        path = self.tmp / name
        path.write_text(jsonl(records), encoding="utf-8")
        return path

    def assert_no_score_fields(self, value):
        if isinstance(value, dict):
            for key, item in value.items():
                self.assertNotIn("score", key)
                self.assertNotIn("race", key)
                self.assertNotIn("citation", key)
                self.assert_no_score_fields(item)
        elif isinstance(value, list):
            for item in value:
                self.assert_no_score_fields(item)

    def test_complete_drb1_ten_tasks_summarizes_arms_and_costs(self):
        records = make_records(
            "drb1",
            outcomes={
                ("candidate", DRB1_TASKS[0]): "unknown",
                ("candidate", DRB1_TASKS[1]): "blocked",
                ("current", DRB1_TASKS[2]): "unknown",
            },
        )
        report = pair_runs("drb1", self.write(records))

        self.assertTrue(report["complete"])
        self.assertEqual(report["suite"], "drb1")
        self.assertEqual(report["pinned_ids"], DRB1_TASKS)
        self.assertEqual(list(report["comparisons"]), ["current"])
        current = report["comparisons"]["current"]
        self.assertEqual(current["paired"], DRB1_TASKS)
        self.assertEqual(current["missing"], [])
        self.assertEqual(current["arms"]["candidate"]["paired"], DRB1_TASKS)
        self.assertEqual(current["arms"]["current"]["paired"], DRB1_TASKS)
        self.assertEqual(current["arms"]["candidate"]["unknown"], [DRB1_TASKS[0]])
        self.assertEqual(current["arms"]["candidate"]["blocked"], [DRB1_TASKS[1]])
        self.assertEqual(current["arms"]["current"]["unknown"], [DRB1_TASKS[2]])
        self.assertEqual(current["arms"]["current"]["blocked"], [])
        for arm in ("candidate", "current"):
            expected = {"usd": 0.0, "tokens": 0, "searches": 0, "fetches": 0}
            for rec in records:
                if rec["arm"] == arm:
                    for key, value in rec["cost"].items():
                        expected[key] += value
            self.assertEqual(current["arms"][arm]["costs"], expected)
            self.assertEqual(
                current["reports"][arm],
                {
                    str(rec["task"]): rec["report_sha256"]
                    for rec in records
                    if rec["arm"] == arm
                },
            )
        self.assert_no_score_fields(report)

    def test_complete_drb2_eight_tasks_keeps_perplexity_separate(self):
        records = make_records(
            "drb2",
            arms=("candidate", "current", "perplexity"),
            outcomes={
                ("candidate", DRB2_TASKS[0]): "blocked",
                ("perplexity", DRB2_TASKS[1]): "unknown",
            },
        )
        for rec in records:
            if rec["arm"] == "perplexity":
                rec["cost"] = {"usd": 9.5, "tokens": 5000, "searches": 7, "fetches": 4}
        report = pair_runs("drb2", self.write(records))

        self.assertTrue(report["complete"])
        self.assertEqual(list(report["comparisons"]), ["current", "perplexity"])
        current = report["comparisons"]["current"]
        competitor = report["comparisons"]["perplexity"]
        self.assertEqual(current["paired"], DRB2_TASKS)
        self.assertEqual(competitor["paired"], DRB2_TASKS)
        self.assertEqual(set(current["arms"]), {"candidate", "current"})
        self.assertEqual(set(competitor["arms"]), {"candidate", "perplexity"})
        self.assertEqual(current["arms"]["candidate"]["blocked"], [DRB2_TASKS[0]])
        self.assertEqual(competitor["arms"]["perplexity"]["unknown"], [DRB2_TASKS[1]])
        self.assertAlmostEqual(
            current["arms"]["current"]["costs"]["usd"],
            sum(0.1 * (i + 1) for i in range(len(DRB2_TASKS))),
        )
        self.assertEqual(competitor["arms"]["perplexity"]["costs"]["usd"], 9.5 * len(DRB2_TASKS))
        self.assertEqual(
            current["arms"]["candidate"]["costs"], competitor["arms"]["candidate"]["costs"]
        )
        self.assertNotIn("perplexity", current["arms"])
        self.assertNotIn("current", competitor["arms"])
        self.assert_no_score_fields(report)

    def test_drb2_without_perplexity_has_only_current_comparison(self):
        report = pair_runs("drb2", self.write(make_records("drb2")))
        self.assertEqual(list(report["comparisons"]), ["current"])
        self.assertEqual(report["comparisons"]["current"]["paired"], DRB2_TASKS)

    def test_one_skipped_fails_closed_with_missing_report(self):
        records = make_records("drb1")
        skipped_task = DRB1_TASKS[3]
        for rec in records:
            if rec["arm"] == "candidate" and rec["task"] == skipped_task:
                rec["status"] = "skipped"
                for field in ("audited", "report_sha256", "outcome", "cost", "conditions"):
                    rec.pop(field, None)
        with self.assertRaises(ValueError) as caught:
            pair_runs("drb1", self.write(records))
        error = caught.exception
        self.assertIn(str(skipped_task), str(error))
        report = error.report
        self.assertFalse(report["complete"])
        current = report["comparisons"]["current"]
        self.assertNotIn(skipped_task, current["paired"])
        self.assertEqual(current["missing"], [skipped_task])
        self.assertEqual(current["arms"]["candidate"]["missing"], [skipped_task])
        self.assertEqual(current["arms"]["candidate"]["skipped"], [skipped_task])
        self.assertEqual(current["arms"]["current"]["missing"], [])

    def test_dropped_pair_fails_closed(self):
        records = make_records("drb1")
        dropped = DRB1_TASKS[5]
        records = [
            rec for rec in records if not (rec["arm"] == "current" and rec["task"] == dropped)
        ]
        with self.assertRaises(ValueError) as caught:
            pair_runs("drb1", self.write(records))
        report = caught.exception.report
        self.assertFalse(report["complete"])
        self.assertEqual(report["comparisons"]["current"]["missing"], [dropped])
        self.assertEqual(report["comparisons"]["current"]["arms"]["current"]["missing"], [dropped])
        self.assertEqual(report["comparisons"]["current"]["arms"]["candidate"]["missing"], [])

    def test_one_blocked_is_a_final_pair_and_is_summarized(self):
        blocked = DRB1_TASKS[4]
        records = make_records(
            "drb1",
            outcomes={("candidate", blocked): "blocked", ("current", blocked): "blocked"},
        )
        report = pair_runs("drb1", self.write(records))
        current = report["comparisons"]["current"]
        self.assertIn(blocked, current["paired"])
        self.assertEqual(current["arms"]["candidate"]["blocked"], [blocked])
        self.assertEqual(current["arms"]["current"]["blocked"], [blocked])
        self.assertEqual(current["missing"], [])

    def test_stale_draft_and_unaudited_final_refused(self):
        for change in (
            {"status": "draft", "audited": False},
            {"audited": False},
        ):
            with self.subTest(change=change):
                records = make_records("drb1")
                records[0].update(change)
                with self.assertRaises(ValueError):
                    pair_runs("drb1", self.write(records))

    def test_unequal_budget_refused(self):
        records = make_records("drb1")
        candidate = next(rec for rec in records if rec["arm"] == "candidate")
        candidate["conditions"] = base_conditions()
        candidate["conditions"]["budgets"] = {
            **candidate["conditions"]["budgets"],
            "searches": 13,
        }
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

    def test_absent_or_mismatched_judge_refused(self):
        for mutate in (
            lambda conditions: conditions.pop("judge"),
            lambda conditions: conditions.update(judge=""),
            lambda conditions: conditions.update(judge={}),
        ):
            with self.subTest(mutate=mutate):
                records = make_records("drb1")
                records[0]["conditions"] = base_conditions()
                mutate(records[0]["conditions"])
                with self.assertRaises(ValueError):
                    pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        current = next(rec for rec in records if rec["arm"] == "current")
        current["conditions"] = base_conditions()
        current["conditions"]["judge"] = "judge-v2"
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

    def test_swapped_arm_duplicate_identity_and_digest_refused(self):
        current = next(
            rec for rec in make_records("drb1") if rec["arm"] == "current"
        )
        candidate = next(
            rec for rec in make_records("drb1") if rec["arm"] == "candidate"
        )

        for field, value in (
            ("run_id", current["run_id"]),
            ("report_sha256", current["report_sha256"]),
        ):
            with self.subTest(field=field):
                records = make_records("drb1")
                target = next(
                    rec
                    for rec in records
                    if rec["arm"] == "candidate" and rec["task"] == DRB1_TASKS[0]
                )
                target[field] = value
                with self.assertRaises(ValueError):
                    pair_runs("drb1", self.write(records))

        duplicate = candidate.copy()
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(make_records("drb1") + [duplicate]))

        # Swapping the arm labels leaves two current records and no candidate.
        records = make_records("drb1")
        target = next(
            rec
            for rec in records
            if rec["arm"] == "candidate" and rec["task"] == DRB1_TASKS[0]
        )
        target["arm"] = "current"
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

    def test_drb2_calibration_required_and_checked(self):
        cases = []
        missing = make_records("drb2")
        missing[0].pop("calibration")
        cases.append(missing)

        invalid = make_records("drb2")
        invalid[0]["calibration"] = {**CALIBRATION, "valid": False}
        cases.append(invalid)

        wrong_judge = make_records("drb2")
        wrong_judge[0]["calibration"] = {**CALIBRATION, "judge": "other-judge"}
        cases.append(wrong_judge)

        bad_digest = make_records("drb2")
        bad_digest[0]["calibration"] = {**CALIBRATION, "sha256": "not-a-digest"}
        cases.append(bad_digest)

        for records in cases:
            with self.subTest(first=records[0].get("calibration")):
                with self.assertRaises(ValueError):
                    pair_runs("drb2", self.write(records))

    def test_input_digest_task_and_suite_checks(self):
        records = make_records("drb1")
        current = next(rec for rec in records if rec["arm"] == "current")
        current["input_sha256"] = "d" * 64
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        records[0]["input_sha256"] = "d" * 64
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        records[0]["task"] = 9999
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        records[0]["suite"] = "drb2"
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        records[0]["arm"] = "perplexity"
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

    def test_perplexity_cannot_replace_current(self):
        records = make_records("drb2", arms=("candidate", "perplexity"))
        with self.assertRaises(ValueError) as caught:
            pair_runs("drb2", self.write(records))
        self.assertFalse(caught.exception.report["complete"])
        self.assertEqual(
            caught.exception.report["comparisons"]["current"]["missing"], DRB2_TASKS
        )

    def test_incomplete_perplexity_pair_refused(self):
        records = make_records("drb2", arms=("candidate", "current", "perplexity"))
        dropped = DRB2_TASKS[2]
        records = [
            rec for rec in records if not (rec["arm"] == "perplexity" and rec["task"] == dropped)
        ]
        with self.assertRaises(ValueError) as caught:
            pair_runs("drb2", self.write(records))
        report = caught.exception.report
        self.assertFalse(report["complete"])
        self.assertEqual(report["comparisons"]["perplexity"]["missing"], [dropped])

    def test_budget_breach_refused(self):
        records = make_records("drb1")
        records[0]["cost"] = {**records[0]["cost"], "searches": 13}
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

        records = make_records("drb1")
        records[0]["budget_breach"] = True
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(records))

    def test_canaries_never_appear_in_report_or_errors(self):
        sentinels = [
            "CANARY-REF-1",
            "CANARY-RUBRIC-2",
            "CANARY-COMPETITOR-3",
            "CANARY-DRAFT-4",
        ]
        records = make_records("drb1")
        records[0].update(
            {
                "reference": sentinels[0],
                "rubric": sentinels[1],
                "competitor": sentinels[2],
                "draft": sentinels[3],
            }
        )
        report = pair_runs("drb1", self.write(records))
        rendered = json.dumps(report, ensure_ascii=False)
        for sentinel in sentinels:
            self.assertNotIn(sentinel, rendered)

        bad = make_records("drb1")
        bad[0].update(
            {
                "reference": sentinels[0],
                "rubric": sentinels[1],
                "competitor": sentinels[2],
                "draft": sentinels[3],
                "status": "draft",
            }
        )
        with self.assertRaises(ValueError) as caught:
            pair_runs("drb1", self.write(bad))
        for sentinel in sentinels:
            self.assertNotIn(sentinel, str(caught.exception))

    def test_cli_emits_report_and_fails_closed_without_stdout(self):
        sentinels = ["CANARY-REF-1", "CANARY-RUBRIC-2"]
        records = make_records("drb1")
        records[0].update({"reference": sentinels[0], "rubric": sentinels[1]})
        good = self.write(records, "good.jsonl")
        proc = subprocess.run(
            [sys.executable, str(MODULE), "drb1", str(good)],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertTrue(report["complete"])
        self.assertEqual(report["comparisons"]["current"]["paired"], DRB1_TASKS)
        for sentinel in sentinels:
            self.assertNotIn(sentinel, proc.stdout)
            self.assertNotIn(sentinel, proc.stderr)

        bad_records = make_records("drb1")
        bad_records[0].update(
            {
                "reference": sentinels[0],
                "rubric": sentinels[1],
                "status": "draft",
            }
        )
        bad = self.write(bad_records, "bad.jsonl")
        proc = subprocess.run(
            [sys.executable, str(MODULE), "drb1", str(bad)],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(proc.stdout, "")
        self.assertTrue(proc.stderr.strip())
        for sentinel in sentinels:
            self.assertNotIn(sentinel, proc.stdout)
            self.assertNotIn(sentinel, proc.stderr)

        proc = subprocess.run(
            [sys.executable, str(MODULE), "drb1", str(self.tmp / "absent.jsonl")],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(proc.stdout, "")
        self.assertTrue(proc.stderr.strip())


TRIAL_COSTS = {
    "searches": 2,
    "fetches": 1,
    "rounds": 1,
    "tokens": 200,
    "wall_s": 10.0,
    "spend": 0.25,
}
SENTINELS = [
    "CANARY-REF-FROZEN",
    "CANARY-RUBRIC-FROZEN",
    "CANARY-COMPETITOR-FROZEN",
    "CANARY-DRAFT-FROZEN",
]


def frozen_record(suite, task, arm, **overrides):
    data = record(suite, task, arm)
    data["run_id"] = f"{arm}-{suite}-{task}"
    data["binary_sha256"] = digest(f"{arm}-{suite}-binary")
    data["cost"] = dict(TRIAL_COSTS)
    data.update(overrides)
    return data


def frozen_records(suite, arms=("candidate", "current")):
    tasks = DRB1_TASKS if suite == "drb1" else DRB2_TASKS
    return [frozen_record(suite, task, arm) for arm in arms for task in tasks]


def frozen_expected(records):
    expected = {}
    for rec in records:
        expected[(rec["arm"], rec["task"])] = {
            "run_id": rec["run_id"],
            "binary_sha256": rec["binary_sha256"],
            "input_sha256": rec["input_sha256"],
            "conditions": copy.deepcopy(rec["conditions"]),
            "report_sha256": rec["report_sha256"],
        }
    return expected


def hostile_ledger_text(kind):
    rec = frozen_record("drb1", DRB1_TASKS[0], "candidate")
    rec["reference"] = SENTINELS[0]
    rec["rubric"] = SENTINELS[1]
    rec["competitor"] = SENTINELS[2]
    if kind == "malformed":
        return json.dumps(rec) + "\n" + '{"suite": "drb1", "reference": "' + SENTINELS[3] + '"\n'
    if kind == "duplicate":
        line = json.dumps(rec)
        return line.replace(
            '"status": "final"',
            '"status": "final", "status": "' + SENTINELS[3] + '"',
            1,
        ) + "\n"
    if kind == "nested_duplicate":
        line = json.dumps(rec)
        return line.replace(
            '"model": "synthetic-model"',
            '"model": "' + SENTINELS[3] + '", "model": "synthetic-model"',
            1,
        ) + "\n"
    if kind == "draft":
        rec["status"] = "draft"
        return json.dumps(rec) + "\n"
    raise AssertionError(kind)


class DrbFrozenPairTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write_text(self, text, name="ledger.jsonl"):
        path = self.tmp / name
        path.write_text(text, encoding="utf-8")
        return path

    def write(self, records, name="ledger.jsonl"):
        return self.write_text(jsonl(records), name)

    def test_pair_frozen_runs_accepts_complete_bound_ledgers(self):
        records = frozen_records("drb1")
        report = pair_frozen_runs(
            "drb1", self.write(records), None, expected=frozen_expected(records)
        )
        self.assertTrue(report["complete"])
        self.assertEqual(report["comparisons"]["current"]["paired"], DRB1_TASKS)

        records = frozen_records("drb2", ("candidate", "current", "perplexity"))
        report = pair_frozen_runs(
            "drb2", self.write(records, "drb2.jsonl"), None, expected=frozen_expected(records)
        )
        self.assertTrue(report["complete"])
        self.assertEqual(list(report["comparisons"]), ["current", "perplexity"])
        self.assertEqual(report["comparisons"]["perplexity"]["paired"], DRB2_TASKS)

    def test_pair_frozen_runs_refuses_identity_and_both_arm_swaps(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)

        swapped = copy.deepcopy(records)
        first = next(
            rec for rec in swapped if rec["arm"] == "candidate" and rec["task"] == DRB1_TASKS[0]
        )
        second = next(
            rec for rec in swapped if rec["arm"] == "candidate" and rec["task"] == DRB1_TASKS[1]
        )
        first["run_id"], second["run_id"] = second["run_id"], first["run_id"]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(swapped), None, expected=expected)

        swapped = copy.deepcopy(records)
        candidate = next(rec for rec in swapped if rec["arm"] == "candidate")
        current = next(
            rec for rec in swapped if rec["arm"] == "current" and rec["task"] == candidate["task"]
        )
        candidate["run_id"], current["run_id"] = current["run_id"], candidate["run_id"]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(swapped), None, expected=expected)

        swapped = copy.deepcopy(records)
        for rec in swapped:
            rec["arm"] = {"candidate": "current", "current": "candidate"}[rec["arm"]]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(swapped), None, expected=expected)

    def test_pair_frozen_runs_refuses_report_and_binary_swaps(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)

        swapped = copy.deepcopy(records)
        candidate = next(rec for rec in swapped if rec["arm"] == "candidate")
        current = next(
            rec for rec in swapped if rec["arm"] == "current" and rec["task"] == candidate["task"]
        )
        candidate["report_sha256"], current["report_sha256"] = (
            current["report_sha256"],
            candidate["report_sha256"],
        )
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(swapped), None, expected=expected)

        swapped = copy.deepcopy(records)
        candidate = next(rec for rec in swapped if rec["arm"] == "candidate")
        current = next(
            rec for rec in swapped if rec["arm"] == "current" and rec["task"] == candidate["task"]
        )
        candidate["binary_sha256"], current["binary_sha256"] = (
            current["binary_sha256"],
            candidate["binary_sha256"],
        )
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(swapped), None, expected=expected)

        changed = copy.deepcopy(records)
        changed[0]["binary_sha256"] = "d" * 64
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(changed), None, expected=expected)

    def test_pair_frozen_runs_refuses_digest_changes_and_absent_or_extra_bindings(self):
        records = frozen_records("drb2")
        expected = frozen_expected(records)

        changed = copy.deepcopy(records)
        for rec in changed:
            rec["input_sha256"] = "e" * 64
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(changed), None, expected=expected)

        changed_expected = frozen_expected(records)
        key = ("candidate", DRB2_TASKS[0])
        changed_expected[key]["report_sha256"] = "f" * 64
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=changed_expected)

        changed_conditions = frozen_expected(records)
        changed_conditions[key]["conditions"]["settings"] = {"model": "other"}
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=changed_conditions)

        absent = frozen_expected(records)
        del absent[key]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=absent)

        extra = frozen_expected(records)
        extra[("perplexity", DRB2_TASKS[0])] = {
            "run_id": "perplexity-drb2-4",
            "binary_sha256": "1" * 64,
            "input_sha256": DRB2_INPUT,
            "conditions": base_conditions(),
            "report_sha256": "2" * 64,
        }
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=extra)

        missing_field = frozen_expected(records)
        del missing_field[key]["binary_sha256"]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=missing_field)

        bad_key = frozen_expected(records)
        bad_key[("candidate", 9999)] = dict(bad_key[key])
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected=bad_key)

        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(records), None, expected={"candidate": {}})

    def test_pair_frozen_runs_refuses_perplexity_binding_swaps(self):
        records = frozen_records("drb2", ("candidate", "current", "perplexity"))
        expected = frozen_expected(records)
        swapped = copy.deepcopy(records)
        candidate = next(rec for rec in swapped if rec["arm"] == "candidate")
        competitor = next(
            rec for rec in swapped if rec["arm"] == "perplexity" and rec["task"] == candidate["task"]
        )
        competitor["binary_sha256"] = candidate["binary_sha256"]
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb2", self.write(swapped), None, expected=expected)

    def test_duplicate_keys_and_unicode_separators_in_shared_parser(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)
        for kind in ("duplicate", "nested_duplicate"):
            path = self.write_text(hostile_ledger_text(kind), f"{kind}.jsonl")
            with self.subTest(kind=kind):
                with self.assertRaises(ValueError):
                    pair_runs("drb1", path, None)
                with self.assertRaises(ValueError):
                    pair_frozen_runs("drb1", path, None, expected=expected)

        separated = frozen_records("drb1")
        separated[0]["note"] = "raw\u2028and\u2029and\u0085inside"
        report = pair_runs("drb1", self.write(separated), None)
        self.assertEqual(report["comparisons"]["current"]["paired"], DRB1_TASKS)

        crlf = self.write_text(
            "\r\n".join(json.dumps(rec, ensure_ascii=False) for rec in records) + "\r\n",
            "crlf.jsonl",
        )
        self.assertTrue(pair_runs("drb1", crlf, None)["complete"])

        lone_cr = self.write_text(
            json.dumps(records[0], ensure_ascii=False)
            + "\r"
            + json.dumps(records[1], ensure_ascii=False)
            + "\n",
            "lone-cr.jsonl",
        )
        with self.assertRaises(ValueError):
            pair_runs("drb1", lone_cr, None)

    def test_cost_vocabulary_is_restricted(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)
        hidden = copy.deepcopy(records)
        for rec in hidden:
            rec["cost"] = {"canary_rub_k1": 1}
        with self.assertRaises(ValueError) as caught:
            pair_frozen_runs("drb1", self.write(hidden), None, expected=expected)
        self.assertNotIn("canary_rub_k1", str(caught.exception))
        with self.assertRaises(ValueError):
            pair_runs("drb1", self.write(hidden), None)

        legacy = copy.deepcopy(records)
        for rec in legacy:
            rec["cost"] = {"usd": 0.25}
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", self.write(legacy), None, expected=expected)

        allowed = copy.deepcopy(records)
        for rec in allowed:
            rec["cost"] = {"searches": 2, "fetches": 1, "rounds": 1, "tokens": 2, "wall_s": 1.0, "spend": 0.1}
        report = pair_frozen_runs("drb1", self.write(allowed), None, expected=expected)
        self.assertTrue(report["complete"])

    def test_non_finite_values_are_refused(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)
        poisoned = copy.deepcopy(records)
        for rec in poisoned:
            rec["conditions"]["settings"]["temperature"] = float("inf")
        for binding in expected.values():
            binding["conditions"]["settings"]["temperature"] = float("inf")
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", poisoned, None, expected=expected)

        overflow = self.write_text(
            jsonl(records).replace('"temperature": 0', '"temperature": 1e400'),
            "overflow.jsonl",
        )
        overflow_expected = frozen_expected(records)
        for binding in overflow_expected.values():
            binding["conditions"]["settings"]["temperature"] = float("inf")
        with self.assertRaises(ValueError):
            pair_frozen_runs("drb1", overflow, None, expected=overflow_expected)
        with self.assertRaises(ValueError):
            pair_runs("drb1", overflow, None)

    def test_skipped_frozen_record_leaves_pair_incomplete(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)
        skipped_task = DRB1_TASKS[0]
        for rec in records:
            if rec["arm"] == "current" and rec["task"] == skipped_task:
                rec.clear()
                rec.update(
                    {
                        "suite": "drb1",
                        "task": skipped_task,
                        "arm": "current",
                        "run_id": f"current-drb1-{skipped_task}",
                        "status": "skipped",
                    }
                )
        with self.assertRaises(ValueError) as caught:
            pair_frozen_runs("drb1", records, None, expected=expected)
        self.assertIsInstance(caught.exception, PairingError)
        self.assertEqual(
            caught.exception.report["comparisons"]["current"]["missing"],
            [skipped_task],
        )

    def test_leaked_sentinel_diagnostics_are_refused_cleanly(self):
        records = frozen_records("drb1")
        expected = frozen_expected(records)
        for kind in ("malformed", "duplicate", "nested_duplicate", "draft"):
            path = self.write_text(hostile_ledger_text(kind), f"{kind}.jsonl")
            with self.subTest(kind=kind):
                with self.assertRaises(ValueError) as caught:
                    pair_frozen_runs("drb1", path, None, expected=expected)
                error = caught.exception
                trace = "".join(
                    traceback.TracebackException.from_exception(
                        error, capture_locals=True
                    ).format()
                )
                context = error.__context__
                retained = " ".join(
                    [
                        str(error),
                        repr(error),
                        repr(getattr(error, "report", None)),
                        repr(getattr(context, "doc", "")),
                        repr(getattr(context, "object", b"")),
                        trace,
                    ]
                )
                for canary in SENTINELS:
                    self.assertNotIn(canary, retained)

        mismatch = copy.deepcopy(records)
        mismatch[0]["conditions"]["judge"] = SENTINELS[0]
        with self.assertRaises(ValueError) as caught:
            pair_frozen_runs("drb1", self.write(mismatch), None, expected=expected)
        for canary in SENTINELS:
            self.assertNotIn(canary, str(caught.exception))
            self.assertNotIn(canary, repr(caught.exception))

    def test_cli_refuses_duplicate_keys_without_stdout_or_sentinel(self):
        path = self.write_text(hostile_ledger_text("duplicate"), "duplicate.jsonl")
        proc = subprocess.run(
            [sys.executable, str(MODULE), "drb1", str(path)],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertEqual(proc.stdout, "")
        self.assertTrue(proc.stderr.strip())
        for canary in SENTINELS:
            self.assertNotIn(canary, proc.stdout)
            self.assertNotIn(canary, proc.stderr)


if __name__ == "__main__":
    unittest.main()
