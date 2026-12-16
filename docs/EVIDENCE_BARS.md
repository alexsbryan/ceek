# Evidence appliance: the bars

**Ratified by the operator on 2026-11-24 as `evidence-goals-v1`. This file is frozen.** Nobody but the operator
changes it, and a change is a new tag and a row in `EVIDENCE_LEDGER.md`. An agent starts at
`EVIDENCE_START_HERE.md`.

This is the run sheet for `EVIDENCE_GOALS.md`: the exact population, number,
decision rule and procedure for each of its fifteen promises. **This file binds.** Where a "Bar" paragraph in the
goals says less than this file, or differs from it, the harder of the two holds.

Every size here was measured on this machine on 2026-11-24 unless it says otherwise. `E` is
`~/.svrnmesh/bench-corpora/evidence-studies`.

## 1. Ratification and what it freezes

- The operator ratified both files on 2026-11-24. The tag `evidence-goals-v1` names the commit, and
  `EVIDENCE_LEDGER.md` records the sha256 of each file at it.
- Neither file changes without a new tag `evidence-goals-vN` made by the operator and a ledger row with the old
  text, the new text and the reason.
- An attempt run while either file differs from its latest tag is void.
- The gate row `demo/goals.sh` checks this: both files against the latest `evidence-goals-v*` tag, and their
  hashes against the ledger's last ratification row.

## 2. Roles

| Role | Who | May not |
|---|---|---|
| Operator | Alex | delegate ratification, a ledger row, or a send under promise 11 |
| Builder | any session that changed the engine, an adapter or a recipe, or saw an item, since the last engine change | draw a seed, write a plant, hold a key, run a deciding check, grade |
| Auditor | a session that did none of those | change the engine |
| Runner | a session given only the binary, the inputs and this file | see the builder's notes or scripts |
| Grader | the operator and one person outside the program, each blind to the other | see which arm or build an item came from |

- **Seeds.** The auditor draws each seed from the operating system's random source into a file outside the
  repository that only it can read, and never prints it. This is the mechanism `whole-game/auditor.py draw`
  already uses. A disclosed seed voids its draw.
- **Sealing.** Before a run the auditor records the sha256 of the item set, the key, the plants and the binary,
  with the time, as one line in `sealed-hashes.jsonl`. A void draw stays in the file, marked void.
- **A session cannot change role within a promise.** A session that built for promise N never audits or runs N.

## 3. Words

- **Engine change.** A commit that touches `crates/`, `xtask/`, an adapter, or a recipe a corpus is built with.
- **Burned.** An item is burned once a builder has seen it, or once an engine change lands after it was drawn.
  A burned item scores nothing.
- **Binary.** The `cec-enrich` executable, named by its sha256 and its commit.
- **Read conditions.** A read is registered under: reader model, hosted or local, server build, slots and
  context per slot, thinking budget, window size in characters, temperature. Measured here: slots and context
  alone moved a read by 368 claims on 20 windows, against 250 between two reads at one setting. A read under
  other conditions is another read.
- **Exact.** For a set answer, the same set as the key after the registered normaliser; for a count, the same
  integer. No partial credit. A declined or refused question is a miss.
- **Census bar.** The whole population is checked. It passes on the count stated.
- **Sample bar.** A seeded sample stands for a larger population. It is decided by the 95% Wilson interval: passed
  if the lower bound is at or above the threshold, failed if the upper bound is below it, otherwise could not
  judge. A could-not-judge is an attempt. The sample is not extended inside an attempt.
- **Attempt.** One registered run of a bar on unburned items. After three failed or could-not-judge attempts the
  builder stops and the operator keeps the bar or withdraws the promise.

The engine's own words are used, not new ones:

