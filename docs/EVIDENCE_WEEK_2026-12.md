# The week of 2026-12-01: 95% confidence in the promises

The operator's goal (2026-12-01): "Let's get to 95% confidence in the promises in a week." The bars stay as ratified.
This document is the plan and its state, and changes as the work does. The ledger records every attempt and ruling.

## What "confidence" means here

Every promise ends the week in one of two states:

- **Passed** on the scoreboard, by its bar.
- **A measured leading indicator, logged as such.** This applies only to the two promises a week cannot pass by their own
  terms:
  - 11: owners confirm within 60 days.
  - 12: 90 days unattended.

  Their clocks start this week. A leading indicator never moves a cell.

## Decisions (the operator, 2026-12-01)

- **Grading.** Two hermetic model graders grade every promise 8 item. The operator grades a blind seeded subset, about 100 per
  corpus, as the human anchor; agreement and kappa are reported. Ratified by the operator as `evidence-goals-v4` (0d11e148, 2026-12-01); a sample smaller than
  100 is graded by the operator in full.
- **Scope.** All three corpora: llama.cpp, the court summit (6,126 cases) and SEC.
- **Spend.** "Let's not spend more than we absolutely have to." The target is about $60–120 hosted for the week. The
  coordinator asks before any single run over $20, and before the week passes $100.
- **11 and 12** count as leading indicators.

## Rules for every run

1. **Miniature first.** A sample of about 30 windows or 50 questions, unsealed, under $1, with automatic checks:
   - unjudged documents (not read or could not judge);
   - refusals, by reason;
   - lines missing required fields;
   - cost per call, projected to the full run.

   A sealed run is registered only when its miniature is clean. Rung 8 attempts 3 to 5 each spent eight hosted hours to find one
   format defect that a miniature would have shown in twenty minutes.
