#!/usr/bin/env python3
"""auditor.py: the auditor's steps for the sealed twin (WHOLE_GAME.md sections 0c and 1). Every step prints what it
did and the hash of every artifact it made; nothing is hidden from the auditor, and nothing sealed is printed.

    auditor.py draw --seed SEED --dir SEALED_DIR
        court_twin.py and families.py into SEALED_DIR (a directory the working session is not told); prints and
        appends to whole-game/sealed-hashes.jsonl the sha256 of the twin, manifest and questions, and the counts.
    auditor.py install --dir SEALED_DIR [--corpus wg-twin]
        only when the base read has finished: copies the twin into the source directory, checks it with
        leak_check.py, installs it (bench.sh, model-free), and checks its windows hold the same documents as the
        base's (a moved boundary would make every later window miss).
    auditor.py diff --dir SEALED_DIR [--corpus wg-twin] [--base wg-base]
        the zero-dollar test of re-reading only what changed: the base's answers seed the twin's store, the twin
        is read with --asker replay (no model), and the windows that miss are compared with the prediction (the
        windows holding a document the manifest changed). Prints predicted, actual, each miss's documents and
        why, and the negative (no window without a changed document misses). Exit 1 on any difference.
    auditor.py read --dir SEALED_DIR [--corpus wg-twin]
        the twin's read: read.sh, from the base's answers, in the base read's server geometry.
    auditor.py arms --dir SEALED_DIR --runs N --noise X [--corpus wg-twin] [--budget-usd B]
        on the sealed questions and the twin: G (flash, the twin's graph), F and C (deepseek), N runs each; then
        decide.py, whose output (with its own sha256 and the deciding set's dated history) is the result. Every
        answers file is hashed into the record. X is gate 0 check 5's noise floor, measured by the working session
        as G's spread across repeated runs on the dev base (the placebo is a byte-identical copy of the base).

Interpreters: draw and diff run under ~/dev/cec-evidence/.venv-evidence/bin/python -I (lance), the read under the
target's debug ceek-enrich and bash. The twin and questions are paired by hash in sealed-hashes.jsonl.

The seal (oc-x94dkx, provisional auditor, 2026-11-13): the manifest and questions are kept by construction out of
the working session's reach; their hashes are public in sealed-hashes.jsonl, and a sealed result must re-hash to
match. If the working session opens them, the pilot is void.
"""
import argparse
import collections
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
E = pathlib.Path.home() / ".svrnmesh/bench-corpora/evidence-studies"
D = E / "test2-data"
SRC = E / "court/court-graph"
BASE = SRC / "whole-game-base.jsonl"
CEC = ROOT / "target/evidence/debug/ceek-enrich"
HASHES = HERE / "sealed-hashes.jsonl"
MEASURE = HERE / ".cache/recipe-measure.toml"


def sha(p):
    return hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()


def run(cmd, **kw):
    shown = [("<seed>" if i and str(cmd[i - 1]) == "--seed" else c) for i, c in enumerate(cmd)]
    print("+", " ".join(str(c) for c in shown), flush=True)
    return subprocess.run(cmd, check=True, **kw)


def windows(corpus):
    """[(window id, {document ids})] in order, from the corpus's chapters and its chunks."""
    import lance
    ix = D / "indexes" / corpus
    doc_of = {str(r["id"]): r["source_doc_id"] for r in
              lance.dataset(str(ix / "chunks.lance")).to_table(columns=["id", "source_doc_id"]).to_pylist()}
    return [(c["id"], {doc_of[str(k)] for k in c["chunk_ids"]})
            for c in json.load(open(ix / "chapters.json"))["chapters"]]


def base_finished(base):
    log = D / f"read-{base}.log"
    steps = [l for l in open(log) if l.startswith("STEP ")] if log.exists() else []
    return any(l.startswith("STEP build start") for l in steps) and steps[-1].startswith("STEP exit 0") \
        and (D / "enrichment" / base / "read-config.json").exists()


