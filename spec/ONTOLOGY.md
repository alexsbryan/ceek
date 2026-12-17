# The campaign ontology — what exists, what it is, how it changes

> Draft at S0. `quality/laws.toml` is the record of the laws; this table is
> rendered from it at S2 (`cargo xtask laws --write`) and never edited by
> hand after that.

## 0. The change rule

The **frame** is what something outside the crate depends on, or what a
person must decide: the roles and dependencies (`quality/ROLES.toml`,
`quality/DOORS.tsv`), the closed sets (states, events, refusals, verdicts,
custodies, source kinds, pass states, query kinds), the tokens, the verbs,
the config keys, the protocol, the laws' statements and the gates.

An **extrusion** fills the frame; its diff must classify as **Fill** and
needs no act. A **Law** fills a Held-by cell; it needs no act. An
**Addition** or **Alteration** adds a closed-set variant, a token, a verb,
a config key, a wire field or a law; it needs the operator's frame act. An
**Architecture** change adds a crate, a role, an edge or a door; it needs
the operator's act. A core change after `core-v1` is an invariant fix or a
compatibility-versioned amendment, not a feature.

## 1. What exists

Two systems, one protocol, one campaign repository:

- **U** (`u-core`, `u-index`, `u-read`, `u-source`, `u-pass-document`,
  `u-serve`, `u-cli`) — the corpus language, the stores, the source and
  the passes.
- **DR** (`dr-wire`, `dr-core`, `dr-live`, `dr-serve`, `dr-cli`) — the
  research loop, the gate and the report.
- **The protocol** (`corpus-protocol`) — the shared language; the only
  crate both systems may reach.
- **The gates** (`xtask`) — roles, names, notbuilt; laws, freeze, change,
  reds and plants at S2.

## 2. Identity

| Thing | Identity | Notes |
|---|---|---|
| Corpus | `CorpusId`: the recipe hash, embed space and ontology version | Content, never a counter |
| Chunk | `ChunkId` and its content hash | Stable; a renumbering rebuild refuses |
| Record | `RecordId`; the typed value over the ontology | Derived from chunks; cites them |
| Recipe | `RecipeHash`; the schema/version | The one config; U's |
| Run | `RunId`; the charter hash | DR's; the run dir is its state |
| Report | `ReportRef`; the run and the corpus refs | DR's; the claims carry verdicts |
| Prebuilt | the manifest, sha and embed model | The same corpus |

## 3. Lifecycles

**Corpus.** `open` a `CorpusRef` → validate the recipe/embed/ontology →
build/ingest → search/read → enrich (a pass, checkpointed) → snapshot →
install/verify. A new recipe or embed is a new corpus.

**Run.** charter → evidence/acquisition/gap rounds → claims → the local
gate → report → package. A resume replays from the checkpoints; a
different host refuses.

## 4. The laws

The statements are `quality/laws.toml`; the detailed matrix is
`docs/GATES.md`. Each Held-by is `(to build)` at S0.

| Law | The statement in one line |
|---|---|
| L1 | A corpus is its recipe; a missing or edited recipe refuses. |
| L2 | The embed space is stamped; the prebuilt verifies manifesto/sha/embed; a mismatch refuses. |
| L3 | Chunk ids/hashes are stable; the index/records are derived; a record cites its chunk; a renumber refuses. |
| L4 | The ontology is data; unknown versions/fields refuse; every record carries value/derived/provenance/custody. |
| L5 | A pass is the one extension; it registers, runs and checkpoints; it never writes a verdict. |
| L6 | The query is read-only; the answer is model-stamped; publishing releases only public-web/granted custody. |
| L7 | The corpus is local and portable; no missing input is defaulted. |
| L8 | The charter is frozen; every boundary writes an artifact; the run dir is the only state. |
| L9 | No claim without a verdict; a pass needs a citation; a failed/could-not-judge/never-ran is shown. |
| L10 | The judge is local; the writer is not the judge; consent is the only egress key. |
| L11 | The report names its corpus/ontology/model/consent/parent; a run never builds a corpus; a resume refuses a different host. |
| L12 | Citations resolve in the named corpus version; the report and corpus stay separate; changes are new versions. |
| L13 | The DR never parses a recipe; the U never reads a run dir; the protocol is the only shared code; the stores are separate. |

### 4.1 Closed-world elimination (an Addition, ratified 2026-10-23)

> **RATIFIED 2026-10-23** by the operator's frame act ("Yes let's
> ratify"), after the fold was checked against the reference it ports:
> zoracite's `finite.py` over the same statements decided every card the same,
> 378 of 378 across 18 transcripts' cached reads (zoracite ba2ec825,
> `platform/equiv.py`). Drafted on branch `stage1/eliminate` for zoracite's
> order c1-eliminate (rows PE0-PE2); it adds closed-set members, config keys,
> a wire field and laws, so under §0 it is an **Addition**. The rows in
> `quality/laws.toml` carry `status = "ratified"`.

What it adds:

- **Closed-set members.** The fold registry gains `eliminate`
  (`FoldBy::Eliminate`); a metadata source's readers gain `field`
  (`FieldReader::Field`, the name of the field a record was named in).
- **Config keys.** `[enrichment.ontology.folds.eliminate]`: `claim_kind`,
  `value`, `values`, `polarity = { field, is, is_not, one_of? }`, `group?`,
  `exactly`, `count = { claim_kind, n, among, subject_field, whole? }`, each
  table `deny_unknown_fields`.
- **Wire field.** `eliminate` on a line of `derived_decisions.jsonl`
  (`DerivedEliminateAudit`: rule fingerprint, world, basis claims, support,
  eliminated, history, reasons).

The laws, each held by a test in
`crates/corpus-engine/src/enrichment/atlas/resolution_derived/eliminate_laws_tests.rs`
(watched red on a plant before it counted):

