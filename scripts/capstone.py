#!/usr/bin/env python3
"""The capstone demo: the corpus as open files, the index as a cache.

The corpus is the 85 Federalist essays from the lean fixture, marked
`custody = "public-web"`. The script:

  1. prepares `quality/capstone/federalist.jsonl`;
  2. runs the lean gate (the footprint and recall proof);
  3. builds the corpus;
  4. runs the atlas pass and exports its `ontology/atlas` family;
  5. publishes the documents/chunks/embeddings layers, the family and the
     snapshot;
  6. reads the layers and the family with DuckDB and `datasets`, and resolves
     the family's placed citations against the chunks layer;
  7. installs the published repo on a clean data root with `--from` (no pass);
  8. deletes the index and rebuilds it from the layers;
  9. deletes the records store and rebuilds it from the family.

Usage:

  python3 scripts/capstone.py [--clean] [--upload] [--delete]

Env:

  SOVEREIGN_DATA_DIR   the build's data root (default demo/capstone/data)
  CAPSTONE_CLEAN       the clean install's data root (default demo/capstone/clean)
  CAPSTONE_REPO        the published repo (default demo/capstone/repo)
  EMBED_MODEL          the model stem (default qwen-embedding-0.6b)
  HF_REPO              the Hub repo id for the card / `[prebuilt]` (default REPLACE_ME)
  HF_TOKEN             the Hub CLI's token, for --upload
"""
import argparse
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "quality/lean/fixture/documents.jsonl"
CAPSTONE = ROOT / "quality/capstone"
DEMO = ROOT / "demo/capstone"
MODEL = os.environ.get("EMBED_MODEL", "qwen-embedding-0.6b")
HF_REPO = os.environ.get("HF_REPO", "REPLACE_ME")


def cec(*args: str, data_dir: pathlib.Path) -> None:
    env = dict(os.environ)
    env["SOVEREIGN_DATA_DIR"] = str(data_dir)
    subprocess.run(
        ["cargo", "run", "-q", "-p", "ceek-enrich", "--", *args],
        cwd=ROOT,
        env=env,
        check=True,
    )


