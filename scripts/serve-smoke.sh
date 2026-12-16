#!/usr/bin/env bash
# ceek-serve with its engine composed (the port-serve-compose row; check
# `serve_compose`).
#
#   scripts/serve-smoke.sh
#
# Builds ceek-serve, starts `ceek-serve --data-dir <temp DIR>` on a free
# loopback port against the model service (SOVEREIGN_DAEMON_URL, default
# http://localhost:9741), and asks it two things:
#
#   GET  /oicp/v1/capabilities   lists ingest:v1, ingest:recipe_test and
#                                ingest:documents (`routes_oicp`, present only
#                                when an engine is attached);
#   POST /oicp/v1/corpus/install installs the vendored oicp-conformance
#                                library (inline documents, no network) and
#                                answers 2xx; without an engine it answers
#                                503 `no_ingest`, zoracite's OperationMissing.
#
# The embed model is this script's to name, as dr-drill.sh names its pair:
# CEEK_SERVE_EMBED_MODEL, else qwen-embedding-0.6b (this host's daemon embeds
# under any name). The install's progress is shown after it, never gating.
#
# Exit 0 only when both hold. 1 = one does not. 3 = could not judge (the
# model service does not answer, the build failed, ceek-serve did not come up).
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT="$PWD"

DAEMON="${SOVEREIGN_DAEMON_URL:-http://localhost:9741}"
EMBED="${CEEK_SERVE_EMBED_MODEL:-qwen-embedding-0.6b}"
RECIPE="$ROOT/crates/ceek-serve/tests/fixtures/oicp-conformance/library.recipe.toml"

curl -s -f -m 10 -o /dev/null "$DAEMON/v1/models" || {
    echo "serve-smoke: could not judge — no model service answers at $DAEMON/v1/models (set SOVEREIGN_DAEMON_URL)" >&2; exit 3; }
cargo build -p ceek-serve >/dev/null 2>&1 || {
    echo "serve-smoke: could not judge — cargo build -p ceek-serve failed" >&2; exit 3; }

WORK="$ROOT/target/serve-smoke/$(date -u +%Y%m%dT%H%M%S)"
mkdir -p "$WORK"
DATA=$(mktemp -d "${TMPDIR:-/tmp}/serve-smoke.XXXXXX")
PORT=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
ORIGIN="http://127.0.0.1:$PORT"

SOVEREIGN_DAEMON_URL="$DAEMON" SOVEREIGN_CLIENT_TOKEN= \
    "$ROOT/target/debug/ceek-serve" --bind "127.0.0.1:$PORT" --data-dir "$DATA" --embed-model "$EMBED" \
    >"$WORK/ceek-serve.log" 2>&1 &
PID=$!
trap 'kill "$PID" 2>/dev/null; wait "$PID" 2>/dev/null; rm -rf "$DATA"' EXIT

up=0
for _ in $(seq 1 60); do
    kill -0 "$PID" 2>/dev/null || break
    curl -s -f -m 2 -o "$WORK/capabilities.json" "$ORIGIN/oicp/v1/capabilities" && { up=1; break; }
    sleep 0.5
done
[ "$up" = 1 ] || {
    echo "serve-smoke: could not judge — ceek-serve did not come up on $ORIGIN ($WORK/ceek-serve.log)" >&2
    tail -5 "$WORK/ceek-serve.log" >&2; exit 3; }

fail=0
missing=$(python3 -c '
import json, sys
features = json.load(open(sys.argv[1])).get("features", [])
print(" ".join(f for f in ("ingest:v1", "ingest:recipe_test", "ingest:documents") if f not in features))
' "$WORK/capabilities.json")
if [ -z "$missing" ]; then
    echo "serve-smoke: capabilities lists the ingest features"
else
    echo "serve-smoke: FAIL capabilities lacks: $missing ($WORK/capabilities.json)"; fail=1
fi

python3 -c '
import json, sys
print(json.dumps({"corpus_id": "oicp-conformance-fixture", "recipe_toml": open(sys.argv[1]).read()}))
' "$RECIPE" >"$WORK/install.request.json"
status=$(curl -s -m 60 -o "$WORK/install.json" -w '%{http_code}' -H 'content-type: application/json' \
    --data-binary @"$WORK/install.request.json" "$ORIGIN/oicp/v1/corpus/install")
case "$status" in
    2??) echo "serve-smoke: install answered $status: $(cat "$WORK/install.json")" ;;
    *) echo "serve-smoke: FAIL install answered $status: $(cat "$WORK/install.json")"; fail=1 ;;
esac

# Shown, not gating: where the install got to within 30 s.
for _ in $(seq 1 30); do
    curl -s -m 5 -o "$WORK/progress.json" "$ORIGIN/oicp/v1/corpus/progress"
    python3 -c '
import json, sys
p = json.load(open(sys.argv[1])).get("progress", {}).get("oicp-conformance-fixture", {})
sys.exit(0 if p.get("phase") in ("complete", "failed") else 1)
' "$WORK/progress.json" 2>/dev/null && break
    sleep 1
done
echo "serve-smoke: progress (shown): $(python3 -c '
import json, sys
p = json.load(open(sys.argv[1])).get("progress", {}).get("oicp-conformance-fixture")
print(json.dumps({k: p.get(k) for k in ("phase", "fraction", "detail")}) if p else "no entry")
' "$WORK/progress.json" 2>/dev/null)"
echo "serve-smoke: logs under $WORK"
exit "$fail"
