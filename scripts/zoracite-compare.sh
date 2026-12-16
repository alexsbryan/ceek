#!/usr/bin/env bash
# zoracite through the port, compared with svrn (LIFT_PLAN §0 bar 4; the
# port-zoracite-compare row; check `client_zoracite`).
#
#   scripts/zoracite-compare.sh            judge (re-judges a run already made)
#   scripts/zoracite-compare.sh --run      always run fresh
#   scripts/zoracite-compare.sh --essence  print the essence this host would run
#
# zoracite's live suite and ledger are run UNEDITED against ceek-serve, the
# way quality/baselines/svrn-4b029d3d0/README.md records the svrn run:
# a detached zoracite worktree at ZORACITE_COMMIT (default 0d7fbed, the
# baseline's), so zoracite's own tree is never touched, and
#
#   ZORACITE_LIVE_SVRN=<ceek-serve> cargo test -p zoracite --test live_conformance \
#     the_live_run_records_its_replies_and_prints_its_table -- --nocapture
#   curl <ceek-serve>/oicp/v1/capabilities -> fixtures/live/oicp-manifest.json
#   cargo test -p zoracite --test ledger -- --ignored write_the_ledger_from_the_recorded_inputs
#
# fixtures/live/mcp-tools-list.json stays zoracite's committed one, as the
# baseline's did (it did not re-record it; the port serves no MCP).
#
# Compared: each ledger row's open/closed state, keyed by its `Needed` cell
# (EXTENSIBILITY.md's "Open rows" and "Closed rows"), port against the
# baseline's. Shown, not compared: the capabilities line and the suite's
# table (verify verdicts come from a judge model, README.md), and the
# cells' text.
#
# Exit 0 only when every row's state matches. 1 = a row differs.
# 3 = could not judge (zoracite or its commit missing, the model service
# does not answer or does not list the judge model, ceek-serve did not come
# up, the run wrote no ledger).
#
# ceek-serve is `ceek-serve --data-dir $WORK/data --embed-model <embed>`
# (port-serve-compose): the engine's recipes/ and indexes/ under the run's
# own data root, its embed and inference over the model service
# (SOVEREIGN_DAEMON_URL, default http://localhost:9741). The models are
# this script's to name, as dr-drill.sh names its pair, never ceek-serve's
# to default: ZORACITE_COMPARE_EMBED (default qwen-embedding-0.6b; the
# daemon embeds under any name) and ZORACITE_COMPARE_JUDGE, verify's judge
# (default deepseek-flash, checked against /v1/models; absent -> 3).
# verify's judge is the draft model of SetupConfig's [models], and this
# host's ~/.svrnmesh/config.toml names none, so ceek-serve gets dr-drill.sh's
# drill-owned config shape at $WORK/svrnmesh (SVRNMESH_DATA_DIR); the
# operator's ~/.svrnmesh is never read or edited.
#
# The loop's closes-when check is killed at 300 s (commonwealth-ai
# scripts/ralph.py CLOSES_WHEN_TIMEOUT_S) and a fresh run builds zoracite
# and installs its libraries, so a stamp under target/zoracite-compare/
# whose `essence` matches — sha256 of the ceek-serve binary, the zoracite
# commit, the config root and the baseline's files — is judged again instead of run again,
# as dr-drill.sh keys its drill. The stderr line says which path ran. The
# essence is written once the run has produced its ledger.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT="$PWD"

case "$*" in
    "") RUN=0 ;;
    --run) RUN=1 ;;
    --essence) RUN=essence ;;
    *) echo "usage: scripts/zoracite-compare.sh [--run | --essence]" >&2; exit 2 ;;
esac

BASELINE="$ROOT/quality/baselines/svrn-4b029d3d0"
[ -f "$BASELINE/EXTENSIBILITY.md" ] || {
    echo "zoracite-compare: could not judge — no baseline ledger at $BASELINE/EXTENSIBILITY.md" >&2; exit 3; }
ZORACITE="${ZORACITE_REPO:-$(dirname "$ROOT")/zoracite}"
ZCOMMIT_REF="${ZORACITE_COMMIT:-0d7fbed}"
ZCOMMIT=$(git -C "$ZORACITE" rev-parse --verify -q "$ZCOMMIT_REF^{commit}") || {
    echo "zoracite-compare: could not judge — no zoracite commit $ZCOMMIT_REF in $ZORACITE (set ZORACITE_REPO / ZORACITE_COMMIT)" >&2; exit 3; }

DAEMON="${SOVEREIGN_DAEMON_URL:-http://localhost:9741}"
EMBED="${ZORACITE_COMPARE_EMBED:-qwen-embedding-0.6b}"
JUDGE="${ZORACITE_COMPARE_JUDGE:-deepseek-flash}"
curl -s -m 10 "$DAEMON/v1/models" | python3 -c 'import json,sys; sys.exit(0 if sys.argv[1] in [m["id"] for m in json.load(sys.stdin)["data"]] else 1)' "$JUDGE" 2>/dev/null || {
    echo "zoracite-compare: could not judge — the model service at $DAEMON does not answer or does not list judge model \`$JUDGE\` (set SOVEREIGN_DAEMON_URL / ZORACITE_COMPARE_JUDGE)" >&2; exit 3; }
