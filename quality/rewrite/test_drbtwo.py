import copy
import hashlib
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

from drbtwo import InstrumentError, paired_bootstrap, score_drb2, score_frozen_drb2

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/drbtwo.py"
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"
MANIFEST = tomllib.loads(ACCEPTANCE.read_text(encoding="utf-8"))
PIN = MANIFEST["case"]
DRB2_TASKS = PIN["drb2"]["tasks"]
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


def jsonl(records):
    return "".join(json.dumps(record, ensure_ascii=False) + "\n" for record in records)


def ledger_records(arms=("candidate", "current"), outcomes=None, calibration=None):
    outcomes = outcomes or {}
    calibration = dict(CALIBRATION if calibration is None else calibration)
    records = []
    for arm in arms:
        for index, task in enumerate(DRB2_TASKS):
            records.append(
                {
                    "suite": "drb2",
                    "task": task,
                    "arm": arm,
                    "run_id": f"drb2-{arm}-run",
                    "status": "final",
                    "audited": True,
                    "report_sha256": digest(f"{arm}-{task}-report"),
                    "outcome": outcomes.get((arm, task), "ok"),
                    "input_sha256": "b" * 64,
                    "conditions": base_conditions(),
                    "cost": {
                        "usd": 0.1 * (index + 1) + (0.05 if arm == "candidate" else 0.0),
                        "tokens": 100 + index,
                        "searches": 2,
                        "fetches": 1,
                    },
                    "calibration": dict(calibration),
                }
            )
    return records


def score_source(value):
    if isinstance(value, dict):
        return [
            {"id": task, "total_score": value[task], "rubric": "CANARY-RUBRIC-ROW"}
            for task in DRB2_TASKS
        ]
    return value


def uniform(value):
    return {task: value for task in DRB2_TASKS}


def bound_score_rows(records, arm, values):
    rows = []
    for record in records:
        if record["arm"] != arm:
            continue
        task = record["task"]
        rows.append(
            {
                "id": task,
                "arm": arm,
                "run_id": record["run_id"],
                "report_sha256": record["report_sha256"],
                "total_score": values[task],
            }
        )
    return rows


def recomputed_interval(
    candidate, opponent, seed_string="synthetic-drb2-seed", n=200, level=0.95
):
    differences = [candidate[task] - opponent[task] for task in DRB2_TASKS]
    seed = int(hashlib.sha256(seed_string.encode()).hexdigest()[:8], 16)
    return paired_bootstrap(differences, n, seed, level)


class DrbTwoTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write(self, name, text):
        path = self.tmp / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def write_instruments(
        self,
        *,
        selected=None,
        bootstrap_n=200,
        seed_string="synthetic-drb2-seed",
        level=0.95,
        rubric_rows=None,
    ):
        selected = list(DRB2_TASKS if selected is None else selected)
        if rubric_rows is None:
            rubric_rows = [
                {
                    "idx": task,
                    "content": {
                        "task": f"synthetic prompt {task}",
                        "rubric": f"CANARY-RUBRIC-{task}",
                        "reference": "CANARY-REFERENCE",
                    },
                }
                for task in DRB2_TASKS
            ]
            rubric_rows.append(
                {
                    "idx": 9999,
                    "content": {"task": "unselected", "rubric": "CANARY-UNSELECTED"},
                }
            )
        rubrics = self.write("tasks_and_rubrics.jsonl", jsonl(rubric_rows))
        scorer_text = (
            f"SELECTED_IDS = {selected!r}\n"
            f"BOOTSTRAP_N = {bootstrap_n!r}\n"
            f"BOOTSTRAP_SEED_STRING = {seed_string!r}\n"
            f"INTERVAL_LEVEL = {level!r}\n"
            "CANARY_SCORER = 'CANARY-SCORER'\n"
        )
        scorer = self.write("drb2-score.py", scorer_text)
        return (
            rubrics,
            scorer,
            hashlib.sha256(rubrics.read_bytes()).hexdigest(),
            hashlib.sha256(scorer.read_bytes()).hexdigest(),
        )

    def build(
        self,
        candidate=None,
        current=None,
        perplexity=None,
        *,
        outcomes=None,
        intervals=None,
        calibration=None,
        scorer_kwargs=None,
        rubric_rows=None,
        mutate_records=None,
        manifest=None,
    ):
        arms = ("candidate", "current")
        if perplexity is not None:
            arms = ("candidate", "current", "perplexity")
        records = ledger_records(arms=arms, outcomes=outcomes, calibration=calibration)
        if mutate_records is not None:
            mutate_records(records)
        ledger = self.write("ledger.jsonl", jsonl(records))
        rubrics, scorer, rubric_digest, scorer_digest = self.write_instruments(
            **(scorer_kwargs or {}), rubric_rows=rubric_rows
        )
        candidate = uniform(53.5) if candidate is None else candidate
        current = uniform(43.5) if current is None else current
        instruments = {
            "tasks_and_rubrics": rubrics,
            "scorer": scorer,
            "digests": {
                "tasks_and_rubrics": rubric_digest,
                "scorer": scorer_digest,
            },
            "scores": {
                "candidate": score_source(candidate),
                "current": score_source(current),
            },
        }
        if perplexity is not None:
            instruments["scores"]["perplexity"] = score_source(perplexity)
        if intervals is not None:
            instruments["intervals"] = intervals
        return ledger, instruments, manifest or MANIFEST, rubrics, scorer

    def build_frozen(
        self,
        candidate=None,
        current=None,
        perplexity=None,
        *,
        outcomes=None,
        intervals=None,
        scorer_kwargs=None,
        mutate_records=None,
        manifest=None,
    ):
        arms = ("candidate", "current")
        if perplexity is not None:
            arms = ("candidate", "current", "perplexity")
        records = ledger_records(arms=arms, outcomes=outcomes)
        if mutate_records is not None:
            mutate_records(records)
        ledger = self.write("frozen-ledger.jsonl", jsonl(records))
        rubrics, scorer, rubric_digest, scorer_digest = self.write_instruments(
            **(scorer_kwargs or {})
        )
        calibration_path = self.write("calibration.json", json.dumps(CALIBRATION))
        candidate = uniform(53.5) if candidate is None else candidate
        current = uniform(43.5) if current is None else current
        instruments = {
            "tasks_and_rubrics": rubrics,
            "scorer": scorer,
            "calibration": calibration_path,
            "digests": {
                "tasks_and_rubrics": rubric_digest,
                "scorer": scorer_digest,
                "calibration": hashlib.sha256(
                    calibration_path.read_bytes()
                ).hexdigest(),
            },
            "scores": {
                "candidate": bound_score_rows(records, "candidate", candidate),
                "current": bound_score_rows(records, "current", current),
            },
        }
        if perplexity is not None:
            instruments["scores"]["perplexity"] = bound_score_rows(
                records, "perplexity", perplexity
            )
        if intervals is not None:
            instruments["intervals"] = intervals
        return ledger, instruments, manifest or MANIFEST, records

    def test_eight_synthetic_draws_report_totals_means_intervals_and_blocked_rates(self):
        candidate = {task: 50.0 + index for index, task in enumerate(DRB2_TASKS)}
        current = {task: 40.0 + index for index, task in enumerate(DRB2_TASKS)}
        # Reverse the score rows to prove pinned draw order is restored.
        candidate_rows = [
            {"id": task, "total_score": candidate[task], "rubric": "CANARY-RUBRIC-ROW"}
            for task in reversed(DRB2_TASKS)
        ]
        current_rows = [
            {"id": task, "total_score": current[task], "reference": "CANARY-REFERENCE-ROW"}
            for task in reversed(DRB2_TASKS)
        ]
        outcomes = {
            ("candidate", DRB2_TASKS[0]): "blocked",
            ("current", DRB2_TASKS[1]): "blocked",
            ("candidate", DRB2_TASKS[2]): "unknown",
        }
        ledger, instruments, manifest, rubrics, scorer = self.build(
            candidate=candidate_rows,
            current=current_rows,
            outcomes=outcomes,
            intervals={
                "current": {
                    "lower": -1.0,
                    "upper": 20.0,
                    "level": 0.95,
                    "method": "recorded historical paired interval",
                    "note": "CANARY-INTERVAL-NOTE",
                }
            },
        )
        report = score_drb2(ledger, instruments, manifest)

        self.assertTrue(report["complete"])
        self.assertEqual(report["suite"], "drb2")
        self.assertEqual(report["pinned_ids"], DRB2_TASKS)
        self.assertEqual(list(report["comparisons"]), ["current"])
        self.assertEqual(report["comparison"], report["comparisons"]["current"])
        self.assertTrue(report["qualifies"])
        self.assertFalse(report["tie"])
        self.assertEqual(report["verdict"], "met")
        self.assertFalse(report["competitor_reported"])
        self.assertIsNone(report["competitor"])

        comparison = report["comparisons"]["current"]
        self.assertEqual(comparison["paired"], DRB2_TASKS)
        self.assertEqual(comparison["missing"], [])
        self.assertTrue(comparison["used_for_comparison"])
        self.assertEqual(comparison["arms"]["candidate"]["blocked"], [DRB2_TASKS[0]])
        self.assertEqual(comparison["arms"]["current"]["blocked"], [DRB2_TASKS[1]])
        self.assertAlmostEqual(comparison["arms"]["candidate"]["blocked_rate"], 1 / 8)
        self.assertAlmostEqual(comparison["arms"]["current"]["blocked_rate"], 1 / 8)
        self.assertEqual(comparison["arms"]["candidate"]["unknown"], [DRB2_TASKS[2]])
        self.assertAlmostEqual(
            comparison["arms"]["candidate"]["mean_total_score"],
            sum(candidate.values()) / len(DRB2_TASKS),
        )
        self.assertAlmostEqual(
            comparison["arms"]["current"]["mean_total_score"],
            sum(current.values()) / len(DRB2_TASKS),
        )
        self.assertAlmostEqual(comparison["paired_mean_difference"], 10.0)
        for arm, expected in (("candidate", candidate), ("current", current)):
            rows = comparison["arms"][arm]["tasks"]
            self.assertEqual([row["id"] for row in rows], DRB2_TASKS)
            for row in rows:
                self.assertEqual(row["total_score"], expected[row["id"]])
                self.assertIn("report_sha256", row)
        self.assertEqual([row["id"] for row in comparison["tasks"]], DRB2_TASKS)
        for row in comparison["tasks"]:
            self.assertEqual(row["candidate"], candidate[row["id"]])
            self.assertEqual(row["opponent"], current[row["id"]])
            self.assertEqual(row["difference"], 10.0)
        self.assertEqual(comparison["tasks"][0]["candidate_outcome"], "blocked")
        self.assertEqual(comparison["tasks"][0]["opponent_outcome"], "ok")
        self.assertTrue(comparison["metrics"]["total_score"]["qualifies"])
        self.assertTrue(comparison["metrics"]["blocked_rate"]["qualifies"])
        self.assertEqual(comparison["metrics"]["blocked_rate"]["delta"], 0.0)

        interval = comparison["paired_interval"]
        self.assertEqual(interval["level"], 0.95)
        self.assertEqual(interval["n_resamples"], 200)
        self.assertLessEqual(interval["lower"], interval["upper"])
        self.assertAlmostEqual(interval["lower"], 10.0)
        self.assertAlmostEqual(interval["upper"], 10.0)
        self.assertEqual(interval["seed"], int(hashlib.sha256(b"synthetic-drb2-seed").hexdigest()[:8], 16))
        self.assertEqual(comparison["historical_interval"]["lower"], -1.0)
        self.assertEqual(comparison["historical_interval"]["upper"], 20.0)
        self.assertEqual(
            comparison["historical_interval"]["method"], "recorded historical paired interval"
        )
        self.assertNotIn("note", comparison["historical_interval"])

        provenance = report["provenance"]
        self.assertEqual(provenance["suite"], "drb2")
        self.assertEqual(provenance["pinned_ids"], DRB2_TASKS)
        self.assertEqual(provenance["history"], manifest["history"])
        self.assertEqual(
            provenance["instruments"]["tasks_and_rubrics"]["sha256"],
            hashlib.sha256(rubrics.read_bytes()).hexdigest(),
        )
        self.assertEqual(
            provenance["instruments"]["scorer"]["sha256"],
            hashlib.sha256(scorer.read_bytes()).hexdigest(),
        )
        self.assertEqual(provenance["rubrics_sha256"], provenance["instruments"]["tasks_and_rubrics"]["sha256"])
        self.assertEqual(provenance["scorer_constants"]["SELECTED_IDS"], DRB2_TASKS)
        self.assertEqual(provenance["scorer_constants"]["BOOTSTRAP_N"], 200)
        self.assertEqual(
            provenance["scorer_constants"]["BOOTSTRAP_SEED_STRING"], "synthetic-drb2-seed"
        )
        self.assertEqual(provenance["scorer_constants"]["INTERVAL_LEVEL"], 0.95)
        self.assertEqual(provenance["calibration"], {"valid": True, "sha256": "c" * 64})

        rendered = json.dumps(report, ensure_ascii=False)
        for sentinel in (
            "CANARY-RUBRIC",
            "CANARY-REFERENCE",
            "CANARY-SCORER",
            "CANARY-INTERVAL-NOTE",
        ):
            self.assertNotIn(sentinel, rendered)

    def test_paired_bootstrap_is_deterministic_and_ordered(self):
        first = paired_bootstrap([1.0, -1.0, 2.0, 0.0], 100, 1234, 0.95)
        second = paired_bootstrap([1.0, -1.0, 2.0, 0.0], 100, 1234, 0.95)
        self.assertEqual(first, second)
        self.assertLessEqual(first[0], first[1])

    def test_tie_qualifies_and_one_worse_metric_fails(self):
        tie = uniform(50.0)
        ledger, instruments, manifest, _, _ = self.build(candidate=tie, current=tie)
        report = score_drb2(ledger, instruments, manifest)
        self.assertTrue(report["tie"])
        self.assertTrue(report["qualifies"])
        self.assertEqual(report["verdict"], "met")
        for metric in report["comparison"]["metrics"].values():
            self.assertEqual(metric["delta"], 0.0)
            self.assertTrue(metric["qualifies"])

        ledger, instruments, manifest, _, _ = self.build(
            candidate=uniform(49.0), current=uniform(50.0)
        )
        report = score_drb2(ledger, instruments, manifest)
        self.assertFalse(report["qualifies"])
        self.assertEqual(report["verdict"], "failed")
        self.assertFalse(report["comparison"]["metrics"]["total_score"]["qualifies"])
        self.assertTrue(report["comparison"]["metrics"]["blocked_rate"]["qualifies"])

        ledger, instruments, manifest, _, _ = self.build(
            candidate=uniform(50.0),
            current=uniform(50.0),
            outcomes={("candidate", DRB2_TASKS[0]): "blocked"},
        )
        report = score_drb2(ledger, instruments, manifest)
        self.assertFalse(report["qualifies"])
        self.assertEqual(report["verdict"], "failed")
        self.assertTrue(report["comparison"]["metrics"]["total_score"]["qualifies"])
        self.assertFalse(report["comparison"]["metrics"]["blocked_rate"]["qualifies"])

    def test_absent_or_inconsistent_calibration_refused(self):
        ledger, instruments, manifest, _, _ = self.build(
            mutate_records=lambda records: records[0].pop("calibration")
        )
        with self.assertRaises(ValueError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("calibration", str(caught.exception))

        ledger, instruments, manifest, _, _ = self.build(
            mutate_records=lambda records: records[0].update(
                calibration={**CALIBRATION, "valid": False}
            )
        )
        with self.assertRaises(ValueError):
            score_drb2(ledger, instruments, manifest)

        # Both arms of one draw agree, but that draw used a different calibration.
        def change_one_draw(records):
            for record in records:
                if record["task"] == DRB2_TASKS[0]:
                    record["calibration"] = {**CALIBRATION, "sha256": "d" * 64}

        ledger, instruments, manifest, _, _ = self.build(mutate_records=change_one_draw)
        with self.assertRaises(ValueError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("calibration differs across tasks", str(caught.exception))

        # An explicit calibration instrument is checked when supplied.
        calibration_path = self.write(
            "calibration.json",
            json.dumps({**CALIBRATION, "sha256": "e" * 64}),
        )
        ledger, instruments, manifest, _, _ = self.build()
        instruments["calibration"] = calibration_path
        instruments["digests"]["calibration"] = hashlib.sha256(
            calibration_path.read_bytes()
        ).hexdigest()
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("does not match ledger calibration", str(caught.exception))

        good_calibration = self.write("good-calibration.json", json.dumps(CALIBRATION))
        instruments["calibration"] = good_calibration
        instruments["digests"]["calibration"] = hashlib.sha256(
            good_calibration.read_bytes()
        ).hexdigest()
        report = score_drb2(ledger, instruments, manifest)
        self.assertEqual(
            report["provenance"]["instruments"]["calibration"]["sha256"],
            hashlib.sha256(good_calibration.read_bytes()).hexdigest(),
        )

    def test_changed_draw_refused(self):
        # The scorer instrument's selected draws changed.
        changed = list(DRB2_TASKS)
        changed[0], changed[1] = changed[1], changed[0]
        ledger, instruments, manifest, _, _ = self.build(
            scorer_kwargs={"selected": changed}
        )
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("SELECTED_IDS does not match", str(caught.exception))

        # The rubric file no longer contains a pinned draw.
        rows = [
            {
                "idx": task,
                "content": {"task": f"synthetic prompt {task}", "rubric": "CANARY-RUBRIC"},
            }
            for task in DRB2_TASKS[1:]
        ]
        ledger, instruments, manifest, _, _ = self.build(rubric_rows=rows)
        with self.assertRaises(ValueError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn(str(DRB2_TASKS[0]), str(caught.exception))

        # The rubric file changed after its explicit digest was recorded.
        ledger, instruments, manifest, rubrics, _ = self.build()
        rubrics.write_text(rubrics.read_text(encoding="utf-8") + "\n", encoding="utf-8")
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("sha256 mismatch", str(caught.exception))

        # The recorded scores changed to a missing, duplicate or unpinned draw.
        for mutation in (
            lambda rows: rows.pop(0),
            lambda rows: rows.append(dict(rows[0])),
            lambda rows: rows[0].update(id=9999),
        ):
            ledger, instruments, manifest, _, _ = self.build()
            rows = list(instruments["scores"]["candidate"])
            mutation(rows)
            instruments["scores"]["candidate"] = rows
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                score_drb2(ledger, instruments, manifest)

    def test_invalid_interval_refused_and_valid_perplexity_interval_reported(self):
        candidate = uniform(50.0)
        current = uniform(45.0)
        perplexity = uniform(60.0)
        ledger, instruments, manifest, _, _ = self.build(
            candidate=candidate, current=current, perplexity=perplexity
        )
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("missing historical interval: perplexity", str(caught.exception))

        for interval in (
            {"lower": 5.0, "upper": 1.0},
            {"lower": float("nan"), "upper": 1.0},
            {"lower": 0.0},
            {"lower": "0", "upper": 1.0},
            {"lower": 0.0, "upper": 1.0, "level": 1.5},
        ):
            ledger, instruments, manifest, _, _ = self.build(
                candidate=candidate,
                current=current,
                perplexity=perplexity,
                intervals={"perplexity": interval},
            )
            with self.subTest(interval=interval), self.assertRaises(InstrumentError):
                score_drb2(ledger, instruments, manifest)

        valid = {
            "lower": -20.0,
            "upper": -1.0,
            "level": 0.95,
            "method": "original paired interval",
        }
        ledger, instruments, manifest, _, _ = self.build(
            candidate=candidate,
            current=current,
            perplexity=perplexity,
            intervals={"perplexity": valid},
        )
        report = score_drb2(ledger, instruments, manifest)
        perplexity_report = report["comparisons"]["perplexity"]
        self.assertEqual(perplexity_report["historical_interval"], valid)
        self.assertLessEqual(
            perplexity_report["paired_interval"]["lower"],
            perplexity_report["paired_interval"]["upper"],
        )
        self.assertEqual(perplexity_report["paired_mean_difference"], -10.0)

    def test_blocked_pair_is_final_and_counted_in_blocked_rate(self):
        blocked_task = DRB2_TASKS[3]
        outcomes = {
            ("candidate", blocked_task): "blocked",
            ("current", blocked_task): "blocked",
        }
        ledger, instruments, manifest, _, _ = self.build(
            candidate=uniform(50.0), current=uniform(50.0), outcomes=outcomes
        )
        report = score_drb2(ledger, instruments, manifest)
        comparison = report["comparisons"]["current"]
        self.assertIn(blocked_task, comparison["paired"])
        self.assertEqual(comparison["missing"], [])
        self.assertEqual(comparison["arms"]["candidate"]["blocked"], [blocked_task])
        self.assertEqual(comparison["arms"]["current"]["blocked"], [blocked_task])
        self.assertAlmostEqual(comparison["arms"]["candidate"]["blocked_rate"], 1 / 8)
        self.assertAlmostEqual(comparison["arms"]["current"]["blocked_rate"], 1 / 8)
        row = next(row for row in comparison["tasks"] if row["id"] == blocked_task)
        self.assertEqual(row["candidate_outcome"], "blocked")
        self.assertEqual(row["opponent_outcome"], "blocked")
        self.assertTrue(report["qualifies"])

    def test_altered_budget_refused(self):
        # One arm uses a different budget.
        def change_candidate_budget(records):
            record = next(
                rec for rec in records if rec["arm"] == "candidate" and rec["task"] == DRB2_TASKS[0]
            )
            record["conditions"] = base_conditions()
            record["conditions"]["budgets"] = {
                **record["conditions"]["budgets"],
                "searches": 13,
            }

        ledger, instruments, manifest, _, _ = self.build(mutate_records=change_candidate_budget)
        with self.assertRaises(ValueError):
            score_drb2(ledger, instruments, manifest)

        # Both arms of one draw use a changed budget compared with the other draws.
        def change_one_draw_budget(records):
            for record in records:
                if record["task"] == DRB2_TASKS[0]:
                    record["conditions"] = base_conditions()
                    record["conditions"]["budgets"] = {
                        **record["conditions"]["budgets"],
                        "searches": 13,
                    }

        ledger, instruments, manifest, _, _ = self.build(mutate_records=change_one_draw_budget)
        with self.assertRaises(ValueError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertIn("conditions differ across tasks", str(caught.exception))

        # A measured cost above the declared budget is refused by pairing.
        def overspend(records):
            records[0]["cost"] = {**records[0]["cost"], "searches": 13}

        ledger, instruments, manifest, _, _ = self.build(mutate_records=overspend)
        with self.assertRaises(ValueError):
            score_drb2(ledger, instruments, manifest)

    def test_different_competitor_and_control_verdicts_stay_separate(self):
        interval = {"lower": -20.0, "upper": -1.0, "level": 0.95}
        ledger, instruments, manifest, _, _ = self.build(
            candidate=uniform(60.0),
            current=uniform(50.0),
            perplexity=uniform(70.0),
            intervals={"perplexity": interval},
        )
        report = score_drb2(ledger, instruments, manifest)
        self.assertEqual(list(report["comparisons"]), ["current", "perplexity"])
        current = report["comparisons"]["current"]
        perplexity = report["comparisons"]["perplexity"]
        self.assertEqual(current["verdict"], "met")
        self.assertEqual(perplexity["verdict"], "failed")
        self.assertTrue(report["qualifies"])
        self.assertEqual(report["verdict"], "met")
        self.assertTrue(report["competitor_reported"])
        self.assertIs(report["competitor"], perplexity)
        self.assertTrue(current["used_for_comparison"])
        self.assertFalse(perplexity["used_for_comparison"])
        self.assertEqual(set(current["arms"]), {"candidate", "current"})
        self.assertEqual(set(perplexity["arms"]), {"candidate", "perplexity"})
        self.assertNotIn("perplexity", current["arms"])
        self.assertNotIn("current", perplexity["arms"])
        self.assertEqual(current["arms"]["candidate"]["mean_total_score"], 60.0)
        self.assertEqual(current["arms"]["current"]["mean_total_score"], 50.0)
        self.assertEqual(perplexity["arms"]["perplexity"]["mean_total_score"], 70.0)
        self.assertEqual(perplexity["historical_interval"], interval)
        self.assertNotEqual(current["paired_mean_difference"], perplexity["paired_mean_difference"])

        # The opposite split: fails the control, beats the competitor, still fails.
        ledger, instruments, manifest, _, _ = self.build(
            candidate=uniform(40.0),
            current=uniform(50.0),
            perplexity=uniform(30.0),
            intervals={"perplexity": {"lower": 1.0, "upper": 20.0, "level": 0.95}},
        )
        report = score_drb2(ledger, instruments, manifest)
        self.assertEqual(report["comparisons"]["current"]["verdict"], "failed")
        self.assertEqual(report["comparisons"]["perplexity"]["verdict"], "met")
        self.assertFalse(report["qualifies"])
        self.assertEqual(report["verdict"], "failed")
        self.assertTrue(report["competitor_reported"])

        # Perplexity cannot fill the missing control slot.
        records = ledger_records(arms=("candidate", "perplexity"))
        ledger = self.write("perplexity-only.jsonl", jsonl(records))
        rubrics, scorer, rubric_digest, scorer_digest = self.write_instruments()
        instruments = {
            "tasks_and_rubrics": rubrics,
            "scorer": scorer,
            "digests": {
                "tasks_and_rubrics": rubric_digest,
                "scorer": scorer_digest,
            },
            "scores": {
                "candidate": score_source(uniform(40.0)),
                "perplexity": score_source(uniform(30.0)),
            },
            "intervals": {"perplexity": {"lower": 1.0, "upper": 20.0, "level": 0.95}},
        }
        with self.assertRaises(ValueError) as caught:
            score_drb2(ledger, instruments, manifest)
        self.assertFalse(caught.exception.report["complete"])
        self.assertEqual(
            caught.exception.report["comparisons"]["current"]["missing"], DRB2_TASKS
        )

    def test_explicit_digests_and_missing_instruments_refused(self):
        ledger, instruments, manifest, rubrics, scorer = self.build()
        missing_rubric = dict(instruments)
        missing_rubric["digests"] = {"scorer": instruments["digests"]["scorer"]}
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, missing_rubric, manifest)
        self.assertIn("tasks_and_rubrics requires an explicit sha256 pin", str(caught.exception))

        missing_scorer = dict(instruments)
        missing_scorer["digests"] = {
            "tasks_and_rubrics": instruments["digests"]["tasks_and_rubrics"]
        }
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, missing_scorer, manifest)
        self.assertIn("scorer requires an explicit sha256 pin", str(caught.exception))

        wrong_rubric = dict(instruments)
        wrong_rubric["digests"] = {
            **instruments["digests"],
            "tasks_and_rubrics": "0" * 64,
        }
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, wrong_rubric, manifest)
        self.assertIn("tasks_and_rubrics sha256 mismatch", str(caught.exception))

        wrong_scorer = dict(instruments)
        wrong_scorer["digests"] = {**instruments["digests"], "scorer": "0" * 64}
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, wrong_scorer, manifest)
        self.assertIn("scorer sha256 mismatch", str(caught.exception))

        # A pin carrying a rubric digest must agree with the explicit file digest.
        pin_manifest = {
            **manifest,
            "case": {
                **manifest["case"],
                "drb2": {**manifest["case"]["drb2"], "rubrics_sha256": "0" * 64},
            },
        }
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, instruments, pin_manifest)
        self.assertIn("does not match the drb2 pin", str(caught.exception))

        missing_file = dict(instruments)
        missing_file["scorer"] = self.tmp / "absent-scorer.py"
        missing_file["digests"] = {**instruments["digests"]}
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, missing_file, manifest)
        self.assertIn("missing instrument file: scorer", str(caught.exception))

        missing_rubric_file = dict(instruments)
        missing_rubric_file["tasks_and_rubrics"] = self.tmp / "absent-rubrics.jsonl"
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, missing_rubric_file, manifest)
        self.assertIn("missing instrument file: tasks_and_rubrics", str(caught.exception))

    def test_missing_or_malformed_scores_refused(self):
        ledger, instruments, manifest, _, _ = self.build()
        for arm in ("candidate", "current"):
            missing_arm = dict(instruments)
            missing_arm["scores"] = dict(instruments["scores"])
            missing_arm["scores"].pop(arm)
            with self.subTest(arm=arm), self.assertRaises(InstrumentError) as caught:
                score_drb2(ledger, missing_arm, manifest)
            self.assertIn(f"scores.{arm}", str(caught.exception))

        missing_file = dict(instruments)
        missing_file["scores"] = {
            **instruments["scores"],
            "current": self.tmp / "absent-scores.json",
        }
        with self.assertRaises(InstrumentError) as caught:
            score_drb2(ledger, missing_file, manifest)
        self.assertIn("missing score input", str(caught.exception))

        for value in (float("nan"), -1.0, True, "5"):
            bad = dict(instruments)
            rows = list(instruments["scores"]["candidate"])
            rows[0] = {**rows[0], "total_score": value}
            bad["scores"] = {**instruments["scores"], "candidate": rows}
            with self.subTest(value=value), self.assertRaises(ValueError):
                score_drb2(ledger, bad, manifest)

        unknown_arm = dict(instruments)
        unknown_arm["scores"] = {
            **instruments["scores"],
            "other": score_source(uniform(1.0)),
        }
        with self.assertRaises(ValueError):
            score_drb2(ledger, unknown_arm, manifest)

        # A dropped ledger pair is refused as incomplete before scoring.
        records = ledger_records()
        dropped = next(
            rec for rec in records if rec["arm"] == "current" and rec["task"] == DRB2_TASKS[5]
        )
        records.remove(dropped)
        incomplete = self.write("incomplete.jsonl", jsonl(records))
        with self.assertRaises(ValueError) as caught:
            score_drb2(incomplete, instruments, manifest)
        self.assertFalse(caught.exception.report["complete"])
        self.assertEqual(caught.exception.report["comparisons"]["current"]["missing"], [DRB2_TASKS[5]])

    def test_frozen_valid_control_binds_rows_requires_calibration_and_keeps_rehearsal_api(self):
        candidate = {task: 50.0 + index for index, task in enumerate(DRB2_TASKS)}
        current = uniform(45.0)
        perplexity = uniform(40.0)
        lo, hi = recomputed_interval(candidate, perplexity)
        interval = {
            "lower": lo,
            "upper": hi,
            "level": 0.95,
            "method": "original paired interval",
        }
        ledger, instruments, manifest, records = self.build_frozen(
            candidate=candidate,
            current=current,
            perplexity=perplexity,
            intervals={"perplexity": interval},
        )
        report = score_frozen_drb2(ledger, instruments, manifest)
        self.assertTrue(report["complete"])
        self.assertTrue(report["qualifies"])
        self.assertEqual(report["verdict"], "met")
        self.assertTrue(report["competitor_reported"])
        self.assertEqual(
            report["comparisons"]["perplexity"]["historical_interval"], interval
        )
        ledger_by = {(record["arm"], record["task"]): record for record in records}
        for arm, comparison_name in (
            ("candidate", "current"),
            ("current", "current"),
            ("perplexity", "perplexity"),
        ):
            comparison = report["comparisons"][comparison_name]
            for row in comparison["arms"][arm]["tasks"]:
                bound = ledger_by[(arm, row["id"])]
                self.assertEqual(row["report_sha256"], bound["report_sha256"])
                self.assertEqual(row["run_id"], bound["run_id"])
                self.assertEqual(row["arm"], arm)
        self.assertEqual(
            report["provenance"]["instruments"]["calibration"]["sha256"],
            hashlib.sha256(Path(instruments["calibration"]).read_bytes()).hexdigest(),
        )

        # The old rehearsal API still accepts unbound rows and no calibration
        # instrument, with the same metric math.
        rehearsal = {
            "tasks_and_rubrics": instruments["tasks_and_rubrics"],
            "scorer": instruments["scorer"],
            "digests": {
                "tasks_and_rubrics": instruments["digests"]["tasks_and_rubrics"],
                "scorer": instruments["digests"]["scorer"],
            },
            "scores": {
                "candidate": score_source(candidate),
                "current": score_source(current),
                "perplexity": score_source(perplexity),
            },
            "intervals": {"perplexity": interval},
        }
        old_report = score_drb2(ledger, rehearsal, manifest)
        self.assertEqual(
            old_report["comparison"]["metrics"], report["comparison"]["metrics"]
        )

    def test_frozen_requires_real_pinned_calibration_for_every_record(self):
        ledger, instruments, manifest, _ = self.build_frozen()
        self.assertTrue(score_frozen_drb2(ledger, instruments, manifest)["complete"])

        missing = copy.deepcopy(instruments)
        missing.pop("calibration")
        with self.assertRaises(InstrumentError) as caught:
            score_frozen_drb2(ledger, missing, manifest)
        self.assertIn("calibration", str(caught.exception))

        no_digest = copy.deepcopy(instruments)
        no_digest["digests"].pop("calibration")
        with self.assertRaises(InstrumentError) as caught:
            score_frozen_drb2(ledger, no_digest, manifest)
        self.assertIn("calibration", str(caught.exception))
        self.assertIn("sha256", str(caught.exception))

        # The ledger asserts valid true, but the actual calibration file is false.
        invalid = copy.deepcopy(instruments)
        invalid_path = self.write(
            "invalid-calibration.json", json.dumps({**CALIBRATION, "valid": False})
        )
        invalid["calibration"] = invalid_path
        invalid["digests"]["calibration"] = hashlib.sha256(
            invalid_path.read_bytes()
        ).hexdigest()
        with self.assertRaises(InstrumentError) as caught:
            score_frozen_drb2(ledger, invalid, manifest)
        self.assertIn("calibration", str(caught.exception))

        # The pinned calibration file changes after its digest was recorded.
        calibration_path = Path(instruments["calibration"])
        original = calibration_path.read_text(encoding="utf-8")
        try:
            calibration_path.write_text(
                json.dumps({**CALIBRATION, "judge": "other-judge"}),
                encoding="utf-8",
            )
            with self.assertRaises(InstrumentError) as caught:
                score_frozen_drb2(ledger, instruments, manifest)
            self.assertIn("sha256 mismatch", str(caught.exception))
            instruments["digests"]["calibration"] = hashlib.sha256(
                calibration_path.read_bytes()
            ).hexdigest()
            with self.assertRaises(InstrumentError) as caught:
                score_frozen_drb2(ledger, instruments, manifest)
            self.assertIn("calibration", str(caught.exception))
        finally:
            calibration_path.write_text(original, encoding="utf-8")
            instruments["digests"]["calibration"] = hashlib.sha256(
                calibration_path.read_bytes()
            ).hexdigest()
        self.assertTrue(score_frozen_drb2(ledger, instruments, manifest)["complete"])

        # One record with a different calibration is refused.
        ledger_one, instruments_one, manifest_one, _ = self.build_frozen(
            mutate_records=lambda rows: rows[0].update(
                calibration={**CALIBRATION, "sha256": "d" * 64}
            )
        )
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb2(ledger_one, instruments_one, manifest_one)
        self.assertIn("calibration", str(caught.exception))

        # Even a uniform ledger calibration with valid true must match the file.
        ledger_all, instruments_all, manifest_all, _ = self.build_frozen(
            mutate_records=lambda rows: [
                record.update(calibration={**CALIBRATION, "sha256": "d" * 64})
                for record in rows
            ]
        )
        with self.assertRaises(InstrumentError) as caught:
            score_frozen_drb2(ledger_all, instruments_all, manifest_all)
        self.assertIn("calibration", str(caught.exception))

    def test_frozen_rejects_swapped_arms_swapped_task_and_unbound_total_scores(self):
        ledger, instruments, manifest, records = self.build_frozen(
            candidate=uniform(40.0), current=uniform(50.0)
        )
        self.assertFalse(score_frozen_drb2(ledger, instruments, manifest)["qualifies"])

        # Whole score files swapped between arms.
        swapped = copy.deepcopy(instruments)
        swapped["scores"]["candidate"], swapped["scores"]["current"] = (
            swapped["scores"]["current"],
            swapped["scores"]["candidate"],
        )
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, swapped, manifest)

        # Relabelled swap keeps arm labels but reuses the other arm's binding.
        relabelled = copy.deepcopy(instruments)
        for candidate_row, current_row in zip(
            relabelled["scores"]["candidate"], relabelled["scores"]["current"]
        ):
            for key, value in current_row.items():
                if key != "arm":
                    candidate_row[key] = value
            candidate_row["arm"] = "candidate"
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, relabelled, manifest)

        # Swapped report bindings between two tasks.
        swapped_task = copy.deepcopy(instruments)
        rows = swapped_task["scores"]["candidate"]
        rows[0]["report_sha256"], rows[1]["report_sha256"] = (
            rows[1]["report_sha256"],
            rows[0]["report_sha256"],
        )
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, swapped_task, manifest)

        # Swapped task IDs between two rows.
        swapped_ids = copy.deepcopy(instruments)
        rows = swapped_ids["scores"]["candidate"]
        rows[0]["id"], rows[1]["id"] = rows[1]["id"], rows[0]["id"]
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, swapped_ids, manifest)

        # Omitted or mismatched binding fields.
        for field in ("arm", "run_id", "report_sha256"):
            broken = copy.deepcopy(instruments)
            broken["scores"]["candidate"][0].pop(field)
            with self.subTest(missing=field), self.assertRaises(ValueError):
                score_frozen_drb2(ledger, broken, manifest)
        wrong_run = copy.deepcopy(instruments)
        wrong_run["scores"]["candidate"][0]["run_id"] = "drb2-current-run"
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, wrong_run, manifest)
        wrong_report = copy.deepcopy(instruments)
        wrong_report["scores"]["candidate"][0]["report_sha256"] = digest("other")
        with self.assertRaises(ValueError):
            score_frozen_drb2(ledger, wrong_report, manifest)

        # A ledger changed after grading no longer matches its score rows.
        stale = [dict(record) for record in records]
        for record in stale:
            if record["arm"] == "candidate" and record["task"] == DRB2_TASKS[0]:
                record["report_sha256"] = digest("new-report")
        stale_ledger = self.write("stale-frozen.jsonl", jsonl(stale))
        with self.assertRaises(ValueError):
            score_frozen_drb2(stale_ledger, instruments, manifest)
        stale_run = [dict(record) for record in records]
        for record in stale_run:
            if record["arm"] == "candidate" and record["task"] == DRB2_TASKS[0]:
                record["run_id"] = "drb2-candidate-new-run"
        stale_run_ledger = self.write("stale-run-frozen.jsonl", jsonl(stale_run))
        with self.assertRaises(ValueError):
            score_frozen_drb2(stale_run_ledger, instruments, manifest)

    def test_frozen_reproduces_perplexity_interval_and_never_uses_competitor_for_control(self):
        candidate = {task: 50.0 + index for index, task in enumerate(DRB2_TASKS)}
        current = uniform(45.0)
        perplexity = uniform(40.0)
        lo, hi = recomputed_interval(candidate, perplexity)
        exact = {"lower": lo, "upper": hi, "level": 0.95}
        ledger, instruments, manifest, _ = self.build_frozen(
            candidate=candidate,
            current=current,
            perplexity=perplexity,
            intervals={"perplexity": exact},
        )
        report = score_frozen_drb2(ledger, instruments, manifest)
        self.assertTrue(report["qualifies"])
        self.assertEqual(report["competitor"]["paired_interval"]["lower"], lo)
        self.assertEqual(report["competitor"]["paired_interval"]["upper"], hi)

        # Bounds rounded to the recorded decimal places are accepted when they
        # lie within half a unit of the last recorded place.
        rounded = {
            "lower": float(f"{lo:.3f}"),
            "upper": float(f"{hi:.3f}"),
            "level": 0.95,
        }
        ledger_rounded, instruments_rounded, manifest_rounded, _ = self.build_frozen(
            candidate=candidate,
            current=current,
            perplexity=perplexity,
            intervals={"perplexity": rounded},
        )
        self.assertTrue(
            score_frozen_drb2(ledger_rounded, instruments_rounded, manifest_rounded)[
                "qualifies"
            ]
        )

        # Missing, impossible or differently defined intervals are refused.
        ledger_missing, instruments_missing, manifest_missing, _ = self.build_frozen(
            candidate=candidate, current=current, perplexity=perplexity
        )
        with self.assertRaises(InstrumentError) as caught:
            score_frozen_drb2(ledger_missing, instruments_missing, manifest_missing)
        self.assertIn("missing historical interval: perplexity", str(caught.exception))
        for interval in (
            {"lower": -1000.0, "upper": -999.0, "level": 0.95},
            {"lower": lo, "upper": hi, "level": 0.90},
            {"lower": lo, "upper": hi, "level": 0.95, "n_resamples": 199},
            {"lower": lo, "upper": hi, "level": 0.95, "seed": 1},
            {"lower": float(f"{lo:.3f}") + 0.01, "upper": hi, "level": 0.95},
        ):
            ledger_bad, instruments_bad, manifest_bad, _ = self.build_frozen(
                candidate=candidate,
                current=current,
                perplexity=perplexity,
                intervals={"perplexity": interval},
            )
            with self.subTest(interval=interval), self.assertRaises(InstrumentError) as caught:
                score_frozen_drb2(ledger_bad, instruments_bad, manifest_bad)
            self.assertIn("interval", str(caught.exception))

        # A Perplexity-only ledger cannot fill the missing control slot.
        only = ledger_records(arms=("candidate", "perplexity"))
        only_ledger = self.write("perplexity-only-frozen.jsonl", jsonl(only))
        rubrics, scorer, rubric_digest, scorer_digest = self.write_instruments()
        calibration_path = self.write("competitor-calibration.json", json.dumps(CALIBRATION))
        competitor_instruments = {
            "tasks_and_rubrics": rubrics,
            "scorer": scorer,
            "calibration": calibration_path,
            "digests": {
                "tasks_and_rubrics": rubric_digest,
                "scorer": scorer_digest,
                "calibration": hashlib.sha256(
                    calibration_path.read_bytes()
                ).hexdigest(),
            },
            "scores": {
                "candidate": bound_score_rows(only, "candidate", uniform(50.0)),
                "perplexity": bound_score_rows(only, "perplexity", uniform(40.0)),
            },
            "intervals": {"perplexity": {"lower": 10.0, "upper": 10.0, "level": 0.95}},
        }
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb2(only_ledger, competitor_instruments, manifest)
        self.assertFalse(caught.exception.report["complete"])
        self.assertEqual(
            caught.exception.report["comparisons"]["current"]["missing"], DRB2_TASKS
        )

        # A competitor win never rescues a failing control.
        ledger_win, instruments_win, manifest_win, _ = self.build_frozen(
            candidate=uniform(40.0),
            current=uniform(50.0),
            perplexity=uniform(10.0),
            intervals={"perplexity": {"lower": 30.0, "upper": 30.0, "level": 0.95}},
        )
        report_win = score_frozen_drb2(ledger_win, instruments_win, manifest_win)
        self.assertEqual(report_win["verdict"], "failed")
        self.assertEqual(
            report_win["comparisons"]["perplexity"]["verdict"], "met"
        )
        self.assertFalse(report_win["competitor"]["used_for_comparison"])

    def test_frozen_rejects_duplicate_keys_and_keeps_refusals_safe(self):
        ledger, instruments, manifest, _ = self.build_frozen()
        rows = copy.deepcopy(instruments["scores"]["candidate"])
        rows[0]["CANARY-SCORE"] = "CANARY-SCORE"
        text = json.dumps(rows, ensure_ascii=False)
        text = text.replace(
            '"arm": "candidate"', '"arm": "current", "arm": "candidate"', 1
        )
        broken = copy.deepcopy(instruments)
        broken["scores"]["candidate"] = self.write("dup-score.json", text)
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb2(ledger, broken, manifest)
        self.assertIn("duplicate key", str(caught.exception))
        self.assertNotIn("CANARY-SCORE", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

        bad_score = self.write("bad-score.json", '{"id": 4, "CANARY-SCORE": }')
        broken = copy.deepcopy(instruments)
        broken["scores"]["candidate"] = bad_score
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb2(ledger, broken, manifest)
        self.assertNotIn("CANARY-SCORE", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

        ledger_path = Path(ledger)
        lines = ledger_path.read_text(encoding="utf-8").splitlines()
        duplicate_line = lines[0].replace(
            '"arm": "candidate"', '"arm": "current", "arm": "candidate"', 1
        )
        self.assertIn('"arm": "current", "arm": "candidate"', duplicate_line)
        duplicate_ledger = self.write(
            "dup-ledger.jsonl", duplicate_line + "\n" + "\n".join(lines[1:]) + "\n"
        )
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb2(duplicate_ledger, instruments, manifest)
        self.assertIn("duplicate key", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

    def test_cli_emits_report_and_fails_closed_without_stdout(self):
        candidate = {task: 50.0 + i for i, task in enumerate(DRB2_TASKS)}
        current = {task: 40.0 + i for i, task in enumerate(DRB2_TASKS)}
        ledger, instruments, manifest, rubrics, scorer = self.build(
            candidate=candidate, current=current
        )
        candidate_path = self.write("scores-candidate.json", json.dumps(instruments["scores"]["candidate"]))
        current_path = self.write("scores-current.json", json.dumps(instruments["scores"]["current"]))
        args = [
            sys.executable,
            str(MODULE),
            str(ledger),
            "--tasks-and-rubrics",
            str(rubrics),
            "--scorer",
            str(scorer),
            "--digest",
            f"tasks_and_rubrics={instruments['digests']['tasks_and_rubrics']}",
            "--digest",
            f"scorer={instruments['digests']['scorer']}",
            "--scores",
            f"candidate={candidate_path}",
            "--scores",
            f"current={current_path}",
        ]
        proc = subprocess.run(
            args, cwd=ROOT, text=True, capture_output=True, check=False
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        report = json.loads(proc.stdout)
        self.assertTrue(report["complete"])
        self.assertEqual(report["comparisons"]["current"]["paired"], DRB2_TASKS)
        self.assertTrue(report["qualifies"])
        self.assertNotIn("CANARY-RUBRIC", proc.stdout)
        self.assertNotIn("CANARY-RUBRIC", proc.stderr)

        failed_args = list(args)
        failed_args[failed_args.index("--scorer") + 1] = str(self.tmp / "absent-scorer.py")
        proc = subprocess.run(
            failed_args, cwd=ROOT, text=True, capture_output=True, check=False
        )
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(proc.stdout, "")
        self.assertIn("missing instrument file: scorer", proc.stderr)

        bad_interval_args = args + ["--interval", "current=5,1"]
        proc = subprocess.run(
            bad_interval_args, cwd=ROOT, text=True, capture_output=True, check=False
        )
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(proc.stdout, "")
        self.assertIn("lower exceeds upper", proc.stderr)


if __name__ == "__main__":
    unittest.main()