def prepare() -> pathlib.Path:
    """The 85 Federalist rows, each with custody public-web."""
    out = CAPSTONE / "federalist.jsonl"
    docs = []
    for line in FIXTURE.read_text().splitlines():
        if not line.strip():
            continue
        row = json.loads(line)
        if row.get("source") != "federalist-starter":
            continue
        row["custody"] = "public-web"
        docs.append(row)
    if len(docs) != 85:
        sys.exit(f"expected 85 Federalist documents, found {len(docs)}")
    out.write_text("\n".join(json.dumps(row) for row in docs) + "\n")
    print(f"prepared {out} ({len(docs)} documents)")
    return out


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def install_recipe(repo: pathlib.Path) -> pathlib.Path:
    """The published recipe with the [prebuilt] block the install checks."""
    text = (repo / "recipe.toml").read_text()
    text = text.replace(
        'path = "federalist.jsonl"', f'path = "{CAPSTONE / "federalist.jsonl"}"'
    )
    manifest = repo / "cec-manifest.json"
    snapshot = next(iter(sorted(repo.glob("*.tar.zst"))), None)
    block = [
        "\n[prebuilt]",
        f'hf_repo = "{HF_REPO}"',
        'revision = "main"',
        f'manifest_sha256 = "{sha256(manifest)}"',
        'chunk_text = "inline"',
    ]
    if snapshot is not None:
        block += [f'hf_filename = "{snapshot.name}"', f'sha256 = "{sha256(snapshot)}"']
    path = DEMO / "install-recipe.toml"
    path.write_text(text + "\n".join(block) + "\n")
    print(f"wrote {path}")
    return path


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--clean", action="store_true", help="remove demo/capstone first")
    ap.add_argument("--upload", action="store_true", help="upload the repo with `hf upload`")
    ap.add_argument("--delete", action="store_true", help="delete the local layers after a verified upload")
    args = ap.parse_args()

    if args.clean and DEMO.exists():
        shutil.rmtree(DEMO)
    data = pathlib.Path(os.environ.get("SOVEREIGN_DATA_DIR", DEMO / "data"))
    clean = pathlib.Path(os.environ.get("CAPSTONE_CLEAN", DEMO / "clean"))
    repo = pathlib.Path(os.environ.get("CAPSTONE_REPO", DEMO / "repo"))
    for path in (data, clean):
        path.mkdir(parents=True, exist_ok=True)

    prepare()

    print("\n== the gate: the build is lean ==")
    cec("lean-gate", data_dir=data)

    print("\n== build the corpus ==")
    cec(
        "install",
        str(CAPSTONE / "recipe.toml"),
        "--embed-model",
        MODEL,
        data_dir=data,
    )

    print("\n== run the atlas pass ==")
    cec(
        "init",
        "federalist-capstone",
        "--from-corpus",
        "federalist-capstone",
        "--force",
        data_dir=data,
    )
    cec(
        "extract",
        "federalist-capstone",
        "--full",
        "--asker",
        "daemon",
        data_dir=data,
    )
    cec("resolve", "federalist-capstone", "--asker", "daemon", data_dir=data)
    cec("build", "federalist-capstone", "--skip", "backfill", data_dir=data)

    print("\n== export the ontology family ==")
    family = data / "indexes/federalist-capstone/ontology/atlas"
    if family.exists():
        shutil.rmtree(family)
    cec("ontology", "export", "federalist-capstone", data_dir=data)

    print("\n== publish the open layers ==")
    publish = [
        "publish",
        "federalist-capstone",
        "--out",
        str(repo),
        "--hf-repo",
        HF_REPO,
    ]
    if args.upload:
        publish.append("--upload")
    if args.delete:
        publish.append("--delete")
    cec(*publish, data_dir=data)

    print("\n== read the layers without CEC ==")
    subprocess.run(
        [
            "uv",
            "run",
            "--quiet",
            "--with",
            "datasets",
            "--with",
            "duckdb",
            "--with",
            "pyarrow",
            "python",
            "scripts/publish_check.py",
            str(repo),
        ],
        cwd=ROOT,
        check=True,
    )

    print("\n== install on a clean data root (no model call for chunks) ==")
    recipe = install_recipe(repo)
    cec(
        "install",
        str(recipe),
        "--embed-model",
        MODEL,
        "--from",
        str(repo),
        data_dir=clean,
    )
    enrichment = clean / "enrichment/federalist-capstone"
    if enrichment.exists() and any(enrichment.iterdir()):
        sys.exit(f"the clean install ran a pass: {enrichment} is not empty")
    print("  no pass ran: the clean root carries no enrichment state")

    print("\n== delete the index and rebuild it from the layers ==")
    cec("rebuild", "federalist-capstone", data_dir=clean)

    print("\n== read the ontology family without CEC ==")
    subprocess.run(
        [
            "uv",
            "run",
            "--quiet",
            "--with",
            "datasets",
            "--with",
            "duckdb",
            "--with",
            "pyarrow",
            "python",
            "scripts/ontology_check.py",
            str(clean / "indexes/federalist-capstone"),
            "atlas",
        ],
        cwd=ROOT,
        check=True,
    )

    print("\n== delete the records store and rebuild it from the family ==")
    atlas = clean / "indexes/federalist-capstone/atlas"
    if not atlas.is_dir():
        sys.exit(f"the clean install restored no records store at {atlas}")
    shutil.rmtree(atlas)
    cec("ontology", "restore", "federalist-capstone", data_dir=clean)

    print("\n== serve it ==")
    print(
        "  cargo run -p ceek-serve -- --data-dir "
        f"{clean} --embed-model {MODEL}"
    )
    print("  then POST /oicp/v1/align or /v1/knowledge/search on 127.0.0.1:9842")
    return 0


if __name__ == "__main__":
    sys.exit(main())
