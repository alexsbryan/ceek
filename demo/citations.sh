#!/bin/sh
# citations: a writer's citation of a current or an archived finding is a stable token that reopens. The token is
# read from the record view the writer actually receives (whole-game/arms.py's record_view, its cut included). The
# finding is a rule's multi-line quote after non-ASCII text (a rule matches the raw text, so the quote keeps its
# newlines and places verbatim; the reader's whitespace-folded quotes are tested in corpus-engine, quote_range_tests
# and pin_tests). It reopens through the native bundle JSON
# and GET /oicp/v1/text to the source's original bytes at its revision. A token from one RESOLVE never opens a claim
# of another. The slice after the maintainer check (maint-20684/RESULT.md), design passed by oc-eaagai.
#
# The native path, each step its own process: install (`cargo xtask embed-double` stands in for /v1/embeddings
# only), init, resolve --no-reader --asker replay, ontology export, refresh, ontology bundle (the per-record evidence
# view), and GET /oicp/v1/text from a fresh ceek-serve. The finding is a recipe rule's claim over the code document, so
# no model is called. The answer store is created empty, because this corpus has no recorded reads, and the demo
# checks that no read is appended. Scope: an explicit export before the refresh; a family never exported is not
# archived.
set -u
here=$(cd "$(dirname "$0")/.." && pwd)

T=$(mktemp -d "${TMPDIR:-/tmp}/cec-citations.XXXXXX")
serve_pid=""; double_pid=""
cleanup() {
  [ -n "$serve_pid" ] && kill "$serve_pid" 2>/dev/null
  [ -n "$double_pid" ] && kill "$double_pid" 2>/dev/null
  [ -n "${KEEP:-}" ] && echo "kept $T" || rm -rf "$T"
}
trap cleanup EXIT INT TERM
(cd "$here" && cargo build -q -p ceek-enrich -p ceek-serve -p xtask) > "$T/build.log" 2>&1 ||
  { echo "citations: could not build the binaries"; tail -20 "$T/build.log"; exit 1; }
# The binaries driven are the ones that build made: cargo names its own target directory, which is target/ here
# unless CARGO_TARGET_DIR or a cargo config moves it. A fixed $here/target/debug ran whatever an earlier build had
# left there.
bin=$(cd "$here" && cargo metadata --format-version 1 --no-deps 2>> "$T/build.log" | jq -r '.target_directory // empty')/debug
for b in ceek-enrich ceek-serve xtask; do
  [ -x "$bin/$b" ] || { echo "citations: the build left no $b in $bin"; tail -5 "$T/build.log"; exit 1; }
done
export SOVEREIGN_DATA_DIR="$T/data" SOVEREIGN_DAEMON_URL=http://127.0.0.1:9 NO_COLOR=1 RUST_LOG=warn
unset SVRNMESH_DATA_DIR SVRNMESH_DAEMON_URL SOVEREIGN_CLIENT_TOKEN CEEK_SERVE_BIND
ID=demo-citations
EMBED=qwen3-embedding-0.6b
FILE=src/server.c
CODE_ID=example/server:src/server.c

fail() {
  echo "citations: FAILED: $*"
  for f in "$T"/*.log "$T"/*.json; do
    case $f in */build.log) continue ;; esac
    [ -f "$f" ] && { echo "--- $(basename "$f")"; head -c 1500 "$f"; echo; }
  done
  exit 1
}
ceek() { # $1 log name, then the verb: one process, its output kept
  log=$1; shift
  "$bin/ceek-enrich" "$@" > "$T/$log.log" 2>&1 || fail "ceek-enrich $* exited $? (see $log.log)"
}

issue='{"id":"example/server#1","title":"Slow uploads fail after five seconds","content":"Uploads over a slow link fail after five seconds: the connection timeout is hardcoded in src/server.c.","kind":"issue","author":"Rae Reporter <rae@example.invalid>","people":["Rae Reporter <rae@example.invalid>"],"file_paths":["src/server.c"]}'
code_doc() { printf '{"id":"%s","title":"src/server.c","content":"// réglage — délai\\nint serve(void) {\\n    %s\\n    return listen_with(timeout);\\n}","kind":"code","author":"Ada Maintainer <ada@example.invalid>","people":["Ada Maintainer <ada@example.invalid>"],"file_paths":["src/server.c"],"revision":"%s"}\n' "$CODE_ID" "$1" "$2"; }
LINE_A='int timeout = 5;'
LINE_B='int timeout = timeout_read;'
write_source() { { echo "$issue"; code_doc "$1" "$2"; } > "$T/source.jsonl"; }
code_text_name() { tail -1 "$T/source.jsonl" | jq -j .content | sha256sum | cut -d' ' -f1; }

