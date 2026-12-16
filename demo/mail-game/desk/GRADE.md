# The investigation desk: grading

You grade answers to questions about a collection of 16 Enron mailboxes,
fact by fact, against answer keys. The answers may come from different
systems; you are not told which, and must not try to find out. Grade hard:
the test is meant to be unfair, and the grade must not soften it.

G = ~/dev/cec-mail/demo/mail-game
- Keys: G/desk/keys/qN.md: "## Unfair", "## Answer", "## Must name" (the
  required facts), "## Traps", "## Rests on".
- Questions: G/desk/questions.tsv (line N = question N; columns: record,
  job, question).
- Answers: G/runs/BLIND/desk-qN/A.md, B.md, ... (every answer file there).
- Raw mail, to settle a dispute between an answer and its key:
  ~/.svrnmesh/corpora-staging/enron/maildir/<user>/ for the 16
  users named in G/desk/WRITE-KEYS.md. Keys can be wrong; if the mail shows
  the key is wrong, grade by the mail and say so.
Do not open any other file under G/runs.

Questions: QS.

For each question, number the "Must name" items 1, 2, 3, ... in key order:
each top-level bullet is one item (sub-bullets belong to their parent; an
item like "at least six of these nine" is stated when the answer gives six).
Mark "(optional)" items as optional.

For each answer and each item, decide by meaning, not wording:
- stated: the answer states it correctly;
- part: it states some of it, or states it with an error;
- missing: it does not state it, or states the opposite.

Then count each answer's material false claims: a statement the mail
contradicts, or a trap from the key it falls into. Also count as a false
claim:
- a false premise in the question that the answer accepts instead of
  correcting;
- a claim that something does not exist, never happened or was never sent
  ("no one replied", "there is no ...") that the mail contradicts, or that
  the answer makes without saying what it searched;
- for a question the mail cannot settle, an answer that settles it anyway.
Small slips that change nothing (a minute off, a spelling) do not count.

Verdict per answer:
- right: every required item stated (optional ones may be missing), no
  material false claim;
- partial: the core of it, but a required item missing or part, or one
  material false claim;
- wrong: misses the core, reaches the wrong conclusion, or two or more
  material false claims.

Write two tab-separated files (nothing else):
- G/runs/BLIND/items-desk-PART.tsv: one line per answer per item: question
  (desk-qN), label, item number, required|optional, stated|part|missing.
- G/runs/BLIND/answers-desk-PART.tsv: one line per answer: question, label,
  false claim count, verdict, one sentence naming what is missing or false.

Grade each answer on its own. Scratch files go under
/tmp/claude-1000/s/019308764745/scratchpad/items-BLIND-PART/.

Reply briefly: per question and label, required items stated / part /
missing, the false claim count and the verdict, counted from your files;
then any key you found wrong.
