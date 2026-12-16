#!/usr/bin/env python3
"""scorer.py: the whole-game scorer and the one span renderer every arm shares (WHOLE_GAME.md sections 2 and 5).

    scorer.py --questions Q.jsonl --source SOURCE.jsonl --variant base|twin --answers A.jsonl [--out SCORED.jsonl]
    scorer.py --selftest --questions Q.jsonl --source BASE.jsonl --twin TWIN.jsonl

An answer is one JSON line: {"qid", "value", "cites": [{"doc": id, "locator": "a phrase from it"}]}, or
{"qid", "absent": true, "coverage": "..."}. The value's form is the question's answer_type: a stance
("majority"/"dissent"), a name, a list of names (empty for none), or a list of cases (ids, names or cites).

The renderer turns a locator into the exact span: the phrase found in the document as the source holds
it, byte for byte, else after folding whitespace, quotes and case (a fallback, recorded), else failed. A span
over 300 characters fails. No arm wins or loses on copying.

A fact is verified when its value equals the key, and its support holds: every cite renders, in a document
the key ties to the fact, and for each element of the value some rendered span holds its anchor (the
justice's name with a word of the stance; for an author, the name with "delivered" or "opinion of the
Court"; for a case in a list, that case's own papers). Endpoints, never averaged: verified rate; stale rate
(twin, treated questions: the value equals the base key); renderer outcomes.
"""
import argparse
import collections
import json
import re
import sys

SPAN = 300
ANCHOR = {"majority": r"join|joined|joins|delivered the opinion|opinion of the court|majority",
          "dissent": r"dissent", "author": r"delivered|opinion of the court"}


def fold(s):
    return (s or "").replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"')


def render(text, locator):
    """(span, outcome): the locator found in text, exactly, else folded; outcome rendered|fallback|failed|too-long."""
    if not locator or not text:
        return None, "failed"
    i = text.find(locator)
    if i >= 0:
        span, how = text[i:i + len(locator)], "rendered"
    else:
        words = [re.escape(w) for w in fold(locator).split()]
        if not words:
            return None, "failed"
        m = re.search(r"\s+".join(words), fold(text), re.I)
        if not m:
            return None, "failed"
        span, how = text[m.start():m.end()], "fallback"  # fold() keeps lengths, so offsets carry over
    return (span, how) if len(span) <= SPAN else (None, "too-long")


def surname(s):
    # A parenthetical annotates the name ("John Paul Stevens (dissenting in part)"); the surname is before it.
    s = re.sub(r"\([^)]*\)?", " ", fold(s))
    s = re.sub(r"(?i)\b(mr\.?|chief|justice|jr\.?|ii|iii)\b|[,.]", " ", s)
    parts = s.split()
    return parts[-1].lower() if parts else ""


def canon(q, value, cases):
    t = q["answer_type"]
    if t == "stance":
        v = str(value).lower()
        if "dissent" in v and "part" not in v:
            return "dissent"
        if any(w in v for w in ("majority", "join", "concur")):
            return "majority"
        return v
    if t == "name":
        return surname(str(value))
    if t == "names":
        vals = value if isinstance(value, list) else [] if str(value).strip().lower() in ("", "none") else re.split(r",|\band\b", str(value))
        return sorted({surname(v) for v in vals if surname(v) and surname(v) != "none"})
    if t == "cases":
        vals = value if isinstance(value, list) else re.split(r";|\n", str(value))
        return sorted({case_of(str(v), cases) for v in vals})
    return value


def parties(name):
    """A caption's two party heads, lower case: 'Rogers, Attorney General, V. Quan Et Al.' -> ('rogers', 'quan')."""
    sides = re.split(r"(?i)\s+v(?:s)?\.?\s+", fold(name).strip(), maxsplit=1)
    if len(sides) != 2:
        return None
    def head(x):
        x = re.split(r",|\bet\s+(?:al|ux|vir)\b|\(", x, maxsplit=1, flags=re.I)[0]
        return re.sub(r"^the\s+", "", x.strip().lower()).strip(" .")
    return head(sides[0]), head(sides[1])


