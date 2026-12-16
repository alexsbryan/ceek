For the record: at the Kista interim the group didn't adopt any handshake-done signal. All it concluded was that you shouldn't discard keys earlier than 3 RTO after the handshake is complete unless you have a signal that the other side has the keys, and Martin Duke was supposed to write up examples of such signals.

## Rests on

- notes minutes-interim-2018-quic-02-201806060900-00.txt, section "#### HANDSHAKE_DONE" under
  "Topic III: Stream 0 Design Team (Ian Swett)": "Conclusion: You should not discard keys
  earlier than 3RTO after the handshake is complete unless you have a signal that the other
  side has the keys. Martin Duke to write examples of signals."

## Effort

- Read the Kista minutes text (`jq -r 'select(.id=="minutes-interim-2018-quic-02-201806060900-00.txt")|.text'`).
  The HANDSHAKE_DONE item is one two-sentence paragraph among the design team's separable issues.
- Checked that it is thin. `grep -i "3 \?RTO\|examples of signals"` over 2018 mail finds no echo:
  the only 3RTO hits are December 2018 discussion of Initial keys, unrelated. Martin Duke's
  list messages from June to December 2018 are two, both on QUIC-LB. No other note repeats it
  (the 3RTO hit in minutes-interim-2018-quic-03 is about remembering retired CIDs). The
  conclusion lives in this one minutes line.
- Checked that it matters to C1-3: it is the part of the 2018 stream 0 outcome that did not
  hold. ekr opened #1544 "Document when you can delete keys" the following month, it was
  argued at IETF 102, and it fed the 2019 discard-keys work and the 2020 HANDSHAKE_DONE frame.
  C1-3's wording names neither Kista, timers nor Martin Duke.
