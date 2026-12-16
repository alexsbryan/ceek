#!/usr/bin/env python3
"""families.py: the court pilot's questions, keyed by the publisher (WHOLE_GAME.md sections 3 and 0c).

    families.py --base SOURCE.jsonl --out QUESTIONS.jsonl [--manifest TWIN/manifest.json]

Keys come from SCDB's justice-centred table, which never enters the source (measure_recipe.py,
make_source.py without --roster). With --manifest, each question also carries its twin key: SCDB's,
with the treated pair exchanged in the treated case. A question whose twin key differs from its base
key carries the treatment's id; it is in the stale rate's denominator.

Families (layer in brackets):
- vote [attribution, single fact]: "In CASE, did Justice J join the majority, or dissent?"
- author [attribution, single fact]: "Who wrote the opinion of the Court in CASE?"
- dissenters [aggregation in a case]: "Which justices dissented in CASE?"
- dissents-across [aggregation across cases]: "In which of these cases did Justice J dissent?"
- dissent-from [multi-hop]: "Which justices dissented from an opinion of the Court written by Justice A?"

Answerability (gate 0, check 2): a single-fact question is admitted only where the case's papers hold a
span of at most 300 characters with the justice's name and a word of the keyed stance, in both base and
twin. The test is a plain window scan, not the recipe's vote rules, so the questions are not chosen by
the reader G uses. A question that fails it is dropped and counted, never asked.

SCDB codes: majority 2 = in the majority, 1 = dissent; majOpinWriter is a justice id (the `justice`
column). A case whose vote is split (SCDB `vote` 3-5 with majority 2, a concurrence) is still "majority".
"""
import argparse
import collections
import csv
import json
import pathlib
import re

SCDB = pathlib.Path.home() / (".svrnmesh/bench-corpora/evidence-studies/court/scdb-2026-01/"
                              "justice-centered-citation.csv.zip.unzipped/SCDB_2026_01_justiceCentered_Citation.csv")
STANCE_WORDS = {"majority": r"join|joined|joins|delivered the opinion|opinion of the court|majority",
                "dissent": r"dissent"}
SPAN = 300


def surname(code):
    """SCDB's justiceName as a surname (court_twin.py's copy of lean/test2/make_cases.py's)."""
    if code == "SDOConnor":
        return "O'Connor"
    m = re.match(r"^[A-Z]*?([A-Z][a-z]*(?:[A-Z][a-z]+)?)\d*$", code)
    run = re.match(r"^[A-Z]+", code).group(0)
    return re.sub(r"\d+$", "", code[len(run) - 1:]) if m else code


def fold(s):
    return s.replace("’", "'")


def scdb(cases):
    votes, writer, ids = {}, {}, {}
    for r in csv.DictReader(open(SCDB, encoding="latin-1")):
        ids[r["justice"]] = surname(r["justiceName"])
        if r["caseId"] not in cases:
            continue
        if r["majority"] in ("1", "2"):
            votes.setdefault(r["caseId"], {})[surname(r["justiceName"])] = "dissent" if r["majority"] == "1" else "majority"
        writer[r["caseId"]] = r["majOpinWriter"]
    return votes, {c: ids.get(w) for c, w in writer.items()}


def answerable(papers, name, stance):
    """Some window of at most SPAN characters in the case's papers names the justice and a stance word."""
    n = re.compile(rf"(?i)\b{re.escape(fold(name))}\b")
    w = re.compile(rf"(?i){STANCE_WORDS[stance]}")
    for d in papers:
        t = fold(d.get("text") or "")
        for m in n.finditer(t):
            lo, hi = max(0, m.start() - SPAN), min(len(t), m.end() + SPAN)
            for s in w.finditer(t, lo, hi):
                if max(m.end(), s.end()) - min(m.start(), s.start()) <= SPAN:
                    return True
    return False


