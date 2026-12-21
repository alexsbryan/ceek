#!/bin/sh
# findings: a finding read from revision A of a source survives a refresh to revision B as history. The bundle
# shows B's finding as current and A's apart, "needs review for current use", and A's citation still opens.
# Stage 6 of version-pinned citations. The operator chose option (A) on 2026-11-22: refresh archives the native keyed
# ontology family. The design was passed by oc-eaagai.
#
# The native path, each step its own process: install (`cargo xtask embed-double` stands in for /v1/embeddings
# only), init, resolve --no-reader --asker replay, ontology export, refresh, ontology bundle (the per-record evidence
# view), and GET /oicp/v1/text from a fresh ceek-serve. The finding is a recipe rule's claim over the code document, so
# no model is called. The answer store is created empty, because this corpus has no recorded reads, and the demo
# checks that no read is appended. Scope: an explicit export before the refresh; a family never exported is not
# archived.
set -u
here=$(cd "$(dirname "$0")/.." && pwd)

T=$(mktemp -d "${TMPDIR:-/tmp}/cec-findings.XXXXXX")
serve_pid=""; double_pid=""
cleanup() {
  [ -n "$serve_pid" ] && kill "$serve_pid" 2>/dev/null
  [ -n "$double_pid" ] && kill "$double_pid" 2>/dev/null
  [ -n "${KEEP:-}" ] && echo "kept $T" || rm -rf "$T"
}
trap cleanup EXIT INT TERM
(cd "$here" && cargo build -q -p ceek-enrich -p ceek-serve -p xtask) > "$T/build.log" 2>&1 ||
  { echo "findings: could not build the binaries"; tail -20 "$T/build.log"; exit 1; }
# The binaries driven are the ones that build made: cargo names its own target directory, which is target/ here
# unless CARGO_TARGET_DIR or a cargo config moves it. A fixed $here/target/debug ran whatever an earlier build had
# left there.
bin=$(cd "$here" && cargo metadata --format-version 1 --no-deps 2>> "$T/build.log" | jq -r '.target_directory // empty')/debug
for b in ceek-enrich ceek-serve xtask; do
  [ -x "$bin/$b" ] || { echo "findings: the build left no $b in $bin"; tail -5 "$T/build.log"; exit 1; }
done
export SOVEREIGN_DATA_DIR="$T/data" SOVEREIGN_DAEMON_URL=http://127.0.0.1:9 NO_COLOR=1 RUST_LOG=warn
unset SVRNMESH_DATA_DIR SVRNMESH_DAEMON_URL SOVEREIGN_CLIENT_TOKEN CEEK_SERVE_BIND
ID=demo-findings
EMBED=qwen3-embedding-0.6b
FILE=src/server.c
CODE_ID=example/server:src/server.c

