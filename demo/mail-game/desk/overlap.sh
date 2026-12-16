#!/bin/bash
# overlap.sh <team run> <chain run dir> : the ceiling for a notebook that
# keeps evidence. For each question, the share of the documents its key
# rests on that earlier questions in the run had already put in front of
# their writers (memory-docs.txt, picked.txt, memory-open.txt), and the
# share the notebook's own notes cite (<team run>.memory.jsonl docs). No
# model calls: the keys' "Rests on" lines name mail by Message-ID and notes
# by file name, mapped to the door's document ids through `read`.
#
# Prints per question: key docs, seen before, cited by notes before, and
# seen by this question itself (the run's own recall, for scale).
set -u
G=$(cd "$(dirname "$0")/.." && pwd); RUN=${1:?team run}; K=${2:?chain run dir}
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
DOOR=${DOOR:-http://127.0.0.1:28903/mcp}; export DOOR
norm() { tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]/-/g'; }
# Each question's documents, as record + id.
for d in "$G/runs/$RUN-team"/*-q*/; do
  q=$(basename "$d"); n=${q##*-q}
  { cut -d' ' -f1,2 "$d/memory-docs.txt" "$d/picked.txt" "$d/memory-open.txt" 2>/dev/null; } | grep -E '^[^ ]+ [0-9a-f]{16}$' | sort -u > "$TMP/seen-$n"
done
# Source names for every id seen, by record, in batches.
cat "$TMP"/seen-* | sort -u > "$TMP/all"
for rec in $(cut -d' ' -f1 "$TMP/all" | sort -u); do
  grep "^$rec " "$TMP/all" | cut -d' ' -f2 | split -l 100 - "$TMP/b-$rec-"
  for b in "$TMP"/b-$rec-*; do
    bash $HOME/dev/cec-hitl/gather/call.sh read "$(jq -R . "$b" | jq -sc --arg c "$rec" '{corpus: $c, doc: .}')" \
      | jq -r '.result.structuredContent.documents[]? | "\(.doc)\t\(.source)"'
  done
done | while IFS=$'\t' read -r id src; do printf '%s\t%s\n' "$id" "$(printf '%s' "$src" | norm)"; done > "$TMP/src"
# The notebook's cited documents, by question index of the note.
jq -r '[.question, (.docs[]? | split(" ")[1])] | @tsv' "$G/runs/$RUN.memory.jsonl" 2>/dev/null > "$TMP/notes"
printf 'q\tkey\tseen-before\tnoted-before\tseen-itself\n'
for kf in "$K"/q*.md; do
  n=$(basename "$kf" .md); n=${n#q}
  sed -n '/^## Rests on/,$p' "$kf" | grep -oE '<[^>]+>|notes [^ ]+' | sed 's/^<//; s/>$//; s/^notes //' | norm | sort -u > "$TMP/key"
  k=$(wc -l < "$TMP/key")
  ids() { cut -d' ' -f2 | sort -u | join -t$'\t' - <(sort "$TMP/src") | cut -f2 | sort -u; }
  : > "$TMP/before"; for m in $(seq 1 $((n - 1))); do cat "$TMP/seen-$m" 2>/dev/null; done | ids > "$TMP/before"
  ids < "$TMP/seen-$n" > "$TMP/self"
  awk -F'\t' -v n="$n" '{split($1, a, "-q"); if (a[2] + 0 < n + 0) for (i = 2; i <= NF; i++) print "x " $i}' "$TMP/notes" | ids > "$TMP/noted"
  printf 'q%s\t%s\t%s\t%s\t%s\n' "$n" "$k" "$(comm -12 "$TMP/key" "$TMP/before" | wc -l)" "$(comm -12 "$TMP/key" "$TMP/noted" | wc -l)" "$(comm -12 "$TMP/key" "$TMP/self" | wc -l)"
done | sort -V
