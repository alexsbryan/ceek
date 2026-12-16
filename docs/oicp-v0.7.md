# Open Inference Capabilities Protocol (OICP) — v0.7

**Version:** 0.7.0 (draft)
**Status:** An Addition, ratified 2026-10-24: the operator approved zoracite's
order c3-proof with its row P1 "as written" ("Approved"), and ratified the
matching ontology proposal on zoracite's side
(`spec/proposals/z0-derivation-timeline.md`, "Ratify"). Extends v0.6
additively; v0.6 remains the fallback path.
**License:** CC0 (public domain dedication)

v0.2 to v0.6 are commonwealth-ai's published contract documents
(`cmnwlth/docs/oicp-v0.{2..6}.md`), read in this checkout under the untracked
`upstream/` copy and never edited here. v0.7 is the first OICP revision
corpus-engine-core writes itself, so it lives in this repository's `docs/`.
Section numbers continue v0.6's.

---

## Abstract

v0.6's `verify` says, per claim, which rung decided and on which passages.
For a claim about a date, a duration, an age, an order or a count, that is
not enough to check the decision: the value the claim gets wrong is computed,
not quoted. v0.7 lets a verified claim carry its **proof**: the facts read
from the words of each passage, the readings those facts admit, the steps
that compute each reading, the policy it was decided under, and what
follows. A client can show the steps and re-solve them without a model.

As in v0.5 and v0.6, everything v0.7 adds is a serde-defaulted field or a
feature string, and **feature presence, not the version string, gates
behaviour**. The types are in `crates/oicp-types/src/verify/proof.rs`; the
laws are tests in `crates/oicp-types/tests/proof_laws.rs`.

## 2. The evidence extension, continued

### 2.1 Advertisement (additions)

| feature | meaning | requires |
|---|---|---|
| `evidence:verify_proofs` | a claim the host decided by a proof carries it, `proof` on its `VerifiedClaim` (§2.19) | `evidence:verify`, `judge` in `verify_tiers` |
| `evidence:consult` | `POST {consult_endpoint}` reads a stretch of a document as an argument against one corpus and answers with considerations (§2.20) | `evidence:text` |
| `consult:facts` | a consideration may carry `facts`, the axes its readings found, and one in `disagreed` its second reading's `second_facts` (§2.20) | `evidence:consult` |

### 2.19 Proofs

```
VerifiedClaim { … (v0.6 §2.6 and §2.15 fields) …,
                proof: Option<Proof> }      // absent: the claim encodes exactly as in v0.6
Proof         { of: Derivation,             // a timeline derivation
                operands: Vec<Span> }       // v0.5 §2.3's Span, by place
```

- **Absent is v0.6.** A claim without a proof has no `proof` member and its
  bytes are v0.6's. A host that does not advertise `evidence:verify_proofs`
  never sends one.
- **A rung of `judge`.** A proof is returned by a rung inside the `judge`
  tier. It is not a fourth tier: `VerifyTier` stays `fast | checker |
  judge`. The reference host's rung is `judge/prove` (zoracite c3-proof,
  row P2); a host names its rung in `rung` as for any other.
- **The same derivation as the client's.** `proof` is, member for member,
  zoracite's derivation encoding for a timeline (Z0 §3): `of` is the
  derivation, `operands` its operand spans. A client parses it straight into
  its own derivation type, with each operand converted as it converts a
  passage's `span`.
- **Closed sets.** Every closed set below is spelled by one table in
  `oicp_types::verify::proof` (each enum's `NAMES`). A name outside it, a
  member outside its object's shape, or a required member missing is a
  decode error for the whole claim, never a default. A client that cannot
  decode a proof treats the claim as it treats an unknown verdict kind.

- **The reference host's rung** (c3-proof, row P2b;
  `crates/ceek-serve/src/routes_oicp_verify_prove.rs`). `judge` and
  `evidence:verify_proofs` are offered only where the instrument's model
  calls are configured (its Z.ai backend, `ZAI_API_KEY`, or a recorded
  store replayed under `CEEK_PROVE_REPLAY=1`). The source is the one corpus
  the request reads, its stored texts joined in name order; more than one
  corpus is `could_not_judge`. No opinion door is asked: the caller sends
  what it wants judged. A claim holding a figure, a date or a quantity
  reaches the instrument; PL14 is checked before the reply, and a claim
  whose proof does not follow keeps no proof and is `could_not_judge`,
  naming the binding that broke. A model call that does not answer, or a
  replay holding no answer for a request, is `could_not_judge` with the
  call named.
