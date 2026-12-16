#!/usr/bin/env python3
"""Write the SEP source parquet as the documents layer's JSONL.

The `AiresPucrs/stanford-encyclopedia-philosophy` parquet stores each row's
`metadata`, `text` and `category` as a stringified Python list (the article's
URL, section texts and title). The old SEP index's chunks carry the article
URL, the title and the section text; its `documents` table and `texts/` store
are gone. This script writes one JSON object per parquet row — the document
the old `documents` table held — so `ceek-enrich export-layers --documents`
can rebuild the documents layer exactly and match the old chunks to it.

  python3 scripts/sep_documents.py \
    --parquet ~/.svrnmesh/indexes/_downloads/sep.parquet \
    --out /tmp/sep-documents.jsonl

`doc_id` is the article URL (the old chunks' `source_doc_id`), `ordinal` is
the row's position among its article's rows, and `text` is the row's section
texts joined by a blank line. `--custody` stamps the documents (the SEP is
not open; `personal` is the conservative class).
"""
import argparse
import ast
import json
import pathlib
import sys

import pyarrow.parquet as pq


def as_list(value):
    if value is None:
        return []
    if isinstance(value, str):
        text = value.strip()
        if text.startswith("[") and text.endswith("]"):
            try:
                parsed = ast.literal_eval(text)
            except (SyntaxError, ValueError):
                return [text]
            if isinstance(parsed, list):
                return parsed
        return [text]
    return [value]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--parquet", type=str, default=None)
    ap.add_argument("--out", type=str, default=None)
    ap.add_argument("--custody", default="personal")
    args = ap.parse_args()

    parquet = args.parquet or str(
        pathlib.Path.home() / ".svrnmesh/indexes/_downloads/sep.parquet"
    )
    out_path = args.out or "/tmp/sep-documents.jsonl"

    table = pq.read_table(parquet, columns=["metadata", "text", "category"])
    ordinals = {}
    documents = 0
    with open(out_path, "w", encoding="utf-8") as out:
        for row in table.to_pylist():
            urls = as_list(row["metadata"])
            titles = as_list(row["category"])
            texts = as_list(row["text"])
            url = urls[0] if urls else None
            title = titles[0] if titles else None
            if not url or not title:
                continue
            text = "\n\n".join(part.strip() for part in texts if part).strip()
            if not text:
                continue
            ordinal = ordinals.get(url, 0)
            ordinals[url] = ordinal + 1
            document = {
                "doc_id": url,
                "ordinal": ordinal,
                "title": title,
                "url": url,
                "text": text,
                "metadata": json.dumps({"category": title}),
                "custody": args.custody,
                "extractor": "parquet@0.1.0",
            }
            out.write(json.dumps(document) + "\n")
            documents += 1
    print(
        f"wrote {documents} documents over {len(ordinals)} articles to {out_path}",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
