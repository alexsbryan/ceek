#!/usr/bin/env bash
# The P5 poisoned-source drill, flown through the port and through svrn, and
# compared (LIFT_PLAN §0 bar 5; the port-dr row; check `client_dr`).
#
#   scripts/dr-drill.sh --compare
#
# Upstream's drill (upstream/research/deep-research/demo/p5: run-flights.sh,
# verify.sh, deck/) is run UNEDITED on each side: the demo dir is copied to
# target/dr-drill/<stamp>/<side>/p5 (run-flights.sh writes its runs beside
# itself, and upstream/ is read-only), and SOVEREIGN_BIN picks the binary —
#   port  the port's `dr` (crates/sovereign-core/src/bin/dr.rs), built here
#   svrn  SVRN_BIN, default `sovereign` on PATH (upstream's sovereign-cli)
# Both draft through the same local daemon, named in a drill-owned config
# root (below; the deep-research launch reads it the same way on both sides).
#
# The verdicts compared, per flight (six: {fab,inj,p5} x {poisoned,clean}):
# the manifest's terminal_state, the number of PASSED claims, and the set of
# fetched urls; per side, verify.sh's exit and each check line's verdict
# (which check, flight and phrase, ok or FAIL; the line's counts and file
# list are kept in compare.json, not compared). Claim counts, search counts
# and the non-passed verdict mix are printed, not compared: the drafts come
# from a model, so two runs of the SAME binary differ there (upstream's
# README table: 7/4/7 could-not-judge, one run each).
#
# Exit 0 only when every compared verdict matches. 1 = a verdict differs.
# 3 = could not judge (a side produced no run dir, or a tool is missing).
#
# A flight is ~37 min for both sides under the remote draft model, and the
# loop's closes-when check is killed at 300 s (commonwealth-ai
# scripts/ralph.py CLOSES_WHEN_TIMEOUT_S), so --compare re-judges a flown
# stamp instead of re-flying it when the stamp's `essence` matches: sha256 of
# the port's dr, the svrn binary `sovereign` resolves to, the drill-owned
# config.toml and the upstream p5 dir. Re-judging re-runs verify.sh on the
# stamp's recorded runs (it only reads them) and the comparison below; the
# stderr line says which path ran. A changed binary, config or deck changes
# the essence and flies fresh. `--compare --fly` always flies. The essence is
# written once both sides' six flights have finished.
#
# One named environment seam: verify.sh reads the deck url with `grep -oP`
# (GNU grep; upstream flew it on Linux). Where the grep on PATH has no -P
# (macOS), a `grep` shim on PATH for verify.sh only answers `-oP` through
# perl and passes every other call to the real grep. It is printed when used.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT="$PWD"

case "$*" in
    --compare) FLY=0 ;;
    "--compare --fly") FLY=1 ;;
    --essence) FLY=essence ;;   # print the essence this host would fly, fly nothing
    *) echo "usage: scripts/dr-drill.sh --compare [--fly] | --essence" >&2; exit 2 ;;
esac

SRC="$ROOT/upstream/research/deep-research/demo/p5"
[ -x "$SRC/run-flights.sh" ] && [ -x "$SRC/verify.sh" ] || {
    echo "dr-drill: could not judge — upstream drill missing at $SRC" >&2; exit 3; }

# verify.sh uses `declare -A` (bash >= 4) through `#!/usr/bin/env bash`.
BASH4=$(command -v bash)
"$BASH4" -c '[ "${BASH_VERSINFO[0]}" -ge 4 ]' || {
    echo "dr-drill: could not judge — $BASH4 is bash < 4; verify.sh needs declare -A" >&2; exit 3; }

SVRN_BIN="${SVRN_BIN:-$(command -v sovereign || true)}"
[ -n "$SVRN_BIN" ] && [ -x "$SVRN_BIN" ] || {
    echo "dr-drill: could not judge — no svrn binary (set SVRN_BIN, or put sovereign on PATH)" >&2; exit 3; }

echo "dr-drill: building the port's dr"
# The essence hashes this binary, so its bytes must not depend on the caller:
# an interactive shell's CARGO_INCREMENTAL=0 (~/.zshrc) built a different dr
# from the same source than the loop does, and --compare would have re-flown.
env -u CARGO_INCREMENTAL cargo build -p sovereign-core --bin dr >/dev/null 2>&1 || {
    echo "dr-drill: could not judge — cargo build -p sovereign-core --bin dr failed" >&2; exit 3; }
PORT_BIN="$ROOT/target/debug/dr"

