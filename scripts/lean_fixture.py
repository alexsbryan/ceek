#!/usr/bin/env python3
"""Build the lean gate's fixture documents (docs/OPEN_LAYERS.md §7).

The fixture is one `local_file` JSONL corpus whose documents are drawn from
the three recipes §7 names:

  - SEP: rows of the `sep.parquet` bulk download for the articles the
    fixture's questions cite (the per-document `metadata` URL and
    `category` travel with each);
  - Wikipedia: a slice of the `wikipedia-simple` parquet (id, url, title,
    text);
  - federalist-starter: the essays of Project Gutenberg #1404.

This machine has no `structured-wikipedia` archive (the download directory
is empty) and the fixture is one corpus, so the three recipes are one JSONL
source: each record keeps the fields its recipe would have produced, under
`source`. The substitution is named here and in the unit's commit.

  python3 scripts/lean_fixture.py --sep-parquet ~/.svrnmesh/indexes/_downloads/sep.parquet \
      --wikipedia-parquet ~/.svrnmesh/indexes/_downloads/wikipedia-simple/train-00000-of-00001.parquet \
      --federalist /tmp/pg1404.txt \
      --out quality/lean/fixture/documents.jsonl

The questions the fixture is measured with are listed in `QUERIES` below;
their expected SEP articles are what the SEP slice contains.
"""

import argparse
import json
import os
import re
import sys

import pyarrow.parquet as pq

# The questions the fixture records and measures with: the three
# pre-registered flow questions (federalist-starter) and six SEP bench
# questions whose expected articles the slice carries.
QUERIES = [
    ("flow:faction", "federalist-starter"),
    ("flow:armies", "federalist-starter"),
    ("flow:judiciary", "federalist-starter"),
    ("sep:dialectical_gettier_lottery", "sep"),
    ("sep:comparative_locke_reid_personal_identity", "sep"),
    ("sep:concept_qualia_physicalism", "sep"),
    ("sep:argument_rawls_original_position", "sep"),
    ("sep:comparative_berlin_liberty", "sep"),
    ("sep:contested_bioethics_principlism", "sep"),
]

# The SEP bench bank, read for the six questions' expected_sources.
SEP_BANK = "upstream/bench/lanes/sep/questions.toml"
SEP_QUESTION_IDS = {
    "dialectical_gettier_lottery",
    "comparative_locke_reid_personal_identity",
    "concept_qualia_physicalism",
    "argument_rawls_original_position",
    "comparative_berlin_liberty",
    "contested_bioethics_principlism",
}

MAX_SEP_ROWS_PER_ARTICLE = 25
MAX_WIKIPEDIA_ARTICLES = 60
MAX_FEDERALIST_ESSAYS = 85


def sep_documents(path):
    import tomllib

    bank = tomllib.load(open(SEP_BANK, "rb"))
    wanted = {}
    for q in bank["questions"]:
        if q["id"] in SEP_QUESTION_IDS:
            wanted[q["id"]] = list(q.get("expected_sources", []))
    slugs = sorted({s for sources in wanted.values() for s in sources})
    table = pq.read_table(path, columns=["metadata", "text", "category"])
    per_article = {slug: 0 for slug in slugs}
    out = []
    for row in table.to_pylist():
        category = row["category"] or ""
        if category not in per_article:
            continue
        if per_article[category] >= MAX_SEP_ROWS_PER_ARTICLE:
            continue
        text = (row["text"] or "").strip()
        if len(text) < 200:
            continue
        per_article[category] += 1
        url = row["metadata"] or f"https://plato.stanford.edu/entries/{category}/"
        out.append(
            {
                "id": f"sep:{category}:{per_article[category]}",
                "source": "sep",
                "title": category.replace("-", " ").title(),
                "url": url,
                "category": category,
                "text": text,
            }
        )
    print(f"sep: {len(out)} documents over {len(slugs)} articles", file=sys.stderr)
    return out


def wikipedia_documents(path):
    table = pq.read_table(path, columns=["id", "url", "title", "text"])
    out = []
    for row in table.to_pylist():
        text = (row["text"] or "").strip()
        if len(text) < 800:
            continue
        out.append(
            {
                "id": f"wikipedia:{row['id']}",
                "source": "wikipedia",
                "title": row["title"],
                "url": row["url"],
                "text": text,
            }
        )
        if len(out) >= MAX_WIKIPEDIA_ARTICLES:
            break
    print(f"wikipedia: {len(out)} articles", file=sys.stderr)
    return out


def federalist_documents(path):
    raw = open(path, encoding="utf-8", errors="replace").read()
    # The essays start at "FEDERALIST No. 1"; the Gutenberg header and
    # license are not part of the corpus.
    start = raw.find("FEDERALIST No. 1")
    if start < 0:
        raise SystemExit(f"{path}: no 'FEDERALIST No. 1' marker")
    body = raw[start:]
    marks = list(re.finditer(r"^FEDERALIST No\. (\d+)\s*$", body, re.M))
    out = []
    for i, m in enumerate(marks[:MAX_FEDERALIST_ESSAYS]):
        end = marks[i + 1].start() if i + 1 < len(marks) else len(body)
        text = body[m.end() : end].strip()
        if len(text) < 500:
            continue
        number = int(m.group(1))
        out.append(
            {
                "id": f"federalist:{number}",
                "source": "federalist-starter",
                "title": f"Federalist No. {number}",
                "url": f"https://www.gutenberg.org/cache/epub/1404/pg1404.txt#{number}",
                "essay": number,
                "text": text,
            }
        )
    print(f"federalist: {len(out)} essays", file=sys.stderr)
    return out


def write_questions(path):
    """The nine questions the fixture is recorded and measured with."""
    import tomllib

    flow = tomllib.load(open("quality/flow/questions.toml", "rb"))
    sep = tomllib.load(open(SEP_BANK, "rb"))
    sep_text = {q["id"]: q["question"] for q in sep["questions"]}
    out = []
    for q in flow["question"]:
        out.append({"id": f"flow:{q['id']}", "text": q["text"]})
    for qid in sorted(SEP_QUESTION_IDS):
        out.append({"id": f"sep:{qid}", "text": sep_text[qid]})
    with open(path, "w", encoding="utf-8") as f:
        json.dump(out, f, indent=1)
    print(f"{path}: {len(out)} questions", file=sys.stderr)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--sep-parquet", required=True)
    ap.add_argument("--wikipedia-parquet", required=True)
    ap.add_argument("--federalist", required=True)
    ap.add_argument("--out", default="quality/lean/fixture/documents.jsonl")
    ap.add_argument("--questions-out", default="quality/lean/fixture/questions.json")
    args = ap.parse_args()
    docs = []
    docs += sep_documents(args.sep_parquet)
    docs += wikipedia_documents(args.wikipedia_parquet)
    docs += federalist_documents(args.federalist)
    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        for d in docs:
            f.write(json.dumps(d, ensure_ascii=False) + "\n")
    chars = sum(len(d["text"]) for d in docs)
    print(
        f"{args.out}: {len(docs)} documents, {chars} text chars, "
        f"{os.path.getsize(args.out)} bytes",
        file=sys.stderr,
    )
    write_questions(args.questions_out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
