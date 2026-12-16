#!/usr/bin/env python3
"""The port's faithfulness census, over the pairs in scripts/ports.py.

Two questions, each a check that exits 1 until it holds:

  --check        Every upstream test of lifted code is in the port, or is on
                 quality/cut-tests.toml with the dropped code it tested.
                 "Lifted code" is a paired .rs file (its own tests), an
                 upstream test file whose module is paired (`x/tests.rs`,
                 `x_tests.rs`), and the integration tests of a crate whose
                 lib.rs is paired. A test counts as present when a test fn of
                 that name exists anywhere in the destination crate, so a
                 test moved between files still counts.
  --check-diffs  Every paired .rs file is identical to upstream apart from
                 its provenance and SPDX lines, or has a reason on
                 quality/port-diffs.toml.

Both refuse stale entries (a cut test that is back, a diff reason for a file
that no longer differs), so the lists shrink as the port closes.
--report prints the numbers; --list prints every open item.

Why a name-level census: the lift rows ran `cargo test -p <crate>`, which
says the tests that came over pass and nothing about the ones that did not.
On 2026-10-22 this found ~440 upstream tests of lifted code absent from the
port with nothing checking that each belonged to dropped code.
"""
import argparse
import collections
import difflib
import fnmatch
import hashlib
import importlib.util
import json
import pathlib
import re
import sys
import subprocess
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
UP = ROOT / "upstream"
CUTS = ROOT / "quality/cut-tests.toml"
DIFFS = ROOT / "quality/port-diffs.toml"

PROV = re.compile(r"ported from commonwealth-ai|SPDX-License-Identifier")
TEST_ATTR = re.compile(r"#\[(tokio::)?test\b|#\[rstest\b")
FN = re.compile(r"\bfn\s+(\w+)")
# Lines that may sit between a test attribute and its `fn`, besides further
# attributes (tracked by bracket depth, so a multi-line `#[ignore = "..."]`
# is skipped whole): comments and blank lines. Anything else ends the search.
SKIPPABLE = re.compile(r"\s*($|//|/\*|\*)")