| Law | The statement in one line |
|---|---|
| E1 | Elimination happens only within one document's closed world, its declared records of the subjects' and the values' types; a subject in no such world, or in a world with no subjects or no values, is pending and counted. |
| E2 | An unknown is never a negative: a field the source does not support is no fact, and a one-of group or a count it might change is set aside. |
| E3 | Every outcome cites the statements it rests on, each with its quote, and its support is minimal: no statement of it can be dropped and the outcome still follow (minimal by deletion, not the smallest such set). |
| E4 | A conflict is typed and names its statements; nothing is dropped to make a world consistent, and no value is written. |
| E5 | The fold is deterministic and calls no model: the same statements in any order give the same lines. |
| E6 | The polarity's words are the recipe's and the fact kinds are code's: other words give the same outcomes. |
| E7 | The result is derived, never a decision: a decided subject's record holds its value beside its derivation, an undecided one holds none. |

### 4.2 The proof on the wire (an Addition, ratified 2026-10-24)

> **RATIFIED 2026-10-24** by the operator's approval of zoracite's order
> c3-proof ("Approved": P1 and Z0 "ratified as written"), with the matching
> ontology proposal on zoracite's side ratified the same day
> (`spec/proposals/z0-derivation-timeline.md`, "Ratify"). Row P1 of that
> order. It adds a wire field, closed sets and laws, so under §0 it is an
> **Addition**. The rows in `quality/laws.toml` carry `status = "ratified"`.

What it adds (`docs/oicp-v0.7.md` §2.19, `oicp_types::verify::proof`):

- **Wire field.** `proof` on a verified claim (`VerifiedClaim::proof`),
  absent unless the claim was decided by a proof, and the feature
  `evidence:verify_proofs`. A proof is returned by a rung inside the `judge`
  tier; `VerifyTier` stays closed at three.
- **Closed sets**, each spelled by one table: the combination (`path`,
  `count`), the reduction (`read`), the target kind, a count's combine, what
  a term gives, the unit, an offset's and an age gap's direction, the
  weekday, who read a fact (`agreed`, `reader`, `verifier`, `chosen`,
  `refused`), the hedge, the rounding, the conclusion and the grade.

The laws, each held by a test in `crates/oicp-types/tests/proof_laws.rs`
(V1-V3 watched red on a plant before they counted):

| Law | The statement in one line |
|---|---|
| V1 | A verified claim without a proof encodes exactly as in v0.6, byte for byte. |
| V2 | A proof reads back as it was encoded, alone and on its claim. |
| V3 | Every closed set of a proof is spelled by one table; a name outside it, a member outside its object's shape or a missing one is refused, never defaulted. |
| PL14 | A verified claim that carries a proof follows from it: its words lie inside their operands' quotes, its readings are those its terms admit, every step re-solves, and its conclusion and grade are the ones that follow; it is contradicted only when the figure fails, and supported only when it holds or holds under a reading. Held since P2a (`proof_follows`). |

### 4.3 Membership over time (an Addition, approved 2026-11-25)

> **APPROVED 2026-11-25** by the operator's frame act ("Approve"), for
> promise 10's coalitions (`docs/EVIDENCE_BARS.md` §8, rung 10). It adds a
> config key, a closed-set member and laws, so under §0 it is an
> **Addition**. Drafted before any code; the laws' rows go into
> `quality/laws.toml` with the change that holds them.

