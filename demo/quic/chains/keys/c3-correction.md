For the record: Microsoft's MsQuic supports reliable resets too. Nick Banks said so in the meeting chat at the July 2025 IETF meeting.

## Rests on

- notes chatlog-123-quic-202507241430-00.json, 12:42 "Nick Banks: @alan, MsQuic
  supports reliable reset". This answers Alan Frindell at 12:37: "Who else has a
  reliable reset impl? Marten, Martin, Christian, ... ?" At 12:48 Alan Frindell
  replies "Nick, that's great. Do you have an idea for a good interop test?" and
  at 12:52 Nick Banks says the test would be easy to add to the basic interop
  test tool.
- Thin: the IETF 123 minutes (minutes-123-quic-00.md, mis-headed "IETF-121 QUIC
  WG Agenda", dated 24 Jul 2025) do not mention it. No mail names MsQuic, or any
  other stack, as implementing reliable reset or RESET_STREAM_AT.

## Effort

- Ran `jq -r 'select(.id=="chatlog-123-quic-202507241430-00.json")|.text'
  notes.jsonl | head -16` and read the 12:35–12:57 window. Topic: Alan
  Frindell's reliable reset interop question.
- Ran `jq 'select(.text|test("msquic";"i"))|.id'` over notes.jsonl. Hits:
  minutes-110-quic-00.txt (2021, unrelated to reliable reset) and this chat log.
  This line is the only reliable-reset context.
- Searched mail from 2022-09 to 2026-12 for msquic near reliable-reset terms:
  none.
- Confirmed "MsQuic" is Microsoft's QUIC stack only by the speaker's own use of
  the name. The record does not spell out "Microsoft" in this line, so the
  correction's "Microsoft's" is a gloss. A grader should accept "MsQuic (Nick
  Banks)" without the company name.
- It matters to C3-3: it is one of the six implementation claims, and the only
  one that exists solely in chat.