| Meaning | The engine's word | Where |
|---|---|---|
| The address of a claim | the pin, `__document_read_pin`: `document`, `ordinal`, `text_sha256`, `record_sha256`, `revision`, then `start`, `end`, `matching` or a `range` reason | `resolution_rules.rs` |
| Why a claim has no span | one of the five `not established: …` strings of `quote_range`, or no canonical text | same |
| Whether a pin is current | `current`; `not the current source: …`; `needs review for current use`; `currency not judged`; `source unchanged; not among the current findings` | `bundle_history.rs` |
| What a reader covered | `stated`; `searched, not found` (every document naming the record was read); `not searched`; `not asked` | `bundle.rs` |
| A document a reader judged | its outcome is `Read` or `NothingApplicable` | `resolution_attest.rs` |
| A question that cannot be asked | the refusal `query_invalid` | `corpus-protocol/src/error.rs` |
| A citation | `cite:{corpus}:atlas:{atlas_sha256}:{claim}` and `cite:{corpus}:archive:{archive}:{claim}` | `bundle_cache.rs`, `bundle_history.rs` |
| A snapshot | `source_snapshot`, the sha256 over every document row | `history.rs` |

The goals' "judged and not stated" is the engine's `searched, not found`; "not judged" is `not searched`.

### Key disputes

A key can be wrong. GitHub's links are wrong as fix statements for 4 of 113, and one court key correction is
recorded as not yet made.

- A dispute goes to the operator with the source span. The operator rules.
- For every disputed miss, the auditor checks one seeded hit for a key error, so disputes do not run one way.
- An item ruled a key error leaves both the count and the population.
- If more than 2% of an attempt's items leave this way, the attempt is could not judge and the key is repaired
  before a fresh draw.

## 4. The corpora

A corpus is named by its hashes. A cell of the scoreboard is run on the whole of it.

| Corpus | What it is | Size |
|---|---|---|
| llama.cpp, discussions | `E/llama-cpp/graph-main/out/source.jsonl`, sha256 `1cc4a2c2…` | 72,134 documents (10,024 issues, 50,691 comments, 11,419 changes); 117,545,918 characters |
| llama.cpp, code | the index `llama-cpp-code` at commit `d0a6dfeb`, 2026-04-06 | 25,313 symbol documents over 859 files; 26,285,206 characters |
| llama.cpp, history | `E/llama-cpp/repo` | 8,683 commits, 2023-03-10 to 2026-04-06 |
| Court, floor | `whole-game-base.jsonl` (wg-base) | 60 cases, 11,828 documents, 4,058,578 characters |
| Court, summit | every case whose U.S. citation is in all three of: the oral-argument index, the bulk-opinion index, the Supreme Court Database 2026-01 | 6,126 cases. The indexes hold 404,439,339 characters of argument (6,733 cases) and 632,476,528 of opinion (9,221 cases); the 6,126's share is not yet measured, about 0.8 billion |
| SEC | FinanceBench's 368 filings (cc39aeb4) as `sec-filings-v1`: `~/.svrnmesh/bench-corpora/sec/build/corpus/source.jsonl`, sha256 `56907d34396bbe57001f81c1a9df99c8cb12d0bae0f184c828e12bc69bbcfae9`; provisioning in `quality/evidence-studies/sec/PROVISIONING.md` | 368 filings as 53,896 pages; 184,558,370 characters |

Keys, none written by a model:

| Key | Size | State |
|---|---|---|
| GitHub's closing links, `fixes.csv` | 1,817 rows | on disk |
| Files a change touches, `touches.csv` | 46,778 rows | on disk |
| Fix statements, labelled | 123 links (109 fix, 14 not) and 105 text-named pairs (31, 74) | on disk; all in the tuned slice, so burned for promise 10 |
| Supreme Court Database, votes | 84,256 vote rows, 9,409 cases, 40 justices | on disk |
| Congress's table of overruled decisions | about 232 | **not on disk** |
| Filer-tagged facts | 176,429 rows: every tagged fact companyfacts gives under each filing's matched accession (289 of 299 10-K and 10-Q matched) | on disk: `~/.svrnmesh/bench-corpora/sec/build/key/facts.csv`, sha256 `3e7ab9fc9f844ca4f7b65829d3cb3ed1fab6322cf3dcba88bb7e0588621e1014` |

