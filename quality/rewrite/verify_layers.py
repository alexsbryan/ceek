#!/usr/bin/env python3
"""Independently verify a ceek rewrite package from its manifest and bytes.

Standard library only: this module imports no engine code and does not decode
Parquet. It verifies the manifest's exact bytes against the reference revision,
every named layer file's SHA-256, the recipe/reading JSON shape, the derived
index digest, the optional embedding layer and the portable identity fields
(licence, grant and ordered record numbering).

CLI:
    python3 quality/rewrite/verify_layers.py <package-dir> [--reference <ref.json>]

The reference is a JSON object with ``version``, ``corpus`` and ``revision``.
Exit 0 prints ``passed``; exit 1 prints ``failed: <reason>`` to stderr.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import sys
from pathlib import Path

VERSION = 1
_HEX = frozenset("0123456789abcdef")
_REQUIRED = ("documents", "recipe", "reading", "index")
_ALLOWED_KEYS = frozenset(
    (
        "version",
        "corpus",
        "documents",
        "recipe",
        "reading",
        "index",
        "embed_space",
        "graph",
        "license",
        "grant",
        "numbering",
        "embeddings",
    )
)
_GRANTS = frozenset(("Public", "Personal"))
_NORMALIZATIONS = frozenset(("none", "l2"))


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _hex64(value, field: str) -> str:
    if not isinstance(value, str) or len(value) != 64 or any(c not in _HEX for c in value):
        raise ValueError(f"manifest {field} must be 64 lowercase hexadecimal digits")
    return value


def _is_int(value) -> bool:
    return type(value) is int


def _read_json(path: Path, label: str):
    try:
        data = path.read_bytes()
    except OSError as error:
        raise ValueError(f"missing {label}: {error}") from None
    try:
        return data, json.loads(data)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"{label} is not valid UTF-8 JSON: {error}") from None


def _check_bytes(root: Path, name: str, expected: str) -> bytes:
    path = root / name
    try:
        data = path.read_bytes()
    except OSError as error:
        raise ValueError(f"missing layer {name}: {error}") from None
    actual = _sha256(data)
    if actual != expected:
        raise ValueError(f"{name} sha256 mismatch: expected {expected}, got {actual}")
    return data


def _check_embed_space(space) -> dict:
    if not isinstance(space, dict) or set(space) != {"encoder", "normalization", "dimension"}:
        raise ValueError(
            "manifest embed_space must contain encoder, normalization and dimension"
        )
    encoder = space["encoder"]
    if not isinstance(encoder, str) or not encoder.strip():
        raise ValueError("manifest embed_space encoder must be a nonempty string")
    if space["normalization"] not in _NORMALIZATIONS:
        raise ValueError("manifest embed_space normalization must be none or l2")
    if not _is_int(space["dimension"]) or space["dimension"] <= 0:
        raise ValueError("manifest embed_space dimension must be a positive integer")
    return space


def _check_numbering(numbering) -> None:
    if not isinstance(numbering, list) or not numbering:
        raise ValueError("manifest numbering must be a nonempty list")
    seen = set()
    for position, entry in enumerate(numbering, 1):
        if not isinstance(entry, dict) or set(entry) != {"number", "id", "record"}:
            raise ValueError(f"manifest numbering entry {position} has the wrong fields")
        if not _is_int(entry["number"]) or entry["number"] != position:
            raise ValueError(f"manifest numbering entry {position} is out of order")
        ident = entry["id"]
        if not isinstance(ident, str) or not ident:
            raise ValueError(f"manifest numbering entry {position} has no id")
        if ident in seen:
            raise ValueError(f"manifest numbering repeats id {ident}")
        seen.add(ident)
        _hex64(entry["record"], f"numbering[{position}].record")


def _check_reading(reading, manifest: dict, recipe: dict) -> None:
    if not isinstance(reading, list):
        raise ValueError("reading.json must be a list")
    fields = recipe.get("ontology", {}).get("fields")
    if not isinstance(fields, dict) or not fields:
        raise ValueError("recipe.json declares no ontology fields")
    index: dict[str, list[list[int]]] = {}
    for document, entry in enumerate(reading):
        if entry is None:
            continue
        if not isinstance(entry, dict):
            raise ValueError(f"reading entry {document} must be an object or null")
        if entry.get("recipe") != manifest["recipe"]:
            raise ValueError(f"reading entry {document} is bound to another recipe")
        _hex64(entry.get("record"), f"reading[{document}].record")
        findings = entry.get("findings")
        if not isinstance(findings, list):
            raise ValueError(f"reading entry {document} has no findings list")
        for position, finding in enumerate(findings):
            if not isinstance(finding, dict):
                raise ValueError(f"reading entry {document} finding {position} is not an object")
            fact = finding.get("fact")
            if not isinstance(fact, dict):
                raise ValueError(f"reading entry {document} finding {position} has no fact")
            if not all(
                isinstance(fact.get(key), str) and fact.get(key).strip()
                for key in ("subject", "field", "value")
            ):
                raise ValueError(
                    f"reading entry {document} finding {position} has an empty fact field"
                )
            if fact["field"] not in fields:
                raise ValueError(
                    f"reading entry {document} finding {position} names undeclared field {fact['field']}"
                )
            start, end = finding.get("start"), finding.get("end")
            if not _is_int(start) or not _is_int(end) or start < 0 or end <= start:
                raise ValueError(
                    f"reading entry {document} finding {position} has an invalid span"
                )
            index.setdefault(fact["field"], []).append([document, position])
    encoded = json.dumps(
        index, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")
    actual = _sha256(encoded)
    if actual != manifest["index"]:
        raise ValueError(
            f"derived index digest mismatch: expected {manifest['index']}, got {actual}"
        )


def _check_embeddings(layer, space: dict) -> int:
    if not isinstance(layer, dict) or set(layer) != {"stamp", "vectors"}:
        raise ValueError("embeddings.json must contain stamp and vectors")
    stamp = layer["stamp"]
    if not isinstance(stamp, dict) or stamp != space:
        raise ValueError("embeddings.json stamp does not match the manifest embed_space")
    vectors = layer["vectors"]
    if not isinstance(vectors, list):
        raise ValueError("embeddings.json vectors must be a list")
    dimension = space["dimension"]
    seen = set()
    for position, item in enumerate(vectors):
        if not isinstance(item, dict) or set(item) != {
            "document_id",
            "passage_id",
            "vector",
        }:
            raise ValueError(f"embeddings.json vector {position} has the wrong fields")
        for key in ("document_id", "passage_id"):
            if not isinstance(item[key], str) or not item[key]:
                raise ValueError(f"embeddings.json vector {position} has an empty {key}")
        passage = item["passage_id"]
        if passage in seen:
            raise ValueError(f"embeddings.json repeats passage {passage}")
        seen.add(passage)
        vector = item["vector"]
        if not isinstance(vector, list) or len(vector) != dimension:
            raise ValueError(
                f"embeddings.json vector {position} does not have dimension {dimension}"
            )
        total = 0.0
        for value in vector:
            if isinstance(value, bool) or not isinstance(value, (int, float)):
                raise ValueError(f"embeddings.json vector {position} is not numeric")
            number = float(value)
            if not math.isfinite(number):
                raise ValueError(f"embeddings.json vector {position} is not finite")
            total += number * number
        if total == 0.0:
            raise ValueError(f"embeddings.json vector {position} has zero norm")
    return len(vectors)


def verify(package, reference=None) -> dict:
    """Verify one package directory and optionally an explicit reference."""
    root = Path(package)
    if not root.is_dir():
        raise ValueError(f"no package directory at {root}")
    manifest_bytes, manifest = _read_json(root / "manifest.json", "manifest.json")
    if not isinstance(manifest, dict):
        raise ValueError("manifest.json must be an object")
    unknown = set(manifest) - _ALLOWED_KEYS
    if unknown:
        raise ValueError(f"manifest has unknown fields: {sorted(unknown)}")
    if not _is_int(manifest.get("version")) or manifest["version"] != VERSION:
        raise ValueError("unsupported layout version")
    corpus = manifest.get("corpus")
    if not isinstance(corpus, str) or not corpus.strip():
        raise ValueError("manifest corpus must be a nonempty string")
    for field in _REQUIRED:
        _hex64(manifest.get(field), field)
    if "graph" in manifest:
        _hex64(manifest["graph"], "graph")

    license = manifest.get("license")
    grant = manifest.get("grant")
    numbering = manifest.get("numbering")
    portable = license is not None or grant is not None or numbering is not None
    if portable:
        if license is None:
            raise ValueError("portable package is missing license")
        if not isinstance(license, str) or not license.strip():
            raise ValueError("missing license")
        if grant is None:
            raise ValueError("portable package is missing grant")
        if grant not in _GRANTS:
            raise ValueError(f"unknown grant {grant!r}")
        if numbering is None:
            raise ValueError("portable package is missing record numbering")
        _check_numbering(numbering)

    space = manifest.get("embed_space")
    embeddings_digest = manifest.get("embeddings")
    if (space is None) != (embeddings_digest is None):
        raise ValueError("embedding space and embeddings layer must be present together")
    if space is not None:
        if not portable:
            raise ValueError("portable package must bind license, grant and record numbering")
        space = _check_embed_space(space)
        _hex64(embeddings_digest, "embeddings")

    revision = _sha256(manifest_bytes)
    if reference is not None:
        if isinstance(reference, (str, Path)):
            _, reference = _read_json(Path(reference), "reference.json")
        if not isinstance(reference, dict):
            raise ValueError("reference must be an object")
        if not _is_int(reference.get("version")) or reference["version"] != VERSION:
            raise ValueError("unsupported layout version")
        if reference.get("corpus") != corpus:
            raise ValueError("wrong snapshot: corpus differs")
        if reference.get("revision") != revision:
            raise ValueError(
                f"wrong snapshot: manifest hashes to {revision}, reference says {reference.get('revision')}"
            )

    _check_bytes(root, "documents.parquet", manifest["documents"])
    _, recipe = _read_json(root / "recipe.json", "recipe.json")
    _check_bytes(root, "recipe.json", manifest["recipe"])
    if not isinstance(recipe, dict) or recipe.get("corpus") != corpus:
        raise ValueError("recipe.json names another corpus")
    _, reading = _read_json(root / "reading.json", "reading.json")
    _check_bytes(root, "reading.json", manifest["reading"])
    _check_reading(reading, manifest, recipe)
    if "graph" in manifest:
        _check_bytes(root, "graph.json", manifest["graph"])

    vectors = 0
    if space is not None:
        _, layer = _read_json(root / "embeddings.json", "embeddings.json")
        _check_bytes(root, "embeddings.json", manifest["embeddings"])
        vectors = _check_embeddings(layer, space)

    return {
        "corpus": corpus,
        "revision": revision,
        "portable": portable,
        "vectors": vectors,
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("package", type=Path)
    parser.add_argument("--reference", type=Path, default=None)
    args = parser.parse_args(argv)
    try:
        verify(args.package, args.reference)
    except (OSError, ValueError) as error:
        print(f"failed: {error}", file=sys.stderr)
        return 1
    print("passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
