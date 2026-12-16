#!/bin/bash
# live-update.sh : bring the live copy's quic-mail up to its re-pulled source
# (quic-live-src) with `ceek-enrich update`: only new, changed or gone
# messages are read and embedded (the local embed server, :28082).
set -u
H=$HOME/dev/cec-hitl
LIVE=$H/quic-live
SRC=$H/quic-live-src/mail
BIN=$H/bin/ceek-enrich-map
time choom -n 1000 -- toolbox run -c sovereign-vulkan env SOVEREIGN_DATA_DIR="$LIVE" CEEK_MODELS="$H/work-recipe/models.toml" \
  "$BIN" update "$LIVE/recipes/quic-mail/recipe.toml" --param path="$SRC" < /dev/null > "$LIVE/logs/update-quic-mail.log" 2>&1
echo "update rc=$?"; tail -8 "$LIVE/logs/update-quic-mail.log"
