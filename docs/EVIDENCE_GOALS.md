# Evidence appliance: the goals

**Ratified by the operator on 2026-11-24 as `evidence-goals-v1`. This file is frozen.** Nobody but the operator
changes it, and a change is a new tag and a row in `EVIDENCE_LEDGER.md`. An agent starts at
`EVIDENCE_START_HERE.md`.

It serves `svrn-docs/EVIDENCE_ENGINE_STRATEGY.md` and is written by
`svrn-docs/REMOVING_THE_AGENT_FOG.md`: every goal is a bar that can fail, and each names what it does not show.

**The sentence the program is held to:** a maintainer, a lawyer and a researcher can each check each other's
evidence, and the machine's claims are never the unit of trust.

**What we are building toward.** A system that has read the whole of a real record too large for any model to
hold, answers exhaustively from it, keeps itself current as the record changes, and finds things in it that the
people who own the record confirm are true. Anyone can verify its answers and rebuild its graph without us, and
it runs on one person's machine.

**What the goals are.** Two tiers. The floor is seven promises about pinning, history, absence and audit; a
careful citation system could pass most of it, so passing the floor is not the goal and is never announced as
one. The summit is eight promises only an evidence graph can make. Each is a property of the system, tested with
no user. One claim about real work sits apart, and it alone needs users.

**Where the code is.** "Today" below means the engine at 9d09c26d, read on 2026-11-24 and not run. That commit
was branch `native-g`; `main` was fast-forwarded to it the same day (65 commits: pins, retained history, the
demos). The gate's verdict on that merge is in the commit that follows this one, or it never ran.

## Against moving the goalposts

This program's record shows eight ways a bar has been renegotiated instead of met. Each rule below closes one.

| How it happened here | The rule |
|---|---|
| A pre-commit amended while the run was going ("amended while chunk 1 runs"; "k was set before the scope widened") | **Bars are frozen at ratification.** Only the operator changes a bar, and the change is a row in `EVIDENCE_LEDGER.md` with the old text, the new text and the reason. An amendment made before a result is still an amendment. |
| The answer key changed after the result (a registered loss became "a tie" under a new key; 6 of 8 became 8 of 8) | **The key is frozen before the run.** A result is reported under the registered key. A corrected key makes a new attempt on fresh items; it never rescores an old one. |
| A registered N of 3 stopped at 1, then compared anyway | **A run that departs from its registration is "could not judge".** No number from it is quoted as a result. |
| Subjects the recipe was tuned on, a test split seen early, authored text whose key the builder had read | **Held-out items are the auditor's.** The auditor draws the seed, writes the plants and holds the keys. Once the builder sees an item, it is burned and replaced. A pass needs items drawn after the last engine change. |
| A spec "corrected to what was built"; a demo relabelled "a regression page, no new claim" | **A bar met on a narrower scope than written is failed.** The narrower result is a finding, reported under "failed". |
| New vocabulary after a miss ("mixed", "draw", "partly", a fourth coverage count) | **The verdicts are four: passed, failed, could not judge, never ran.** A category introduced after a run cannot reclassify that run. |
| "The misses are the classifier's"; "the real bottleneck is" | **The verdict comes first and is the system's.** Naming the component at fault is diagnosis and does not change it. |
| Every check run by the session that built it | **The builder does not run the deciding check.** A different session runs it with only the binary and its inputs, and the operator grades a seeded blind sample of each pass. |

Three more, for holes a bar can have by construction:

- **Every bar has a degenerate strategy, and it must fail.** An engine that answers "not judged" to everything,
  invalidates everything, or flags every sentence passes a one-sided bar. Each bar below names its degenerate
  strategy and the count that defeats it.
- **Every bar has a number, a named corpus and a denominator, fixed here.** Nothing is left "reported as it
  falls". An item the engine declines is in the denominator.