def outside_repo(d):
    if str(pathlib.Path(d).resolve()).startswith(str(ROOT.resolve())):
        sys.exit(f"{d} is inside the repository: git status would show its path and files to the working session")


def record(rec):
    rec = {"at": time.strftime("%Y-%m-%dT%H:%M:%S"), **rec}
    with open(HASHES, "a") as f:
        f.write(json.dumps(rec) + "\n")
    print(json.dumps(rec, indent=1))


def draw(a):
    outside_repo(a.dir)
    out = pathlib.Path(a.dir)
    out.mkdir(parents=True, exist_ok=True)
    # The seed is made here and written only to a mode-600 file in the sealed directory; it is never an argument
    # anyone types, and never printed (two draws were voided on 2026-11-13: one seed sent in a message, one echoed
    # by this script's command line and then quoted).
    import secrets
    seed = secrets.randbelow(2**31 - 1) + 1
    sf = out / "seed"
    sf.touch(mode=0o600)
    sf.write_text(f"{seed}\n")
    os.chmod(sf, 0o600)
    a.seed = seed
    run([sys.executable, str(HERE / "court_twin.py"), "--base", str(BASE), "--out", str(out), "--seed", str(a.seed),
         "--treatments", "999"], stdout=subprocess.DEVNULL)
    run([sys.executable, str(HERE / "families.py"), "--base", str(BASE), "--manifest", str(out / "manifest.json"),
         "--out", str(out / "questions.jsonl")])
    m = json.load(open(out / "manifest.json"))
    qs = [json.loads(l) for l in open(out / "questions.jsonl")]
    record({"step": "draw", "base_sha256": sha(BASE), "twin_sha256": sha(out / "twin.jsonl"),
            "manifest_sha256": sha(out / "manifest.json"), "questions_sha256": sha(out / "questions.jsonl"),
            "coverage": m["coverage"], "questions": len(qs), "treated": sum(1 for q in qs if q.get("treatment_id"))})


def install(a):
    if not base_finished(a.base):
        sys.exit(f"the base read ({a.base}) has not finished: read-{a.base}.log does not end in a finished build")
    out = pathlib.Path(a.dir)
    twin = SRC / f"{a.corpus}.jsonl"
    shutil.copy(out / "twin.jsonl", twin)
    print("twin", twin, sha(twin))
    MEASURE.parent.mkdir(exist_ok=True)
    run([sys.executable, str(HERE / "measure_recipe.py"), str(MEASURE)])
    run([sys.executable, str(HERE / "leak_check.py"), str(twin), str(MEASURE)])
    # installed and initialised only: the extract that bench.sh runs is a replay from the base's answers, with no
    # model, so it costs nothing; the read itself is `read`.
    #
    # The window settings come from the base's read-config, never a copy: bench.sh sets only SCHEMA itself, so
    # MAX_CLAIMS and SLIM_HEADER reach the read as ENV=VALUE arguments. Without them the twin's every window
    # prompt differs from the base's and the replay refuses all 236 (2026-11-15: install missed on the base's
    # own key 2899d41c, which all three settings reproduce).
    base_cfg = json.load(open(D / "enrichment" / a.base / "read-config.json"))
    window = sorted((k, v) for k, v in base_cfg.items() if k.startswith("SOVEREIGN_WINDOW_"))
    print("window settings from the base's read-config:", window)
    env = dict(os.environ, BENCH_RECIPE=str(MEASURE), BENCH_SEED=a.base, BENCH_ASKER="replay", BENCH_UNTIL="extract")
    log = pathlib.Path(a.dir) / "install.log"
    with open(log, "w") as f:
        r = subprocess.run(["bash", str(HERE.parent / "court-graph/bench.sh"), a.corpus, twin.name]
                           + [f"{k}={v}" for k, v in window], env=env, stdout=f, stderr=f)
    steps = [l for l in open(D / f"bench-{a.corpus}" / "run.log") if l.startswith("STEP ")]
    if not any(l.startswith("STEP install") for l in steps) or "STEP exit 0" not in "".join(steps[:4]):
        sys.exit(f"install or init failed (bench.sh exit {r.returncode}); see {D / f'bench-{a.corpus}' / 'run.log'}")
    b, t = windows(a.base), windows(a.corpus)
    if len(b) != len(t):
        sys.exit(f"windows: base {len(b)}, twin {len(t)}: the packing differs")
    moved = [b[i][0] for i in range(len(b)) if b[i] != t[i]]
    print(f"windows: base {len(b)}, twin {len(t)}; windows whose documents differ: {len(moved)} {moved[:10]}")
    if moved:
        sys.exit("the twin's windows are not the base's: every window after a moved boundary would be re-read")
    record({"step": "install", "corpus": a.corpus, "twin_installed_sha256": sha(twin), "recipe_sha256": sha(MEASURE),
            "install_log_sha256": sha(log), "windows": len(t)})


