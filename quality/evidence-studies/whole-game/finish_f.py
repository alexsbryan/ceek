#!/usr/bin/env python3
"""finish_f.py ANSWERS.jsonl --model deepseek --budget-usd X: finish F runs a budget cut off before their answer.

A run that ran out of a budget (calls, tokens or time) in arms.py before 8ee4f3e6 ended with no answer turn: its
last message is a tool call, and its answer is empty. The fixed harness asks, at that point, for the final answer.
Here the run's own saved transcript is sent again with that same ask, once, with no tools. That completes the
same trajectory the fixed harness would have taken; it does not re-run or re-roll the question, and no tokens the
run already spent are spent again on searching.

Rewrites ANSWERS.jsonl in place (the old file kept as .before-finish), marking each finished answer
`finished_from_transcript: true` with the finishing call's usage beside the run's.
"""
import argparse
import json
import pathlib
import shutil
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import arms  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("answers", type=pathlib.Path)
    ap.add_argument("--model", required=True, choices=list(arms.MODELS))
    ap.add_argument("--budget-usd", type=float, required=True)
    args = ap.parse_args()
    out = args.answers
    trace = {json.loads(l)["qid"]: json.loads(l) for l in open(out.with_suffix(".trace.jsonl"))}
    rows = [json.loads(l) for l in open(out)]
    m = arms.MODELS[args.model]
    ledger = arms.Ledger(out.with_suffix(".usage.jsonl"), args.budget_usd, m["rates"]) if m["key"] else None
    todo = [r for r in rows if r.get("arm") == "F" and not r.get("parsed") and not r.get("error")]
    print(f"{len(todo)} of {len(rows)} answers to finish")
    done = {}
    for r in todo:
        msgs = list(trace[r["qid"]]["messages"])
        last = msgs[-1]
        if last.get("role") != "assistant" or not last.get("tool_calls"):
            print(f"{r['qid']}: last turn is not a cut-off tool call; left as is")
            continue
        # the cut-off turn's tool calls were never answered; drop that turn, as the fixed harness would have
        # asked before it, then ask for the answer
        msgs = msgs[:-1] + [{"role": "user", "content": "The budget is used up. Give your final answer now, from what "
                                                         "you have found, as the JSON object asked for."}]
        t0 = time.time()
        o = arms.chat(args.model, msgs, ledger=ledger, purpose=f"F finish {r['qid']}")
        a = arms.last_json(o["choices"][0]["message"].get("content")) or {}
        done[r["qid"]] = dict(r, value=a.get("value"), absent=bool(a.get("absent")), coverage=a.get("coverage"),
                              cites=a.get("cites") or [], parsed=bool(a), finished_from_transcript=True,
                              finish_usage=o.get("usage"), finish_seconds=round(time.time() - t0, 1),
                              finish=o["choices"][0].get("finish_reason"))
        print(f"{r['qid']}: {done[r['qid']]['value']!r} cites={len(done[r['qid']]['cites'])}", flush=True)
    shutil.copy(out, out.with_suffix(".jsonl.before-finish"))
    with open(out, "w") as f:
        for r in rows:
            f.write(json.dumps(done.get(r["qid"], r), ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()