Why: who held a seat or a title on a date is a fact the papers lean on and
do not state. "THE CHIEF JUSTICE, MR. JUSTICE BLACK and MR. JUSTICE DOUGLAS
dissent" names a person only through the date; an opinion of the Court
speaks for every justice then sitting who is not noted otherwise, and the
papers never list them. Measured on the court floor (floor-p3-v1, the
Court's own service dates): 49 of 60 cases' coalitions follow from what the
papers state plus the bench; 6 of the 11 misses are a Chief Justice's vote
that names no one.

What it adds:

- **Config key.** `[[enrichment.ontology.tenures]]`: a table of terms, each
  row a holder, a seat or title, and the dates it was held. `table` (a CSV
  beside the recipe, by path and sha256), `holder` (the declared type of the
  holders) and `holder_key` (the table column holding the holder's identity
  value), `role`, `from`, `to` (`present` for an open term), `titles` (a
  role's name and the forms that name its holder in a paper), and `date`
  (the document field that dates a paper).
- **Two keys found while building (2026-11-25), within the same approved act.**
  `stated`: a paper's dates are every date it gives, its `date` field and each
  date its own text states in the "Decided <date>" form; two dates that seat
  different holders or benches refuse (on the court floor the field is not the
  decision date in 15 of 60 cases, and 1971-009's would seat Powell and
  Rehnquist, sworn after the decision). `[bench]`: which claim kinds and
  fields the derivation reads (the vote, its member and side, the opinion of
  the Court and the side it gives, and took-no-part), since code knows none of
  a recipe's names.
- **Two uses, one table.**
  1. *A title names its holder on the paper's date.* A reading whose name is
     one of a title's forms resolves to the one holder of that title on its
     document's date: none or several is refused with the count.
  2. *The bench is a closed world.* The holders sitting on a case's date,
     less each one a paper of the case states took no part, are the case's
     members; the derived coalition gives each member a side.
- **Closed-set member, the answer word** (operator's frame act, 2026-11-25,
  "Approve"). `ontology query`'s answer gains `derived` beside `stated`,
  `searched, not found` and `not searched`: an answer every row of which rests
  only on statements the bench derived says so, never `stated`; in a mixed
  answer each derived citation carries `derived: true` and `answer_why` counts
  them.
- **Closed-set member.** A derivation kind `bench`, whose line on
  `derived_decisions.jsonl` cites, per member: the tenure row, the statements
  it rests on, and the case's coverage.

The laws:

| Law | The statement in one line |
|---|---|
| T1 | A title resolves only through the table and the paper's own date: no date, no row, or two holders is refused with its reason; nothing is minted. |
| T2 | A member's side is stated or derived. Stated: a statement of the case gives it. Derived: the opinion of the Court speaks for the bench, and every document of the case was judged (read or nothing applicable) and none states otherwise for that member; this is "searched, not found", never "not searched" (E2 holds: an unknown is no negative). |
| T3 | A case with any document not judged derives no side for anyone not stated, and says so with the count. Where every statement kind of the bench is read only by its rules (4.4, of which this is a consequence, not a new act), a document is judged for them when their rules read its text, and the coverage lists the documents the rules read with the reader's own verdicts beside; one such a kind admits whose text the rules could not read (not loaded, empty, or admitted by no rule's `documents`) leaves the case unsearched. |
| T4 | Every derived side cites the tenure row, the opinion of the Court and the coverage record it rests on; a stated side cites its statement. |
| T5 | The derivation is deterministic and calls no model. |

**What a resolution rests on (receipts, promise 5; a Fill of T1 and T4, no
new act).** A derived side's receipt (`__derived_by_bench`) names every text
it rests on with its sha256 (`rests_on`) and, for each seat, the lookup of
the table's holder among the records by identity value with the records it
matched (`lookups`). A read statement's reference that fell past its own
document (a title's holder, or the records any document's metadata
projected, by identity value or by a name a document gives) keeps each such
lookup under `__resolve_lookups`, by attribute: the type, how it matched
(`identity`, `sourced`, `name`), the folded key and the records matched,
none for an absence. A lookup inside the statement's own document is not
written: it changes only with the document. `ceek-enrich invalidated` runs
the same lookups over the records the current documents' metadata projects
and puts a record whose lookup now matches another set in the invalidation
set. A derived side cites the coverage it rests on. Where every statement
kind of the bench is read only by its rules, that is the rules' reads
(`coverage.rules`), and the reader's verdicts T3 keeps beside them stand on
the subject's line, not under the side, so a reader's later read of a paper
changes no side. Where the reader still reads a kind, the side cites the
reader's verdict on each paper naming its subject too (`coverage.reader`,
by class: `judged` for `read` or `nothing applicable`, `not judged` for
`could not judge` or `not read`, `no read` for a paper whose window holds
no read at all), and `invalidated` puts it in the set when a paper's class
in the store's reads now differs, or when it recorded `no read` of one,
which the next extract fills. A rule reads a paper's text whether or not a
reader's read of its window failed: its statements are kept, in a section
no reader judged, and never dropped (failing input: court/p5-chain's base,
where four dissents read by rule in a failed window were dropped while the
bench counted the paper as read by its rules, and derived the four into the
majority; ledger row 12).

**A derived side's pin is its receipt set (ledger row 50 (2a), a Fill of T4
and promise 1; no closed-set member or key).** No paper states a derived
side, so its pin (`__document_read_pin`) holds no span and no `range`
reason, but `receipts`: the ids of the statements of the opinion of the
Court it rests on. It counts as pinned only when every receipt is a claim
whose own span reopens to its quote; `ceek-enrich verify` opens each in its
place, and a receipt that is missing or has no span of its own is `cannot be
reopened`, one whose span holds other words `wrong span`
(`docs/VERIFY_SPEC.md`, "Derived claims").

### 4.4 A kind read only by its rules (an Addition, approved 2026-11-25)

> **APPROVED 2026-11-25** by the operator's frame act ("Approve"), for
> promise 10's coalitions. It adds a config key and a closed-set member, so
> under §0 it is an **Addition**.

