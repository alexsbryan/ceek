#!/usr/bin/env python3
"""court_twin.py: a counterfactual twin of a court source, and its placebo (WHOLE_GAME.md section 0c).

    court_twin.py --base SOURCE.jsonl --out DIR --seed SEED [--treatments N] [--recipe recipe.toml]

Treatment `justice-swap` (layer: attribution, cost class: reread-windows): in one case, two justices who
both sat, one in the majority and one dissenting, exchange names in every document of that case, and in
every metadata field. Their votes swap, as does any authorship between them, and so do their turns at
argument. The twin stays a plausible case: the same people sat, and the same words were said.

The rules, all from the source itself, with no model:
- who sat, and how each voted, is read by the recipe's own vote rules (the regexes the engine's rule reader
  runs), never from SCDB, whose data is the key and never enters the source;
- a justice's name variants are the ones the source gives: the `people` field, plus the surname in title
  case and upper case;
- the Chief Justice is never swapped: he is named by title ("THE CHIEF JUSTICE"), which a swap of names
  cannot keep consistent;
- a surname that also occurs lowercase in the case's texts ("white", "black") is never swapped, because a
  word cannot be told from the name;
- each case gets at most one treatment, and pairs are drawn at random by --seed.

The verifier, run for every treatment, and failing loudly:
1. The swap is its own inverse: applying it to the twin gives back the base, byte for byte. So base and
   twin differ only in the swapped names.
2. Read back with the recipe's vote rules, the twin's votes equal the base's with the two justices
   exchanged, and none of the base's statements remain.
3. Documents outside the treated cases are byte-identical to the base.

Writes DIR/twin.jsonl, DIR/placebo.jsonl (a byte-identical copy, the noise floor), and DIR/manifest.json
(every treatment: id, layer, cost class, case, pair, changed documents with their sha256 before and after,
replacement counts, and the twin's expected votes). The manifest is the twin's answer key; the auditor holds
it, and draws the real twin with a seed the working session does not see.
"""
import argparse
import hashlib
import json
import pathlib
import random
import re
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
RECIPE = HERE.parent / "court-graph/recipe.toml"
SCDB_JUSTICE = pathlib.Path.home() / (".svrnmesh/bench-corpora/evidence-studies/court/scdb-2026-01/"
                                     "justice-centered-citation.csv.zip.unzipped/SCDB_2026_01_justiceCentered_Citation.csv")


def surname(code):
    """SCDB's justiceName (HHBurton, JMHarlan2, SDOConnor) as a surname: lean/test2/make_cases.py's
    surname(), copied because that module needs pylance at import."""
    if code == "SDOConnor":
        return "O'Connor"
    m = re.match(r"^[A-Z]*?([A-Z][a-z]*(?:[A-Z][a-z]+)?)\d*$", code)
    run = re.match(r"^[A-Z]+", code).group(0)
    return re.sub(r"\d+$", "", code[len(run) - 1:]) if m else code


def scdb_votes(path):
    """{caseId: {surname: 'majority'|'dissent'}} from SCDB (majority: 2 = in the majority, 1 = dissent).
    This is the publisher's key. It never enters the source, and the twin's key is it with the pair swapped."""
    import csv
    out = {}
    for r in csv.DictReader(open(path, encoding="latin-1")):
        if r["majority"] in ("1", "2"):
            out.setdefault(r["caseId"], {})[surname(r["justiceName"])] = "dissent" if r["majority"] == "1" else "majority"
    return out


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


def vote_rules(recipe_path):
    """The recipe's rules for the `vote` kind, as compiled Python regexes (the same patterns the engine runs)."""
    recipe = tomllib.loads(pathlib.Path(recipe_path).read_text())
    for t in recipe["enrichment"]["ontology"]["types"]:
        if t.get("name") == "vote":
            out = []
            for r in t.get("rules", []):
                out.append((r["id"], re.compile(r["pattern"]), r["each"]["group"],
                            re.compile(r["each"]["item"]), r["fields"]["stance"],
                            set(r.get("documents", {}).get("kind", []))))
            return out
    raise SystemExit("no vote kind in the recipe")


