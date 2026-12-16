#!/bin/bash
# Install the game's mailboxes, index only (no model reads), each as its own record
# mail-<owner> from the work-mail recipe, into one data root. Each record is named
# for its owner, as a person installing their own mail would name it: the door
# shows the name, and it is who "me" and "I" are in that mailbox's questions.
#   usage: install.sh <data root> [mailbox ...]   (default: causholli-m kitchen-l lokay-m)
set -u
D=${1:?data root}; shift
BOXES=${*:-causholli-m kitchen-l lokay-m}
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=${BIN:-$HERE/../../target/debug/ceek-enrich}
M=${MAILDIR:-$HOME/.svrnmesh/corpora-staging/enron/maildir}
RECIPE=${RECIPE:-$HOME/dev/cec-hitl/work-recipe/work-mail.recipe.toml}
MODELS=${CEEK_MODELS:-$HOME/dev/cec-hitl/work-recipe/models.toml}
# The owner as their own sent mail writes them (From: and X-From: of sent_items).
owner() {
  case $1 in
    causholli-m) echo "Monika Causholli's mailbox (monika.causholli@enron.com, written Causholli, Monika)" ;;
    kitchen-l) echo "Louise Kitchen's mailbox (louise.kitchen@enron.com, written Kitchen, Louise)" ;;
    lokay-m) echo "Michelle Lokay's mailbox (michelle.lokay@enron.com, written Lokay, Michelle)" ;;
    ward-k) echo "Kim Ward's mailbox (kim.ward@enron.com, written Ward, Kim S (Houston))" ;;
    *) echo "" ;;
  esac
}
mkdir -p "$D/game-recipes" "$D/logs"
for box in $BOXES; do
  id=mail-${box%-*}
  [ -d "$M/$box" ] || { echo "$box: no mailbox at $M/$box"; continue; }
  name=$(owner "$box")
  [ -n "$name" ] || { echo "$box: no owner named in install.sh; not installed"; continue; }
  sed -e "s/^id = \"work-mail\"/id = \"$id\"/" -e "s/^name = \"Work mail (your own mailbox)\"/name = \"$name\"/" \
    "$RECIPE" > "$D/game-recipes/$id.recipe.toml"
  grep -q "^name = \"$name\"" "$D/game-recipes/$id.recipe.toml" || { echo "$id: the recipe's name line did not match; not installed"; continue; }
  t0=$(date +%s)
  toolbox run -c sovereign-vulkan env SOVEREIGN_DATA_DIR="$D" CEEK_MODELS="$MODELS" \
    "$BIN" install "$D/game-recipes/$id.recipe.toml" --param path="$M/$box" --index-only \
    < /dev/null > "$D/logs/install-$id.log" 2>&1
  echo "$id: rc=$? $(( $(date +%s) - t0 ))s"
done