- **The reference host's second rung, `judge/falsify`** (zoracite
  c5-facts, row F1; `crates/ceek-serve/src/falsify.rs`). Any other claim of
  the `judge` tier is read by the falsifier line over the same corpus: its
  sentence search shows the judge passages, a falsifier query's search
  rescues a claim the first reading left standing, and a contradiction
  stands only when its quote is the cited passage's words and the judge,
  shown that passage alone, contradicts again. A contradicted claim carries
  that passage as its one `evidence` member, `contradicted`; it has no
  `proof`, being a judgement of the source's words, not a computation. A
  supported claim carries the passage the judge named as backing it, its
  one `evidence` member, `supported` (PL2). A claim the library does not
  settle is `unsupported`. No wire member is
  added; the reply's `verifier` names both rungs.

#### The encoding

Members are written in JCS order, and an optional member is **absent, never
`null`**. The only `null`s are an interval's unbounded end, a date part the
words do not give, and `years`, which a timeline derivation keeps `null`.
Numbers that may be fractional (`n`, the policy's tolerances, a choice's
weights, `scale`, `width`) are exact strings, a decimal or `p/q`; never a
float. Day intervals are integers.

```
Derivation { answer: Option<Figure>,         // grade attested: the reader's answer
             combination: "path" | "count",
             conclusion: Conclusion,
             figure: Figure,                 // the claim's, with its differing readings
             policy: Policy,
             readings: Vec<Reading>,         // absent when more than policy.max_readings
             scale: Exact,                   // "1"
             second: Option<Figure>,         // grade attested: an independent second reading
             target: Target,
             terms: Vec<Term>,
             value: Option<String>,          // the source's value, in the figure's unit and written's form
             years: null }

Target     = {"kind": "date", "event"}
           | {"kind": "duration", "from", "to"}
           | {"kind": "age", "event", "person"}
           | {"kind": "order", "first", "second"}            // as the claim orders them
           | {"kind": "count", "combine": "single" | "sum" | "difference", "quantities": [String]}

Term       { operands: [u32],                // exactly one, by place in Proof.operands
             read: Read,
             reduction: "read" }
Read       { gives: Gives,
             anchor?, event?, other?, person?, quantity?: String,   // the labels its kind names
             words: String,                  // a verbatim cut of its operand's exact
             reader?: Value, verifier?: Value,                       // a value kind
             options?: [Exact],              // a link kind: the forced choice's weights
             refused?: true }                // admits nothing; no reader, verifier or options
Gives      = value kinds "date" | "offset" | "weekday" | "age" | "age_gap" | "number"
           | link kinds  "order" | "same_time" | "birth" | "occurrence"

Value      by kind:
  date     {approx: bool, day: u32|null, month: u32|null, year: i32|null}
  offset   {approx: bool, direction: "after" | "before", n: Exact, unit: Unit}
  weekday  {weekday: "monday" | … | "sunday"}
  age      {approx: bool, n: Exact}
  age_gap  {approx: bool, direction: "younger" | "older", n: Exact}
  number   {n: Exact}
Unit       = "day" | "week" | "month" | "year"

Figure     { by?: By,                        // who read it, when read rather than written
             figures?: [Figure],             // its differing readings
             hedge: "exact" | "around" | "nearly" | "over" | "at_least" | "under" | "at_most",
             rounding: "half_up" | "half_even",   // "half_up" under a timeline
             unit?: Unit,
             width: Exact,                   // "0": the policy sets the band
             written: String }               // a decimal, an ISO 8601 date reduced to what is
                                             // stated ("--05-05"), or "before" | "after"
By         = "agreed" | "reader" | "verifier" | "chosen" | "refused"

Reading    { figure: u32,                    // 0 the figure, then its figures in order
             interval?: [i64|null, i64|null],// in the target's unit; absent when not reached
             picks: [Pick],                  // one per term
             steps: [Step] }
Pick       = {"by": "agreed" | "reader" | "verifier" | "refused"}
           | {"by": "chosen", "option": u32}
Step       = {"base": i32, "edges"?: [Edge]} // a path, per placeholder year
           | {"interval", "quantity", "terms"}  // a count, per quantity
Edge       { from: String, interval: [i64|null, i64|null], terms: [u32], to: String }

Conclusion { figure: "holds" | "holds_under_a_reading" | "fails" | "fails_unconfirmed" | "undecided",
             grade?: "proved" | "proved_under_readings" | "attested" }

Policy     { age_approx, age_gap, age_gap_approx: Exact, attested_second: bool,
             bases: [i32], claim_about, claim_age_about, claim_nearly_over,
             claim_nearly_under, claim_round, floor: Exact, human: bool,
             human_relative: bool, max_readings: u32, offset_approx: Exact,
             year_cross: bool, years_apart: u32 }
```