def load_pairs():
    spec = importlib.util.spec_from_file_location("ports", ROOT / "scripts/ports.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.PAIRS


def crate_of(path):
    for sep in ("/src/", "/tests/"):
        if sep in path:
            return path.split(sep)[0]
    return None


def body(path):
    return [l for l in path.read_text(errors="replace").splitlines() if not PROV.search(l)]


def tests_in(lines):
    # After a test attribute, the next `fn` is the test, past any run of
    # attributes, comments and blank lines however long: a fixed lookahead
    # missed an #[ignore] carrying a multi-line note, and a worker moved the
    # note in a lifted file to satisfy this script (ff58cf7).
    out, pending, depth = set(), False, 0
    for line in lines:
        attr = TEST_ATTR.search(line)
        if attr:
            pending, depth = True, line.count("[") - line.count("]")
            m = FN.search(line, attr.end())
            if m and depth <= 0:
                out.add(m.group(1))
                pending = False
            continue
        if not pending:
            continue
        if depth > 0:
            depth += line.count("[") - line.count("]")
            continue
        m = FN.search(line)
        if m:
            out.add(m.group(1))
            pending = False
        elif line.lstrip().startswith("#["):
            depth = line.count("[") - line.count("]")
        elif not SKIPPABLE.match(line):
            pending = False
    return out


def load_toml(path):
    if not path.exists():
        return {}
    return tomllib.loads(path.read_text())


def census(pairs):
    paired = {s for s, _ in pairs}
    dest_counts = collections.defaultdict(collections.Counter)
    libs = set()
    for s, d in pairs:
        c, dc = crate_of(s), crate_of(d)
        if c and dc:
            dest_counts[c][dc] += 1
        if s.endswith("/src/lib.rs"):
            libs.add(crate_of(s))
    dest_crate = {c: cnt.most_common(1)[0][0] for c, cnt in dest_counts.items()}

    port_tests = collections.defaultdict(set)
    for dc in set(dest_crate.values()) | {crate_of(d) for _, d in pairs if crate_of(d)}:
        for f in (ROOT / dc).rglob("*.rs"):
            port_tests[dc] |= tests_in(f.read_text(errors="replace").splitlines())

    def owner_paired(rel):
        p = pathlib.PurePosixPath(rel)
        if "/tests/" in rel and "/src/" not in rel:
            return crate_of(rel) in libs
        name, cands = p.name, []
        if name == "tests.rs":
            cands = [f"{p.parent}.rs", f"{p.parent}/mod.rs"]
        elif name.endswith(("_tests.rs", "_test.rs")):
            stem = name.rsplit("_test", 1)[0]
            cands = [f"{p.parent}/{stem}.rs", f"{p.parent}/{stem}/mod.rs"]
        elif "_tests/" in rel:
            base = rel.split("_tests/")[0]
            cands = [f"{base}.rs", f"{base}/mod.rs"]
        return any(c in paired for c in cands)

    # (upstream file, test fn) -> the destination crate it must be found in
    expected = {}
    pair_dest = {s: crate_of(d) for s, d in pairs}
    for s, d in pairs:
        src = UP / s
        if s.endswith(".rs") and src.exists():
            for t in tests_in(body(src)):
                expected[(s, t)] = pair_dest[s]
    for c in dest_crate:
        cdir = UP / c
        if not cdir.is_dir():
            continue
        for f in cdir.rglob("*.rs"):
            rel = str(f.relative_to(UP))
            if rel in paired or not owner_paired(rel):
                continue
            if "/tests/" in rel or re.search(r"tests?\.rs$|_tests?/", rel):
                for t in tests_in(f.read_text(errors="replace").splitlines()):
                    expected[(rel, t)] = dest_crate[c]
    return expected, port_tests


def check_tests(pairs, listing, crate=None):
    every, port_tests = census(pairs)
    # --crate narrows what is judged, never what an entry is checked against:
    # a cut entry for another crate is neither stale nor counted here.
    expected = {k: dc for k, dc in every.items() if not crate or dc == crate}
    cuts = load_toml(CUTS)
    cut_files = cuts.get("files", {})
    cut_tests = cuts.get("tests", {})

    def cut(path, fn):
        if f"{path}::{fn}" in cut_tests:
            return True
        return any(fnmatch.fnmatch(path, pat) for pat in cut_files)

    present_all = {k for k, dc in every.items() if k[1] in port_tests[dc]}
    present = {k for k in expected if k in present_all}
    missing = sorted(k for k in expected if k not in present and not cut(*k))
    stale = []
    for key in cut_tests:
        path, _, fn = key.rpartition("::")
        if (path, fn) not in every:
            stale.append(f"{key}: no such upstream test of lifted code")
        elif (path, fn) not in expected:
            continue
        elif (path, fn) in present:
            stale.append(f"{key}: the test is in the port again")
    for pat in cut_files:
        hits = [k for k in every if fnmatch.fnmatch(k[0], pat)]
        if not hits:
            stale.append(f"{pat}: matches no upstream test of lifted code")
        elif not any(k in expected for k in hits):
            continue
        elif all(k in present_all for k in hits):
            stale.append(f"{pat}: every test it covers is in the port again")

    print(f"census: {len(expected)} upstream tests of lifted code; "
          f"{len(present)} present, {len(expected) - len(present) - len(missing)} cut "
          f"with a reason, {len(missing)} missing with no reason; {len(stale)} stale cut entries")
    by_file = collections.Counter(p for p, _ in missing)
    show = by_file.most_common() if listing else by_file.most_common(25)
    for path, n in show:
        print(f"  {n:4d}  {path}")
    if listing:
        for path, fn in missing:
            print(f"  missing {path}::{fn}")
    for s in stale:
        print(f"  stale {s}")
    return 0 if not missing and not stale else 1


def diff_sizes(pairs):
    changed = {}
    for s, d in pairs:
        src, dst = UP / s, ROOT / d
        if not (s.endswith(".rs") and src.exists() and dst.exists()):
            continue
        a, b = body(src), body(dst)
        n = sum(1 for l in difflib.unified_diff(a, b, lineterm="", n=0)
                if l[:1] in "+-" and not l.startswith(("+++", "---")))
        if n:
            changed[d] = n
    return changed


def check_diffs(pairs, listing, receipt=None):
    # Each reason pins the diff size it was written for. A file whose diff
    # moved fails until someone re-reads its reason and re-pins it, because a
    # reason only goes stale by this check's other rule (the file matches
    # upstream again), and one that became untrue would otherwise sit
    # unnoticed: port-ingest-port restored the impls engine/mod.rs's reason
    # still listed as cut.
    reasons = load_toml(DIFFS).get("files", {})
    changed = diff_sizes(pairs)
    open_ = sorted(((n, d) for d, n in changed.items() if d not in reasons), reverse=True)
    stale = [d for d in reasons if d not in changed]
    moved = []
    for d, n in sorted(changed.items()):
        entry = reasons.get(d)
        if entry is None:
            continue
        pinned = entry.get("lines") if isinstance(entry, dict) else None
        if pinned != n:
            moved.append((d, pinned, n))
    print(f"diffs: {len(changed)} lifted .rs files differ from upstream beyond provenance "
          f"({sum(changed.values())} lines); {len(changed) - len(open_)} have a reason, "
          f"{len(open_)} do not; {len(moved)} moved since their reason was pinned; "
          f"{len(stale)} stale reasons")
    for n, d in (open_ if listing else open_[:25]):
        print(f"  {n:6d}  {d}")
    for d, pinned, n in moved:
        print(f"  moved {d}: pinned at {pinned} lines, now {n} — re-read its reason, make it "
              f"true, then `scripts/port_census.py --pin {d}`")
    for d in stale:
        print(f"  stale {d}: identical to upstream now, or not a lifted .rs pair")
    if receipt is not None:
        def git_at(path, *args):
            r = subprocess.run(["git", "-C", str(path), *args], capture_output=True, text=True)
            return r.stdout.strip() if r.returncode == 0 else None
        digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
        source_hashes = {s: digest(UP/s) for s,d in pairs if s.endswith(".rs") and (UP/s).is_file() and (ROOT/d).is_file()}
        payload = {"command":sys.argv,"cwd":str(pathlib.Path.cwd()),"worktree":str(ROOT),
            "worktree_head":git_at(ROOT,"rev-parse","HEAD"),"upstream":str(UP),
            "upstream_head":git_at(UP,"rev-parse","HEAD"),"upstream_tree":git_at(UP,"rev-parse","HEAD^{tree}"),
            "upstream_status":git_at(UP,"status","--porcelain"),
            "upstream_paired_sources_sha256":hashlib.sha256(json.dumps(source_hashes,sort_keys=True,separators=(",", ":")).encode()).hexdigest(),
            "ports_sha256":digest(ROOT/"scripts/ports.py"),"reasons_sha256":digest(DIFFS),
            "verdict":"failed" if open_ or moved or stale else "passed",
            "changed_files":len(changed),"open_items":[{"path":d,"diff_lines":n} for n,d in open_],
            "moved_pins":[{"path":d,"pinned":old,"actual":n} for d,old,n in moved],"stale_reasons":stale}
        receipt.parent.mkdir(parents=True,exist_ok=True)
        receipt.write_text(json.dumps(payload,indent=2)+"\n")
    return 0 if not open_ and not stale and not moved else 1


def toml_str(s):
    return json.dumps(s, ensure_ascii=False)


def write_diffs(reasons):
    """Rewrite quality/port-diffs.toml: its header, then one pinned entry per
    file, sorted. The header is this function's, so the file has one writer."""
    lines = [
        "# Lifted .rs files that differ from upstream beyond their provenance line,",
        "# each with one line saying why (a seam, a named cut) and the diff size, in",
        "# lines, the reason was written for. Held by",
        "# `scripts/port_census.py --check-diffs`: an unexplained difference fails it,",
        "# so does a reason for a file that no longer differs, and so does a file whose",
        "# diff size moved from its pin. After re-reading and correcting a moved",
        "# file's reason, `scripts/port_census.py --pin <path>` re-pins it. Keys are",
        "# the port's paths. Rewritten whole by --pin; edit reasons in place.",
        "",
        "[files]",
    ]
    for d in sorted(reasons):
        e = reasons[d]
        lines.append(f"{toml_str(d)} = {{ reason = {toml_str(e['reason'])}, lines = {e['lines']} }}")
    DIFFS.write_text("\n".join(lines) + "\n")


def pin(pairs, paths):
    reasons = load_toml(DIFFS).get("files", {})
    changed = diff_sizes(pairs)
    norm = {}
    for d, e in reasons.items():
        norm[d] = e if isinstance(e, dict) else {"reason": e, "lines": None}
    rc = 0
    for p in paths:
        if p not in norm:
            print(f"refused {p}: no reason on quality/port-diffs.toml; write one first")
            rc = 1
        elif p not in changed:
            print(f"refused {p}: it does not differ from upstream; remove its entry instead")
            rc = 1
        else:
            print(f"pinned {p}: {norm[p]['lines']} -> {changed[p]} lines")
            norm[p]["lines"] = changed[p]
    if rc == 0:
        write_diffs(norm)
    return rc


def main():
    global UP
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    g = ap.add_mutually_exclusive_group(required=True)
    g.add_argument("--check", action="store_true")
    g.add_argument("--check-diffs", action="store_true")
    g.add_argument("--report", action="store_true")
    g.add_argument("--pin", nargs="+", metavar="PATH",
                   help="record each named file's current diff size beside its reason "
                        "(after re-reading the reason); refuses a file with no reason")
    ap.add_argument("--list", action="store_true", help="print every open item")
    ap.add_argument("--upstream", type=pathlib.Path, help="explicit source checkout/export (defaults to this worktree's upstream)")
    ap.add_argument("--receipt", type=pathlib.Path, help="record reproducible --check-diffs inputs and every open item")
    ap.add_argument("--crate", help="--check only the tests whose port crate is this "
                    "(e.g. crates/corpus-engine); stale entries for other crates are not judged")
    args = ap.parse_args()
    UP = (args.upstream or UP).resolve()
    if not UP.is_dir():
        ap.error(f"upstream reference absent: {UP}; provide --upstream")
    if args.receipt and not args.check_diffs:
        ap.error("--receipt requires --check-diffs")
    pairs = load_pairs()
    if args.check:
        return check_tests(pairs, args.list, args.crate)
    if args.check_diffs:
        return check_diffs(pairs, args.list, args.receipt)
    if args.pin:
        return pin(pairs, args.pin)
    check_tests(pairs, args.list)
    check_diffs(pairs, args.list)
    return 0


if __name__ == "__main__":
    sys.exit(main())
