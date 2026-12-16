#!/bin/bash
# The learning test's two arms on the QUIC tuning questions, in one order.
cd "$(dirname "$0")/.."
export BOX=quic ASKER="the person asking, who works from this working group's whole public record (mailing list, minutes and meeting chat)" CONV_FIELDS="quic-notes=meeting" DOOR=http://127.0.0.1:28903/mcp SEARCH_DOOR=http://127.0.0.1:28902/mcp
ORDER="7 8 12 14 16 18 19 20"
MEMORY=0 bash desk/learn.sh c1 $ORDER > runs/c1.arm.log 2>&1 &
MEMORY=1 bash desk/learn.sh l1 $ORDER > runs/l1.arm.log 2>&1 &
wait
echo "arms done"