- **Every attempt is numbered and listed.** A pass says which attempt it was. Fixing the engine and rerunning the
  same items is development, not an attempt.

What still holds from AGENTS: a check counts only after it was watched failing on a planted violation (rule 4);
the check is an engine verb, in Rust, through the gate; and a passed bar's check becomes a gate row, so it cannot
regress quietly.

**The corpora, named now.** One Wikipedia article and the authored texts develop mechanisms; they pass nothing.

| Domain | Floor | Summit |
|---|---|---|
| llama.cpp | the `llama-cpp-graph` snapshot: 72,087 documents | that, the 25,313 code documents and the git history, followed live |
| The court | `wg-base`, 60 cases | every case with an oral argument, an opinion and a Supreme Court Database row: 6,126 cases, about 0.8 billion characters |
| SEC filings | the check for promise 7 | FinanceBench's 368 filings and the tagged facts for their 32 companies. Not on this machine yet |

The answer keys are ones no model wrote: the Supreme Court Database, Congress's table of overruled decisions,
GitHub's closing links as labelled, filer-tagged facts.

**What a full read costs.** A whole-record read is a hosted read: about $21 for llama.cpp and about $115 for
the court at the measured rate, which rests on 96 windows and is replaced by promise 8's first rung. A local read
of the court's record would take about 5,400 hours, so promise 15 is sized to what a local reader can read. The
basis is `EVIDENCE_BARS.md` section 5.

**The numbers.** Every exact population, number, decision rule and procedure is in `EVIDENCE_BARS.md`, which
binds. Where a "Bar" paragraph here says less or differs, the harder of the two holds. None changes without a
ledger row.

## The scoreboard

Progress is one thing: a cell of the scoreboard, on `main`, moving to passed. A document, a demo page, a finding
or a study is not progress. Every cell starts as never ran.

The scoreboard is in `EVIDENCE_LEDGER.md`, because it changes and this file does not. It has two tables: the
floor (promises 1 to 6 by llama.cpp and the court, with promise 7 as the table itself, both columns passed from
one binary) and the summit (promises 8 to 15 by llama.cpp, the court and SEC). The summit table is the one the
program is judged by. Every SEC cell also waits on the data, which is not on this machine. That is owed, not
dropped.

## The floor: seven promises

### 1. Every claim is pinned

**Promise.** Every statement the store keeps has an exact span, a source revision and a custody record.

**Today.** A read or rule-read claim carries a pin: document, ordinal, text hash, record hash, revision, start and
end in code points, and how the quote matched. Reopened: 50 of 50 rules, 23 of 23 code spans, 57 of 57 citation
tokens, 10 of 10 sections. A quote found twice is refused, not guessed.

**Gaps.**
- Custody is on the document row, not on the claim or the pin.
- A relation that comes from a table cites nothing. Two of demo 4's seven answers cite nothing for this reason.
- The text route returns 200 for a span shifted by one code point. It is an address, not a check.

**Bar.** Over every claim and relation in the corpus, not a sample: each has a pin that the engine reopens to its
words, or a reason from a closed list. Zero with neither. A table relation pins to its row and the table's hash.

**Degenerate strategy.** Give everything a reason. Defeated: a claim without a pin cannot be cited in an answer,
so each one costs promises 3 and 6, and the count without a pin is on the scoreboard beside the verdict.

**Plant.** A span shifted by one code point, a changed text hash, a pin naming the wrong revision.

### 2. History is kept

**Promise.** When a source changes, the old claims remain as history.

**Today.** `refresh` keeps the departed document rows, text and record. 57 of 57 citations issued before a
Wikipedia update still reopen.

**Gaps.**
- Old claims survive a refresh only if the operator ran `ontology export` first.
- The delta and reindex paths keep nothing.
- The read checkpoint keeps only the latest read of a window, so the superseded read is gone.
- No claim has a lifetime. `valid_from` and `valid_to` do not exist. `supersedes` is declared and never applied.

