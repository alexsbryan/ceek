#!/bin/sh
# revisions: a citation to revision A of a source still opens, byte for byte, after its corpus is refreshed to
# revision B; current reads give B. This is the first increment of version-pinned citations: the design is steps 1-5,
# passed by oc-eaagai on 2026-11-22. The review status of a finding that rests on A is the next increment.
#
# The native path. The citation is issued by POST /oicp/v1/align and reopened by
# GET /oicp/v1/text/{text_sha256}?start=&end=&corpus=. The refresh is `ceek-enrich refresh`. The current document is
# `ceek-enrich records`, the documents build's row per current document. Every step is its own process: each read
# starts its own ceek-serve on a private loopback port and stops it, so no in-process cache answers.
#
# No model is called. The builds are full builds, and their embeddings come from `cargo xtask embed-double`, a
# loopback stand-in that gives every input the same unit vector (oc-eaagai's ruling: the double supplies embeddings
# only). The model service the servers name is a dead port. Align is document-scoped (OICP v0.8 §2.22), so no vector
# decides which span is exercised. The demo names a text by the sha256 of its canonical text (the content as
# written: no <think> block), and the engine either aligns in the text it holds under that name, returning its own
# record, or names it unavailable.
set -u
here=$(cd "$(dirname "$0")/.." && pwd)

T=$(mktemp -d "${TMPDIR:-/tmp}/cec-revisions.XXXXXX")
serve_pid=""; double_pid=""
cleanup() {
  [ -n "$serve_pid" ] && kill "$serve_pid" 2>/dev/null
  [ -n "$double_pid" ] && kill "$double_pid" 2>/dev/null
  [ -n "${KEEP:-}" ] && echo "kept $T" || rm -rf "$T"
}
trap cleanup EXIT INT TERM
(cd "$here" && cargo build -q -p ceek-enrich -p ceek-serve -p xtask) > "$T/build.log" 2>&1 ||
  { echo "revisions: could not build the binaries"; tail -20 "$T/build.log"; exit 1; }
# The binaries driven are the ones that build made: cargo names its own target directory, which is target/ here
# unless CARGO_TARGET_DIR or a cargo config moves it. A fixed $here/target/debug ran whatever an earlier build had
# left there.
bin=$(cd "$here" && cargo metadata --format-version 1 --no-deps 2>> "$T/build.log" | jq -r '.target_directory // empty')/debug
for b in ceek-enrich ceek-serve xtask; do
  [ -x "$bin/$b" ] || { echo "revisions: the build left no $b in $bin"; tail -5 "$T/build.log"; exit 1; }
done
export SOVEREIGN_DATA_DIR="$T/data" SOVEREIGN_DAEMON_URL=http://127.0.0.1:9 NO_COLOR=1 RUST_LOG=warn
unset SVRNMESH_DATA_DIR SVRNMESH_DAEMON_URL SOVEREIGN_CLIENT_TOKEN CEEK_SERVE_BIND
ID=demo-revisions
EMBED=qwen3-embedding-0.6b

fail() {
  echo "revisions: FAILED: $*"
  for f in "$T"/*.log "$T"/*.json; do
    case $f in */build.log) continue ;; esac
    [ -f "$f" ] && { echo "--- $(basename "$f")"; head -c 1500 "$f"; echo; }
  done
  exit 1
}

# The two revisions of one source: an issue, unchanged, and one code document whose cited line differs. The code
# document keeps its id across revisions; its metadata names repository, path and revision.
issue='{"id":"example/server#1","title":"Slow uploads fail after five seconds","content":"Uploads over a slow link fail after five seconds: the connection timeout is hardcoded in src/server.c.","kind":"issue","repository":"example/server","number":1}'
code_doc() { printf '{"id":"example/server:src/server.c","title":"src/server.c","content":"int serve(void) {\\n    %s\\n    return listen_with(timeout);\\n}","kind":"code","repository":"example/server","path":"src/server.c","revision":"%s"}\n' "$1" "$2"; }
LINE_A='int timeout = 5;'
LINE_B='int timeout = timeout_read;'
write_source() { { echo "$issue"; code_doc "$1" "$2"; } > "$T/source.jsonl"; }
# sha256sum is GNU coreutils'; a Mac without it has shasum, whose output has the same form. With neither, say so
# here, before a text is named by an empty hash.
if command -v sha256sum > /dev/null 2>&1; then sha256() { sha256sum "$@"; }
elif command -v shasum > /dev/null 2>&1; then sha256() { shasum -a 256 "$@"; }
else echo "revisions: no sha256sum or shasum to name a text by"; exit 1; fi
code_text_name() { tail -1 "$T/source.jsonl" | jq -j .content | sha256 | cut -d' ' -f1; }

cat > "$T/recipe.toml" <<EOF
[corpus]
id = "$ID"
name = "revisions demo"
description = "Two revisions of one source file and an issue that names it (demo/revisions.sh)."
license = ""
mesh_sharing = false
query_sharing = false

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

[[records.column]]
name = "kind"
from = "kind"
type = "string"

[[records.column]]
name = "path"
from = "path"
type = "string"