def read_votes(docs, rules):
    """{surname: set(stances)} as the recipe's rules read them from these documents."""
    votes = {}
    for d in docs:
        for rid, pat, group, item, stance, kinds in rules:
            if kinds and d.get("kind") not in kinds:
                continue
            for m in pat.finditer(d.get("text") or ""):
                for it in item.finditer(m.group(group) or ""):
                    name = it.groupdict().get("value")
                    if name:
                        votes.setdefault(name.title(), set()).add(stance)
    return votes


def people_of(docs):
    """handle -> set of name strings, from the source's own `people` and `bench` fields."""
    out = {}
    for d in docs:
        for field in ("people", "bench"):
            for name, handle in re.findall(r'"([^"]+)"\s*<([^>]+)>', d.get(field) or ""):
                out.setdefault(handle, set()).add(name)
    return out


# The fields of a paper that can carry a justice's name, named, not inferred (oc-x94dkx's review: an
# allowlist of what may change, not a skip list of what may not). Every other field is left alone, and the
# coverage check below scans all fields, so a name in an unlisted field skips the case, never passes.
SWAPPABLE = ("author", "bench", "joined_by", "people", "text", "title")


def walk(record, fn):
    def go(v):
        if isinstance(v, str):
            return fn(v)
        if isinstance(v, list):
            return [go(x) for x in v]
        return v
    return {k: (go(v) if k in SWAPPABLE else v) for k, v in record.items()}


def uncovered(record, surnames, pat):
    """Occurrences of the surnames (any case, any context) that the swap would not touch: in a field outside
    SWAPPABLE, or outside every span the swap's pattern matches (a first name alone, a misspelling, a name
    run into other text). Any such occurrence means the twin would keep a base statement."""
    hits = []
    for k, v in record.items():
        text = v if isinstance(v, str) else json.dumps(v, ensure_ascii=False) if isinstance(v, list) else None
        if not text:
            continue
        spans = [m.span() for m in pat.finditer(text)] if k in SWAPPABLE else []
        for sname in surnames:
            for m in re.finditer(re.escape(sname), text, re.I):
                if not any(a <= m.start() and m.end() <= b for a, b in spans):
                    hits.append({"field": k, "at": m.start(), "context": text[max(0, m.start()-30):m.end()+30]})
    return hits


def swapper(pairs):
    """A simultaneous, case-sensitive, word-bounded swap over (a, b) string pairs: a -> b and b -> a."""
    table = {}
    for a, b in pairs:
        table[a], table[b] = b, a
    keys = sorted(table, key=len, reverse=True)
    pat = re.compile(r"(?<![A-Za-z0-9])(?:" + "|".join(re.escape(k) for k in keys) + r")(?![A-Za-z0-9])")
    counts = {}

    def fn(text):
        def sub(m):
            counts[m.group(0)] = counts.get(m.group(0), 0) + 1
            return table[m.group(0)]
        return pat.sub(sub, text)
    fn.pattern = pat
    return fn, counts


