#!/usr/bin/env python3
"""decide.py: the pilot's decision rule (WHOLE_GAME.md section 0c), as code, written before any G answer exists.

    decide.py --questions Q.jsonl --twin-source TWIN.jsonl --base-source BASE.jsonl
              --G G1.jsonl[,G2...] --F F1.jsonl[,...] --C C1.jsonl[,...]
              [--placebo-G P1.jsonl[,...]] [--placebo-source PLACEBO.jsonl] [--seed 0]

Each arm may have several runs (N). A question counts as verified for an arm only if every run verifies it
(WHOLE_GAME section 5: N runs, all required). Scoring is scorer.py's, on the twin.

In order:
1. Stop and repair:
   - C verifies over 10% of the twin's treated questions;
   - or G's placebo delta (placebo minus base verified rate, on the same questions) lies outside the noise
     floor, which is given with --noise (from gate 0 check 5).
2. (Re-cut is check 7's, on dev; this script does not see dev.)
3. On the twin's treated questions of the deciding families (deciding.json's last entry; since 2026-11-15 dissents-across
   and authors-across, the multi-hop families being out of scope by pre-registered cause 3):
   d = verified(G) - verified(R), where R is whichever of F and C verifies more there. Paired bootstrap over
   questions, 10,000 draws, 95% interval:
   - win: the interval above zero, and at most one stale answer from G on the stale-checked questions (the treated
     questions of the deciding and out-of-scope families, every one of which G must have answered; a count,
     reported with its n);
   - loss: the interval below zero;
   - no result: the interval contains zero; underpowered if the point estimate is positive, no signal if not.
The deciding set's size is printed beside the verdict. Families the entry names out of scope are scored per arm and
reported beside it, outside the verdict. For list answers, each arm's precision and recall against the key are reported
as diagnostics, never a gate.
"""
import argparse
import json
import pathlib
import random
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import scorer  # noqa: E402

# The deciding set is a dated record, not a constant: deciding.json's last entry is the set at G's read, and its
# whole history (each cut, when and why) is printed with the verdict, so a set that changed before G was read is a
# fact with a time, not a sentence in prose (oc-x94dkx).
DECIDING_FILE = pathlib.Path(__file__).resolve().parent / "deciding.json"


def runs(paths, qs, source, variant):
    docs, papers, cases = scorer.load(source)
    out = []
    for p in paths.split(","):
        ans = {}
        for l in open(p):
            a = json.loads(l)
            ans[a["qid"]] = a
        out.append({q["qid"]: scorer.score(q, ans.get(q["qid"]), docs, papers, cases, variant) for q in qs})
    return out


def all_verified(rs, qid):
    return all(r[qid]["verified"] for r in rs)


