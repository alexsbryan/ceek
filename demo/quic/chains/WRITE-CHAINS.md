# The QUIC chains: writing a chain of questions and their keys

You write one CHAIN: three questions a working person asks one after
another about one matter in a working group's record, the way a real
user keeps digging, plus one CORRECTION that user gives along the way.
A question-answering system that learns as it is used will be tested on
the chain; you will never see it, and must not look at it (nothing under
demo/quic/runs, demo/mail-game, no ceek door, no ceek-enrich, nothing
under ~/dev/cec-hitl/quic-data).

Read ~/dev/cec-mail/demo/quic/desk/WRITE-KEYS.md first: the
collection, the unfair features, how to work and the key file's form all
hold here, with the changes below. The notes file may also hold documents
of kind "transcript" (machine transcripts of session recordings); use them
if they are there, never rely on them alone for a key item.

## The chain

- Q1 opens the matter: what happened, who, when.
- Q2 digs into a part of it that Q1's answer brings up (a turn, an
  objection, a later consequence, a person's role).
- Q3 needs facts from both Q1's and Q2's answers to be answered well (a
  comparison, a "so was X ever resolved", a judgment across them).

Each question must stand on its own words: name the matter so a reader with
no earlier answers could still answer it from the record. A later question
must still be HARD alone: the help an earlier answer gives is the names,
places and documents it found, not words in the question.

The CORRECTION is something the user says after Q1, before Q2: a true,
checked fact the record holds only thinly (one minutes line, a quoted
passage, a chat line), phrased as a user would type it ("For the record:
..."). It must matter to Q3: Q3's Must name includes it. It must not be
guessable from Q3's wording.

## Your matter

Given in your task: the JOB and an AREA. Pick a matter in the area with
depth (several people, months, mail and notes). Avoid the matters of the
questions already written: ~/dev/cec-mail/demo/quic/desk/questions.tsv
(read it; do not read anything else under desk/keys).

## Files

For your chain number C, write under demo/quic/chains/:

- keys/c<C>-1.md, keys/c<C>-2.md, keys/c<C>-3.md: one key each, in
  WRITE-KEYS.md's form (title line "# C<C>-<k> (<job>). <question>").
- keys/c<C>-correction.md: the correction as the user types it, then
  "## Rests on" (its sources) and "## Effort" (how you checked it).
- questions-<C>.tsv: three lines, tab-separated: quic-mail,quic-notes, <job>,
  <question>; in chain order.

Write nothing else outside /tmp/claude-1000/s/019308764745/scratchpad
(scratch under chain-<C>/ there).

Reply briefly: the matter, the three questions, the correction, and anything
you are less than sure of in the keys.