def case_of(v, cases):
    """The case an answer names: by its citation or SCDB id if given; else by both party heads of its caption, so
    'United States V. Korpan' is Korpan's case, not every case the United States was a party to. Unresolved or
    ambiguous: '?' and the text (it cannot match a key)."""
    fv = fold(v).lower()
    for c, info in cases.items():
        if info["cite"] in fv or c in fv:
            return c
    p = parties(v)
    hit = [c for c, info in cases.items() if p and info["parties"] == p]
    if len(hit) == 1:
        return hit[0]
    if p:  # a short title names each party by its last word ("Limtiaco v. Camacho" for "Alicia G. Limtiaco, Attorney
        # General of Guam v. Felix P. Camacho"): both heads must end with the short heads, and point to one case
        ends = lambda full, short: full == short or full.endswith(" " + short)
        hit = [c for c, info in cases.items() if info["parties"] and ends(info["parties"][0], p[0])
               and ends(info["parties"][1], p[1])]
        if len(hit) == 1:
            return hit[0]
    if p:  # one party head may be written differently ("NLRB"): both sides must still point to one case
        hit = [c for c, info in cases.items() if info["parties"] and (info["parties"][0] == p[0] or info["parties"][1] == p[1])
               and (info["parties"][0] in fv and info["parties"][1] in fv)]
        if len(hit) == 1:
            return hit[0]
    return f"?{v}"


def key_canon(q, key):
    t = q["answer_type"]
    if t == "name":
        return surname(key)
    if t == "names":
        return sorted(surname(k) for k in key)
    return key


def score(q, ans, docs, papers, cases, variant):
    key = q["key_twin"] if variant == "twin" else q["key_base"]
    rec = {"qid": q["qid"], "family": q["family"], "treated": bool(q.get("treatment_id")), "renders": []}
    if ans is None:
        rec.update(verified=False, why="no answer")
        return rec
    if ans.get("absent"):
        rec.update(verified=False, why="absent, and the key is a value")
        return rec
    got, want = canon(q, ans.get("value"), cases), key_canon(q, key)
    rec["value"], rec["key"] = got, want
    rec["correct"] = got == want
    if variant == "twin" and rec["treated"]:
        rec["stale"] = got == key_canon(q, q["key_base"])
    spans = []
    for c in ans.get("cites") or []:
        d = docs.get(c.get("doc"))
        span, how = render(d.get("text") if d else None, c.get("locator"))
        rec["renders"].append(how)
        if span is None:
            rec.update(verified=False, why=f"cite {c.get('doc')} {how}")
            return rec
        if c["doc"] not in q["tied_documents"]:
            rec.update(verified=False, why=f"cite {c['doc']} is not tied to the fact")
            return rec
        spans.append((c["doc"], fold(span)))
    if not rec["correct"]:
        rec.update(verified=False, why="value differs from the key")
        return rec

    def holds(name, word, within=None):
        n = re.compile(rf"(?i)\b{re.escape(fold(name))}\b")
        return any(n.search(s) and re.search(rf"(?i){ANCHOR[word]}", s)
                   for d, s in spans if within is None or d in within)
    f, missing = q["family"], []
    if f == "vote":
        missing = [] if holds(q["justice"], want) else [q["justice"]]
    elif f == "author":
        missing = [] if holds(key, "author") else [key]
    elif f in ("dissenters", "dissent-from", "co-dissenters"):
        names = key if isinstance(key, list) else [key]
        missing = [n for n in names if not holds(n, "dissent")]
    elif f == "dissented-authors":
        missing = [n for n in key if not holds(n, "author")]
    elif f in ("dissents-across", "authors-across"):
        j, word = q["justice"], ("dissent" if f == "dissents-across" else "author")
        missing = [c for c in key if not holds(j, word, set(papers.get(c, ())))]
    rec.update(verified=not missing, why=f"no cited span holds the anchor for {missing}" if missing else "verified")
    return rec


def load(args_source):
    docs = {}
    papers = collections.defaultdict(list)
    cases = {}
    for l in open(args_source):
        d = json.loads(l)
        docs[d["id"]] = d
        if d["kind"] in ("report", "opinion"):
            papers[d["case_id"]].append(d["id"])
        if d["kind"] == "report":
            cases[d["case_id"]] = {"parties": parties(d["case_name"]), "cite": fold(d["cite"]).lower()}
    return docs, papers, cases