- **Labels.** Events, persons and quantities are labels, equal or not;
  nothing reads their words. The calendar is the event `CAL` and a person's
  birth `birth:<person>`. A term names exactly the labels its kind does:
  `date` an event; `offset` an event and its anchor; `weekday` an event and,
  counted from one, an anchor; `age` an event and a person; `age_gap` a
  person and the other; `number` and `occurrence` a quantity; `order` and
  `same_time` an event and its anchor; `birth` an event and a person.
- **What a term admits.** A value both readings agree on admits one fact,
  picked `agreed`; values that differ admit the reader's (`reader`, a value
  one reading alone saw) and the verifier's (`verifier`). A link's options
  are in the order its kind fixes (an order: 0 the anchor first, 1 the event
  first; a same time, a birth or an occurrence: 0 yes, 1 not confirmed), and
  each at or above the policy's `floor` is a reading, else the best
  (`chosen`, with its `option`). A refused term's pick is `refused`.
- **Units.** An interval is in days for a date (the proleptic Gregorian
  ordinal, day 1 being 0001-01-01), a duration and an order; in whole years
  for an age; the number itself for a count. An edge's interval bounds
  `T(to) - T(from)` in days. A yearless date is placed in each of the
  policy's `bases` (non-leap 1801, leap 1804 under `c2`), and a reading's
  interval is hulled over them.
- **What is not carried.** The further results a reading gets from dates
  whose years are not read (taken one to `years_apart` years apart) and a
  duration read across a year end (`year_cross`) are re-derived from the
  facts and the policy, never stated. So are the facts themselves: a
  reading names a pick per term, and the fact is the term's.

#### The law

| Law | Statement |
|---|---|
| PL14 | A verified claim that carries a proof follows from it: every operand span dereferences to its `exact` (PL1), every read term's words lie inside its operand's `exact`, its readings are those its terms admit under its policy crossed with the figure's readings, every step re-solves from the facts it names, and its conclusion and grade are the ones that follow. The claim is `contradicted` only when the figure `fails`, and `supported` only when it `holds` or `holds_under_a_reading`. |

PL14 is held on the host by `oicp_types::verify::proof::proof_follows`
(`proof_follows(&VerifiedClaim, &BTreeMap<String, String>) -> Result<(),
Why>`): the claim and the stored texts the caller holds, by `text_sha256`.
It names the first binding that breaks, in this order: `operands`, `quote`
(an operand whose text is held is not that text's code points at its range;
one whose text is not held is judged where it is, through `text_endpoint`),
`words` (a refused term is exempt), `readings`, `arithmetic`, `conclusion`
(the conclusion, the grade or `value`), and `verdict` (the claim's own).
Everything from the readings on is re-derived from the proof's terms, figure,
policy, answer and second reading by `verify::proof::timeline::decide`, the
decision the reference host's `judge/prove` rung itself makes (zoracite
c3-proof, row P2a), so a proof follows exactly when it states what its parts
decide. Three rules of that decision the encoding above leaves implicit:

- **The figure's readings.** For an order, the readings range over the
  figure's `figures` (the orientations an independent reading of the claim
  chose) where there are any, else over the figure; for any other kind, over
  the figure and then its `figures`. At grade `attested` the answer is
  compared with the claim's own order, or with the figure unless only the
  verifier read it (`by: "verifier"`).
