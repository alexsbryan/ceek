#!/usr/bin/env bash
# map.sh : the film's SEP scenes from the installed record. Writes the
# Chinese Room answer against it (tour/write-answer.sh: each cited claim found
# by asking the record, the answer checked), then the claims map with that
# answer as its tour, into $CEEK_TUTORIAL/sep/map, and serves it on this
# machine: open the address it prints. Up to 20 minutes and 6 GB of memory.
# MAP_LISTEN moves the address (default 127.0.0.1:8791).
set -u
. "$(dirname "$0")/env.sh"
[ -d "$SOVEREIGN_DATA_DIR/indexes/sep-all" ] || { echo "no record yet: run $(dirname "$0")/install.sh" >&2; exit 2; }
Q="What does the Chinese Room argue, and how did its critics answer it?"
if [ ! -s "$T/chinese-room.answer.json" ]; then
  CEEK="$CEEK" "$HERE/tour/write-answer.sh" "$HERE/tour/chinese-room.tsv" "$Q" "$T/chinese-room.answer.json" || exit 1
fi
if [ ! -s "$T/map/claims-map.json" ]; then
  rm -rf "$T/map.part"
  "$CEEK" claims-map sep-all --out "$T/map.part" --group entry_title --colour stance --text theory \
    --against stance=rejects,criticizes --title "This is philosophy." \
    --answer "$T/chinese-room.answer.json" 2>&1 | tee "$T/logs/map.log" | tail -3
  [ "${PIPESTATUS[0]}" = 0 ] || { echo "the map stopped: $T/logs/map.log" >&2; exit 1; }
  mv "$T/map.part" "$T/map"
fi
exec "$CEEK" claims-map serve "$T/map" --listen "${MAP_LISTEN:-127.0.0.1:8791}"
