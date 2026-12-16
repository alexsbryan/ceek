#!/usr/bin/env python3
"""leak_check.py SOURCE.jsonl RECIPE.toml: the key never enters the source (WHOLE_GAME.md section 0a, check 11).

Every family names the table its key comes from (families.py: SCDB's justice-centred table). Neither
the recipe nor the source may carry it, or anything built from it:
1. the recipe reads no table file (`source = { file = ... }`): the court measurement's kinds are all read
   from the documents, so any table is a key table until a family says otherwise;
2. every person a document lists (`people`, `bench`) is one the case's own documents give: an opinion's
   author or joiner, or a speaker at argument. SCDB's roster names justices who neither wrote nor spoke
   (Brennan in 1957-125), so a roster-built source fails here.

Exit 0 with the counts, or 1 naming each violation. Watched failing on the plant: all-named.jsonl, built
with --roster, and court-graph/recipe.toml, which reads votes.csv.
"""
import json
import re
import sys
import tomllib


def handles(field):
    return set(re.findall(r"<([^>]+)>", field or ""))


def main():
    src, recipe = sys.argv[1], sys.argv[2]
    bad = []
    r = tomllib.load(open(recipe, "rb"))
    for t in r.get("enrichment", {}).get("ontology", {}).get("types", []):
        f = (t.get("source") or {}).get("file")
        if f:
            bad.append(f"recipe: kind `{t['name']}` reads the table {f}")
    rows = [json.loads(l) for l in open(src)]
    own = {}
    for d in rows:
        if d["kind"] == "opinion" or (d["kind"] == "utterance" and d.get("role") == "justice"):
            own.setdefault(d["case_id"], set()).update(handles(d.get("people")))
    listed = 0
    for d in rows:
        for field in ("people", "bench"):
            hs = handles(d.get(field))
            listed += len(hs)
            extra = hs - own.get(d["case_id"], set())
            justices = {h for h in extra if h.endswith("@justice.scotus")}
            if justices:
                bad.append(f"{d['id']}.{field}: {sorted(justices)[:3]} neither wrote nor spoke in {d['case_id']}")
    if bad:
        print(f"LEAK: {len(bad)} violations"); [print(" ", b) for b in bad[:12]]
        sys.exit(1)
    print(f"no key table in the recipe; {listed} listed people over {len(rows)} documents, each given by the case's own documents")


if __name__ == "__main__":
    main()