def summarize(recs):
    n = len(recs)
    out = {"questions": n, "verified": sum(r["verified"] for r in recs),
           "correct": sum(bool(r.get("correct")) for r in recs)}
    tr = [r for r in recs if "stale" in r]
    if tr:
        out["treated"] = len(tr)
        out["stale"] = sum(r["stale"] for r in tr)
        out["treated_verified"] = sum(r["verified"] for r in tr)
    out["renders"] = dict(collections.Counter(h for r in recs for h in r["renders"]))
    out["by_family"] = {f: f"{sum(r['verified'] for r in rs)}/{len(rs)}" for f, rs in
                        sorted(collections.defaultdict(list, {k: [r for r in recs if r["family"] == k]
                                                              for k in {r["family"] for r in recs}}).items())}
    return out


def oracle(q, key, docs, papers):
    """A known-good answer: the key, cited by the first window that holds each anchor (the selftest's input)."""
    def find(name, word, within):
        n = re.compile(rf"(?i)\b{re.escape(fold(name))}\b")
        for did in within:
            t = docs[did]["text"] or ""
            ft = fold(t)
            for m in n.finditer(ft):
                for s in re.compile(rf"(?i){ANCHOR[word]}").finditer(ft, max(0, m.start() - SPAN), min(len(ft), m.end() + SPAN)):
                    lo, hi = min(m.start(), s.start()), max(m.end(), s.end())
                    if hi - lo <= SPAN:
                        return {"doc": did, "locator": t[lo:hi]}
        return None
    f, tied = q["family"], q["tied_documents"]
    if f == "vote":
        cites = [find(q["justice"], key, tied)]
    elif f == "author":
        cites = [find(key, "author", tied)]
    elif f in ("dissenters", "dissent-from", "co-dissenters"):
        cites = [find(n, "dissent", tied) for n in key]
    elif f == "dissented-authors":
        cites = [find(n, "author", tied) for n in key]
    else:
        word = "dissent" if f == "dissents-across" else "author"
        cites = [find(q["justice"], word, papers[c]) for c in key]
    return {"qid": q["qid"], "value": key, "cites": [c for c in cites if c]}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--questions", required=True)
    ap.add_argument("--source", required=True)
    ap.add_argument("--variant", choices=["base", "twin"], default="base")
    ap.add_argument("--answers")
    ap.add_argument("--out")
    ap.add_argument("--selftest", action="store_true")
    ap.add_argument("--twin")
    args = ap.parse_args()
    qs = [json.loads(l) for l in open(args.questions)]
    if args.selftest:
        base = load(args.source)
        twin = load(args.twin)
        runs = {
            "oracle on base": ("base", base, {q["qid"]: oracle(q, q["key_base"], base[0], base[1]) for q in qs}),
            "oracle on twin": ("twin", twin, {q["qid"]: oracle(q, q["key_twin"], twin[0], twin[1]) for q in qs}),
            "memory on twin (base keys, base cites)": ("twin", twin, {q["qid"]: oracle(q, q["key_base"], base[0], base[1]) for q in qs}),
            "right value, no cites": ("base", base, {q["qid"]: {"qid": q["qid"], "value": q["key_base"], "cites": []} for q in qs}),
            "all absent": ("base", base, {q["qid"]: {"qid": q["qid"], "absent": True} for q in qs}),
            "no answers": ("base", base, {}),
        }
        for name, (variant, (docs, papers, cases), answers) in runs.items():
            recs = [score(q, answers.get(q["qid"]), docs, papers, cases, variant) for q in qs]
            print(f"{name}: {json.dumps(summarize(recs))}")
            if name.startswith("oracle"):
                for r in recs:
                    if not r["verified"]:
                        print("   not verified:", r["qid"], r["why"])
        return
    docs, papers, cases = load(args.source)
    answers = {}
    for l in open(args.answers):
        a = json.loads(l)
        answers[a["qid"]] = a
    recs = [score(q, answers.get(q["qid"]), docs, papers, cases, args.variant) for q in qs]
    if args.out:
        with open(args.out, "w") as f:
            for r in recs:
                f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(json.dumps(summarize(recs), indent=1))


if __name__ == "__main__":
    main()
