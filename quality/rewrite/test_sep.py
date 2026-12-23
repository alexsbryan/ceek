"""Synthetic evaluation of the SEP replay and fresh extraction scenario.

The frozen reading is built from the tracked Chinese Room tour only inside this
evaluation file.  Expected counts, holders, tokens and sentences live here, not
in ``sep.py``.  Fresh extraction uses separate unseen synthetic text.
"""

import hashlib
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from sep import (
    FROZEN_FORMAT,
    SepError,
    extract_fresh,
    replay_frozen,
    run_case,
)
from trials import TrialError, preflight, run as run_trial, verify as verify_trial

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "quality/rewrite/sep.py"
TOUR = ROOT / "tutorial/sep/tour/chinese-room.tsv"
REVISION = "a" * 40
EXPECTED_COUNTS = {"claims": 178002, "entries": 1769, "regions": 21, "rejections": 3064}
EXPECTED_SENTENCES = 9
EXPECTED_CITATIONS = 12
CANARY = "PRIVATE-CANARY-SEP-7f3a"


def _binary():
    override = os.environ.get("CEEK_SEP_BINARY")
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


def _write_json(path: Path, value) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )


def _parse_tour(path: Path) -> list[dict]:
    sentences = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        sentence, raw_citations = line.split("\t", 1)
        citations = []
        for raw in raw_citations.split("|"):
            holder, _, token = raw.strip().partition(":")
            citations.append({"holder": holder, "token": token})
        sentences.append({"text": sentence, "citations": citations})
    return sentences


def _small_frozen(tmp: Path, tour_path: Path = TOUR) -> dict:
    sentences = _parse_tour(tour_path)
    entries = [
        {"id": "e-chinese-room", "title": "Chinese room argument", "region": "r-main"},
        {"id": "e-critics", "title": "Critics of the Chinese room", "region": "r-main"},
    ]
    regions = [{"id": "r-main", "name": "Searle · Dennett", "entries": [e["id"] for e in entries]}]
    claims = []
    seen = set()
    for sentence in sentences:
        for cite in sentence["citations"]:
            marker = (cite["holder"], cite["token"])
            if marker in seen:
                continue
            seen.add(marker)
            index = len(claims) + 1
            claims.append(
                {
                    "id": f"c{index:04d}",
                    "entry": entries[index % len(entries)]["id"],
                    "holder": cite["holder"],
                    "stance": "holds",
                    "quote": f"{cite['token']} synthetic continuation {index}.",
                }
            )
    rejections = []
    if len(claims) >= 2:
        rejections.append({"id": "x0001", "from": claims[0]["id"], "to": claims[1]["id"]})
    frozen = {
        "format": FROZEN_FORMAT,
        "corpus": "sep-synthetic",
        "entries": entries,
        "regions": regions,
        "claims": claims,
        "rejections": rejections,
    }
    path = tmp / "frozen.json"
    _write_json(path, frozen)
    return {"path": path, "value": frozen, "sentences": sentences}


def _fresh_recipe(corpus: str = "sep-fresh-synthetic") -> dict:
    return {
        "corpus": corpus,
        "scope": "Synthetic unseen SEP-like extraction",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.placeholder": "Many"}},
        "types": [
            {
                "name": "view",
                "kind": "claim",
                "attributes": [
                    {"name": "holder", "type": "ref", "of": "person"},
                    {"name": "stance", "type": "text"},
                    {"name": "claim", "type": "text"},
                ],
                "rules": [
                    {
                        "id": "view-sentence",
                        "pattern": (
                            "(?<holder>[A-Z][a-z]+(?: [A-Z][a-z]+)?) "
                            "(?<stance>holds|rejects) that (?<claim>[^.]+)\\."
                        ),
                        "documents": {"kind": ["unseen"]},
                    }
                ],
            },
            {
                "name": "person",
                "kind": "entity",
                "attributes": [{"name": "spelling", "type": "text"}],
                "identity": ["spelling"],
                "source": {
                    "metadata": ["names"],
                    "attributes": {"spelling": "value"},
                },
            },
        ],
    }


