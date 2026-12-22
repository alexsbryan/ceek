import hashlib
import json
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

from drb_inputs import load_frozen_tasks, load_tasks

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/drb_inputs.py"
ACCEPTANCE = ROOT / "quality/rewrite/acceptance.toml"


def _leaks_in(error, sentinels):
    """Find sentinels in an error and anything it retains."""
    leaks = []

    def scan(label, value):
        try:
            text = value if isinstance(value, str) else repr(value)
        except Exception:
            text = ""
        for sentinel in sentinels:
            if sentinel in text:
                leaks.append((label, sentinel))

    def scan_traceback(label, tb):
        while tb is not None:
            frame = tb.tb_frame
            if frame.f_code.co_filename == str(MODULE):
                for name, value in frame.f_locals.items():
                    scan(f"{label} local {name}", value)
            tb = tb.tb_next

    scan("str", str(error))
    scan("repr", repr(error))
    scan("args", error.args)
    scan("dict", getattr(error, "__dict__", {}))
    seen = set()
    current = error
    while current is not None and id(current) not in seen:
        seen.add(id(current))
        for label, attr in (("context", "__context__"), ("cause", "__cause__")):
            linked = getattr(current, attr, None)
            if linked is not None:
                scan(label, str(linked))
                scan(label, repr(linked))
                scan(label, linked.args)
                for extra in ("doc", "object"):
                    if hasattr(linked, extra):
                        scan(f"{label}.{extra}", getattr(linked, extra))
                scan_traceback(label, getattr(linked, "__traceback__", None))
        scan_traceback("traceback", getattr(current, "__traceback__", None))
        current = current.__context__ or current.__cause__
    return leaks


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

    def assert_clean_refusal(self, error, sentinels):
        self.assertIsNone(error.__context__)
        self.assertIsNone(error.__cause__)
        self.assertEqual(_leaks_in(error, sentinels), [])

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

    def test_load_frozen_tasks_binds_exact_bytes_and_returns_only_ids_and_prompts(self):
        sentinels = [
            "CANARY-TOPIC-17",
            "CANARY-TOPIC-4",
            "CANARY-REF-1",
            "CANARY-RUB-2",
        ]
        rows1 = [
            {"id": 4, "topic": "CANARY-TOPIC-4", "language": "fr", "prompt": "second"},
            {"id": 17, "topic": "CANARY-TOPIC-17", "language": "en", "prompt": "first"},
        ]
        payload1 = jsonl(rows1)
        digest1 = hashlib.sha256(payload1.encode("utf-8")).hexdigest()
        manifest1 = {"case": {"drb1": {"tasks": [17, 4], "query_sha256": digest1}}}
        path1 = self.write("query.jsonl", payload1)
        result1 = load_frozen_tasks("drb1", path1, manifest1, input_sha256=digest1)
        self.assertEqual(result1, [(17, "first"), (4, "second")])
        self.assertTrue(all(len(row) == 2 for row in result1))
        for value in sentinels:
            self.assertNotIn(value, repr(result1))

        records2 = [
            {
                "idx": 7,
                "rubric": "CANARY-RUB-2",
                "reference": "CANARY-REF-1",
                "content": {"task": "seven", "rubric": "CANARY-RUB-2"},
            },
            {"idx": 3, "content": {"task": "three"}},
        ]
        payload2 = jsonl(records2)
        digest2 = hashlib.sha256(payload2.encode("utf-8")).hexdigest()
        manifest2 = drb2_manifest([3, 7])
        path2 = self.write("tasks_and_rubrics.jsonl", payload2)
        result2 = load_frozen_tasks("drb2", path2, manifest2, input_sha256=digest2)
        self.assertEqual(result2, [(3, "three"), (7, "seven")])
        self.assertTrue(all(len(row) == 2 for row in result2))
        for value in sentinels:
            self.assertNotIn(value, repr(result2))

    def test_load_frozen_tasks_refuses_edited_drb2_task_or_unselected_rubric(self):
        sentinels = ["CANARY-REF-1", "CANARY-RUB-UNSELECTED", "CANARY-TASK-EDITED"]
        records = [
            {
                "idx": 4,
                "reference": "CANARY-REF-1",
                "content": {"task": "original task"},
            },
            {
                "idx": 200,
                "rubric": "CANARY-RUB-UNSELECTED",
                "content": {"task": "unselected"},
            },
        ]
        original = jsonl(records)
        digest = hashlib.sha256(original.encode("utf-8")).hexdigest()
        manifest = drb2_manifest([4])
        path = self.write("tasks_and_rubrics.jsonl", original)
        self.assertEqual(
            load_frozen_tasks("drb2", path, manifest, input_sha256=digest),
            [(4, "original task")],
        )

        path.write_text(original.replace("original task", "CANARY-TASK-EDITED"), encoding="utf-8")
        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb2", path, manifest, input_sha256=digest)
        self.assertIn("sha256 mismatch", str(caught.exception))
        self.assert_clean_refusal(caught.exception, sentinels)

        path.write_text(
            original.replace("CANARY-RUB-UNSELECTED", "CANARY-RUB-EDITED"),
            encoding="utf-8",
        )
        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb2", path, manifest, input_sha256=digest)
        self.assertIn("sha256 mismatch", str(caught.exception))
        self.assert_clean_refusal(caught.exception, sentinels + ["CANARY-RUB-EDITED"])

    def test_load_frozen_tasks_requires_pins_and_matching_digests(self):
        rows = [{"id": 1, "topic": "T", "language": "en", "prompt": "p"}]
        manifest, payload = drb1_manifest(rows)
        path = self.write("query.jsonl", payload)
        good = manifest["case"]["drb1"]["query_sha256"]

        with self.assertRaises(TypeError):
            load_frozen_tasks("drb1", path, manifest)
        for bad_input in (None, "", "abc", "A" * 64):
            with self.subTest(bad_input=bad_input):
                with self.assertRaises(ValueError):
                    load_frozen_tasks("drb1", path, manifest, input_sha256=bad_input)

        wrong_drb1 = {
            "case": {"drb1": {"tasks": [1], "query_sha256": "0" * 64}}
        }
        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb1", path, wrong_drb1, input_sha256=good)
        self.assertIn("sha256 mismatch", str(caught.exception))

        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb1", path, manifest, input_sha256="0" * 64)
        self.assertIn("sha256 mismatch", str(caught.exception))

        missing_query = {"case": {"drb1": {"tasks": [1]}}}
        with self.assertRaises(ValueError):
            load_frozen_tasks("drb1", path, missing_query, input_sha256=good)

        for bad_manifest in (
            {},
            {"case": {}},
            {"case": {"drb2": {}}},
            {"case": {"drb2": {"tasks": []}}},
        ):
            with self.subTest(bad_manifest=bad_manifest):
                with self.assertRaises(ValueError):
                    load_frozen_tasks("drb2", path, bad_manifest, input_sha256=good)

    def test_duplicate_keys_are_rejected_at_any_nesting_level(self):
        sentinels = ["CANARY-DUP-TOP", "CANARY-DUP-NESTED", "CANARY-DUP-DEEP"]
        base = {"id": 1, "topic": "T", "language": "en", "prompt": "safe"}
        payload = json.dumps(base)[:-1] + ', "prompt": "CANARY-DUP-TOP"}\n'
        digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
        manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
        path = self.write("dup-drb1.jsonl", payload)
        for call in (
            lambda: load_tasks("drb1", path, manifest),
            lambda: load_frozen_tasks("drb1", path, manifest, input_sha256=digest),
        ):
            with self.assertRaises(ValueError) as caught:
                call()
            self.assert_clean_refusal(caught.exception, sentinels)

        manifest2 = drb2_manifest([1])
        cases = [
            '{"idx":1,"idx":2,"content":{"task":"safe"}}\n',
            '{"idx":1,"content":{"task":"safe","task":"CANARY-DUP-NESTED"}}\n',
            '{"idx":1,"content":{"task":"safe","meta":{"k":1,"k":"CANARY-DUP-DEEP"}}}\n',
            '{"idx":2,"content":{"task":"unselected","task":"CANARY-DUP-NESTED"}}\n',
        ]
        for index, payload in enumerate(cases):
            with self.subTest(index=index):
                digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
                path = self.write(f"dup-drb2-{index}.jsonl", payload)
                for call in (
                    lambda path=path: load_tasks("drb2", path, manifest2),
                    lambda path=path, digest=digest: load_frozen_tasks(
                        "drb2", path, manifest2, input_sha256=digest
                    ),
                ):
                    with self.assertRaises(ValueError) as caught:
                        call()
                    self.assert_clean_refusal(caught.exception, sentinels)

    def test_crlf_and_raw_unicode_separators_inside_strings(self):
        separators = "a\u2028b\u2029c\u0085d"
        row = {"id": 1, "topic": "T", "language": "en", "prompt": separators}
        payload = json.dumps(row, ensure_ascii=False) + "\r\n"
        digest = hashlib.sha256(payload.encode("utf-8")).hexdigest()
        manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
        path = self.write("crlf-drb1.jsonl", payload)
        expected = [(1, separators)]
        self.assertEqual(load_tasks("drb1", path, manifest), expected)
        self.assertEqual(
            load_frozen_tasks("drb1", path, manifest, input_sha256=digest), expected
        )

        records = [
            {
                "idx": 4,
                "rubric": "unselected\u2028rubric\u2029text\u0085here",
                "content": {"task": separators},
            },
            {"idx": 2, "content": {"task": "plain\u2028task"}},
        ]
        payload2 = "\r\n".join(json.dumps(r, ensure_ascii=False) for r in records) + "\r\n"
        digest2 = hashlib.sha256(payload2.encode("utf-8")).hexdigest()
        manifest2 = drb2_manifest([2, 4])
        path2 = self.write("crlf-drb2.jsonl", payload2)
        expected2 = [(2, "plain\u2028task"), (4, separators)]
        self.assertEqual(load_tasks("drb2", path2, manifest2), expected2)
        self.assertEqual(
            load_frozen_tasks("drb2", path2, manifest2, input_sha256=digest2),
            expected2,
        )

    def test_errors_do_not_retain_raw_contents_or_context(self):
        sentinels = [
            "CANARY-REF-ERR1",
            "CANARY-RUB-ERR2",
            "CANARY-JUDGE-ERR3",
            "CANARY-COMP-ERR4",
        ]
        rows = [{"id": 1, "topic": "T", "language": "en", "prompt": "p"}]
        bad_line = jsonl(rows) + '{"id": 2, "prompt": "CANARY-RUB-ERR2"\n'
        digest = hashlib.sha256(bad_line.encode("utf-8")).hexdigest()
        manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
        path = self.write("malformed.jsonl", bad_line)
        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb1", path, manifest, input_sha256=digest)
        self.assert_clean_refusal(caught.exception, sentinels)

        bad_bytes = jsonl(rows).encode("utf-8") + b'{"id": 2, "prompt": "CANARY-REF-ERR1 \xff"}\n'
        digest = hashlib.sha256(bad_bytes).hexdigest()
        manifest = {"case": {"drb1": {"tasks": [1], "query_sha256": digest}}}
        path = self.tmp / "invalid-utf8.jsonl"
        path.write_bytes(bad_bytes)
        with self.assertRaises(ValueError) as caught:
            load_frozen_tasks("drb1", path, manifest, input_sha256=digest)
        self.assertIn("not valid UTF-8", str(caught.exception))
        self.assert_clean_refusal(caught.exception, sentinels)

        bad_records = [
            {
                "idx": 1,
                "reference": "CANARY-REF-ERR1",
                "content": {"task": "", "rubric": "CANARY-RUB-ERR2"},
                "judge": "CANARY-JUDGE-ERR3",
                "competitor": "CANARY-COMP-ERR4",
            }
        ]
        payload2 = jsonl(bad_records)
        digest2 = hashlib.sha256(payload2.encode("utf-8")).hexdigest()
        path2 = self.write("drb2-bad.jsonl", payload2)
        manifest2 = drb2_manifest([1])
        for call in (
            lambda: load_tasks("drb2", path2, manifest2),
            lambda: load_frozen_tasks("drb2", path2, manifest2, input_sha256=digest2),
        ):
            with self.assertRaises(ValueError) as caught:
                call()
            self.assert_clean_refusal(caught.exception, sentinels)


if __name__ == "__main__":
    unittest.main()