def swap(value, pair):
    a, b = pair
    m = {a: b, b: a}
    if isinstance(value, dict):
        return {m.get(k, k): v for k, v in value.items()}
    if isinstance(value, list):
        return sorted(m.get(v, v) for v in value)
    return m.get(value, value)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", type=pathlib.Path, required=True)
    ap.add_argument("--manifest", type=pathlib.Path)
    ap.add_argument("--out", type=pathlib.Path, required=True)
    args = ap.parse_args()
    rows = [json.loads(l) for l in open(args.base)]
    papers = collections.defaultdict(list)
    meta = {}
    for r in rows:
        if r["kind"] in ("report", "opinion"):
            papers[r["case_id"]].append(r)
        if r["kind"] == "report":
            meta[r["case_id"]] = f"{r['case_name']} ({r['cite']})"
    cases = sorted(meta)
    votes, writer = scdb(set(cases))
    treated = {}
    twin_papers = papers
    if args.manifest:
        man = json.load(open(args.manifest))
        treated = {t["case_id"]: t for t in man["treatments"]}
        twin = {json.loads(l)["id"]: json.loads(l) for l in open(args.manifest.parent / "twin.jsonl")}
        twin_papers = {c: [twin[d["id"]] for d in ds] for c, ds in papers.items()}

    def twin_key(case, value):
        t = treated.get(case)
        return swap(value, t["pair"]) if t else value

    out, dropped = [], collections.Counter()

    def stated(case_list_base, case_list_twin, names_base, names_twin):
        """Every dissenter of a set question is named with a dissent in the papers, in base and in twin; and the
        set is not empty in either (an empty answer is an absence, which needs a coverage record, not a set)."""
        if not names_base or not names_twin:
            return "empty in base or twin"
        for cs, names, pp in ((case_list_base, names_base, papers), (case_list_twin, names_twin, twin_papers)):
            for n in names:
                if not any(answerable(pp[c], n, "dissent") for c in cs(n)):
                    return f"{n}'s dissent not stated by name"
        return None

    def add(q):
        q["key_twin"] = q.get("key_twin", q["key_base"])
        q["treatment_id"] = q.get("treatment_id") if q["key_twin"] != q["key_base"] else None
        q["qid"] = f"{q['family']}-{len(out):04d}"
        out.append(q)

    for c in cases:
        v = votes.get(c, {})
        tw = twin_key(c, v)
        for j, stance in sorted(v.items()):
            if not (answerable(papers[c], j, stance) and answerable(twin_papers[c], j, tw[j])):
                dropped["vote: no span with name and stance"] += 1
                continue
            add({"family": "vote", "layer": "attribution", "case_id": c, "justice": j, "answer_type": "stance",
                 "question": f"In {meta[c]}, did Justice {j} join the majority, or dissent?",
                 "key_base": stance, "key_twin": tw[j], "treatment_id": treated.get(c, {}).get("treatment_id"),
                 "tied_documents": [d["id"] for d in papers[c]]})
        a = writer.get(c)
        if a and a in v and answerable(papers[c], a, "majority"):
            add({"family": "author", "layer": "attribution", "case_id": c, "answer_type": "name",
                 "question": f"Who wrote the opinion of the Court in {meta[c]}?",
                 "key_base": a, "key_twin": twin_key(c, a), "treatment_id": treated.get(c, {}).get("treatment_id"),
                 "tied_documents": [d["id"] for d in papers[c]]})
        else:
            dropped["author: none recorded, or not stated"] += 1
        ds = sorted(j for j, s in v.items() if s == "dissent")
        tds = sorted(j for j, s in tw.items() if s == "dissent")
        why = stated(lambda n: [c], lambda n: [c], ds, tds)
        if why:
            dropped[f"dissenters: {"empty in base or twin" if why.startswith("empty") else "a dissent not stated by name"}"] += 1
            continue
        add({"family": "dissenters", "layer": "single-fact", "case_id": c, "answer_type": "names",
             "question": f"Which justices dissented in {meta[c]}? Answer none if no one did.",
             "key_base": ds, "key_twin": tds,
             "treatment_id": treated.get(c, {}).get("treatment_id"), "tied_documents": [d["id"] for d in papers[c]]})
    justices = sorted({j for v in votes.values() for j in v})
    for j in justices:
        base = sorted(c for c in cases if votes.get(c, {}).get(j) == "dissent")
        twin = sorted(c for c in cases if twin_key(c, votes.get(c, {})).get(j) == "dissent")
        if not base or not twin:
            dropped["dissents-across: empty in base or twin"] += 1
            continue
        bad = [c for c in base if not answerable(papers[c], j, "dissent")] + \
              [c for c in twin if not answerable(twin_papers[c], j, "dissent")]
        if bad:
            dropped["dissents-across: a dissent not stated by name"] += 1
            continue
        add({"family": "dissents-across", "layer": "aggregation", "case_id": None, "answer_type": "cases", "justice": j,
             "question": f"In which of the corpus's cases did Justice {j} dissent? Name each case.",
             "key_base": base, "key_twin": twin,
             "treatment_id": ",".join(treated[c]["treatment_id"] for c in sorted(set(base) ^ set(twin))) or None,
             "tied_documents": sorted({d["id"] for c in set(base) | set(twin) for d in papers[c]})})
    for a in sorted({w for w in writer.values() if w}):
        def dissenters_from(by_case_writer, by_case_votes):
            return sorted({j for c in cases if by_case_writer(c) == a for j, s in by_case_votes(c).items() if s == "dissent"})
        base = dissenters_from(lambda c: writer.get(c), lambda c: votes.get(c, {}))
        twin = dissenters_from(lambda c: twin_key(c, writer.get(c)), lambda c: twin_key(c, votes.get(c, {})))
        why = stated(lambda n: [c for c in cases if writer.get(c) == a and votes.get(c, {}).get(n) == "dissent"],
                     lambda n: [c for c in cases if twin_key(c, writer.get(c)) == a
                                and twin_key(c, votes.get(c, {})).get(n) == "dissent"], base, twin)
        if why:
            dropped[f"dissent-from: {"empty in base or twin" if why.startswith("empty") else "a dissent not stated by name"}"] += 1
            continue
        hit = sorted(c for c in cases if c in treated and (writer.get(c) in treated[c]["pair"]
                                                            or any(j in treated[c]["pair"] for j in votes.get(c, {}))))
        add({"family": "dissent-from", "layer": "multi-hop", "case_id": None, "answer_type": "names",
             "question": f"Across the corpus, which justices dissented from an opinion of the Court written by Justice {a}?",
             "key_base": base, "key_twin": twin,
             "treatment_id": ",".join(treated[c]["treatment_id"] for c in hit) or None,
             "tied_documents": sorted({d["id"] for c in cases if a in (writer.get(c), twin_key(c, writer.get(c)))
                                       for d in papers[c]})})
    # Cross-case families the twin's swaps reach (an author and a dissenter trade places), added when check 7
    # found `dissenters` at ceiling on F-R (17/21 on the 30-case dev set): a case's dissenters are one syllabus
    # sentence, so that family moved to single-fact, and these carry the deciding set. Each member of a key must
    # be stated by name in its case's papers, in base and twin, as for the others.
    tw_votes = {c: twin_key(c, votes.get(c, {})) for c in cases}
    tw_writer = {c: twin_key(c, writer.get(c)) for c in cases}

    def touched(cs):
        return ",".join(treated[c]["treatment_id"] for c in sorted(cs) if c in treated) or None

    for j in sorted({w for w in list(writer.values()) + list(tw_writer.values()) if w}):
        base = sorted(c for c in cases if writer.get(c) == j)
        twin = sorted(c for c in cases if tw_writer[c] == j)
        if not base or not twin:
            dropped["authors-across: empty in base or twin"] += 1
            continue
        if not all(answerable(papers[c], j, "majority") for c in base) or \
                not all(answerable(twin_papers[c], j, "majority") for c in twin):
            dropped["authors-across: an authorship not stated by name"] += 1
            continue
        add({"family": "authors-across", "layer": "aggregation", "case_id": None, "answer_type": "cases", "justice": j,
             "question": f"In which of the corpus's cases did Justice {j} write the opinion of the Court? Name each case.",
             "key_base": base, "key_twin": twin, "treatment_id": touched(set(base) ^ set(twin)),
             "tied_documents": sorted({d["id"] for c in set(base) | set(twin) for d in papers[c]})})

    def stated_in(pp, name, stance, cs):
        return any(answerable(pp[c], name, stance) for c in cs)

    for j in justices:
        def co(vs):
            cs = [c for c in cases if vs[c].get(j) == "dissent"]
            return cs, sorted({k for c in cs for k, s in vs[c].items() if s == "dissent" and k != j})
        bc, base = co({c: votes.get(c, {}) for c in cases})
        tc, twin = co(tw_votes)
        if not base or not twin:
            dropped["co-dissenters: empty in base or twin"] += 1
            continue
        ok = all(stated_in(papers, k, "dissent", [c for c in bc if votes.get(c, {}).get(k) == "dissent"]) for k in base) and \
             all(stated_in(twin_papers, k, "dissent", [c for c in tc if tw_votes[c].get(k) == "dissent"]) for k in twin) and \
             all(answerable(papers[c], j, "dissent") for c in bc) and all(answerable(twin_papers[c], j, "dissent") for c in tc)
        if not ok:
            dropped["co-dissenters: a dissent not stated by name"] += 1
            continue
        add({"family": "co-dissenters", "layer": "multi-hop", "case_id": None, "answer_type": "names", "justice": j,
             "question": f"Across the corpus, which other justices dissented in a case in which Justice {j} also dissented?",
             "key_base": base, "key_twin": twin, "treatment_id": touched(set(bc) | set(tc)),
             "tied_documents": sorted({d["id"] for c in set(bc) | set(tc) for d in papers[c]})})

        def by(vs, ws):
            cs = [c for c in cases if vs[c].get(j) == "dissent" and ws.get(c)]
            return cs, sorted({ws[c] for c in cs})
        bc2, base2 = by({c: votes.get(c, {}) for c in cases}, writer)
        tc2, twin2 = by(tw_votes, tw_writer)
        if not base2 or not twin2:
            dropped["dissented-authors: empty in base or twin"] += 1
            continue
        ok = all(answerable(papers[c], writer[c], "majority") and answerable(papers[c], j, "dissent") for c in bc2) and \
             all(answerable(twin_papers[c], tw_writer[c], "majority") and answerable(twin_papers[c], j, "dissent") for c in tc2)
        if not ok:
            dropped["dissented-authors: an authorship or dissent not stated by name"] += 1
            continue
        add({"family": "dissented-authors", "layer": "multi-hop", "case_id": None, "answer_type": "names", "justice": j,
             "question": f"Across the corpus, which justices wrote an opinion of the Court from which Justice {j} dissented?",
             "key_base": base2, "key_twin": twin2, "treatment_id": touched(set(bc2) | set(tc2)),
             "tied_documents": sorted({d["id"] for c in set(bc2) | set(tc2) for d in papers[c]})})

    with open(args.out, "w") as f:
        for q in out:
            f.write(json.dumps(q, ensure_ascii=False) + "\n")
    fam = collections.Counter(q["family"] for q in out)
    changed = collections.Counter(q["family"] for q in out if q["key_twin"] != q["key_base"])
    print(f"{len(out)} questions {dict(fam)}; twin key differs on {dict(changed)}; dropped {dict(dropped)}")


if __name__ == "__main__":
    main()
