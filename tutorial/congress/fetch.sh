#!/usr/bin/env bash
# fetch.sh : the public sources of the Congress record, each at the revision
# the film's record was built from (sources.txt), into
# $CEEK_TUTORIAL/congress/source, every file checked against its sha256:
#   trades/<year>.csv   House members' disclosed stock trades, one line each
#                       (Hugging Face OptimistFi/house-stock-trades, CC-BY-4.0,
#                       read from the House Clerk's periodic transaction reports)
#   turns_119.parquet   every floor speech of the 119th Congress, one turn each
#                       (kvenanzi/congressional-record-speeches-1995-2026, CC0)
#   legislators-*.csv   the members' names, seats and parties
#                       (unitedstates/congress-legislators, CC0)
# About 70 MB. A file already here with the right hash is not fetched again.
# Hugging Face may refuse many anonymous downloads (HTTP 429): set HF_TOKEN
# to a token of yours and it is sent. Needs curl and sha256sum (or shasum).
set -u
. "$(dirname "$0")/env.sh"
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -c1-64; }
auth=(); [ -n "${HF_TOKEN:-}" ] && auth=(-H "Authorization: Bearer $HF_TOKEN")
bad=0
while read -r want path url; do
  case $want in ''|'#'*) continue ;; esac
  f=$SRC/$path
  if [ -s "$f" ] && [ "$(sha "$f")" = "$want" ]; then echo "have  $path"; continue; fi
  mkdir -p "$(dirname "$f")"
  case $url in https://huggingface.co/*) a=("${auth[@]}") ;; *) a=() ;; esac
  curl -fsSL "${a[@]}" -o "$f.part" "$url" || { echo "FAILED $path: $url" >&2; bad=1; continue; }
  got=$(sha "$f.part")
  if [ "$got" = "$want" ]; then mv "$f.part" "$f"; echo "got   $path"
  else echo "WRONG $path: sha256 $got, not $want" >&2; rm -f "$f.part"; bad=1; fi
done < "$HERE/sources.txt"
[ $bad = 0 ] || { echo "some sources are missing or not the film's: see above" >&2; exit 1; }
echo "next: $(dirname "$0")/prep.sh"