def diff(a):
    out = pathlib.Path(a.dir)
    m = json.load(open(out / "manifest.json"))
    changed = {d["id"] for t in m["treatments"] for d in t["changed_documents"]}
    wins = windows(a.corpus)
    # the base's answers are the windows it has read; a window it has not read cannot hit, so it is left out
    # the base's log may hold earlier reads of other corpora under the same name: only its last extract counts
    text = (D / f"read-{a.base}.log").read_text()
    text = text[text.rfind("STEP extract start"):]
    read = set(re.findall(r"chapter read chapter=(sec_\d+)", text))
    if len(read) < len(wins) and not a.partial:
        sys.exit(f"the base has read {len(read)} of {len(wins)} windows: a diff on part of the corpus is not the test "
                 f"(--partial runs it as a dry run)")
    predicted = {w for w, docs in wins if docs & changed}
    en = D / "enrichment" / a.corpus
    shutil.rmtree(en / "runs", ignore_errors=True)
    shutil.copy(D / "enrichment" / a.base / "answers.jsonl", en / "answers.jsonl")
    env = dict(os.environ, SOVEREIGN_DATA_DIR=str(D), NO_COLOR="1",
               RUST_LOG="info,corpus_engine::enrichment::pipeline::document_read=debug",
               SOVEREIGN_WINDOW_SCHEMA="1", SOVEREIGN_WINDOW_MAX_CLAIMS="20", SOVEREIGN_WINDOW_SLIM_HEADER="1")
    log = en / "replay-diff.log"
    with open(log, "w") as f:
        subprocess.run([str(CEC), "extract", a.corpus, "--full", "--asker", "replay"], env=env, stdout=f, stderr=f, cwd=ROOT)
    hit, miss, cur = set(), set(), None
    for line in open(log):
        m_ask = re.search(r"asking chapter=(sec_\d+)", line)
        if m_ask:
            cur = m_ask.group(1)
        elif re.search(r"chapter read chapter=(sec_\d+)", line):
            hit.add(re.search(r"chapter read chapter=(sec_\d+)", line).group(1))
        elif "no answer recorded" in line and cur:
            miss.add(cur)
    miss -= hit
    judged = read  # only windows the base has an answer for can be judged
    p, actual = predicted & judged, miss & judged
    docs_of = dict(wins)
    print(f"windows the base has read: {len(judged)} of {len(wins)}; predicted misses among them: {len(p)}; "
          f"actual: {len(actual)}")
    for w in sorted(actual | p):
        why = sorted(docs_of[w] & changed)
        print(f"  {w}: predicted {'miss' if w in p else 'hit'}, actual {'miss' if w in actual else 'hit'}; "
              f"changed documents {why[:4]}{' ...' if len(why) > 4 else ''}")
    neg = actual - p
    pos = p - actual
    print(f"negative (a window with no changed document misses): {len(neg)} {sorted(neg)[:10]}")
    print(f"a window holding a changed document that hit: {len(pos)} {sorted(pos)[:10]}")
    record({"step": "diff" + (" (partial, a dry run)" if len(judged) < len(wins) else ""), "corpus": a.corpus,
            "predicted": len(p), "actual": len(actual), "unexpected_misses": len(neg), "unexpected_hits": len(pos),
            "judged_windows": f"{len(judged)} of {len(wins)}", "log_sha256": sha(log)})
    if neg or pos:
        sys.exit(1)


