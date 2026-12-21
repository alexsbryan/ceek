#!/usr/bin/env bash
# code.sh [commit] : llama.cpp's files at one commit, and those files as one
# file of documents, $CEEK_TUTORIAL/llama/source/manual.jsonl: every Markdown
# file a `doc`, every source file a `code` document that also lists what it
# spells (its identifiers, the options, paths and programs it names).
#
# The commit is the film's, d0a6dfeb (7 April 2026), unless you name another
# by its full 40-letter id. Only that commit is fetched, from github.com with
# git and no token (LLAMA_GIT names another place to fetch from, a clone you
# already have): about 30 MB to fetch, 190 MB once checked out. The checkout
# is read, never built or run.
#
# The prep is a Rust program, prep/ (cargo builds it the first time). At the
# film's commit it writes 105 doc and 1,536 code documents, sha256
# 580b1d3a... (checked at the end).
# Needs git and cargo.
set -u
. "$(dirname "$0")/env.sh"
FILM=d0a6dfeb28a09831d904fc4d910ddb740da82834
FILM_DOCUMENTS=580b1d3ad36672a412bbb10160f07380e7cdd380b88d1a6a57138c51b2773957
commit=${1:-$FILM}
case $commit in
  *[!0-9a-f]*|'') echo "name the commit by its full id (40 letters of 0-9 and a-f), not '$commit'" >&2; exit 2 ;;
esac
[ ${#commit} = 40 ] || { echo "name the commit by its full id (40 letters), not '$commit'" >&2; exit 2; }
for t in git cargo; do command -v $t >/dev/null || { echo "needs $t" >&2; exit 2; }; done
R=$SRC/llama.cpp
from=${LLAMA_GIT:-https://github.com/ggml-org/llama.cpp}
[ -d "$R/.git" ] || git init -q "$R" || exit 1
if [ "$(git -C "$R" rev-parse -q --verify HEAD 2>/dev/null)" != "$commit" ]; then
  git -C "$R" fetch -q --depth 1 "$from" "$commit" || { echo "could not fetch $commit from $from" >&2; exit 1; }
  git -C "$R" -c advice.detachedHead=false checkout -q --detach FETCH_HEAD || exit 1
fi
cargo build --release --quiet --manifest-path "$HERE/prep/Cargo.toml" --target-dir "$T/prep-target" || exit 1
"$T/prep-target/release/llama-manual-prep" --repo "$R" --commit "$commit" --out "$SRC/manual.jsonl" || exit 1
echo "$commit" > "$SRC/manual.commit"
if [ "$commit" = "$FILM" ]; then
  got=$( (sha256sum "$SRC/manual.jsonl" 2>/dev/null || shasum -a 256 "$SRC/manual.jsonl") | cut -c1-64)
  if [ "$got" = "$FILM_DOCUMENTS" ]; then echo "the film's commit, and the documents this chapter was checked with (sha256 ${got:0:12}...)"
  else echo "sha256 ${got:0:12}..., not ${FILM_DOCUMENTS:0:12}...: these are not the documents this chapter was checked with" >&2; exit 1; fi
else
  echo "this is not the film's commit ($FILM): the rows manual.sh prints will be this commit's"
fi
echo "next: $(dirname "$0")/install.sh"
