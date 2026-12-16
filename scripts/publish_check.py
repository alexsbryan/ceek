#!/usr/bin/env python3
"""Read a published documents repo with DuckDB and `datasets`.

`ceek-enrich publish <corpus> --out <dir>` writes the §3 documents layer, the
card and `cec-manifest.json` (docs/OPEN_LAYERS.md §9). This script checks the
repo the way a reader without CEC does:

  python3 scripts/publish_check.py /path/to/repo
  uv run --with datasets python3 scripts/publish_check.py /path/to/repo

Exit: 0 passed, 1 failed, 3 could-not-judge (`datasets` is not installed).
"""
import argparse
import hashlib
import json
import pathlib
import sys


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("repo", type=pathlib.Path)
    args = ap.parse_args()
    repo = args.repo
    manifest_path = repo / "cec-manifest.json"
    if not manifest_path.is_file():
        print(f"failed: no {manifest_path}")
        return 1
    manifest = json.loads(manifest_path.read_text())
    if manifest.get("layout") != 1:
        print(f"failed: layout {manifest.get('layout')} is not 1")
        return 1
    if not manifest.get("files"):
        print("failed: the manifest lists no files")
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

    failed = False
    for entry in manifest["files"]:
        path = repo / entry["path"]
        if not path.is_file():
            print(f"failed: {entry['path']} is missing")
            failed = True
            continue
        raw = path.read_bytes()
        if len(raw) != entry["bytes"]:
            print(f"failed: {entry['path']} is {len(raw)} bytes, manifest says {entry['bytes']}")
            failed = True
        digest = hashlib.sha256(raw).hexdigest()
        if digest != entry["sha256"]:
            print(f"failed: {entry['path']} hashes to {digest}, manifest says {entry['sha256']}")
            failed = True
        rows = pq.read_table(path).num_rows
        if rows != entry["rows"]:
            print(f"failed: {entry['path']} has {rows} rows, manifest says {entry['rows']}")
            failed = True

    con = duckdb.connect()
    counts = {}
    queries = [
        ("documents", "select doc_id, title, text from read_parquet(?) order by doc_id"),
        (
            "chunks",
            "select chunk_id, doc_id, ordinal, start_char, end_char, text from read_parquet(?) order by chunk_id",
        ),
        ("embeddings", "select embed_hash, len(embedding) from read_parquet(?) order by embed_hash"),
    ]
    for ontology in manifest.get("ontologies", []):
        name = ontology["name"]
        queries.append(
            (
                f"ontology-{name}",
                "select record_id, record_type, kind, chunk_id, quote from read_parquet(?) order by record_id",
            )
        )
    for layer, query in queries:
        directory = layer.replace("ontology-", "ontology/")
        glob = str(repo / directory / "*.parquet")
        rows = con.execute(query, [glob]).fetchall()
        counts[layer] = len(rows)
        print(f"duckdb {layer}: {counts[layer]} rows")
        if not rows:
            print(f"failed: DuckDB read no {layer} rows")
            failed = True

    try:
        from datasets import load_dataset
    except ImportError:
        print("datasets: not installed — could not judge; run with `uv run --with datasets`")
        return 3 if not failed else 1
    for layer in counts:
        try:
            ds = load_dataset(str(repo), layer, split="train")
        except Exception as e:  # datasets raises its own hierarchy
            print(f"failed: datasets could not load the {layer} config: {e}")
            return 1
        print(f"datasets {layer}: {len(ds)} rows, columns {ds.column_names}")
        if len(ds) != counts[layer]:
            print(
                f"failed: datasets read {len(ds)} {layer} rows, DuckDB read {counts[layer]}"
            )
            failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
