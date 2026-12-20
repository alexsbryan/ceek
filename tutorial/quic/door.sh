#!/usr/bin/env bash
# door.sh [port] : serve the two records until you stop it (Ctrl-C), on
# 127.0.0.1:<port> (28904):
#   /mcp   the tools a chat app asks with (search, read, check ...)
#   /map   every message and meeting on one page; the answers you check
#          light it, and an answer whose source changed is drawn flagged
# Each answer the chat app checks is kept as a receipt in the data root; the
# map reads them there, so nothing is copied by hand.
set -u
. "$(dirname "$0")/env.sh"
port=${1:-28904}
cat <<EOF
Add the door to your chat app as an MCP server at http://127.0.0.1:$port/mcp
  Claude Code:  claude mcp add --transport http ceek-quic http://127.0.0.1:$port/mcp
  (docs/CONNECT_A_CHAT_APP.md has others, and the stdio form for apps that start it themselves:
   SOVEREIGN_DATA_DIR=$SOVEREIGN_DATA_DIR $CEEK mcp --stdio)
The map: http://127.0.0.1:$port/map   The explorer (counts over time, by sender, by words): http://127.0.0.1:$port/explore
EOF
exec "$CEEK" mcp --listen "127.0.0.1:$port" < /dev/null
