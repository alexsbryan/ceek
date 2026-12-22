"""Check the ceek-breadth plan offline, or verify the frozen candidate at queue HEAD."""

import argparse
import re
import subprocess
import sys
import tomllib

from progress import PREFIX, ROOT, git, snapshot

QUEUE = "ralph/next/ceek-breadth/"
STATE = QUEUE + "STATE.md"
PLAN = tomllib.loads((ROOT / PREFIX / "milestones.toml").read_text())
CASES = [
    *tomllib.loads((ROOT / PREFIX / "acceptance.toml").read_text())["case"],
    "architecture",
    "release",
]
TRIALS = {
    "data": "reader sep mail quic llama congress cityhall portability".split(),
    "web": ["research"],
    "drb1": ["drb1"],
    "drb2": ["drb2"],
}
ROW = re.compile(r"- \[(.)\] (\S+)(?: ([0-9a-f]{7,40}))? — depends \[([^\]]*)\] — (.*)")


def require(ok, why):
    if not ok:
        raise ValueError(why)


def rows(state):
    for line in state.splitlines():
        if line.startswith("- ["):
            match = ROW.fullmatch(line)
            require(match, f"invalid row: {line[:60]}")
            yield match.groups()


def validate(state):
    deps, owned, bodies = {}, {}, {}
    batch = set()
    audit = None
    for _, name, _, inputs, body in rows(state):
        require(name not in deps, f"duplicate {name}")
        deps[name] = set(inputs.split(", ")) if inputs else set()
        bodies[name] = body
        if name.startswith("HUMAN-"):
            continue
        paths = body.partition(" — Own ")[2].removeprefix("only ").partition(". ")[0]
        require(paths, f"{name} has no assigned files")
        owned[name] = set(paths.replace(" and ", ", ").split(", "))
        if name.startswith("REVIEW-audit-"):
            require(batch and batch <= deps[name], f"{name} misses preceding work")
            audit = name
            batch.clear()
        elif not name.startswith("REVIEW-"):
            require(not audit or audit in deps[name], f"{name} bypasses {audit}")
            batch.add(name)
            require(len(batch) <= 4, f"missing audit before {name}")
    require(not batch, "unaudited work")
    require(sorted(sum(PLAN["milestones"].values(), [])) == sorted(deps), "assign every row once")

    graph = {}
    while waiting := deps.keys() - graph.keys():
        ready = [k for k in waiting if deps[k] <= graph.keys()]
        require(ready, f"cycle or missing prerequisite: {sorted(waiting)}")
        for k in ready:
            graph[k] = deps[k].union(*(graph[p] for p in deps[k]))
    require(graph.get("REVIEW-close") == set(deps) - {"REVIEW-close"}, "work outside final review")
    for name, files in owned.items():
        for peer in owned.keys() - graph[name] - {name}:
            overlap = files & owned[peer]
            require(not overlap or name in graph[peer], f"{peer} and {name} both own {overlap}")

    for os in ("fedora", "macos"):
        smoke = "REVIEW-smoke-" + os
        require(
            bodies[smoke].startswith(f"needs [{os}] — ") and smoke in graph["REVIEW-pin"],
            f"unbound {smoke}",
        )
        name = "REVIEW-build-" + os
        require(
            bodies[name].startswith(f"needs [{os}] — ") and "REVIEW-pin" in graph[name],
            f"unbound {name}",
        )
        require(name in graph["REVIEW-cert-release"], f"release skips {name}")
    reviews = PLAN["certifies"]
    require(
        len(CASES) == 17 and sorted(sum(reviews.values(), [])) == sorted(CASES), "assign each check once"
    )
    for review, checks in reviews.items():
        require(review in deps["REVIEW-close"] and "REVIEW-pin" in graph[review], f"unbound {review}")
        require(
            owned[review] == {f"{PREFIX}proofs/{c}.toml" for c in checks},
            f"incorrect receipts for {review}",
        )
        for trial, cases in TRIALS.items():
            if set(checks).intersection(cases):
                gate = "HUMAN-" + trial
                require(
                    gate in graph[review] and "REVIEW-pin" in graph[gate], f"{review} bypasses {gate}"
                )
    return graph


def signoff(tip, state):
    landed = []
    for mark, name, commit, _, _ in rows(state):
        require(mark == "x" or name == "REVIEW-close", f"{name} still open")
        landed.append(dict(row=name, state="landed" if mark == "x" else "pending", commit=commit or ""))

    commits = {row["row"]: row["commit"] for row in landed}

    def read(path, reviewer=None):
        data = git("show", f"{tip}:{path}")
        if reviewer:
            commit = commits[reviewer]
            require(commit, f"no landing for {reviewer}")
            git("merge-base", "--is-ancestor", commit, tip)
            require(data == git("show", f"{commit}:{path}"), f"{path} changed after review")
        return tomllib.loads(data.decode())

    pin = PREFIX + "candidate.toml"
    candidate = read(pin, "REVIEW-pin")
    revision = candidate["revision"]
    require(re.fullmatch("[0-9a-f]{40}", revision), "invalid candidate")
    git("merge-base", "--is-ancestor", revision, commits["REVIEW-pin"])
    require(git("rev-parse", revision + "^{tree}").decode().strip() == candidate["tree"], "wrong tree")
    allowed = {STATE, pin, "rewrite/audits/completion.md"}
    for trial in [*TRIALS, "macos", "fedora"]:
        if trial in TRIALS:
            path, digest = f"{PREFIX}evidence/{trial}.toml", "artifact_sha256"
        else:
            path, digest = f"rewrite/audits/build-{trial}.toml", "binary_sha256"
        record = read(path, None if trial in TRIALS else "REVIEW-build-" + trial)
        require(
            record["revision"] == revision and re.fullmatch("[0-9a-f]{64}", record[digest]),
            f"stale or invalid {path}",
        )
        allowed.add(path)
    for review, checks in PLAN["certifies"].items():
        for case in checks:
            path = f"{PREFIX}proofs/{case}.toml"
            require(read(path)["review"] == review, f"wrong reviewer for {case}")
            allowed.add(path)
    drift = (
        set(git("diff", "--no-renames", "--name-only", revision, tip).decode().splitlines()) - allowed
    )
    require(not drift, f"changes after freeze: {sorted(drift)}")
    result = snapshot(dict(at=tip, rows=landed))["program"]
    require(result.get(revision, {}).get("done"), "missing, stale or unsuccessful checks")
    return revision


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--signoff", action="store_true")
    try:
        if parser.parse_args().signoff:
            tip = git("rev-parse", "HEAD").decode().strip()
            state = git("show", f"{tip}:{STATE}").decode()
            validate(state)
            print("17 of 17 passed at", signoff(tip, state))
        else:
            graph = validate((ROOT / STATE).read_text())
            print(f"{len(graph)} rows reach REVIEW-close, {len(CASES)} checks assigned")
    except (KeyError, TypeError, OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"route blocked: {error}")
