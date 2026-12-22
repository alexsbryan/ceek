import hashlib
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

from drb_inputs import load_tasks

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/drb_inputs.py"
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"


def drb1_manifest(rows, digest=None):
    payload = "\n".join(json.dumps(row, ensure_ascii=False) for row in rows) + "\n"
    if digest is None:
        digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
    return {"case": {"drb1": {"tasks": [row["id"] for row in rows], "query_sha256": digest}}}, payload


def drb2_manifest(ids):
    return {"case": {"drb2": {"tasks": list(ids)}}}


def jsonl(records):
    return "".join(json.dumps(record, ensure_ascii=False) + "\n" for record in records)


class DrbInputsTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def write(self, name, text):
        path = self.tmp / name
        path.write_text(text, encoding="utf-8")
        return path

    def test_drb1_returns_only_id_and_prompt_in_pinned_order(self):
        rows = [
            {"id": 17, "topic": "History", "language": "en", "prompt": "first synthetic prompt"},
            {"id": 4, "topic": "Law", "language": "fr", "prompt": "second\nmultiline prompt"},
        ]
        manifest, payload = drb1_manifest(rows)
        path = self.write("query.jsonl", payload)
        self.assertEqual(
            load_tasks("drb1", path, manifest),
            [(17, "first synthetic prompt"), (4, "second\nmultiline prompt")],
        )

    def test_drb1_rejects_missing_file(self):
        manifest, _ = drb1_manifest(
            [{"id": 1, "topic": "T", "language": "en", "prompt": "p"}]
        )
        with self.assertRaises(OSError):
            load_tasks("drb1", self.tmp / "absent.jsonl", manifest)

    def test_drb1_rejects_bad_digest(self):
        rows = [{"id": 1, "topic": "T", "language": "en", "prompt": "p"}]
        manifest, payload = drb1_manifest(rows)
        manifest["case"]["drb1"]["query_sha256"] = "0" * 64
        path = self.write("query.jsonl", payload)
        with self.assertRaises(ValueError):
            load_tasks("drb1", path, manifest)

    def test_drb1_rejects_malformed_pin_digest(self):
        rows = [{"id": 1, "topic": "T", "language": "en", "prompt": "p"}]
        manifest, payload = drb1_manifest(rows)
        manifest["case"]["drb1"]["query_sha256"] = "not-a-digest"
        path = self.write("query.jsonl", payload)
        with self.assertRaises(ValueError):
            load_tasks("drb1", path, manifest)

    def test_drb1_rejects_duplicate_missing_and_unpinned_ids(self):
        row = {"id": 1, "topic": "T", "language": "en", "prompt": "p"}
        cases = [
            [row, row],
            [row],
            [row, {"id": 2, "topic": "T", "language": "en", "prompt": "q"}],
        ]
        pins = [[1, 2], [1, 2], [1]]
        for records, ids in zip(cases, pins):
            with self.subTest(ids=ids, count=len(records)):
                payload = jsonl(records)
                digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
                manifest = {"case": {"drb1": {"tasks": ids, "query_sha256": digest}}}
                path = self.write("bad.jsonl", payload)
                with self.assertRaises(ValueError):
                    load_tasks("drb1", path, manifest)

    def test_drb1_rejects_empty_prompt_and_missing_fields(self):
        base = {"id": 1, "topic": "T", "language": "en", "prompt": "p"}
        for changed in [
            {**base, "prompt": ""},
            {**base, "prompt": "   \n"},
            {**base, "topic": ""},
            {**base, "language": ""},
            {**base, "id": True},
            {key: value for key, value in base.items() if key != "prompt"},
        ]:
            with self.subTest(changed=changed):
                payload = jsonl([changed])
                digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
                manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
                path = self.write("bad.jsonl", payload)
                with self.assertRaises(ValueError):
                    load_tasks("drb1", path, manifest)

    def test_drb1_sentinels_in_extra_fields_never_leak(self):
        sentinels = ["CANARY-REF-1", "CANARY-RUBRIC-2", "CANARY-JUDGE-3", "CANARY-RIVAL-4"]
        base = {"id": 1, "topic": "T", "language": "en", "prompt": "safe prompt"}
        for key, sentinel in zip(["reference", "rubric", "judge", "competitor"], sentinels):
            with self.subTest(key=key):
                payload = jsonl([{**base, key: sentinel}])
                digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
                manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
                path = self.write("leak.jsonl", payload)
                with self.assertRaises(ValueError) as caught:
                    load_tasks("drb1", path, manifest)
                for value in sentinels:
                    self.assertNotIn(value, str(caught.exception))

    def test_drb2_selects_pinned_draws_and_allows_unselected_records(self):
        records = [
            {"idx": 5, "content": {"task": "five", "rubric": "CANARY-RUBRIC"}},
            {"idx": 99, "content": {"task": "unselected canary"}},
            {"idx": 2, "content": {"task": "two"}, "reference": "CANARY-REF"},
            {"idx": 7, "content": {"task": "seven"}},
        ]
        path = self.write("tasks_and_rubrics.jsonl", jsonl(records))
        self.assertEqual(
            load_tasks("drb2", path, drb2_manifest([2, 5, 7])),
            [(2, "two"), (5, "five"), (7, "seven")],
        )

    def test_drb2_rejects_missing_file(self):
        with self.assertRaises(OSError):
            load_tasks("drb2", self.tmp / "absent.jsonl", drb2_manifest([1]))

    def test_drb2_rejects_duplicate_and_missing_selected_ids(self):
        good = [{"idx": 1, "content": {"task": "one"}}, {"idx": 2, "content": {"task": "two"}}]
        cases = [
            [good[0], good[0], good[1]],
            [good[0]],
            [good[0], {"idx": 1, "content": {"task": "again"}}],
        ]
        for records in cases:
            with self.subTest(count=len(records)):
                path = self.write("bad.jsonl", jsonl(records))
                with self.assertRaises(ValueError):
                    load_tasks("drb2", path, drb2_manifest([1, 2]))

    def test_drb2_rejects_empty_or_missing_task(self):
        for record in [
            {"idx": 1, "content": {"task": ""}},
            {"idx": 1, "content": {"task": " \t"}},
            {"idx": 1, "content": {"task": 5}},
            {"idx": 1, "content": {}},
            {"idx": 1, "content": "not an object"},
            {"idx": 1},
            {"idx": True, "content": {"task": "bool id"}},
        ]:
            with self.subTest(record=record):
                path = self.write("bad.jsonl", jsonl([record]))
                with self.assertRaises(ValueError):
                    load_tasks("drb2", path, drb2_manifest([1]))

    def test_drb2_sentinels_never_leak_in_output_or_errors(self):
        sentinels = ["CANARY-REF-1", "CANARY-RUBRIC-2", "CANARY-JUDGE-3", "CANARY-RIVAL-4"]
        records = [
            {
                "idx": 1,
                "content": {"task": "safe prompt", "rubric": sentinels[1], "judge": sentinels[2]},
                "reference": sentinels[0],
                "competitor": sentinels[3],
                "blocked": sentinels[0],
            }
        ]
        path = self.write("leak.jsonl", jsonl(records))
        result = load_tasks("drb2", path, drb2_manifest([1]))
        self.assertEqual(result, [(1, "safe prompt")])
        self.assertNotIn(sentinels[0], repr(result))
        self.assertNotIn(sentinels[1], repr(result))

        bad = [{"idx": 1, "content": {"task": "", "rubric": sentinels[1]}, "reference": sentinels[0]}]
        path = self.write("bad.jsonl", jsonl(bad))
        with self.assertRaises(ValueError) as caught:
            load_tasks("drb2", path, drb2_manifest([1]))
        for value in sentinels:
            self.assertNotIn(value, str(caught.exception))

    def test_manifest_may_be_a_toml_path_and_rejects_unknown_suite(self):
        rows = [{"id": 3, "topic": "T", "language": "en", "prompt": "p"}]
        manifest, payload = drb1_manifest(rows)
        query = self.write("query.jsonl", payload)
        pin = self.write(
            "acceptance.toml",
            '[case.drb1]\ntasks = [3]\nquery_sha256 = "%s"\n'
            % manifest["case"]["drb1"]["query_sha256"],
        )
        self.assertEqual(load_tasks("drb1", query, pin), [(3, "p")])
        with self.assertRaises(ValueError):
            load_tasks("unknown", query, manifest)

    def test_cli_reads_acceptance_pin_and_emits_only_id_and_prompt(self):
        pinned = tomllib.loads(ACCEPTANCE.read_text(encoding="utf-8"))["case"]["drb2"]["tasks"]
        records = [
            {"idx": idx, "content": {"task": f"prompt {idx}", "rubric": "CANARY-RUBRIC"}}
            for idx in reversed(pinned)
        ]
        records.append({"idx": 10_000, "content": {"task": "CANARY-UNSELECTED"}})
        path = self.write("tasks_and_rubrics.jsonl", jsonl(records))
        proc = subprocess.run(
            [sys.executable, str(MODULE), "drb2", str(path)],
            cwd=ROOT,
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        emitted = [json.loads(line) for line in proc.stdout.splitlines()]
        self.assertEqual([row["id"] for row in emitted], pinned)
        self.assertEqual(emitted, [{"id": idx, "prompt": f"prompt {idx}"} for idx in pinned])
        for sentinel in ("CANARY-RUBRIC", "CANARY-UNSELECTED"):
            self.assertNotIn(sentinel, proc.stdout)
            self.assertNotIn(sentinel, proc.stderr)

    def test_cli_rejects_missing_file_without_emitting(self):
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


if __name__ == "__main__":
    unittest.main()
