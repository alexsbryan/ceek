#!/usr/bin/env bash
# update.sh : bring quic-mail up to its source as it is now. Only new,
# changed or gone messages are read and embedded; what the record held
# before is kept as history. The update ends by naming each checked answer
# that cites a message the record no longer holds as it was: those answers
# are flagged, on the map too, until they are checked again.
# Run fetch.sh first to pull the list's new mail (the door can keep running;
# the map shows the new messages arrive).
set -u
. "$(dirname "$0")/env.sh"
"$CEEK" update "$HERE/quic-mail.recipe.toml" --param path="$SRC/mail" < /dev/null
