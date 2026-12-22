import unittest

from progress import case_result, delivery, ratio, program


class ProgressTests(unittest.TestCase):
    def setUp(self):
        self.rows = {
            "draft": {"state": "leased"},
            "REVIEW-x": {"state": "landed", "commit": "abc1234"},
        }

    def test_only_landed_rows_earn_credit(self):
        plan = {"A": ["draft"], "B": ["REVIEW-x"]}
        for state in ["leased", "held", "ready", "pending", "gap"]:
            self.rows["draft"]["state"] = state
            result = delivery(plan, self.rows)
            self.assertEqual(result["total"], ratio(1, 2))
            self.assertEqual(result["milestones"]["A"]["percent"], 0)
            self.assertEqual(result["milestones"]["B"]["percent"], 100)

    def test_omitted_repeated_unknown_and_empty_scopes_are_errors(self):
        for groups in [
            [],
            [["draft"]],
            [["draft", "REVIEW-x", "extra"]],
            [["draft"], ["draft", "REVIEW-x"]],
            [list(self.rows), []],
        ]:
            with self.subTest(groups=groups), self.assertRaises(ValueError):
                delivery(dict(enumerate(groups)), self.rows)

    def test_missing_or_incomplete_proofs_do_not_pass(self):
        proof = dict(
            review="REVIEW-x",
            revision="a" * 40,
            command="cargo test",
            positive="observed",
            negative="refused",
            verdict="passed",
        )
        self.assertEqual(case_result(proof, self.rows), "passed")
        for verdict in ["failed", "never ran", "could not judge"]:
            self.assertEqual(case_result(dict(proof, verdict=verdict), self.rows), verdict)
        for change in [
            dict(review="draft"),
            dict(revision="HEAD"),
            dict(negative=""),
            dict(positive=" "),
            dict(command=""),
            dict(verdict="probably"),
        ]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                case_result(dict(proof, **change), self.rows)
        self.rows["REVIEW-x"]["state"] = "leased"
        with self.assertRaises(ValueError):
            case_result(proof, self.rows)


class ProgramTests(unittest.TestCase):
    def setUp(self):
        import tomllib
        from pathlib import Path

        self.registry = tomllib.loads(Path(__file__).with_name("acceptance.toml").read_text())
        self.rows = {"REVIEW-check": {"state": "landed", "commit": "d" * 40}}
        self.proof = dict(
            review="REVIEW-check",
            revision="a" * 40,
            verdict="passed",
            command="reproduce",
            positive="observed",
            negative="refused",
        )
        self.proofs = {k: self.proof.copy() for k in [*self.registry["case"], "architecture", "release"]}
        for name, metrics in [
            ("drb1", dict(race=46, citation_accuracy=0.85, coverage=0.98, unknown_rate=0.02)),
            ("drb2", dict(total_score=55, blocked_rate=0.01)),
        ]:
            self.proofs[name].update(
                control=self.registry["ceek"],
                tasks=self.registry["case"][name]["tasks"],
                equal_budgets=True,
                final_pairs=True,
                valid_judge=True,
                current=metrics,
                candidate=metrics.copy(),
            )
        self.proofs["drb1"]["query_sha256"] = self.registry["case"]["drb1"]["query_sha256"]
        self.proofs["drb2"]["competitor_reported"] = True

    def test_ties_pass_only_on_one_complete_candidate(self):
        empty = program(self.registry, {}, self.rows)["unassessed"]
        self.assertEqual((empty["completed"], empty["cases"]["reader"]), (0, "no receipt"))
        all_passed = program(self.registry, self.proofs, self.rows)["a" * 40]
        self.assertEqual((all_passed["total"], all_passed["done"]), (17, True))
        self.proofs["release"]["revision"] = "b" * 40
        split = program(self.registry, self.proofs, self.rows)
        self.assertEqual([s["completed"] for s in split.values()], [16, 1])
        self.assertFalse(any(s["done"] for s in split.values()))

    def test_bad_comparison_cannot_be_claimed_as_passed(self):
        for name, change in [
            ("drb1", dict(tasks=[69])),
            ("drb2", dict(valid_judge=False)),
            ("drb1", dict(query_sha256="wrong")),
            ("drb1", dict(control="HEAD")),
            ("drb2", dict(equal_budgets=False)),
            ("drb2", dict(final_pairs=False)),
            ("drb2", dict(competitor_reported=False)),
        ]:
            with self.subTest(name=name, change=change), self.assertRaises(ValueError):
                program(self.registry, {name: dict(self.proofs[name], **change)}, self.rows)
        for name in ("drb1", "drb2"):
            for metric in self.proofs[name]["current"]:
                for value in (float("nan"), 0.99 if metric.endswith("_rate") else 0):
                    proof = self.proofs[name].copy()
                    proof["candidate"] = {**proof["current"], metric: value}
                    with self.subTest(metric=metric, value=value), self.assertRaises(ValueError):
                        program(self.registry, {name: proof}, self.rows)

    def test_a_smaller_registry_must_fail(self):
        registry = dict(self.registry, case={"falkirk": self.registry["case"]["falkirk"]})
        with self.assertRaises(ValueError):
            program(registry, {}, self.rows)


class SnapshotTests(unittest.TestCase):
    def test_scope_and_proofs_are_read_at_the_live_tip(self):
        from pathlib import Path
        from unittest.mock import patch
        import progress

        root = Path(__file__).resolve().parents[2]
        files = {
            name: (root / "quality/rewrite" / name).read_bytes()
            for name in ["acceptance.toml", "milestones.toml", "DONE.md"]
        }
        import tomllib

        ids = sum(tomllib.loads(files["milestones.toml"].decode())["milestones"].values(), [])
        rows = [{"row": name, "state": "pending"} for name in ids]
        queue = {"at": "d" * 40, "rows": rows}
        review = next(r for r in rows if r["row"] == "REVIEW-spikes")
        review.update(state="landed", commit="b" * 12)
        receipt = (
            b'review="REVIEW-spikes"\nverdict="passed"\nrevision="'
            + b"a" * 40
            + b'"\ncommand="test"\npositive="observed"\nnegative="refused"\n'
        )
        files["proofs/falkirk.toml"] = receipt

        def read(*args):
            if args[0] == "ls-tree":
                return b"quality/rewrite/proofs/falkirk.toml\n"
            if args[0] == "merge-base":
                return b""
            rev, path = args[1].split(":", 1)
            if rev == "b" * 12 and path.endswith("falkirk.toml"):
                return receipt
            return files[path.removeprefix("quality/rewrite/")]

        with patch.object(progress, "git", side_effect=read):
            report = progress.snapshot(queue)
            self.assertEqual(report["program"]["a" * 40]["completed"], 1)
            self.assertEqual(report["delivery"]["total"], ratio(1, len(rows)))
            for key in files.keys() - {"milestones.toml"}:
                with self.subTest(key=key), patch.dict(files, {key: files[key] + b"\n"}):
                    with self.assertRaises(ValueError):
                        progress.snapshot(queue)