def _fresh_fixture(tmp: Path, names=("Ada Example", "Bo Example"), canary=False) -> dict:
    content = "Ada Example holds that a new unseen view is true. Bo Example rejects that another unseen view holds."
    if canary:
        content = content.replace("true.", f"true {CANARY}.")
    tmp.mkdir(parents=True, exist_ok=True)
    source = tmp / "unseen.jsonl"
    source.write_text(
        json.dumps(
            {
                "id": "unseen-1",
                "content": content,
                "url": "https://example.test/unseen/1",
                "kind": "unseen",
                "names": list(names),
            },
            ensure_ascii=False,
            sort_keys=True,
        )
        + "\n",
        encoding="utf-8",
    )
    recipe = tmp / "fresh-recipe.json"
    _write_json(recipe, _fresh_recipe())
    return {"source": source, "recipe": recipe, "content": content}


def _large_frozen(tmp: Path) -> Path:
    counts = EXPECTED_COUNTS
    entries = [
        {
            "id": f"e{number:04d}",
            "title": f"Entry {number}",
            "region": f"r{((number - 1) % counts['regions']) + 1:04d}",
        }
        for number in range(1, counts["entries"] + 1)
    ]
    regions = [
        {"id": f"r{number:04d}", "name": f"Region {number}"}
        for number in range(1, counts["regions"] + 1)
    ]
    claims = [
        {
            "id": f"c{number:06d}",
            "entry": f"e{((number - 1) % counts['entries']) + 1:04d}",
            "holder": f"H{((number - 1) % 19953) + 1:05d}",
            "stance": "holds",
            "quote": f"Claim {number:06d} text.",
        }
        for number in range(1, counts["claims"] + 1)
    ]
    rejections = [
        {
            "id": f"x{number:04d}",
            "from": f"c{number:06d}",
            "to": f"c{number + 1:06d}",
        }
        for number in range(1, counts["rejections"] + 1)
    ]
    frozen = {
        "format": FROZEN_FORMAT,
        "corpus": "sep-large-synthetic",
        "entries": entries,
        "regions": regions,
        "claims": claims,
        "rejections": rejections,
    }
    path = tmp / "large-frozen.json"
    _write_json(path, frozen)
    return path


def _wrapper(tmp: Path, name: str, body: str) -> Path:
    path = tmp / name
    path.write_text(f"#!{sys.executable}\n{body}", encoding="utf-8")
    path.chmod(0o755)
    return path


def _modified_tour(tmp: Path, mutate) -> Path:
    lines = TOUR.read_text(encoding="utf-8").splitlines()
    changed = []
    applied = False
    for line in lines:
        if not applied and line.strip() and not line.startswith("#"):
            changed.append(mutate(line))
            applied = True
        else:
            changed.append(line)
    path = tmp / "modified-tour.tsv"
    path.write_text("\n".join(changed) + "\n", encoding="utf-8")
    return path


class SepWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        cls._tmp = tempfile.TemporaryDirectory(prefix="sep-")
        cls.addClassCleanup(cls._tmp.cleanup)
        cls.tmp = Path(cls._tmp.name)
        cls.frozen = _small_frozen(cls.tmp / "small")
        cls.fresh = _fresh_fixture(cls.tmp / "fresh")
        cls.obs = run_case(
            cls.binary,
            frozen=cls.frozen["path"],
            tour=TOUR,
            fresh_source=cls.fresh["source"],
            fresh_recipe=cls.fresh["recipe"],
            work=cls.tmp / "scenario-work",
            detailed=True,
        )

    def test_frozen_reading_exposes_registered_counts(self):
        with tempfile.TemporaryDirectory(prefix="sep-large-") as temporary:
            tmp = Path(temporary)
            frozen = _large_frozen(tmp)
            work = tmp / "never-work"
            obs = replay_frozen(
                self.binary,
                frozen=frozen,
                work=work,
                detailed=True,
            )
            self.assertEqual(obs["counts"], EXPECTED_COUNTS)
            self.assertIsNone(obs["candidate_counts"])
            self.assertTrue(obs["ok"])
            self.assertFalse(work.exists())

    def test_chinese_room_tour_traces_all_nine_sentences_via_claims_view(self):
        frozen = self.obs["frozen"]
        self.assertTrue(frozen["counts_match"])
        self.assertEqual(
            frozen["counts"],
            {
                "claims": len(self.frozen["value"]["claims"]),
                "entries": len(self.frozen["value"]["entries"]),
                "regions": len(self.frozen["value"]["regions"]),
                "rejections": len(self.frozen["value"]["rejections"]),
            },
        )
        self.assertEqual(frozen["candidate_counts"], frozen["counts"])
        tour = frozen["tour"]
        self.assertEqual(tour["status"], "traced")
        self.assertTrue(tour["ok"])
        self.assertEqual(tour["faults"], [])
        self.assertEqual(tour["sentences"], EXPECTED_SENTENCES)
        self.assertEqual(tour["citations"], EXPECTED_CITATIONS)
        self.assertEqual(tour["resolved"], EXPECTED_CITATIONS)
        self.assertEqual(len(tour["rows"]), EXPECTED_SENTENCES)
        expected = self.frozen["sentences"]
        for row, sentence in zip(tour["rows"], expected):
            self.assertEqual(row["text"], sentence["text"])
            self.assertEqual(len(row["citations"]), len(sentence["citations"]))
            for traced, cite in zip(row["citations"], sentence["citations"]):
                self.assertTrue(traced["resolved"])
                self.assertEqual(traced["holder"], cite["holder"])
                self.assertEqual(traced["token"], cite["token"])
                self.assertEqual(traced["claim_holder"], cite["holder"])
                self.assertEqual(traced["claim_value"], traced["quote"].split("\t", 1)[0])
                self.assertEqual(traced["reopened_quote"], traced["quote"])
                self.assertEqual(traced["citation"]["at"], frozen["pin"])
                self.assertTrue(traced["quote"].startswith(cite["token"]))

    def test_fresh_unseen_text_is_extracted_separately(self):
        fresh = self.obs["fresh"]
        self.assertTrue(fresh["ok"])
        self.assertEqual(fresh["total"], 2)
        self.assertEqual(fresh["returned"], 2)
        self.assertEqual(fresh["relations"], [
            {"attribute": "holder", "other_type": "person", "matched": 2}
        ])
        self.assertEqual(fresh["citations"], 2)
        self.assertEqual(fresh["reopened"], 2)
        self.assertEqual(fresh["claim_type"], "view")
        holders = sorted(row["attributes"]["holder"] for row in fresh["rows"])
        self.assertEqual(holders, ["Ada Example", "Bo Example"])
        claims = sorted(row["attributes"]["claim"] for row in fresh["rows"])
        self.assertEqual(claims, ["a new unseen view is true", "another unseen view holds"])
        for row in fresh["rows"]:
            self.assertEqual(len(row["citations"]), 1)
            self.assertEqual(row["citations"][0]["at"], fresh["pin"])
            self.assertEqual(len(row["reopened"]), 1)
            self.assertIn(row["attributes"]["claim"], row["reopened"][0])
        separate = self.obs["separate"]
        self.assertTrue(separate["distinct_pins"])
        self.assertTrue(separate["distinct_sources"])
        self.assertNotEqual(self.obs["frozen"]["pin"], fresh["pin"])
        self.assertNotIn("new unseen view", json.dumps(self.obs["frozen"]["tour"]))

    def test_wrong_holder_is_flagged(self):
        with tempfile.TemporaryDirectory(prefix="sep-holder-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            wrong = _modified_tour(
                tmp,
                lambda line: line.replace(
                    "Searle:Without question", "Dennett:Without question", 1
                ),
            )
            obs = replay_frozen(
                self.binary,
                frozen=frozen["path"],
                tour=wrong,
                work=tmp / "work",
                detailed=True,
            )
            self.assertFalse(obs["ok"])
            self.assertEqual(obs["tour"]["status"], "flagged")
            self.assertGreaterEqual(obs["tour"]["fault_counts"].get("wrong_holder", 0), 1)
            self.assertTrue(
                any(fault["kind"] == "wrong_holder" for fault in obs["tour"]["faults"])
            )
            self.assertLess(obs["tour"]["resolved"], obs["tour"]["citations"])

    def test_altered_token_is_flagged(self):
        with tempfile.TemporaryDirectory(prefix="sep-token-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            altered = _modified_tour(
                tmp,
                lambda line: line.replace(
                    "Without question, the most famous argument",
                    "Without question, the most famous argument ALTERED",
                    1,
                ),
            )
            obs = replay_frozen(
                self.binary,
                frozen=frozen["path"],
                tour=altered,
                work=tmp / "work",
                detailed=True,
            )
            self.assertFalse(obs["ok"])
            self.assertEqual(obs["tour"]["status"], "flagged")
            self.assertGreaterEqual(obs["tour"]["fault_counts"].get("altered_token", 0), 1)
            self.assertTrue(
                any(fault["kind"] == "altered_token" for fault in obs["tour"]["faults"])
            )

    def test_ambiguous_token_is_flagged(self):
        with tempfile.TemporaryDirectory(prefix="sep-ambiguous-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            ambiguous = _modified_tour(
                tmp,
                lambda line: line.replace(
                    "Searle:Without question, the most famous argument",
                    "Searle:The",
                    1,
                ),
            )
            obs = replay_frozen(
                self.binary,
                frozen=frozen["path"],
                tour=ambiguous,
                work=tmp / "work",
                detailed=True,
            )
            self.assertFalse(obs["ok"])
            self.assertEqual(obs["tour"]["status"], "flagged")
            self.assertEqual(obs["tour"]["fault_counts"].get("ambiguous_token"), 1)
            fault = next(
                item
                for item in obs["tour"]["faults"]
                if item["kind"] == "ambiguous_token"
            )
            self.assertEqual(fault["claimed_holder"], "Searle")
            self.assertEqual(fault["token"], "The")
            self.assertGreaterEqual(len(fault["matching_claims"]), 2)
            self.assertLess(obs["tour"]["resolved"], obs["tour"]["citations"])

    def test_command_killed_at_explicit_timeout_is_reported_by_name(self):
        with tempfile.TemporaryDirectory(prefix="sep-timeout-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            slow = _wrapper(
                tmp,
                "slow-candidate",
                "import time\ntime.sleep(5)\n",
            )
            result = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "replay",
                    "--binary",
                    str(slow),
                    "--frozen",
                    str(frozen["path"]),
                    "--tour",
                    str(TOUR),
                    "--work",
                    str(tmp / "work"),
                    "--command-timeout",
                    "0.2",
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("build", result.stderr)
            self.assertIn("0.2", result.stderr)
            self.assertIn("killed", result.stderr)
            self.assertNotIn("Traceback", result.stderr)

    def test_no_candidate_replay_is_labelled_never_ran(self):
        with tempfile.TemporaryDirectory(prefix="sep-never-ran-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            work = tmp / "never-work"
            for detailed in (True, False):
                obs = replay_frozen(
                    self.binary,
                    frozen=frozen["path"],
                    work=work,
                    detailed=detailed,
                )
                self.assertEqual(obs["candidate"], "never_ran")
                self.assertEqual(obs["counts_computed_by"], "evaluator")
                self.assertIsNone(obs["candidate_counts"])
                self.assertIsNone(obs["pin"])
                self.assertEqual(
                    obs["counts"],
                    {
                        "claims": len(frozen["value"]["claims"]),
                        "entries": len(frozen["value"]["entries"]),
                        "regions": len(frozen["value"]["regions"]),
                        "rejections": len(frozen["value"]["rejections"]),
                    },
                )
                self.assertTrue(obs["ok"])
            self.assertFalse(work.exists())

    def test_wrapped_candidate_disagreeing_on_counts_fails(self):
        with tempfile.TemporaryDirectory(prefix="sep-counts-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            wrapper = _wrapper(
                tmp,
                "counts-candidate",
                f"""import json, subprocess, sys
real = {str(self.binary)!r}
completed = subprocess.run([real, *sys.argv[1:]], capture_output=True)
args = sys.argv[1:]
if completed.returncode == 0 and "ask" in args:
    try:
        payload = json.loads(completed.stdout)
    except Exception:
        payload = None
    if isinstance(payload, dict) and type(payload.get("total")) is int:
        payload["total"] += 1
        sys.stdout.write(json.dumps(payload))
        sys.exit(0)
sys.stdout.buffer.write(completed.stdout)
sys.stderr.buffer.write(completed.stderr)
sys.exit(completed.returncode)
""",
            )
            with self.assertRaisesRegex(SepError, "counts do not match candidate"):
                replay_frozen(
                    wrapper,
                    frozen=frozen["path"],
                    tour=TOUR,
                    work=tmp / "work",
                    detailed=True,
                )

    def test_wrapped_candidate_disagreeing_on_holder_fails(self):
        with tempfile.TemporaryDirectory(prefix="sep-holder-candidate-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            wrapper = _wrapper(
                tmp,
                "holder-candidate",
                f"""import json, subprocess, sys
real = {str(self.binary)!r}
completed = subprocess.run([real, *sys.argv[1:]], capture_output=True)
args = sys.argv[1:]
if completed.returncode == 0 and "claims" in args:
    try:
        payload = json.loads(completed.stdout)
    except Exception:
        payload = None
    if isinstance(payload, dict) and isinstance(payload.get("claims"), list):
        for claim in payload["claims"]:
            fact = claim.get("fact") if isinstance(claim, dict) else None
            if (
                isinstance(fact, dict)
                and fact.get("field") == "view.statement"
                and isinstance(fact.get("value"), str)
                and fact["value"].startswith(
                    "Without question, the most famous argument"
                )
            ):
                fact["subject"] = "Dennett"
                break
        sys.stdout.write(json.dumps(payload))
        sys.exit(0)
sys.stdout.buffer.write(completed.stdout)
sys.stderr.buffer.write(completed.stderr)
sys.exit(completed.returncode)
""",
            )
            obs = replay_frozen(
                wrapper,
                frozen=frozen["path"],
                tour=TOUR,
                work=tmp / "work",
                detailed=True,
            )
            self.assertFalse(obs["ok"])
            self.assertEqual(obs["tour"]["status"], "flagged")
            self.assertGreaterEqual(
                obs["tour"]["fault_counts"].get("wrong_holder", 0), 1
            )
            fault = next(
                item
                for item in obs["tour"]["faults"]
                if item["kind"] == "wrong_holder"
            )
            self.assertEqual(fault["actual_holders"], ["Dennett"])

    def test_stale_revision_is_refused(self):
        with tempfile.TemporaryDirectory(prefix="sep-stale-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            value = json.loads(frozen["path"].read_text(encoding="utf-8"))
            value["revision"] = "0" * 64
            stale = tmp / "stale.json"
            _write_json(stale, value)
            with self.assertRaisesRegex(SepError, "stale revision"):
                replay_frozen(
                    self.binary,
                    frozen=stale,
                    tour=TOUR,
                    work=tmp / "work",
                    detailed=True,
                )
            with self.assertRaisesRegex(SepError, "stale revision"):
                replay_frozen(
                    self.binary,
                    frozen=stale,
                    work=tmp / "work-no-tour",
                    detailed=True,
                )

    def test_missing_relationship_is_refused(self):
        with tempfile.TemporaryDirectory(prefix="sep-missing-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            value = json.loads(frozen["path"].read_text(encoding="utf-8"))
            del value["claims"][0]["holder"]
            no_holder = tmp / "no-holder.json"
            _write_json(no_holder, value)
            with self.assertRaisesRegex(SepError, "missing relationship"):
                replay_frozen(
                    self.binary,
                    frozen=no_holder,
                    tour=TOUR,
                    work=tmp / "work-holder",
                    detailed=True,
                )

            value = json.loads(frozen["path"].read_text(encoding="utf-8"))
            value["rejections"][0]["to"] = "missing-claim"
            no_link = tmp / "no-link.json"
            _write_json(no_link, value)
            with self.assertRaisesRegex(SepError, "missing relationship"):
                replay_frozen(
                    self.binary,
                    frozen=no_link,
                    tour=TOUR,
                    work=tmp / "work-link",
                    detailed=True,
                )

            fresh = _fresh_fixture(tmp / "fresh", names=("Ada Example",))
            with self.assertRaisesRegex(SepError, "missing relationship"):
                extract_fresh(
                    self.binary,
                    source=fresh["source"],
                    recipe=fresh["recipe"],
                    work=tmp / "work-fresh",
                    detailed=True,
                )

    def test_cli_paths_and_trials_redaction(self):
        with tempfile.TemporaryDirectory(prefix="sep-cli-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            fresh = _fresh_fixture(tmp / "fresh", canary=True)
            tour = _modified_tour(
                tmp,
                lambda line: line.replace("\t", f" {CANARY}\t", 1),
            )
            work = tmp / "cli-work"
            command = [
                sys.executable,
                str(MODULE),
                "run",
                "--binary",
                str(self.binary),
                "--frozen",
                str(frozen["path"]),
                "--tour",
                str(tour),
                "--fresh-source",
                str(fresh["source"]),
                "--fresh-recipe",
                str(fresh["recipe"]),
                "--work",
                str(work),
            ]
            result = subprocess.run(
                command, cwd=ROOT, capture_output=True, text=True, check=False
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            cli_obs = json.loads(result.stdout)
            self.assertEqual(cli_obs["frozen"]["tour"]["sentences"], EXPECTED_SENTENCES)
            self.assertEqual(cli_obs["fresh"]["total"], 2)
            self.assertTrue(cli_obs["separate"]["distinct_pins"])
            self.assertIn("Searle", json.dumps(cli_obs))

            missing = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "run",
                    "--binary",
                    str(self.binary),
                    "--frozen",
                    str(frozen["path"]),
                    "--tour",
                    str(tour),
                    "--fresh-source",
                    str(tmp / "absent.jsonl"),
                    "--fresh-recipe",
                    str(fresh["recipe"]),
                    "--work",
                    str(tmp / "never-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(missing.returncode, 0)
            self.assertIn("missing fresh source input", missing.stderr)
            self.assertNotIn("Traceback", missing.stderr)
            self.assertFalse((tmp / "never-work").exists())

            bad_tour = _modified_tour(
                tmp,
                lambda line: line.replace(
                    "Searle:Without question", "Dennett:Without question", 1
                ),
            )
            flagged = subprocess.run(
                [
                    sys.executable,
                    str(MODULE),
                    "replay",
                    "--binary",
                    str(self.binary),
                    "--frozen",
                    str(frozen["path"]),
                    "--tour",
                    str(bad_tour),
                    "--work",
                    str(tmp / "flagged-work"),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(flagged.returncode, 0)
            self.assertIn("wrong holder", flagged.stderr)
            self.assertNotIn("Traceback", flagged.stderr)
            self.assertEqual(
                json.loads(flagged.stdout)["tour"]["fault_counts"]["wrong_holder"], 1
            )

        with tempfile.TemporaryDirectory(prefix="sep-trial-") as temporary:
            tmp = Path(temporary)
            frozen = _small_frozen(tmp / "fixture")
            fresh = _fresh_fixture(tmp / "fresh", canary=True)
            tour = _modified_tour(
                tmp,
                lambda line: line.replace("\t", f" {CANARY}\t", 1),
            )
            candidate = tmp / "candidate.json"
            _write_json(
                candidate,
                {
                    "name": "synthetic-ceek",
                    "revision": REVISION,
                    "binary": str(self.binary),
                    "binary_sha256": _sha256(self.binary),
                },
            )
            case = tmp / "case.json"
            _write_json(
                case,
                {
                    "case": "sep",
                    "scope": "Synthetic SEP frozen replay and fresh unseen extraction.",
                    "expected": [
                        "The frozen reading counts and traces every tour sentence through the claims view.",
                        "Fresh unseen text is extracted separately with exact citations.",
                    ],
                    "rejected": [
                        "A wrong holder or altered token is flagged.",
                        "A stale revision or missing relationship is refused.",
                    ],
                    "scenario": str(MODULE),
                },
            )
            assets = tmp / "assets.json"
            _write_json(
                assets,
                {
                    "case": "sep",
                    "assets": [
                        {
                            "name": name,
                            "path": str(path),
                            "sha256": _sha256(path),
                        }
                        for name, path in (
                            ("frozen", frozen["path"]),
                            ("tour", tour),
                            ("fresh-source", fresh["source"]),
                            ("fresh-recipe", fresh["recipe"]),
                        )
                    ],
                },
            )
            ceilings = {
                "wall_s": 120,
                "searches": 50,
                "fetches": 50,
                "rounds": 10,
                "tokens": 10000,
                "spend": 0.0,
            }
            grant = tmp / "grant.json"
            _write_json(
                grant,
                {
                    "grant": "synthetic-sep-1",
                    "case": "sep",
                    "revision": REVISION,
                    "binary_sha256": _sha256(self.binary),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(assets),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": ceilings,
                    "private_sentinels": [CANARY],
                },
            )
            output = tmp / "private-output"
            info = preflight(
                candidate,
                case,
                assets,
                grant,
                ceilings=ceilings,
                output_dir=output,
            )
            self.assertTrue(info["ok"])
            self.assertFalse(output.exists())
            summary = run_trial(
                candidate, case, assets, grant, output, ceilings=ceilings
            )
            self.assertEqual(summary["status"], "complete")
            results = summary["results"]
            self.assertEqual(
                results["frozen"]["tour"]["sentences"], EXPECTED_SENTENCES
            )
            self.assertEqual(results["frozen"]["tour"]["resolved"], EXPECTED_CITATIONS)
            self.assertTrue(results["frozen"]["counts_match"])
            self.assertEqual(results["fresh"]["total"], 2)
            self.assertEqual(results["fresh"]["reopened"], 2)
            self.assertTrue(results["separate"]["distinct_pins"])
            self.assertTrue(results["separate"]["distinct_sources"])
            self.assertLessEqual(summary["usage"]["searches"], ceilings["searches"])
            self.assertLessEqual(summary["usage"]["fetches"], ceilings["fetches"])
            self.assertLessEqual(summary["usage"]["rounds"], ceilings["rounds"])

            results_text = json.dumps(results, ensure_ascii=False)
            for raw_value in (
                CANARY,
                "Searle",
                "Dennett",
                "Without question",
                "Ada Example",
                "Bo Example",
                "new unseen view",
                "e-chinese-room",
            ):
                self.assertNotIn(raw_value, results_text)
            command_text = json.dumps(summary["commands"], ensure_ascii=False)
            for name in ("build", "claims", "ask", "groups", "read"):
                self.assertIn(f'"{name}"', command_text)
            self.assertNotIn(str(tmp), command_text)
            raw_names = {entry["name"] for entry in summary["raw"]}
            self.assertIn("observations.json", raw_names)
            raw_observations = (output / "raw" / "observations.json").read_text(
                encoding="utf-8"
            )
            self.assertIn(CANARY, raw_observations)
            self.assertIn("Searle", raw_observations)
            self.assertIn("Ada Example", raw_observations)

            verified = verify_trial(
                output, candidate, case, assets, grant, ceilings=ceilings
            )
            self.assertEqual(verified["results"], summary["results"])

            missing_tmp = tmp / "missing-asset"
            missing_tmp.mkdir()
            assets_two = missing_tmp / "assets.json"
            _write_json(
                assets_two,
                {
                    "case": "sep",
                    "assets": [
                        {
                            "name": name,
                            "path": str(path),
                            "sha256": _sha256(path),
                        }
                        for name, path in (
                            ("frozen", frozen["path"]),
                            ("tour", tour),
                            ("fresh-recipe", fresh["recipe"]),
                        )
                    ],
                },
            )
            grant_two = missing_tmp / "grant.json"
            _write_json(
                grant_two,
                {
                    "grant": "synthetic-sep-missing",
                    "case": "sep",
                    "revision": REVISION,
                    "binary_sha256": _sha256(self.binary),
                    "case_sha256": _sha256(case),
                    "assets_sha256": _sha256(assets_two),
                    "scenario_sha256": _sha256(MODULE),
                    "ceilings": ceilings,
                    "private_sentinels": [],
                },
            )
            output_two = missing_tmp / "output"
            with self.assertRaises(TrialError) as raised:
                run_trial(
                    candidate,
                    case,
                    assets_two,
                    grant_two,
                    output_two,
                    ceilings=ceilings,
                )
            self.assertIn("missing asset: fresh-source", str(raised.exception))
            self.assertFalse((output_two / "summary.json").exists())


if __name__ == "__main__":
    unittest.main()
