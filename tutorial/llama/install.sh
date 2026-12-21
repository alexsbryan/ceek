#!/usr/bin/env bash
# install.sh : the two records of this chapter, in its own data root, and the
# graph of each, with no reading model:
#   llama-cpp-findings     code.sh's documents (the manual and the code at one
#                          commit), their statements read by the recipe's rules
#   llama-cpp-discussions  fetch.sh's pages (issues, comments, merged pull
#                          requests), their relations read from GitHub's fields
# A record whose source is not there yet is named and skipped, so the manual
# needs no GitHub token and the discussions need no checkout.
#
# Needs the embedding server your models file's [embed] names (run `ceek
# guide`: it is the first step); it embeds the text for search and reads
# nothing. The manual's record took about 6 minutes with a debug build on a
# laptop, most of it the graph; a week of the discussions half a minute. The
# whole discussions record (72,134 documents on 30 November 2026) was not
# installed for this chapter.
# Run it again after a stop: install resumes where it stopped, and the graph
# is built again from what is installed.
set -u
. "$(dirname "$0")/env.sh"
mkdir -p "$T/logs"
FILM=d0a6dfeb28a09831d904fc4d910ddb740da82834
LEDGER_GRAPH=7b12715b51e7eaea38a37068b71b16e54ab77693093bc9b78b32c69f43321f1b
# One record: index it (search and vectors), then build its graph from the
# documents' own fields and the recipe's rules. `resolve --no-reader` takes
# no claim from a model; `--asker replay` has it answer from the record's
# answer store, which is empty and stays empty, so no model service is asked
# for anything (the default asker would look for one).
record() { # <id> <recipe> <source path>
  local id=$1 e=$SOVEREIGN_DATA_DIR/enrichment/$1
  [ ! -s "$e/answers.jsonl" ] || {
    echo "$id already holds a reader's answers ($e/answers.jsonl): this script builds the graph with no reader, and will not build over them" >&2; return 1
  }
  "$CEEK" install "$2" --param path="$3" --index-only < /dev/null > "$T/logs/install-$id.log" 2>&1 \
    || { grep -E 'error' "$T/logs/install-$id.log" | tail -3 >&2; echo "the install of $id stopped: $T/logs/install-$id.log" >&2; return 1; }
  grep -E '^  (documents|chunks|embeddings) layer' "$T/logs/install-$id.log"
  "$CEEK" init "$id" --from-corpus "$id" --force > "$T/logs/init-$id.log" 2>&1 \
    || { tail -3 "$T/logs/init-$id.log" >&2; echo "the graph of $id was not started: $T/logs/init-$id.log" >&2; return 1; }
  mkdir -p "$e" && : > "$e/answers.jsonl"
  "$CEEK" resolve "$id" --no-reader --asker replay > "$T/logs/resolve-$id.log" 2>&1 \
    || { tail -3 "$T/logs/resolve-$id.log" >&2; echo "the graph of $id was not built: $T/logs/resolve-$id.log" >&2; return 1; }
  [ ! -s "$e/answers.jsonl" ] || { echo "$id: a model's answer was recorded, and none should have been asked: $e/answers.jsonl" >&2; return 1; }
  "$CEEK" ontology export "$id" > "$T/logs/export-$id.log" 2>&1 \
    || { tail -3 "$T/logs/export-$id.log" >&2; echo "the graph of $id was not exported: $T/logs/export-$id.log" >&2; return 1; }
  grep -E '✓ (fields|[0-9]+ (entity|relation|claim) atom)' "$T/logs/resolve-$id.log" | sed 's/;.*//' | cut -c1-110
}
did=0
if [ -s "$SRC/manual.jsonl" ]; then
  echo "llama-cpp-findings, from $SRC/manual.jsonl"
  record llama-cpp-findings "$HERE/llama-cpp-findings.recipe.toml" "$SRC/manual.jsonl" || exit 1
  # The graph the film's finding was read from (docs/EVIDENCE_LEDGER.md row
  # 33 gives its atoms.json this sha256). Yours is that one when the commit,
  # the prep, the recipe and the engine's rules are all what they were.
  if [ "$(cat "$SRC/manual.commit" 2>/dev/null)" = "$FILM" ]; then
    a=$SOVEREIGN_DATA_DIR/indexes/llama-cpp-findings/atlas/atoms.json
    got=$( (sha256sum "$a" 2>/dev/null || shasum -a 256 "$a") | cut -c1-64)
    if [ "$got" = "$LEDGER_GRAPH" ]; then echo "  the graph is the ledger's (row 33), byte for byte (sha256 ${got:0:12}...)"
    else echo "  the graph's sha256 is ${got:0:12}..., not the ledger's ${LEDGER_GRAPH:0:12}... (row 33): the engine reads these rules differently now, or a source differs"; fi
  fi
  did=1
else
  echo "llama-cpp-findings: no documents yet (run $(dirname "$0")/code.sh); skipped"
fi
if [ -e "$SRC/github/issues.done" ] && [ -e "$SRC/github/changes.done" ]; then
  echo "llama-cpp-discussions, from $SRC/github ($(cat "$SRC/github/fetch.txt"))"
  record llama-cpp-discussions "$HERE/llama-cpp-discussions.recipe.toml" "$SRC/github" || exit 1
  did=1
elif [ -d "$SRC/github" ]; then
  echo "llama-cpp-discussions: the fetch in $SRC/github is not finished (run $(dirname "$0")/fetch.sh again); skipped"
else
  echo "llama-cpp-discussions: no pages yet (run $(dirname "$0")/fetch.sh); skipped"
fi
[ $did = 1 ] || { echo "nothing to install" >&2; exit 2; }
echo "installed in $SOVEREIGN_DATA_DIR"
echo "next: $(dirname "$0")/manual.sh and $(dirname "$0")/questions.sh"
