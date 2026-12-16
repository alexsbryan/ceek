#!/bin/bash
# install-notes.sh : the QUIC working group's minutes and session chat
# (notes.sh's notes.jsonl) as the record quic-notes, beside quic-mail.
#   env DATA (~/dev/cec-hitl/quic-data), BIN (bin/ceek-enrich-97219d38)
set -u
H=$HOME/dev/cec-hitl
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=${SRC:-$HOME/.svrnmesh/corpora-staging/ietf-quic/notes/notes.jsonl}
DATA=${DATA:-$H/quic-data}
BIN=${BIN:-$H/bin/ceek-enrich-97219d38}
mkdir -p "$DATA/game-recipes" "$DATA/logs"
R=$DATA/game-recipes/quic-notes.recipe.toml
cp "$HERE/quic-notes.recipe.toml" "$R"
echo "source: $(wc -l < "$SRC") documents"
time choom -n 1000 -- toolbox run -c sovereign-vulkan env SOVEREIGN_DATA_DIR="$DATA" CEEK_MODELS="$H/work-recipe/models.toml" \
  "$BIN" install "$R" --param path="$SRC" --index-only < /dev/null > "$DATA/logs/install-quic-notes.log" 2>&1
echo "install rc=$?"; grep -E 'Final flush|filter kept|error' "$DATA/logs/install-quic-notes.log" | tail -4
