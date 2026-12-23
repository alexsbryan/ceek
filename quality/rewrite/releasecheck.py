"""Isolated local release smoke check for a built ceek rewrite binary.

Standard library only, Python 3.11+. The driver takes an explicit binary and
source revision, creates only temporary empty roots, and runs the shipped
offline fixtures without a model, network or user installation.

CLI:
    python3 quality/rewrite/releasecheck.py --binary PATH --revision REV \
        [--expected-sha256 HEX] [--fixtures DIR] [--output FILE]

``--revision`` is a full lowercase 40-digit Git revision. ``--expected-sha256``
binds the binary digest supplied by the caller; a missing binary, a non
executable path or a digest mismatch is refused before any temporary root is
created. On success the command writes one JSON receipt (to stdout or
``--output``) and exits 0. A refusal prints ``refused: <reason>`` to stderr and
exits 1.

Receipt fields
    version, status, revision
        Receipt layout version, ``passed`` on success and the tested revision.
    platform
        Operating system, release and machine architecture.
    binary
        Binary basename, byte size and SHA-256 digest.
    ids
        Normalized identities only: corpus references, citation hashes,
        examined document IDs, install summaries, research claim/witness IDs
        and Wessex read summaries. Temporary paths never appear.
    evidence
        Reopened citation check, exact read passage metadata, package
        verification, research replay, deterministic Markdown digest and the
        independent clean-install comparison.
    refusals
        Exact command, exit status and stderr for the damaged-package and
        modified/forged research report controls.

The Python API exposes ``run_smoke(binary, revision, *, expected_sha256=None,
fixtures=None)`` and ``verify_receipt(receipt, binary, revision, *,
expected_sha256=None)``. Refusals raise ``ReleaseRefusal``.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_FIXTURES = ROOT / "rewrite/fixtures"
REVISION_RE = re.compile(r"[0-9a-f]{40}")
SHA256_RE = re.compile(r"[0-9a-f]{64}")
VERSION = 1
REQUIRED_FIXTURES = (
    "falkirk/recipe.json",
    "falkirk/source",
    "falkirk/first.json",
    "wessex/recipe.json",
    "wessex/source",
)


class ReleaseRefusal(Exception):
    """A release precondition or smoke control refused to pass."""


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _validate_revision(revision: str) -> str:
    if not isinstance(revision, str) or not REVISION_RE.fullmatch(revision):
        raise ReleaseRefusal("revision must be 40 lowercase hexadecimal digits")
    return revision


def _validate_digest(digest: str, label: str) -> str:
    if not isinstance(digest, str) or not SHA256_RE.fullmatch(digest):
        raise ReleaseRefusal(f"{label} must be 64 lowercase hexadecimal digits")
    return digest


def _binary(binary, expected_sha256):
    path = Path(binary)
    if not path.is_file():
        raise ReleaseRefusal(f"binary not found: {path}")
    if not os.access(path, os.X_OK):
        raise ReleaseRefusal(f"binary is not executable: {path}")
    resolved = path.resolve()
    digest = _sha256_file(resolved)
    if expected_sha256 is not None:
        expected = _validate_digest(expected_sha256, "expected binary digest")
        if digest != expected:
            raise ReleaseRefusal(
                f"binary digest mismatch: expected {expected}, got {digest}"
            )
    return resolved, digest, resolved.stat().st_size


def _fixtures(fixtures):
    path = DEFAULT_FIXTURES if fixtures is None else Path(fixtures)
    if not path.is_dir():
        raise ReleaseRefusal(f"fixtures not found: {path}")
    for name in REQUIRED_FIXTURES:
        if not (path / name).exists():
            raise ReleaseRefusal(f"fixture missing: {name}")
    return path.resolve()


def _env():
    return {
        "PATH": os.environ.get("PATH", ""),
        "LC_ALL": "C",
        "LANG": "C",
    }


def _run(binary: Path, args, *, cwd: Path, allow_failure=False):
    try:
        result = subprocess.run(
            [str(binary), *[str(arg) for arg in args]],
            cwd=cwd,
            env=_env(),
            capture_output=True,
            text=True,
            timeout=300,
        )
    except (OSError, subprocess.SubprocessError) as error:
        raise ReleaseRefusal(f"{args[0]} could not run: {error}") from None
    if not allow_failure and result.returncode != 0:
        detail = result.stderr.strip() or result.stdout.strip()
        if not detail:
            detail = f"exit {result.returncode}"
        raise ReleaseRefusal(f"{args[0]} failed: {detail}")
    return result


def _json(binary: Path, args, *, cwd: Path):
    result = _run(binary, args, cwd=cwd)
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise ReleaseRefusal(f"{args[0]} produced invalid JSON: {error}") from None


def _write_json(path: Path, value) -> None:
    path.write_text(json.dumps(value, ensure_ascii=False), encoding="utf-8")


def _answer_summary(answer):
    return {
        "at": answer["at"],
        "status": answer["status"],
        "rows": [
            {
                "field": row["fact"]["field"],
                "subject": row["fact"]["subject"],
                "value": row["fact"]["value"],
                "document": row["cite"]["document"],
                "record_hash": row["cite"]["record_hash"],
                "start": row["cite"]["start"],
                "end": row["cite"]["end"],
                "quote_hash": row["cite"]["quote_hash"],
            }
            for row in answer["rows"]
        ],
        "coverage": {
            "reader": answer["coverage"]["reader"],
            "scope": answer["coverage"]["scope"],
            "examined": list(answer["coverage"]["examined"]),
            "missing": list(answer["coverage"]["missing"]),
        },
    }


def _refusal(result):
    return {
        "exit": result.returncode,
        "message": result.stderr.strip(),
    }


def _expect_refused(result, label: str, needle: str):
    if result.returncode == 0:
        raise ReleaseRefusal(f"{label} was accepted")
    message = result.stderr.strip()
    if not message:
        raise ReleaseRefusal(f"{label} refused without a message")
    if needle not in message:
        raise ReleaseRefusal(f"{label} refused for an unexpected reason: {message}")
    return _refusal(result)


def run_smoke(binary, revision, *, expected_sha256=None, fixtures=None):
    """Run one isolated offline release smoke and return its receipt."""
    revision = _validate_revision(revision)
    binary_path, binary_digest, binary_size = _binary(binary, expected_sha256)
    fixture_path = _fixtures(fixtures)

    falkirk = fixture_path / "falkirk"
    wessex = fixture_path / "wessex"

    with tempfile.TemporaryDirectory(prefix="ceek-releasecheck-") as temporary:
        work = Path(temporary)

        # Build, ask, reopen and check one exact citation.
        falkirk_root = work / "falkirk-root"
        build = _json(
            binary_path,
            [
                "--root",
                falkirk_root,
                "build",
                falkirk / "recipe.json",
                falkirk / "source",
            ],
            cwd=work,
        )
        ask = _json(
            binary_path,
            ["--root", falkirk_root, "ask", "tram.cost"],
            cwd=work,
        )
        answer = ask["answer"]
        if answer["status"] != "Stated" or not answer["rows"]:
            raise ReleaseRefusal("falkirk tram.cost was not stated")
        row = answer["rows"][0]
        if row["fact"]["value"] != "£223,400":
            raise ReleaseRefusal(
                f"falkirk tram.cost value changed: {row['fact']['value']}"
            )
        row_path = work / "row.json"
        cite_path = work / "citation.json"
        _write_json(row_path, row)
        _write_json(cite_path, row["cite"])
        passage = _json(
            binary_path,
            ["--root", falkirk_root, "read", cite_path],
            cwd=work,
        )
        if "£223,400" not in passage["quote"]:
            raise ReleaseRefusal("reopened citation did not contain the cost")
        check = _json(
            binary_path,
            ["--root", falkirk_root, "check", row_path],
            cwd=work,
        )
        if check != {"citation": "Reopened", "support": "Supported"}:
            raise ReleaseRefusal(f"row check changed: {check}")

        # Pack, verify read-only and install into two independent empty roots.
        package_dir = work / "falkirk-package"
        package = _json(
            binary_path,
            ["--root", falkirk_root, "pack", package_dir],
            cwd=work,
        )
        if package != build:
            raise ReleaseRefusal("packed reference does not match the build")
        reference_path = work / "falkirk-reference.json"
        _write_json(reference_path, package)
        verified_package = _json(
            binary_path,
            ["verify-package", package_dir, reference_path],
            cwd=work,
        )
        if verified_package != package:
            raise ReleaseRefusal("verified package reference changed")

        installs = []
        for label in ("clean-1", "clean-2"):
            root = work / label
            installed = _json(
                binary_path,
                ["--root", root, "install", package_dir, reference_path],
                cwd=work,
            )
            if installed != package:
                raise ReleaseRefusal(f"{label} install reference changed")
            installed_ask = _json(
                binary_path,
                ["--root", root, "ask", "tram.cost"],
                cwd=work,
            )
            installs.append(
                {
                    "label": label,
                    "at": installed,
                    "answer": _answer_summary(installed_ask["answer"]),
                }
            )
        install_ask_matches = (
            installs[0]["answer"]["rows"] == installs[1]["answer"]["rows"]
            and installs[0]["answer"]["rows"] == _answer_summary(answer)["rows"]
        )
        if not install_ask_matches:
            raise ReleaseRefusal("clean install answers differ from the build")
        independent_installs_equal = (
            installs[0]["at"] == installs[1]["at"]
            and installs[0]["answer"] == installs[1]["answer"]
        )
        if not independent_installs_equal:
            raise ReleaseRefusal("independent clean installs differ")

        # Research, replay and render in the first clean root.
        plan_path = falkirk / "first.json"
        run_dir = work / "run"
        report = _json(
            binary_path,
            ["--root", work / "clean-1", "research", plan_path, run_dir],
            cwd=work,
        )
        report_path = run_dir / "report.json"
        if not report_path.is_file():
            raise ReleaseRefusal("research did not write report.json")
        report_file = json.loads(report_path.read_text(encoding="utf-8"))
        if report_file != report:
            raise ReleaseRefusal("research report file differs from output")
        if not report.get("finished"):
            raise ReleaseRefusal("research run did not finish")
        verified_run = _json(
            binary_path,
            [
                "--root",
                work / "clean-1",
                "verify-run",
                report_path,
                plan_path,
            ],
            cwd=work,
        )
        if verified_run != report:
            raise ReleaseRefusal("verified report differs from the saved report")
        rendered = _run(
            binary_path,
            [
                "--root",
                work / "clean-1",
                "render-verified",
                report_path,
                plan_path,
            ],
            cwd=work,
        )
        markdown = rendered.stdout
        if "# Research report" not in markdown:
            raise ReleaseRefusal("rendered report is missing its heading")
        if package["revision"] not in markdown:
            raise ReleaseRefusal("rendered report is missing its pinned revision")

        # The same pinned report also verifies in the second clean root.
        verified_second = _json(
            binary_path,
            [
                "--root",
                work / "clean-2",
                "verify-run",
                report_path,
                plan_path,
            ],
            cwd=work,
        )
        if verified_second != report:
            raise ReleaseRefusal("second clean root did not verify the pinned report")

        # Modified quote and forged verdict must both be refused.
        modified = json.loads(report_path.read_text(encoding="utf-8"))
        modified["rounds"][0]["fetches"][0]["quote"] = "not the recorded passage"
        modified_path = work / "modified-report.json"
        _write_json(modified_path, modified)
        modified_refusals = {}
        for key, command in (
            ("verify_run", "verify-run"),
            ("render_verified", "render-verified"),
        ):
            modified_refusals[key] = _expect_refused(
                _run(
                    binary_path,
                    ["--root", work / "clean-1", command, modified_path, plan_path],
                    cwd=work,
                    allow_failure=True,
                ),
                f"modified report {command}",
                "round 1 does not match replay",
            )

        forged = json.loads(report_path.read_text(encoding="utf-8"))
        forged["claims"][0]["verdict"] = "Passed"
        forged_path = work / "forged-report.json"
        _write_json(forged_path, forged)
        forged_refusals = {}
        for key, command in (
            ("verify_run", "verify-run"),
            ("render_verified", "render-verified"),
        ):
            forged_refusals[key] = _expect_refused(
                _run(
                    binary_path,
                    ["--root", work / "clean-1", command, forged_path, plan_path],
                    cwd=work,
                    allow_failure=True,
                ),
                f"forged report {command}",
                "replay",
            )

        # Corrupt one package layer and refuse both verification and install.
        damaged_dir = work / "damaged-package"
        shutil.copytree(package_dir, damaged_dir)
        (damaged_dir / "documents.parquet").write_bytes(b"not parquet")
        damaged_refusals = {
            "verify_package": _expect_refused(
                _run(
                    binary_path,
                    ["verify-package", damaged_dir, reference_path],
                    cwd=work,
                    allow_failure=True,
                ),
                "damaged package verify-package",
                "document digest mismatch",
            ),
            "install": _expect_refused(
                _run(
                    binary_path,
                    [
                        "--root",
                        work / "damaged-root",
                        "install",
                        damaged_dir,
                        reference_path,
                    ],
                    cwd=work,
                    allow_failure=True,
                ),
                "damaged package install",
                "document digest mismatch",
            ),
        }

        # Model-free Wessex build, package, reinstall and scoped miss.
        wessex_root = work / "wessex-root"
        wessex_build = _json(
            binary_path,
            [
                "--root",
                wessex_root,
                "build",
                wessex / "recipe.json",
                wessex / "source",
            ],
            cwd=work,
        )
        wessex_package_dir = work / "wessex-package"
        wessex_package = _json(
            binary_path,
            ["--root", wessex_root, "pack", wessex_package_dir],
            cwd=work,
        )
        if wessex_package != wessex_build:
            raise ReleaseRefusal("wessex package reference changed")
        wessex_reference = work / "wessex-reference.json"
        _write_json(wessex_reference, wessex_package)
        wessex_verified = _json(
            binary_path,
            ["verify-package", wessex_package_dir, wessex_reference],
            cwd=work,
        )
        if wessex_verified != wessex_package:
            raise ReleaseRefusal("wessex verified package reference changed")
        wessex_clean = work / "wessex-clean"
        wessex_installed = _json(
            binary_path,
            [
                "--root",
                wessex_clean,
                "install",
                wessex_package_dir,
                wessex_reference,
            ],
            cwd=work,
        )
        if wessex_installed != wessex_package:
            raise ReleaseRefusal("wessex clean install reference changed")
        gold = _json(
            binary_path,
            [
                "--root",
                wessex_clean,
                "ask",
                "coin.material",
                "--value",
                "gold",
            ],
            cwd=work,
        )
        absent = _json(
            binary_path,
            [
                "--root",
                wessex_clean,
                "ask",
                "attribution.scholar",
                "--value",
                "Efe",
            ],
            cwd=work,
        )
        if len(gold["answer"]["rows"]) != 2:
            raise ReleaseRefusal("wessex gold query did not return two rows")
        if absent["answer"]["status"] != "SearchedNotFound":
            raise ReleaseRefusal("wessex Efe query did not report a scoped miss")
        if len(absent["answer"]["coverage"]["examined"]) != 20:
            raise ReleaseRefusal("wessex Efe coverage did not examine 20 sections")

        receipt = {
            "version": VERSION,
            "status": "passed",
            "revision": revision,
            "platform": {
                "system": platform.system(),
                "release": platform.release(),
                "machine": platform.machine(),
            },
            "binary": {
                "name": binary_path.name,
                "bytes": binary_size,
                "sha256": binary_digest,
            },
            "ids": {
                "build": build,
                "citation": {
                    "document": row["cite"]["document"],
                    "record_hash": row["cite"]["record_hash"],
                    "start": row["cite"]["start"],
                    "end": row["cite"]["end"],
                    "quote_hash": row["cite"]["quote_hash"],
                },
                "package": package,
                "installs": installs,
                "research": {
                    "at": report["charter"]["at"],
                    "claims": [
                        {
                            "field": claim["row"]["fact"]["field"],
                            "subject": claim["row"]["fact"]["subject"],
                            "value": claim["row"]["fact"]["value"],
                            "verdict": claim["verdict"],
                            "reason": claim["reason"],
                            "witnesses": [
                                witness["quote_hash"]
                                for witness in claim["witnesses"]
                            ],
                        }
                        for claim in report["claims"]
                    ],
                    "gaps": list(report["gaps"]),
                },
                "wessex": {
                    "build": wessex_build,
                    "package": wessex_package,
                    "gold": _answer_summary(gold["answer"]),
                    "absent": _answer_summary(absent["answer"]),
                },
            },
            "evidence": {
                "check": check,
                "read": {
                    "quote": passage["quote"],
                    "origin": passage["origin"],
                    "text_hash": passage["text_hash"],
                    "custody": passage["custody"],
                },
                "verify_package": {
                    "verified": True,
                    "at": verified_package,
                },
                "verify_run": {
                    "verified": True,
                    "at": verified_run["charter"]["at"],
                    "claims": len(verified_run["claims"]),
                },
                "render_verified": {
                    "verified": True,
                    "at": report["charter"]["at"],
                    "sha256": _sha256_bytes(markdown.encode("utf-8")),
                },
                "wessex_verify_package": {
                    "verified": True,
                    "at": wessex_verified,
                },
                "install_ask_matches": install_ask_matches,
                "independent_installs_equal": independent_installs_equal,
            },
            "refusals": {
                "damaged_package": damaged_refusals,
                "modified_report": modified_refusals,
                "forged_report": forged_refusals,
            },
        }
        return receipt


def verify_receipt(receipt, binary, revision, *, expected_sha256=None):
    """Check that a receipt names the same revision and executable bytes."""
    revision = _validate_revision(revision)
    if not isinstance(receipt, dict) or receipt.get("version") != VERSION:
        raise ReleaseRefusal("unsupported receipt version")
    if receipt.get("status") != "passed":
        raise ReleaseRefusal("receipt did not pass")
    if receipt.get("revision") != revision:
        raise ReleaseRefusal(
            f"receipt revision mismatch: expected {revision}, "
            f"got {receipt.get('revision')}"
        )
    binary_path, digest, size = _binary(binary, expected_sha256)
    recorded = receipt.get("binary")
    if not isinstance(recorded, dict):
        raise ReleaseRefusal("receipt is missing its binary record")
    if recorded.get("sha256") != digest:
        raise ReleaseRefusal(
            f"receipt binary digest mismatch: expected {recorded.get('sha256')}, "
            f"got {digest}"
        )
    if recorded.get("bytes") != size:
        raise ReleaseRefusal(
            f"receipt binary size mismatch: expected {recorded.get('bytes')}, "
            f"got {size}"
        )
    if recorded.get("name") != binary_path.name:
        raise ReleaseRefusal(
            f"receipt binary name mismatch: expected {recorded.get('name')}, "
            f"got {binary_path.name}"
        )
    return receipt


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--binary", required=True)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--expected-sha256")
    parser.add_argument("--fixtures")
    parser.add_argument("--output")
    args = parser.parse_args(argv)
    try:
        receipt = run_smoke(
            args.binary,
            args.revision,
            expected_sha256=args.expected_sha256,
            fixtures=args.fixtures,
        )
    except ReleaseRefusal as error:
        print(f"refused: {error}", file=sys.stderr)
        return 1
    text = json.dumps(receipt, indent=2, sort_keys=True) + "\n"
    if args.output:
        Path(args.output).write_text(text, encoding="utf-8")
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