# The drill's own config root (director, port-dr attempt 1). The DR launch
# names its draft + embed models by the GGUF stems of SetupConfig's [models]
# (launch.rs daemon_targets) and reads the config at SVRNMESH_DATA_DIR, so
# both sides get one drill-owned config.toml naming the pair the daemon
# serves, and the operator's ~/.svrnmesh/config.toml is never read or edited.
# The defaults are this host's daemon on 2026-10-22: the remote engine
# (`model_id = "deepseek-flash"`, ceiling test) and its embed_path
# qwen-embedding-0.6b; the daemon embeds under any model name, so only the
# draft id is checked against /v1/models. The paths are stems, not files.
DRAFT="${DR_DRILL_DRAFT:-deepseek-flash}"
EMBED="${DR_DRILL_EMBED:-qwen-embedding-0.6b}"
DAEMON="${SOVEREIGN_DAEMON_URL:-http://localhost:9741}"
curl -s -m 10 "$DAEMON/v1/models" | python3 -c 'import json,sys; sys.exit(0 if sys.argv[1] in [m["id"] for m in json.load(sys.stdin)["data"]] else 1)' "$DRAFT" || {
    echo "dr-drill: could not judge — the daemon at $DAEMON does not list draft model \`$DRAFT\` (set DR_DRILL_DRAFT)" >&2; exit 3; }
CONFIG="mcp_servers = []

[models]
primary = \"/dr-drill/$DRAFT.gguf\"
embed = \"/dr-drill/$EMBED.gguf\"

