import copy
import hashlib
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

from drbone import (
    InstrumentError,
    cluster_bootstrap,
    historical_verdict,
    score_drb1,
    score_frozen_drb1,
)

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/drbone.py"
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"
PIN = tomllib.loads(ACCEPTANCE.read_text(encoding="utf-8"))["case"]
DRB1_TASKS = PIN["drb1"]["tasks"]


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


def ledger_records(input_sha256, *, arms=("candidate", "current"), outcomes=None):
    outcomes = outcomes or {}
    records = []
    for arm in arms:
        for index, task in enumerate(DRB1_TASKS):
            records.append(
                {
                    "suite": "drb1",
                    "task": task,
                    "arm": arm,
                    "run_id": f"drb1-{arm}-run",
                    "status": "final",
                    "audited": True,
                    "report_sha256": digest(f"{arm}-{task}-report"),
                    "outcome": outcomes.get((arm, task), "ok"),
                    "input_sha256": input_sha256,
                    "conditions": base_conditions(),
                    "cost": {
                        "usd": 0.1 * (index + 1) + (0.05 if arm == "candidate" else 0.0),
                        "tokens": 100 + index,
                        "searches": 2,
                        "fetches": 1,
                    },
                }
            )
    return records


def uniform_fact(supported=1, unsupported=1, unknown=0, decline=0, errors=0):
    return {
        task: {
            "supported": supported,
            "unsupported": unsupported,
            "unknown": unknown,
            "decline": decline,
            "errors": errors,
        }
        for task in DRB1_TASKS
    }


def uniform_race(value):
    return {task: value for task in DRB1_TASKS}


def race_source(value):
    if isinstance(value, dict) and "tasks" not in value and "rows" not in value and "id" not in value:
        return [{"id": task, "overall_score": value[task]} for task in DRB1_TASKS]
    return value


def fact_source(value):
    if isinstance(value, dict) and "tasks" not in value and "rows" not in value and "id" not in value:
        return [{"id": task, "counts": value[task]} for task in DRB1_TASKS]
    return value


def bound_race_rows(records, arm, values):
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
                "overall_score": values[task],
            }
        )
    return rows


def bound_fact_rows(records, arm, counts):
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
                "counts": counts[task],
            }
        )
    return rows


class DrbOneTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write(self, name, text):
        path = self.tmp / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def write_query(self, tasks=None, *, reverse=False):
        tasks = list(tasks or DRB1_TASKS)
        if reverse:
            tasks = list(reversed(tasks))
        rows = [
            {
                "id": task,
                "topic": f"topic-{task}",
                "language": "en",
                "prompt": f"synthetic prompt {task}",
            }
            for task in tasks
        ]
        payload = jsonl(rows)
        path = self.write("query.subset.jsonl", payload)
        return path, hashlib.sha256(payload.encode("utf-8")).hexdigest()

    def write_instruments(self, tasks=None):
        tasks = list(tasks or DRB1_TASKS)
        race_scorer = self.write("score_race.py", f"SUBSET_IDS = {tasks!r}\n")
        fact_scorer = self.write(
            "drb-score.py",
            "\n".join(
                [
                    "REFERENCE_PRIMARY = 0.1737",
                    "REFERENCE_SECONDARY = 0.2499",
                    "COST_PROXY = 1.45",
                    'BOOTSTRAP_SEED_STRING = "deep-research-t2b-bootstrap-2026-08-17"',
                    "BOOTSTRAP_N = 10000",
                ]
            )
            + "\n",
        )
        bars = self.write(
            "bars.json",
            json.dumps(
                {
                    "_": "synthetic bars",
                    "aiq_on_our_ruler": {
                        "subset_10_task": 55.111,
                        "task_69": 53.8638,
                        "per_task": {"56": 57.2153},
                    },
                }
            ),
        )
        return race_scorer, fact_scorer, bars

    def make_manifest(self, query_digest, *, tasks=None, history="ea3a689895203d0cac282889b833616d7293f8a8"):
        return {
            "ceek": "35b662887184968bb5b758c2eef0f07b1211f9bf",
            "history": history,
            "history_root": "research/deep-research",
            "case": {
                "drb1": {
                    "tasks": list(tasks or DRB1_TASKS),
                    "query_sha256": query_digest,
                }
            },
        }

    def build(
        self,
        *,
        race_candidate=None,
        race_current=None,
        fact_candidate=None,
        fact_current=None,
        outcomes=None,
        competitor=None,
        query_reverse=True,
    ):
        query, query_digest = self.write_query(reverse=query_reverse)
        manifest = self.make_manifest(query_digest)
        ledger = self.write("ledger.jsonl", jsonl(ledger_records(query_digest, outcomes=outcomes)))
        race_scorer, fact_scorer, bars = self.write_instruments()
        race_candidate = race_candidate or uniform_race(0.5)
        race_current = race_current or uniform_race(0.4)
        fact_candidate = fact_candidate or uniform_fact()
        fact_current = fact_current or uniform_fact()
        instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {
                "candidate": race_source(race_candidate),
                "current": race_source(race_current),
            },
            "fact": {
                "candidate": fact_source(fact_candidate),
                "current": fact_source(fact_current),
            },
        }
        if competitor is not None:
            instruments["competitor"] = {
                "label": competitor["label"],
                "race": race_source(competitor["race"]),
                "fact": fact_source(competitor["fact"]),
            }
        return ledger, instruments, manifest, query, query_digest

    def build_frozen(
        self,
        *,
        race_candidate=None,
        race_current=None,
        fact_candidate=None,
        fact_current=None,
        outcomes=None,
    ):
        query, query_digest = self.write_query(reverse=True)
        manifest = self.make_manifest(query_digest)
        records = ledger_records(query_digest, outcomes=outcomes)
        ledger = self.write("frozen-ledger.jsonl", jsonl(records))
        race_scorer, fact_scorer, bars = self.write_instruments()
        race_candidate = race_candidate or uniform_race(0.5)
        race_current = race_current or uniform_race(0.4)
        fact_candidate = fact_candidate or uniform_fact()
        fact_current = fact_current or uniform_fact()
        instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "digests": {
                name: hashlib.sha256(Path(path).read_bytes()).hexdigest()
                for name, path in (
                    ("race_scorer", race_scorer),
                    ("fact_scorer", fact_scorer),
                    ("bars", bars),
                )
            },
            "race": {
                "candidate": bound_race_rows(records, "candidate", race_candidate),
                "current": bound_race_rows(records, "current", race_current),
            },
            "fact": {
                "candidate": bound_fact_rows(records, "candidate", fact_candidate),
                "current": bound_fact_rows(records, "current", fact_current),
            },
        }
        return ledger, instruments, manifest, records

    def test_fixed_synthetic_task_rows_preserve_order_metrics_and_provenance(self):
        race_candidate = {task: 0.5 + i * 0.01 for i, task in enumerate(DRB1_TASKS)}
        race_current = {task: 0.4 + i * 0.01 for i, task in enumerate(DRB1_TASKS)}
        fact_candidate = {
            task: {
                "supported": i + 2,
                "unsupported": i % 3,
                "unknown": 1 if i == 0 else 0,
                "decline": 0,
                "errors": 0,
            }
            for i, task in enumerate(DRB1_TASKS)
        }
        fact_current = uniform_fact(2, 2, 0)
        # Deliberately reverse the rows in the score inputs.
        race_rows = [
            {"id": task, "overall_score": race_candidate[task], "reference": "CANARY-REF"}
            for task in reversed(DRB1_TASKS)
        ]
        fact_rows = {
            "tasks": [
                {
                    "id": task,
                    "counts": fact_candidate[task],
                    "rubric": "CANARY-RUBRIC",
                }
                for task in reversed(DRB1_TASKS)
            ]
        }
        ledger, instruments, manifest, query, query_digest = self.build(
            race_candidate=race_rows,
            race_current=[{"id": task, "overall_score": race_current[task]} for task in reversed(DRB1_TASKS)],
            fact_candidate=fact_rows,
            fact_current={"tasks": [{"id": task, "counts": fact_current[task]} for task in reversed(DRB1_TASKS)]},
        )
        report = score_drb1(ledger, instruments, manifest)

        self.assertTrue(report["complete"])
        self.assertEqual(report["pinned_ids"], DRB1_TASKS)
        self.assertEqual(report["provenance"]["query_sha256"], query_digest)
        self.assertEqual(report["provenance"]["history"], manifest["history"])
        self.assertEqual(report["provenance"]["race_scorer_subset_ids"], DRB1_TASKS)
        self.assertEqual(report["provenance"]["fact_scorer_constants"]["REFERENCE_PRIMARY"], 0.1737)
        self.assertEqual(report["provenance"]["fact_scorer_constants"]["BOOTSTRAP_N"], 10000)
        for name in ("query", "race_scorer", "fact_scorer", "bars"):
            expected = hashlib.sha256(Path(instruments[name]).read_bytes()).hexdigest()
            self.assertEqual(report["provenance"]["instruments"][name]["sha256"], expected)

        candidate = report["arms"]["candidate"]
        self.assertEqual([row["id"] for row in candidate["tasks"]], DRB1_TASKS)
        for row in candidate["tasks"]:
            self.assertEqual(row["race_overall"], race_candidate[row["id"]])
            self.assertEqual(row["supported"], fact_candidate[row["id"]]["supported"])
            self.assertIn("report_sha256", row)
        self.assertAlmostEqual(
            candidate["race"],
            sum(race_candidate.values()) / len(DRB1_TASKS),
        )
        supported = sum(v["supported"] for v in fact_candidate.values())
        unsupported = sum(v["unsupported"] for v in fact_candidate.values())
        self.assertAlmostEqual(candidate["citation_accuracy"], supported / (supported + unsupported))
        self.assertEqual(report["comparison"]["final_pairs"], True)
        self.assertEqual(report["comparison"]["equal_budgets"], True)
        rendered = json.dumps(report, ensure_ascii=False)
        self.assertNotIn("CANARY-REF", rendered)
        self.assertNotIn("CANARY-RUBRIC", rendered)

    def test_tie_qualifies(self):
        race = uniform_race(0.5)
        fact = uniform_fact(3, 1, 0)
        ledger, instruments, manifest, _, _ = self.build(
            race_candidate=race,
            race_current=race,
            fact_candidate=fact,
            fact_current=fact,
        )
        report = score_drb1(ledger, instruments, manifest)
        comparison = report["comparison"]
        self.assertTrue(comparison["tie"])
        self.assertTrue(comparison["qualifies"])
        for metric in comparison["metrics"].values():
            self.assertEqual(metric["delta"], 0.0)
            self.assertTrue(metric["qualifies"])

    def test_unequal_budgets_refused(self):
        query, query_digest = self.write_query()
        manifest = self.make_manifest(query_digest)
        records = ledger_records(query_digest)
        records[0]["conditions"] = base_conditions()
        records[0]["conditions"]["budgets"] = {
            **records[0]["conditions"]["budgets"],
            "searches": 13,
        }
        ledger = self.write("ledger.jsonl", jsonl(records))
        race_scorer, fact_scorer, bars = self.write_instruments()
        instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {"candidate": fact_source(uniform_fact()), "current": fact_source(uniform_fact())},
        }
        with self.assertRaises(ValueError):
            score_drb1(ledger, instruments, manifest)

    def test_wrong_task_digest_refused(self):
        query, query_digest = self.write_query()
        race_scorer, fact_scorer, bars = self.write_instruments()
        base_instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {"candidate": fact_source(uniform_fact()), "current": fact_source(uniform_fact())},
        }
        ledger = self.write("ledger.jsonl", jsonl(ledger_records(query_digest)))

        wrong_pin = self.make_manifest("0" * 64)
        with self.assertRaises(ValueError):
            score_drb1(ledger, base_instruments, wrong_pin)

        wrong_ledger = self.write(
            "wrong-ledger.jsonl", jsonl(ledger_records("d" * 64))
        )
        with self.assertRaises(ValueError):
            score_drb1(wrong_ledger, base_instruments, self.make_manifest(query_digest))

        pinned = dict(base_instruments)
        pinned["digests"] = {"fact_scorer": "f" * 64}
        with self.assertRaises(InstrumentError) as caught:
            score_drb1(ledger, pinned, self.make_manifest(query_digest))
        self.assertIn("sha256 mismatch", str(caught.exception))

    def test_draft_only_refused(self):
        query, query_digest = self.write_query()
        manifest = self.make_manifest(query_digest)
        records = ledger_records(query_digest)
        for record in records:
            record["status"] = "draft"
        ledger = self.write("draft.jsonl", jsonl(records))
        race_scorer, fact_scorer, bars = self.write_instruments()
        instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {"candidate": fact_source(uniform_fact()), "current": fact_source(uniform_fact())},
        }
        with self.assertRaises(ValueError):
            score_drb1(ledger, instruments, manifest)

    def test_unknown_claims_excluded_from_pooled_accuracy_and_counted_in_unknown_rate(self):
        fact = uniform_fact(3, 1, 0)
        fact[DRB1_TASKS[0]] = {
            "supported": 0,
            "unsupported": 0,
            "unknown": 4,
            "decline": 0,
            "errors": 0,
        }
        fact[DRB1_TASKS[1]] = {
            "supported": 2,
            "unsupported": 0,
            "unknown": 2,
            "decline": 1,
            "errors": 0,
        }
        ledger, instruments, manifest, _, _ = self.build(
            fact_candidate=fact,
            fact_current=fact,
        )
        report = score_drb1(ledger, instruments, manifest)
        arm = report["arms"]["candidate"]
        supported = sum(v["supported"] for v in fact.values())
        unsupported = sum(v["unsupported"] for v in fact.values())
        unknown = sum(v["unknown"] for v in fact.values())
        self.assertEqual(arm["unknowns"], unknown)
        self.assertAlmostEqual(arm["citation_accuracy"], supported / (supported + unsupported))
        self.assertAlmostEqual(arm["unknown_rate"], unknown / (supported + unsupported + unknown))
        self.assertEqual(arm["counts"]["unknown"], unknown)
        self.assertEqual(arm["counts"]["decline"], 1)
        self.assertAlmostEqual(arm["judged_task_coverage"], 9 / 10)
        self.assertEqual(arm["coverage"], 1.0)

    def test_weighted_pooling_differs_from_unweighted_mean(self):
        fact = {
            task: {"supported": 0, "unsupported": 0, "unknown": 0, "decline": 0, "errors": 0}
            for task in DRB1_TASKS
        }
        fact[DRB1_TASKS[0]] = {
            "supported": 9,
            "unsupported": 1,
            "unknown": 0,
            "decline": 0,
            "errors": 0,
        }
        fact[DRB1_TASKS[1]] = {
            "supported": 0,
            "unsupported": 1,
            "unknown": 0,
            "decline": 0,
            "errors": 0,
        }
        ledger, instruments, manifest, _, _ = self.build(
            fact_candidate=fact,
            fact_current=fact,
        )
        report = score_drb1(ledger, instruments, manifest)
        arm = report["arms"]["candidate"]
        self.assertAlmostEqual(arm["citation_accuracy"], 9 / 11)
        self.assertAlmostEqual(arm["paper_mean_citation_accuracy"], 0.9 / 10)
        self.assertNotAlmostEqual(arm["citation_accuracy"], arm["paper_mean_citation_accuracy"])
        self.assertIn("pooled", arm["pooling"])

    def test_missing_scorer_and_missing_instrument_named_refusal(self):
        query, query_digest = self.write_query()
        manifest = self.make_manifest(query_digest)
        ledger = self.write("ledger.jsonl", jsonl(ledger_records(query_digest)))
        race_scorer, fact_scorer, bars = self.write_instruments()
        instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {"candidate": fact_source(uniform_fact()), "current": fact_source(uniform_fact())},
        }
        for name in ("race_scorer", "fact_scorer"):
            with self.subTest(name=name):
                broken = dict(instruments)
                broken[name] = self.tmp / "absent-scorer.py"
                with self.assertRaises(InstrumentError) as caught:
                    score_drb1(ledger, broken, manifest)
                self.assertIn("missing instrument", str(caught.exception))
                self.assertIn(name, str(caught.exception))

        missing_key = dict(instruments)
        missing_key.pop("bars")
        with self.assertRaises(InstrumentError) as caught:
            score_drb1(ledger, missing_key, manifest)
        self.assertIn("missing instrument", str(caught.exception))
        self.assertIn("bars", str(caught.exception))

        missing_scores = dict(instruments)
        missing_scores["fact"] = {"candidate": fact_source(uniform_fact())}
        with self.assertRaises(InstrumentError) as caught:
            score_drb1(ledger, missing_scores, manifest)
        self.assertIn("missing score input", str(caught.exception))
        self.assertIn("fact.current", str(caught.exception))

        missing_file = dict(instruments)
        missing_file["fact"] = {
            "candidate": self.tmp / "absent-fact.json",
            "current": fact_source(uniform_fact()),
        }
        with self.assertRaises(InstrumentError) as caught:
            score_drb1(ledger, missing_file, manifest)
        self.assertIn("missing score input", str(caught.exception))

    def test_competitor_reported_separately_and_historical_references(self):
        competitor = {
            "label": "perplexity",
            "race": uniform_race(0.6),
            "fact": uniform_fact(4, 1, 0),
        }
        ledger, instruments, manifest, _, _ = self.build(competitor=competitor)
        report = score_drb1(ledger, instruments, manifest)
        self.assertEqual(report["competitor"]["label"], "perplexity")
        self.assertTrue(report["competitor"]["reported_separately"])
        self.assertFalse(report["competitor"]["used_for_comparison"])
        self.assertAlmostEqual(report["competitor"]["metrics"]["race"], 0.6)
        self.assertAlmostEqual(report["competitor"]["metrics"]["citation_accuracy"], 0.8)
        self.assertEqual(report["arms"]["current"]["race"], 0.4)
        self.assertEqual(report["references"]["primary"]["agent"], "perplexity-Research")
        self.assertAlmostEqual(report["references"]["primary"]["fabrication"], 0.1737)
        self.assertTrue(report["references"]["reported_separately"])
        self.assertEqual(
            report["historical_competitor"]["source"], "bars.json aiq_on_our_ruler"
        )
        self.assertEqual(report["historical_competitor"]["subset_10_task"], 55.111)

    def test_historical_dr_verdict_definition_and_p1_p2(self):
        self.assertEqual(historical_verdict(None, None, 0.1737), "could-not-judge")
        self.assertEqual(historical_verdict(0.10, 0.15, 0.1737), "met")
        self.assertEqual(historical_verdict(0.18, 0.25, 0.1737), "failed")
        self.assertEqual(historical_verdict(0.15, 0.20, 0.1737), "could-not-judge")

        # Candidate has zero fabrication and cheap cost; P4 supplied as met.
        ledger, instruments, manifest, _, _ = self.build(
            fact_candidate=uniform_fact(5, 0, 0),
            fact_current=uniform_fact(5, 0, 0),
        )
        report = score_drb1(ledger, instruments, manifest, p4="met")
        self.assertEqual(report["dr_verdict"]["definition"], "ship iff P4 AND P2 AND P1")
        self.assertEqual(report["dr_verdict"]["p4"]["verdict"], "met")
        self.assertEqual(report["dr_verdict"]["p2"]["verdict"], "met")
        self.assertEqual(report["dr_verdict"]["p1"]["verdict"], "met")
        self.assertEqual(report["dr_verdict"]["verdict"], "met")
        self.assertEqual(report["dr_verdict"]["p2"]["bootstrap"]["n_resamples"], 10000)
        self.assertEqual(report["dr_verdict"]["p2"]["bootstrap"]["seed"], 4234932947)

        # Default P4 is not re-measured, so the ship verdict cannot be met.
        report_default = score_drb1(ledger, instruments, manifest)
        self.assertEqual(report_default["dr_verdict"]["p4"]["verdict"], "could-not-judge")
        self.assertEqual(report_default["dr_verdict"]["verdict"], "could-not-judge")

        # High cost fails P1; all-unsupported claims fail P2.
        query, query_digest = self.write_query()
        high_cost_records = ledger_records(query_digest)
        for record in high_cost_records:
            record["cost"] = {**record["cost"], "usd": 2.0}
        high_cost_ledger = self.write("high-cost.jsonl", jsonl(high_cost_records))
        race_scorer, fact_scorer, bars = self.write_instruments()
        bad_instruments = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {
                "candidate": fact_source(uniform_fact(0, 5, 0)),
                "current": fact_source(uniform_fact(5, 0, 0)),
            },
        }
        bad = score_drb1(
            high_cost_ledger, bad_instruments, self.make_manifest(query_digest), p4="met"
        )
        self.assertEqual(bad["dr_verdict"]["p1"]["verdict"], "failed")
        self.assertEqual(bad["dr_verdict"]["p2"]["verdict"], "failed")
        self.assertEqual(bad["dr_verdict"]["verdict"], "failed")

        # All-unknown counts have no judged pairs -> P2 could-not-judge.
        unknown_only = {
            "query": query,
            "race_scorer": race_scorer,
            "fact_scorer": fact_scorer,
            "bars": bars,
            "race": {"candidate": race_source(uniform_race(0.5)), "current": race_source(uniform_race(0.5))},
            "fact": {
                "candidate": fact_source(uniform_fact(0, 0, 5)),
                "current": fact_source(uniform_fact(0, 0, 5)),
            },
        }
        ledger_unknown = self.write("unknown.jsonl", jsonl(ledger_records(query_digest)))
        unknown_report = score_drb1(
            ledger_unknown, unknown_only, self.make_manifest(query_digest), p4="met"
        )
        self.assertIsNone(unknown_report["arms"]["candidate"]["citation_accuracy"])
        self.assertEqual(unknown_report["dr_verdict"]["p2"]["verdict"], "could-not-judge")

    def test_cli_fails_closed_on_missing_scorer_without_stdout(self):
        query, query_digest = self.write_query()
        race_scorer, _, bars = self.write_instruments()
        ledger = self.write("ledger.jsonl", jsonl(ledger_records(query_digest)))
        proc = subprocess.run(
            [
                sys.executable,
                str(MODULE),
                str(ledger),
                "--query",
                str(query),
                "--race-scorer",
                str(race_scorer),
                "--fact-scorer",
                str(self.tmp / "absent-scorer.py"),
                "--bars",
                str(bars),
                "--race",
                f"candidate={self.write('race-candidate.jsonl', jsonl([{'id': t, 'overall_score': 0.5} for t in DRB1_TASKS]))}",
                "--race",
                f"current={self.write('race-current.jsonl', jsonl([{'id': t, 'overall_score': 0.5} for t in DRB1_TASKS]))}",
                "--fact",
                f"candidate={self.write('fact-candidate.json', json.dumps({'tasks': [{'id': t, 'counts': uniform_fact()[t]} for t in DRB1_TASKS]}))}",
                "--fact",
                f"current={self.write('fact-current.json', json.dumps({'tasks': [{'id': t, 'counts': uniform_fact()[t]} for t in DRB1_TASKS]}))}",
            ],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 2)
        self.assertEqual(proc.stdout, "")
        self.assertIn("missing instrument", proc.stderr)
        self.assertIn("fact_scorer", proc.stderr)

    def test_frozen_valid_control_binds_rows_and_requires_all_digests(self):
        race_candidate = {task: 0.5 + i * 0.01 for i, task in enumerate(DRB1_TASKS)}
        race_current = uniform_race(0.4)
        fact_candidate = uniform_fact(3, 1, 0)
        fact_current = uniform_fact(3, 1, 0)
        ledger, instruments, manifest, records = self.build_frozen(
            race_candidate=race_candidate,
            race_current=race_current,
            fact_candidate=fact_candidate,
            fact_current=fact_current,
        )
        report = score_frozen_drb1(ledger, instruments, manifest)
        self.assertTrue(report["complete"])
        self.assertEqual(report["pinned_ids"], DRB1_TASKS)
        self.assertTrue(report["comparison"]["qualifies"])
        self.assertEqual(report["comparison"]["metrics"]["race"]["qualifies"], True)
        ledger_by = {(record["arm"], record["task"]): record for record in records}
        for arm in ("candidate", "current"):
            for row in report["arms"][arm]["tasks"]:
                bound = ledger_by[(arm, row["id"])]
                self.assertEqual(row["report_sha256"], bound["report_sha256"])
                self.assertEqual(row["run_id"], bound["run_id"])
                self.assertEqual(row["arm"], arm)

        # The old rehearsal API still accepts unbound rows without digests.
        rehearsal = {
            "query": instruments["query"],
            "race_scorer": instruments["race_scorer"],
            "fact_scorer": instruments["fact_scorer"],
            "bars": instruments["bars"],
            "race": {
                "candidate": race_source(race_candidate),
                "current": race_source(race_current),
            },
            "fact": {
                "candidate": fact_source(fact_candidate),
                "current": fact_source(fact_current),
            },
        }
        old_report = score_drb1(ledger, rehearsal, manifest)
        self.assertEqual(
            old_report["comparison"]["metrics"], report["comparison"]["metrics"]
        )

        # Descriptor digests are an accepted pinned shape.
        descriptors = {
            "query": instruments["query"],
            "race_scorer": {
                "path": instruments["race_scorer"],
                "sha256": instruments["digests"]["race_scorer"],
            },
            "fact_scorer": {
                "path": instruments["fact_scorer"],
                "sha256": instruments["digests"]["fact_scorer"],
            },
            "bars": {
                "path": instruments["bars"],
                "sha256": instruments["digests"]["bars"],
            },
            "race": instruments["race"],
            "fact": instruments["fact"],
        }
        self.assertTrue(
            score_frozen_drb1(ledger, descriptors, manifest)["comparison"]["qualifies"]
        )

        # Each scorer and bars needs an independently pinned digest.
        for name in ("race_scorer", "fact_scorer", "bars"):
            with self.subTest(missing_digest=name):
                broken = copy.deepcopy(instruments)
                del broken["digests"][name]
                with self.assertRaises(InstrumentError) as caught:
                    score_frozen_drb1(ledger, broken, manifest)
                self.assertIn(name, str(caught.exception))
                self.assertIn("sha256", str(caught.exception))
        no_digests = copy.deepcopy(instruments)
        del no_digests["digests"]
        with self.assertRaises(InstrumentError):
            score_frozen_drb1(ledger, no_digests, manifest)

        # The registered query digest is still enforced.
        with self.assertRaises(ValueError):
            score_frozen_drb1(ledger, instruments, self.make_manifest("0" * 64))

    def test_frozen_rejects_swapped_or_unbound_scores_for_both_metrics(self):
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=uniform_race(0.4),
            race_current=uniform_race(0.5),
        )
        self.assertFalse(
            score_frozen_drb1(ledger, instruments, manifest)["comparison"]["qualifies"]
        )
        for metric in ("race", "fact"):
            with self.subTest(swapped=metric):
                swapped = copy.deepcopy(instruments)
                swapped[metric]["candidate"], swapped[metric]["current"] = (
                    swapped[metric]["current"],
                    swapped[metric]["candidate"],
                )
                with self.assertRaises(ValueError):
                    score_frozen_drb1(ledger, swapped, manifest)
            for field in ("arm", "run_id", "report_sha256"):
                with self.subTest(metric=metric, missing=field):
                    broken = copy.deepcopy(instruments)
                    broken[metric]["candidate"][0].pop(field)
                    with self.assertRaises(ValueError):
                        score_frozen_drb1(ledger, broken, manifest)
            with self.subTest(metric=metric, wrong_task_digest=True):
                broken = copy.deepcopy(instruments)
                rows = broken[metric]["candidate"]
                rows[0]["report_sha256"], rows[1]["report_sha256"] = (
                    rows[1]["report_sha256"],
                    rows[0]["report_sha256"],
                )
                with self.assertRaises(ValueError):
                    score_frozen_drb1(ledger, broken, manifest)
            with self.subTest(metric=metric, relabelled_swap=True):
                broken = copy.deepcopy(instruments)
                for cand_row, curr_row in zip(
                    broken[metric]["candidate"], broken[metric]["current"]
                ):
                    for key, value in curr_row.items():
                        if key != "arm":
                            cand_row[key] = value
                    cand_row["arm"] = "candidate"
                with self.assertRaises(ValueError):
                    score_frozen_drb1(ledger, broken, manifest)

    def test_frozen_rejects_stale_run_bindings(self):
        ledger, instruments, manifest, records = self.build_frozen()
        self.assertTrue(
            score_frozen_drb1(ledger, instruments, manifest)["comparison"]["qualifies"]
        )
        for field, value in (
            ("run_id", "drb1-candidate-new-run"),
            ("report_sha256", digest("new-report")),
        ):
            with self.subTest(stale=field):
                stale = copy.deepcopy(records)
                for record in stale:
                    if record["arm"] == "candidate" and record["task"] == DRB1_TASKS[0]:
                        record[field] = value
                stale_ledger = self.write(f"stale-{field}.jsonl", jsonl(stale))
                with self.assertRaises(ValueError):
                    score_frozen_drb1(stale_ledger, instruments, manifest)
        draft = [dict(record, status="draft") for record in records]
        draft_ledger = self.write("draft-frozen.jsonl", jsonl(draft))
        with self.assertRaises(ValueError):
            score_frozen_drb1(draft_ledger, instruments, manifest)

    def test_frozen_refuses_changed_fact_scorer_or_bars_after_pinning(self):
        ledger, instruments, manifest, _ = self.build_frozen()
        self.assertTrue(
            score_frozen_drb1(ledger, instruments, manifest)["comparison"]["qualifies"]
        )
        fact_path = Path(instruments["fact_scorer"])
        bars_path = Path(instruments["bars"])
        original_fact = fact_path.read_text(encoding="utf-8")
        original_bars = bars_path.read_text(encoding="utf-8")
        try:
            fact_path.write_text(
                original_fact.replace("COST_PROXY = 1.45", "COST_PROXY = 0.01")
                + "# CANARY-COST\n",
                encoding="utf-8",
            )
            with self.assertRaises(InstrumentError) as caught:
                score_frozen_drb1(ledger, instruments, manifest)
            self.assertIn("fact_scorer", str(caught.exception))
            self.assertIn("sha256 mismatch", str(caught.exception))
            self.assertNotIn("CANARY-COST", str(caught.exception))
            fact_path.write_text(original_fact, encoding="utf-8")

            bars_path.write_text(
                original_bars.replace("55.111", "1.0") + "\n", encoding="utf-8"
            )
            with self.assertRaises(InstrumentError) as caught:
                score_frozen_drb1(ledger, instruments, manifest)
            self.assertIn("bars", str(caught.exception))
            self.assertIn("sha256 mismatch", str(caught.exception))
        finally:
            fact_path.write_text(original_fact, encoding="utf-8")
            bars_path.write_text(original_bars, encoding="utf-8")
        self.assertTrue(
            score_frozen_drb1(ledger, instruments, manifest)["comparison"]["qualifies"]
        )

    def test_frozen_independently_worsens_each_metric_and_ties_pass(self):
        race = uniform_race(0.5)
        fact = uniform_fact(3, 1, 1)
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=race,
            race_current=race,
            fact_candidate=fact,
            fact_current=copy.deepcopy(fact),
        )
        comparison = score_frozen_drb1(ledger, instruments, manifest)["comparison"]
        self.assertTrue(comparison["tie"])
        self.assertTrue(comparison["qualifies"])
        self.assertEqual(
            sorted(comparison["metrics"]),
            ["citation_accuracy", "coverage", "race", "unknown_rate"],
        )
        for metric in comparison["metrics"].values():
            self.assertEqual(metric["delta"], 0.0)
            self.assertTrue(metric["qualifies"])

        # Worsen RACE alone.
        race_candidate = uniform_race(0.5)
        race_candidate[DRB1_TASKS[9]] = 0.5 - 1e-12
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=race_candidate,
            race_current=uniform_race(0.5),
            fact_candidate=uniform_fact(3, 1, 1),
            fact_current=uniform_fact(3, 1, 1),
        )
        comparison = score_frozen_drb1(ledger, instruments, manifest)["comparison"]
        self.assertEqual(
            {name: metric["qualifies"] for name, metric in comparison["metrics"].items()},
            {"race": False, "citation_accuracy": True, "coverage": True, "unknown_rate": True},
        )
        self.assertFalse(comparison["qualifies"])

        # Worsen citation accuracy alone.
        fact_current = uniform_fact(3, 1, 0)
        fact_candidate = copy.deepcopy(fact_current)
        fact_candidate[DRB1_TASKS[4]]["unsupported"] = 2
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=uniform_race(0.5),
            race_current=uniform_race(0.5),
            fact_candidate=fact_candidate,
            fact_current=fact_current,
        )
        comparison = score_frozen_drb1(ledger, instruments, manifest)["comparison"]
        self.assertEqual(
            {name: metric["qualifies"] for name, metric in comparison["metrics"].items()},
            {"race": True, "citation_accuracy": False, "coverage": True, "unknown_rate": True},
        )
        self.assertFalse(comparison["qualifies"])

        # Worsen coverage alone.
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=uniform_race(0.5),
            race_current=uniform_race(0.5),
            fact_candidate=uniform_fact(3, 1, 0),
            fact_current=uniform_fact(3, 1, 0),
            outcomes={("candidate", DRB1_TASKS[3]): "blocked"},
        )
        comparison = score_frozen_drb1(ledger, instruments, manifest)["comparison"]
        self.assertEqual(
            {name: metric["qualifies"] for name, metric in comparison["metrics"].items()},
            {"race": True, "citation_accuracy": True, "coverage": False, "unknown_rate": True},
        )
        self.assertFalse(comparison["qualifies"])

        # Worsen unknown rate alone.
        fact_current = uniform_fact(3, 1, 1)
        fact_candidate = copy.deepcopy(fact_current)
        fact_candidate[DRB1_TASKS[0]]["unknown"] = 2
        ledger, instruments, manifest, _ = self.build_frozen(
            race_candidate=uniform_race(0.5),
            race_current=uniform_race(0.5),
            fact_candidate=fact_candidate,
            fact_current=fact_current,
        )
        comparison = score_frozen_drb1(ledger, instruments, manifest)["comparison"]
        self.assertEqual(
            {name: metric["qualifies"] for name, metric in comparison["metrics"].items()},
            {"race": True, "citation_accuracy": True, "coverage": True, "unknown_rate": False},
        )
        self.assertFalse(comparison["qualifies"])

    def test_frozen_refuses_duplicate_keys_and_keeps_errors_safe(self):
        ledger, instruments, manifest, records = self.build_frozen()
        rows = copy.deepcopy(instruments["race"]["candidate"])
        rows[0]["CANARY-SCORE"] = "CANARY-SCORE"
        text = json.dumps(rows, ensure_ascii=False)
        text = text.replace(
            '"arm": "candidate"', '"arm": "current", "arm": "candidate"', 1
        )
        broken = copy.deepcopy(instruments)
        broken["race"]["candidate"] = self.write("dup-race.json", text)
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb1(ledger, broken, manifest)
        self.assertIn("duplicate key", str(caught.exception))
        self.assertNotIn("CANARY-SCORE", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

        bad_score = self.write(
            "bad-race.json", '{"id": 56, "CANARY-SCORE": }'
        )
        broken = copy.deepcopy(instruments)
        broken["race"]["candidate"] = bad_score
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb1(ledger, broken, manifest)
        self.assertNotIn("CANARY-SCORE", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)

        lines = ledger.read_text(encoding="utf-8").splitlines()
        first = lines[0].replace(
            '"arm": "candidate"', '"arm": "current", "arm": "candidate"', 1
        )
        dup_ledger = self.write(
            "dup-ledger.jsonl", "\n".join([first] + lines[1:]) + "\n"
        )
        with self.assertRaises(ValueError) as caught:
            score_frozen_drb1(dup_ledger, instruments, manifest)
        self.assertIn("duplicate key", str(caught.exception))
        self.assertIsNone(caught.exception.__context__)


if __name__ == "__main__":
    unittest.main()