2. **The cheapest reader that answers the question:**
   - replay of recorded answers ($0);
   - then rules;
   - then the pair reader, one short question per named pair (llama.cpp's whole record cost $0.62);
   - then the window reader (about $34 for llama.cpp).

   Use the local reader where time allows, and effort medium unless a miniature shows high is needed.
3. **The relay cap is fixed at registration at twice the miniature's projection.** It is never raised mid-attempt except by the
   operator.
4. **Roles as in `EVIDENCE_BARS.md` section 2.** Builder, auditor and runner are separate sessions; a fresh auditor for each
   attempt.

## Workstreams

| Promise | Route this week | Cost | State, 2026-12-01 |
|---|---|---|---|
| 8 | Rung 8 slice (attempt 5 running). Then each corpus by the cheapest reader its kinds allow, a census screen for documents naming no other record, and the graded sample | ~$40–100 total | attempt 5 reading; rows 44, 46, 49, 50 |
| 7 | Re-pass all 12 floor cells at one binary, after rung 8 and the receipt-pin fix (row 50 (2)) | ~$0 | row 48 failed; receipt pins being built |
| 9 | Court and SEC: 1,000 questions each from the publisher keys on their summit graphs | ~$0 | llama.cpp passed (row 42) |
| 10 | llama.cpp: stance development loop on dev labels, then attempt 2. Court: derivation on the summit graph | ~$1 | row 47: identity could not judge (at the documents' limit), attribution awaiting the operator's 40 |
| 13 | Ten companies that are both a filer and a party, then 100 entities, on the SEC and court graphs | ~$0 | not started |
| 14 | SEC: verify and rebuild | ~$0 | llama.cpp and court passed |
| 15 | Local pair reading (Inkling on HIP, about 3.5 s a question); window reading fitted to Inkling after rung 8 settles the read's shape | $0 | measured (p15-dev/NOTES-backends.md) |
| 11 | 30 candidate findings, 10 per domain, screened by the auditor; the operator sends mid-week. Leading indicator | ~$0 | rung 11 candidates exist (row 33) |
| 12 | Start the 90-day clock on all three feeds; a backtest replaying 90 days of llama.cpp history in compressed time. Leading indicator | ~$0 | rung 12 run-2 live since 2026-11-29 |

## Engine work, first

- Window-read concurrency, 8 in flight. The slice drops from about 7.5 h to about 1 h, and every whole read
  shortens by the same factor.
- The miniature check as an engine verb.
- Derived claims pinned by their receipts (row 50 (2a)).

These are built on branches and merged after rung 8 attempt 5's draw is sealed, so they do not burn its items.

## Findings, 2026-12-01 (scout: `~/.svrnmesh/auditor/drafts/route-sec-court.md`)

- **Court 9 and 10 cost $0.** Votes and authors are read by rules, the questions come from `families.py`, and the coalitions scored
  56 of 60 on the floor (row 10). Blocked on a court summit source: no adapter covers the 6,126 cases, and `justices.csv` stops
  at 2010.
- **Court 8:** about $46 for a window read of 909M characters with no thinking, about 42 h at 8 in flight. Over $20, so it goes to the
  operator after its miniature.
- **SEC 8:** about $8 with no thinking. The blocker is accuracy, not spend: rung 8-SEC failed twice (recall lower bound
  0.782). SEC promise 9 needs that reader fixed first. SEC 10 needs a derived kind, which is an Addition.
- **Promise 13's rung:** matching SCDB case names to filers links about 20 of the 40 filers to court parties ($0).
- **Promise 12 (scout: `~/.svrnmesh/auditor/drafts/route-promise12.md`).** Rung 12 run-2's graph feed has stalled: every graph tick
  since 14:04Z was killed at 50 minutes, because the answers step grows about 0.8 min per snapshot. The 90-day clock needs that
  slowdown fixed and the harness's tick deadline fixed (a killed tick leaves no record) before a new run is registered. The
  SEC feed needs a fetcher (`data.sec.gov` submissions); the opinions feed has a recipe (CourtListener) and needs a tick case. The
  90-day backtest is about 150 machine-hours at 10 questions; it can't run at 100 questions until the slowdown is fixed.
- **Derived pins (row 50 (2a)):** built on branch `derived-receipt-pin` (6f14953d, 362893eb; gate passed). All 251 court
  derived votes reopen through their receipts with 0 faults, and vote's reason share drops from 44.7% to 0%. It merges after rung 8 attempt
  5's draw. Promise 7's next auditor needs the receipt class in its census; the builder's copy is at
  E/court/floor-v3/receipt-pin/census/.
- **Court summit source:** the summit gets its own recipe and table (a separate corpus, row 40 (2)). Editing the floor's pinned
  `justices.csv` would burn floor items, because derived claims carry its hash. The summit's SCDB terms run 1955–2013, so the
  existing table already covers every justice in it.
- **Concurrency and the miniature verb:** built on branch `worktree-agent-a191ab21f7b8ee8d9` (4a0c9085, 1738a192; gate passed).
  8 window reads in flight are 6.7x faster, with the store byte-identical over all 376 windows at 1 and 8.
  `ceek-enrich miniature` and a `cost_usd` field on the completion response were **approved by the operator as an Addition**
  (2026-12-01, "Approve"). They merge after rung 8 attempt 5's draw. One stray hosted call ($0.0479) from a scratch store
  pointed at attempt 5's relay; its auditor ruled it did not touch the read (addendum 4). Lesson: a scratch copy of a store keeps
  its `base_url`, which beats `SOVEREIGN_DAEMON_URL`, so rewrite it before any run.
- **Promise 12's answer-path slowdown, fixed** on branch `worktree-agent-acd4517368f3aea9b` (8daad91d, f7202abe, 92a37aca,
  c2933b93, ee949464; gate passed). At 44 snapshots the answers step drops from 2,546 s to about 221 s and is flat in snapshot
  count; answers are byte-identical. The cause: `verify` and `bundle` read every archived snapshot. They now read only what they
  need, with a per-archive index. Standing questions run concurrently. The tick deadline (`tick.sh --limit`) ends a slow tick
  as "stopped", with a record, its changes back in pending, and its census queued. Open: `invalidated` still reads every
  archive (about 2.4 min at 44). Main's engine answers g3 differently from run-2's pinned engine, so a new install will deliver
  "again" once.
- **Merged 2026-12-01** (rung 8 attempt 5 drew nothing): receipt pins ae8a11eb, concurrency and the miniature verb 23148696, the answer path 54de3ad3. `cargo xtask gate` passed on the merged main. Was: receipt pins, concurrency with the miniature verb, then the answer path, each
  rebased and gated on main.
- **Promise 11 candidates** (`~/.svrnmesh/auditor/drafts/p11-candidates/`; branch `p11-candidates` holds 2 study recipes): 14
  so far, honestly short of 30. llama.cpp 8 (L1–L5 are rung 11's S1–S5; L6–L8 new), SEC 6 (S1–S3: the cover-page public
  float in the text against its own tag, which is the prior year's value; S4–S6: right number, wrong date, which the operator must
  rule on). Every pin reopens under verify, and $0 was spent. Court was blocked on Congress's overruled table, now on disk:
  E/court/overruled/GPO-CONAN-2022-42.pdf (sha256 3373a09b…, GovInfo, public domain). Making it the bars' named key is the
  operator's act. Court candidates are in progress. Next: a fresh auditor screens all candidates before the operator sends.
- **Rung 8 attempt 5:** chunk b ended rc 1 on one window (sec_00167: the reader answered 49,064 characters of whitespace); 93
  of its 94 windows read. Paused for the auditor's ruling.
- **Promise 11 screen** (`~/.svrnmesh/auditor/drafts/p11-candidates/SCREEN.md`, sealed 21:02:48Z). Of 16 candidates (llama.cpp 8, SEC 6,
  court 2): send 7, as 4 llama.cpp issues grouped by root cause plus 3 SEC filers (cover public float against its own tag, the
  prior year's value); hold 3 (S4–S6, a right number with the wrong date: the operator's ruling); drop 2 (court: each cites the
  overruled case only for a point the overruling left standing). For the operator: the date ruling, two named SEC experts,
  whether a hashed key row counts as a pin, and the CONAN table as the court key. Sending is the operator's alone.
- **The flood, fixed and merged** (branch `worktree-agent-a7d5aafa284863f86`). A schema-shaped answer is now streamed, and one whose
  whitespace outside a string runs past 2,000 characters is cut there and recorded as its answer. In the 682 answer stores under
  E, honest answers run to at most 64 characters of whitespace and floods to at least 42,994. A verdict window still unreadable
  after its second ask is read again in halves, recursively, each half a fresh recorded question. The halves' outcomes merge
  in document order, with one reference per particular. A document unreadable alone is `could_not_judge`, with the reason. A
  store with no failure replays byte-identical.
- **Rung 8 attempt 6:** fresh slice `llama-backends-v1` (16 untouched backends, 2,384 documents), with a 60-window miniature
  as the pre-flight (row 53).
- **Promise 10 stance loop** (branch `worktree-agent-a2535a1c6a0581c38`, 9545e8d9, gate passed, $0.134). Two real defects fixed
  (an abbreviation cutting a sentence; an answer in a neighbouring sentence), with no effect on a fresh blind 120: 111 of 120 (0.864–0.960),
  the same as before the fix. **Not merged:** the fixes change every pair question's text, which forces a re-read for no measured
  gain. The remaining misses are definitional ("Fix by PR" between asserted and proposed; PR title "(#N)" and template "Issue: #N"
  forms; a build line against denied). Changing those definitions also changes the labellers' key.
- **The miniature caught a streaming bug before any sealed read.** Rung 8 attempt 6's first miniature (60 windows, $0.22) failed every
  window: DeepInfra streams `"tool_calls": null`, and the client skipped each such chunk, so every streamed answer was empty. The flood
  cutoff had made schema requests stream. Fixed in af9104e1 (test plus plant; gate passed). The miniature reruns with the same seed on a
  rebuilt store.
