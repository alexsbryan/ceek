import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import llama
from llama import (
    FULL_HISTORY_POPULATION,
    LlamaError,
    PINNED_REVISION,
    SHAPES,
    evaluate_query,
    extract_records,
    full_history_claim,
    load_discussions,
    load_manual,
    load_queries,
    measure,
    query_shape,
    write_case,
)
from trials import TrialError, preflight, run, verify

ROOT = Path(__file__).resolve().parents[2]
RECIPE = ROOT / "tutorial/llama/llama-cpp-findings.recipe.toml"
QUERIES = ROOT / "tutorial/llama/queries"
CEILINGS = {
    "wall_s": 60,
    "searches": 100,
    "fetches": 100,
    "rounds": 10,
    "tokens": 10000,
    "spend": 0.0,
}
SENTINEL = "PRIVATE-SENTINEL-llama-4c2f"


def _binary():
    override = os.environ.get("CEEK_LLAMA_BINARY") or os.environ.get("CEEK_RELEASE_BINARY")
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


def _manual_records(revision=PINNED_REVISION, sentinel=""):
    mark = f" {sentinel}" if sentinel else ""
    return [
        {
            "id": "llama.cpp:tools/server/README.md",
            "title": "tools/server/README.md",
            "text": (
                "# Server\n\n"
                f"`repeat_penalty`: Control the repetition of token sequences in the generated text.{mark} Default: `1.1`\n\n"
                "- `--top-p N`: nucleus sampling (default: 0.9).\n"
            ),
            "kind": "doc",
            "path": "tools/server/README.md",
            "ext": "md",
            "file_paths": ["tools/server/README.md"],
            "revision": revision,
        },
        {
            "id": "llama.cpp:tools/server/server.cpp",
            "title": "tools/server/server.cpp",
            "text": (
                "void f() {\n"
                '  json_value(data, "repeat_penalty", defaults.sampling.penalty_repeat);\n'
                '  printf("  --top-p N   nucleus sampling (default: %f)\\n", cmd_params_defaults.top_p);\n'
                "}\n"
            ),
            "kind": "code",
            "path": "tools/server/server.cpp",
            "ext": "cpp",
            "file_paths": ["tools/server/server.cpp"],
            "names": [
                "data",
                "defaults",
                "repeat_penalty",
                "penalty_repeat",
                "top_p",
                "f",
            ],
            "constants": [],
            "options": ["--top-p"],
            "routes": [],
            "programs": [],
            "revision": revision,
        },
        {
            "id": "llama.cpp:common/common.h",
            "title": "common/common.h",
            "text": (
                "struct params {\n"
                "    float penalty_repeat = 1.00f;\n"
                "    float top_p = 0.95f;\n"
                "};\n"
            ),
            "kind": "code",
            "path": "common/common.h",
            "ext": "h",
            "file_paths": ["common/common.h"],
            "names": ["params", "penalty_repeat", "top_p"],
            "constants": [],
            "options": [],
            "routes": [],
            "programs": [],
            "revision": revision,
        },
    ]