- **`value`.** Present when the interval names one figure in the figure's
  unit: a duration whose ends, divided by the unit's days (7, 30.4375,
  365.2425) and rounded half up, are one whole number; an age or count of
  one number; a date of one day (`--MM-DD` when no year was read; at grade
  `attested`, the answer's day as written); an order's `before` or `after`.
- **An occurrence** is one instance per operand: steps quoting the same
  words share one.

The grades are not tiers. `proved` is one result that reaches the target
with no value one reading alone saw on its steps; `proved_under_readings` is
the first result reaching with more than one result or such a value;
`attested` is no reading reaching and the reader's answer standing, compared
with the figure in the open. A `fails` conclusion at `attested` also needs an
independent second reading that fails too (`policy.attested_second`).

### 2.20 Consult

corpus-engine-core's own (zoracite order c7-interlocutor, I2; zoracite's
ontology Z1). A writer's document and a stretch of it go in; the corpus's
considerations come out: passages that bear on the question a step of the
stretch works on, each with how it bears and whose view it gives. The types
are in `crates/oicp-types/src/consult.rs`.

```
ConsultRequest  { text, stretch?: {start, end}, corpora: [one corpus],
                  keep?: {face, cite}, disagreed?: bool, trace?: bool,
                  facts?: bool }                              // consult:facts
ConsultResponse { considerations: [Consideration], withheld,
                  disagreed?: [Consideration], unquoted,
                  unevidenced?: u64, unknown_stance?: u64,
                  unread?: [{step: {start, end}, reason}],
                  corpora_unavailable?, consulter, usage: {calls, tokens_in, tokens_out},
                  trace?: [StepTrace],
                  stages?: [{stage, calls, tokens_in, tokens_out, latency_s}],
                  revs?: {truth, volume} }                    // consult:facts
Consideration   { step: {start, end}, span: Span, relation?, stance?, party?,
                  words: {consider, why}, strength?: u8,
                  second?: {relation, stance},
                  facts?: Facts, second_facts?: Facts,       // consult:facts
                  provenance?: [Provenance] }
relation ∈ supports | nuances | answers_otherwise | is_source | contradicts
stance   ∈ author | reported | rebutted | character
Facts    { bearing, holding?, evidence?: {step: {start, end}, passage: {start, end}},
           limit?: {start, end}, voice, source?: bool, verified?,
           p_right?: {p, calibration: {consulter_rev, truth_rev?, fit_set, judge}} }
bearing  ∈ unrelated | same_subject | another_side | same_point | not_same_point
holding  ∈ fully | part | negation | other_answer
voice    ∈ author | reported | rebutted | character | paratext
verified ∈ "confirmed" | "disagreed" | {"falsified": {"span": {start, end}}} | "could_not_judge"
StepTrace    { step: {start, end}, heading?, thesis?, kind?,
               annotation?: {question?, claim?, qualifiers?: [string], names?: [string]},
               before?, after?, queries: [string], passages: [PassageTrace] }
PassageTrace { doc, title?, window: {start, end}, text, stage,
               screen?: {speaks, says?, quote?}, shown?,
               relate?: ReadingTrace,
               keep?: {group: "facing" | "cited", rank, kept},
               first?: {relation, stance}, strength?: u8,
               quote?: {start, end}, limit?: {start, end}, limited?: {start, end},
               second?: {relation, stance}, second_reading?: ReadingTrace,
               words?: {consider?: [string], why?: [string], struck?},
               why?, facts?: Facts, provenance?: [Provenance] }
Provenance   { stage, adapter, rev, calls?, tokens_in?, tokens_out?, why? }
ReadingTrace { speaks?: bool, relation?, stance?, party?, limit?, limited?,
               consider?, why?, strength?: u8 }
stage    ∈ over_cap | read | spoke | unevidenced | unknown_stance | unquoted
           | related | cut | withheld | shown
```

- **A step** is a paragraph of the document, or a list item apart, under its
  heading. A stretch reads the steps it overlaps. Ranges are code points of
  `text`.
