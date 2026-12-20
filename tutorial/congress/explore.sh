#!/usr/bin/env bash
# explore.sh [port] : serve the record until you stop it (Ctrl-C), on
# 127.0.0.1:<port> (28905), and print the explorer's address for each of the
# film's three Congress pictures. The explorer (/explore) draws a record's
# documents over time, by a field and by words, each figure one call to the
# door's `documents` tool, the same calls questions.sh makes; change the
# words or the filter there and it draws again. Any record works the same.
#   RECORD names the record (congress-119).
set -u
. "$(dirname "$0")/env.sh"
R=${RECORD:-congress-119}
port=${1:-28905}
at="http://127.0.0.1:$port/explore"
view() { # <what> <view JSON>
  printf '  %s\n    %s#corpus=%s&q=%s\n' "$1" "$at" "$R" "$(jq -rn --arg v "$2" '$v | @uri')"
}
echo "The explorer, once the door below is up:"
view "What Congress says, next to what it trades (the timeline split by kind)" \
  '{"split":"kind","group":"common_name"}'
view "A speech next to the trades (Khanna's trades in five companies, a row each, a tick a day)" \
  '{"where":{"kind":"trade","common_name":"Ro Khanna","issuer":{"in":["APPLE","ALPHABET","NVIDIA","BROADCOM","TESLA"]}},"group":"issuer","when":true}'
view "What isn't there (Carter's speeches, a square each; none holds a drug-price word)" \
  '{"where":{"kind":"speech","common_name":"Buddy Carter"},"words":"drug prices, drug price, drug pricing, drug costs, price gouging, Part D, negotiation, Inflation Reduction Act, pill penalty, EPIC Act, biosimilar, Big Pharma, drug companies"}'
echo "The map: http://127.0.0.1:$port/map   The tools, for a chat app: http://127.0.0.1:$port/mcp"
exec "$CEEK" mcp --listen "127.0.0.1:$port" --corpus "$R" < /dev/null
