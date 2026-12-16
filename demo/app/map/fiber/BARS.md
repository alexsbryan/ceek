# Does use grow a connective fiber the data does not show? — bars

Written 2026-12-15, before any of these ran. A bar changes only by the
operator, in this file, with the date and why.

Material: the QUIC notebook the map is served with (runs/hl1.memory.jsonl,
hl1.memory.questions.jsonl, lc3.memory.jsonl, lc3.memory.questions.jsonl,
lc6.evidence.jsonl) over the live copy (cec-hitl/quic-live), the map's own
placements (`/map.json`, `matters[].cited`), its matter rule (4 shared
documents, a fifth of the smaller question's) and its conversations (split at
the recipe's 14 silent days).

## 1. Reach — use links what the record's own structure does not

For each matter, its main conversation is the conversation (a run, after the
14-day split) holding most of its cited documents. A cited document is
*beyond structure* when it is in neither that conversation nor that
conversation's time span (first to last document): a reader browsing the
thread, or what else the list carried while it ran, would not reach it.
Meeting documents count as beyond unless dated inside the span.

- Bar: at least half the matters have at least 30% of their cited documents
  beyond structure.
- Degenerate pass: one sprawling subject spanning years would put everything
  "in the thread". Defeated by measuring against the 14-day runs, not the
  subject. Second degenerate pass: matters of one or two documents score
  0% or 100% by accident; matters with fewer than 5 cited documents are
  reported but not counted.

## 2. Convergence — later questions land in matters that already exist

Replay the notebook's questions in the order first asked (each question's
earliest `at`), building matters with the map's rule as each arrives. A
question *joins* when it meets the rule with a question already seen, else it
*opens* a matter.

- Bar: over the independent questions (quic-q*, the holdout set, written to
  stand alone), the second half asked opens fewer new matters than the first
  half. The chain questions (quicchain-q*) are reported, not counted: they
  were written in threes about one subject, so they join by design.
- Degenerate pass: a question with no cited documents cannot join and
  inflates "opens"; questions with fewer than 4 cited documents are reported
  and left out of both halves.

## 3. Staleness shows — a changed document marks the matters resting on it

Edit the text of one mail that exactly one matter cites (a one-word change
in its own words, not quoted text) in the live copy's source, run
`ceek-enrich update`, read `/map.json`.

- Bar: that matter's `not_found` rises by the number of its notes' citations
  of that document, every other matter's `not_found` is unchanged, and the
  record's document count is unchanged (the mail is replaced, not added).
- Degenerate pass: a stale-everywhere signal (every matter's count rising)
  would pass a "the matter shows it" check; the "every other matter
  unchanged" clause defeats it.
- Afterwards the edit is undone and the update run again.

## 4. Help — not run until 1 and 2 are read

The product claim (a matter makes the next nearby answer better or cheaper,
against a cold run, a size-matched placebo matter, and repeat-run noise) is
written up only if 1 passes; if use only rediscovers threads, 4 would
measure "more context helps".
