# The mail game

The whole real problem at once: a person hands ceek their whole mailbox and asks the questions a
knowledge worker asks of their own archive, in their own words ("what did I promise Karen?"),
through a chat model. Everything between runs end to end (install with no model reading, the door's
gather tools, the model's reading, `check`), and one tally says where answers fall short, by question
kind and by mailbox. It is rerun as fixes land, the way redline's finale was.

- **Mailboxes:** three whole Enron mailboxes of unlike owners, every folder (calendar, deleted,
  tasks, duplicated Outlook folders), from the CMU 2015-05-07 release: causholli-m (junior analyst,
  943 files), kitchen-l (senior executive, 5,546), lokay-m (pipeline account rep, 5,568).
- **Questions:** `kinds.tsv` lists twelve kinds. Each mailbox has instances of every kind, asked in
  the first person as its owner would. `keys/<mailbox>/questions.tsv` holds them (record, kind, question).
- **Keys:** written before any run, from the raw mail files alone (grep, sed; no ceek tool, no
  model), by a reader who records for each question what a right answer must name, the traps, and
  the files it rests on (`keys/<mailbox>/qN.md`).
- **Arms:** Qwen4-35B-A3B on this machine (free), then a frontier chat client over MCP.
- **Score:** per question right / partial / wrong / never finished, against the key's must-name items and
  traps; per kind and per mailbox; with calls, minutes and `check` faults.

## How to play

1. `install.sh <data root>`: the three mailboxes, index only, each record named for its owner (the
   door shows the name, so "me" in a question has someone to be).
2. Serve the door over that root (`ceek-enrich mcp --listen 127.0.0.1:28898`, `SOVEREIGN_DATA_DIR`
   set to it).
3. `play.sh <tag> <mailbox:question ...>`: one model slot per invocation; run two side by side for
   two slots. Each question has `BUDGET` seconds (1500); exit 124 in `runs/<tag>/played.tsv` is a
   question that ran out of time.
4. Judge each answer against its key (by meaning, not by quote), one line per question in
   `runs/<tag>/scores.tsv`: mailbox, question, right/partial/wrong, a note naming what was missed.
5. `tally.sh <tag>`: per question, per kind, per mailbox.
