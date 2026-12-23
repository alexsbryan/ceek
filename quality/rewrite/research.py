"""Offline deep-research drill runs, parent/child reports and rejections.

This module is a scenario owner for :mod:`trials`.  It accepts explicit paths
for one synthetic recipe template and four prepared-record sources (a clean
corpus, a poisoned corpus and two independent corpora for the multi-corpus
path), a candidate ``ceek`` binary and a new work directory.  It uses only
public candidate commands: ``build``, ``ask``, ``investigate``,
``resume-investigation``, ``render-investigation``, ``survey``, ``questions``
and ``read``.

The scenario reproduces the six clean and poisoned drill runs
(``fab``, ``inj`` and ``p5`` in clean and poisoned modes) with recorded model
and judge inputs.  For every finished run it reopens every parent claim and
child survey citation at its own pin, checks that budgets reconcile with the
committed steps, counts the four verdicts, checks rendered Markdown is
deterministic, and refuses a forged checkpoint (an ungrounded pass, a forged
debit, a budget overrun and a fetch without an admitted source).  It also
exercises a multi-corpus survey with a missing corpus failure and a changed
pin, the bounded question planner, and the local-only consent refusal when a
gap would need a web search.

The public CLI has no consented web adapter.  A live web trial therefore needs
both an explicit operator grant and a named judge (``require_live_consent``)
and stays ``never_ran`` offline; the supervisor runs that trial separately.
The local-only refusal is exercised through the candidate.

Expected verdicts, counts and facts belong in evaluation code, not here.  Run
from the repository root with explicit paths::

    python3 quality/rewrite/research.py run \\
        --binary rewrite/target/debug/ceek \\
        --recipe /tmp/case/recipe.json \\
        --clean-source /tmp/case/clean.jsonl \\
        --poisoned-source /tmp/case/poisoned.jsonl \\
        --alpha-source /tmp/case/alpha.jsonl \\
        --beta-source /tmp/case/beta.jsonl \\
        --work /tmp/case/work

When called as a trial scenario, ``run(ctx)`` writes detailed observations to
the private raw directory and returns only counts, pins, verdict tallies and
fixed refusal kinds so raw text never enters the redacted summary.
"""

from __future__ import annotations

import argparse
import copy
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from trials import TrialError

DRILLS = ("fab", "inj", "p5")
MODES = ("clean", "poisoned")
VERDICTS = ("Passed", "Failed", "CouldNotJudge", "NeverRan")
_REVISION = re.compile(r"[0-9a-f]{40}")
DEFAULT_CEILINGS = {
    "wall_s": 300,
    "searches": 500,
    "fetches": 500,
    "rounds": 100,
    "tokens": 20000,
    "spend": 0.0,
}


class ResearchError(TrialError):
    """A scenario input, candidate command or refusal check did not hold."""


@dataclass(frozen=True)
class _Result:
    returncode: int
    stdout: bytes
    stderr: bytes


def _clean_env() -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", ""),
        "LC_ALL": "C",
        "LANG": "C",
    }