Why: some statements are made only in fixed forms (an opinion's heading, a
syllabus line, the Court's closing note), and a rule reads those exactly,
member by member. The window reader reads the same sentences again and often
names no member, and an unnamed reading is an unknown that blocks the
case's bench (T2, E2). On the court floor the reader's readings capped the
derivable coalitions at 40 to 47 of 60 over two reads.

What it adds:

- **Config key.** `read_by = "rules"` on a claim type (absent: the reader and
  the rules, as now). The window reader is not offered the kind, and RESOLVE
  refuses a reader-read claim of it, each refusal recorded with its kind and
  words; a rule-read claim is kept.
- **Closed-set member.** The failure kind for that refusal.

The law: R1. A kind read only by its rules holds no claim the reader read,
and every such claim the reader wrote is recorded as refused, never dropped
silently.

### 4.5 Two readers' disagreements (an Addition, approved 2026-11-26)

> **APPROVED 2026-11-26** by the operator's frame act, for promise 14's
> disagreement records. It adds a verb, a record kind, a closed set and laws,
> so under §0 it is an **Addition**. The laws' rows are in
> `quality/laws.toml` with the change that holds them.

Why: a second reader's read of the same windows is evidence about the first
only when the two are laid side by side, claim by claim: which claims both
made, which only one made, and what the other did with that window. Without
it a second read is a second graph, and nothing says where the two part.

What it adds:

- **Verb.** `ceek-enrich disagreements <corpus> --against <store-dir>
  [--json]`, model-free. It compares this store's claims (reader B) with the
  other store's (reader A), built from the same source snapshot, recipe and
  binary, and refuses, naming what differs, when the source snapshot, the
  recipe hash or the window list (each window's id and chunks) differs. The
  recipe hash is the one an install from layers stamped, else that of the
  recipe registered under the store's data root.
- **Shared.** A claim is shared when both reads hold a claim with the same
  document (`__document_read_pin.document` and `text_sha256`), the same
  kind, the same resolved subject and other ends (the records the kind's
  declared `ref` attributes resolved to), and quotes whose pinned spans
  overlap; spans that only touch do not. Each claim pairs at most once, by
  greatest overlap, then by claim id. A side the bench derived is compared
  by its conclusion and grounding (the next item). Only a claim with no
  pinned span that the bench did not derive (a pin that gave a reason) has
  nothing to compare: it is counted as not compared, by kind, in the head,
  never paired, never recorded.
- **Derived sides** (the operator's extension of this Addition, approved
  2026-11-26: derived claims are compared too). A derived side's
  *conclusion* is its kind, subject (the case), member (its other ends) and
  side; its *grounding* is the documents its receipt rests on: the opinion
  of the Court's documents (`court`) and the documents rested on
  (`rests_on`), each a set by document id and text sha256, the two kept
  apart. The documents rested on include the opinion's own, so their union
  would hide a side grounded in another opinion of the Court: on the court
  floor each reader's 90 unpaired derived sides (ledger row 14) rest on
  equal `rests_on` sets and differ only in the opinion's document. Two
  derived sides are shared when conclusion and grounding are equal: no
  record (D1). The same conclusion on another grounding is unshared on both
  sides, each recorded `derived on other papers`, naming both groundings
  and the partner. A conclusion the other did not derive is recorded `not
  derived by the other`, naming what the other has for that subject and
  member (`other_has`: its other sides of the kind, derived or stated; its
  bench line's outcome, reasons and the member's place on it; or nothing).
  Pairing is one to one within a conclusion: equal groundings first, then
  the rest, each in claim id order, A's then B's.
- **Record kind `disagreement`.** One line per unshared claim in
  `indexes/<corpus>/atlas/disagreements.jsonl`, beside
  `derived_decisions.jsonl`, after one head line. Each names the claim (its
  id in the store that holds it, kind, subject, other ends, quote, pin);
  `held_by`, `A` or `B`; the window (its chapter id and its document ids);
  both readers' identities on that window (each recorded answer to the
  window's question: its key, the model that answered it as AnsweredBy, the
  server as ServedBy); and the other reader's outcome on that window.
- **Closed set, the other's outcome.** `not stated by the other` (it read
  the window, and its read of the claim's document was read or nothing
  applicable), `other read failed` (its read of the window failed, or could
  not judge the claim's document), `other not read` (it never read the
  window, or its read did not reach the document), for a read claim; `not
  derived by the other` and `derived on other papers`, for a derived side
  (the item above). The reason rides beside it as `other_why`.
