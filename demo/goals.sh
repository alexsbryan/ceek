#!/bin/sh
# goals: the ratified evidence goals have not been changed. docs/EVIDENCE_GOALS.md and docs/EVIDENCE_BARS.md must be
# byte for byte what the latest `evidence-goals-v*` tag holds, the last ratification row of docs/EVIDENCE_LEDGER.md
# must name that tag and both sha256s, and every ratification and attempt row the tag's ledger held must still be
# in the ledger. Only the operator makes an `evidence-goals-v*` tag (EVIDENCE_BARS.md section 1), so a change to a
# bar that is not the operator's fails here.
#
# No build, no model, no network: git and a sha256 tool only (sha256sum, or shasum on a Mac without it). Exit 0
# passed, 1 failed, 3 never ran (no git, no sha256 tool, or no ratification tag in this clone: a clone without tags
# cannot judge, and says so).
set -u
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here" || { echo "goals: never ran (no repository root)"; exit 3; }
git rev-parse --git-dir >/dev/null 2>&1 || { echo "goals: never ran (not a git checkout)"; exit 3; }
tag=$(git tag -l 'evidence-goals-v*' --sort=-v:refname | head -1)
[ -n "$tag" ] || { echo "goals: never ran (no evidence-goals-v* tag in this clone)"; exit 3; }
# With no tool both hashes below would be empty, and equal: the files would pass unread.
if command -v sha256sum > /dev/null 2>&1; then sha256() { sha256sum "$@"; }
elif command -v shasum > /dev/null 2>&1; then sha256() { shasum -a 256 "$@"; }
else echo "goals: never ran (no sha256sum or shasum)"; exit 3; fi

ledger=docs/EVIDENCE_LEDGER.md
bad=0
sums=""
for f in docs/EVIDENCE_GOALS.md docs/EVIDENCE_BARS.md; do
  [ -f "$f" ] || { echo "goals: $f is missing"; bad=1; continue; }
  want=$(git show "$tag:$f" 2>/dev/null | sha256 | cut -d' ' -f1)
  have=$(sha256 "$f" | cut -d' ' -f1)
  if [ "$want" != "$have" ]; then
    echo "goals: $f differs from $tag (ratified $want, here $have)"
    bad=1
  fi
  sums="$sums $have"
done

# The ledger's last ratification row names the tag and both hashes.
if [ -f "$ledger" ]; then
  row=$(grep -E '^\| [0-9]{4}-[0-9]{2}-[0-9]{2} \| `evidence-goals-v[0-9]+` \|' "$ledger" | tail -1)
  case "$row" in
    *"\`$tag\`"*) : ;;
    *) echo "goals: the ledger's last ratification row does not name $tag"; bad=1 ;;
  esac
  for h in $sums; do
    case "$row" in
      *"$h"*) : ;;
      *) echo "goals: the ledger's last ratification row does not hold $h"; bad=1 ;;
    esac
  done
  # No ratification or attempt row the tag held has been removed or rewritten.
  rows() { awk '/^## /{keep = ($0 ~ /^## (Ratifications and changes|Attempts)/)} keep && /^\| / && !/^\| ?-/'; }
  git show "$tag:$ledger" 2>/dev/null | rows > "${TMPDIR:-/tmp}/goals-rows.$$"
  while IFS= read -r line; do
    grep -qxF -- "$line" "$ledger" || { echo "goals: a ledger row from $tag is gone or changed: $line"; bad=1; }
  done < "${TMPDIR:-/tmp}/goals-rows.$$"
  rm -f "${TMPDIR:-/tmp}/goals-rows.$$"
else
  echo "goals: $ledger is missing"; bad=1
fi

[ "$bad" -eq 0 ] || exit 1
echo "goals: passed (EVIDENCE_GOALS.md and EVIDENCE_BARS.md are as ratified at $tag; the ledger holds its rows)"