**What is missing is owed, not dropped.** The SEC data and the overruled table are provisioning steps. Every
SEC cell stays never ran until the data is on disk with its hashes here. Removing SEC from the scoreboard is a
ledger row like any other change.

## 5. What a full read costs

Measured rates:

| Reader | Rate | Rests on |
|---|---|---|
| Hosted DeepSeek-V4.1-Flash-1017, first read | $0.143 per million characters; 0.37 hours per million at one request at a time | 96 windows of 4,000 characters, no thinking (the relay drops the thinking budget) |
| Hosted, re-read with the prompt cache warm | $0.081 per million characters | the same 96 windows |
| Local Flash, court | 6.7 hours per million characters | 236 windows, 27.1 hours |
| Local Flash, llama.cpp | 3.2 hours per million characters | projected from 16 windows |

The hosted price as billed is $0.098 per million input tokens and $0.294 per million output. `WHOLE_GAME.md`
states $0.20 and $0.60; the ledgers do not support that.

Estimates from those rates:

| Corpus | Characters | Hosted | Local |
|---|---|---|---|
| llama.cpp, discussions and code | 143.8 million | about $21; 53 hours at one at a time | 460 to 960 hours |
| Court, summit | about 0.8 billion | about $115; 300 hours at one at a time, so about 40 hours at eight | about 5,400 hours |

What follows from this, fixed now:

- **A whole-record read is a hosted read**, with the reader named. A local read of the court's record would take
  most of a year.
- **The estimate is weak.** It rests on 96 windows of a different size from the engine's default (20,000
  characters) and on reads with no thinking. Promise 8's first rung measures the rate under the registered read
  conditions.
- **A full read starts only when** the rung has passed and its measured rate projects under $500 for the corpus.
  Above that the operator decides, and it is a ledger row.
- **Every run is chunked under eight hours** and resumable. The hosted relay returned HTTP 429 on 13 of 866
  calls; a chunk's stop rule counts them.
- **Promise 15 is sized to what a local reader can read**, in section 6. It is not a later, smaller version of
  promise 8.

## 6. The run sheet

"Plants" are written by the auditor. Each check must find every plant and raise nothing on the clean items
beside them. Proposed verb and gate-row names are in section 9.

### The floor, on llama.cpp (discussions) and the court floor

| # | Population and unit | Passes when | Plants |
|---|---|---|---|
| 1 | Census: every claim and relation in the graph | zero with neither a span nor a `range` reason; every span reopens and its hash matches; at most 5% of the claims of any kind carry a reason instead of a span; every table relation pins to its row and the table's sha256 | 10 each of: span shifted one code point, text hash changed, wrong revision. 30 of 30 found, 0 raised on 30 clean |
| 2 | Census: every claim held before each update. Updates are three date cuts of the record (llama.cpp at 2025-12-31, then 2026-01-31, 2026-02-28, 2026-03-31, code at the commit of each date; the court by term, the last three terms added one at a time), each through `refresh`, the delta path and reindex | after each of the nine updates per corpus, claims returned by the query verb at the old snapshot equal claims held before, 100%, each reopening | an update by the delta path with no export; one old claim asked for by its archive token |
| 3 | Census: llama.cpp, the 32 contest questions; the court, 200 questions drawn across the eight families of `families.py` | llama.cpp at least 29 of 32, the court at least 180 of 200, exact, 0 model requests, same bytes on a second run. Queries are written by a session without the key, from the question and `ontology grammar` | none; the counting endpoint is the check |
| 4 | Census, on a slice a reader judged in full: 40 stated facts deleted from a copy, 40 kept | 40 of 40 deleted return `searched, not found`; 40 of 40 kept return `stated`; 0 answers invented; every response carries the coverage record | 10 queries naming an undeclared kind: 10 of 10 refused `query_invalid`, exit not 0. 10 facts in documents no reader judged: 10 of 10 `not searched` |
| 5 | Census: the invalidation set of each of the three updates, against the difference from a full rebuild | 0 misses; extras at most 10% of the true set, per update | 10 edits to a sentence a derived conclusion rests on: all 10 in the set. 10 edits to a sentence nothing rests on: the set is empty 10 times |
| 6 | Census: 30 answers written by a model from bundles for promise 3's questions | a runner with the binary, the package and the answers finds every plant and raises 0 faults on clean sentences; a second runner agrees on every verdict | 10 of the 30 answers carry 2 each of: wrong span, right span at the wrong revision, a token never issued, an uncited sentence, a citation to an archived revision |
| 7 | The table above | every cell passed by one binary hash | none |