**Bar.** Across three successive real upstream updates, by each update path: the count of claims held before
equals the count returned after, each with its pin, each reopening, each naming the snapshot it was first and
last seen in. The same query verb, given snapshot S, returns what the store said at S.

**Degenerate strategy.** Keep the old claims in a file nothing reads. Defeated: they must come back through the
query verb, and promise 6's audit must reopen a citation to one.

**Plant.** Update by the delta path with no export, then ask for a claim from the old revision.

### 3. Questions are answered without a model

**Promise.** A typed join over the store answers a new question at query time.

**Today.** `ontology query` runs typed joins four levels deep, with count, argmax, tally and sum. A counting
endpoint saw 0 requests across 14 runs, and answers were byte-identical on two runs. On eight llama.cpp questions
the read graph scored 8 of 8 against the labelled key.

**Gaps.**
- Those eight subjects are ones the recipe and reader were examined on. The 32-question contest on untuned
  subjects is generated and has not run.
- The caller writes the query as JSON. Turning a person's question into that JSON is a separate step, and if a
  model does it, that is a model call to be counted.
- In the court whole game the graph arm scored 1 of 5, 0 of 9 and 0 of 6 on the multi-hop families.

**Bar.** Of the 32 contest questions, at least 29 exact against the frozen labelled key, with 0 model
requests and identical bytes on a second run. The queries are written by a session that has not seen the keys,
from the question text and `ontology grammar` alone, and its model calls are counted apart.

**Degenerate strategy.** Decline the hard ones, or hand-write each query knowing the answer. Defeated: a declined
question is a miss in the 32, and the query writer never holds the key.

### 4. An unanswerable question gets a coverage record

**Promise.** When the store does not hold the answer, it says "not in the evidence" and shows what was searched.

**Today.** A record bundle prints how many documents name the record and how many a reader judged. Relations
carry stated, searched and not found, or not searched.

**Gaps.**
- `ontology query` on an unanswerable question returns `hit: false` and empty rows, with nothing about what was
  searched.
- An unknown type or attribute returns a miss with exit 0. That is a silent default (rule 8).
- Coverage is an attribute and a printed line, not a record that can be cited or reopened.
- On the llama slice 134 of 2,685 records were fully judged (5%). Most absences today are "not judged".

**Bar.** Every query response carries a coverage record: what was traversed, how many documents name the subject,
how many a reader judged, and the snapshot. It gives one of four answers: stated, judged and not stated, not
judged, cannot be asked. In the engine's words these are `stated`, `searched, not found`, `not searched` and the
refusal `query_invalid`. Test by deletion, on a slice a reader has judged in full: the auditor removes 40 stated
facts from a copy and keeps 40 as controls. All 40 deleted return `searched, not found`, all 40
controls return `stated`, and zero answers are invented.

**Degenerate strategy.** Answer "not judged" to everything; nothing is ever invented. Defeated: the slice is
fully judged, so "not judged" there is a miss, and the controls must come back "stated".

**Plant.** A query naming a kind the recipe does not declare. A deleted fact whose document was never read.

### 5. A source change names what it invalidates

**Promise.** The graph knows which prior conclusions a source change invalidates.

**Today.** A changed window is re-read alone. A bundle compares each pin with the current row and marks a stale
finding "needs review".

**Gaps.**
- Staleness is computed only when a bundle is built. Nothing carries it to derived conclusions, relations or
  stored answers.
- RESOLVE reruns over everything, and the bundle cache key covers the whole graph, so one change invalidates
  every bundle.
- No answer records the source versions it rests on.

**Bar.** Given a real upstream change, the engine emits the invalidation set: the claims whose spans changed, the
conclusions derived from them, and the stored answers citing either. Against the difference from a full rebuild,
misses are zero and extras are at most 10% of the true set.

**Degenerate strategy.** Invalidate everything, which is what the bundle cache does today; nothing is missed.
Defeated: the cap on extras, and the plant below that must return an empty set.

