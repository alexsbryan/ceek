#!/bin/bash
# The 16 QUIC holdout questions in order, cold and with the notebook, on the
# record with transcripts (fa195e3c), doors on ceek-enrich-e9577ed6.
cd "$(dirname "$0")/.."
export BOX=quic ASKER="the person asking, who works from this working group's whole public record (mailing list, minutes, meeting chat and session recording transcripts)" CONV_FIELDS="quic-notes=meeting" DOOR=http://127.0.0.1:28903/mcp SEARCH_DOOR=http://127.0.0.1:28902/mcp
ORDER=$(tr '\n' ' ' < ../quic/desk/holdout.txt)
MEMORY=0 bash desk/learn.sh hc1 $ORDER > runs/hc1.arm.log 2>&1 &
MEMORY=1 bash desk/learn.sh hl1 $ORDER > runs/hl1.arm.log 2>&1 &
wait
echo "holdout arms done"
