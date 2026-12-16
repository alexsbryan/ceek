#!/bin/bash
# The learning test on the question chains: cold and notebook arms, the 12
# questions in chain order, the notebook arm taking each chain's correction.
cd "$(dirname "$0")/.."
export BOX=quicchain ASKER="the person asking, who works from this working group's whole public record (mailing list, minutes and meeting chat)" CONV_FIELDS="quic-notes=meeting" DOOR=http://127.0.0.1:28903/mcp SEARCH_DOOR=http://127.0.0.1:28902/mcp
ORDER="1 2 3 4 5 6 7 8 9 10 11 12"
MEMORY=0 bash desk/learn.sh cc1 $ORDER > runs/cc1.arm.log 2>&1 &
MEMORY=1 CORRECTIONS=$PWD/keys/quicchain/corrections.tsv bash desk/learn.sh lc1 $ORDER > runs/lc1.arm.log 2>&1 &
wait
echo "chain arms done"
