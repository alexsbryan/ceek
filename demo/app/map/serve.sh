#!/bin/bash
# serve.sh : a door over the QUIC data root with the map, its notebook the
# holdout (hl1) and chain (lc3, lc6) runs' notes, on MAP_PORT (28904), in the
# toolbox, until killed. The binary is copied so a rebuild cannot swap it.
set -u
W=$HOME/dev/cec-mail
R=$W/demo/mail-game/runs
PORT=${MAP_PORT:-28904}
BIN=$HOME/dev/cec-hitl/bin/ceek-enrich-map
DATA=${DATA:-$HOME/dev/cec-hitl/quic-data}
cp "$W/target/debug/ceek-enrich" "$BIN.new" && mv "$BIN.new" "$BIN"
NB=()
for f in hl1.memory.jsonl hl1.memory.questions.jsonl lc3.memory.jsonl lc3.memory.questions.jsonl lc6.evidence.jsonl; do NB+=(--notebook "$R/$f"); done
exec toolbox run -c sovereign-vulkan env SOVEREIGN_DATA_DIR="$DATA" "$BIN" mcp --listen 127.0.0.1:$PORT "${NB[@]}" < /dev/null