**Plant.** Change a sentence one derived conclusion rests on (it must be in the set) and one nothing rests on (it
must not be).

### 6. A stranger can audit an answer

**Promise.** Every sentence traces to a span that reopens at a named revision, checkable without our memory.

**Today.** The engine issues citation tokens, judges pin status and serves exact bytes. A script audit of four
real answers found 8/8, 15/16, 10/11 and 13/14 citations held, and caught one token the engine never issued.

**Gaps.**
- No engine verb parses a token and compares the reopened bytes. The checks are Python and shell.
- Answer records exist only in Python, with citations per reference, not per sentence.
- A published package cannot be queried in place and carries no archives, so a citation to an old revision
  cannot reopen from it.
- A clean audit is not a consistent answer: one answer said "still fixed" and "now elastic", all citations held.

**Bar.** One engine verb takes an answer and a published package, with no network and none of our scripts or
data. For each sentence it returns the citations, each reopened and hash-compared at its revision, and a verdict.
A sentence with no citation is named. The auditor plants faults in 10 of 30 answers and does not say
which. A session that did not build the verb, holding only the binary, the package and the answers, finds every
plant and raises no fault on a clean sentence.

**Degenerate strategy.** Flag every sentence; every plant is found. Defeated: a fault raised on a clean sentence
fails the bar.

**Plant.** A wrong span, a right span at the wrong revision, a token never issued, an uncited sentence, a citation
to an archived revision.

**Not shown by this bar.** That a sentence follows from its span, or that the answer is consistent or complete.
The verb puts the sentence beside its span so a person can read it. That read stays a person's.

### 7. One core, several real domains

**Promise.** Two or more independent domains on the same engine.

**Today.** Graphs exist for court cases (60), llama.cpp issues and code, and one Wikipedia article at two
revisions. SEC and FinanceBench have indexes and no graph. Cityhall runs the engine over city records.

**Gaps.** Each graph was built at a different commit with its own harness. No promise above has passed on two
domains from one binary. The Wikipedia domain is one article.

**Bar.** Both columns of the scoreboard passed by one binary, named by its hash, on the whole of each named
corpus. Then SEC filings, with an adapter and a recipe and that same binary, as the check that the first two were
not a pair.

**Degenerate strategy.** Pick a small or easy second domain, or pass each column at a different commit. Defeated:
the corpora are named above at their full size, and one binary hash covers the table.

## The summit: eight promises

Each has a first rung: the smallest run that can fail it, in under a day. The rung is how work starts; only the
full bar moves the scoreboard.

### 8. The whole record is read

**Promise.** Every document of a record too large for any model's context is read once, and the graph states its
own error rate.

**Today.** On the llama.cpp slice 134 of 2,685 records were fully judged (5%). The full read stopped at its stop
rule, with 28 of 53 new fix pairs not fixes. The court graph is 60 cases of 6,126.

**Bar.** On each summit corpus, every record is fully judged. The graph publishes an error rate per claim kind.
The operator and one outside grader grade a seeded blind sample of 400 claims and 200 source passages;
the measured precision and recall fall inside the published interval, and precision is at least 0.95.

**Degenerate strategy.** Read everything and claim little, so nothing is wrong. Defeated: the 200 passages are
graded for claims the reader missed.

**First rung.** The llama.cpp slice from 5% to 100% judged, graded on 50 claims.

### 9. Exhaustive answers

**Promise.** A question whose answer is "all of them" or "none of them" is answered exactly, with no model, from
the whole record.

**Today.** Eight tuned questions on llama.cpp. On the court's multi-hop families the graph arm scored 1 of 5, 0
of 9 and 0 of 6.

**Bar.** The auditor generates 1,000 questions per domain from the publisher keys, across one-hop, multi-hop,
count, "every X that" and "no X that" shapes. At least 95% are exact, with 0 model requests. A declined
question is a miss. A frontier agent with search runs a seeded 100 of them for the record; the promise is judged
against the key, and the agent's score is printed beside it.