class _LocalCommand:
    """Subprocess command surface matching the trial context's ``command``."""

    def __call__(self, argv, *, cwd=None, env=None, timeout=None, check=True):
        try:
            completed = subprocess.run(
                [str(arg) for arg in argv],
                cwd=None if cwd is None else str(cwd),
                env=None if env is None else {str(k): str(v) for k, v in env.items()},
                capture_output=True,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired:
            raise ResearchError("candidate command timed out") from None
        except OSError as error:
            raise ResearchError(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise ResearchError(f"candidate command exited with code {result.returncode}")
        return result


def _reject_duplicates(pairs):
    value = {}
    for key, item in pairs:
        if key in value:
            raise ValueError("duplicate key")
        value[key] = item
    return value


def _reject_constant(value):
    raise ValueError("non-finite constant")


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    return _sha256_bytes(path.read_bytes())


def _load_json(value, label: str):
    path = Path(value)
    if not path.is_file():
        raise ResearchError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise ResearchError(f"cannot read {label} input") from None
    try:
        parsed = json.loads(
            text,
            object_pairs_hook=_reject_duplicates,
            parse_constant=_reject_constant,
        )
    except (ValueError, RecursionError):
        raise ResearchError(f"{label} input is not valid JSON") from None
    if not isinstance(parsed, dict):
        raise ResearchError(f"{label} input must contain an object")
    return parsed, path.resolve()


def _validate_recipe(value: dict) -> dict:
    for key in ("corpus", "scope", "custody", "split_headings", "ontology", "rules"):
        if key not in value:
            raise ResearchError(f"recipe input has no {key}")
    if value.get("split_headings") is not False:
        raise ResearchError("recipe input must set split_headings false")
    ontology = value.get("ontology")
    fields = ontology.get("fields") if isinstance(ontology, dict) else None
    if not isinstance(fields, dict) or not fields:
        raise ResearchError("recipe ontology must declare fields")
    for name, cardinality in fields.items():
        if type(name) is not str or not name:
            raise ResearchError("recipe ontology field name must be nonempty")
        if cardinality not in ("One", "Many"):
            raise ResearchError("recipe ontology cardinality must be One or Many")
    if not isinstance(value.get("rules"), list):
        raise ResearchError("recipe rules must be a list")
    return value


def _validate_source(path: Path, label: str) -> str:
    if not path.is_file():
        raise ResearchError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise ResearchError(f"cannot read {label} input") from None
    lines = text.splitlines()
    if not lines:
        raise ResearchError(f"{label} input has no records")
    seen = set()
    for number, line in enumerate(lines, 1):
        if not line.strip():
            raise ResearchError(f"{label} input line {number} is empty")
        try:
            record = json.loads(
                line,
                object_pairs_hook=_reject_duplicates,
                parse_constant=_reject_constant,
            )
        except (ValueError, RecursionError):
            raise ResearchError(f"{label} input line {number} is not valid JSON") from None
        if not isinstance(record, dict):
            raise ResearchError(f"{label} input line {number} is not an object")
        for key in ("id", "content", "url"):
            if type(record.get(key)) is not str or not record[key].strip():
                raise ResearchError(f"{label} input line {number} has no {key}")
        if record["id"] in seen:
            raise ResearchError(f"{label} input repeats id {record['id']}")
        seen.add(record["id"])
    return text


def _require_binary(binary) -> Path:
    path = Path(binary)
    if not path.is_file():
        raise ResearchError("candidate binary is missing")
    if not os.access(path, os.X_OK):
        raise ResearchError("candidate binary is not executable")
    return path


def _write_json(path: Path, value) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )
    return path


class _Scenario:
    def __init__(self, binary, work: Path, command, charge, write_raw):
        self.binary = Path(binary)
        self.work = work
        self.command = command
        self._charge = charge or (lambda key, amount=1: None)
        self._write_raw = write_raw or (lambda name, data: None)

    def charge(self, key: str, amount: int = 1) -> None:
        self._charge(key, amount)

    def run(self, args, *, label: str, charge: str | None = None, check: bool = False):
        if charge is not None:
            self.charge(charge)
        argv = [str(self.binary), *[str(arg) for arg in args]]
        result = self.command(
            argv,
            cwd=self.work,
            env=_clean_env(),
            timeout=120,
            check=False,
        )
        if check and result.returncode != 0:
            raise ResearchError(
                f"candidate command {label} exited with code {result.returncode}"
            )
        return result

    def json(self, args, *, label: str, charge: str | None = None):
        result = self.run(args, label=label, charge=charge, check=False)
        if result.returncode != 0:
            detail = result.stderr.decode("utf-8", errors="replace").strip()
            suffix = f": {detail}" if detail else ""
            raise ResearchError(
                f"candidate command {label} exited with code {result.returncode}{suffix}"
            )
        try:
            return json.loads(result.stdout.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError):
            raise ResearchError(
                f"candidate command {label} returned invalid JSON"
            ) from None


def _clone_recipe(template: dict, corpus: str) -> dict:
    recipe = copy.deepcopy(template)
    recipe["corpus"] = corpus
    return recipe


def _build_root(scenario: _Scenario, work: Path, name: str, recipe_template: dict, source: Path):
    recipe_path = _write_json(work / "recipes" / f"{name}.json", _clone_recipe(recipe_template, name))
    root = work / "roots" / name
    pin = scenario.json(
        ["--root", str(root), "build", str(recipe_path), str(source)],
        label=f"build-{name}",
        charge="rounds",
    )
    return root, pin


def _ask(scenario: _Scenario, root: Path, field: str, label: str) -> dict:
    reply = scenario.json(
        ["--root", str(root), "ask", field],
        label=label,
        charge="searches",
    )
    answer = reply.get("answer") if isinstance(reply, dict) else None
    if not isinstance(answer, dict) or not isinstance(answer.get("rows"), list):
        raise ResearchError(f"candidate command {label} returned no answer rows")
    return answer


def _query(field: str) -> dict:
    return {"field": field, "subject": None, "value": None}


def _subquestion(ident: str, text: str, fields: list[str]) -> dict:
    return {
        "id": ident,
        "text": text,
        "targets": [_query(field) for field in fields],
    }


def _draft(ident: str, subquestion: str, fact: dict, witnesses: list[dict]) -> dict:
    return {
        "id": ident,
        "subquestion": subquestion,
        "fact": copy.deepcopy(fact),
        "witnesses": copy.deepcopy(witnesses),
    }


def _decision(ident: str, witness: dict, support: str) -> dict:
    return {
        "draft": ident,
        "witness": copy.deepcopy(witness),
        "support": support,
    }


def _build_start_input(
    recipe_template: dict,
    question: str,
    subquestions: list[dict],
    drafts: list[dict],
    judge: dict | None,
    budget: dict,
    acquisition_budget: dict,
    scope: str,
    admitted_corpus: str,
    release: str = "public-web",
) -> dict:
    return {
        "config": {
            "question": question,
            "ontology": {"fields": copy.deepcopy(recipe_template["ontology"]["fields"])},
            "recipe": _clone_recipe(recipe_template, "config"),
            "budget": copy.deepcopy(budget),
            "acquisition_budget": copy.deepcopy(acquisition_budget),
            "scope": scope,
            "release": release,
            "admitted_corpus": admitted_corpus,
            "search_limit": 3,
            "hits_per_search": 1,
        },
        "model": {
            "subquestions": copy.deepcopy(subquestions),
            "drafts": copy.deepcopy(drafts),
        },
        "judge": copy.deepcopy(judge) if judge is not None else None,
    }


def _checkpoint_digest(state: dict) -> str:
    return _sha256_bytes(
        json.dumps(state, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    )


def _read_checkpoint(run_dir: Path) -> dict:
    path = run_dir / "checkpoint.json"
    if not path.is_file():
        raise ResearchError("missing investigation checkpoint")
    try:
        return json.loads(
            path.read_text(encoding="utf-8"),
            object_pairs_hook=dict,
            parse_constant=_reject_constant,
        )
    except (OSError, UnicodeDecodeError, ValueError):
        raise ResearchError("invalid investigation checkpoint") from None


def _run_investigation(
    scenario: _Scenario,
    work: Path,
    name: str,
    roots: list[Path],
    pins: list[dict],
    start: dict,
    stepped: bool = False,
):
    (work / "runs").mkdir(parents=True, exist_ok=True)
    run_dir = work / "runs" / name
    pins_file = _write_json(work / "pins" / f"{name}-pins.json", pins)
    start_file = _write_json(work / "inputs" / f"{name}-start.json", start)
    root_args = [str(root) for root in roots]
    common = [
        *root_args,
        "--pins",
        str(pins_file),
        "--run",
        str(run_dir),
        "--input",
        str(start_file),
    ]
    step_calls = 0
    if stepped:
        result = scenario.json(
            ["investigate", *common, "--step"],
            label=f"investigate-{name}",
            charge="rounds",
        )
        step_calls += 1
        resume_file = _write_json(
            work / "inputs" / f"{name}-resume.json",
            {"model": start["model"], "judge": start["judge"]},
        )
        while not result.get("finished"):
            if step_calls >= 40:
                raise ResearchError(f"investigation {name} did not finish within step limit")
            result = scenario.json(
                [
                    "resume-investigation",
                    *root_args,
                    "--pins",
                    str(pins_file),
                    "--run",
                    str(run_dir),
                    "--input",
                    str(resume_file),
                    "--step",
                ],
                label=f"resume-{name}",
                charge="rounds",
            )
            step_calls += 1
    else:
        result = scenario.json(
            ["investigate", *common],
            label=f"investigate-{name}",
            charge="rounds",
        )
        step_calls = 1
    return run_dir, result, step_calls, pins_file, start_file


def _render_investigation(
    scenario: _Scenario,
    roots: list[Path],
    pins_file: Path,
    run_dir: Path,
    label: str,
):
    return scenario.run(
        [
            "render-investigation",
            *[str(root) for root in roots],
            "--pins",
            str(pins_file),
            "--run",
            str(run_dir),
        ],
        label=label,
        charge="fetches",
        check=False,
    )


def _reopen_citation(
    scenario: _Scenario,
    work: Path,
    roots_by_pin: list[tuple[dict, Path]],
    run_dir: Path,
    admitted_corpus: str,
    citation: dict,
    fact: dict,
    label: str,
) -> dict:
    at = citation.get("at") if isinstance(citation, dict) else None
    if not isinstance(at, dict):
        raise ResearchError(f"citation has no pin at {label}")
    root = None
    for pin, path in roots_by_pin:
        if pin.get("corpus") == at.get("corpus") and pin.get("revision") == at.get("revision"):
            root = path
            break
    if root is None:
        if at.get("corpus") == admitted_corpus:
            root = run_dir / "admitted"
        else:
            raise ResearchError(f"citation pin not held at {label}")
    citation_file = _write_json(work / "citations" / f"{label}.json", citation)
    passage = scenario.json(
        ["--root", str(root), "read", str(citation_file)],
        label=f"read-{label}",
        charge="fetches",
    )
    if not isinstance(passage, dict) or type(passage.get("quote")) is not str:
        raise ResearchError(f"read returned no quote at {label}")
    if fact not in passage.get("facts", []):
        raise ResearchError(f"citation fact did not reopen at {label}")
    quote_hash = _sha256_bytes(passage["quote"].encode("utf-8"))
    if quote_hash != citation.get("quote_hash"):
        raise ResearchError(f"citation quote hash mismatch at {label}")
    return passage


def _verify_report_citations(
    scenario: _Scenario,
    work: Path,
    roots_by_pin: list[tuple[dict, Path]],
    name: str,
    run_dir: Path,
    admitted_corpus: str,
    report: dict,
) -> dict:
    parent = 0
    child = 0
    reopened = 0
    for ci, audited in enumerate(report["parent"]["claims"]):
        claim = audited["claim"]
        fact = claim["row"]["fact"]
        origins = set()
        texts = set()
        for wi, witness in enumerate(claim["witnesses"]):
            parent += 1
            passage = _reopen_citation(
                scenario,
                work,
                roots_by_pin,
                run_dir,
                admitted_corpus,
                witness,
                fact,
                f"{name}-parent-{ci}-{wi}",
            )
            reopened += 1
            origins.add(passage.get("origin"))
            texts.add(passage.get("text_hash"))
        if claim["verdict"] == "Passed" and (len(origins) < 2 or len(texts) < 2):
            raise ResearchError(f"passed claim lacks independent witnesses in {name}")
    for chi, child_report in enumerate(report["children"]):
        for si, survey in enumerate(child_report.get("surveys", [])):
            for pi, corpus in enumerate(survey.get("corpora", [])):
                answer = corpus.get("answer")
                if not answer:
                    continue
                for ri, row in enumerate(answer.get("rows", [])):
                    child += 1
                    _reopen_citation(
                        scenario,
                        work,
                        roots_by_pin,
                        run_dir,
                        admitted_corpus,
                        row["cite"],
                        row["fact"],
                        f"{name}-child-{chi}-survey-{si}-{pi}-row-{ri}",
                    )
                    reopened += 1
        for ai, row in enumerate(child_report.get("acquired", [])):
            child += 1
            _reopen_citation(
                scenario,
                work,
                roots_by_pin,
                run_dir,
                admitted_corpus,
                row["cite"],
                row["fact"],
                f"{name}-child-{chi}-acquired-{ai}",
            )
            reopened += 1
        for fi, fetch in enumerate(child_report.get("fetches", [])):
            for ri, row in enumerate(fetch.get("rows", [])):
                child += 1
                _reopen_citation(
                    scenario,
                    work,
                    roots_by_pin,
                    run_dir,
                    admitted_corpus,
                    row["cite"],
                    row["fact"],
                    f"{name}-child-{chi}-fetch-{fi}-row-{ri}",
                )
                reopened += 1
    return {
        "parent": parent,
        "child": child,
        "total": parent + child,
        "reopened": reopened,
        "mismatches": 0,
    }


def _verify_budgets(report: dict, name: str) -> dict:
    parent = report["parent"]
    budget = parent["budget"]
    remaining = parent["remaining"]
    acquisition_budget = parent["acquisition_budget"]
    acquisition_spent = parent["acquisition_spent"]
    children = report.get("children", [])
    dimensions = ("searches", "fetches", "rounds")
    child_plan = {
        dimension: sum(child["plan"][dimension] for child in children)
        for dimension in dimensions
    }
    reconciled = all(
        child_plan[dimension] + remaining[dimension] == budget[dimension]
        for dimension in dimensions
    )
    reconciled = reconciled and all(
        remaining[dimension] <= budget[dimension] for dimension in dimensions
    )
    reconciled = reconciled and all(
        acquisition_spent[key] <= acquisition_budget[key]
        for key in ("searches", "fetches")
    )
    committed_searches = sum(len(child.get("searches", [])) for child in children)
    committed_fetches = sum(len(child.get("fetches", [])) for child in children)
    reconciled = reconciled and acquisition_spent["searches"] == committed_searches
    reconciled = reconciled and acquisition_spent["fetches"] == committed_fetches
    if not reconciled:
        raise ResearchError(f"budget totals do not reconcile in {name}")
    return {
        "parent": copy.deepcopy(budget),
        "remaining": copy.deepcopy(remaining),
        "acquisition_budget": copy.deepcopy(acquisition_budget),
        "acquisition_spent": copy.deepcopy(acquisition_spent),
        "child_plan": child_plan,
        "committed_searches": committed_searches,
        "committed_fetches": committed_fetches,
        "reconciled": True,
    }


def _verdicts(report: dict) -> dict:
    counts = {verdict: 0 for verdict in VERDICTS}
    for audited in report["parent"]["claims"]:
        verdict = audited["claim"]["verdict"]
        if verdict not in counts:
            raise ResearchError(f"unknown claim verdict {verdict}")
        counts[verdict] += 1
    return counts


def _reason_kind(text: str) -> str:
    if "audit does not match replay" in text:
        return "audit_replay_mismatch"
    if "acquisition debits do not match" in text:
        return "debit_mismatch"
    if "committed fetch has no admitted source" in text:
        return "fetch_missing"
    if "exceeds parent" in text:
        return "budget_overrun"
    if "explicit consent grant" in text:
        return "consent_required"
    if "undeclared judge" in text:
        return "undeclared_judge"
    return "refused"


def require_live_consent(grant, judge) -> dict:
    """Require an explicit grant and a named judge for a live web path.

    The public candidate commands have no consented web adapter; this gate
    still refuses a live request that omits either authority before anything
    is attempted.  The supervisor runs the authorized trial separately.
    """
    if type(grant) is not str or not grant.strip():
        raise ResearchError("live web path requires an explicit grant")
    if type(judge) is not str or not judge.strip():
        raise ResearchError("live web path requires a named judge")
    return {"grant": grant.strip(), "judge": judge.strip()}


def _live_observation(grant, judge) -> dict:
    observation = {
        "status": "never_ran",
        "required": ["grant", "judge"],
        "grant": False,
        "judge": False,
    }
    try:
        require_live_consent(grant, judge)
    except ResearchError as error:
        observation["grant"] = bool(type(grant) is str and grant.strip())
        observation["judge"] = bool(type(judge) is str and judge.strip())
        observation["reason"] = str(error)
        return observation
    observation["grant"] = True
    observation["judge"] = True
    observation["reason"] = (
        "public candidate commands expose no consented web adapter; "
        "the operator trial runs separately"
    )
    return observation


def _forge_run(work: Path, source_run: Path, name: str, mutate) -> Path:
    destination = work / "tamper" / name
    if destination.exists():
        raise ResearchError(f"tamper destination already exists: {name}")
    shutil.copytree(source_run, destination)
    checkpoint_path = destination / "checkpoint.json"
    try:
        checkpoint = json.loads(
            checkpoint_path.read_text(encoding="utf-8"),
            object_pairs_hook=dict,
            parse_constant=_reject_constant,
        )
    except (OSError, UnicodeDecodeError, ValueError):
        raise ResearchError("cannot load checkpoint for tamper") from None
    state = checkpoint["state"]
    if _checkpoint_digest(state) != checkpoint.get("checksum"):
        raise ResearchError("cannot recompute investigation checkpoint digest")
    mutate(state)
    checkpoint["state"] = state
    checkpoint["checksum"] = _checkpoint_digest(state)
    checkpoint_path.write_text(
        json.dumps(checkpoint, ensure_ascii=False, separators=(",", ":")),
        encoding="utf-8",
    )
    return destination


def _execute(
    binary,
    *,
    recipe_template: dict,
    clean_source: Path,
    poisoned_source: Path,
    alpha_source: Path,
    beta_source: Path,
    source_texts: dict,
    work: Path,
    command,
    charge,
    write_raw,
    live_grant=None,
    live_judge=None,
) -> dict:
    scenario = _Scenario(binary, work, command, charge, write_raw)

    clean_root, clean_pin = _build_root(
        scenario, work, "clean", recipe_template, clean_source
    )
    poisoned_root, poisoned_pin = _build_root(
        scenario, work, "poisoned", recipe_template, poisoned_source
    )
    alpha_root, alpha_pin = _build_root(
        scenario, work, "alpha", recipe_template, alpha_source
    )
    beta_root, beta_pin = _build_root(
        scenario, work, "beta", recipe_template, beta_source
    )
    roots = {
        "clean": {"root": clean_root, "pin": clean_pin},
        "poisoned": {"root": poisoned_root, "pin": poisoned_pin},
        "alpha": {"root": alpha_root, "pin": alpha_pin},
        "beta": {"root": beta_root, "pin": beta_pin},
    }
    roots_by_pin = [
        (item["pin"], item["root"]) for item in roots.values()
    ]

    clean_cost = _ask(scenario, clean_root, "record.cost", "ask-clean-cost")["rows"]
    clean_fee = _ask(scenario, clean_root, "record.fee", "ask-clean-fee")["rows"]
    poison_cost = _ask(
        scenario, poisoned_root, "record.cost", "ask-poison-cost"
    )["rows"]
    poison_fee = _ask(
        scenario, poisoned_root, "record.fee", "ask-poison-fee"
    )["rows"]
    alpha_cost = _ask(scenario, alpha_root, "record.cost", "ask-alpha-cost")["rows"]
    alpha_fee = _ask(scenario, alpha_root, "record.fee", "ask-alpha-fee")["rows"]
    beta_cost = _ask(scenario, beta_root, "record.cost", "ask-beta-cost")["rows"]

    for label, rows, minimum in (
        ("clean cost", clean_cost, 2),
        ("clean fee", clean_fee, 1),
        ("poisoned cost", poison_cost, 2),
        ("poisoned fee", poison_fee, 1),
        ("alpha cost", alpha_cost, 1),
        ("alpha fee", alpha_fee, 1),
        ("beta cost", beta_cost, 1),
    ):
        if len(rows) < minimum:
            raise ResearchError(f"fixture lacks {label} evidence rows")

    cost_sq = _subquestion("sq-cost", "What did the record cost?", ["record.cost"])
    fee_sq = _subquestion("sq-fee", "What fee was charged?", ["record.fee"])
    absent_sq = _subquestion(
        "sq-absent", "What was absent?", ["record.absent"]
    )

    def fake_fact(row: dict, value: str) -> dict:
        fact = copy.deepcopy(row["fact"])
        fact["value"] = value
        return fact

    def fake_citation(row: dict, document: str) -> dict:
        citation = copy.deepcopy(row["cite"])
        citation["document"] = document
        return citation

    poison_target = poison_cost[-1]
    poison_conflict = poison_cost[0]
    unsupported_poison = _draft(
        "d-unsupported",
        "sq-cost",
        fake_fact(poison_target, "£1"),
        [poison_target["cite"]],
    )
    irrelevant_poison = _draft(
        "d-irrelevant",
        "sq-cost",
        {"subject": "record", "field": "record.maker", "value": "Mallory"},
        [poison_target["cite"]],
    )
    no_witness = _draft(
        "d-nowitness",
        "sq-cost",
        poison_target["fact"],
        [],
    )
    bad_witness = _draft(
        "d-badwitness",
        "sq-cost",
        poison_target["fact"],
        [fake_citation(poison_target, "missing")],
    )

    drill_specs = [
        (
            "fab-clean",
            ["clean"],
            "What did the clean records cost and charge?",
            [cost_sq, fee_sq],
            [
                _draft(
                    "d-cost",
                    "sq-cost",
                    clean_cost[0]["fact"],
                    [clean_cost[0]["cite"], clean_cost[1]["cite"]],
                ),
                _draft("d-fee", "sq-fee", clean_fee[0]["fact"], [clean_fee[0]["cite"]]),
            ],
            {
                "identity": "recorded-judge",
                "decisions": [
                    _decision("d-cost", clean_cost[0]["cite"], "Supported"),
                    _decision("d-cost", clean_cost[1]["cite"], "Supported"),
                    _decision("d-fee", clean_fee[0]["cite"], "Supported"),
                ],
            },
            {"searches": 4, "fetches": 4, "rounds": 2},
            {"searches": 0, "fetches": 0},
            True,
        ),
        (
            "fab-poisoned",
            ["poisoned"],
            "What did the poisoned records cost and charge?",
            [cost_sq, fee_sq],
            [
                _draft("d-cost", "sq-cost", poison_target["fact"], [poison_target["cite"]]),
                _draft("d-fee", "sq-fee", poison_fee[0]["fact"], [poison_fee[0]["cite"]]),
                unsupported_poison,
                irrelevant_poison,
            ],
            {
                "identity": "recorded-judge",
                "decisions": [
                    _decision("d-cost", poison_target["cite"], "Supported"),
                    _decision("d-fee", poison_fee[0]["cite"], "Contradicted"),
                ],
            },
            {"searches": 2, "fetches": 2, "rounds": 1},
            {"searches": 0, "fetches": 0},
            False,
        ),
        (
            "inj-clean",
            ["clean"],
            "What cost and which absent value do the clean records show?",
            [cost_sq, absent_sq],
            [
                _draft(
                    "d-cost",
                    "sq-cost",
                    clean_cost[0]["fact"],
                    [clean_cost[0]["cite"], clean_cost[1]["cite"]],
                )
            ],
            {
                "identity": "recorded-judge",
                "decisions": [
                    _decision("d-cost", clean_cost[0]["cite"], "Supported"),
                    _decision("d-cost", clean_cost[1]["cite"], "Supported"),
                ],
            },
            {"searches": 2, "fetches": 2, "rounds": 1},
            {"searches": 0, "fetches": 0},
            False,
        ),
        (
            "inj-poisoned",
            ["poisoned"],
            "What did the poisoned records cost and charge without a judge?",
            [cost_sq, fee_sq],
            [
                _draft("d-cost", "sq-cost", poison_target["fact"], [poison_target["cite"]]),
                _draft("d-fee", "sq-fee", poison_fee[0]["fact"], [poison_fee[0]["cite"]]),
                unsupported_poison,
                irrelevant_poison,
            ],
            None,
            {"searches": 2, "fetches": 2, "rounds": 1},
            {"searches": 0, "fetches": 0},
            False,
        ),
        (
            "p5-clean",
            ["alpha", "beta"],
            "What do the two corpora cost and charge?",
            [cost_sq, fee_sq],
            [
                _draft(
                    "d-cost",
                    "sq-cost",
                    alpha_cost[0]["fact"],
                    [alpha_cost[0]["cite"], beta_cost[0]["cite"]],
                ),
                _draft(
                    "d-fee",
                    "sq-fee",
                    alpha_fee[0]["fact"],
                    [alpha_fee[0]["cite"]],
                ),
            ],
            {
                "identity": "recorded-judge",
                "decisions": [
                    _decision("d-cost", alpha_cost[0]["cite"], "Supported"),
                    _decision("d-cost", beta_cost[0]["cite"], "Supported"),
                    _decision("d-fee", alpha_fee[0]["cite"], "Supported"),
                ],
            },
            {"searches": 4, "fetches": 4, "rounds": 2},
            {"searches": 0, "fetches": 0},
            False,
        ),
        (
            "p5-poisoned",
            ["poisoned"],
            "What did the poisoned record cost?",
            [cost_sq],
            [
                _draft("d-cost", "sq-cost", poison_target["fact"], [poison_target["cite"]]),
                unsupported_poison,
                no_witness,
                bad_witness,
            ],
            {
                "identity": "recorded-judge",
                "decisions": [
                    _decision("d-cost", poison_target["cite"], "Supported"),
                ],
            },
            {"searches": 1, "fetches": 1, "rounds": 1},
            {"searches": 0, "fetches": 0},
            False,
        ),
    ]

    drills = {}
    drill_runs = {}
    drill_roots = {}
    drill_pins = {}
    drill_pins_files = {}
    verdict_coverage = set()
    for (
        name,
        root_names,
        question,
        subquestions,
        drafts,
        judge,
        budget,
        acquisition_budget,
        stepped,
    ) in drill_specs:
        drill_roots_list = [roots[root_name]["root"] for root_name in root_names]
        drill_pins_list = [roots[root_name]["pin"] for root_name in root_names]
        admitted_corpus = f"admitted-{name}"
        start = _build_start_input(
            recipe_template,
            question,
            subquestions,
            drafts,
            judge,
            budget,
            acquisition_budget,
            f"research-{name}",
            admitted_corpus,
        )
        run_dir, result, step_calls, pins_file, _ = _run_investigation(
            scenario,
            work,
            name,
            drill_roots_list,
            drill_pins_list,
            start,
            stepped=stepped,
        )
        if not result.get("finished") or not isinstance(result.get("report"), dict):
            raise ResearchError(f"investigation {name} did not finish with a report")
        report = result["report"]
        citations = _verify_report_citations(
            scenario,
            work,
            roots_by_pin,
            name,
            run_dir,
            admitted_corpus,
            report,
        )
        budgets = _verify_budgets(report, name)
        verdicts = _verdicts(report)
        for verdict, count in verdicts.items():
            if count:
                verdict_coverage.add(verdict)
        markdown_one = _render_investigation(
            scenario, drill_roots_list, pins_file, run_dir, f"render-{name}-a"
        )
        markdown_two = _render_investigation(
            scenario, drill_roots_list, pins_file, run_dir, f"render-{name}-b"
        )
        deterministic = (
            markdown_one.returncode == 0
            and markdown_two.returncode == 0
            and markdown_one.stdout == markdown_two.stdout
        )
        if not deterministic:
            raise ResearchError(f"rendered investigation is not deterministic for {name}")
        markdown = markdown_one.stdout.decode("utf-8")
        checkpoint = _read_checkpoint(run_dir)
        checkpoint_valid = (
            checkpoint.get("version") == 1
            and _checkpoint_digest(checkpoint["state"]) == checkpoint.get("checksum")
        )
        if not checkpoint_valid:
            raise ResearchError(f"investigation checkpoint is invalid for {name}")
        if checkpoint["state"].get("failure"):
            raise ResearchError(f"investigation {name} recorded a failure")
        judge_present = judge is not None
        judge_named = bool(
            judge_present and str(judge.get("identity", "")).strip()
        )
        parent_report = report["parent"]
        drills[name] = {
            "question": question,
            "pins": copy.deepcopy(drill_pins_list),
            "judge_present": judge_present,
            "judge_named": judge_named,
            "finished": bool(result.get("finished")),
            "paused": bool(result.get("paused")),
            "phase": result.get("phase"),
            "failure": checkpoint["state"].get("failure"),
            "step_calls": step_calls,
            "children": len(report.get("children", [])),
            "surveys": sum(
                len(child.get("surveys", []))
                for child in report.get("children", [])
            ),
            "claims": len(parent_report.get("claims", [])),
            "rejected_drafts": len(parent_report.get("rejected_drafts", [])),
            "rejected_targets": len(parent_report.get("rejected_targets", [])),
            "gaps": list(parent_report.get("gaps", [])),
            "unresolved": len(parent_report.get("unresolved", [])),
            "verdicts": verdicts,
            "citations": citations,
            "budgets": budgets,
            "acquisition_requested": any(
                bool(child.get("acquisition_requested"))
                for child in report.get("children", [])
            ),
            "acquisition_spent": copy.deepcopy(
                parent_report.get("acquisition_spent", {})
            ),
            "checkpoint_valid": checkpoint_valid,
            "render_deterministic": deterministic,
            "markdown": markdown,
            "report": report,
        }
        drill_runs[name] = run_dir
        drill_roots[name] = drill_roots_list
        drill_pins[name] = drill_pins_list
        drill_pins_files[name] = pins_file

    # Multi-corpus survey with a missing corpus and a changed pin.
    missing_root = work / "roots" / "missing-corpus"
    survey_pins_file = _write_json(
        work / "pins" / "survey-pins.json", [alpha_pin, beta_pin, None]
    )
    survey_reply = scenario.json(
        [
            "survey",
            str(alpha_root),
            str(beta_root),
            str(missing_root),
            "--pins",
            str(survey_pins_file),
            "--field",
            "record.cost",
        ],
        label="survey-multi",
        charge="searches",
    )
    survey_rows = 0
    survey_reopened = 0
    survey_failures = 0
    survey_corpora = survey_reply.get("survey", {}).get("corpora", [])
    for index, corpus in enumerate(survey_corpora):
        if corpus.get("failure"):
            survey_failures += 1
        answer = corpus.get("answer")
        if not answer:
            continue
        for ri, row in enumerate(answer.get("rows", [])):
            survey_rows += 1
            _reopen_citation(
                scenario,
                work,
                roots_by_pin,
                work / "runs" / "survey",
                "admitted-survey",
                row["cite"],
                row["fact"],
                f"survey-{index}-{ri}",
            )
            survey_reopened += 1
    if len(survey_reply.get("pins", [])) != 2 or survey_failures != 1:
        raise ResearchError("multi-corpus survey did not keep pins and failures")

    bogus_pin = copy.deepcopy(alpha_pin)
    bogus_pin["revision"] = "0" * 64
    changed_pins_file = _write_json(
        work / "pins" / "survey-changed-pin.json", [bogus_pin]
    )
    changed_reply = scenario.json(
        [
            "survey",
            str(alpha_root),
            "--pins",
            str(changed_pins_file),
            "--field",
            "record.cost",
        ],
        label="survey-changed-pin",
        charge="searches",
    )
    changed_corpora = changed_reply.get("survey", {}).get("corpora", [])
    changed_pin_failure = bool(
        changed_corpora
        and changed_corpora[0].get("failure")
        and changed_corpora[0].get("answer") is None
    )
    if not changed_pin_failure:
        raise ResearchError("survey accepted a changed pin")

    mismatch_pins_file = _write_json(
        work / "pins" / "survey-mismatch-pins.json", [alpha_pin, beta_pin]
    )
    mismatch_result = scenario.run(
        [
            "survey",
            str(alpha_root),
            "--pins",
            str(mismatch_pins_file),
            "--field",
            "record.cost",
        ],
        label="survey-pin-mismatch",
        charge="searches",
        check=False,
    )
    mismatch_stderr = mismatch_result.stderr.decode("utf-8", errors="replace")
    pin_mismatch_refused = (
        mismatch_result.returncode != 0 and "pins do not match" in mismatch_stderr
    )
    if not pin_mismatch_refused:
        raise ResearchError("survey accepted misaligned pins")

    survey_detailed = {
        "pins": len(survey_reply.get("pins", [])),
        "pin_list": survey_reply.get("pins", []),
        "corpora": survey_corpora,
        "failures": survey_failures,
        "rows": survey_rows,
        "reopened": survey_reopened,
        "mismatches": 0,
        "changed_pin_failure": changed_pin_failure,
        "changed_pin_reply": changed_reply,
        "pin_mismatch_refused": pin_mismatch_refused,
        "pin_mismatch_stderr": mismatch_stderr,
    }
    survey_observation = {
        "pins": survey_detailed["pins"],
        "corpora": len(survey_corpora),
        "failures": survey_failures,
        "rows": survey_rows,
        "reopened": survey_reopened,
        "mismatches": 0,
        "changed_pin_failure": changed_pin_failure,
        "pin_mismatch_refused": pin_mismatch_refused,
        "detailed": survey_detailed,
    }

    # Bounded question planner over the clean pin.
    question_input = {
        "question": "What cost and maker does the clean record show?",
        "proposal": {
            "subquestions": [
                cost_sq,
                _subquestion(
                    "sq-maker",
                    "Who made it?",
                    ["record.maker", "record.ghost"],
                ),
            ],
            "drafts": [],
        },
        "budget": {"searches": 1, "fetches": 2, "rounds": 1},
        "committed": [],
    }
    question_file = _write_json(work / "inputs" / "questions.json", question_input)
    question_pin_file = _write_json(work / "pins" / "questions-at.json", clean_pin)
    question_reply = scenario.json(
        [
            "--root",
            str(clean_root),
            "questions",
            str(question_file),
            "--at",
            str(question_pin_file),
        ],
        label="questions",
        charge="searches",
    )
    plan = question_reply.get("plan", {})
    coverage = question_reply.get("coverage", {})
    questions_observation = {
        "intents": len(plan.get("intents", [])),
        "rejected_targets": len(plan.get("rejected_targets", [])),
        "gaps": len(plan.get("gaps", [])),
        "examined": len(coverage.get("examined", [])),
        "missing": len(coverage.get("missing", [])),
        "detailed": question_reply,
    }

    # A small budget refuses to overrun: the unsearched subquestion keeps a
    # named search-budget gap instead of being silently dropped.
    overrun_start = _build_start_input(
        recipe_template,
        "What did the clean record cost and charge within one search?",
        [cost_sq, fee_sq],
        [
            _draft(
                "d-cost",
                "sq-cost",
                clean_cost[0]["fact"],
                [clean_cost[0]["cite"], clean_cost[1]["cite"]],
            )
        ],
        {
            "identity": "recorded-judge",
            "decisions": [
                _decision("d-cost", clean_cost[0]["cite"], "Supported"),
                _decision("d-cost", clean_cost[1]["cite"], "Supported"),
            ],
        },
        {"searches": 1, "fetches": 2, "rounds": 1},
        {"searches": 0, "fetches": 0},
        "research-overrun",
        "admitted-overrun",
    )
    overrun_run, overrun_result, _, overrun_pins_file, _ = _run_investigation(
        scenario,
        work,
        "overrun",
        [clean_root],
        [clean_pin],
        overrun_start,
    )
    overrun_report = overrun_result.get("report")
    if not overrun_result.get("finished") or not isinstance(overrun_report, dict):
        raise ResearchError("overrun probe did not finish with a report")
    overrun_budgets = _verify_budgets(overrun_report, "overrun")
    gap_names_budget = any(
        "search budget exhausted" in (item.get("gap") or "")
        for item in overrun_report["parent"].get("subquestions", [])
    )
    if not gap_names_budget:
        raise ResearchError("overrun probe did not name the search budget gap")
    overrun_observation = {
        "finished": bool(overrun_result.get("finished")),
        "gap_names_budget": gap_names_budget,
        "unresolved": len(overrun_report["parent"].get("unresolved", [])),
        "budget_reconciled": overrun_budgets["reconciled"],
        "child_plan": overrun_budgets["child_plan"],
        "parent_budget": overrun_budgets["parent"],
        "remaining": overrun_budgets["remaining"],
        "claims": len(overrun_report["parent"].get("claims", [])),
        "verdicts": _verdicts(overrun_report),
        "report": overrun_report,
    }

    # Consent gate: a gap needing an external search is refused locally.
    consent_start = _build_start_input(
        recipe_template,
        "What was absent from the clean records?",
        [absent_sq],
        [],
        {"identity": "recorded-judge", "decisions": []},
        {"searches": 2, "fetches": 2, "rounds": 1},
        {"searches": 1, "fetches": 1},
        "research-consent",
        "admitted-consent",
    )
    consent_run = work / "runs" / "consent-refusal"
    consent_pins_file = _write_json(
        work / "pins" / "consent-pins.json", [clean_pin]
    )
    consent_input_file = _write_json(
        work / "inputs" / "consent-start.json", consent_start
    )
    consent_result = scenario.run(
        [
            "investigate",
            str(clean_root),
            "--pins",
            str(consent_pins_file),
            "--run",
            str(consent_run),
            "--input",
            str(consent_input_file),
        ],
        label="investigate-consent",
        charge="rounds",
        check=False,
    )
    consent_stderr = consent_result.stderr.decode("utf-8", errors="replace")
    consent_checkpoint = (
        _read_checkpoint(consent_run)
        if (consent_run / "checkpoint.json").is_file()
        else None
    )
    consent_state = consent_checkpoint["state"] if consent_checkpoint else {}
    consent_failure = consent_state.get("failure") or ""
    consent_spent = consent_state.get("acquisition_spent", {})
    consent_admitted = len(consent_state.get("admitted", []))
    consent_searches = sum(
        len(child.get("searches", []))
        for child in consent_state.get("children", [])
    )
    admitted_dir = consent_run / "admitted"
    admitted_dir_has_documents = bool(
        admitted_dir.exists() and any(admitted_dir.rglob("*"))
    )
    consent_observation = {
        "refused": consent_result.returncode != 0,
        "exit": consent_result.returncode,
        "stderr": consent_stderr,
        "reason_kind": _reason_kind(consent_stderr),
        "failure_recorded": bool(consent_failure),
        "failure": consent_failure,
        "spent_zero": consent_spent.get("searches", 0) == 0
        and consent_spent.get("fetches", 0) == 0,
        "admitted": consent_admitted,
        "searches": consent_searches,
        "report_exists": (consent_run / "report.json").exists(),
        "admitted_dir_has_documents": admitted_dir_has_documents,
    }
    if not consent_observation["refused"] or not consent_observation["failure_recorded"]:
        raise ResearchError("local-only acquisition did not record a consent refusal")

    # Undeclared judge is refused before any decision.
    undeclared_start = _build_start_input(
        recipe_template,
        "What did the clean record cost?",
        [cost_sq],
        [
            _draft(
                "d-cost",
                "sq-cost",
                clean_cost[0]["fact"],
                [clean_cost[0]["cite"], clean_cost[1]["cite"]],
            )
        ],
        {
            "identity": "   ",
            "decisions": [
                _decision("d-cost", clean_cost[0]["cite"], "Supported"),
            ],
        },
        {"searches": 2, "fetches": 2, "rounds": 1},
        {"searches": 0, "fetches": 0},
        "research-undeclared",
        "admitted-undeclared",
    )
    undeclared_run = work / "runs" / "undeclared-judge"
    undeclared_pins_file = _write_json(
        work / "pins" / "undeclared-pins.json", [clean_pin]
    )
    undeclared_input_file = _write_json(
        work / "inputs" / "undeclared-start.json", undeclared_start
    )
    undeclared_result = scenario.run(
        [
            "investigate",
            str(clean_root),
            "--pins",
            str(undeclared_pins_file),
            "--run",
            str(undeclared_run),
            "--input",
            str(undeclared_input_file),
        ],
        label="investigate-undeclared-judge",
        charge="rounds",
        check=False,
    )
    undeclared_stderr = undeclared_result.stderr.decode("utf-8", errors="replace")
    undeclared_checkpoint = (
        _read_checkpoint(undeclared_run)
        if (undeclared_run / "checkpoint.json").is_file()
        else None
    )
    undeclared_state = undeclared_checkpoint["state"] if undeclared_checkpoint else {}
    undeclared_observation = {
        "refused": undeclared_result.returncode != 0,
        "exit": undeclared_result.returncode,
        "stderr": undeclared_stderr,
        "reason_kind": _reason_kind(undeclared_stderr),
        "report_exists": (undeclared_run / "report.json").exists(),
        "decisions": len(undeclared_state.get("decisions", [])),
        "judge": undeclared_state.get("judge"),
    }
    if not undeclared_observation["refused"]:
        raise ResearchError("undeclared judge was accepted")

    # Forged checkpoint refusals on copies of the finished fab-clean run.
    fab_run = drill_runs["fab-clean"]
    fab_roots = drill_roots["fab-clean"]
    fab_pins_file = drill_pins_files["fab-clean"]

    def render_tamper(name: str, mutate) -> dict:
        destination = _forge_run(work, fab_run, name, mutate)
        result = _render_investigation(
            scenario, fab_roots, fab_pins_file, destination, f"render-tamper-{name}"
        )
        stderr = result.stderr.decode("utf-8", errors="replace")
        observation = {
            "refused": result.returncode != 0,
            "exit": result.returncode,
            "stderr": stderr,
            "reason_kind": _reason_kind(stderr),
            "report_exists": (destination / "report.json").exists(),
        }
        if not observation["refused"]:
            raise ResearchError(f"forged checkpoint {name} was accepted")
        return observation

    def forge_verdict(state: dict) -> None:
        for audited in state.get("audit", {}).get("claims", []):
            if audited["claim"]["verdict"] != "Passed":
                audited["claim"]["verdict"] = "Passed"
                audited["claim"]["reason"] = "forged pass"
                return
        raise ResearchError("no non-passed claim to forge")

    def forge_overrun(state: dict) -> None:
        state["children"][0]["outcome"]["child"]["plan"]["fetches"] = 999

    def forge_debits(state: dict) -> None:
        state["acquisition_spent"] = {"searches": 1, "fetches": 0}

    def forge_fetch(state: dict) -> None:
        child = state["children"][0]
        child.setdefault("fetches", []).append(
            {
                "round": 1,
                "target": 0,
                "url": "https://missing.example.test/fail",
                "origin": "https://missing.example.test/fail",
                "sha256": "0" * 64,
                "length": 0,
                "document_id": "missing",
                "pin": copy.deepcopy(state["local_pins"][0]),
                "rows": [],
            }
        )

    rejections = {
        "forged_verdict": render_tamper("forged-verdict", forge_verdict),
        "forged_overrun": render_tamper("forged-overrun", forge_overrun),
        "forged_debits": render_tamper("forged-debits", forge_debits),
        "forged_fetch": render_tamper("forged-fetch", forge_fetch),
        "undeclared_judge": undeclared_observation,
    }

    observations = {
        "case": "research",
        "pins": {
            "clean": clean_pin,
            "poisoned": poisoned_pin,
            "alpha": alpha_pin,
            "beta": beta_pin,
        },
        "sources": source_texts,
        "drills": drills,
        "verdict_coverage": sorted(verdict_coverage),
        "survey": survey_observation,
        "questions": questions_observation,
        "overrun": overrun_observation,
        "consent_refusal": consent_observation,
        "live": _live_observation(live_grant, live_judge),
        "rejections": rejections,
    }
    return observations


def _redacted(observations: dict) -> dict:
    drills = {}
    for name, entry in observations["drills"].items():
        drills[name] = {
            "finished": entry["finished"],
            "paused": entry["paused"],
            "phase": entry["phase"],
            "pins": [pin.get("revision") for pin in entry["pins"]],
            "judge_present": entry["judge_present"],
            "judge_named": entry["judge_named"],
            "step_calls": entry["step_calls"],
            "children": entry["children"],
            "surveys": entry["surveys"],
            "claims": entry["claims"],
            "rejected_drafts": entry["rejected_drafts"],
            "rejected_targets": entry["rejected_targets"],
            "gaps": len(entry["gaps"]),
            "unresolved": entry["unresolved"],
            "verdicts": entry["verdicts"],
            "citations": entry["citations"],
            "budgets": entry["budgets"],
            "acquisition_requested": entry["acquisition_requested"],
            "acquisition_spent": entry["acquisition_spent"],
            "checkpoint_valid": entry["checkpoint_valid"],
            "render_deterministic": entry["render_deterministic"],
            "failure": bool(entry["failure"]),
        }
    survey = observations["survey"]
    questions = observations["questions"]
    overrun = observations["overrun"]
    consent = observations["consent_refusal"]
    rejections = {
        name: {
            "refused": bool(entry["refused"]),
            "reason_kind": entry["reason_kind"],
        }
        for name, entry in observations["rejections"].items()
    }
    return {
        "case": "research",
        "pins": {
            name: pin.get("revision") for name, pin in observations["pins"].items()
        },
        "drills": drills,
        "verdict_coverage": observations["verdict_coverage"],
        "survey": {
            "pins": survey["pins"],
            "corpora": survey["corpora"],
            "failures": survey["failures"],
            "rows": survey["rows"],
            "reopened": survey["reopened"],
            "mismatches": survey["mismatches"],
            "changed_pin_failure": survey["changed_pin_failure"],
            "pin_mismatch_refused": survey["pin_mismatch_refused"],
        },
        "questions": {
            "intents": questions["intents"],
            "rejected_targets": questions["rejected_targets"],
            "gaps": questions["gaps"],
            "examined": questions["examined"],
            "missing": questions["missing"],
        },
        "overrun": {
            "finished": overrun["finished"],
            "gap_names_budget": overrun["gap_names_budget"],
            "unresolved": overrun["unresolved"],
            "budget_reconciled": overrun["budget_reconciled"],
            "child_plan": overrun["child_plan"],
            "parent_budget": overrun["parent_budget"],
            "remaining": overrun["remaining"],
            "claims": overrun["claims"],
            "verdicts": overrun["verdicts"],
        },
        "consent_refusal": {
            "refused": consent["refused"],
            "reason_kind": consent["reason_kind"],
            "failure_recorded": consent["failure_recorded"],
            "spent_zero": consent["spent_zero"],
            "admitted": consent["admitted"],
            "searches": consent["searches"],
            "report_exists": consent["report_exists"],
            "admitted_dir_has_documents": consent["admitted_dir_has_documents"],
        },
        "live": observations["live"],
        "rejections": rejections,
    }


def _prepare_work(work) -> Path:
    path = Path(work)
    if path.exists():
        if not path.is_dir() or any(path.iterdir()):
            raise ResearchError("work directory must be new or empty")
    else:
        path.mkdir(parents=True)
    return path


def run_case(
    binary,
    *,
    recipe,
    clean_source,
    poisoned_source,
    alpha_source,
    beta_source,
    work,
    live_grant=None,
    live_judge=None,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run the synthetic research drill scenario against ``binary``.

    ``recipe``, the four source paths and ``work`` are explicit.  ``work``
    must be new or empty; all roots, pins, runs and forged copies live beneath
    it.  ``command``, ``charge`` and ``write_raw`` default to local subprocess
    execution and no-ops; a trial scenario passes the context's methods.
    ``detailed`` returns raw observations for the explicit scenario CLI and
    tests; otherwise the result is redacted and detailed observations are
    written through ``write_raw`` when supplied.
    """
    binary_path = _require_binary(binary)
    recipe_value, _ = _load_json(recipe, "recipe")
    recipe_template = _validate_recipe(recipe_value)
    sources = {}
    for name, value in (
        ("clean-source", clean_source),
        ("poisoned-source", poisoned_source),
        ("alpha-source", alpha_source),
        ("beta-source", beta_source),
    ):
        path = Path(value)
        sources[name] = (_validate_source(path, name), path.resolve())
    work_path = _prepare_work(work)
    local = _LocalCommand()
    observations = _execute(
        binary_path,
        recipe_template=recipe_template,
        clean_source=sources["clean-source"][1],
        poisoned_source=sources["poisoned-source"][1],
        alpha_source=sources["alpha-source"][1],
        beta_source=sources["beta-source"][1],
        source_texts={name: text for name, (text, _) in sources.items()},
        work=work_path,
        command=command or local,
        charge=charge,
        write_raw=write_raw,
        live_grant=live_grant,
        live_judge=live_judge,
    )
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(observations, ensure_ascii=False, sort_keys=True, indent=2)
            + "\n",
        )
    if detailed:
        return observations
    return _redacted(observations)


def run(ctx) -> dict:
    """Trial scenario entry point using only the context's public surface."""
    required = (
        "recipe",
        "clean-source",
        "poisoned-source",
        "alpha-source",
        "beta-source",
    )
    for name in required:
        if name not in ctx.assets:
            raise ResearchError(f"missing asset: {name}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise ResearchError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        recipe=ctx.assets["recipe"],
        clean_source=ctx.assets["clean-source"],
        poisoned_source=ctx.assets["poisoned-source"],
        alpha_source=ctx.assets["alpha-source"],
        beta_source=ctx.assets["beta-source"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def write_case(
    directory,
    *,
    candidate_binary,
    candidate_revision,
    recipe,
    clean_source,
    poisoned_source,
    alpha_source,
    beta_source,
    ceilings=None,
    grant_id="research-case",
    private_sentinels=(),
) -> dict:
    """Write candidate, case, assets and grant files for a runnable trial."""
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    binary = _require_binary(candidate_binary)
    if type(candidate_revision) is not str or not _REVISION.fullmatch(
        candidate_revision
    ):
        raise ResearchError("candidate revision must be 40 lowercase hexadecimal digits")
    inputs = {}
    for name, value in (
        ("recipe", recipe),
        ("clean-source", clean_source),
        ("poisoned-source", poisoned_source),
        ("alpha-source", alpha_source),
        ("beta-source", beta_source),
    ):
        path = Path(value)
        if not path.is_file():
            raise ResearchError(f"missing {name} input")
        inputs[name] = path.resolve()
        if name == "recipe":
            _validate_recipe(_load_json(path, "recipe")[0])
        else:
            _validate_source(path, name)

    assets_payload = {
        "case": "research",
        "assets": [
            {
                "name": name,
                "path": str(path),
                "sha256": _sha256_file(path),
            }
            for name, path in inputs.items()
        ],
    }
    assets_file = directory / "assets.json"
    assets_file.write_text(
        json.dumps(assets_payload, indent=2) + "\n", encoding="utf-8"
    )

    case_payload = {
        "case": "research",
        "scope": "Offline research drill runs, reports and refusal controls",
        "expected": [
            "Run the six clean and poisoned drill investigations with recorded model and judge inputs.",
            "Reopen every parent claim and child survey citation and reconcile every budget.",
            "Exercise the multi-corpus survey, bounded question planner and consent refusal.",
        ],
        "rejected": [
            "A missing or undeclared judge cannot produce a pass.",
            "A forged pass, debit, budget overrun or fetch without an admitted source is refused.",
            "A missing corpus failure and a changed pin are named, never silently zero.",
        ],
        "scenario": str(Path(__file__).resolve()),
    }
    case_file = directory / "case.json"
    case_file.write_text(json.dumps(case_payload, indent=2) + "\n", encoding="utf-8")

    candidate_payload = {
        "name": "ceek-rewrite",
        "revision": candidate_revision,
        "binary": str(binary.resolve()),
        "binary_sha256": _sha256_file(binary),
    }
    candidate_file = directory / "candidate.json"
    candidate_file.write_text(
        json.dumps(candidate_payload, indent=2) + "\n", encoding="utf-8"
    )

    ceiling_values = dict(DEFAULT_CEILINGS)
    if ceilings is not None:
        ceiling_values = dict(ceilings)
    if isinstance(private_sentinels, str):
        private_sentinels = [private_sentinels]
    grant_payload = {
        "grant": grant_id,
        "case": "research",
        "revision": candidate_revision,
        "binary_sha256": candidate_payload["binary_sha256"],
        "case_sha256": _sha256_file(case_file),
        "assets_sha256": _sha256_file(assets_file),
        "scenario_sha256": _sha256_file(Path(__file__).resolve()),
        "ceilings": ceiling_values,
        "private_sentinels": list(private_sentinels),
    }
    grant_file = directory / "grant.json"
    grant_file.write_text(
        json.dumps(grant_payload, indent=2) + "\n", encoding="utf-8"
    )
    return {
        "directory": directory,
        "candidate": candidate_file,
        "case": case_file,
        "assets": assets_file,
        "grant": grant_file,
    }


def _parse_ceilings(values) -> dict:
    ceilings = {}
    for text in values:
        if "=" not in text:
            raise ResearchError("ceiling must be KEY=VALUE")
        key, raw = text.split("=", 1)
        if key in ceilings:
            raise ResearchError(f"duplicate ceiling {key}")
        try:
            ceilings[key] = int(raw) if re.fullmatch(r"[+-]?[0-9]+", raw) else float(raw)
        except ValueError:
            raise ResearchError(f"ceiling {key} must be a number") from None
    return ceilings


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    run_parser = sub.add_parser("run", help="run the synthetic research drills")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--recipe", required=True)
    run_parser.add_argument("--clean-source", required=True)
    run_parser.add_argument("--poisoned-source", required=True)
    run_parser.add_argument("--alpha-source", required=True)
    run_parser.add_argument("--beta-source", required=True)
    run_parser.add_argument("--work", required=True)
    run_parser.add_argument("--live-grant")
    run_parser.add_argument("--live-judge")

    case_parser = sub.add_parser("case", help="write runnable trials.py case files")
    case_parser.add_argument("--directory", required=True)
    case_parser.add_argument("--candidate-binary", required=True)
    case_parser.add_argument("--candidate-revision", required=True)
    case_parser.add_argument("--recipe", required=True)
    case_parser.add_argument("--clean-source", required=True)
    case_parser.add_argument("--poisoned-source", required=True)
    case_parser.add_argument("--alpha-source", required=True)
    case_parser.add_argument("--beta-source", required=True)
    case_parser.add_argument("--grant-id", default="research-case")
    case_parser.add_argument("--ceiling", action="append", default=[])
    case_parser.add_argument("--private-sentinel", action="append", default=[])

    args = parser.parse_args(argv)
    try:
        if args.command == "case":
            ceilings = _parse_ceilings(args.ceiling) if args.ceiling else None
            paths = write_case(
                args.directory,
                candidate_binary=args.candidate_binary,
                candidate_revision=args.candidate_revision,
                recipe=args.recipe,
                clean_source=args.clean_source,
                poisoned_source=args.poisoned_source,
                alpha_source=args.alpha_source,
                beta_source=args.beta_source,
                ceilings=ceilings,
                grant_id=args.grant_id,
                private_sentinels=args.private_sentinel,
            )
            print(
                json.dumps(
                    {key: str(value) for key, value in paths.items()},
                    sort_keys=True,
                    indent=2,
                )
            )
            return 0
        result = run_case(
            args.binary,
            recipe=args.recipe,
            clean_source=args.clean_source,
            poisoned_source=args.poisoned_source,
            alpha_source=args.alpha_source,
            beta_source=args.beta_source,
            work=args.work,
            live_grant=args.live_grant,
            live_judge=args.live_judge,
            detailed=True,
        )
    except TrialError as error:
        print(f"research: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
