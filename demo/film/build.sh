#!/bin/bash
# build.sh : wrap the film's data as script files, so index.html opens straight
# from disk (file://) with no server and no network. The data is the systems'
# own output, kept in data/*.json:
#   map.json       the map door's /map.json over the QUIC record (quic-live)
#   congress.json  trades and speeches by date, and Khanna's five-company trade
#                  dates, from the ceek door over congress-gather-119
#   sep.json       all of SEP's claims by place and region, and the Chinese Room
#                  tour with its cited quotes, from a claims map (sep-data.sh)
# `build.sh refresh` first pulls map.json again from a running map door
# (MAP_DOOR, default http://127.0.0.1:28904). Then open index.html.
set -eu
cd "$(dirname "$0")"
if [ "${1:-}" = refresh ]; then
  curl -sSf "${MAP_DOOR:-http://127.0.0.1:28904}/map.json" -o data/map.json.new
  mv data/map.json.new data/map.json
fi
for f in map congress sep; do
  [ -s "data/$f.json" ] || { echo "missing data/$f.json" >&2; exit 1; }
  var=$(echo "$f" | tr a-z A-Z)
  { printf 'window.%s = ' "$var"; cat "data/$f.json"; printf ';\n'; } > "data/$f.js"
done
[ -s vendor/deck.gl-9.1.14.min.js ] || { echo "missing vendor/: run vendor.sh once" >&2; exit 1; }
sed -n '/^<script>$/,/^<\/script>$/p' index.html | sed '1d;$d' > /tmp/claude-1000/film-check.js
node --check /tmp/claude-1000/film-check.js && rm /tmp/claude-1000/film-check.js
ls -la data
echo "open: file://$PWD/index.html"