def read_twin(a):
    en = D / "enrichment" / a.corpus
    shutil.rmtree(en / "runs", ignore_errors=True)
    shutil.copy(D / "enrichment" / a.base / "answers.jsonl", en / "answers.jsonl")
    run(["bash", str(HERE / "read.sh"), a.corpus], cwd=ROOT)
    print("read-config", json.load(open(en / "read-config.json"))["id"],
          "base", json.load(open(D / "enrichment" / a.base / "read-config.json"))["id"])


def noise_floor(dev_questions, files):
    """G's sampling noise on the dev base: the largest difference in verified rate between any two of N runs (the
    same N as the arms). The placebo's pipeline noise is checked apart from this: the placebo graph, built from a
    byte-identical copy of the base with the base's answers replayed, must have the base's atoms (its hash); then the
    placebo delta is this sampling noise alone."""
    sys.path.insert(0, str(HERE))
    import scorer
    docs, papers, cases = scorer.load(BASE)
    qs = [json.loads(l) for l in open(dev_questions)]
    rates = []
    for f in files:
        ans = {json.loads(l)["qid"]: json.loads(l) for l in open(f)}
        rates.append(sum(scorer.score(q, ans.get(q["qid"]), docs, papers, cases, "base")["verified"] for q in qs) / len(qs))
    return max(rates) - min(rates), rates


