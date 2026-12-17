#!/usr/bin/env bash
# install.sh : prep.sh's file as the record congress-119, index only
# (full-text search and vectors; no reading model). Needs the embedding
# server your models file's [embed] names (`ceek guide`, its first step).
# About 25 minutes on a laptop CPU for its 22,873 documents.
# Run it again after a stop: install resumes where it stopped.
set -u
. "$(dirname "$0")/env.sh"
[ -s "$SRC/congress-119.jsonl" ] || { echo "no documents yet: run $(dirname "$0")/prep.sh" >&2; exit 2; }
mkdir -p "$T/logs"
"$CEEK" install "$HERE/congress-119.recipe.toml" --param path="$SRC/congress-119.jsonl" --index-only < /dev/null 2>&1 \
  | tee "$T/logs/install.log" | grep -E '^  |error' | tail -4
[ "${PIPESTATUS[0]}" = 0 ] || { echo "the install stopped: $T/logs/install.log" >&2; exit 1; }
echo "installed in $SOVEREIGN_DATA_DIR"
echo "next: $(dirname "$0")/questions.sh"
