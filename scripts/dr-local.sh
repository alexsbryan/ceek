#!/usr/bin/env bash
# One deep-research question against one installed corpus, on a local
# chat-only model service (step two's smallest decisive run).
#
#   scripts/dr-local.sh <corpus> "<question>" [extra dr flags...]
#
# DR_SRC_DATA (default target/rebuild-data in the main checkout) is read
# only: the corpus's index is copied into this run's own data root,
# DR_WORK (default target/dr-local/<stamp>), whose config.toml names the
# models; ~/.svrnmesh is never read or written. DR_MODEL (default
# qwen4-35b-a3b) at DR_DAEMON (default http://127.0.0.1:28081) is every
# role. The embed model named is the index's own (`embedding_model` in its
# _corpus_meta.json); a service that does not serve it answers the DR's
# embed calls with an error, and the DR degrades by name (search to its
# keyword leg, the binder to verbatim, the composer to document order).
# DR_EMBED (unset: the chat service) names the service that does serve it,
# e.g. http://127.0.0.1:28082 beside a chat-only llama-server.
# Writes dr.log, exit, wall_s and the run dir under DR_WORK.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
[ $# -ge 2 ] || { echo "usage: scripts/dr-local.sh <corpus> \"<question>\" [dr flags...]" >&2; exit 2; }
CORPUS="$1"; QUESTION="$2"; shift 2
SRC="${DR_SRC_DATA:-$HOME/dev/corpus-engine-core/target/rebuild-data}"
DAEMON="${DR_DAEMON:-http://127.0.0.1:28081}"
MODEL="${DR_MODEL:-qwen4-35b-a3b}"
DR_BIN="${DR_BIN:-$HOME/dev/cec-wt-target/debug/dr}"
WORK="${DR_WORK:-$PWD/target/dr-local/$(date +%Y%m%dT%H%M%S)}"
[ -d "$SRC/indexes/$CORPUS" ] || { echo "dr-local: no index for \`$CORPUS\` under $SRC/indexes" >&2; exit 3; }
[ -x "$DR_BIN" ] || { echo "dr-local: no dr binary at $DR_BIN" >&2; exit 3; }
EMBED=$(sed -n 's/^ *"embedding_model": *"\([^"]*\)".*/\1/p' "$SRC/indexes/$CORPUS/_corpus_meta.json")
[ -n "$EMBED" ] || { echo "dr-local: $CORPUS's meta names no embedding_model" >&2; exit 3; }

DATA="$WORK/data"
mkdir -p "$DATA/indexes" "$WORK/runs"
[ -d "$DATA/indexes/$CORPUS" ] || cp -r "$SRC/indexes/$CORPUS" "$DATA/indexes/$CORPUS"
cat > "$DATA/config.toml" <<EOF
mcp_servers = []

[models]
primary = "/dr-local/$MODEL.gguf"
embed = "/dr-local/$EMBED.gguf"

[daemon]
loopback = "owner"
client_port = ${DAEMON##*:}
EOF
t0=$(date +%s.%N)
RUST_LOG="${RUST_LOG:-dr=info,deep_research=info}" \
SVRNMESH_DATA_DIR="$DATA" SOVEREIGN_DATA_DIR="$DATA" SOVEREIGN_DAEMON_URL="$DAEMON" \
SOVEREIGN_DR_MODEL_LOCUS=on_this_machine SOVEREIGN_DR_EMBED_URL="${DR_EMBED:-}" \
    "$DR_BIN" deep-research "$QUESTION" --search-source corpus --corpora "$CORPUS" \
    --run-dir "$WORK/runs" "$@" >"$WORK/dr.log" 2>&1
echo $? > "$WORK/exit"
t1=$(date +%s.%N)
echo "$t0 $t1" | awk '{printf "%.1f\n", $2-$1}' > "$WORK/wall_s"
grep "^dr: model calls" "$WORK/dr.log" | sed "s/^dr: model calls //" > "$WORK/model_calls.json"
echo "dr-local: exit $(cat "$WORK/exit") in $(cat "$WORK/wall_s") s; model calls $(cat "$WORK/model_calls.json"); $WORK"
