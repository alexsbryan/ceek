#!/bin/sh
# Replace the layers that ship inside the program for wessex-hoard-read
# (crates/corpus-engine-recipes/wessex-hoard-read/layers/, docs/OPEN_LAYERS.md
# section 9) with a publish of the read a data root holds, and pin them.
#
#   scripts/republish-shipped-read.sh <data-root> [<ceek-enrich binary>]
#
# <data-root> is the folder the read was installed into (SOVEREIGN_DATA_DIR
# of `ceek-enrich install <the recipe without its [prebuilt] block>`). The
# binary defaults to target/debug/ceek-enrich; build it first, from the
# commit the layers are to ship with. No model is called.
#
# It writes layers/ and the recipe's manifest_sha256, and prints the files it
# shipped. Left to a person, because no program can know them: the recipe
# header's account of who read the record, when and with what counts, the
# same in `READS` (crates/corpus-engine-recipes/src/lib.rs), whose `layers`
# must list exactly the files printed, and the size in docs/OPEN_LAYERS.md.
# `cargo test -p corpus-engine-recipes` and `cargo test -p corpus-engine
# --test main shipped_read` fail until those agree.
set -eu

ID=wessex-hoard-read
REPO=$(cd "$(dirname "$0")/.." && pwd)
DATA=${1:?usage: scripts/republish-shipped-read.sh <data-root> [<ceek-enrich binary>]}
BIN=${2:-$REPO/target/debug/ceek-enrich}
SHIPPED=$REPO/crates/corpus-engine-recipes/$ID
[ -d "$DATA/indexes/$ID" ] || { echo "no record $ID under $DATA/indexes" >&2; exit 1; }
[ -x "$BIN" ] || { echo "no binary at $BIN" >&2; exit 1; }

WORK=$(mktemp -d)
OUT=$WORK/published
SOVEREIGN_DATA_DIR=$DATA SVRNMESH_DATA_DIR=$DATA "$BIN" publish "$ID" --out "$OUT" --no-snapshot

# Only the manifest and the files it lists ship: the folder's card and
# recipe do not.
NEW=$WORK/layers
mkdir "$NEW"
cp "$OUT/cec-manifest.json" "$NEW/cec-manifest.json"
sed -n 's/^ *"path": "\(.*\)",*$/\1/p' "$OUT/cec-manifest.json" | while read -r file; do
    mkdir -p "$NEW/$(dirname "$file")"
    cp "$OUT/$file" "$NEW/$file"
done
OLD=$WORK/layers.replaced
mv "$SHIPPED/layers" "$OLD"
mv "$NEW" "$SHIPPED/layers"

PIN=$(shasum -a 256 "$OUT/cec-manifest.json" | cut -d' ' -f1)
sed -i.bak "s/^manifest_sha256 = \".*\"\$/manifest_sha256 = \"$PIN\"/" "$SHIPPED/recipe.toml"
rm "$SHIPPED/recipe.toml.bak"

echo
echo "shipped, pinned as $PIN:"
(cd "$SHIPPED/layers" && find . -type f | sort | sed 's/^\.\//  /')
echo "bytes in all: $(cd "$SHIPPED/layers" && find . -type f -exec cat {} + | wc -c | tr -d ' ')"
echo "the layers replaced are in $OLD"