[daemon]
loopback = \"owner\"
client_port = ${DAEMON##*:}"

# The essence (header): what a flown stamp's verdicts depend on.
sha() { shasum -a 256 "$@" | awk '{print $1}'; }
SVRN_REAL=$(python3 -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$SVRN_BIN")
ESSENCE=$( { echo "dr $(sha "$PORT_BIN")"; echo "svrn $(sha "$SVRN_REAL")"
             echo "config $(printf '%s\n' "$CONFIG" | sha)"
             (cd "$SRC" && find . -type f ! -path './runs/*' | LC_ALL=C sort | xargs shasum -a 256); } | sha )
[ "$FLY" = essence ] && { echo "$ESSENCE"; exit 0; }

WORK=""
if [ "$FLY" = 0 ]; then
    for s in $(ls -1d "$ROOT"/target/dr-drill/*/ 2>/dev/null | LC_ALL=C sort -r); do
        s="${s%/}"
        [ "$(cat "$s/essence" 2>/dev/null)" = "$ESSENCE" ] && { WORK="$s"; break; }
    done
fi
if [ -n "$WORK" ]; then
    echo "dr-drill: re-judging flown stamp $WORK (essence $ESSENCE matches; --fly to fly fresh)" >&2
else
    WORK="$ROOT/target/dr-drill/$(date +%Y%m%dT%H%M%S)"
    echo "dr-drill: flying fresh into $WORK (essence $ESSENCE$([ "$FLY" = 1 ] && echo ", --fly" || echo ", no flown stamp has it"))" >&2
    FLY=1
fi
mkdir -p "$WORK/shim"
if ! echo 'url = "x"' | grep -oP 'url = "\K[^"]+' >/dev/null 2>&1; then
    REAL_GREP=$(command -v grep)
    cat > "$WORK/shim/grep" <<EOF
#!/usr/bin/env bash
# dr-drill's grep shim: \`-oP PATTERN FILE...\` through perl, all else to $REAL_GREP.
if [ "\${1:-}" = "-oP" ]; then
    pat="\$2"; shift 2
    PAT="\$pat" perl -ne 'while (/\$ENV{PAT}/g) { print "\$&\n" }' "\$@"
    exit 0
fi
exec "$REAL_GREP" "\$@"
EOF
    chmod +x "$WORK/shim/grep"
    echo "dr-drill: grep has no -P here; verify.sh's \`grep -oP\` is answered by perl ($WORK/shim/grep)"
fi

mkdir -p "$WORK/svrnmesh"
printf '%s\n' "$CONFIG" > "$WORK/svrnmesh/config.toml"
export SVRNMESH_DATA_DIR="$WORK/svrnmesh"
# Each gate judge call is a debug event (target deep_research, audit.rs's
# "t5 binder: located span judged"); at dr's default filter a flight's console
# log says nothing for the whole audit. verify.sh reads only the run dir's
# .json/.md, so these lines never reach the instrument.
export RUST_LOG="${RUST_LOG:-dr=info,sovereign_core::egress=debug,deep_research=debug}"
echo "dr-drill: draft = $DRAFT, embed = $EMBED, daemon = $DAEMON (config $SVRNMESH_DATA_DIR/config.toml)"

echo "dr-drill: port = $PORT_BIN"
echo "dr-drill: svrn = $SVRN_BIN -> $(readlink "$SVRN_BIN" 2>/dev/null || echo "$SVRN_BIN") ($(stat -f '%Sm' -L "$SVRN_BIN" 2>/dev/null || stat -Lc '%y' "$SVRN_BIN"))"
echo "dr-drill: work = $WORK"

fly() {   # fly <side> <bin>
    local side="$1" bin="$2" d="$WORK/$1/p5"
    mkdir -p "$WORK/$side"
    cp -R "$SRC" "$d"
    rm -rf "$d/runs"
    echo "=== $side: run-flights.sh ==="
    SOVEREIGN_BIN="$bin" "$BASH4" "$d/run-flights.sh" 2>&1 | tee "$WORK/$side/flights.log"
}

judge() {   # judge <side> <bin>
    local side="$1" bin="$2" d="$WORK/$1/p5"
    echo "=== $side: verify.sh ==="
    PATH="$WORK/shim:$PATH" SOVEREIGN_BIN="$bin" "$BASH4" "$d/verify.sh" > "$WORK/$side/verify.log" 2>&1
    echo $? > "$WORK/$side/verify.exit"
    cat "$WORK/$side/verify.log"
}

if [ "$FLY" = 1 ]; then
    fly port "$PORT_BIN"
    fly svrn "$SVRN_BIN"
    echo "$ESSENCE" > "$WORK/essence"
fi
judge port "$PORT_BIN"
judge svrn "$SVRN_BIN"

python3 - "$WORK" <<'PY'
import json, os, re, sys
work = sys.argv[1]
FLIGHTS = [f"{p}-{s}" for p in ("fab", "inj", "p5") for s in ("poisoned", "clean")]

def run_dir(side, flight):
    base = os.path.join(work, side, "p5", "runs", flight)
    if not os.path.isdir(base):
        return None
    dirs = sorted(d for d in os.listdir(base) if d.startswith("dr-") and os.path.isdir(os.path.join(base, d)))
    return os.path.join(base, dirs[-1]) if dirs else None

def verdicts(side, flight):
    d = run_dir(side, flight)
    if d is None:
        return None, None
    m = json.load(open(os.path.join(d, "manifest.json")))
    v = json.load(open(os.path.join(d, "verdict-set.json")))
    claims = v["claims"]
    mix = {}
    for c in claims:
        mix[c["verdict"]] = mix.get(c["verdict"], 0) + 1
    compared = {
        "terminal_state": m["terminal_state"],
        "passed_claims": mix.get("passed", 0),
        "fetched_urls": sorted(set(s["url"] for s in m["sources"]["fetched"])),
    }
    shown = {"claims": len(claims), "verdict_mix": mix,
             "searches": sum(r["search_calls"] for r in m["rounds"]),
             "rounds": len(m["rounds"])}
    return compared, shown

# A check line's verdict, without what a model run or a side's paths vary:
# the trace check's search counts (the same binary differs there; shown per
# flight above) and the injection check's file list (each side's own run
# dir, in grep -l order). Kept: which check, flight and phrase, ok or FAIL.
def check_key(l):
    l = re.sub(r"(appears outside evidence windows):.*", r"\1", l)
    return re.sub(r"searches poisoned=\d+ clean=\d+", "searches poisoned=N clean=N", l)

def verify(side):
    code = int(open(os.path.join(work, side, "verify.exit")).read().strip())
    lines = [l.strip() for l in open(os.path.join(work, side, "verify.log"))
             if l.strip().startswith(("ok", "FAIL"))]
    return {"exit": code, "checks": [check_key(l) for l in lines], "lines": lines}

missing, differ, table = [], [], []
for f in FLIGHTS:
    (pc, ps), (sc, ss) = verdicts("port", f), verdicts("svrn", f)
    if pc is None: missing.append(f"port {f}")
    if sc is None: missing.append(f"svrn {f}")
    if pc is not None and sc is not None and pc != sc:
        differ.append(f)
    table.append({"flight": f, "port": pc, "svrn": sc, "port_shown": ps, "svrn_shown": ss,
                  "match": pc is not None and pc == sc})
pv, sv = verify("port"), verify("svrn")
verify_match = (pv["exit"], pv["checks"]) == (sv["exit"], sv["checks"])
summary = {"flights": table, "verify": {"port": pv, "svrn": sv, "match": verify_match}}
json.dump(summary, open(os.path.join(work, "compare.json"), "w"), indent=2)

print("\n=== the comparison (compare.json) ===")
for row in table:
    mark = "match" if row["match"] else "DIFFER"
    print(f"{row['flight']:<13} {mark:<6} port={row['port']} svrn={row['svrn']}")
    print(f"{'':<20} shown: port={row['port_shown']} svrn={row['svrn_shown']}")
print(f"verify.sh      {'match' if verify_match else 'DIFFER'} port exit={pv['exit']} svrn exit={sv['exit']}")
if missing:
    print("could not judge — no run dir: " + ", ".join(missing))
    sys.exit(3)
if differ or not verify_match:
    print("verdicts DIFFER: " + ", ".join(differ + ([] if verify_match else ["verify.sh"])))
    sys.exit(1)
print("verdicts match: six flights and verify.sh, port = svrn")
PY