**Degenerate strategy.** Generate questions the graph is known to answer. Defeated: the auditor's seed draws
them from the key, by shape, after the last engine change.

**First rung.** The 32-question contest already generated.

### 10. What no document states

**Promise.** The graph resolves who is who, keeps who asserted what and how, and derives conclusions by rule,
each with the claims it rests on.

**Today.** Derivation ran on authored notes (60 of 60). Attribution has a labelled key on llama.cpp (109 fix
statements, 14 not). Identity has never been tested against human labels here.

**Bar.** Three parts, each against a key no model wrote.
- **Identity:** justices and advocates across all oral arguments, and GitHub logins across issues and changes,
  at 0.98 precision and 0.95 recall.
- **Attribution:** 400 freshly drawn and labelled llama.cpp links at 0.90 agreement, proposals, denials and
  quotations kept apart. The 123 already labelled are in the tuned slice, and their labellers agreed on 130 of
  132, so 0.95 is not a bar that key can carry.
- **Derivation:** for every case, the majority and dissenting coalitions derived from the read opinions alone
  match the Supreme Court Database in 95% of cases, each with its receipt.

**Degenerate strategy.** Merge nobody, or derive only the easy cases. Defeated: recall is scored, and every case
is in the denominator.

**First rung.** Coalitions for the 60 cases already built.

### 11. Findings the owners confirm

**Promise.** The system finds real, previously unreported contradictions in public records, and the people who
own those records confirm them.

**Today.** Nothing of this kind has been attempted.

**Bar.** Thirty findings, ten per domain, each a contradiction between two sources or between a source and its
code, each an artifact that passes promise 6. Examples of the kinds: documentation stating what the code no
longer does; an opinion relying on a decision Congress's table lists as overruled, without saying so; a filing's
text stating a number its own tagged fact contradicts. The operator sends each one. Within 60 days at least 80%
of those sent are confirmed by the owner or by an independent expert.

**Degenerate strategy.** Send typos, or send hundreds and count the hits. Defeated: a finding is a
contradiction, screened by the auditor before it is sent, and the bar is a share of everything sent.

**First rung.** Five candidate findings on llama.cpp's documentation against its code, graded by the operator
before anything is sent.

**Why it matters most.** The key is the world. Nobody inside the program can renegotiate it.

### 12. A living record

**Promise.** The graph follows its sources, and a question asked once stays answered.

**Today.** Two revisions of one article, and one issue's parent and merge commits.

**Bar.** Ninety days unattended on live llama.cpp, new filings for the 32 companies and new opinions.
An upstream change reaches the invalidation set within an hour. One hundred standing questions are kept; each
change to an answer is delivered with the evidence that changed. The auditor's end audit finds zero stale answers
served as current and zero claims lost, and the daily cost is in proportion to the day's change.

**Degenerate strategy.** Mark everything stale every day. Defeated: promise 5's cap on extras applies each day.

**First rung.** Seven days on llama.cpp with ten standing questions.

### 13. One graph across domains

**Promise.** One graph holds the domains together, so a question can cross them.

**Today.** Each domain is a separate build.

**Bar.** At least 100 entities resolved across two or more domains and checked against outside identifiers: a
filer's CIK, a docket number, a repository. Fifty questions whose evidence chain crosses domains are
answered exactly, for example: which filings made after a decision still describe that case as pending.

**Degenerate strategy.** Count trivial links by exact name. Defeated: the outside identifier is the key, and the
questions need the link to be right.

**First rung.** Ten companies that are both a filer and a party.

### 14. Verify and rebuild without us

**Promise.** Trust does not pass through our code or our build.

**Today.** One verifier's parts exist, as scripts by the builder. No independent rebuild has been tried.