- **How a step is searched and read.** A model maps each section's steps
  (the question each works on) and writes up to three queries for each;
  a heading or a transition is not searched, and any other step is, a step
  the map gave no queries by its own sentences alone. The
  corpus's sentence search is asked those queries, then each of the step's
  own sentences of at least six words not already among them (cut as the
  corpus's texts are), for 16 hits each. The hits are taken in turns by
  rank (every query's best, then every query's second, ...), each widened
  to its paragraph, overlapping windows of one text read once, and the
  first 48 are read. A reader screens them 8 to a call, the calls run
  together, for whether each bears on what the step says (backs it or is
  its source, or pushes back on it), leaning to pass when unsure; it is
  not given the question the map wrote for the step. Each that passes is
  related on its own, asked after the step's question, and those kept
  take the second reading.
- **A consideration's span** is cut on whole sentences of a stored text of
  the corpus, so `GET {text_endpoint}` reads it back.
- **Its relation and stance are attested.** A reading gave them, and an
  independent second reading, on another endpoint and blind to the first,
  agreed. A disagreement is never among the considerations; it is counted
  in `withheld`. A reading whose relation or stance the host does not know
  is never returned, and a stance it does not know is never read as the
  author's. A quotation the reading gave that is not in its passage,
  typography aside, is dropped and counted in `unquoted`. `strength` is the
  first reading's, when it gave one.
- **`tests_edge` is folded into `nuances`** (zoracite c11, 2026-10-31): the
  host never sends it, and reads it, from a reading or a record, as
  `nuances`. The readings' prompts still name it until their answers are
  next recorded.
- **A relation never says a passage backs more than it does.** Both
  readings ask the relation by questions in order, stopping at the first
  yes: `contradicts`, `answers_otherwise`, then whether the passage says
  less than the step or accepts it only with a limit the step leaves out
  (`tests_edge` on a qualifier the step depends on, `nuances` otherwise,
  both read as `nuances`),
  then `is_source`, and `supports` last. A passage that limits the step is
  labelled by the limit even when it is the step's source: `is_source` and
  `supports` are for a passage that says at least what the step says.
- **A pushback carries its evidence.** A reading whose relation pushes
  back (`contradicts`, `answers_otherwise`, `nuances`) gives
  `limit`, the passage's own words that do it, and `limited`, the step's
  own words they push back on; the host finds each verbatim, typography and
  white space aside as a quotation is, `limit` in the passage's window and
  `limited` in the step. A first reading that pushes back without both
  found is not related, and is counted in `unevidenced`; a second reading
  that does so is no agreement, and the passage is withheld. A first
  reading whose stance the host does not know could not be judged: it is
  counted in `unknown_stance`, takes no place in `keep`, and its stance is
  never read as one the host knows. No label is ever changed by the host.
- **What to show from both readings is the client's.** With
  `disagreed: true`, the reply's `disagreed` lists each withheld passage
  whose second reading spoke and gave a relation and a stance the host
  knows, but not the first's: `relation` and `stance` are the first
  reading's, `second` the second's, and its words are checked as an
  agreement's are. Each is still counted in `withheld`. Without it the
  list is absent and no words are checked for them. `keep` replaces the
  host's own count of passages a step keeps for the second reading: those
  that face the step (nuances, answers otherwise, tests its edge,
  contradicts) and those that would be cited (supports, is the source).
- **What was not read is said.** A step whose reading needed a model call
  that failed (after its retries) is listed in `unread` with the call's
  reason: what the corpus holds for it is unknown, not nothing. A failed
  call is never read as a passage that did not speak, nor a failed second
  reading as a disagreement.
- **The facts, behind `consult:facts`** (zoracite c12-stages-facts; its
  orders/c11-fundamentals ARCHITECTURE §2a and §7). A consideration may
  carry `facts`: what its readings found, one closed question per axis,
  each independent of the others. `bearing` is how far the passage bears on
  the step; `holding`, at `another_side` or `same_point` only, how it holds
  that point; `evidence` the step's words (code points of `text`) and the
  passage's (code points of its stored text) that show it; `limit` the
  passage's words stating a limit, condition or exception on that point,
  absent when it states none; `voice` whose view it gives; `source` whether
  it is of the work the step names, quotes or adapts, when decided;
  `verified` what an independent check of the facts found; `p_right` the
  calibrated probability that they are right, with what it was calibrated
  on. A consideration in `disagreed` may carry its second reading's
  `second_facts`. **The host names no relation from the facts**: the facts
  are the platform's, and what they are shown as is the client's. A value
  outside an axis is a decode error for the consideration, never a default.
  **Absent is as before:** a consideration without them has no `facts`
  member and its bytes are what they were, and a host that does not
  advertise `consult:facts` never sends one. `relation` and `stance` are
  always present on a consideration without `facts`. The reference host
  advertises `consult:facts` when its host configuration composes the
  facts profile (`CEEK_CONSULT_PROFILE=facts`; zoracite
  c12-stages-skeleton, its `spec/CONSULT.md`):
  - every consideration carries `facts`. `not_same_point` is the coarse
    bearing of a reading that asks only whether a passage is on the step's
    point: a fact never claims more resolution than its reading has.
    `verified` absent is "not checked" (cut by the keep's budget); a
    second reading whose call failed is "could not judge", never absent;
    `disagreed` says the second reading found other facts, carried in
    `second_facts`, and is never "could not judge". `source` absent is
    "unknown". `evidence` is absent where the reading paired nothing;
  - `relation` is the compatibility table's projection of the facts for a
    client that reads none (`supports`; `contradicts` for a negation on the
    same point), absent where the facts define none, and `stance` the
    voice where it is a stance, absent for paratext. The table's rows are
    kept in `crates/oicp-types/fixtures/consult_facts_labels.json`, facts
    → relation or `null`, for a client's own projection to be held to;
  - a request with `facts: true` (a client that reads `consult:facts`) is
    given every consideration whose facts were found, whatever its
    relation and its verification, cut ones not checked; one without it is
    given only a consideration with a relation that the second reading
    confirmed, the rest withheld and counted;
  - the reply's `revs` names the **truth rev** (the truth-relevant stages'
    adapters, prompts, models, the constants their readings depend on, the
    compatibility table and the code's own source content) and the
    **volume rev** (what only moves how much is read), and a calibration
    names the truth rev it holds for (`truth_rev`): a volume change never
    uncalibrates a fact.

  The profile, each stage's adapter and every number it reads by are the
  host's; a request names none of them.
- **Provenance** (zoracite c12-stages-skeleton). Under the facts profile a
  consideration, and in the trace every passage, carries one entry per
  stage it reached, in the host's graph order: the stage, the adapter the
  host chose and its rev, what that stage's calls for it cost, and on the
  stage that stopped it, `why` (the trace's own). A traced reply carries
  `stages`: every model call names its stage, and each stage's calls,
  tokens and recorded latency are summed there. A host whose profile keeps
  no provenance sends none, and its bytes are what they were.
- **Its words are model text.** Each statement is checked against the
  passage and the writer's text, and struck by deletion only: a kept piece
  that is not verbatim in what was said is refused. Either may be empty.
- **A consideration never says the writer is wrong.** It carries no verdict
  and no severity. `contradicts` says the passage and the step cannot both
  be true, and nothing more.
- **The trace is a bench's replay log,** optional and additive: a client
  never needs it, and without `trace: true` the request, the model calls
  and the reply are what they were. With it, `trace` holds one row per step
  read, in the document's order, including a step that read nothing (a
  heading or a transition, no queries, a failed call): `queries` are those
  searched, and `passages` each passage its hits gave, overlapping windows
  of one text once, in the order its reader was shown them, then those
  beyond the cap. `doc` is the stored text's `text_sha256`, `title` the
  title the reader was shown, `window` the hit's paragraph in its code
  points (cut on whole sentences when long), and `text` the window as the
  reader saw it.
- **The trace carries each stage's input and output.** `heading`, `thesis`,
  `before` and `after` are the step's frame as the reader was shown it;
  `annotation` is the map's `question`, `claim`, `qualifiers` and `names`
  for the step; `kind` is what the map made of it. `screen` is the screen's
  decision (`speaks`, `says`, `quote`), `shown` the passage as the reader
  saw it with the quote between `>>>` and `<<<`, `relate` the first reading
  as the model gave it, `keep` where it stood in its step's keep (`facing` or
  `cited`, its rank, whether it was kept), `second_reading` the second
  reading as the model gave it, and `words` the words check's kept pieces
  and struck count. `first` is the first reading's parsed relation and
  stance, `strength` its strength, `quote` where the screen's quotation
  stands in the stored text, `limit` and `limited` where a pushback first
  reading's evidence stands when found (the passage's words in the stored
  text, the step's in `text`, the writer's document), and `second` the second
  reading's parsed relation and stance when it spoke in terms the host
  knows and, pushing back, pointed to its evidence. The raw fields are the
  model's own words, never the host's reading of them: a bench can replay a
  stage on them, change one prompt or model, and compare the next stage's
  output without running the whole consult. `stage` is the furthest the
  passage got:
  - `over_cap`: beyond the 48 passages a step's reader is shown; never
    read;
  - `read`: shown the screen, which did not pass it (or whose call for its
    8 failed, the step then `unread`; the other calls' answers
    still count);
  - `spoke`: the screen passed it; relating it gave no relation the
    host knows, or its call failed;
  - `unevidenced`: relating it pushed back without both its words and the
    step's found (counted in `unevidenced`);
  - `unknown_stance`: relating it gave a stance the host does not know
    (counted in `unknown_stance`);
  - `unquoted`: its quotation was not found in it (counted in `unquoted`);
  - `related`: related and kept, its second reading's call failed (the step
    then `unread`);
  - `cut`: related, and cut by `keep`;
  - `withheld`: the second reading disagreed, did not speak, gave terms
    the host does not know, or pushed back without its evidence found
    (counted in `withheld`);
  - `shown`: among the considerations. A failed words check strikes the
    words, never the consideration, so it is no stage.
