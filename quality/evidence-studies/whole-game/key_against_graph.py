"""key_against_graph.py: the answer key's dissent/majority split against the stance the graph read from the papers.

    CEEK_BIN=... SOVEREIGN_DATA_DIR=... python3 key_against_graph.py wg-base [--json]

The key (families.py) calls a justice's vote a dissent when SCDB's `majority` is 1, else majority. The graph's
stance is what the papers say, read into a `vote` claim (`ceek-enrich ontology table <corpus> --json`). For every
SCDB justice vote in the corpus's cases this prints one class:
- silent: the graph has no vote claim for that justice in that case with a stance, split by the key's side
  (dissent or majority) and by whether the graph has a stance-less vote claim or none;
- agree: the key's dissent matches a graph `dissent`, or the key's majority matches no graph dissent of either kind;
- key dissent, graph part dissent / key majority, graph dissent / key dissent, graph no dissent / key majority,
  graph part dissent: a disagreement, each listed with its SCDB `vote` code and the graph's stances.

A disagreement is a question for the papers, not a verdict: the listed claim ids hold the quotes to read. The
counts are scoped to the votes the graph states a stance on; silence is counted, never matched (FINDINGS §40).
"""
import collections
import json
import os
import pathlib
import re
import subprocess
import sys

import csv

from families import SCDB, surname

PART = "concurrence in part and dissent in part"


def last(name):
    """The graph's justice name as the key's surname, folded."""
    return re.sub(r",? (Jr\.|II|III)$", "", name).split()[-1].lower().replace("'", "")


def main():
    args = [a for a in sys.argv[1:] if a != "--json"]
    if len(args) != 1:
        sys.exit(__doc__)
    cec = os.environ.get("CEEK_BIN") or sys.exit("CEEK_BIN names the ceek-enrich binary that reads the graph")
    table = json.loads(subprocess.run([cec, "ontology", "table", args[0], "--json"], check=True,
                                      capture_output=True, text=True).stdout)
    case_id = {r["name"]: r["attributes"].get("case_id") for r in table["records"] if r["type"] == "case"}
    stances = collections.defaultdict(lambda: collections.defaultdict(dict))
    voted = collections.defaultdict(set)  # justices with any vote claim in a case, stance or not
    for c in table["claims"]:
        f = c["fields"]
        if c["kind"] == "vote" and f.get("justice") and c["about"] in case_id:
            voted[case_id[c["about"]]].add(last(f["justice"]))
            if f.get("stance"):
                stances[case_id[c["about"]]][last(f["justice"])].setdefault(f["stance"], c["claim"])
    name = {v: k for k, v in case_id.items()}
    counts, silence, rows = collections.Counter(), collections.Counter(), []
    for r in csv.DictReader(open(SCDB, encoding="latin-1")):
        if r["caseId"] not in name:
            continue
        j = surname(r["justiceName"]).lower().replace("'", "")
        key = "dissent" if r["majority"] == "1" else "majority"
        g = stances[r["caseId"]].get(j, {})
        if not g:
            cls = "silent"
            # Split by the key's side: a silent key dissent bounds the reader's dissent gap; a silent
            # key majority may be a paper that never names the justice's join (unchecked, §40).
            silence[f"key {key}, " + ("vote claim without stance" if j in voted[r["caseId"]]
                                      else "no vote claim")] += 1
        elif key == "dissent":
            cls = "agree" if "dissent" in g else "key dissent, graph part dissent" if PART in g \
                else "key dissent, graph no dissent"
        else:
            cls = "key majority, graph dissent" if "dissent" in g else "key majority, graph part dissent" \
                if PART in g else "agree"
        counts[cls] += 1
        if cls not in ("agree", "silent"):
            rows.append({"class": cls, "case_id": r["caseId"], "case": name[r["caseId"]], "justice": j,
                         "scdb_majority": r["majority"], "scdb_vote": r["vote"], "graph": g})
    out = {"votes": sum(counts.values()), "stated": sum(counts.values()) - counts["silent"],
           "counts": dict(counts), "silent_by_key": dict(sorted(silence.items())), "disagreements": sorted(rows, key=lambda x: (x["class"], x["case_id"]))}
    if "--json" in sys.argv:
        print(json.dumps(out, indent=1))
        return
    print(f"{out['votes']} SCDB justice votes; the graph states a stance on {out['stated']}; {dict(counts)}")
    print(f"  silent, by the key's side: {out['silent_by_key']}")
    for x in out["disagreements"]:
        print(f"  {x['class']}: {x['case_id']} {x['case'][:50]} / {x['justice']} "
              f"(SCDB majority={x['scdb_majority']} vote={x['scdb_vote']}; graph {x['graph']})")


if __name__ == "__main__":
    main()