cat > "$T/recipe.toml" <<EOF
[corpus]
id = "$ID"
name = "findings demo"
description = "A source file at two revisions, an issue that names it, and a rule finding over the file (demo/findings.sh)."
license = ""
mesh_sharing = false
query_sharing = false
strip_think_blocks = false

[acquire]
type = "local_file"
path = "$T/source.jsonl"

[extract]
type = "jsonl"
content_field = "content"
title_field = "title"

[chunk]
type = "paragraph"
max_chars = 4096
overlap_chars = 0

[index]
fts = true
vector = false
embedding_model = "$EMBED"
embedding_dimensions = 1024
store_texts = true

[enrichment]
enabled = true
type = "atlas"

[enrichment.ontology]
version = 1
guidance = "A source file at one revision and an issue about it."

[enrichment.ontology.change]
document = { id = "id", author = "author" }

[[enrichment.ontology.types]]
name = "person"
kind = "entity"
attributes = [{ name = "handle", type = "text" }, { name = "name", type = "text" }]
identity = ["handle"]
source = { metadata = ["people"], attributes = { handle = "address", name = "display_name" } }

[[enrichment.ontology.types]]
name = "file"
kind = "entity"
attributes = [{ name = "path", type = "text" }]
identity = ["path"]
source = { metadata = ["file_paths"], attributes = { path = "value" } }

[[enrichment.ontology.types]]
name = "timeout_setting"
kind = "claim"
force = "assertive"
subject = "file"
attributes = [{ name = "seconds", type = "text" }]
rules = [{ id = "timeout-literal", pattern = 'int serve\(void\) \{\s+int timeout = (?P<seconds>[^;]+);', documents = { kind = ["code"] } }]
EOF

# A port is free when a connection to it on loopback is refused: curl's exit 7. curl is this demo's client already and
# is the same on Linux and macOS. `ss` asked this before and is Linux only: where it is missing its pipe found no
# LISTEN, so every port looked free and the first candidate was taken unchecked.
port_free() { curl -s -o /dev/null --connect-timeout 1 --max-time 2 "http://127.0.0.1:$1/"; [ $? -eq 7 ]; }
serve_start() {
  port=""
  for p in $(seq $((20000 + $$ % 20000)) $((20050 + $$ % 20000))); do
    port_free "$p" && { port=$p; break; }
  done
  [ -n "$port" ] || fail "no free loopback port"
  "$bin/ceek-serve" --bind "127.0.0.1:$port" --data-dir "$T/data" --embed-model "$EMBED" > "$T/serve-$1.log" 2>&1 &
  serve_pid=$!
  for _ in $(seq 100); do
    curl -s -o /dev/null "http://127.0.0.1:$port/health" && return 0
    kill -0 "$serve_pid" 2>/dev/null || fail "ceek-serve ($1) exited at start"
    sleep 0.1
  done
  fail "ceek-serve ($1) did not answer /health"
}
serve_stop() { kill "$serve_pid" 2>/dev/null; wait "$serve_pid" 2>/dev/null; serve_pid=""; }

# Build the graph from the current source: chapter manifest, RESOLVE with no reader, export the family. The answer
# store is the empty one written at step 1, and must stay empty. A refresh removes the chapter manifest with the rest
# of the old build while the enrichment config stays, so a read after a refresh re-runs init with --force.
read_graph() {
  ceek "init-$1" init "$ID" --from-corpus "$ID" ${2:-}
  ceek "resolve-$1" resolve "$ID" --no-reader --asker replay
  [ ! -s "$T/data/enrichment/$ID/answers.jsonl" ] || fail "$1: RESOLVE with no reader appended a read"
  ceek "export-$1" ontology export "$ID"
}
bundle() { # $1 name: the file record's evidence view, from a cold cache
  rm -rf "$T/data/enrichment/$ID/evidence-cache"
  "$bin/ceek-enrich" ontology bundle "$ID" "$FILE" --json > "$T/bundle-$1.json" 2> "$T/bundle-$1.log" ||
    fail "ontology bundle ($1) exited $?"
}