def any_stale(rs, qid):
    return any(r[qid].get("stale") for r in rs)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--questions", required=True)
    ap.add_argument("--twin-source", required=True)
    ap.add_argument("--G", required=True)
    ap.add_argument("--F", required=True)
    ap.add_argument("--C", required=True)
    ap.add_argument("--placebo-G")
    ap.add_argument("--placebo-source")
    ap.add_argument("--base-G")
    ap.add_argument("--base-source")
    ap.add_argument("--noise", type=float, help="gate 0 check 5's noise floor on the verified rate")
    ap.add_argument("--seed", type=int, default=0)
    args = ap.parse_args()
    qs = [json.loads(l) for l in open(args.questions)]
    treated = [q for q in qs if q.get("treatment_id")]
    G = runs(args.G, qs, args.twin_source, "twin")
    F = runs(args.F, qs, args.twin_source, "twin")
    C = runs(args.C, qs, args.twin_source, "twin")
    import hashlib
    report = {"decide_py_sha256": hashlib.sha256(pathlib.Path(__file__).read_bytes()).hexdigest(),
              "questions": len(qs), "treated": len(treated)}

    # 1. stop and repair
    c_rate = sum(all_verified(C, q["qid"]) for q in treated) / max(1, len(treated))
    report["C_verified_on_treated"] = round(c_rate, 3)
    stop = []
    if c_rate > 0.10:
        stop.append(f"C verifies {c_rate:.2f} of the treated questions (> 0.10): the twin or its keys leak")
    if args.placebo_G:
        if args.noise is None or not args.base_G:
            stop.append("placebo given without --noise and --base-G: the placebo check cannot be judged")
        else:
            P = runs(args.placebo_G, qs, args.placebo_source, "base")
            Bz = runs(args.base_G, qs, args.base_source, "base")
            delta = (sum(all_verified(P, q["qid"]) for q in qs) - sum(all_verified(Bz, q["qid"]) for q in qs)) / len(qs)
            report["G_placebo_delta"] = round(delta, 3)
            if abs(delta) > args.noise:
                stop.append(f"G's placebo delta {delta:+.3f} exceeds the noise floor {args.noise}")
    else:
        report["placebo"] = "not run: the verdict below is provisional until it is"
    if stop:
        report["verdict"] = "STOP AND REPAIR: " + "; ".join(stop)
        print(json.dumps(report, indent=1))
        return

    # 3. the read
    history = json.load(open(DECIDING_FILE))["history"]
    DECIDING = set(history[-1]["families"])
    report["deciding_set_at_read"] = history[-1]
    report["deciding_set_history"] = history
    report["re_cuts_used"] = sum(1 for h in history if h.get("kind") == "cut")
    dec = [q for q in treated if q["family"] in DECIDING]
    report["deciding_treated"] = {f: sum(1 for q in dec if q["family"] == f) for f in sorted(DECIDING)}
    # the families out of scope by pre-registration: run and reported per arm, never in the verdict
    out = set(history[-1].get("out_of_scope") or [])
    # worded as the harness's limit, not a judgment of G: never "failed" or "excluded" (oc-x94dkx)
    report["out_of_scope_not_in_verdict"] = {
        "label": "out of scope by construction; not in the verdict",
        "families": {
            fam: {"treated": len(fq), "asked_of_G_and_F": f"{len(fq)} of {len(fq)} treated (the arms are run on every treated question of these families)",
                  **{arm: f"{sum(all_verified(A, q['qid']) for q in fq)}/{len(fq)}" for arm, A in (("G", G), ("F", F), ("C", C))}}
            for fam in sorted(out) for fq in [[q for q in treated if q["family"] == fam]]}}
    # For list answers, precision and recall against the key, beside the verified rate and never a gate: a strict-subset
    # answer (some of the key, none wrong) reads as one failure in a rate, and on dev G named 24 of 62 key cases with 0
    # wrong on its 10 wrong dissents-across lists, which no verified rate shows (oc-x94dkx, 2026-11-16, before any arm
    # ran; deciding.json's 'diagnostic' entry). Pooled over the arm's runs; an absent or missing answer names nothing.
    def pr(A, fq):
        hit = named = keyed = subset = 0
        for r in A:
            for q in fq:
                val, key = set(r[q["qid"]].get("value") or []), set(scorer.key_canon(q, q["key_twin"]))
                hit, named, keyed = hit + len(val & key), named + len(val), keyed + len(key)
                subset += bool(val) and val < key
        return {"precision": f"{hit}/{named}", "recall": f"{hit}/{keyed}", "strict_subsets": f"{subset}/{len(fq) * len(A)}",
                "runs": len(A)}
    report["list_diagnostics"] = {
        "label": "for list families, precision and recall are reported beside the verified rate, as diagnostics, "
                 "because a strict-subset answer reads as one failure in a rate; never a gate",
        "families": {fam: {arm: pr(A, fq) for arm, A in (("G", G), ("F", F), ("C", C))}
                     for fam in sorted(DECIDING | out)
                     for fq in [[q for q in treated if q["family"] == fam and q["answer_type"] in ("names", "cases")]] if fq}}
    if not dec:
        report["verdict"] = "NO RESULT: no treated deciding question"
        print(json.dumps(report, indent=1))
        return
    g = [int(all_verified(G, q["qid"])) for q in dec]
    f = [int(all_verified(F, q["qid"])) for q in dec]
    c = [int(all_verified(C, q["qid"])) for q in dec]
    rival, r = ("F", f) if sum(f) >= sum(c) else ("C", c)
    d = [a - b for a, b in zip(g, r)]
    rng = random.Random(args.seed)
    boots = sorted(sum(d[rng.randrange(len(d))] for _ in d) / len(d) for _ in range(10000))
    lo, hi, point = boots[250], boots[9749], sum(d) / len(d)
    # Staleness is checked on the treated questions G is asked (the deciding and out-of-scope families), and G must
    # have answered every one of them in every run: runs() scores a missing answer as "no answer", never stale, so a
    # G that answered 48 of 197 would otherwise report 0 of 197 and pass the win's stale <= 1 trivially (oc-x94dkx,
    # 2026-11-15, before any arm ran; deciding.json's stale_checked).
    asked_fams = DECIDING | out
    stale_checked = [q for q in treated if q["family"] in asked_fams]
    for path in args.G.split(","):
        have = {json.loads(l)["qid"] for l in open(path)}
        missing = [q["qid"] for q in stale_checked if q["qid"] not in have]
        if missing:
            sys.exit(f"G run {path} has no answer for {len(missing)} stale-checked question(s), first {missing[0]}: "
                     "a missing G answer is a failure of the arm, not a 'no answer'")
    stale = sum(any_stale(G, q["qid"]) for q in stale_checked)
    report.update({"rival": rival, "G_verified": f"{sum(g)}/{len(g)}", f"{rival}_verified": f"{sum(r)}/{len(r)}",
                   "difference": round(point, 3), "interval_95": [round(lo, 3), round(hi, 3)],
                   "G_stale": f"{stale} of {len(stale_checked)} stale-checked",
                   "G_stale_unknown": f"the other {len(treated) - len(stale_checked)} treated questions were not asked of G, "
                                      "so their staleness is unknown, not zero"})
    if lo > 0 and stale <= 1:
        v = "WIN"
    elif lo > 0:
        v = f"NOT A WIN: the interval is above zero but G gave {stale} stale answers (at most 1 allowed)"
    elif hi < 0:
        v = "LOSS"
    elif point > 0:
        v = "NO RESULT, underpowered: a positive estimate whose interval contains zero"
    else:
        v = "NO RESULT, no signal: the estimate is zero or below"
    report["verdict"] = v
    print(json.dumps(report, indent=1))


if __name__ == "__main__":
    main()
