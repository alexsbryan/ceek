#!/usr/bin/env python3
"""Read an ontology family with DuckDB and `datasets`, and resolve its citations.

  python3 scripts/ontology_check.py <index-dir> <family-name>
  uv run --with datasets --with duckdb --with pyarrow \
    python3 scripts/ontology_check.py <index-dir> <family-name>

A placed record (a `chunk_id`) must have its `quote` in that chunk's text,
under placement rule v1 (docs/SEP_EVAL_PLAN.md step 4): NFKC, zero-width
characters removed, curly quotes straightened, whitespace collapsed, case
kept; ellipses split the quote into fragments, and every fragment must be in
the one chunk. An unplaced record is named. Exit: 0 passed, 1 failed,
3 could-not-judge.
"""
import argparse
import pathlib
import re
import sys
import unicodedata

ZERO_WIDTH = dict.fromkeys(map(ord, "\u200b\u200c\u200d\u2060\ufeff"), None)


def canonical(text: str) -> str:
    """The canonical form placement rule v1 matches on."""
    text = unicodedata.normalize("NFKC", text or "").translate(ZERO_WIDTH)
    text = text.replace("\u2018", "'").replace("\u2019", "'").replace("\u02bc", "'")
    text = text.replace("\u201c", '"').replace("\u201d", '"')
    return " ".join(text.split())


def fragments(quote: str) -> list[str]:
    """The quote's fragments: ellipses split it, each fragment canonicalised."""
    quote = quote.replace("\u2026", "...")
    parts = [canonical(part) for part in re.split(r"\.{3,}", quote)]
    return [part for part in parts if part]


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("index", type=pathlib.Path)
    ap.add_argument("name")
    args = ap.parse_args()
    family = args.index / "ontology" / args.name
    if not family.is_dir():
        print(f"failed: no family at {family}")
        return 1
    try:
        import duckdb
    except ImportError:
        print("could not judge: duckdb is not installed")
        return 3
    try:
        import pyarrow.parquet as pq
    except ImportError:
        print("could not judge: pyarrow is not installed")
        return 3

    con = duckdb.connect()
    glob = str(family / "*.parquet")
    total, placed, unplaced = con.execute(
        "select count(*), count(chunk_id), count(*) - count(chunk_id) from read_parquet(?)",
        [glob],
    ).fetchone()
    print(f"duckdb: {total} records, {placed} placed, {unplaced} unplaced")
    kinds = con.execute(
        "select record_type, kind, count(*) from read_parquet(?) group by 1,2 order by 1,2",
        [glob],
    ).fetchall()
    print(f"duckdb: kinds {kinds}")

    chunks = args.index / "chunks"
    failed = False
    if placed:
        if not chunks.is_dir():
            print("failed: the family has placed records but the index has no chunks layer")
            failed = True
        else:
            chunk_glob = str(chunks / "*.parquet")
            rows = con.execute(
                "select o.record_id, o.chunk_id, o.quote, c.text from read_parquet(?) o "
                "left join read_parquet(?) c on c.chunk_id = o.chunk_id "
                "where o.chunk_id is not null",
                [glob, chunk_glob],
            ).fetchall()
            resolved = 0
            failures = []
            for record_id, chunk_id, quote, text in rows:
                if text is None:
                    failures.append((record_id, chunk_id, "no chunk"))
                    continue
                if not quote:
                    failures.append((record_id, chunk_id, "no quote"))
                    continue
                haystack = canonical(text)
                if all(fragment in haystack for fragment in fragments(quote)):
                    resolved += 1
                else:
                    failures.append((record_id, chunk_id, quote))
            print(f"duckdb: {resolved}/{placed} placed citations resolve")
            if len(rows) != placed:
                print(
                    f"failed: {placed - len(rows)} placed records name a chunk id "
                    "the chunks layer does not hold"
                )
                failed = True
            if failures:
                print(f"failed: {len(failures)} placed citations do not resolve; first:")
                for record_id, chunk_id, quote in failures[:10]:
                    print(f"  {record_id} -> chunk {chunk_id}: {quote!r}")
                failed = True

    try:
        from datasets import load_dataset
    except ImportError:
        print("datasets: not installed — could not judge; run with `uv run --with datasets`")
        return 3 if not failed else 1
    try:
        ds = load_dataset("parquet", data_files=str(family / "*.parquet"), split="train")
    except Exception as e:  # datasets raises its own hierarchy
        print(f"failed: datasets could not read the family: {e}")
        return 1
    print(f"datasets: {len(ds)} rows, columns {ds.column_names}")
    if len(ds) != total:
        print(f"failed: datasets read {len(ds)} rows, DuckDB read {total}")
        failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