"$bin/xtask" embed-double 1024 > "$T/double.out" 2> "$T/double.log" &
double_pid=$!
for _ in $(seq 100); do grep -q '^listening ' "$T/double.out" 2>/dev/null && break; sleep 0.1; done
EMBED_URL="http://$(sed -n 's/^listening //p' "$T/double.out")"
[ "$EMBED_URL" != "http://" ] || fail "the embed double did not start"


# The host's citation resolver: a token, through the native bundle JSON of the record it was shown in and GET text from
# a fresh ceek-serve, to the source's bytes. An atlas token is refused when the graph's atlas digest is not the token's.
resolve_cite() { # $1 token, $2 record, $3 output file: prints the reopened text's revision; rc 3 when refused
  tok=$1; kind=$(echo "$tok" | cut -d: -f3); bound=$(echo "$tok" | cut -d: -f4)
  rm -rf "$T/data/enrichment/$ID/evidence-cache"
  "$bin/ceek-enrich" ontology bundle "$ID" "$2" --json > "$T/resolve.json" 2> "$T/resolve.log" || return 1
  case $kind in
    atlas)
      [ "$(jq -r .atlas_sha256 "$T/resolve.json")" = "$bound" ] || { echo "refused: atlas moved"; return 3; }
      cited_pin=$(jq -c --arg t "$tok" '[.items[] | select(.cite == $t)] | if length == 1 then .[0].pin else empty end' "$T/resolve.json") ;;
    archive)
      cited_pin=$(jq -c --arg t "$tok" '[.history[] | select(.cite == $t)] | if length == 1 then .[0].pin else empty end' "$T/resolve.json") ;;
    *) echo "refused: not a citation token"; return 3 ;;
  esac
  [ -n "$cited_pin" ] || { echo "refused: no statement holds this token"; return 3; }
  serve_start resolve
  curl -s -o "$3" -H 'X-Principal: owner' \
    "http://127.0.0.1:$port/oicp/v1/text/$(printf '%s\n' "$cited_pin" | jq -r .text_sha256)?start=$(printf '%s\n' "$cited_pin" | jq -r .start)&end=$(printf '%s\n' "$cited_pin" | jq -r .end)&corpus=$ID"
  serve_stop
  jq -r .document.metadata.revision "$3"
}
# The record view the writer receives: arms.py's own record_view, imported, cut to $1 characters (RECORD_CHARS when 0).
delivered() { # $1 limit, $2 output file
  CEEK_BIN="$bin/ceek-enrich" python3 -E - "$here/quality/evidence-studies/whole-game" "$ID" "$FILE" "$1" "$2" <<'P'
import sys
sys.path.insert(0, sys.argv[1])
import arms
corpus, record, limit, out = sys.argv[2], sys.argv[3], int(sys.argv[4]), sys.argv[5]
open(out, "w").write(arms.record_view(corpus, record, limit or None))
P
}
TOKEN_RE='cite:[a-z0-9-]*:(atlas|archive):[0-9a-f]{64}:claim-[0-9]+'
ORIG_A='int serve(void) {
    int timeout = 5;'
ORIG_B='int serve(void) {
    int timeout = timeout_read;'


# 1. Revision A, then B by refresh, each read by rule and exported: the multi-line quote is pinned with a range.
write_source "$LINE_A" a1
ceek install install "$T/recipe.toml" --index-only --embed-model "$EMBED" --embed-base-url "$EMBED_URL"
mkdir -p "$T/data/enrichment/$ID" && : > "$T/data/enrichment/$ID/answers.jsonl"
read_graph a
bundle a
pa=$(jq -c '[.items[] | select(.fields.seconds == "5")] | if length == 1 then .[0].pin else empty end' "$T/bundle-a.json")
[ -n "$pa" ] || fail "step 1: no single pinned finding of revision A"
# A rule matches the raw text, so its multi-line quote is the original bytes and places verbatim; the reader's
# whitespace-folded quotes are placed by the same function, tested in corpus-engine (quote_range_tests, pin_tests).
[ "$(printf '%s\n' "$pa" | jq -r '.start != null and .end != null')" = true ] || fail "step 1: the multi-line quote has no range: $pa"
write_source "$LINE_B" b2
ceek refresh refresh "$ID" --embed-model "$EMBED" --embed-base-url "$EMBED_URL"
read_graph b --force
bundle b

