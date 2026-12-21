#!/usr/bin/env bash
# first-run.sh <ceek binary> : the first step of a new machine, followed as
# printed. Runs the program in an empty home, writes the models file where
# its guide says to, and checks that the guide then reads that file. No model
# server is needed: the file is what is checked. build.yml runs it on each
# release binary, on Linux, macOS and Windows.
#
# Seen failing on the v0.1.0 release (2026-12-20), whose guide named
# ~/.config/ceek/models.toml while the program read ~/.config/ceek-enrich/.
set -euo pipefail
bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
fail() { echo "first-run: $1" >&2; exit 1; }

# The program as a new user has it: a home folder and nothing else set. On
# Windows that is USERPROFILE, and there is no HOME.
drop=(-u XDG_CONFIG_HOME -u CEEK_MODELS -u SVRNMESH_DATA_DIR)
at=(HOME="$home")
if [ "${OS:-}" = Windows_NT ]; then
  drop+=(-u HOME)
  at=(USERPROFILE="$(cygpath -w "$home")")
fi
ceek() { env "${drop[@]}" "${at[@]}" SOVEREIGN_DATA_DIR="$home/data" "$bin" "$@"; }

named=$(ceek | sed -n 's/^ *There is no models file yet\. Write \(.*\) with the models you use.*/\1/p')
[ -n "$named" ] || fail "the guide names no models file to write"
file=${named//\\//} # a Windows path, for this shell
case $file in
  */ceek/models.toml) ;;
  *) fail "the guide names no place for the models file: $named" ;;
esac
mkdir -p "$(dirname "$file")"
printf '[embed]\nmodel = "e"\nbase_url = "http://127.0.0.1:9"\n' > "$file"
guide=$(ceek guide)
grep -qF "The models file is $named:" <<< "$guide" \
  || fail "the guide said to write $named, and does not read it"
if grep -n 'ceek-enrich' <<< "$guide"$'\n'"$(ceek --help)"; then
  fail "it names a program the release does not hold"
fi
echo "first-run: the guide's models file is the one read ($named)"