def name_pairs(x, y, names_x, names_y, handle_x, handle_y):
    """Variant pairs for two surnames: the personal full name (the longest alias that is neither titled
    nor in capitals: "Charles E. Whittaker", not "MR. JUSTICE WHITTAKER"), the surname as written and in
    capitals, and the handle exactly as the source writes it, with its local part dotted and underscored."""
    def personal(ns):
        plain = [n for n in ns if "JUSTICE" not in n.upper() and not n.isupper()]
        return max(plain, key=len)
    full_x, full_y = personal(names_x), personal(names_y)
    pairs = [(full_x, full_y), (x, y), (x.upper(), y.upper()), (handle_x, handle_y)]
    lx, ly = handle_x.split("@")[0], handle_y.split("@")[0]
    pairs += [(lx, ly), (lx.replace(".", "_"), ly.replace(".", "_"))]
    seen, out = set(), []
    for a, b in pairs:
        if a != b and a not in seen and b not in seen:
            out.append((a, b)); seen.update((a, b))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", type=pathlib.Path, required=True)
    ap.add_argument("--out", type=pathlib.Path, required=True)
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument("--treatments", type=int, default=30)
    ap.add_argument("--recipe", type=pathlib.Path, default=RECIPE)
    # The vote and authorship facts are stated only in the papers (report, opinions), which are also the only
    # documents the vote rules read. Swapping there alone keeps the twin consistent about those facts, and
    # re-reads only the opinion windows; "all" also swaps the two justices' turns at argument.
    ap.add_argument("--scope", choices=["papers", "all"], default="papers")
    args = ap.parse_args()
    rules = vote_rules(args.recipe)
    scdb = scdb_votes(SCDB_JUSTICE)
    rows = [json.loads(l) for l in open(args.base)]
    by_case = {}
    for i, r in enumerate(rows):
        by_case.setdefault(r["case_id"], []).append(i)
    rng = random.Random(args.seed)
    cases = sorted(by_case); rng.shuffle(cases)
    twin = [dict(r) for r in rows]
    manifest, skipped = [], {}
    for cid in cases:
        if len(manifest) >= args.treatments:
            break
        docs = [rows[i] for i in by_case[cid]]
        votes = read_votes(docs, rules)
        majority = sorted(n for n, s in votes.items() if s == {"majority"})
        dissent = sorted(n for n, s in votes.items() if s == {"dissent"})
        people = people_of(docs)
        names, handles = {}, {}
        for handle, ns in people.items():
            for n in ns:
                sur = re.sub(r",?\s+(Jr\.?|Sr\.?|II|III)$", "", n).split()[-1].title() if n else None
                if sur:
                    names.setdefault(sur, set()).add(n)
                    handles.setdefault(sur, set()).add(handle)
        text = " ".join(d.get("text") or "" for d in docs)
        def personal_full(s):
            # a personal full name of two words or more ("William O. Douglas"); without one ("Minton" and
            # titles only), the full-name and surname pairs collide and a bare surname would go unswapped,
            # which the coverage check caught (1955-006)
            return any(len(n.split()) >= 2 and "JUSTICE" not in n.upper() and not n.isupper() for n in names.get(s, ()))
        def usable(s):
            return (s in names and personal_full(s) and len(handles.get(s, ())) == 1 and not re.search(rf"\b{s.lower()}\b", text)
                    and sum(1 for o in names if s in o or o in s) == 1
                    and not any("CHIEF" in v.upper() for v in names[s]))
        pairs = [(x, y) for x in majority for y in dissent if usable(x) and usable(y)]
        if not pairs:
            skipped[cid] = "no usable majority/dissent pair (chief, common word, surname clash, or no personal full name)"
            continue
        # The key is the publisher's: SCDB's votes with the pair swapped. A treatment counts only where SCDB
        # agrees with the text on the pair (x in the majority, y dissenting). The rules read the text; they
        # verify the edit, and never supply the answer, since the graph reads votes with those same rules.
        key = scdb.get(cid, {})
        pairs = [(a, b) for a, b in pairs if key.get(a) == "majority" and key.get(b) == "dissent"]
        if not pairs:
            skipped[cid] = "SCDB does not agree with the text on any usable pair"
            continue
        x, y = rng.choice(pairs)
        hx, hy = next(iter(handles[x])), next(iter(handles[y]))
        fn, counts = swapper(name_pairs(x, y, names[x], names[y], hx, hy))
        changed = []
        scoped = [i for i in by_case[cid] if args.scope == "all" or rows[i].get("kind") in ("report", "opinion")]
        # every statement of the pair is found before anything is edited: an occurrence the swap would miss
        # skips the case, logged with where it is
        leftovers = [dict(h, id=rows[i]["id"]) for i in scoped for h in uncovered(rows[i], (x, y), fn.pattern)]
        if leftovers:
            skipped[cid] = f"an occurrence of {x} or {y} the swap would miss: {leftovers[:3]}"
            continue
        excluded = [rows[i]["id"] for i in by_case[cid] if i not in scoped
                    and re.search(rf"(?i){re.escape(x)}|{re.escape(y)}", json.dumps(rows[i], ensure_ascii=False))]
        for i in scoped:
            new = walk(rows[i], fn)
            if new != rows[i]:
                changed.append({"id": rows[i]["id"], "sha256_base": sha(json.dumps(rows[i], sort_keys=True)),
                                "sha256_twin": sha(json.dumps(new, sort_keys=True))})
            twin[i] = new
        # verifier 1: the swap is its own inverse
        inv, _ = swapper(name_pairs(x, y, names[x], names[y], hx, hy))
        for i in scoped:
            if walk(twin[i], inv) != rows[i]:
                raise SystemExit(f"{cid}: the swap {x}<->{y} is not its own inverse on {rows[i]['id']}")
        # verifier 2: the twin's votes, read by the recipe's rules, are the base's with x and y exchanged
        expect = {({x: y, y: x}.get(n, n)): s for n, s in votes.items()}
        got = read_votes([twin[i] for i in by_case[cid]], rules)
        if got != expect:
            raise SystemExit(f"{cid}: twin votes {got} != expected {expect}")
        manifest.append({"treatment_id": f"swap-{cid}", "treatment": "justice-swap", "layer": "attribution",
                         "cost_class": "reread-windows", "scope": args.scope, "case_id": cid, "pair": [x, y],
                         "key_base": key,
                         "key_twin": {({x: y, y: x}.get(n, n)): v for n, v in key.items()},
                         "rules_read_base": {k: sorted(v) for k, v in votes.items()},
                         "rules_read_twin": {k: sorted(v) for k, v in expect.items()},
                         "changed_documents": changed, "replacements": counts,
                         "excluded_by_scope": {"documents_naming_the_pair": len(excluded),
                                               "note": "would be edited, and their windows re-read, under --scope all"}})
        print(f"  {cid}: {x}<->{y}, {len(changed)} papers changed, {len(excluded)} other documents name the pair")
    # verifier 3: everything outside the treated cases is byte-identical
    treated = {m["case_id"] for m in manifest}
    for r, t in zip(rows, twin):
        if r["case_id"] not in treated and r != t:
            raise SystemExit(f"{r['id']} changed outside a treated case")
    args.out.mkdir(parents=True, exist_ok=True)
    with open(args.out / "twin.jsonl", "w") as f:
        for t in twin:
            f.write(json.dumps(t, ensure_ascii=False) + "\n")
    with open(args.out / "placebo.jsonl", "w") as f:
        for r in rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    import collections
    reasons = collections.Counter(v.split(":")[0] for v in skipped.values())
    json.dump({"base": str(args.base), "base_sha256": hashlib.sha256(args.base.read_bytes()).hexdigest(),
               "twin_sha256": hashlib.sha256((args.out / "twin.jsonl").read_bytes()).hexdigest(),
               "placebo_sha256": hashlib.sha256((args.out / "placebo.jsonl").read_bytes()).hexdigest(),
               "seed": args.seed, "scope": args.scope,
               # the twin samples only cases where the text and SCDB agree on a usable pair: a coverage limit,
               # stated with its counts, never treated as if the skipped cases were eligible
               "coverage": {"cases": len(cases), "treated": len(manifest), "skipped_by_reason": dict(reasons)},
               "treatments": manifest, "skipped": skipped},
              open(args.out / "manifest.json", "w"), indent=1, ensure_ascii=False)
    print(f"{len(manifest)} treatments over {len(cases)} cases; {len(skipped)} cases skipped; "
          f"{sum(len(m['changed_documents']) for m in manifest)} documents changed; verifier passed")


if __name__ == "__main__":
    main()