def _discussions(sentinel=""):
    title = "common : disable repeat penalties by default" + (
        f" {sentinel}" if sentinel else ""
    )
    return {
        "issues": [
            {
                "number": 101,
                "title": "repeat penalty remains at 1.1",
                "body": "The server manual still documents a non-neutral repeat penalty.",
                "url": "https://example.test/llama/issues/101",
                "state": "CLOSED",
                "createdAt": "2024-03-18T10:00:00Z",
                "closedAt": "2024-03-19T12:05:00Z",
                "author": {"login": "alice"},
                "labels": [{"name": "server"}],
                "comments": [
                    {
                        "id": "comment-1",
                        "url": "https://example.test/llama/issues/101#c1",
                        "body": "Synthetic comment body.",
                        "createdAt": "2024-03-18T11:00:00Z",
                        "author": {"login": "bob"},
                    }
                ],
            },
            {
                "number": 102,
                "title": "newest issue with no fixing pull request",
                "body": "Synthetic empty issue.",
                "url": "https://example.test/llama/issues/102",
                "state": "OPEN",
                "createdAt": "2024-03-20T10:00:00Z",
                "closedAt": None,
                "author": {"login": "alice"},
                "labels": [],
                "comments": [],
            },
            {
                "number": 103,
                "title": "synthetic issue fixed by a file change",
                "body": "Synthetic issue body.",
                "url": "https://example.test/llama/issues/103",
                "state": "CLOSED",
                "createdAt": "2024-03-20T11:00:00Z",
                "closedAt": "2024-03-21T11:00:00Z",
                "author": {"login": "carol"},
                "labels": [],
                "comments": [],
            },
            {
                "number": 104,
                "title": "synthetic issue fixed by another opener",
                "body": "Synthetic issue body.",
                "url": "https://example.test/llama/issues/104",
                "state": "CLOSED",
                "createdAt": "2024-03-20T12:00:00Z",
                "closedAt": "2024-03-22T11:00:00Z",
                "author": {"login": "dave"},
                "labels": [],
                "comments": [],
            },
        ],
        "changes": [
            {
                "number": 6127,
                "title": title,
                "body": "Synthetic pull request body that changes the default.",
                "url": "https://example.test/llama/pull/6127",
                "createdAt": "2024-03-19T09:00:00Z",
                "mergedAt": "2024-03-19T12:00:00Z",
                "baseRefName": "master",
                "author": {"login": "frank"},
                "mergeCommit": {"oid": "a" * 40},
                "closingIssuesReferences": {"nodes": [{"number": 101}]},
                "files": {
                    "nodes": [
                        {"path": "common/common.h"},
                        {"path": "tools/server/server.cpp"},
                    ]
                },
            },
            {
                "number": 500,
                "title": "synthetic file change b",
                "body": "Synthetic pull request body.",
                "url": "https://example.test/llama/pull/500",
                "createdAt": "2024-03-21T09:00:00Z",
                "mergedAt": "2024-03-21T11:00:00Z",
                "baseRefName": "master",
                "author": {"login": "erin"},
                "mergeCommit": {"oid": "b" * 40},
                "closingIssuesReferences": {"nodes": [{"number": 103}]},
                "files": {"nodes": [{"path": "src/b.c"}]},
            },
            {
                "number": 501,
                "title": "synthetic file change c",
                "body": "Synthetic pull request body.",
                "url": "https://example.test/llama/pull/501",
                "createdAt": "2024-03-22T09:00:00Z",
                "mergedAt": "2024-03-22T11:00:00Z",
                "baseRefName": "master",
                "author": {"login": "grace"},
                "mergeCommit": {"oid": "c" * 40},
                "closingIssuesReferences": {"nodes": [{"number": 104}]},
                "files": {"nodes": [{"path": "src/c.c"}]},
            },
        ],
    }


SUBJECTS = {
    "one_hop": {"issue": 101},
    "empty": {"issue": 102},
    "by_a_file": {"file": "src/b.c"},
    "files_of_an_issue": {"issue": 101},
    "openers": {"person": "alice"},
}


def _write_json(path: Path, value) -> Path:
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
    return path


def _write_jsonl(path: Path, records) -> Path:
    path.write_text(
        "".join(json.dumps(record, ensure_ascii=False) + "\n" for record in records),
        encoding="utf-8",
    )
    return path


class LlamaFixture:
    def __init__(self, root: Path, sentinel: str = ""):
        self.root = root
        self.root.mkdir(parents=True, exist_ok=True)
        self.manual = _write_jsonl(
            self.root / "manual.jsonl", _manual_records(sentinel=sentinel)
        )
        self.discussions = _write_json(
            self.root / "discussions.json", _discussions(sentinel=sentinel)
        )
        self.subjects = _write_json(self.root / "subjects.json", SUBJECTS)


def _perturbing_wrapper(
    root: Path, name: str, binary: Path, condition: str, edit: str
) -> Path:
    """Write a wrapper that edits one successful candidate JSON reply."""
    path = root / name
    path.write_text(
        f"#!{sys.executable} -I\n"
        "import json, subprocess, sys\n"
        "argv = sys.argv[1:]\n"
        f"proc = subprocess.run([{str(binary)!r}, *argv], capture_output=True)\n"
        "out = proc.stdout\n"
        f"if proc.returncode == 0 and ({condition}):\n"
        "    data = json.loads(out)\n"
        f"    {edit}\n"
        "    out = (json.dumps(data) + '\\n').encode()\n"
        "sys.stdout.buffer.write(out)\n"
        "sys.stderr.buffer.write(proc.stderr)\n"
        "sys.exit(proc.returncode)\n",
        encoding="utf-8",
    )
    path.chmod(0o755)
    return path


class LlamaTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def test_conflicting_defaults_repeat_penalty_traced_through_readme_server_source_and_pr_6127(self):
        f = LlamaFixture(self.tmp / "inputs")
        result = measure(
            self.binary,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        self.assertEqual(result["revision"], PINNED_REVISION)
        rp = result["manual"]["repeat_penalty"]
        self.assertEqual(rp["documentation"]["value"], "1.1")
        self.assertIn("repeat_penalty", rp["documentation"]["quote"])
        self.assertEqual(rp["server"]["member"], "penalty_repeat")
        self.assertIn("json_value", rp["server"]["quote"])
        self.assertEqual(rp["source"]["value"], "1.00")
        self.assertIn("penalty_repeat = 1.00f", rp["source"]["quote"])
        self.assertTrue(rp["conflict"])
        self.assertEqual(rp["change"]["number"], 6127)
        self.assertEqual(rp["change"]["mergedAt"], "2024-03-19T12:00:00Z")
        self.assertEqual(
            rp["change"]["files"], ["common/common.h", "tools/server/server.cpp"]
        )
        self.assertEqual(rp["change"]["closes"], [101])
        self.assertIn("disable repeat penalties", rp["change"]["title"])

        queries = result["manual"]["queries"]
        candidates = result["manual"]["candidates"]
        self.assertEqual(candidates["computed_by"], "candidate")
        self.assertEqual(queries["count"], 17)
        self.assertEqual(candidates["per_query"]["default-via-member"], 1)
        self.assertEqual(candidates["per_query"]["option-default-via-member"], 1)
        self.assertEqual(candidates["count"], 2)
        self.assertEqual(result["manual"]["audited_mismatches"]["status"], "absent")
        self.assertIsNone(result["manual"]["audited_mismatches"]["count"])
        self.assertGreaterEqual(result["manual"]["candidate_commands"]["reopened"], 3)

    def test_author_and_file_queries_all_five_shapes(self):
        f = LlamaFixture(self.tmp / "inputs")
        d = load_discussions(f.discussions)
        self.assertEqual(set(SHAPES), set(SUBJECTS))

        one = query_shape(d, "one_hop", {"issue": 101})
        self.assertEqual([row["number"] for row in one["rows"]], [6127])
        self.assertEqual(one["status"], "Stated")

        empty = query_shape(d, "empty", {"issue": 102})
        self.assertEqual(empty["rows"], [])
        self.assertEqual(empty["status"], "NotSearched")

        by_file = query_shape(d, "by_a_file", {"file": "src/b.c"})
        self.assertEqual([row["number"] for row in by_file["rows"]], [103])
        self.assertEqual(by_file["status"], "Stated")

        files = query_shape(d, "files_of_an_issue", {"issue": 101})
        self.assertEqual(
            [row["path"] for row in files["rows"]],
            ["common/common.h", "tools/server/server.cpp"],
        )

        openers = query_shape(d, "openers", {"person": "alice"})
        self.assertEqual([row["login"] for row in openers["rows"]], ["frank"])
        carol = query_shape(d, "openers", {"person": "carol"})
        self.assertEqual([row["login"] for row in carol["rows"]], ["erin"])
        dave = query_shape(d, "openers", {"person": "dave"})
        self.assertEqual([row["login"] for row in dave["rows"]], ["grace"])

        with self.assertRaises(LlamaError):
            query_shape(d, "unknown_shape", {"issue": 101})

        log = self.tmp / "argv.log"
        log.write_text("", encoding="utf-8")
        wrapper = self.tmp / "ceek-logged"
        wrapper.write_text(
            f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\nexec "{self.binary}" "$@"\n',
            encoding="utf-8",
        )
        wrapper.chmod(0o755)
        measured = measure(
            wrapper,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        calls = log.read_text(encoding="utf-8").splitlines()
        direct = {shape: query_shape(d, shape, SUBJECTS[shape]) for shape in SHAPES}
        for shape in SHAPES:
            entry = measured["discussions"]["shapes"][shape]
            with self.subTest(shape=shape):
                self.assertEqual(entry["computed_by"], "candidate")
                self.assertEqual(entry["rows"], direct[shape]["rows"])
                self.assertEqual(entry["subject"], direct[shape]["subject"])
                self.assertEqual(entry["status"], direct[shape]["status"])
                subject = str(next(iter(SUBJECTS[shape].values())))
                self.assertTrue(
                    any(subject in call for call in calls),
                    f"{shape} subject {subject!r} not in {calls}",
                )
        self.assertEqual(measured["manual"]["candidates"]["computed_by"], "candidate")
        self.assertEqual(measured["manual"]["candidates"]["count"], 2)
        self.assertEqual(
            measured["manual"]["candidates"]["per_query"]["default-via-member"], 1
        )
        self.assertEqual(
            measured["manual"]["candidates"]["per_query"]["option-default-via-member"],
            1,
        )
        self.assertTrue(any(" select " in f" {call} " for call in calls))

    def test_field_only_relations_invent_no_quotes(self):
        f = LlamaFixture(self.tmp / "inputs")
        d = load_discussions(f.discussions)
        for shape, subject in SUBJECTS.items():
            with self.subTest(shape=shape):
                result = query_shape(d, shape, subject)
                self.assertNotIn("quote", result)
                self.assertNotIn("citation", result)
                for row in result["rows"]:
                    self.assertFalse(
                        {"quote", "cite", "citation", "cites"} & set(row), row
                    )
                    self.assertNotIn("body", row)
                    self.assertNotIn("title", row)

        result = measure(
            self.binary,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        self.assertEqual(result["discussions"]["field_only_quote_fields"], 0)
        for shape in SHAPES:
            for row in result["discussions"]["shapes"][shape]["rows"]:
                self.assertFalse({"quote", "cite", "citation"} & set(row), row)

    def test_absent_coverage_empty_is_not_searched(self):
        f = LlamaFixture(self.tmp / "inputs")
        d = load_discussions(f.discussions)
        empty = query_shape(d, "empty", {"issue": 102})
        self.assertEqual(empty["status"], "NotSearched")
        self.assertEqual(empty["rows"], [])
        self.assertIsNone(empty["coverage"]["reader"])
        self.assertEqual(empty["coverage"]["examined"], [])
        self.assertEqual(
            empty["coverage"]["missing"],
            ["change:500", "change:501", "change:6127", "comment:comment-1", "issue:101", "issue:102", "issue:103", "issue:104"],
        )
        stated = query_shape(d, "one_hop", {"issue": 101})
        self.assertIsNone(stated["coverage"]["reader"])
        self.assertEqual(stated["coverage"]["examined"], [])

        result = measure(
            self.binary,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        coverage = result["discussions"]["field_only_coverage"]
        self.assertEqual(coverage["field"], "issue.fixes")
        self.assertEqual(coverage["status"], "NotSearched")
        self.assertIsNone(coverage["reader"])
        self.assertEqual(coverage["examined"], 0)
        self.assertEqual(coverage["missing"], 8)

    def test_missing_sealed_audit_refused_for_full_history_claim(self):
        with self.assertRaisesRegex(LlamaError, "sealed audit"):
            full_history_claim(None)

        f = LlamaFixture(self.tmp / "inputs")
        result = measure(
            self.binary,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        self.assertEqual(result["full_history"]["status"], "absent")
        self.assertFalse(result["full_history"]["claimed"])
        self.assertNotIn("exact", result["full_history"])

        sealed = self.tmp / "sealed"
        sealed.mkdir()
        questions = _write_jsonl(
            sealed / "questions.jsonl",
            [{"id": "q1", "text": "synthetic question one"}, {"id": "q2", "text": "synthetic question two"}],
        )
        key = _write_jsonl(
            sealed / "key.jsonl",
            [{"id": "q1", "answer": "synthetic answer one"}, {"id": "q2", "answer": "synthetic answer two"}],
        )
        source = sealed / "source.jsonl"
        source.write_text(
            '{"id":"d1","text":"synthetic source"}\n' * FULL_HISTORY_POPULATION,
            encoding="utf-8",
        )
        manifest = {
            "sealed": True,
            "documents": FULL_HISTORY_POPULATION,
            "questions": {"path": questions.name, "sha256": _sha256(questions)},
            "key": {"path": key.name, "sha256": _sha256(key)},
            "source": {
                "path": source.name,
                "sha256": _sha256(source),
                "documents": FULL_HISTORY_POPULATION,
            },
            "result": {"exact": 2, "total": 2},
        }
        manifest_path = _write_json(sealed / "audit.json", manifest)
        claim = full_history_claim(manifest_path)
        self.assertEqual(claim["status"], "sealed")
        self.assertEqual(claim["documents"], FULL_HISTORY_POPULATION)
        self.assertEqual(claim["exact"], 2)
        self.assertEqual(claim["total"], 2)

        bad = dict(manifest, sealed=False)
        with self.assertRaises(LlamaError):
            full_history_claim(_write_json(sealed / "not-sealed.json", bad))
        missing = dict(manifest, key={"path": "absent.jsonl", "sha256": "0" * 64})
        with self.assertRaises(LlamaError):
            full_history_claim(_write_json(sealed / "missing.json", missing))
        wrong = dict(manifest, questions={"path": questions.name, "sha256": "0" * 64})
        with self.assertRaises(LlamaError):
            full_history_claim(_write_json(sealed / "wrong.json", wrong))
        short = dict(manifest, source=dict(manifest["source"], documents=4))
        with self.assertRaises(LlamaError):
            full_history_claim(_write_json(sealed / "short.json", short))

        small_source = sealed / "small-source.jsonl"
        small_source.write_text('{"id":"d1"}\n' * 3, encoding="utf-8")
        wrong_population = dict(
            manifest,
            documents=3,
            source={
                "path": small_source.name,
                "sha256": _sha256(small_source),
                "documents": 3,
            },
        )
        with self.assertRaisesRegex(LlamaError, "population"):
            full_history_claim(
                _write_json(sealed / "wrong-population.json", wrong_population)
            )
        wrong_total = dict(manifest, result={"exact": 3, "total": 3})
        with self.assertRaisesRegex(LlamaError, "questions"):
            full_history_claim(_write_json(sealed / "wrong-total.json", wrong_total))
        one_key = _write_jsonl(sealed / "one-key.jsonl", [{"id": "q1", "answer": "one"}])
        wrong_key = dict(
            manifest,
            key={"path": one_key.name, "sha256": _sha256(one_key)},
        )
        with self.assertRaisesRegex(LlamaError, "key count"):
            full_history_claim(_write_json(sealed / "wrong-key.json", wrong_key))

    def test_runnable_case_through_trials_positive_and_rejection(self):
        f = LlamaFixture(self.tmp / "inputs", sentinel=SENTINEL)
        mismatch_audit = _write_json(
            self.tmp / "mismatches.json",
            {
                "audited": [
                    {
                        "query": "default-via-member",
                        "attributes": {"name": "repeat_penalty", "amount": "1.1"},
                    }
                ]
            },
        )
        case_dir = self.tmp / "case"
        files = write_case(
            case_dir,
            candidate_binary=self.binary,
            candidate_revision="2" * 40,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            subjects=f.subjects,
            mismatch_audit=mismatch_audit,
            ceilings=CEILINGS,
            private_sentinels=[SENTINEL],
        )
        out = self.tmp / "trial-out"
        info = preflight(
            files["candidate"],
            files["case"],
            files["assets"],
            files["grant"],
            ceilings=CEILINGS,
            output_dir=out,
        )
        self.assertTrue(info["ok"])
        self.assertEqual(info["case"], "llama")
        self.assertFalse(out.exists())

        summary = run(
            files["candidate"],
            files["case"],
            files["assets"],
            files["grant"],
            out,
            ceilings=CEILINGS,
        )
        self.assertEqual(summary["status"], "complete")
        results = summary["results"]
        rp = results["manual"]["repeat_penalty"]
        self.assertEqual(rp["documentation"]["value"], "1.1")
        self.assertEqual(rp["server"]["member"], "penalty_repeat")
        self.assertEqual(rp["source"]["value"], "1.00")
        self.assertTrue(rp["conflict"])
        self.assertEqual(rp["change"]["number"], 6127)
        self.assertEqual(results["manual"]["queries"]["count"], 17)
        self.assertEqual(results["manual"]["candidates"]["count"], 2)
        self.assertEqual(results["manual"]["audited_mismatches"]["status"], "audited")
        self.assertEqual(results["manual"]["audited_mismatches"]["count"], 1)
        self.assertEqual(results["discussions"]["field_only_coverage"]["status"], "NotSearched")
        self.assertIsNone(results["discussions"]["field_only_coverage"]["reader"])
        self.assertEqual(results["discussions"]["shapes"]["empty"]["status"], "NotSearched")
        self.assertEqual(results["discussions"]["field_only_quote_fields"], 0)
        self.assertEqual(results["full_history"]["status"], "absent")

        summary_text = (out / "summary.json").read_text(encoding="utf-8")
        self.assertNotIn(SENTINEL, summary_text)
        raw_trace = json.loads((out / "raw/trace.json").read_text(encoding="utf-8"))
        self.assertIn(SENTINEL, json.dumps(raw_trace))

        verified = verify(
            out,
            files["candidate"],
            files["case"],
            files["assets"],
            files["grant"],
            ceilings=CEILINGS,
        )
        self.assertEqual(verified["results"], summary["results"])

        with f.manual.open("a", encoding="utf-8") as handle:
            handle.write("\n")
        rejected_out = self.tmp / "rejected-out"
        with self.assertRaisesRegex(TrialError, "asset digest mismatch: manual"):
            run(
                files["candidate"],
                files["case"],
                files["assets"],
                files["grant"],
                rejected_out,
                ceilings=CEILINGS,
            )
        self.assertFalse(rejected_out.exists())

    def test_trials_keeps_llama_refusal_reason(self):
        f = LlamaFixture(self.tmp / "inputs")
        data = _discussions()
        data["changes"] = [c for c in data["changes"] if c["number"] != 6127]
        discussions = _write_json(self.tmp / "no-6127.json", data)
        files = write_case(
            self.tmp / "case",
            candidate_binary=self.binary,
            candidate_revision="2" * 40,
            manual=f.manual,
            discussions=discussions,
            recipe=RECIPE,
            queries=QUERIES,
            subjects=f.subjects,
            ceilings=CEILINGS,
        )
        out = self.tmp / "trial-out"
        with self.assertRaisesRegex(TrialError, "6127"):
            run(
                files["candidate"],
                files["case"],
                files["assets"],
                files["grant"],
                out,
                ceilings=CEILINGS,
            )
        self.assertFalse((out / "summary.json").exists())

    def test_missing_change_6127_and_missing_inputs_refused(self):
        f = LlamaFixture(self.tmp / "inputs")
        data = _discussions()
        data["changes"] = [c for c in data["changes"] if c["number"] != 6127]
        discussions = _write_json(self.tmp / "no-6127.json", data)
        with self.assertRaisesRegex(LlamaError, "6127"):
            measure(
                self.binary,
                manual=f.manual,
                discussions=discussions,
                recipe=RECIPE,
                queries=QUERIES,
                workdir=self.tmp / "work",
                shape_subjects=SUBJECTS,
            )

        with self.assertRaises(LlamaError):
            load_manual(self.tmp / "absent.jsonl")
        with self.assertRaises(LlamaError):
            load_discussions(self.tmp / "absent.json")
        with self.assertRaises(LlamaError):
            load_queries(self.tmp / "absent")

        bad_manual = _write_jsonl(
            self.tmp / "bad-manual.jsonl",
            [
                _manual_records()[0],
                dict(_manual_records()[1], revision="f" * 40),
            ],
        )
        with self.assertRaisesRegex(LlamaError, "revision"):
            load_manual(bad_manual)

    def test_audited_mismatches_are_separate_and_must_match_candidates(self):
        f = LlamaFixture(self.tmp / "inputs")
        audit = _write_json(
            self.tmp / "mismatches.json",
            {
                "audited": [
                    {
                        "query": "default-via-member",
                        "attributes": {"name": "repeat_penalty", "amount": "1.1"},
                    }
                ]
            },
        )
        result = measure(
            self.binary,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
            mismatch_audit=audit,
        )
        self.assertEqual(result["manual"]["candidates"]["count"], 2)
        audited = result["manual"]["audited_mismatches"]
        self.assertEqual(audited["status"], "audited")
        self.assertEqual(audited["count"], 1)
        self.assertEqual(audited["mismatches"][0]["query"], "default-via-member")

        wrong = _write_json(
            self.tmp / "wrong-mismatch.json",
            {
                "audited": [
                    {
                        "query": "default-via-member",
                        "attributes": {"name": "not_a_candidate", "amount": "9.9"},
                    }
                ]
            },
        )
        with self.assertRaisesRegex(LlamaError, "does not match a candidate"):
            measure(
                self.binary,
                manual=f.manual,
                discussions=f.discussions,
                recipe=RECIPE,
                queries=QUERIES,
                workdir=self.tmp / "work-wrong",
                shape_subjects=SUBJECTS,
                mismatch_audit=wrong,
            )

    def test_tracked_queries_are_seventeen_and_valid(self):
        queries = load_queries(QUERIES)
        self.assertEqual(len(queries), 17)
        self.assertEqual(
            set(queries),
            {
                "build-default-number",
                "build-default-switch",
                "default-direct-word",
                "default-direct",
                "default-via-member-word",
                "default-via-member",
                "endpoint-method",
                "endpoint-unspelled",
                "env-unspelled",
                "field-unread",
                "option-default-docs",
                "option-default-help",
                "option-default-unspelled",
                "option-default-via-member",
                "option-unspelled",
                "option-values",
                "program-unbuilt",
            },
        )
        for name, query in queries.items():
            with self.subTest(query=name):
                self.assertEqual(query["aggregate"], "none")
                self.assertEqual(evaluate_query(query, []), [])

        f = LlamaFixture(self.tmp / "inputs")
        records = extract_records(load_manual(f.manual), RECIPE)
        names = {record["type"] for record in records}
        self.assertTrue({"doc_default", "code_reads", "code_default"} <= names)

    def test_candidate_queries_logged_and_computed_by_candidate(self):
        f = LlamaFixture(self.tmp / "inputs")
        log = self.tmp / "argv.log"
        log.write_text("", encoding="utf-8")
        wrapper = self.tmp / "ceek-logged"
        wrapper.write_text(
            f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{log}"\nexec "{self.binary}" "$@"\n',
            encoding="utf-8",
        )
        wrapper.chmod(0o755)
        result = measure(
            wrapper,
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            workdir=self.tmp / "work",
            shape_subjects=SUBJECTS,
        )
        candidates = result["manual"]["candidates"]
        self.assertEqual(candidates["computed_by"], "candidate")
        self.assertEqual(candidates["count"], 2)
        queries = load_queries(QUERIES)
        self.assertEqual(set(candidates["rows"]), set(queries))
        calls = log.read_text(encoding="utf-8").splitlines()
        query_calls = [
            call
            for call in calls
            if " ask " in f" {call} " and "--query" in call
        ]
        self.assertEqual(len(query_calls), len(queries))
        for name in sorted(queries):
            with self.subTest(query=name):
                self.assertTrue(
                    any(f"{name}.json" in call for call in query_calls),
                    f"query {name} has no logged candidate command",
                )
                rows = candidates["rows"][name]
                self.assertEqual(len(rows), candidates["per_query"][name])
                for row in rows:
                    self.assertEqual(row["target_type"], queries[name]["target_type"])
                    self.assertTrue(row["citations"])

    def test_candidate_queries_follow_candidate_not_python_reading(self):
        f = LlamaFixture(self.tmp / "inputs")
        options = dict(
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            shape_subjects=SUBJECTS,
        )
        baseline = measure(
            self.binary, workdir=self.tmp / "work-baseline", **options
        )
        before = baseline["manual"]["candidates"]
        self.assertEqual(before["computed_by"], "candidate")
        original_extract = llama.extract_records
        original_evaluate = llama.evaluate_query
        llama.extract_records = lambda docs, recipe: [
            record
            for record in original_extract(docs, recipe)
            if record["type"] != "code_default"
        ]
        llama.evaluate_query = lambda query, records: []
        try:
            changed = measure(
                self.binary, workdir=self.tmp / "work-python", **options
            )
        finally:
            llama.extract_records = original_extract
            llama.evaluate_query = original_evaluate
        after = changed["manual"]["candidates"]
        self.assertEqual(after["computed_by"], "candidate")
        self.assertEqual(after["per_query"], before["per_query"])
        self.assertEqual(after["count"], before["count"])
        self.assertEqual(after["rows"], before["rows"])

        wrapper = _perturbing_wrapper(
            self.tmp,
            "ceek-ask-empty",
            self.binary,
            "'ask' in argv and '--query' in argv",
            "data['rows'] = []; data['total'] = 0",
        )
        wrong = measure(wrapper, workdir=self.tmp / "work-wrong", **options)
        candidates = wrong["manual"]["candidates"]
        self.assertEqual(candidates["computed_by"], "candidate")
        self.assertEqual(candidates["count"], 0)
        self.assertNotEqual(candidates["per_query"], before["per_query"])
        self.assertTrue(all(rows == [] for rows in candidates["rows"].values()))

    def test_shapes_depend_on_candidate_answers(self):
        f = LlamaFixture(self.tmp / "inputs")
        options = dict(
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            shape_subjects=SUBJECTS,
        )
        baseline = measure(
            self.binary, workdir=self.tmp / "work-baseline", **options
        )
        wrapper = _perturbing_wrapper(
            self.tmp,
            "ceek-fixes-empty",
            self.binary,
            "'select' in argv and 'kind=fixes' in argv",
            "data['ids'] = []; data['total'] = 0",
        )
        wrong = measure(wrapper, workdir=self.tmp / "work-wrong", **options)
        for shape in SHAPES:
            entry = wrong["discussions"]["shapes"][shape]
            with self.subTest(shape=shape):
                self.assertEqual(entry["computed_by"], "candidate")
        for shape in ("one_hop", "by_a_file", "files_of_an_issue", "openers"):
            with self.subTest(shape=shape):
                self.assertEqual(wrong["discussions"]["shapes"][shape]["rows"], [])
                self.assertEqual(
                    wrong["discussions"]["shapes"][shape]["status"], "NotSearched"
                )
                self.assertNotEqual(
                    wrong["discussions"]["shapes"][shape]["rows"],
                    baseline["discussions"]["shapes"][shape]["rows"],
                )

    def test_truncated_selection_group_and_query_pages_refused_by_name(self):
        f = LlamaFixture(self.tmp / "inputs")
        options = dict(
            manual=f.manual,
            discussions=f.discussions,
            recipe=RECIPE,
            queries=QUERIES,
            shape_subjects=SUBJECTS,
        )
        plants = [
            (
                "select",
                "'select' in argv and '1000000' in argv",
                "data['ids'] = data['ids'][:-1]",
                "select page is truncated",
            ),
            (
                "query",
                "'ask' in argv and '--query' in argv",
                "data['rows'] = data['rows'][:-1]",
                "page is truncated",
            ),
            (
                "select-direct",
                "'select' in argv and '10' in argv",
                "data['ids'] = data['ids'][:-1]",
                "select page is truncated",
            ),
            (
                "groups-direct",
                "'groups' in argv and '10' in argv",
                "data['counts'] = data['counts'][:-1]",
                "groups page is truncated",
            ),
        ]
        for name, condition, edit, pattern in plants:
            with self.subTest(page=name):
                wrapper = _perturbing_wrapper(
                    self.tmp,
                    f"ceek-truncate-{name}",
                    self.binary,
                    condition,
                    edit,
                )
                with self.assertRaisesRegex(LlamaError, pattern):
                    measure(wrapper, workdir=self.tmp / f"work-{name}", **options)
        with self.subTest(page="groups"):
            wrapper = _perturbing_wrapper(
                self.tmp,
                "ceek-truncate-groups",
                self.binary,
                "'groups' in argv",
                "data['counts'] = data['counts'][:-1]",
            )
            def command(argv, check=True):
                if argv and argv[0] == "{binary}":
                    argv = [str(wrapper), *argv[1:]]
                return llama._run(None, [str(arg) for arg in argv], check=check)

            root = llama._build_candidate_root(
                command,
                self.tmp,
                "groups-check",
                [
                    {"id": "a", "metadata": {"kind": "x"}},
                    {"id": "b", "metadata": {"kind": "y"}},
                ],
            )
            with self.assertRaisesRegex(LlamaError, "groups page is truncated"):
                root.groups({}, "kind")
        old_limit = llama._CandidateRoot.LIMIT
        llama._CandidateRoot.LIMIT = 1
        try:
            with self.assertRaisesRegex(LlamaError, "truncated"):
                measure(self.binary, workdir=self.tmp / "work-limit", **options)
        finally:
            llama._CandidateRoot.LIMIT = old_limit


if __name__ == "__main__":
    unittest.main()
