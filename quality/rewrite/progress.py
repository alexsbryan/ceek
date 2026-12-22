"""Two independent counts at one Eutropia tip. Python 3.11+, standard library."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
PREFIX = "quality/rewrite/"
REGISTRY = "9370f77682f678baebd57a4def6baa37f3595be32cdabaf338c1a445786f5572"
CONTRACT = "f2b1bea9a50b882356fee69a3304c296641d6c0074053913dfc269a5f6579b96"
VERDICTS = ("passed", "failed", "could not judge", "never ran")


def ratio(n, total):
    return dict(completed=n, total=total, percent=round(n * 100 / total, 1))


def delivery(plan, rows):
    assigned = [key for group in plan.values() for key in group]
    if not rows or not all(plan.values()) or sorted(assigned) != sorted(rows):
        raise ValueError("assign every row exactly once to a nonempty milestone")

    def count(ids):
        return ratio(sum(rows[key]["state"] == "landed" for key in ids), len(ids))

    return dict(total=count(rows), milestones={k: count(v) for k, v in plan.items()})


def case_result(proof, rows):
    fields = ("review", "revision", "command", "positive", "negative", "verdict")
    if not all(isinstance(proof.get(k), str) and proof[k].strip() for k in fields):
        raise ValueError("missing or blank receipt field")
    reviewer = proof["review"]
    if not reviewer.startswith("REVIEW-") or rows[reviewer]["state"] != "landed":
        raise ValueError("receipt requires a landed review")
    if not re.fullmatch("[0-9a-f]{40}", proof["revision"]) or proof["verdict"] not in VERDICTS:
        raise ValueError("invalid revision or verdict")
    return proof["verdict"]


def paired(name, proof, registry):
    case = registry["case"][name]
    if proof["control"] != registry["ceek"] or proof["tasks"] != case["tasks"]:
        return False
    if not all(proof[key] is True for key in ("equal_budgets", "final_pairs", "valid_judge")):
        return False
    if name == "drb1":
        if proof["query_sha256"] != case["query_sha256"]:
            return False
        higher, lower = ("race", "citation_accuracy", "coverage"), ("unknown_rate",)
    else:
        if proof["competitor_reported"] is not True:
            return False
        higher, lower = ("total_score",), ("blocked_rate",)
    for key in higher + lower:
        baseline, candidate = proof["current"][key], proof["candidate"][key]
        for value in (baseline, candidate):
            if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
                return False
            if key not in ("race", "total_score") and value > 1:
                return False
        worse = candidate < baseline if key in higher else candidate > baseline
        if worse:
            return False
    return True


def program(registry, proofs, rows):
    checks = [*registry["case"], "architecture", "release"]
    if len(checks) != 17 or len(set(checks)) != 17:
        raise ValueError("v1 requires exactly 15 registered cases plus architecture and release")
    results = {}
    for name, proof in proofs.items():
        if name not in checks:
            raise ValueError(f"unregistered proof {name}")
        verdict = case_result(proof, rows)
        if name in ("drb1", "drb2") and verdict == "passed" and not paired(name, proof, registry):
            raise ValueError(f"{name} receipt claims a pass outside the fixed comparison")
        results.setdefault(proof["revision"], {})[name] = verdict
    output = {}
    for revision, found in (results or {"unassessed": {}}).items():
        cases = {key: found.get(key, "no receipt") for key in checks}
        passed = sum(v == "passed" for v in cases.values())
        output[revision] = {**ratio(passed, len(checks)), "done": passed == len(checks), "cases": cases}
    return output


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def snapshot(queue):
    tip = queue["at"]
    rows = {r["row"]: r for r in queue["rows"]}
    if len(rows) != len(queue["rows"]):
        raise ValueError("duplicate queue row")

    def read(name, revision=tip):
        return git("show", f"{revision}:{PREFIX}{name}")

    manifest = read("acceptance.toml")
    for raw, expected in [(manifest, REGISTRY), (read("DONE.md"), CONTRACT)]:
        if hashlib.sha256(raw).hexdigest() != expected:
            raise ValueError("the v1 criteria changed. A new version requires an operator decision")
    plan = tomllib.loads(read("milestones.toml").decode())["milestones"]
    proofs = {}
    for path in git("ls-tree", "-r", "--name-only", tip, "--", PREFIX + "proofs/").decode().splitlines():
        if not path.endswith(".toml"):
            continue
        name = Path(path).stem
        if path != f"{PREFIX}proofs/{name}.toml":
            raise ValueError(f"unexpected proof path {path}")
        data = git("show", f"{tip}:{path}")
        proof = tomllib.loads(data.decode())
        case_result(proof, rows)
        review = rows[proof["review"]]["commit"]
        if not re.fullmatch("[0-9a-f]{7,40}", review):
            raise ValueError(f"invalid landing commit for {name}")
        git("merge-base", "--is-ancestor", proof["revision"], review)
        git("merge-base", "--is-ancestor", review, tip)
        if (
            data != git("show", f"{review}:{path}")
            or read("acceptance.toml", proof["revision"]) != manifest
        ):
            raise ValueError(f"{name} receipt or acceptance criteria changed since review")
        proofs[name] = proof
    return dict(
        at=tip,
        delivery=delivery(plan, rows),
        rows={k: v["state"] for k, v in rows.items()},
        program=program(tomllib.loads(manifest.decode()), proofs, rows),
    )


def display(report):
    def line(label, score):
        print(f"{label:<34} {score['completed']:>2}/{score['total']:<2}  {score['percent']:>5.1f}%")

    print("ceek-breadth at", report["at"][:12])
    line("Queue rows landed", report["delivery"]["total"])
    for name, score in report["delivery"]["milestones"].items():
        line("  " + name, score)
    for state in sorted(set(report["rows"].values()) - {"pending", "landed"}):
        print(state, ", ".join(k for k, v in report["rows"].items() if v == state))
    for revision, score in report["program"].items():
        line("Program v1" if revision == "unassessed" else "Program v1 at " + revision[:12], score)
        for verdict in (*VERDICTS, "no receipt"):
            names = [k for k, v in score["cases"].items() if v == verdict]
            if names:
                print(" ", verdict, ", ".join(names))
        print("  DONE" if score["done"] else "  OPEN")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    try:
        status = subprocess.check_output([ROOT / "scripts/ceek-workers", "status", "--json"], cwd=ROOT)
        (queue,) = [q for q in json.loads(status)["queues"] if q["label"] == "ceek-breadth"]
        report = snapshot(queue)
        if args.json:
            print(json.dumps(report, indent=2))
        else:
            display(report)
    except (KeyError, TypeError, OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"could not judge progress: {error}")