[[records.column]]
name = "revision"
from = "revision"
type = "string"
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
post_align() { # $1 quote, $2 text name to scope to, $3 output file
  jq -n --arg q "$1" --arg c "$ID" --arg d "$2" '{quote: $q, corpora: [$c], documents: [$d], limit: 5}' |
    curl -s -o "$3" -w '%{http_code}' -H 'X-Principal: owner' -H 'content-type: application/json' \
      --data-binary @- "http://127.0.0.1:$port/oicp/v1/align"
}
get_text() { # $1 citation file, $2 output file
  sha=$(jq -r '.document.text_sha256' "$1"); s=$(jq -r '.start' "$1"); e=$(jq -r '.end' "$1")
  curl -s -o "$2" -w '%{http_code}' -H 'X-Principal: owner' \
    "http://127.0.0.1:$port/oicp/v1/text/$sha?start=$s&end=$e&corpus=$ID"
}
exact_alignment() { # $1 align reply, $2 quote: the first alignment with no difference whose span is the quote
  jq -c --arg q "$2" '[.alignments[]? | select((.differences | length) == 0 and .span.exact == $q)][0].span // empty' "$1"
}
current_revision() { # the current code document's revision, as the documents build recorded it
  "$bin/ceek-enrich" records "$ID" --where kind=code --json > "$T/records-$1.json" 2> "$T/records-$1.log" ||
    fail "records ($1) exited $?"
  jq -r '[.[] | .revision] | if length == 1 then .[0] else "rows: \(length)" end' "$T/records-$1.json"
}

"$bin/xtask" embed-double 1024 > "$T/double.out" 2> "$T/double.log" &
double_pid=$!
for _ in $(seq 100); do grep -q '^listening ' "$T/double.out" 2>/dev/null && break; sleep 0.1; done
EMBED_URL="http://$(sed -n 's/^listening //p' "$T/double.out")"
[ "$EMBED_URL" != "http://" ] || fail "the embed double did not start"

# 1. Install revision A.
write_source "$LINE_A" a1
"$bin/ceek-enrich" install "$T/recipe.toml" --embed-model "$EMBED" --embed-base-url "$EMBED_URL" > "$T/install.log" 2>&1 ||
  fail "step 1: install exited $?"
[ "$(current_revision a)" = a1 ] || fail "step 1: the current code document is not revision a1"
NAME_A=$(code_text_name)

# 2. Issue the citation and save the Span whole; it is never edited after. Then reopen it on the same build.
serve_start a
code=$(post_align "$LINE_A" "$NAME_A" "$T/align-a.json"); [ "$code" = 200 ] || fail "step 2: align returned $code"
exact_alignment "$T/align-a.json" "$LINE_A" > "$T/citation.json"
[ -s "$T/citation.json" ] || fail "step 2: no exact alignment of revision A's line"
SHA_A=$(jq -r '.document.text_sha256' "$T/citation.json")
[ "$SHA_A" = "$NAME_A" ] || fail "step 2: the engine named the text $SHA_A, not $NAME_A"
code=$(get_text "$T/citation.json" "$T/text-before.json"); [ "$code" = 200 ] || fail "step 2: pre-refresh text read returned $code"
[ "$(jq -r .text "$T/text-before.json")" = "$(jq -r .exact "$T/citation.json")" ] || fail "step 2: pre-refresh text differs from the citation"
serve_stop

# 3. Revision B, and the native refresh.
write_source "$LINE_B" b2
"$bin/ceek-enrich" refresh "$ID" --embed-model "$EMBED" --embed-base-url "$EMBED_URL" > "$T/refresh.log" 2>&1 ||
  fail "step 3: refresh exited $?"
NAME_B=$(code_text_name)

# 4. A fresh process reopens the saved citation: revision A's exact span, under its original source and revision.
serve_start after
code=$(get_text "$T/citation.json" "$T/text-after.json")
[ "$code" = 200 ] || fail "step 4: the citation to revision A ($SHA_A) did not reopen after refresh: $code $(cat "$T/text-after.json")"
[ "$(jq -r .text "$T/text-after.json")" = "$(jq -r .exact "$T/citation.json")" ] || fail "step 4: the reopened text differs from the citation"
for f in '.start' '.end' '.document.text_sha256' '.document.source.id' '.document.metadata.revision' '.document.metadata.path'; do
  [ "$(jq -c "$f" "$T/text-after.json")" = "$(jq -c "$f" "$T/citation.json")" ] ||
    fail "step 4: the reopened $f is $(jq -c "$f" "$T/text-after.json"), the citation's $(jq -c "$f" "$T/citation.json")"
done
[ "$(jq -r '.document.metadata.revision' "$T/text-after.json")" = a1 ] || fail "step 4: the reopened text is not held as revision a1"

# 5. Current reads give B. The documents build's current row is revision b2 (the engine's selection, not a hash the
# demo computed); B's line aligns exactly in that text, which the engine holds as revision b2; A's line does not align
# exactly in current text (a fuzzy alignment to B is not a failure).
serve_stop
[ "$(current_revision b)" = b2 ] || fail "step 5: the current code document is not revision b2"
serve_start current
code=$(post_align "$LINE_B" "$NAME_B" "$T/align-b.json"); [ "$code" = 200 ] || fail "step 5: align returned $code"
cur=$(exact_alignment "$T/align-b.json" "$LINE_B"); [ -n "$cur" ] || fail "step 5: no exact alignment of revision B's line"
SHA_B=$(printf '%s\n' "$cur" | jq -r '.document.text_sha256')
[ "$SHA_B" != "$SHA_A" ] || fail "step 5: the current text is still revision A's"
[ "$(printf '%s\n' "$cur" | jq -r '.document.metadata.revision')" = b2 ] || fail "step 5: the engine does not hold the current text as revision b2"
code=$(post_align "$LINE_A" "$NAME_B" "$T/align-a-now.json"); [ "$code" = 200 ] || fail "step 5: align returned $code"
[ -z "$(exact_alignment "$T/align-a-now.json" "$LINE_A")" ] || fail "step 5: revision A's line aligns exactly in current text"
serve_stop

echo "revisions: passed (A $SHA_A reopens after the refresh to B $SHA_B)"