**Bar.** The pin, token and package formats are written as a spec. Someone outside the program writes a second
verifier from the spec alone, and it agrees with ours on every verdict of promise 6's test set. A rebuild from
the sources with the recorded reads gives an identical graph. A rebuild with a different reader model reports
its agreement, and every disagreement is stored as a disagreement, never settled silently.

**Degenerate strategy.** A spec that says "do what the binary does". Defeated: the second author never sees our
code.

**First rung.** A fresh session writes a verifier from a two-page draft of the spec.

### 15. On one machine

**Promise.** All of it runs on a member's computer with a local model, and no text leaves.

**Today.** The demos ran on a hosted reader. The earlier court read ran on local Flash.

**Bar.** A local reader, with the network refused, reads the court floor (60 cases, about 27 hours) and a
5-million-character slice of llama.cpp, in runs chunked under eight hours, and meets promise 8's accuracy bar on
them. Every model-free verb (query, absence, invalidation, audit) passes on the whole-record graphs with the
network refused.

**Degenerate strategy.** Pass with the hosted reader and call the local run a follow-up. Defeated: this row of
the scoreboard is its own cell.

**First rung.** The llama.cpp slice read locally and graded on the same 50 claims as promise 8's rung.

**Not promised.** A local read of a whole summit corpus. It is measured at thousands of hours.

## The claim about real work, kept apart

**Claim.** A maintainer, a lawyer and a researcher each use it for a month on their own decisions. Auditing an
answer costs them less than redoing the work, they catch the errors planted for them, and they keep using it.
This needs real people, so it needs users. No promise above waits on it.

**The stated cost today.** One case, one run per arm: update and follow-up $0.00161 for warm search against
$0.00266 for the graph (1.65 times), and with setup $0.00293 against $0.00519 (1.77 times). No winner on answer
quality. This is the cost of the capability, not what a promise is judged by.

## What has to happen in the engine

- `native-g` is on `main` as of 9d09c26d. The gate has to be seen passing there before any bar is attempted.
- Move answer records, citation checking and the audit out of study scripts into engine verbs.
- The operator's frame acts (rule 5), named here and not taken: a stored coverage record, a closed refusal set for
  the query verbs, lifetime fields on claims, a verify verb, pins on table relations.

## Order

1. Promise 4 in the query verb. It is the smallest, it is one file, and the unknown-kind miss is a plant that
   already exists.
2. Promise 2 on the delta and reindex paths.
3. Promise 6, the verify verb, once 1 and 2 give it something to reopen.
4. Promise 5, the invalidation set.
5. Promise 3, the 32-question contest.
6. Promise 7, all of it again on the second domain.

The summit does not wait for the whole floor. Its first rungs start as soon as what they depend on stands:

- Promise 8's rung (the slice read in full) and promise 10's rung (coalitions for 60 cases) depend on nothing
  above and can start now.
- Promise 11's rung (five candidate findings) needs promise 6's verify verb.
- Promise 12's rung needs promises 2 and 5.
- Promises 13, 14 and 15 follow 8.

The two most likely to fail are 8 and 11: whether a reader's error rate over a whole record is low enough to
state, and whether the graph finds anything an owner did not know. Either failing changes what the system is, so
their rungs are the ones to run early.

## Not next

- A new ontology kind without a bar. Kinds are added when a summit promise needs one.
- Another answer-quality or cost contest against search as the headline.
- More demo pages, and more authored corpora.
- A full read of a summit corpus before promise 8's rung has passed on the slice.

## When a promise keeps failing

After three numbered attempts that fail, the builder stops and the operator chooses: keep the bar, or withdraw the
promise in `EVIDENCE_LEDGER.md`, in those words. There is no third option of a smaller bar under the same name.

## The ledger and the attempts

Every change to a bar, a number, a corpus or a key after ratification, and every registered run of a bar with its
verdict, is a row in `EVIDENCE_LEDGER.md`.
