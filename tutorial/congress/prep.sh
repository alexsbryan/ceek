#!/usr/bin/env bash
# prep.sh : the sources as one file of documents, $CEEK_TUTORIAL/congress/
# source/congress-119.jsonl: every disclosed trade since 2025-01-03 by a House
# member, matched to the member by seat and surname, and those members'
# floor speeches in the 119th Congress. Each trade is written as one fixed
# sentence with its fields (member, issuer, owner, amount, dates, whether the
# form was scanned); each speech carries its member and the heading it was
# printed under.
#
# The heading comes from the speech's own page of the Congressional Record on
# govinfo.gov (the dataset gives every item of a page its first item's
# heading). So: prep once, fetch the pages its speeches cite (about 2,000,
# three at a time with a pause, about 12 minutes; a page already fetched is
# kept), and prep again.
#
# The prep is a Rust program, prep/ (cargo builds it the first time). With the
# film's sources, its output is the film's record byte for byte: sha256
# ab7713fe... (printed at the end). Needs cargo, curl and jq.
set -u
. "$(dirname "$0")/env.sh"
for t in cargo curl jq; do command -v $t >/dev/null || { echo "needs $t" >&2; exit 2; }; done
FILM=ab7713fedb68b101b23c1e5144a62f13d24c88462de79058b9832480e5221703
OUT=$SRC/congress-119.jsonl
cargo build --release --quiet --manifest-path "$HERE/prep/Cargo.toml" --target-dir "$T/prep-target" || exit 1
PREP=$T/prep-target/release/congress-prep
prep() { "$PREP" "$SRC" "$OUT" 2025-01-03 1000 119 2> "$T/prep.log" || { tail -5 "$T/prep.log" >&2; exit 1; }; }
prep
mkdir -p "$SRC/crec-html"
: > "$SRC/crec-html/failed.txt"
export PAGES=$SRC/crec-html
jq -r 'select(.kind == "speech") | "\(.gid) \(.url)"' "$OUT" | sort -u | xargs -P3 -n2 sh -c '
  f=$PAGES/$0.htm
  [ -s "$f" ] && exit 0
  code=$(curl -sS -A "ceek-tutorial" -o "$f.part" -w "%{http_code}" "$1")
  if [ "$code" = 200 ]; then mv "$f.part" "$f"; else rm -f "$f.part"; echo "$0 $code" >> "$PAGES/failed.txt"; fi
  sleep 1'
echo "record pages: $(ls "$SRC"/crec-html/*.htm | wc -l | tr -d ' '); not fetched: $(wc -l < "$SRC/crec-html/failed.txt" | tr -d ' ') (run prep.sh again to retry them)"
prep
grep -E '^wrote|^trades since' "$T/prep.log"
got=$( (sha256sum "$OUT" 2>/dev/null || shasum -a 256 "$OUT") | cut -c1-64)
if [ "$got" = "$FILM" ]; then echo "the film's record, byte for byte (sha256 ${got:0:12}...)"
else echo "sha256 ${got:0:12}..., not the film's ${FILM:0:12}...: a page was not fetched, or a source differs"; fi
echo "next: $(dirname "$0")/install.sh"