def arms_step(a):
    out = pathlib.Path(a.dir)
    qs, twin = out / "questions.jsonl", SRC / f"{a.corpus}.jsonl"
    rec = json.loads([l for l in open(HASHES) if '"step": "draw"' in l][-1])
    if sha(qs) != rec["questions_sha256"] or sha(twin) != rec["twin_sha256"]:
        sys.exit("the questions or the installed twin do not match the sealed draw's hashes")
    if not base_finished(a.corpus):
        sys.exit(f"the twin's read ({a.corpus}) has not finished: read-{a.corpus}.log does not end in a finished build")
    # the noise floor: the working session's number is checked against the runs it came from; the auditor's own
    # recomputation is the one used, and both are recorded
    files = a.noise_runs.split(",")
    # the floor is measured on dev questions, never the sealed ones: the files must differ, and no dev question may
    # be treated (dev questions are the base's own, drawn with no manifest). qids cannot tell them apart: both sets
    # are numbered by the same generator.
    if sha(a.noise_questions) == sha(qs) or any(json.loads(l).get("treatment_id") for l in open(a.noise_questions)):
        sys.exit("--noise-questions is, or holds, the sealed questions: the floor must come from the dev base")
    if len(files) != a.runs:
        sys.exit(f"the floor comes from {len(files)} runs and the arms make {a.runs}: the spread grows with N, so "
                 f"they must be the same N to compare")
    # pooled over base and placebo passes only when they are exchangeable: one graph (atoms hash) and one server
    # geometry, the arms' own; otherwise the floor is not pooled, and the record says why
    rows = [json.loads(l) for f in files for l in open(f)]
    graphs = {r.get("graph_sha256") for r in rows}
    geoms = {json.dumps(r.get("server"), sort_keys=True) for r in rows}
    if len(graphs) != 1 or len(geoms) != 1:
        sys.exit(f"the noise runs are not exchangeable: {len(graphs)} graphs, {len(geoms)} server geometries")
    mine, rates = noise_floor(a.noise_questions, files)
    noise = {"supplied": a.noise, "recomputed": round(mine, 4), "rates": [round(r, 4) for r in rates],
             "runs_sha256": {pathlib.Path(f).name: sha(f) for f in files}, "questions_sha256": sha(a.noise_questions)}
    print("noise floor", json.dumps(noise))
    props = json.load(urllib.request.urlopen("http://127.0.0.1:9799/props", timeout=30))
    server = {"build": props.get("build_info"), "model": props.get("model_path"), "slots": props.get("total_slots"),
              "n_ctx": (props.get("default_generation_settings") or {}).get("n_ctx")}
    print("answering server", json.dumps(server))
    if json.loads(next(iter(geoms))) != server:
        sys.exit("the noise runs ran under another server geometry than the arms will: the floor does not apply")
    noise["graph_sha256"] = next(iter(graphs))
    py = str(pathlib.Path.home() / "dev/cec-evidence/.venv-evidence/bin/python")
    files = {"G": [], "F": [], "C": []}
    for r in range(1, a.runs + 1):
        for arm, model in (("G", "flash"), ("F", "deepseek"), ("C", "deepseek")):
            f = out / f"{arm}-r{r}.jsonl"
            cmd = [py, "-I", str(HERE / "arms.py"), "--arm", arm, "--model", model, "--questions", str(qs),
                   "--source", str(twin), "--out", str(f), "--run", str(r), "--workers", "1" if arm == "G" else "8",
                   "--budget-usd", str(a.budget_usd)] + (["--corpus", a.corpus] if arm == "G" else [])
            with open(out / f"{arm}-r{r}.log", "w") as lg:
                subprocess.run(cmd, check=True, stdout=lg, stderr=lg)
            files[arm].append(str(f))
    per_run = {}
    for arm, fs in files.items():
        for f in fs:
            rows = [json.loads(l) for l in open(f)]
            per_run[pathlib.Path(f).name] = {"answers": len(rows), "errors": sum(1 for x in rows if x.get("error")),
                                            "unparsed": sum(1 for x in rows if not x.get("parsed"))}
            if arm == "G":
                off = [x["qid"] for x in rows if x.get("server") and x["server"] != server]
                if off:
                    sys.exit(f"{f}: {len(off)} G answers came from another server geometry than the recorded one")
    with open(out / "decide.log", "w") as lg:
        d = subprocess.run([sys.executable, str(HERE / "decide.py"), "--questions", str(qs), "--twin-source", str(twin),
                            "--G", ",".join(files["G"]), "--F", ",".join(files["F"]), "--C", ",".join(files["C"]),
                            "--noise", str(noise["recomputed"])], stdout=subprocess.PIPE, stderr=lg, text=True)
    (out / "decide.json").write_text(d.stdout)
    try:
        verdict = json.loads(d.stdout)
    except ValueError:
        verdict = {"verdict": f"decide.py did not give one JSON object (exit {d.returncode}); see decide.log"}
    record({"step": "arms", "draw_at": rec["at"], "questions_sha256": rec["questions_sha256"],
            "twin_sha256": rec["twin_sha256"], "manifest_sha256": rec["manifest_sha256"], "runs": a.runs,
            "noise": noise, "server": server, "cec_enrich_sha256": sha(CEC), "per_run": per_run,
            "answers_sha256": {pathlib.Path(f).name: sha(f) for v in files.values() for f in v},
            "decide_json_sha256": sha(out / "decide.json"), "decide_py_sha256": verdict.get("decide_py_sha256"),
            "verdict": verdict.get("verdict")})
    print(d.stdout)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    for name in ("draw", "install", "diff", "read", "arms"):
        p = sub.add_parser(name)
        p.add_argument("--dir", required=True)
        p.add_argument("--corpus", default="wg-twin")
        p.add_argument("--base", default="wg-base")
        # draw takes no seed: it makes one and keeps it out of every output
        if name == "arms":
            p.add_argument("--runs", type=int, default=2)
            p.add_argument("--noise", type=float, required=True, help="the working session's noise floor, checked")
            p.add_argument("--noise-runs", required=True, help="the dev-base G answer files it came from, comma-separated")
            p.add_argument("--noise-questions", required=True, help="the dev-base questions those runs answered")
            p.add_argument("--budget-usd", type=float, default=15.0)
        if name == "diff":
            p.add_argument("--partial", action="store_true", help="a dry run on the windows the base has read so far")
    a = ap.parse_args()
    {"draw": draw, "install": install, "diff": diff, "read": read_twin, "arms": arms_step}[a.cmd](a)


if __name__ == "__main__":
    main()
