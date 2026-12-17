# env.sh : what every script of this chapter shares (sourced, not run).
#   CEEK_TUTORIAL  where the chapter keeps everything (~/ceek-tutorial)
#   CEEK           the ceek program (`ceek` on your PATH)
# The chapter's records live in their own data root, so nothing here mixes
# with records you installed before: SOVEREIGN_DATA_DIR is set to it.
T=${CEEK_TUTORIAL:-$HOME/ceek-tutorial}/congress
SRC=$T/source
export SOVEREIGN_DATA_DIR=$T/data
CEEK=${CEEK:-ceek}
HERE=$(cd "$(dirname "$0")" && pwd)
command -v "$CEEK" >/dev/null 2>&1 || {
  echo "no ceek program: put ceek on your PATH, or set CEEK=/path/to/ceek (see docs/TUTORIAL.md)" >&2
  exit 2
}
mkdir -p "$SRC" "$SOVEREIGN_DATA_DIR"