- **Head line** (`disagreements_head`): claims shared, held only by A, only
  by B, by kind and by window; the derived sides apart (`derived`: shared,
  and each side's unshared by outcome, by kind); each reader's chat model, store, atoms sha256,
  windows read and failed, and windows whose question no recorded answer
  holds. The window's question keys are composed as the read composed them
  (`document_read::question_keys`), so the verb is run under the read's
  window settings (`SOVEREIGN_WINDOW_SCHEMA` and the rest); a window whose
  key no answer holds is counted, and its record says so, never matched by
  anything looser.
- **Publish.** `publish` carries the file as
  `ontology/disagreements/disagreements.jsonl` (layer `disagreements`), beside
  the families, not as one; a file whose head compared other atoms than the
  atlas holds is refused, not shipped. A rebuild makes no family of a
  directory with no shard, so the package installs.

The laws:

| Law | The statement in one line |
|---|---|
| D1 | One disagreement record for every unshared claim, none for a shared one; a claim pairs at most once, and spans that only touch are not shared. |
| D2 | The comparison settles nothing into the graph: the graph is B's alone, its atoms and edges are never written, and the records sit beside it. |

### 4.6 A kind read pair by pair (an Addition, approved 2026-11-29)

> **BUILT 2026-11-29** under the operator's approval of the pair reader's
> build and of up to $3 of hosted reading (2026-11-29). It adds a config key
> and a claim attribute, so under §0 it is an **Addition**.
>
> **APPROVED 2026-11-29** by the operator's frame act ("Approve, run attempt
> 3"), after promise 3's attempt 2 on llama.cpp (ledger row 31) and the
> store-recall fix frozen at c3a15d1c. The act covers every key this section
> lists: `pairs` (`other`, `answer`), `pairs.forms`, the bare reference line
> numbered with the sentence before it, and the claim attribute
> `__read_by_pair`.

Why: asked to find the fixes in a window of an issue thread, the window
reader wrote fix claims for contrary, mention, prerequisite, first-bad-commit
and build-hash sentences (the llama.cpp CUDA slice, read-v7 chunk 1: 53 new
links, 28 not fixes; `quality/evidence-studies/llama-cpp-graph/cost-result.md`).
The decision those sentences needed is one closed question about a pair the
documents' fields already name.

What it adds:

- **Config key.** `pairs = { other, answer }` on a claim type: `other` a
  `ref` attribute of the kind, `answer` a text attribute with declared
  `values` (`validate_block` refuses anything else). For every document the
  kind's `documents` admit, a candidate pair is the one record of the kind's
  `subject` type its fields name and each record of `other`'s type its fields
  name. The sentences naming the other record (by a name the document's
  fields give it, or its identity value), each with its neighbours as context,
  from every such document, are put to the reader at RESOLVE in one question
  (`resolution_pairs`, `resolve_pair_prompt.md`, phase `pair_read`) through
  the build's asked chat port: one of `answer`'s values, or none, and the
  numbered sentence that states it.
- **Claim attribute.** `__read_by_pair` on each claim it writes: the
  question's key in the answer store, the model the store records for the
  answer (`reader`), the value and the number of sentences shown. The claim
  quotes the engine's sentence verbatim and is pinned to it
  (`__document_read_pin`); its fields cite `pair_reader`.

A question whose transport fails fails the resolve (every answer given is
recorded, so a second run asks only the rest); an answer that names no
offered value or sentence is counted unreadable, never guessed.

Added 2026-11-29 (promise 3 before attempt 3, store recall; the Vulkan and
Metal dev slices, never the CUDA slice), under the same approval:

- **`pairs.forms`**, optional: regular expressions, each holding `{name}`
  for one of the names the document's fields give the other record
  (escaped, and followed by no letter or digit). Declared, a sentence names
  the other record only in one of these forms, and a pair named in no form
  is named by fields only and not asked. Why: a change named by a hex prefix
  of its merge commit in a thread is a version, build, bisect or base-commit
  line far more often than a fix ("Using the patch ... on top of f9f09f02c I
  was able to confirm the crash fixed" was read as a fix by that commit's
  change). Empty: any name standing as a token, as before.
- **A bare reference line** (a naming sentence with fewer than four letters
  once its URLs and `#N` numbers are taken out: a link on its own line, "PR:
  #12") is numbered together with the sentence before it, and a claim from
  it quotes both. Why: "Wait for the build with this change, it looks like
  it fixes your issue." stood over a line holding only the pull URL, and the
  statement was only context to the numbered link.
- **`atlas/pair_questions.jsonl`**: every pair asked (kind, subject, other,
  the question's key, the numbered and context sentences shown per
  document, the answer, and its outcome: claim, none, unreadable or refused,
  with the quote and document of a claim) and every pair named by fields
  only, so a link the graph lacks is placed at the layer that lost it
  (candidate, evidence, reader, admission) from the build alone.

### 4.7 A period's start derived, not read (an Addition, approved 2026-11-28)

> **APPROVED 2026-11-28** by the operator's frame act ("Add it, run the
> rung"), after its build at the coordinating builder's direction (rung 8-SEC
> development). It adds a config key and a claim attribute, and changes how a
> quote repeated exactly is pinned, so under §0 it is an **Addition**.

Why: the window reader, asked for each figure's period as two dates, counted
the start itself and miscounted: on nine whole SEC filings 114 of 180
ungradeable claims had a wrong start (52/53-week years and 13-week quarters
miscounted, the prior period's end written as the start, a calendar year
assumed; `quality/evidence-studies/sec/README.md`). Reading a column's length
is the reader's; counting days back is code's.

What it adds:

- **Config key.** `period = { span, end, start, within, ends }` on a claim
  type: `span` a text attribute whose declared values are each `instant`,
  `<n> months` or `<n> weeks`; `end` and `start` attributes of the kind;
  `within` a document field whose value groups the documents of one calendar
  (a filing); `ends`, document fields that state a period end of the group
  (`validate_block` refuses anything else). The reader states `span` and
  `end` and is not offered `start`. At RESOLVE (`resolution_periods`), after
  the `documents` filter, `start` is the day after the end the group states
  (every `end` its claims of the kind state, every `ends` field value) that
  precedes `end` by the span within a week (a span in months: `n + 7` days),
  the one stated most often, then the nearest; with none, a span in weeks
  starts `7n - 1` days before its end; a year whose end keeps a 52/53-week
  rule (the last given weekday of a month, or that weekday nearest a month's
  last day) that a stated end 364 or 371 days later keeps too starts the day
  after the one of the days 364 and 371 back that keeps it; and a span in
  months on a group whose every period end is a month's last day starts on
  the first day `n` months back. Else the claim is
  refused, recorded with its reason: no start is guessed. An `instant` has
  no start.
- **Claim attribute.** `__period_start` on each claim given a start: how it
  was found (`{ "by": "the day after the stated end 2021-12-25" }`).
- **Pins.** A quote whose very characters stand at several places of its
  document (a page printing one line twice) is pinned to the first, the pin
  counting `occurrences`; places whose characters differ are still
  ambiguous and not placed (`quote_range`).

### 4.8 A figure signed by its label, and a claim held to its fields (an Addition, approved 2026-11-29)

> **APPROVED 2026-11-29** by the operator's frame act ("Approve all, run
> held-out"), after its build at the coordinating builder's direction after
> rung 8-SEC attempt 1 (ledger row 32) and through rounds 4 to 9 of rung 8-SEC
> development. The act covers every key this section lists: `sign`, `admit`,
> `heading`, `scales` (with `full_units` and `within`), `cells` (with
> `prefer`), `lines`, `period.snap_days`, `period.opening`, `period.columns`,
> `window_alone`, and `totals` (`concepts`, `concepts.<c>.opening`,
> `balances`), with their claim attributes. They add config keys and claim
> attributes, so under §0 it is an **Addition**.

Why: told in the declaration's words how to sign a figure, the reader still
flipped it on lines whose label carries its own polarity (25 of the attempt's
83 wrong values, "(Provision) benefit for income taxes", "(expense)/benefit");
and told to state only the filer's figures, it stated a combined filing's
subsidiary's statements as the filer's.

What it adds:

- **Config key `sign`.** `sign = { value, by, polarity = [{ concepts,
  positive, negative, subtracted }] }` on a claim type. The reader states
  `value` as printed, parentheses included. At RESOLVE (`resolution_signs`)
  the line's label, the words of the claim's quote before the run of figures
  holding the value, is matched against the entry for the claim's `by` value:
  a term in parentheses says what a parenthesized figure is and the bare
  terms what a bare one is; one direction named, bare, signs the figure by
  it, except that on a `subtracted` concept parentheses on a positive-only
  line mark a deduction; no term keeps the printed sign, except a
  `subtracted` concept's parenthesized figure. A label whose terms decide no
  sign, or the ambiguous unlabelled case, is refused and recorded. `value` is
  rewritten signed, its digits unchanged; a concept with no entry keeps the
  printed sign.
- **Config key `admit`.** `admit = { <field> = [values] }` on a claim type:
  a claim whose field holds another value, or none, is refused and recorded
  before any record is made of it (the SEC recipe: `entity` must be "the
  filer").
- **Claim attribute.** `__sign` on each signed claim: the printed figure,
  whether it printed negative, and which rule signed it.

The 4.8 Addition continued (built 2026-11-29, round 4 of rung 8-SEC development), four more config
keys and their claim attributes, under the same frame act:

- **`heading`.** A claim field RESOLVE reads from the page's heading, not the
  reader (`resolution_fields`): `others` patterns in the page's first
  `lines` lines (a parent-only or cross-guarantee heading) make the claim
  another entity's; else each company name the `names` pattern finds there is
  compared with the filer's names (its `filer` document fields, and the
  registrant names `aliases` finds in the group's pages: all when it finds
  one, those matching a filer field when it finds several); a name none of
  the filer's makes it another entity's; no name found leaves it the filer's,
  the absence recorded (`__heading`). `admit` then holds the claim to it.
  Asked, the window reader answered "the filer" for all of 20 filings'
  figures, Amcor's cross-guarantee group's included.
- **`scales`.** A figure's scale read from its page (`__scale`): `fixed` by
  another field's value (a per-share amount is in ones), else the scale word
  printed after it, else the nearest `headers` match above it (one whose
  `units` holds the claim's unit first), else `full_value` for a figure
  printed in full (`full_digits` digits or more); else the claim is refused,
  named. The reader read Adobe's "(in thousands)" figures as ones.
- **`cells`.** Claims of one cell (`within` group and `fields` values) whose
  amounts agree within the coarser's rounding are one statement: the finer is
  kept, recording the coarser (`__consistent`); disagreeing figures are both
  kept. The rung's grading is unchanged.
- **`lines`.** RESOLVE's line reader (`resolution_lines`, phase `line_read`):
  one closed question per page line a `by` value's `labels` match, holding a
  figure, on a page no claim of that value came from; the answer's
  statements are claims of the kind quoting the line, pinned to it, naming
  the reader (`__read_by_line`). Of devm7's 106 never-stated key cells, 49
  were on a page the window reader stated other figures from and 41 only on
  pages no claim came from.
- `resolved_fields`: a `period` start, a `heading` field and a `scales`
  field are no field the window reader is asked for.

Round 6 of rung 8-SEC development (2026-11-29), under the same frame act:

- **`period.snap_days`, `period.opening`.** A stated end is set on the
  group's own calendar: its `ends` fields' latest value and the year ends
  before it that a month-end or 52/53-week rule gives (`calendar_ends`); an
  end within `snap_days` of one and none of them becomes that one, and a
  balance whose label `opening` matches ("beginning of year") is at the
  calendar end before the one stated (`__period_end` records both). Of
  devm8's 123 missed cells, 25 were stated with another end or start.
- **`scales.full_units`.** A count of such a unit printed in full is
  `full_value` before any header (a ten-digit share count under a "$ in
  millions" table); a page's header anywhere on it, when none stands above
  the figure, outranks the printed-in-full rule; a fraction ("1-2/3 cents")
  is refused, named; a value the reader spelt otherwise than its quote (".01"
  for "0.01") takes the quote's spelling.
- **`window_alone`** (`[enrichment.ontology]`, step 2): each document in a
  window of its own, never packed with another (`build_window_manifest_with`).
  Measured on 80 development pages holding missed cells and 12 control
  statement pages, it with `window_chars = 12000` recovered 33 of 147 missed
  cells (the packed re-read 15) but added wrong claims on both (control: 18
  wrong against 6), so the SEC recipe does not declare it.
- **`period.columns = { focus, value }`** (round 7): the figure's column dated
  in code. Its row is the page line at its pin; the row's trailing figures
  are its columns; the nearest line above holding only bare year labels (no
  month), as many as the columns, is its header; label `L` is the calendar's
  end `focus - L` years before the cover, `focus` the document field naming
  the fiscal year the cover's period is named for (it must be the cover's
  year or the one before). A dated header, a figure twice in its row, or no
  such header is skipped, recorded; every override and skip is recorded
  (`__period_column`). On the 80+12 development pages it made one page per
  window safe for Johnson & Johnson's continued earnings statement (p47: 0 of
  18 cells correct without it, 18 of 18 with it).
- **`cells.prefer`** (round 8): per concept, a pattern over a claim's label;
  when one cell's claims disagree and some labels match and some do not, the
  matching are kept ("Net income attributable to" over "Net income" before
  noncontrolling interests), the others dropped and counted.
- **`totals = { by, value, unit, span, end, concepts }`** (round 8): RESOLVE's
  table reader (`resolution_totals`, phase `table_total`). On a page a
  concept's `page` pattern matches and no claim of the concept came from,
  code finds each table (a header line of years, bare or dated once or per
  column, and the rows ending in as many figures, a words-only line inside
  the table heading the rows below it); the reader is asked, per table, which
  of the rows the concept's `rows` pattern offers is its total, answering a
  row number in at most 40 tokens (so a relay's per-call reservation is the
  question's, about $0.0001, not a 64k-token answer's); code writes one claim
  per column of that row, dated by `period.columns`.
- **`totals.balances.<concept> = { page, unit, description }`** (round 9):
  the table reader on rollforwards. On a page `page` matches and no claim of
  the concept came from, code finds the rows labelled with their own date
  ("Balance at December 31, 2021", "Balances as of ...", "Balance, ..."),
  the date read before the figures so its day and year are no columns, runs
  of at least two such rows ending in as many figures, at most 40 lines
  apart, each dated after the one before (a row dated on or before it starts
  the next rollforward); the reader is shown the up to 15 lines above the first row (the
  column headings) and the rows, each figure numbered by its column, and
  asked which column holds the concept, answering a column number in at
  most 40 tokens; code writes that column's figure of each row, an instant
  dated by its label (`dated_by` in `__read_by_table`): `period`'s snap holds
  the date to the filing's calendar ("January 1, 2021" to 2020-12-31) and its
  column dating skips it ("its row's label dates it").
- **`totals.concepts.<concept>.opening`** (round 9): a pattern over a row's
  label naming a rollforward's opening balance ("Balance, beginning of
  year", "Unrecognized tax benefits – January 1"); where declared the reader
  is asked a second question, which offered row is the opening balance, and
  that row's figures carry `opening` in `__read_by_table`, so `period` dates
  each at the calendar end before its column's. A label ending in a day of a
  month keeps the day (it is no column). The table reader also counts a page
  as already stating a concept only by a claim RESOLVE's admission keeps
  (`admit`, `required`, a single figure), and writes every question, its
  answer and the claims it wrote, and every page skipped as stated, to
  `atlas/table_questions.jsonl`.
- **`scales.within`** (round 9): a document field grouping a filing's pages.
  A figure whose page states no scale (no word after it, no header on the
  page for its unit, not a count printed in full) takes the scale most of its
  group's pages that state one for its unit state, a strict majority, named
  ("its page states none; 40 of the 41 pages of its filing that state one
  for its unit state \"millions\""); a group split between two scales gives
  none, and the figure is refused as before. Failing input, named: round 9,
  108 devm5 claims refused "its page states no scale", among them Boeing
  2016's goodwill and unrecognized-tax-benefit notes, whose filing states
  "(Dollars in millions)" on its statements only.
  The table reader also names each figure's column header in
  `__read_by_table.header` (`[year]`, or `[year, month, day]` when dated), and
  `period` dates the figure by it (`header_end`), dated or bare, instead of
  finding the header again; a table figure its column does not date (no
  calendar shown, a header not of the filing's years) is refused, named ("a
  table reader's figure whose column is not dated"), never left at the
  cover's end.
  A table reader's instant is claimed only at a date its filing reports as a
  period end: the cover's `ends`, or one a column header on any page of the
  filing dates (`header_end`, a bare year only on a page with its focus). A
  rollforward balance at a date no header carries is recorded in
  `resolution_failures.json` ("recorded, not claimed"), not claimed (round 10,
  after held-out attempt 2, ledger row 35).
  A table-reader concept's `page` (and a balance's) is matched against the
  table's own text, its heading (the up to 8 lines above its header, after
  the previous table's last row) and its rows, not the rest of its page
  (round 11: on devm9, 3M 2019's unrecognized-tax-benefit table had been
  asked as accumulated other comprehensive income, which the page named
  elsewhere).
- **Unit-scoped scale headers** (round 11): a header match for every unit
  that lies inside a match of a header bound to other units (`units`) is no
  scale for this unit: "(amounts in millions, except per share data; shares
  in 000's)" gives a dollar figure millions and a share count thousands. The
  SEC recipe's shares header reads "shares in 000's" too.

### 4.9 Table-named records (an Addition, approved 2026-11-30)

> **APPROVED 2026-11-30** by the operator's frame act ("Add table-named
> records"). It adds a config key and a record attribute, so under §0 it is
> an **Addition**.

Why: a relation table can name an endpoint no document holds. GitHub's
closing table for llama.cpp has 20 rows naming 17 issue numbers with no
issue document in the corpus; each row made no relation ("unmatched to"), so
"which changes fixed issue #1154" answered none, and "which issues did
changes to `llama.cpp` fix" left three out, against the table itself
(promise 9 hand check, 2026-11-30).

What it adds:

- **Config key.** `makes = ["from"]`, `["to"]` or both, on a relation type's
  table source (`source = { file, from, to, makes, attributes }`). A row
  whose declared end names no record of the endpoint type makes that record,
  provided its other end lands or is made too: its one identity key is the
  column's value (an endpoint type with several keys is refused), it has no
  document (`document_count` 0), and later rows naming the same value land on
  it. Absent, a row naming no record makes nothing and is recorded, as before.
  RESOLVE counts the records made apart ("N named by the table only").
- **Record attribute.** `__table_named` on each such record: the pin of the
  first row that named it, as a table relation's (`table`, `path`,
  `table_sha256`, `row`, `row_sha256`).