# 2. The view the writer receives carries one current token and one archive token, whole, with full revisions.
delivered 0 "$T/view.txt"
grep -q 'not a citation' "$T/view.txt" || fail "step 2: the view does not say an item label is not a citation"
CUR=$(grep -oE "cite $TOKEN_RE" "$T/view.txt" | grep ':atlas:' | head -1 | cut -d' ' -f2)
ARC=$(grep -oE "cite $TOKEN_RE" "$T/view.txt" | grep ':archive:' | head -1 | cut -d' ' -f2)
[ -n "$CUR" ] || fail "step 2: the delivered view holds no current citation token"
[ -n "$ARC" ] || fail "step 2: the delivered view holds no archive citation token"
grep -q "revision b2" "$T/view.txt" || fail "step 2: the current item's revision is not shown"
grep -q "revision a1" "$T/view.txt" || fail "step 2: the archived finding's revision is not shown"

# 3. Both tokens, from those delivered bytes, reopen through the host to the original multi-line bytes.
[ "$(resolve_cite "$CUR" "$FILE" "$T/open-cur.json")" = b2 ] || fail "step 3: the current token did not reopen at b2"
[ "$(jq -r .text "$T/open-cur.json")" = "$ORIG_B" ] || fail "step 3: the current token opens to $(jq -c .text "$T/open-cur.json")"
[ "$(resolve_cite "$ARC" "$FILE" "$T/open-arc.json")" = a1 ] || fail "step 3: the archive token did not reopen at a1"
[ "$(jq -r .text "$T/open-arc.json")" = "$ORIG_A" ] || fail "step 3: the archive token opens to $(jq -c .text "$T/open-arc.json")"

# 4. A cut that falls inside the archive token's line drops that line whole and says so; every token shown is whole.
at=$(python3 -E -c 'import sys; t=open(sys.argv[1]).read(); print(t.index(sys.argv[2]) + 10)' "$T/view.txt" "$ARC")
delivered "$at" "$T/view-cut.txt"
grep -q '^\[cut: shown ' "$T/view-cut.txt" || fail "step 4: the cut is not shown"
! grep -q "$ARC" "$T/view-cut.txt" || fail "step 4: the cut-off archive token is offered"
[ "$(grep -c 'cite:' "$T/view-cut.txt")" = "$(grep -cE "cite $TOKEN_RE( |\$)" "$T/view-cut.txt")" ] ||
  fail "step 4: a partial citation token is shown"

# 5. The same sources re-resolved under a changed rule: the earlier current token is refused, never re-bound.
# Written beside the recipe and moved over it: `sed -i` with no suffix is GNU's. BSD sed (macOS) reads the script as
# the suffix and stops, so the rule stayed as it was, and the earlier token, rightly, stayed good.
sed 's/id = "timeout-literal"/id = "timeout-literal-2"/' "$T/recipe.toml" > "$T/recipe.toml.new" &&
  mv "$T/recipe.toml.new" "$T/recipe.toml" && grep -q 'id = "timeout-literal-2"' "$T/recipe.toml" ||
  fail "step 5: the recipe's rule was not changed"
ceek refresh-rule refresh "$T/recipe.toml" --embed-model "$EMBED" --embed-base-url "$EMBED_URL"
read_graph c --force
out=$(resolve_cite "$CUR" "$FILE" "$T/open-old.json"); rc=$?
[ $rc = 3 ] && [ "$out" = "refused: atlas moved" ] || fail "step 5: the earlier token was not refused after re-RESOLVE ($rc: $out)"

echo "citations: passed (current and archive tokens from the delivered view reopen to the original bytes; a cut and a re-RESOLVE never offer a wrong citation)"
