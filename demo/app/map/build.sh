#!/bin/bash
# build.sh [test|build|clippy] : ceek-enrich in the toolbox, this worktree's
# own target dir, at low OOM priority and 12 jobs (shared machine).
set -u
W=$HOME/dev/cec-mail
what=${1:-test}
case $what in
  test) cmd="cargo test -p ceek-enrich --bin ceek-enrich ${2:-map::}" ;;
  build) cmd="cargo build -p ceek-enrich" ;;
  clippy) cmd="cargo clippy -p ceek-enrich --all-targets" ;;
  *) echo "usage: build.sh [test|build|clippy]" >&2; exit 2 ;;
esac
# The page's script must parse: a syntax error blanks the whole map, and no Rust test sees it.
JS=$(mktemp --suffix .js); sed -n '/^<script>$/,/^<\/script>/p' "$W/crates/ceek-enrich/src/map.html" | sed '1d;$d' > "$JS"
node --check "$JS" || { echo "map.html: the script does not parse" >&2; rm -f "$JS"; exit 1; }
rm -f "$JS"
exec toolbox run -c sovereign-vulkan bash -c "cd $W && export CARGO_BUILD_JOBS=12 CARGO_TARGET_DIR=$W/target && choom -n 1000 -- $cmd"