The law: TN1. A table-named record is named by its table only: it carries the
pin of a row that names it, no document holds it, and no text claim is about
it. A record no table and no document names is never made.

### 4.10 Surface forms folded by evidence (an Addition, approved 2026-11-30)

> **APPROVED 2026-11-30** by the operator's frame act ("Approve alias Addition").
> It adds two config keys, two record attributes and a trace file, so under §0
> it is an **Addition**.

Why: a person record is keyed by the login the documents' author fields give,
so every record is one login and identity passes by construction against a
key of logins (the operator's ruling, 2026-11-30: a degenerate pass). The same
people are also written as commit author names and emails and as `@handles`
in text, and nothing joined those forms to the record. The join must come from
what the documents say; GitHub's commit-to-login map is the key and is
withheld from the build as `key.csv` is.

What it adds, on a metadata source (`source = { metadata, attributes, ... }`):

- **Config key `same_as`**, a list of entries `{ field, form, key }` or
  `{ field, text, document, from }`. `field` is one of `metadata` whose values
  are surface forms, never keys; the other `metadata` fields are the key
  fields. A **vote** names a record a key field keys: `form`, a regular
  expression over the form's identity value whose `key` group, put into `key`,
  is that record's identity value (a noreply address names its login); `text`,
  a regular expression over the document's own text whose `key` group, put
  into `document`, is another document's id, whose `from` field keys exactly
  one record (a commit subject's `(#N)` names pull request N and its author).
  Each document a form is read from gives at most one vote, the first entry in
  declaration order that names a keyed record. A form **folds** into the record
  a strict majority of its votes name: every sighting of it goes to that
  record, its identity value and display names become the record's aliases,
  and none of its values is the record's own. A form with a tie, or no vote,
  stays a record of its own, keyed by itself. A value a key field keys is
  never a surface form. Several identity keys are refused.
- **Config key `mentions`** `{ pattern, key }`: a regular expression over each
  document's text with a `key` group; a match outside markdown code (fenced
  blocks, inline spans) names the record whose identity value is `key` with
  the group lowercased, when a key field keys that record, and nothing
  otherwise. A mention makes no record and is no participant of its document.
- **Record attributes.** `__same_as` on each record a form folded into, and on
  each form kept as its own record: per form, `{form, folded, votes: {record:
  n}, by: {same_as[i]: n}}`. `__mentioned`: the documents whose text mentions
  the record.
- **`atlas/same_as.jsonl`**: one line per surface sighting (document, field,
  form, the record it went to, whether it folded, its own vote) and per text
  mention (document, the match and offset, the record or null), so each
  mention's record is read from the build alone.

Measured before it was frozen (the builder's dev map on the Vulkan, Metal and
SYCL dev slices, 2026-11-29: GitHub's login for 1,146 of their commits): per
document, one commit's own evidence put one in the wrong record; unanimity
left 278 unfolded; the strict majority folded 1,121 and none wrongly. A form a
renamed login no longer holds names no record and gives no vote.

The laws: SA1. A surface form folds into a keyed record only by a strict
majority of the votes the documents it is read from give, each vote the form
itself or that document's own text; a tie, or no vote, leaves it a record of
its own, and a form never splits. SA2. A name written in text, outside its
code, names only a record a key field keys; it makes no record and is no
participant of its document.

### 4.11 Stances that state a relation (an Addition, approved 2026-11-30)

> **APPROVED 2026-11-30** by the operator's frame act ("Approve"), for promise
> 10's attribution. It adds a config key, so under §0 it is an **Addition**.

Why: a fix statement read pair by pair keeps its stance apart (asserted,
proposed, denied, quoted; 4.6 and the declared order), but attestation took
every claim of a stating kind as stating the relation: "PR #22035 was supposed
to fix this issue, but I was still experiencing crashes" (denied, SYCL dev,
2026-11-29) would have stood in a `fixes` row's `by` beside the claims that
say the change fixed it.

What it adds:

- **Config key `pairs.states`**: the `answer` values that state the claim's
  content, each one of the answer attribute's declared values (`recipe
  validate` refuses another). A claim of the kind whose value is not among them
  keeps it on the claim and states no relation: it is not in a table row's
  `by`, not in `also_read`, and not counted as read but in no table row;
  attestation counts these claims apart ("N claim(s) whose stance states no
  relation"). Empty: every claim states, as before. The llama.cpp recipes
  declare `states = ["asserted", "proposed"]`.

The law: SR1. A claim whose stance its kind does not declare stating keeps the
stance and states no relation; no relation is stated, or reported read, by it.

### 4.12 `required` refuses; the offering gate is its own key (an Alteration, approved 2026-12-01)

> **APPROVED 2026-12-01** by the operator's frame act ("Approve the split"). It
> changes what an existing config key does and adds one, so under §0 it is an
> **Alteration**.

Why: `required` (the frame act of 2026-11-19) did two things: it refused, and
counted, a statement read without a required field, and it offered a kind only
to a document naming a record each required reference could land on, leaving a
window unasked when no document was offered any kind, its documents reported
not read. Rung 8 needs the refusal (ledger rows 44 and 46: 238 of row 21's 492
graded claims held neither their other end nor their certainty) and cannot
carry the gate: its registration found about 120 of the slice's 376 windows
would go unasked, each document `not_read` against a coverage cap of 12.

What it changes, on a claim type:

- **`required`** refuses, and counts in the document's refusals, a statement
  read without one of its fields. It no longer gates what is offered.
- **Config key `offer_where_grounded`** (a boolean, off by default; only with
  `required`): the gate as it was. Every committed recipe that declared
  `required` now also declares `offer_where_grounded = true`, so its reads
  and replays are as before.

### 4.13 Relations stated by a document's own fields (an Addition, approved 2026-12-17)

> **APPROVED 2026-12-17** by the operator's frame act ("approve A and B").
> It adds config keys and a pin form, so under §0 it is an **Addition**.

Why: a source's own records often state a relation in a field: a GitHub pull
request lists the issues it closes and the files it changes, and names who
opened it. Until now such a relation reached the graph only through a table
file (§4.9's `source = { file, ... }`) that an adapter outside the engine
wrote from the same records (llama.cpp's `fixes.csv`, `touches.csv`,
`authored.csv`, `reported.csv`, 2026-11-30). The evidence is the record
itself; a derived file adds a step no one checks.

What it adds:

- **Config keys** on a relation type's source: `source = { metadata =
  ["<field>"], from_field = "<field>", documents = { <field> = [values] },
  attributes = { <attribute> = "<field>" } }`. Each document the `documents`
  filter keeps (every document when absent) makes one relation per value of
  its `metadata` field (a list gives one per member), from the record of the
  `from` type whose identity is the document's `from_field` value, to the
  record of the `to` type whose identity is that value. `to_field` with
  `metadata` naming the `from` side reverses it. Endpoints land as a table
  row's do (§4.9: exactly, `makes` as there); a value that lands nowhere is
  recorded, never filled.
- **Pin.** Each such relation cites its document: the document key, its
  record's sha256, the field and the value (`__field_source`). `verify`
  reopens the document's record and holds the field to the value.

The law: FR1. A field relation holds while a document's field states it, and
cites that document. When the document's record changes, its pin is not the
current source, as a claim's is; no relation is made from a field no
document holds.