fail() {
  echo "findings: FAILED: $*"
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
code_doc() { printf '{"id":"%s","title":"src/server.c","content":"int serve(void) {\\n    %s\\n    return listen_with(timeout);\\n}","kind":"code","author":"Ada Maintainer <ada@example.invalid>","people":["Ada Maintainer <ada@example.invalid>"],"file_paths":["src/server.c"],"revision":"%s"}\n' "$CODE_ID" "$1" "$2"; }
LINE_A='int timeout = 5;'
LINE_B='int timeout = timeout_read;'
write_source() { { echo "$issue"; code_doc "$1" "$2"; } > "$T/source.jsonl"; }
# sha256sum is GNU coreutils'; a Mac without it has shasum, whose output has the same form. With neither, say so
# here, before a text is named by an empty hash.
if command -v sha256sum > /dev/null 2>&1; then sha256() { sha256sum "$@"; }
elif command -v shasum > /dev/null 2>&1; then sha256() { shasum -a 256 "$@"; }
else echo "findings: no sha256sum or shasum to name a text by"; exit 1; fi
code_text_name() { tail -1 "$T/source.jsonl" | jq -j .content | sha256 | cut -d' ' -f1; }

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
rules = [{ id = "timeout-literal", pattern = 'int timeout = (?P<seconds>[^;]+);', documents = { kind = ["code"] } }]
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

# 1. Revision A: install, read by rule, export. The proof that the family holds the finding: the atlas is removed, the
# records store is rebuilt from the family alone, and the bundle shows A's finding in the maintainer's voice.
write_source "$LINE_A" a1
ceek install install "$T/recipe.toml" --index-only --embed-model "$EMBED" --embed-base-url "$EMBED_URL"
mkdir -p "$T/data/enrichment/$ID" && : > "$T/data/enrichment/$ID/answers.jsonl"
read_graph a
rm -rf "$T/data/indexes/$ID/atlas"
ceek restore-a ontology restore "$ID"
bundle a
item=$(jq -c --arg q "$LINE_A" '[.items[] | select(.quote == $q)] | if length == 1 then .[0] else empty end' "$T/bundle-a.json")
[ -n "$item" ] || fail "step 1: the restored bundle holds no single finding quoting revision A's line"
[ "$(printf '%s\n' "$item" | jq -r .voice)" = "Ada Maintainer" ] || fail "step 1: the finding is not in the maintainer's voice"
NAME_A=$(code_text_name)

# 2. The finding is pinned when it is produced: the evidence document, its record and its text, with the quote's
# range in code points on the canonical text.
pin=$(printf '%s\n' "$item" | jq -c '.pin // empty')
[ -n "$pin" ] || fail "step 2: the finding carries no pin to the source it was read from"
[ "$(printf '%s\n' "$pin" | jq -r .document)" = "$CODE_ID" ] || fail "step 2: the pin names $(printf '%s\n' "$pin" | jq -r .document), not $CODE_ID"
[ "$(printf '%s\n' "$pin" | jq -r .text_sha256)" = "$NAME_A" ] || fail "step 2: the pin's text is not revision A's ($NAME_A)"
[ "$(printf '%s\n' "$pin" | jq -r '.record_sha256 | length')" = 64 ] || fail "step 2: the pin carries no record digest"
SNAP_A=$(jq -r '.source_snapshot // empty' "$T/bundle-a.json")
[ -n "$SNAP_A" ] || fail "step 2: the bundle names no source snapshot"

# 3. Revision B and the native refresh, then the graph again.
write_source "$LINE_B" b2
ceek refresh refresh "$ID" --embed-model "$EMBED" --embed-base-url "$EMBED_URL"
read_graph b --force
bundle b

# 4. B's finding is current; A's is history, apart, from the family archived under the pre-refresh snapshot.
NAME_B=$(code_text_name)
SNAP_B=$(jq -r '.source_snapshot // empty' "$T/bundle-b.json")
[ -n "$SNAP_B" ] && [ "$SNAP_B" != "$SNAP_A" ] || fail "step 4: the source snapshot did not change with the revision"
cur=$(jq -c --arg q "$LINE_B" '[.items[] | select(.quote == $q)] | if length == 1 then .[0] else empty end' "$T/bundle-b.json")
[ -n "$cur" ] || fail "step 4: no current finding quotes revision B's line"
[ "$(printf '%s\n' "$cur" | jq -r .pin.text_sha256)" = "$NAME_B" ] || fail "step 4: the current finding is not pinned to revision B"
[ "$(printf '%s\n' "$cur" | jq -r .pin_status)" = current ] || fail "step 4: the current finding's pin is not its source's current record"
[ -z "$(jq -c --arg q "$LINE_A" '.items[] | select(.quote == $q)' "$T/bundle-b.json")" ] ||
  fail "step 4: revision A's finding is listed as current"
hist=$(jq -c --arg q "$LINE_A" '[.history[]? | select(.quote == $q)] | if length == 1 then .[0] else empty end' "$T/bundle-b.json")
[ -n "$hist" ] || fail "step 4: no single historical finding quotes revision A's line"
[ "$(printf '%s\n' "$hist" | jq -r .status)" = "needs review for current use" ] || fail "step 4: A's finding is not marked for review"
[ "$(printf '%s\n' "$hist" | jq -r .snapshot)" = "$SNAP_A" ] || fail "step 4: A's finding is not from the pre-refresh snapshot"
[ "$(printf '%s\n' "$hist" | jq -r .pin.text_sha256)" = "$NAME_A" ] || fail "step 4: A's finding is not pinned to revision A"
[ "$(printf '%s\n' "$hist" | jq -r .voice)" = "Ada Maintainer" ] || fail "step 4: A's finding lost its voice"

# 5. A fresh process opens A's historical citation: the exact quote, held as revision a1.
printf '%s\n' "$hist" | jq -c '.pin' > "$T/citation.json"
serve_start after
s=$(jq -r .start "$T/citation.json"); e=$(jq -r .end "$T/citation.json")
code=$(curl -s -o "$T/text-a.json" -w '%{http_code}' -H 'X-Principal: owner' \
  "http://127.0.0.1:$port/oicp/v1/text/$NAME_A?start=$s&end=$e&corpus=$ID")
[ "$code" = 200 ] || fail "step 5: A's citation did not open: $code $(cat "$T/text-a.json")"
[ "$(jq -r .text "$T/text-a.json")" = "$LINE_A" ] || fail "step 5: A's citation opens to $(jq -c .text "$T/text-a.json")"
[ "$(jq -r .document.metadata.revision "$T/text-a.json")" = a1 ] || fail "step 5: A's citation is not held as revision a1"
serve_stop

echo "findings: passed (A's finding from snapshot $SNAP_A is history after the refresh; B's is current)"