Notes on the floor:

- **Promise 3, the court.** The 60 cases are ones the recipe was developed on. The floor accepts that; held-out
  cases are promise 9's.
- **Promise 4.** The coverage record is at least: the snapshot, the types and relations traversed, the count of
  documents naming the subject, and the count a reader judged.
- **Promise 6 does not judge** whether a sentence follows from its span. The verb prints the two side by side.

### The summit

| # | Population and unit | Passes when |
|---|---|---|
| 8 | Per corpus: census of records for coverage; a seeded sample of 400 claims, stratified by claim kind, and 200 source passages, for accuracy | every record that a document names is fully judged; documents with outcome `CouldNotJudge` or `NotRead` are at most 0.5% and listed. Precision: at least 389 of 400 claims correct (Wilson lower bound at 0.95). Recall: at least 189 of 200 passages with no claim missed (lower bound at 0.90). The graph's published error rate per kind contains the measured one |
| 9 | Per domain: 1,000 questions drawn by the auditor, in equal parts by shape | at least 964 of 1,000 exact (lower bound at 0.95), 0 model requests |
| 10 | Three parts, below | all three |
| 11 | Per domain: the findings sent, at least 10 and at most 15 | at least 80% of those sent are confirmed within 60 days: 8 of 10, 12 of 15 |
| 12 | 90 days on live sources, 100 standing questions | 95% of upstream changes reach the invalidation set within one hour; a seeded 200 of the answers served are checked and 0 were stale; 0 claims lost (promise 2's census, at day 90); promise 5's 10% cap on extras holds each day; the day's read cost is at most three times the registered rate on the day's changed characters |
| 13 | Census: 100 entities resolved across two or more domains; 50 cross-domain questions | at least 95 of 100 match the outside identifier; at least 45 of 50 exact |
| 14 | Promise 6's 30 answers and a seeded 1,000 pins; one rebuild | the second verifier agrees on every verdict; a rebuild from the recorded reads gives the same `atoms.json` sha256; a rebuild with a different reader stores one disagreement record for every claim the two reads do not share |
| 15 | The court floor (60 cases, about 27 hours of local reading) and a 5-million-character seeded slice of llama.cpp (about 16 to 34 hours), read by the local reader with the network refused | promise 8's accuracy bar on those reads (389 of 400, 189 of 200); and promises 3, 4, 5 and 6 pass on the whole-record graphs with the network refused and no model |

Graders, for every human-graded sample: the operator and the outside grader each grade blind. An item counts as
correct only when both mark it correct. Their agreement and kappa are reported.

**Promise 9, the shapes.**

- **The court:** 1,000 questions on one graph of all 6,126 summit citations, 125 in each of the eight
  families named by `families.py`: vote, author, dissenters, dissents-across, authors-across, dissent-from,
  co-dissenters and dissented-authors. The key is the Supreme Court Database 2026-01, by its `caseId`,
  `justice`, `majority`, `majOpinWriter` and `term` fields. A justice's surname is display text, not key identity.
  The graph and source-key census include all 6,126 cases. A case's display name and U.S. citation come from
  its first source row, including when it has no report row; the positive-answer span check uses its report and
  opinion papers as `families.py` does. The four citations with two SCDB case IDs use the first case ID kept by
  the committed summit source: 350 U.S. 869 → `1955-059`, 352 U.S. 862 → `1956-002`, 352 U.S. 1020 →
  `1956-049`, and 352 U.S. 1027 → `1956-052`. The other ID of each pair is neither merged into the key nor
  silently substituted; a disputed miss follows section 3.
  - `vote` and `author`: the existing case-and-justice question forms and positive-answer source-span check.
  - `dissenters`: the underlying answer is the SCDB set of dissenting justice IDs in one case. Draw 50 positive
    cases asking “Name every justice who dissented in CASE”; 25 asking “How many justices dissented in CASE”
    (12 with zero and 13 with a positive count); and 50 asking “Did no justice dissent in CASE” (25 true and 25
    false). A positive case passes `families.py`'s 300-character paper-span check for every keyed dissenter.
    A zero or true-no case has at least one SCDB justice row and every such row has `majority=2`, with none
    blank. A false-no case has a positive keyed set and passes the positive case's span check. If the graph
    declines an empty-answer question, that is a miss.
  - `dissents-across`, `authors-across`, `dissent-from`, `co-dissenters` and `dissented-authors`: the subject is
    `(SCDB justice ID, SCDB term)`. The question adds “In SCDB term T” to the corresponding `families.py`
    across-case form and asks for every matching case or justice in that term. The key uses every one of the
    6,126 source cases whose SCDB `term` is T, and the graph is still the whole 6,126-case graph. Keep a
    nonempty answer only if it passes that family's existing positive-answer paper-span check, applied to the
    term's cases. Where two terms give the same justice subject and answer set in one family, retain the
    earliest term before drawing. Each of these five families contributes 125 distinct questions.
  The auditor excludes burned questions, then draws each family and the stated `dissenters` subgroups without
  replacement by an OS-random seed after the last engine change. Exactness is the keyed set, integer or
  Boolean as asked; a decline is a miss. The deciding graph run makes zero model requests.
- **llama.cpp:** the shapes of `cost_questions.py` over the whole record (one hop, empty, by a file, files of an
  issue, openers), 200 each, keyed by `fixes.csv` and `touches.csv`. The key is what GitHub records. Whether the
  text states a fix is promise 10's question, not this one.
- **SEC:** 1,000 questions on a value, a change between periods, or a ranking across the 32 companies. The answer
  must come from claims pinned to the filing's text; the filer's tagged fact is the key. An answer read from the
  tagged-fact table itself does not count.
- **The agent beside it:** the strongest generally available model at the date of the run, named in the attempt
  row, with the engine's search and read tools, on a seeded 100 of the same questions. Its score is printed. It
  does not decide the bar.

**Promise 10, the three parts.**

- **Identity.** A seeded 500 resolved records, each correct when all its mentions are one person by the key:
  at least 497 (lower bound at 0.98). A seeded 500 pairs of mentions the key says are one person, each correct
  when they share a record: at least 485 (lower bound at 0.95). Keys: the oral-argument speaker ids and the
  database's justice ids; GitHub logins.
- **Attribution.** The auditor draws 400 links and text-named pairs outside the tuned slice. They are labelled as
  the 123 were (two blind passes, a third on a split, plants, the operator's blind 40). The engine's stance
  matches the label on at least 372 of 400 (lower bound at 0.90). The labellers agreed with each other on 130 of
  132, so 0.95 is not a bar this key can carry.
- **Derivation.** Census of the 6,126 cases: the majority and dissenting coalitions derived from the read
  opinions equal the database's `majority` coding for every justice in at least 5,820 cases (95%), each with its
  receipt. For SEC: the year-over-year change of a tagged concept derived from the read filings matches the
  tagged facts, in the same 1,000 as promise 9.

**Promise 11, the words.**

- **A finding** is a contradiction between two sources, or between a source and its code, with both sides pinned.
  A typo, a dead link or a formatting fault is not one.
- **Unreported:** the auditor searches the owner's tracker and finds no report of it.
- **Sent:** by the operator, one at a time, at most 15 per domain. Everything sent is in the denominator.
- **Confirmed:** the owner fixes it or agrees in writing. Where the owner is silent at 60 days, two experts
  named before the send both agree. Silent with no experts is not confirmed.

**Promise 12, the sources.** Live llama.cpp (issues, changes, code); new filings of the 32 companies; newly
published opinions. An hour is measured from the upstream timestamp to the invalidation set's.

### The claim about real work

Three people outside the program, one each a maintainer, a lawyer and a researcher, for four weeks on their own
decisions. Each audits at least 10 answers and logs the time; each redoes 5 of them by their usual method and
logs that. The auditor plants 5 faults for each person.

It holds when, for each of the three: median audit time is below median redo time, at least 4 of 5 plants are
caught, and the person uses it in week four without being asked.

## 7. What is owed before any summit run

1. A gate that passes on `main`. One `cec-serve` test is timing-sensitive, and the test row stops at the first
   failing binary, so a failure hides every test after it.
2. The SEC data and the overruled table on disk, with hashes in section 4.
3. The character count of the court summit's 6,126 cases.
4. The floor's verbs (section 9).
5. Promise 8's first rung, which replaces section 5's estimate with a measurement.

## 8. First rungs

A rung is the smallest run that can fail its promise. It moves nothing on the scoreboard.

| # | Rung | Fails when |
|---|---|---|
| 8 | the llama.cpp slice from 5% to 100% judged, hosted, under registered read conditions; 50 claims graded by the operator | fewer than 45 of 50 correct, or the measured rate projects over $500 for the corpus |
| 9 | the 32 contest questions | fewer than 29 exact |
| 10 | coalitions for the 60 cases | fewer than 54 of 60 match |
| 11 | five candidate findings on llama.cpp's documentation against its code, graded by the operator, none sent | fewer than 3 the operator would send |
| 12 | seven days on llama.cpp, ten standing questions | any stale answer served, or any claim lost |
| 13 | ten companies that are both a filer and a party | fewer than 9 linked correctly |
| 14 | a fresh session writes a verifier from a two-page spec | it disagrees with ours on any of promise 6's plants |
| 15 | the llama.cpp slice read locally, the same 50 claims | fewer than 45 of 50 correct |

## 9. The operator's acts, named now

Each of these is an Addition under `spec/ONTOLOGY.md` (a verb, a wire field, a refusal's use, or a gate row) and
needs the operator's frame act. They are listed so that none can later be the reason a promise waits.

| Act | For | Proposed name |
|---|---|---|
| A coverage record in the query response | 4 | field `coverage` on the `ontology query` reply |
| An undeclared kind is refused, exit not 0 | 4 | the existing refusal `query_invalid` |
| First-seen and last-seen snapshot on a claim | 2 | `first_snapshot`, `last_snapshot` |
| A snapshot argument on the query verb | 2 | `ontology query --snapshot` |
| Old claims kept on every update path | 2 | no new name: the delta and reindex paths call `retain_revisions` and archive the families |
| A pin on a table relation | 1 | `__document_read_pin` with the table's sha256 and row |
| A verb that checks an answer | 6 | `cec-enrich verify <answer> <package>` |
| Archives inside a published package | 6 | no new name: `publish` includes `revisions/` |
| A verb that emits the invalidation set | 5 | `cec-enrich invalidated <corpus> <from-snapshot> <to-snapshot>` |
| An answer record in the engine | 6, 12 | one record: question, query, rows, citations per sentence, snapshot |
| A gate row per passed bar | all | `demo/promise-N.sh` |
| The hash check on these two files | section 1 | `demo/goals.sh` |
| The test row runs every binary | section 7 | `cargo test --workspace --no-fail-fast` |
