#!/usr/bin/env python3
"""Check a corpus's open layers with DuckDB.

  python3 scripts/layers_check.py <index-dir>
  python3 scripts/layers_check.py --repo <published-repo>

The layers are the corpus (docs/OPEN_LAYERS.md): `documents/` holds each
document's text, `chunks/` holds each chunk's text and place, and
`embeddings/` holds one vector per distinct embedded text. This reads them
without CEC and checks what makes them a corpus rather than three folders:

  - every chunk names a document (`doc_id`, `ordinal`);
  - every chunk names an embedding (`embed_hash`);
  - every embedding has the recorded dimensions;
  - every document's `text_sha256` is the SHA-256 of its text;
  - every placed chunk's `start_char..end_char` is its body in the document
    text (the chunk's title header is not part of the span);
  - `text_bytes` is the documents' UTF-8 bytes.

An unplaced chunk (`0..0`) is counted, not failed: the export names it. The
check exits 1 on any broken invariant, 3 when DuckDB or pyarrow is missing.

The index mode reads `_corpus_meta.json`; the repo mode reads
`cec-manifest.json` (the published card). The layer globs are the same.
"""
import argparse
import hashlib
import json
import pathlib
import sys


def read_card(root: pathlib.Path, repo: bool) -> dict:
    name = "cec-manifest.json" if repo else "_corpus_meta.json"
    path = root / name
    if not path.is_file():
        raise SystemExit(f"failed: no {path}")
    return json.loads(path.read_text())


def layer_glob(root: pathlib.Path, layer: str) -> str:
    return str(root / layer / "*.parquet")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("root", type=pathlib.Path)
    ap.add_argument("--repo", action="store_true")
    ap.add_argument("--out", type=pathlib.Path, default=None)
    args = ap.parse_args()
    root = args.root
    if not root.is_dir():
        print(f"failed: no directory at {root}")
        return 1
    card = read_card(root, args.repo)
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
    failed = False

    def scalar(query: str):
        return con.execute(query).fetchone()

    documents = layer_glob(root, "documents")
    chunks = layer_glob(root, "chunks")
    embeddings = layer_glob(root, "embeddings")
    for layer, glob in (("documents", documents), ("chunks", chunks), ("embeddings", embeddings)):
        try:
            rows = con.execute(f"select count(*) from read_parquet('{glob}')").fetchone()[0]
        except Exception as e:  # duckdb's error hierarchy
            print(f"failed: {layer}: {e}")
            return 1
        print(f"{layer}: {rows} rows")
        if rows == 0:
            print(f"failed: {layer} is empty")
            failed = True

    count, text_bytes = scalar(
        f"select count(*), coalesce(sum(strlen(text)), 0) from read_parquet('{documents}')"
    )
    print(f"documents: {count} rows, {text_bytes} text bytes")
    if args.repo:
        want = card.get("text_bytes")
        dimensions = (card.get("embed_space") or {}).get("dimensions")
    else:
        want = card.get("text_bytes")
        dimensions = card.get("embedding_dimensions")
    if want is not None and text_bytes != want:
        print(f"failed: text_bytes is {text_bytes}, the card says {want}")
        failed = True
    if dimensions is None:
        print("failed: the card names no embedding dimensions")
        failed = True

    missing_docs = scalar(
        f"select count(*) from read_parquet('{chunks}') c left join read_parquet('{documents}') d "
        "on c.doc_id = d.doc_id and c.ordinal = d.ordinal where d.doc_id is null"
    )[0]
    print(f"chunks with no document: {missing_docs}")
    if missing_docs:
        failed = True

    missing_vectors = scalar(
        f"select count(*) from read_parquet('{chunks}') c left join read_parquet('{embeddings}') e "
        "on c.embed_hash = e.embed_hash where e.embed_hash is null"
    )[0]
    print(f"chunks with no embedding: {missing_vectors}")
    if missing_vectors:
        failed = True

    if dimensions is not None:
        bad_dims = scalar(
            f"select count(*) from read_parquet('{embeddings}') where len(embedding) <> {int(dimensions)}"
        )[0]
        print(f"embeddings with the wrong dimensions: {bad_dims} (want {dimensions})")
        if bad_dims:
            failed = True

    # SHA-256 of each document's text, and the chunk span against the body.
    docs = con.execute(
        f"select doc_id, ordinal, text_sha256, text from read_parquet('{documents}')"
    ).fetchall()
    by_key = {(doc_id, ordinal): (text_sha256, text) for doc_id, ordinal, text_sha256, text in docs}
    bad_hash = 0
    for doc_id, ordinal, text_sha256, text in docs:
        if hashlib.sha256(text.encode("utf-8")).hexdigest() != text_sha256:
            bad_hash += 1
            if bad_hash <= 5:
                print(f"  text hash mismatch: {doc_id} #{ordinal}")
    print(f"documents whose text does not hash to text_sha256: {bad_hash}")
    if bad_hash:
        failed = True

    placed = 0
    unplaced = 0
    bad_span = 0
    chunk_rows = con.execute(
        f"select chunk_id, doc_id, ordinal, start_char, end_char, text from read_parquet('{chunks}')"
    ).fetchall()
    for chunk_id, doc_id, ordinal, start_char, end_char, text in chunk_rows:
        document = by_key.get((doc_id, ordinal))
        if document is None:
            continue
        doc_text = document[1]
        if text is None:
            bad_span += 1
            if bad_span <= 5:
                print(f"  chunk {chunk_id} has no text")
            continue
        body = text
        if text and "\n\n" in text:
            body = text.split("\n\n", 1)[1]
        if start_char == 0 and end_char == 0:
            unplaced += 1
            continue
        placed += 1
        if doc_text[start_char:end_char] != body:
            bad_span += 1
            if bad_span <= 5:
                print(f"  span mismatch: chunk {chunk_id} ({doc_id} #{ordinal} {start_char}..{end_char})")
    print(f"placed chunks: {placed}; unplaced (0..0): {unplaced}; span mismatches: {bad_span}")
    if bad_span:
        failed = True

    summary = {
        "root": str(root),
        "repo": args.repo,
        "documents": count,
        "chunks": len(chunk_rows),
        "embeddings": scalar(f"select count(*) from read_parquet('{embeddings}')")[0],
        "text_bytes": text_bytes,
        "missing_documents": missing_docs,
        "missing_embeddings": missing_vectors,
        "wrong_dimensions": bad_dims if dimensions is not None else None,
        "bad_text_hashes": bad_hash,
        "placed": placed,
        "unplaced": unplaced,
        "bad_spans": bad_span,
        "passed": not failed,
    }
    print("passed" if not failed else "failed")
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(summary, indent=2) + "\n")
        print(f"wrote {args.out}")
    return 0 if not failed else 1


if __name__ == "__main__":
    sys.exit(main())