- **Refusals,** each as `{"error": "<reason>"}`:
  - `empty text` (400);
  - `stretch outside the text` (400);
  - `consult reads one corpus` (422);
  - `consult not configured` (503), when the host has no consult models;
  - `consult failed: the sentence search did not run: <why>` (502), when
    the corpus cannot be searched: no hits would read as a corpus with
    nothing to say.

  A host offers `evidence:consult` only when its models are configured.
  It names them in `consulter`, never by default:
  `consult cheap=<endpoint> reader=<endpoint> second=<endpoint> rev=<12 hex>`,
  each endpoint as configured (`zai/<model>` or `chat/<model>`, and
  `calls=live` or `calls=replay`), and `rev` the first 12 hex of the
  sha256 of the prompts' bytes and of each constant reading depends on
  (the hits per query, the read cap, the screen's width, the sentence
  length searched, the window, the context, the keep, the retries, the
  token budgets). It is fixed when the host starts, which logs it, and
  every reply names the same: a change of prompt or constant changes it,
  and nothing a call returns does.

## 6. Conformance (additions)

`crates/oicp-types/tests/proof_laws.rs`:

| Law | Test |
|---|---|
| V1, a claim without a proof is v0.6's bytes | `v1_a_claim_without_a_proof_encodes_exactly_as_v0_6` (the fixture was encoded at 947693c, before v0.7) |
| V2, a proof reads back as it was encoded | `v2_a_proof_reads_back_as_it_was_encoded` (every target kind, every `gives`, every pick, every conclusion and grade) |
| V3, one spelling table per closed set; out of shape is refused | `v3_every_closed_set_is_spelled_by_its_one_table_and_an_unknown_name_is_refused`, `v3_a_proof_out_of_shape_is_refused_never_defaulted` |
| PL14 | `pl14_a_verified_claim_follows_from_its_proof` (fixture 0 and a tampered copy per binding); `crates/ceek-serve/tests/prove_equivalence.rs` judges every proof the instrument builds from the development runs |

`crates/ceek-serve/tests/main/oicp_consult_e2e.rs`, over a recorded run on an
invented library: every consideration's span is cut on its stored text and
on whole sentences, every step is a stretch of the document, the replay
reaches no network, and each refusal is named.

## 7. Backward compatibility

A v0.6 client reading a v0.7 reply ignores `proof` (serde ignores unknown
members on `VerifiedClaim`). A v0.7 client reading a v0.6 reply finds no
`proof`, and every claim decodes as before. Nothing in v0.6 changes meaning.
`consult` is a new route and `consult_endpoint` an optional member of
`EvidenceEndpoints`: a client that does not know them reads the manifest as
before.
