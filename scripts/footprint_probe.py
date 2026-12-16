#!/usr/bin/env python3
"""Where a built corpus's bytes go, read from its Lance table without changing it.

The measurement behind docs/OPEN_LAYERS.md §1, kept so its numbers can be
re-run rather than recalled. It is a probe, not the footprint instrument the
design builds (OPEN_LAYERS §5): it reads one `chunks.lance`, knows nothing of
the text bytes a build will record, and gates nothing.

  parts  <chunks.lance>             bytes by column (Arrow size; format 2.0
                                    stores them uncompressed), live vs
                                    unreferenced data files and index
                                    directories, read from the manifest
  layers <chunks.lance> [--rows N]  the first N chunks written as zstd
                                    Parquet layers, and recall@10 of each
                                    vector precision against exact f32 search,
                                    held-out chunk vectors as the queries

The `layers` recall is a proxy: served queries carry the embed space's query
prompt and these do not. Needs pylance, pyarrow and numpy; run it with
`python3 -I`.
"""

import argparse
import json
import os
import sys
import tempfile

import lance
import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq


def tree_bytes(path):
    return sum(
        os.path.getsize(os.path.join(root, name))
        for root, _, names in os.walk(path)
        for name in names
    )


def parts(path):
    ds = lance.dataset(path)
    rows = ds.count_rows()
    print(f"{path}: {rows} rows, file format {ds.data_storage_version}, "
          f"{len(ds.versions())} versions")
    sizes = {field.name: 0 for field in ds.schema}
    for batch in ds.to_batches(batch_size=20_000):
        for name in batch.schema.names:
            sizes[name] += batch.column(name).nbytes
    text = sizes.get("content", 0)
    for name, size in sorted(sizes.items(), key=lambda kv: -kv[1]):
        ratio = f"{size / text:6.2f}x content" if text else ""
        print(f"  column {name:16s} {size / 1e9:8.3f} GB  {size / rows:7.0f} B/row  {ratio}")

    live_files = {df.path for fragment in ds.get_fragments() for df in fragment.data_files()}
    data_dir = os.path.join(path, "data")
    all_files = os.listdir(data_dir)
    live = sum(os.path.getsize(os.path.join(data_dir, f)) for f in all_files if f in live_files)
    total = sum(os.path.getsize(os.path.join(data_dir, f)) for f in all_files)
    print(f"  data files: {len(live_files)} live {live / 1e9:.2f} GB; "
          f"{len(all_files) - len(live_files)} unreferenced {(total - live) / 1e9:.2f} GB")

    live_indices = {str(index["uuid"]): index["name"] for index in ds.list_indices()}
    indices_dir = os.path.join(path, "_indices")
    unreferenced = 0
    for entry in os.listdir(indices_dir):
        size = tree_bytes(os.path.join(indices_dir, entry))
        if entry in live_indices:
            print(f"  index {live_indices[entry]:16s} {size / 1e9:8.3f} GB")
        else:
            unreferenced += size
    print(f"  index directories: {len(live_indices)} live; "
          f"{len(os.listdir(indices_dir)) - len(live_indices)} unreferenced "
          f"{unreferenced / 1e9:.2f} GB")


def recall_at_10(queries, exact_base, approx_base):
    exact = np.argsort(-(queries @ exact_base.T), axis=1)[:, :10]
    approx = np.argsort(-(queries @ approx_base.T), axis=1)[:, :10]
    return float(np.mean([len(set(a) & set(b)) / 10 for a, b in zip(exact, approx)]))


def layers(path, rows, held_out=1_000):
    ds = lance.dataset(path)
    columns = ["content", "title", "url", "source_doc_id", "metadata", "embedding"]
    table = ds.to_table(columns=columns, limit=rows + held_out)
    base, held = table.slice(0, rows), table.slice(rows, held_out)
    text = sum(len(s.encode()) for s in base.column("content").to_pylist())
    print(f"{path}: first {rows} chunks, {text / 1e6:.1f} MB chunk text")

    out = tempfile.mkdtemp()

    def written(name, columns):
        target = os.path.join(out, name)
        pq.write_table(pa.table(columns), target, compression="zstd")
        size = os.path.getsize(target)
        os.remove(target)
        return size

    docs = base.column("source_doc_id").to_pylist()
    first = {}
    for i, doc in enumerate(docs):
        first.setdefault(doc, i)
    doc_ids = list(first)
    doc_index = {doc: i for i, doc in enumerate(doc_ids)}
    pick = lambda column: [base.column(column)[first[d]].as_py() for d in doc_ids]
    sizes = {
        "documents (no text)": written("documents.parquet", {
            "doc_id": doc_ids, "title": pick("title"), "url": pick("url"),
            "metadata": pick("metadata")}),
        "chunks (inline text)": written("chunks.parquet", {
            "doc": pa.array([doc_index[d] for d in docs], pa.int32()),
            "text": base.column("content")}),
        "metadata JSON per chunk": written("metadata.parquet", {"metadata": base.column("metadata")}),
    }

    vectors = np.stack(base.column("embedding").to_numpy(zero_copy_only=False)).astype(np.float32)
    queries = np.stack(held.column("embedding").to_numpy(zero_copy_only=False)).astype(np.float32)
    vectors /= np.linalg.norm(vectors, axis=1)[:, None]
    queries /= np.linalg.norm(queries, axis=1)[:, None]
    dims = vectors.shape[1]
    fixed = lambda a, t: pa.FixedSizeListArray.from_arrays(pa.array(a.ravel(), t), dims)
    lo, hi = vectors.min(0), vectors.max(0)
    scale = (hi - lo) / 255
    as_u8 = np.round((vectors - lo) / scale).astype(np.uint8)
    as_f16 = vectors.astype(np.float16)
    sizes["embeddings f32"] = written("f32.parquet", {"embedding": fixed(vectors, pa.float32())})
    sizes["embeddings f16"] = written("f16.parquet", {"embedding": fixed(as_f16, pa.float16())})
    sizes["embeddings 1-byte"] = written("u8.parquet", {"embedding": fixed(as_u8, pa.uint8())})
    os.rmdir(out)

    for name, size in sizes.items():
        print(f"  {name:24s} {size / 1e6:9.1f} MB  {size / text:5.2f}x chunk text")
    recalls = {
        "f16": recall_at_10(queries, vectors, as_f16.astype(np.float32)),
        "1-byte": recall_at_10(queries, vectors, as_u8.astype(np.float32) * scale + lo),
        "sign bits": recall_at_10(queries, vectors, np.where(vectors > 0, 1.0, -1.0)),
    }
    print("  recall@10 vs exact f32, " + json.dumps(recalls))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("parts").add_argument("path")
    layer = sub.add_parser("layers")
    layer.add_argument("path")
    layer.add_argument("--rows", type=int, default=100_000)
    args = parser.parse_args()
    if args.command == "parts":
        parts(args.path)
    else:
        layers(args.path, args.rows)
    return 0


if __name__ == "__main__":
    sys.exit(main())