CONFIG="mcp_servers = []

[models]
primary = \"/zoracite-compare/$JUDGE.gguf\"
embed = \"/zoracite-compare/$EMBED.gguf\"

[daemon]
loopback = \"owner\"
client_port = ${DAEMON##*:}"

echo "zoracite-compare: building ceek-serve" >&2
# Without the caller's CARGO_INCREMENTAL, so the essence is the same from any shell (dr-drill.sh).
env -u CARGO_INCREMENTAL cargo build -p ceek-serve --bin ceek-serve >/dev/null 2>&1 || {
    echo "zoracite-compare: could not judge — cargo build -p ceek-serve --bin ceek-serve failed" >&2; exit 3; }
SERVE_BIN="$ROOT/target/debug/ceek-serve"

sha() { shasum -a 256 "$@" | awk '{print $1}'; }
ESSENCE=$( { echo "ceek-serve $(sha "$SERVE_BIN")"; echo "zoracite $ZCOMMIT"
             echo "config $(printf '%s\n' "$CONFIG" | sha)"; echo "embed $EMBED"
             (cd "$BASELINE" && find . -type f | LC_ALL=C sort | xargs shasum -a 256); } | sha )
[ "$RUN" = essence ] && { echo "$ESSENCE"; exit 0; }

BASE_DIR="$ROOT/target/zoracite-compare"
WORK=""
if [ "$RUN" = 0 ]; then
    for s in $(ls -1d "$BASE_DIR"/2*/ 2>/dev/null | LC_ALL=C sort -r); do
        s="${s%/}"
        [ "$(cat "$s/essence" 2>/dev/null)" = "$ESSENCE" ] && { WORK="$s"; break; }
    done
fi
if [ -n "$WORK" ]; then
    echo "zoracite-compare: re-judging run $WORK (essence $ESSENCE matches; --run to run fresh)" >&2
else
    WORK="$BASE_DIR/$(date +%Y%m%dT%H%M%S)"
    echo "zoracite-compare: running fresh into $WORK (essence $ESSENCE$([ "$RUN" = 1 ] && echo ", --run" || echo ", no run has it"))" >&2
    RUN=1
fi

if [ "$RUN" = 1 ]; then
    mkdir -p "$WORK/port" "$WORK/data"
    TREE="$WORK/zoracite"
    PID=""
    cleanup() {
        [ -n "$PID" ] && kill "$PID" 2>/dev/null && wait "$PID" 2>/dev/null
        git -C "$ZORACITE" worktree remove --force "$TREE" >/dev/null 2>&1
    }
    trap cleanup EXIT
    git -C "$ZORACITE" worktree add --detach "$TREE" "$ZCOMMIT" >"$WORK/worktree.log" 2>&1 || {
        echo "zoracite-compare: could not judge — git worktree add failed ($WORK/worktree.log)" >&2; exit 3; }

    PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
    ORIGIN="http://127.0.0.1:$PORT"
    mkdir -p "$WORK/svrnmesh"
    printf '%s\n' "$CONFIG" > "$WORK/svrnmesh/config.toml"
    SVRNMESH_DATA_DIR="$WORK/svrnmesh" SOVEREIGN_DAEMON_URL="$DAEMON" SOVEREIGN_CLIENT_TOKEN= \
        "$SERVE_BIN" --bind "127.0.0.1:$PORT" --data-dir "$WORK/data" --embed-model "$EMBED" \
        >"$WORK/ceek-serve.log" 2>&1 &
    PID=$!
    up=0
    for _ in $(seq 1 60); do
        kill -0 "$PID" 2>/dev/null || break
        [ "$(curl -s -m 2 -o /dev/null -w '%{http_code}' "$ORIGIN/oicp/v1/capabilities")" = 200 ] && { up=1; break; }
        sleep 0.5
    done
    [ "$up" = 1 ] || {
        echo "zoracite-compare: could not judge — ceek-serve did not answer /oicp/v1/capabilities at $ORIGIN ($WORK/ceek-serve.log)" >&2; exit 3; }
    echo "zoracite-compare: ceek-serve = $SERVE_BIN at $ORIGIN (log $WORK/ceek-serve.log)" >&2
    echo "zoracite-compare: data = $WORK/data, embed = $EMBED, judge = $JUDGE, daemon = $DAEMON (config $WORK/svrnmesh/config.toml)" >&2
    echo "zoracite-compare: zoracite = $ZCOMMIT in $TREE" >&2

    # One target dir across runs, so a re-run builds zoracite warm; never
    # zoracite's own target/.
    export CARGO_TARGET_DIR="$BASE_DIR/cargo-target"
    (cd "$TREE" && ZORACITE_LIVE_SVRN="$ORIGIN" cargo test -p zoracite --test live_conformance \
        the_live_run_records_its_replies_and_prints_its_table -- --nocapture) >"$WORK/live.log" 2>&1
    echo $? > "$WORK/live.exit"
    curl -s -m 30 -o "$WORK/caps.body" -w '%{http_code}' "$ORIGIN/oicp/v1/capabilities" > "$WORK/caps.status"
    python3 - "$WORK/caps.status" "$WORK/caps.body" "$TREE/fixtures/live/oicp-manifest.json" <<'PY'
import json, sys
status = int(open(sys.argv[1]).read().strip() or 0)
body = open(sys.argv[2]).read()
try:
    body = json.loads(body)
except ValueError:
    pass
json.dump({"status": status, "body": body}, open(sys.argv[3], "w"), indent=2)
PY
    (cd "$TREE" && cargo test -p zoracite --test ledger -- --ignored \
        write_the_ledger_from_the_recorded_inputs) >"$WORK/ledger.log" 2>&1
    echo $? > "$WORK/ledger.exit"
    cp "$TREE/fixtures/live/recording.json" "$TREE/fixtures/live/oicp-manifest.json" \
       "$TREE/EXTENSIBILITY.md" "$WORK/port/" 2>/dev/null
    grep -E '^(capabilities|install|progress): |^PL[0-9]+ ' "$WORK/live.log" > "$WORK/port/live-table.txt"
    echo "zoracite-compare: live run exit $(cat "$WORK/live.exit") ($WORK/live.log), ledger exit $(cat "$WORK/ledger.exit") ($WORK/ledger.log)" >&2
    # The worktree's EXTENSIBILITY.md is zoracite's committed one until the
    # ledger test rewrites it, so a run whose ledger did not run is no run.
    [ "$(cat "$WORK/ledger.exit")" = 0 ] || {
        echo "zoracite-compare: could not judge — the ledger did not regenerate ($WORK/ledger.log)" >&2; exit 3; }
    echo "$ESSENCE" > "$WORK/essence"
fi

python3 - "$BASELINE" "$WORK" <<'PY'
import json, os, re, sys
baseline, work = sys.argv[1], sys.argv[2]

def ledger(path):
    """Needed -> open/closed, each row of the ledger's two halves."""
    state, rows = None, {}
    for line in open(path):
        if line.startswith("## Open rows"):
            state = "open"
        elif line.startswith("## Closed rows"):
            state = "closed"
        elif line.startswith("## "):
            state = None
        elif state and line.startswith("| ") and not line.startswith("| Needed |"):
            needed = line.split(" | ")[0][2:].strip()
            rows.setdefault(needed, []).append(state)
    return rows

def lines(path, prefix):
    return [l.rstrip("\n") for l in open(path) if l.startswith(prefix)] if os.path.exists(path) else []

port_ledger = os.path.join(work, "port", "EXTENSIBILITY.md")
if not os.path.exists(port_ledger):
    print(f"could not judge — no port ledger at {port_ledger}")
    sys.exit(3)
svrn, port = ledger(os.path.join(baseline, "EXTENSIBILITY.md")), ledger(port_ledger)
table, differ = [], []
for needed in sorted(set(svrn) | set(port)):
    s, p = svrn.get(needed), port.get(needed)
    match = s == p
    table.append({"needed": needed, "svrn": s, "port": p, "match": match})
    if not match:
        differ.append(needed)

shown = {
    "capabilities": {"svrn": lines(os.path.join(baseline, "live-table.txt"), "capabilities: "),
                     "port": lines(os.path.join(work, "port", "live-table.txt"), "capabilities: ")},
    "suite": {"svrn": lines(os.path.join(baseline, "live-table.txt"), "PL"),
              "port": lines(os.path.join(work, "port", "live-table.txt"), "PL")},
}
json.dump({"rows": table, "shown": shown}, open(os.path.join(work, "compare.json"), "w"), indent=2)

print("=== the ledger, port against svrn (compare.json) ===")
for row in table:
    mark = "match" if row["match"] else "DIFFER"
    print(f"{mark:<6} svrn={','.join(row['svrn'] or ['absent']):<7} port={','.join(row['port'] or ['absent']):<7} {row['needed'][:110]}")
print("\nshown, not compared:")
for side in ("svrn", "port"):
    for l in shown["capabilities"][side]:
        print(f"  {side} {l}")
ROW = re.compile(r"^(PL\d+)\s+(\w+)\s+(.+?)\s{2,}(passed|failed|could not judge|never ran)")
suite = {side: {" ".join(m.group(1, 2, 3)): m.group(4)
                for m in map(ROW.match, shown["suite"][side]) if m} for side in ("svrn", "port")}
for check in sorted(set(suite["svrn"]) | set(suite["port"])):
    s, p = suite["svrn"].get(check, "absent"), suite["port"].get(check, "absent")
    print(f"  {'same' if s == p else 'other':<5} {check:<32} svrn={s:<16} port={p}")
if differ:
    print(f"\nledger DIFFERS on {len(differ)} of {len(table)} rows")
    sys.exit(1)
print(f"\nledger matches: {len(table)} rows, port = svrn")
PY
