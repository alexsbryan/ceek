#!/bin/bash
# cachetest.sh <team run question dir> <out dir> : does the reviser read the
# writer's input from the prompt cache when the revision is a second turn of
# the writer's own conversation (claude -p --resume)? Two separate calls with
# the input repeated never hit it (cache read 649 or 0 tokens of ~155k, with
# a fixed folder, content blocks and a fixed system prompt, 2026-12-15).
set -u
SRC=${1:?question dir}; O=${2:?out dir}; mkdir -p "$O"
W=${CALL_DIR:-$HOME/.cache/ceek-calls}; mkdir -p "$W"
( cd "$W" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" --output-format json < "$SRC/prompt.txt" ) > "$O/writer.json"
sid=$(jq -r .session_id "$O/writer.json")
( cd "$W" && claude -p --model haiku --setting-sources local --strict-mcp-config --tools "" --output-format json --resume "$sid" \
  "Write the answer again, complete. Go back through the material above and add every specific that bears on the question and your draft left out; where the draft says something was not found and the material holds it, give it; keep what the draft got right; add nothing the material does not hold." ) > "$O/reviser.json"
for f in writer reviser; do jq -r --arg f $f '"\($f): cost \(.total_cost_usd) cache write \(.usage.cache_creation_input_tokens) cache read \(.usage.cache_read_input_tokens)"' "$O/$f.json"; done
