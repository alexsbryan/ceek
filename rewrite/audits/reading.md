# Audit: reading and investigation (REVIEW-audit-reading)

First audited at lane commit `e99836e189a3da3ba78af663c0695b8e55f57d83`
(audit commit `6f60f0f`). Re-verified on 2026-12-22 at
`653aa66ae658f4c5dba812afad917aba9db7b7b2`, the director's repair of B1 and
findings 3, 6 (graph half) and 7. The audit covers the four contracts that
precede this row in `ralph/next/ceek-breadth/STATE.md`: graph, align,
estate and dispatch.
Paths are relative to `rewrite/crates/` unless they start at the repository
root.

**Verdict: closed. No blocking defect is open. B1 and findings 3, 6 (graph
half) and 7 were repaired in `653aa66` and re-verified (see
[Re-verification](#re-verification-at-653aa66)). Findings 2, 4, 5
and the selector half of 6 do not block and stay routed to `sentences`,
`acquisition` and `actions`. Finding 8 is a doc-only nit. Finding 9, an
intermittent lock refusal in full workspace runs outside these four
contracts, goes to the director.** At `653aa66`
all four row tests (graph 6, align 9, estate 7, dispatch 5), `cargo xtask
rewrite`, the four-core Wasm check and the integrated reproducer, now with
B1 and finding 3 inverted, passed. 14 planted mutants (the original 11 and
three on the repair) were each caught. Mutant 4 is now caught by a row test.
Mutant 11 is still caught only by the reproducer. Linked readings reinstall
into an empty root with no reader. Every relation and holder quote reopens to
the original file text, and the conflicting single-valued proposal remains a
visible disagreement. A two-corpus question does not credit a verbatim copy,
and its cost mismatch traces to the original bytes on both sides through the
read-only host's exact `read`. Rulings now survive `subset` and host `Reuse`.
An ordinary build or refresh over a graph head is refused and leaves CURRENT
in place.

B1, as found at `e99836e`: the graph layer existed only on revisions made by
`build_with_graph_reader`. Every other write path made a revision without
the layer and raised no error. That covered an ordinary build of the same
root, a forced refresh, and `reuse`/`subset`, whether called from the
library or through the writer host. The new revision reported an empty
identity, and CURRENT moved to it.

This audit changed no product code. The reproducer and mutants ran in
disposable copies of `rewrite/` under `/tmp`. Everything ran offline, with no
inference server, network or private corpus.

## Re-verification at `653aa66`

| Command (from) | Result |
| --- | --- |
| `cargo test --locked --offline -p ceek --test graph --test align --test estate --test dispatch` (`rewrite/`) | passed: align 9, dispatch 5, estate 7, graph 6 (27) |
| `cargo xtask rewrite` (root) | printed `passed` |
| `cargo check --offline --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (`rewrite/`) | finished. `grep -n "std::\|extern crate std"` over `align.rs`, `estate.rs` and `gaps.rs` exits 1. |
| The original reproducer (SHA-256 `303a753a…dde9bd`, as `tests/zz_orig.rs`) in a fresh copy at `653aa66` | 3 passed, 1 failed: `probe_findings` panicked at `zz_orig.rs:747:5` (`saved.identity().edges.is_empty()`), the first B1 pin |
| The inverted reproducer (`zz_reading.rs`, SHA-256 `380db08c…c7d22e`, reproduced at the end of this file) in the copy, `-- --nocapture` | 4 passed (output below) |
| `cargo fmt --check -- crates/ceek/tests/zz_reading.rs`; `cargo clippy --offline --locked -p ceek --test zz_reading -- -D warnings` (copy) | both clean |
| `python3 -I /tmp/reading-audit-tools/mutate2.py /tmp/reading-audit2/rewrite` | 14 of 14 caught (table under "Negative controls") |
| `diff -r --exclude=target --exclude=zz_reading.rs <lane>/rewrite /tmp/reading-audit2/rewrite` | no output, before the runs and after every mutant was restored |

The fresh copy was made with `shutil.copytree` from the lane's `rewrite/`
at `653aa66`, `target` included. The director's inverted file
(`/tmp/b1-tools/zz_reading.inverted.rs`, SHA-256 `ed2a6a32…1135a06`) was
run first: 4 passed. The version reproduced here differs from it only in
comments that described the old behaviour, and in lines 907–909, where one
`assert!` was not `rustfmt`-clean. It was rewritten with a `named` closure,
so every line number stays the same. Both versions were run with the same
results.

Inverted reproducer output (`probe_findings`):

```
F1 host reuse: 2 documents, 3 edges before, 3 after
B1 build_with_reader: <tmp>/w holds graph readings at f92c6c95…; rebuild with a graph reader
B1 refresh_with_reader: <tmp>/w holds graph readings at f92c6c95…; rebuild with a graph reader
F3 gaps: ["tram.cost subject \"Wrong subject\": SearchedNotFound, 0 unread", "tram.contract value \"£999\": SearchedNotFound, 0 unread"]
F4 gaps: ["tram.contract: search budget exhausted"]
near-copy witnesses: ["falkirk", "falkirk-copy"]
```

The other three tests printed the same lines as at `e99836e`: `decision
r-hal cites unread document wessex-hoard.md#0020`, `graph digest mismatch`,
and the two `traced … @ 5abbbbd988f4` / `@ ea214308eff7` lines.

## Ledger

| Row | Unit commit | Paths touched (all owned) | Signature | Source / test lines (claimed = measured) |
| --- | --- | --- | --- | --- |
| graph | `e6aa050` | `ceek-corpus/src/{graph,layers,lib}.rs`, `ceek/src/model.rs`, `ceek/tests/graph.rs` | `GraphReader::read(&Document) -> Result<GraphOutput, Refusal>`; `Store::build_with_graph_reader(&Recipe, Vec<Document>, &impl GraphReader, String, Kinds) -> Result<Snapshot>`; `Snapshot::{identity, decisions, kinds, admit_decisions, reopen_evidence}` | +1096−42 / +685 |
| align | `981fe55` | `ceek-records/src/{align,lib}.rs`, `ceek/tests/align.rs` | `align(&[Record], &[Record], &AlignSpec) -> Result<Alignment, Refusal>` | +561 / +850 |
| estate | `ce180de` | `ceek-research/src/{estate,lib}.rs`, `ceek/tests/estate.rs` | `Estate::{new, survey, survey_corpora, reopen, admit, claims, follow_up}`; `Parent::{new, child, owns}`; `trait Acquisition` | +464 / +553 |
| dispatch | `8835bba` | `ceek/src/{api,lib,main}.rs`, `ceek/tests/dispatch.rs` | `Host::dispatch(u32, Request) -> HostResult<Reply>`; `Capability::{ReadOnly, Writer}`; `ExactSelector::require` | +1138−157 / +631 |

The line counts come from `git diff --numstat <c>^ <c>`, and each matches
its commit body. `git diff --stat <c> HEAD -- <paths>` printed nothing for
any of the four rows, so each row's files at HEAD are byte-identical to its
unit commit. `git diff --stat a0f5331 HEAD` covers the four units and the
queue file only. No manifest or lockfile moved, and no existing test file
changed. Each commit body names a failing command, a passing command, the
skipped proof and the delta.

## Commands run at `e99836e` (first audit)

| Command (from) | Result |
| --- | --- |
| `cargo test --locked --offline --test graph --test align --test estate --test dispatch` (`rewrite/`) | passed: align 9, dispatch 5, estate 6, graph 4 (24) |
| `cargo xtask rewrite` (root) | passed: fmt, clippy, workspace tests and 4 `ceek-research` compile-fail doctests. `local_model` is ignored because it needs a named server. |
| `cargo check --offline --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (`rewrite/`) | passed. `grep -n "std::\|extern crate std"` over `align.rs` and `estate.rs` exits 1 (no match). |
| `cargo test --offline --locked -p ceek --test zz_reading -- --nocapture` (disposable copy) | passed: 4 tests (output quoted below) |
| `cargo fmt --check -- crates/ceek/tests/zz_reading.rs`; `cargo clippy --offline --locked -p ceek --test zz_reading -- -D warnings` (copy) | both clean |
| `python3 -I /tmp/reading-audit-tools/mutate.py /tmp/reading-audit/rewrite` (one mutant at a time, then the four row tests and `zz_reading`, then restore) | 11 of 11 caught (table below) |
| `diff -r --exclude=target --exclude=zz_reading.rs <lane>/rewrite /tmp/reading-audit/rewrite` | no output, after every mutant was restored |

To set up the copy, `shutil.copytree` copied `rewrite/` without `target`,
then copied `rewrite/target`, into `/tmp/reading-audit/rewrite`. The test
file `crates/ceek/tests/zz_reading.rs` (940 lines, SHA-256
`303a753a…dde9bd`) was added there. That version pinned the defects as
found and is in this file at `6f60f0f`. The end of this file now holds the
inverted version run at `653aa66`. Lines 1–746 of the two are identical
except two comments (711–712 and 733–734). The mutant script's find and
replace table is reproduced as well.

## The integrated reproducer

### 1. Linked readings reinstall in an empty root (`linked_readings_reinstall_in_an_empty_root`)

A scripted `GraphReader` reads the real Wessex fixture
(`fixtures/wessex/model.json`, 20 sections) with no model and a call
counter. For three sections it proposes entities, a holder, five typed
relations with exact paragraph quotes, and one deliberately conflicting
`struck-at` target for the Coenwulf mancus.

| Step | Observed |
| --- | --- |
| Build | 20 reader calls. Revision `f92c6c95…`. |
| Pack (writer host) | Returns the same pin. `pkg/graph.json` exists. |
| Verify (read-only host) | `VerifyPackage` returns the pin. |
| Install (read-only host) | `CapabilityDenied`, and the empty root is never created. |
| Install (writer host) | The root `clean` did not exist before. Returns the same pin. |
| Reopen without a reader | The reader call count is unchanged. `identity()`, `decisions()` and `kinds()` equal the built snapshot's. Two `dates` edges, both `struck-at` proposals and the disagreement `edge:struck-at:coin:wd5` (`["mint:lundenwic", "mint:wessex-down"]`, "single-valued relation has more than one target") are all present. The `issuer-wd4` holder is `person:offa`. |
| Back to the original text | All 6 relation and holder locators reopen through `reopen_evidence`. Each equals its stored quote and occurs in `fixtures/wessex/source/wessex-hoard.md`. |
| Read-only host on the installed root | `Ask coin.material = gold` returns 2 rows, 20 examined, 0 missing. Each row's exact `Read` returns a passage that contains `gold` and occurs in the original file. A SHA of every file under `clean` before and after these calls is identical. |
| Tamper | One quote edited in a copy of `graph.json` fails to install with `graph digest mismatch`. |

A second test, `a_deferred_document_cannot_carry_a_ruling`, defers the
Halstead/Nkemdirim section and gets 19 reader calls. Admitting a ruling that
quotes that section is refused with `decision r-hal cites unread document
wessex-hoard.md#0020`.

### 2. A two-corpus question and a mismatch (`two_corpus_question_and_mismatch_trace_to_original_text`)

Corpus A is the Falkirk fixture (`fixtures/falkirk/recipe.json`, five
files). Corpus B, `falkirk-press`, uses the same recipe under another name.
It holds a verbatim copy of `act-and-construction.md` and a synthetic
`press-report.md` that states a contract sum of £214,000 and a final cost of
£232,400.

| Step | Observed |
| --- | --- |
| Estate | Composes both pins. The surveys for `tram.contract` and `tram.cost` have no failures and 3 rows each. |
| Credit | `tram.contract £214,000` is one `Passed` claim with 2 witnesses, A's account and B's press report. B's verbatim copy is not credited. Its origin is `falkirk-press/act-and-construction.md`, so it is dropped by text hash, not by origin. No cost claim is `Passed`. |
| Align | Left: A's cost rows. Right: B's cost rows. Key `subject`, compared value `cost`. Result: 1 `Matched` (A against B's copy) and 1 `Conflicting` (`£223,400` against `£232,400`). |
| Trace (read-only host) | For each side of the conflict, the survey row with the candidate's `(at, document)` gives an `ExactSelector`. `Read` through the read-only host returns the anchor's quote and origin. That quote equals the same Unicode scalar span of the original file: `traced act-and-construction.md @ 5abbbbd988f4: "final construction cost to the council was therefore £223,400"` and `traced press-report.md @ ea214308eff7: "… £232,400"`. The same selector without `quote_hash` is refused with `MissingSelector("quote_hash")`. |
| Offline follow-up | A child plan for `tram.contract` alone has no gaps. Acquisition is not requested and its fake makes 0 calls. |

## Negative controls

`mutate.py` applies each mutant in turn, runs `cargo test --offline
--locked -p ceek --no-fail-fast --test graph --test align --test estate
--test dispatch --test zz_reading` in the copy, records the failing tests,
then restores the file. `mutate2.py` is the same script with mutants 12–14
appended, which plant the reverse of each part of the `653aa66` repair.
Each find string matched exactly once at both commits. The table gives the
panic line of every failing test. Row-test lines are at `653aa66`. At
`e99836e` the graph lines were 447, 655 and 666, because `653aa66`
added two lines to the head of `ceek/tests/graph.rs`. The reproducer lines
are for the inverted version at the end of this file. They match the first
version for mutants 1–11. Mutants 12–14 did not exist then.

| # | Mutant | Planted change | Caught by row tests | Caught by the reproducer |
| --- | --- | --- | --- | --- |
| 1 | graph-quote | `graph.rs` `validate_evidence`: never compare the quote with the pinned span | `graph.rs:449` | — |
| 2 | graph-record | `graph.rs` `load_state`: skip the stale-record check | `graph.rs:657` | — |
| 3 | graph-coverage | `graph.rs` `load_state`: skip the coverage count | `graph.rs:668` | — |
| 4 | graph-unread | `graph.rs` `admit_decisions`: accept evidence from an unread document | `graph.rs:802` (`a_ruling_on_an_unread_document_is_refused`, new in `653aa66`; **none** at `e99836e`) | `zz_reading.rs:443` |
| 5 | align-conflict | `align.rs`: ignore value differences | `align.rs:153, 253, 386, 665` | `zz_reading.rs:596` |
| 6 | align-anchor | `align.rs` `TextAnchor::validate`: skip the quote comparison | `align.rs:520` | — |
| 7 | estate-text-dedup | `estate.rs` `audit`: deduplicate by origin only | `estate.rs:234` | `zz_reading.rs:556` |
| 8 | estate-pin | `estate.rs` `source`: skip the pin check | `estate.rs:333` | — |
| 9 | estate-local-first | `estate.rs` `follow_up`: always request acquisition | `estate.rs:480` | `zz_reading.rs:707` |
| 10 | dispatch-capability | `api.rs`: read-only allows every operation | `dispatch.rs:176, 278` | `zz_reading.rs:294` |
| 11 | dispatch-selector | `api.rs` `ExactSelector::require`: a missing `quote_hash` defaults to empty | **none** (finding 6, routed to `actions`) | `zz_reading.rs:669` |
| 12 | b1-no-refusal | `store.rs` `ingest_with`: drop the `refuse_graph_loss` call | `graph.rs:720` | `zz_reading.rs:819` |
| 13 | b1-subset-drops-layer | `store.rs` `subset`: pass no graph layer | `graph.rs:732` | `zz_reading.rs:748` |
| 14 | f3-estate-label | `estate.rs` `follow_up`: label the status gap with `target.field` again | `estate.rs:607` | `zz_reading.rs:908` |

## Findings

### B1 (blocking, to the director; closed by `653aa66`): a graph root silently loses its rulings on the next ordinary write

**Closed.** Re-verified at `653aa66`:

- `Store::ingest_with` calls `refuse_graph_loss` after taking the lock and
  before any reading, whenever it seals no layer (`store.rs:144-158, 173`).
  Over a graph head of the same corpus, `build_with_reader` and
  `refresh_with_reader` are refused with `<root> holds graph readings at
  f92c6c95…; rebuild with a graph reader`. They make no reader call, and
  CURRENT stays at the graph revision with its 5 edges
  (`zz_reading.rs:810-834`).
- `Store::subset` passes on the source's `DocumentGraph` entries for the
  copied documents (`store.rs:105-128`). The library subset keeps every edge,
  holder, disagreement and declared kind, and writes `graph.json`
  (`zz_reading.rs:733-758`). Through the writer host, `Research` then
  `Reuse` gives `F1 host reuse: 2 documents, 3 edges before, 3 after`
  (`zz_reading.rs:759-808`).
- A v1 root still builds and refreshes, and an unchanged refresh keeps its
  revision (`zz_reading.rs:835-846`).
- A subset whose kept ruling names an entity declared only in a dropped
  document is refused, and no revision is published. A probe that printed
  the error of the last subset in
  `graph_rulings_survive_subset_and_refuse_graph_less_writes`, run in the copy
  and then removed, gave `relation decision r-mention-bo names unknown
  subject person:ada`. The orphan root held only `checkpoints` and
  `writer.lock`.
- Row test: `graph.rs`
  `graph_rulings_survive_subset_and_refuse_graph_less_writes` (`:700`).
  Mutants 12 and 13 fail it at `graph.rs:720` and `:732`, and they
  fail the reproducer at `zz_reading.rs:819` and `:748`.
- The original reproducer fails at `zz_orig.rs:747` on `653aa66`, so it
  pinned the defect, and the defect is gone.

As found at `e99836e` (line numbers in this description are in the
reproducer as committed in `6f60f0f`):

`layers::seal` writes `graph.json` only when it is given a `GraphLayer`
(`ceek-corpus/src/layers.rs:126-161`). The only caller that passes one is
`Store::build_with_graph_reader`. Every other path goes through
`Store::ingest` (`store.rs:113-160`) and seals with no layer:
`build_with_reader`, `refresh`/`refresh_with_reader` (`refresh.rs:14-44`),
`subset` (`store.rs:100-111`) and therefore `ceek::reuse`
(`ceek/src/lib.rs:137-158`). `load_state` treats a missing layer as a v1
package and resolves an empty identity with empty kinds
(`graph.rs:336-342`). So on a root built with graph readings:

- `subset` keeps both readings (`coin.material` still has 2 rows) but no
  edges, holders or declared relation kinds, and writes no `graph.json`
  (`zz_reading.rs:733-753`).
- The same happens through the writer host. `Research` followed by `Reuse`
  copies the 2 documents that held 3 edges and the result has 0
  (`F1 host reuse: 2 documents, 3 edges before, 0 after`,
  `zz_reading.rs:754-802`).
- `build_with_reader` with the same reader stamp reuses every reading
  checkpoint and makes no reader call. It then promotes a new revision
  without the layer, CURRENT moves to it, and `current().identity()` has no
  edges or disagreements. `refresh_with_reader` does the same
  (`zz_reading.rs:804-823`). The previous revision still opens with its 5
  edges.

Why it blocks: AGENTS rule 4 says a missing reading is named and never
defaulted. `case.reader` says "retain identity rulings". Here a ruling
set is replaced by an empty one without an error, and the result looks like
a v1 corpus that was never read for relations. The next rows build on
exactly these paths. `portable` binds package identity to readings,
`sentences` checks holders, and `investigate` relies on reuse and offline
replay.

Failing caller: invert `zz_reading.rs:747-753`, `:802` and `:815-816`. After
`subset` or `reuse`, the saved corpus must either keep every edge whose
evidence lies in a copied document or refuse. After `build_with_reader` or
`refresh_with_reader` on a root whose CURRENT has a graph layer, the call
must refuse and leave CURRENT unchanged.

Smallest correction, in `ceek-corpus` (`store.rs` and `graph.rs`, plus one
test in `ceek/tests/graph.rs`):

1. In `Store::ingest`, before `promote`, refuse when the current head's
   manifest has a graph layer and the new seal has none, for example with
   `"<root> holds graph readings at <rev>; rebuild with a graph reader"`.
2. In `Store::subset`, when the source has a graph layer, either carry its
   `DocumentGraph` entries for the copied documents into `seal_graph` or
   refuse. Carrying them is safe because `load_state` re-validates every
   entry against its record digest and pinned text on open.

Either way existing tests are unaffected, because no current test writes a
second revision over a graph root. Folding this into `portable`, which owns
`store.rs` and `layers.rs`, is possible, but `portable` cannot start until
this audit closes. A bounded director repair, as with `5c12b4e` in the
previous audit, is the shorter route.

### 2 (non-blocking, to `sentences`): relation lookups return a bare list, never a coverage or a refusal

`Identity::edges_from` (`ceek-records/src/identity.rs:784-789`),
`holders_of` and `speakers_of` return a `Vec`. An undeclared kind
(`"undeclared-kind"`), a declared kind with no edge, and a snapshot with no
graph layer all return `[]` (`zz_reading.rs:848-861` in the reproducer at
the end of this file). The information
needed to tell these apart exists: `Snapshot::kinds()` holds the declared
kinds, and the documents with readings give the coverage. Nothing makes a
caller check either. `case.reader` says "unknown kind … missing reader,
incomplete coverage … cannot establish absence". `sentences` is the first
row to turn holder lookups into verdicts. Its holder check should refuse an
undeclared kind, report the documents read for graph rulings, and treat an
empty identity on a corpus with no graph layer as unverifiable, never as "no
holder". Smallest missing test, in `ceek/tests/sentences.rs`: a holder check
against a v1 snapshot returns unverifiable, not a swapped-holder failure or
a pass.

### 3 (non-blocking, to the director with B1; closed by `653aa66`): estate gaps drop the target's subject and value

**Closed.** `Estate::follow_up` now labels all three gap forms with
`gaps::scope(target)` (`ceek-research/src/estate.rs:274, 300, 311`). The
reproducer prints `F3 gaps: ["tram.cost subject \"Wrong subject\":
SearchedNotFound, 0 unread", "tram.contract value \"£999\":
SearchedNotFound, 0 unread"]`, and acquisition receives those strings
(`zz_reading.rs:863-910`). Row test: `estate.rs`
`follow_up_gaps_name_each_target_constraint` (`:556`). Mutant 14 fails it at
`estate.rs:607` and fails the reproducer at `zz_reading.rs:908`. As found at
`e99836e` (line numbers in the `6f60f0f` reproducer):

`Estate::follow_up` writes every gap as `"{field}: …"`
(`ceek-research/src/estate.rs:274, 298-302, 311`). Targets `tram.cost`
(subject `Wrong subject`) and `tram.contract` (value `£999`) produce
`["tram.cost: SearchedNotFound, 0 unread", "tram.contract: SearchedNotFound, 0 unread"]`.
Two targets on one field with different constraints cannot be told apart,
and these strings are exactly what `Acquisition::acquire` receives
(`zz_reading.rs:840-889`). `ChildPlan` still carries the full targets, so
nothing is lost to acquisition. The previous audit's B1 repair made the run's
gaps name the constraint (`tram.cost subject "Wrong subject": …`). Estate
should use the same label. This is a one-line change in `estate.rs`, and
it could ride with the B1 repair.

### 4 (non-blocking, to `acquisition`): unsurveyed targets reach acquisition, and local spend is not reported

When a child plan has fewer searches than targets, the rest are recorded as
`"… search budget exhausted"` and passed to acquisition without any local
survey. With `searches: 0` and a target that the local corpora answer,
`surveys` is empty and acquisition is called once (`F4 gaps:
["tram.contract: search budget exhausted"]`, `zz_reading.rs:912-932`).
Re-run at `653aa66` with the same output. The label is unchanged because
the target has no subject or value.
`EstateOutcome` also does not report how many local searches were spent.
The `ChildPlan` that acquisition receives carries the full allotment. The
`acquisition` row "enforces debits before each request". It must not treat
`child.plan.searches` as unspent after a local survey, and it must not
search for a target that was never surveyed locally. Smallest missing test,
in `ceek/tests/acquisition.rs`: an estate outcome whose gaps are all
"search budget exhausted" makes zero fake calls.

### 5 (non-blocking, to `actions`): an alignment candidate cannot be reopened on its own

`Provenance` (`ceek-records/src/align.rs:100-107`) keeps `at`, `document`,
`origin` and `custody`. `TextAnchor` keeps offsets and the quote. Neither
keeps `record_hash` or `quote_hash`, so the host's `ExactSelector` cannot be
built from a `Candidate`. The reproducer had to look the citation up again
in the survey rows by `(at, document)` (`zz_reading.rs:625-632`). Anchors
are also validated only against the caller-supplied `Record.text`
(`align.rs:492-494`), not against a pinned snapshot. When `actions` wires
alignment through typed requests, it should build each `Record` from a
pinned `Snapshot::original` and return each side's exact `Citation` in the
reply. Smallest missing test, in `ceek/tests/actions.rs`: every side of every
aligned candidate reopens through `read` with no side table.

### 6 (non-blocking, to the director with B1 and to `actions`): two guards have no row test

The graph half is **closed** by `653aa66`. The selector half stays routed to
`actions`.

- Mutant 4 (closed). `graph.rs` `a_ruling_on_an_unread_document_is_refused`
  (`:773`) now fails at `graph.rs:802` when the unread check is removed. As
  found: `admit_decisions` refuses evidence from an unread or deferred
  document (`graph.rs:304-309`). No test in `graph.rs` checks this.
  `deferred_records_checkpoints_and_stale_decisions_stay_bounded` covers
  only field coverage. The reproducer's
  `a_deferred_document_cannot_carry_a_ruling` is the missing test. It could
  move into `ceek/tests/graph.rs` with the B1 repair.
- Mutant 11 (open, to `actions`). At `653aa66` it is still caught only by
  `zz_reading.rs:669`. `dispatch.rs` checks only `MissingSelector("at")` and
  `("document")` (`dispatch.rs:353, 376`). A `require` that defaults a
  missing `quote_hash` to `""` passes every row test. Today the citation is
  still refused later in `Snapshot::reopen`, but by a different error and
  after a snapshot is opened. `actions` ("no partial selector fallback")
  should cover all six fields.

### 7 (non-blocking, to the director with B1; closed by `653aa66`): the graph build duplicates promotion

**Closed.** `build_with_graph_reader` now takes the lock through
`Store::lock` (`graph.rs:469`), seals through the single `layers::seal(..,
Option<&GraphLayer>)`, and publishes through `Store::promote`
(`graph.rs:565`). The private copy of rename, index write and CURRENT
replacement is gone. The promotion fault tests in `interrupt` and `refresh`
now exercise the same function a graph build uses. The graph build itself
still passes a no-op progress hook, so no test interrupts a graph build
partway. That is a boundary, not a defect: the code that could fail
differently no longer exists. All four row tests and `cargo xtask rewrite`
pass. As found at `e99836e`:

`build_with_graph_reader` (`graph.rs:459-592`) re-implements the writer
lock, checkpoint handling, sealing, rename, index write and `CURRENT`
replacement, instead of calling `Store::promote` (`store.rs:162-189`). It
has no `Step` progress hook, so the promotion fault tests in `interrupt`
and `refresh` never exercise a graph build. The order of operations matches
`promote` on reading, but no test interrupts it. The charter says "Keep each
production decision in one place". B1's fix touches the same code, so
routing the graph build through `ingest`/`promote` with an optional layer
would close both.

### 8 (nit, to the director or the next owner of `gaps.rs`): `scope` has two first sentences

`653aa66` added a doc sentence to `gaps::scope` without removing the old one
(`ceek-research/src/gaps.rs:97-99`). It now reads "A query's field with any
subject or value constraint it carries. A target's field with its subject
and value constraints, so two targets on one field stay distinct …". The
item is `pub(crate)`, so no API documentation is wrong. Drop line 97 the
next time `gaps.rs` is edited. Found by reading the diff. Nothing tests doc
text.

### 9 (non-blocking for this audit, to the director): workspace runs intermittently refuse a lock that should be free

This could fail the landing gate on any commit. It was seen twice, both
times only under the full workspace run, and it never reproduced alone.

- After the first audit commit, the first `cargo xtask rewrite --prepare`
  (root) printed `1 target failed: -p ceek --test refresh`. Its panic output
  was not captured. The test then passed on its own (`cargo test --locked
  --offline -p ceek --test refresh`, 4 passed), and a second `--prepare`
  passed. The director's two `cargo xtask rewrite` runs on `653aa66` and
  this re-verification's run all passed.
- After this re-verification was committed, `cargo xtask rewrite --prepare`
  (root) printed `1 target failed: -p ceek --test history`.
  `journal_verifies_old_answers_before_use` panicked at
  `ceek/tests/history.rs:259:5` with `journal already in use: lock
  acquisition failed because the operation would block`. That is the last
  `update` call after a failed one. Nothing else in the test holds that
  journal, and its lock lives in its own temporary directory. Ten solo runs
  of `cargo test --locked --offline -p ceek --test history` afterwards each
  passed 4.

Hypothesis, not proved: both binaries contain a test that spawns a child
process while sibling tests run on other threads
(`history.rs:315` in `crash_before_journal_publication_keeps_previous_findings`,
`refresh.rs:379`). The writer and journal locks are `File::try_lock` locks
on open file descriptions (`ceek/src/history.rs:160-170`,
`ceek-corpus/src/store.rs:31`). A fork copies every open descriptor, and
close-on-exec drops them only when the child calls exec. A lock that one
test drops during that window stays held by the child, so the test's next
`try_lock` is refused. A std-only demonstration (one thread re-locking, one
spawning `/bin/true`) was written to `/tmp/lockrace/race.rs`, but this
session could not build or run it without approval, so the mechanism is
unconfirmed. Smallest checks for the director: run that demonstration, or
run the history and refresh test binaries with `--test-threads=1` in a
loop under load. If confirmed, the fix belongs in the tests, not the
product, for example by running the child-spawning tests in their own
binaries. A real second writer must still be refused.

## Boundaries

- **Graph roots and ordinary writers since `653aa66`.** A root whose
  CURRENT has a graph layer can now only be rewritten by
  `build_with_graph_reader`. The host has no graph operation (see below), so
  a writer host's build or refresh of such a root is refused by name. That
  is the intended trade: a named refusal instead of a silent loss. A host
  `Reuse` of a graph run is refused when a kept ruling depends on a dropped
  document. The error names the unresolved subject
  (`… names unknown subject person:ada`) but not the dropped document.
  `investigate` should say which document to keep. Not exercised through the
  host here.
- **`Store::install` of a v1 package over a graph root still publishes.**
  The `653aa66` body states that this is deliberate because the caller
  names the exact revision. This audit did not exercise it. `portable`,
  which owns install and binds package identity to readings, should decide
  whether that stays.
- **The host has no graph, estate or alignment operations.** The
  two-corpus question and the alignment ran through the library. The host
  served the exact reads, typed answers, package verification and install.
  `actions` and `investigate` add the rest.
- **Copied text across corpora.** Markdown origins are namespaced by corpus
  (`falkirk/act-and-construction.md` and
  `falkirk-copy/act-and-construction.md`). A copy is therefore caught only
  by its text hash. One appended newline makes the copy a second
  independent witness, and `tram.contract` becomes `Passed`
  (`near-copy witnesses: ["falkirk", "falkirk-copy"]`,
  `zz_reading.rs:934-961`). This is the heuristic `rewrite/README.md`
  already states ("cannot establish independent authorship"). It is pinned
  here because the estate makes it reachable across corpora.
- **`LeftOnly` and `RightOnly` are relative to keyed records.** A right
  record with no join key becomes its own `Unevaluated` candidate. A left
  record with no keyed partner is still `LeftOnly` (`align.rs:342-350,
  412-420`). The two classes stay distinct in the result. A caller that
  reports "missing on the right" must also check the `Unevaluated` count.
  This was established by reading the code. No test pins it.
- **Fixture regex.** The Falkirk `tram.contract` pattern `£[0-9,]+` captures
  a trailing comma. `£214,000,` in a first draft of the press text became a
  separate fact. The fixture text is unaffected. The synthetic text was
  reworded.
- **Intermittent workspace test failures.** See finding 9.
- **Not run.** The gated live recipe example in `ceek/src/model.rs` and
  `local_model` both need a named inference server. `cargo xtask gate` is
  left to the runner at landing.
- **Case verdicts.** This audit checks row contracts and how they compose.
  It writes no receipt under `quality/rewrite/proofs/` and closes no
  acceptance case.

## Scope and delta

The first audit commit (`6f60f0f`) and this re-verification each change
only `rewrite/audits/reading.md`: source +0, tests +0. The reproducer and
mutant scripts live outside the tree and are reproduced below so that the
next reader can rerun them. `mutate2.py` is `mutate.py` with rows 12–14 of
the table appended to `MUTANTS`.

<details>
<summary>Mutant scripts <code>/tmp/reading-audit-tools/mutate.py</code> and <code>mutate2.py</code> (ids and replacements)</summary>

| id | file | find | replace |
| --- | --- | --- | --- |
| graph-quote | `crates/ceek-corpus/src/graph.rs` | `            if text != q.quote {` | `            if false && text != q.quote {` |
| graph-record | `crates/ceek-corpus/src/graph.rs` | `            entry.record == record && reading.record == record,` | `            true,` |
| graph-coverage | `crates/ceek-corpus/src/graph.rs` | `        layer.documents.len() == expected_docs.len(),` | `        true,` |
| graph-unread | `crates/ceek-corpus/src/graph.rs` | `        if !read.contains(&doc.id) {` | `        if false && !read.contains(&doc.id) {` |
| align-conflict | `crates/ceek-records/src/align.rs` | `                if left_value != right_value {` | `                if false && left_value != right_value {` |
| align-anchor | `crates/ceek-records/src/align.rs` | `        if !text` + newline + `            .chars()` | `        if false && !text` + newline + `            .chars()` |
| estate-text-dedup | `crates/ceek-research/src/estate.rs` | `                kept.origin == admission.origin \|\| kept.text_hash == admission.text_hash` | `                kept.origin == admission.origin` |
| estate-pin | `crates/ceek-research/src/estate.rs` | `        if source.pin != pin.at \|\| source.port.reference() != &source.pin {` | `        if false {` |
| estate-local-first | `crates/ceek-research/src/estate.rs` | `        let acquisition_requested = !gaps.is_empty();` | `        let acquisition_requested = true;` |
| dispatch-capability | `crates/ceek/src/api.rs` | `            Self::ReadOnly => !matches!(` | `            Self::ReadOnly => true \|\| !matches!(` |
| dispatch-selector | `crates/ceek/src/api.rs` | `            .ok_or(HostError::MissingSelector("quote_hash"))?;` | `            .unwrap_or_default();` |
| b1-no-refusal (`mutate2.py`) | `crates/ceek-corpus/src/store.rs` | `        if layer.is_none() {` + newline + `            self.refuse_graph_loss(&recipe.corpus)?;` + newline + `        }` + newline | (empty) |
| b1-subset-drops-layer (`mutate2.py`) | `crates/ceek-corpus/src/store.rs` | `        self.ingest_with(&recipe, docs, source, true, layer, \|_\| Ok(()))` | `        let _ = layer;` + newline + `        self.ingest_with(&recipe, docs, source, true, None, \|_\| Ok(()))` |
| f3-estate-label (`mutate2.py`) | `crates/ceek-research/src/estate.rs` | `                gaps.push(format!("{}: {status:?}, {missing} unread", scope(target)));` | `                gaps.push(format!("{}: {status:?}, {missing} unread", target.field));` |

</details>

<details>
<summary>Reproducer <code>crates/ceek/tests/zz_reading.rs</code>, inverted for B1 and finding 3, SHA-256 <code>380db08c…c7d22e</code>, 961 lines (place in a disposable copy of <code>rewrite/</code>)</summary>

```rust
//! REVIEW-audit-reading integrated reproducer. Disposable copy only.
//!
//! 1. Linked readings: a scripted graph reader reads the real Wessex fixture
//!    (20 sections). The package is verified by a read-only host, refused to
//!    it for install, installed by a writer into an empty root and reopened
//!    with no reader: relations, rulings and disagreements survive, and every
//!    relation quote equals the original file text.
//! 2. Two corpora and a mismatch: Falkirk and a synthetic press corpus are
//!    surveyed by one estate, credited after dedup, aligned, and the
//!    conflicting candidate is traced back to the original bytes through the
//!    read-only host's exact `read`.
use ceek::api::{Capability, CitationInput, ExactSelector, Host, HostError, Reply, Request};
use ceek_corpus::graph::{
    GraphOutput, GraphReader, ProposedDecisions, ProposedEntity, ProposedHolder, ProposedRelation,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_records::align::{
    AlignSpec, Classification, FieldPair, Provenance, Record, TextAnchor, Value, align,
};
use ceek_records::{EvidenceLocator, Finding, Kinds, QuoteLocator, Reader, TypedEdge};
use ceek_research::{Acquisition, Budget, ChildPlan, Estate, Parent, Plan, ResearchPort, Verdict};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Document, Fact, Passage, Query, Read, Refusal, Row,
    SemanticSupport,
};
use std::{
    cell::Cell,
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const PROTOCOL: u32 = ceek::api::PROTOCOL_VERSION;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

// ---------------------------------------------------------------- graph ----

fn kinds() -> Kinds {
    Kinds {
        subjects: ["person", "coin", "mint"]
            .into_iter()
            .map(String::from)
            .collect(),
        relations: ["struck-at", "dates"]
            .into_iter()
            .map(String::from)
            .collect(),
        single_valued: ["struck-at"].into_iter().map(String::from).collect(),
    }
}

fn quote(doc: &Document, text: &str) -> EvidenceLocator {
    let byte = doc.text.find(text).expect("quote in document");
    let start = doc.text[..byte].chars().count();
    EvidenceLocator::Quote(QuoteLocator {
        document: doc.id.clone(),
        start,
        end: start + text.chars().count(),
        quote: text.into(),
    })
}

fn finding(doc: &Document, subject: &str, value: &str) -> Finding {
    let byte = doc.text.find(value).expect("value in document");
    let start = doc.text[..byte].chars().count();
    Finding {
        fact: Fact {
            subject: subject.into(),
            field: "coin.material".into(),
            value: value.into(),
        },
        start,
        end: start + value.chars().count(),
    }
}

fn ent(id: &str, subject: &str, kind: &str, name: &str) -> ProposedEntity {
    ProposedEntity {
        id: id.into(),
        subject: subject.into(),
        kind: kind.into(),
        name: name.into(),
        supersedes: None,
    }
}

fn rel(id: &str, kind: &str, from: &str, to: &str, evidence: EvidenceLocator) -> ProposedRelation {
    ProposedRelation {
        id: id.into(),
        edge: TypedEdge {
            kind: kind.into(),
            from: from.into(),
            to: to.into(),
        },
        evidence,
        supersedes: None,
    }
}

/// Scripted reader over the real Wessex sections: no model, counted calls.
struct Wessex {
    calls: Cell<usize>,
}

impl Wessex {
    fn output(&self, doc: &Document) -> GraphOutput {
        if doc
            .text
            .starts_with("# Catalogue entry 4 — Offa gold dinar")
        {
            GraphOutput {
                findings: vec![finding(doc, "Offa gold dinar, Wessex Down 4", "gold")],
                decisions: ProposedDecisions {
                    entities: vec![
                        ent("e-offa", "person:offa", "person", "Offa"),
                        ent("e-wd4", "coin:wd4", "coin", "Offa gold dinar"),
                        ent("e-lun", "mint:lundenwic", "mint", "Lundenwic"),
                    ],
                    holders: vec![ProposedHolder {
                        id: "h-wd4".into(),
                        subject: "person:offa".into(),
                        claim: "issuer-wd4".into(),
                        evidence: quote(doc, "A gold imitation dinar of Offa"),
                        supersedes: None,
                    }],
                    relations: vec![rel(
                        "r-wd4",
                        "struck-at",
                        "coin:wd4",
                        "mint:lundenwic",
                        quote(doc, "struck at the Lundenwic"),
                    )],
                    ..Default::default()
                },
            }
        } else if doc
            .text
            .starts_with("# Catalogue entry 5 — Coenwulf mancus")
        {
            GraphOutput {
                findings: vec![finding(doc, "Coenwulf gold mancus, Wessex Down 5", "gold")],
                decisions: ProposedDecisions {
                    entities: vec![
                        ent("e-wd5", "coin:wd5", "coin", "Coenwulf mancus"),
                        ent("e-wdh", "mint:wessex-down", "mint", "Wessex Down"),
                    ],
                    relations: vec![
                        rel(
                            "r-wd5",
                            "struck-at",
                            "coin:wd5",
                            "mint:lundenwic",
                            quote(doc, "struck at the Lundenwic mint by"),
                        ),
                        // A deliberately conflicting single-valued proposal.
                        rel(
                            "r-wd5-bad",
                            "struck-at",
                            "coin:wd5",
                            "mint:wessex-down",
                            quote(doc, "outside the Wessex Down hoard"),
                        ),
                    ],
                    ..Default::default()
                },
            }
        } else if doc.text.starts_with("# Halstead 2014 and Nkemdirim 2018") {
            let q = quote(
                doc,
                "Both Halstead and Nkemdirim date the gold mancus of Coenwulf",
            );
            GraphOutput {
                findings: vec![],
                decisions: ProposedDecisions {
                    entities: vec![
                        ent("e-hal", "person:halstead", "person", "Halstead"),
                        ent("e-nke", "person:nkemdirim", "person", "Nkemdirim"),
                    ],
                    relations: vec![
                        rel("r-hal", "dates", "person:halstead", "coin:wd5", q.clone()),
                        rel("r-nke", "dates", "person:nkemdirim", "coin:wd5", q),
                    ],
                    ..Default::default()
                },
            }
        } else {
            GraphOutput::default()
        }
    }
}

impl GraphReader for Wessex {
    fn read(&self, doc: &Document) -> Result<GraphOutput, Refusal> {
        self.calls.set(self.calls.get() + 1);
        Ok(self.output(doc))
    }
}

impl Reader for Wessex {
    fn read(&self, doc: &Document) -> Result<Vec<Finding>, Refusal> {
        self.calls.set(self.calls.get() + 1);
        Ok(self.output(doc).findings)
    }
}

fn wessex() -> (Recipe, Vec<Document>, String) {
    let dir = fixtures().join("wessex");
    let recipe = Recipe::load(&dir.join("model.json")).unwrap();
    let docs = recipe.sources(&dir.join("source")).unwrap();
    let original = fs::read_to_string(dir.join("source/wessex-hoard.md")).unwrap();
    (recipe, docs, original)
}

fn ok(host: &Host, request: Request) -> Reply {
    host.dispatch(PROTOCOL, request).unwrap()
}

fn at_of(reply: Reply) -> CorpusRef {
    match reply {
        Reply::CorpusRef(at) => at,
        other => panic!("expected a pin, got {other:?}"),
    }
}

/// SHA-256 of every file under `root`, for "the read-only host wrote nothing".
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    out
}

#[test]
fn linked_readings_reinstall_in_an_empty_root() {
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    let (recipe, docs, original) = wessex();
    assert_eq!(docs.len(), 20);
    let reader = Wessex {
        calls: Cell::new(0),
    };
    let built = Store::new(w.join("w"))
        .build_with_graph_reader(&recipe, docs, &reader, "scripted-wessex/1".into(), kinds())
        .unwrap();
    assert_eq!(reader.calls.get(), 20);
    let at = built.reference().clone();

    let writer = Host::new(Capability::Writer).allowing(w);
    let reader_host = Host::new(Capability::ReadOnly).allowing(w);
    assert_eq!(
        at_of(ok(
            &writer,
            Request::Pack {
                root: w.join("w"),
                directory: w.join("pkg"),
            },
        )),
        at
    );
    fs::write(w.join("ref.json"), serde_json::to_vec(&at).unwrap()).unwrap();
    assert!(
        w.join("pkg/graph.json").is_file(),
        "the graph layer is packed"
    );

    // Read-only: verify yes, install no, and the empty root is never created.
    assert_eq!(
        at_of(ok(
            &reader_host,
            Request::VerifyPackage {
                package: w.join("pkg"),
                reference: w.join("ref.json"),
            },
        )),
        at
    );
    let install = Request::Install {
        root: w.join("clean"),
        directory: w.join("pkg"),
        reference: w.join("ref.json"),
    };
    assert!(matches!(
        reader_host.dispatch(PROTOCOL, install.clone()),
        Err(HostError::CapabilityDenied { .. })
    ));
    assert!(!w.join("clean").exists());
    assert_eq!(at_of(ok(&writer, install)), at);

    // Reopen with no reader in scope.
    let calls = reader.calls.get();
    let clean = Store::new(w.join("clean")).current().unwrap();
    assert_eq!(reader.calls.get(), calls);
    assert_eq!(clean.reference(), &at);
    assert_eq!(clean.identity(), built.identity());
    assert_eq!(clean.decisions(), built.decisions());
    assert_eq!(clean.kinds(), &kinds());
    let id = clean.identity();
    let dates: Vec<_> = ["person:halstead", "person:nkemdirim"]
        .iter()
        .flat_map(|p| id.edges_from("dates", p))
        .collect();
    assert_eq!(dates.len(), 2);
    let struck = id.edges_from("struck-at", "coin:wd5");
    assert_eq!(struck.len(), 2, "both conflicting proposals retained");
    let dispute = id
        .disagreements
        .iter()
        .find(|d| d.about.contains("struck-at") && d.about.contains("coin:wd5"))
        .expect("disagreement revealed after reinstall");
    assert_eq!(dispute.subjects, ["mint:lundenwic", "mint:wessex-down"]);
    assert_eq!(id.holders_of("issuer-wd4"), ["person:offa"]);
    println!("reinstalled disagreements: {:?}", id.disagreements);

    // Every relation and holder quote reopens and is the original file text.
    let mut reopened = 0;
    for edge in &id.edges {
        let text = clean.reopen_evidence(&edge.evidence).unwrap();
        assert_eq!(Some(text.as_str()), edge.evidence.quote());
        assert!(original.contains(&text), "{text}");
        reopened += 1;
    }
    for holder in &id.holders {
        let text = clean.reopen_evidence(&holder.evidence).unwrap();
        assert!(original.contains(&text));
        reopened += 1;
    }
    assert_eq!(reopened, 6);

    // Typed answers through the read-only host, then exact reads, and nothing
    // in the installed root changes.
    let before = tree(&w.join("clean"));
    let receipt = match ok(
        &reader_host,
        Request::Ask {
            root: w.join("clean"),
            field: "coin.material".into(),
            subject: None,
            value: Some("gold".into()),
        },
    ) {
        Reply::Receipt(r) => r,
        other => panic!("{other:?}"),
    };
    assert_eq!(receipt.answer.rows.len(), 2);
    assert_eq!(receipt.answer.coverage.examined.len(), 20);
    assert!(receipt.answer.coverage.missing.is_empty());
    for row in &receipt.answer.rows {
        let passage = match ok(
            &reader_host,
            Request::Read {
                root: w.join("clean"),
                citation: CitationInput::Exact(ExactSelector::from_citation(&row.cite)),
            },
        ) {
            Reply::Passage(p) => p,
            other => panic!("{other:?}"),
        };
        assert!(original.contains(&passage.quote));
        assert!(passage.quote.contains("gold"));
    }
    assert_eq!(
        before,
        tree(&w.join("clean")),
        "read-only calls wrote nothing"
    );

    // A tampered relation quote in a package copy refuses to install.
    let bad = w.join("bad-pkg");
    fs::create_dir(&bad).unwrap();
    for e in fs::read_dir(w.join("pkg")).unwrap() {
        let p = e.unwrap().path();
        fs::copy(&p, bad.join(p.file_name().unwrap())).unwrap();
    }
    let graph = fs::read_to_string(bad.join("graph.json")).unwrap();
    assert!(graph.contains("struck at the Lundenwic mint by"));
    fs::write(
        bad.join("graph.json"),
        graph.replace(
            "struck at the Lundenwic mint by",
            "struck at the Eoforwic mint by",
        ),
    )
    .unwrap();
    let Err(err) = Store::new(w.join("clean2")).install(&bad, &at) else {
        panic!("tampered graph installed");
    };
    println!("tampered graph refused: {err:#}");
}

#[test]
fn a_deferred_document_cannot_carry_a_ruling() {
    let work = tempfile::tempdir().unwrap();
    let (mut recipe, docs, _) = wessex();
    let held = docs
        .iter()
        .find(|d| d.text.starts_with("# Halstead 2014 and Nkemdirim 2018"))
        .unwrap()
        .clone();
    recipe.deferred.insert(held.id.clone());
    let reader = Wessex {
        calls: Cell::new(0),
    };
    let g = Store::new(work.path().join("w"))
        .build_with_graph_reader(&recipe, docs, &reader, "scripted-wessex/1".into(), kinds())
        .unwrap();
    assert_eq!(reader.calls.get(), 19);
    assert!(
        g.identity()
            .edges_from("dates", "person:halstead")
            .is_empty()
    );
    let proposals = ProposedDecisions {
        entities: vec![
            ent("e-hal", "person:halstead", "person", "Halstead"),
            ent("e-wd5", "coin:wd5", "coin", "Coenwulf mancus"),
        ],
        relations: vec![rel(
            "r-hal",
            "dates",
            "person:halstead",
            "coin:wd5",
            quote(
                &held,
                "Both Halstead and Nkemdirim date the gold mancus of Coenwulf",
            ),
        )],
        ..Default::default()
    };
    let err = g
        .admit_decisions(&proposals.bind(g.reference()), &kinds())
        .unwrap_err();
    println!("deferred ruling refused: {err}");
    assert!(err.to_string().contains("unread"));
}

// ------------------------------------------------------------- estate ----

struct Port<'a>(&'a Snapshot);
impl Read for Port<'_> {
    fn reference(&self) -> &CorpusRef {
        self.0.reference()
    }
    fn query(&self, q: &Query) -> Result<Answer, Refusal> {
        self.0.query(q)
    }
    fn reopen(&self, c: &Citation) -> Result<Passage, Refusal> {
        self.0.reopen(c)
    }
}
impl ResearchPort for Port<'_> {
    fn support(&self, claim: &Fact, passage: &Passage) -> SemanticSupport {
        ceek_evidence::support(passage, claim)
    }
}

struct Counting(Cell<usize>, Vec<Vec<String>>);
impl Acquisition for Counting {
    fn acquire(&mut self, _: &ChildPlan, gaps: &[String]) -> Result<Vec<Row>, Refusal> {
        self.0.set(self.0.get() + 1);
        self.1.push(gaps.to_vec());
        Ok(vec![])
    }
}

const PRESS: &str = "# The tramway in the press\n\nThe Port Falkirk tramway was let to Dunsmuir & Croft at a contract sum of £214,000 according to the Herald.\nThe final construction cost to the council was therefore £232,400 by the Herald's own sum.\n";

fn falkirk(w: &Path) -> (Store, Store, PathBuf) {
    let dir = fixtures().join("falkirk");
    let recipe = Recipe::load(&dir.join("recipe.json")).unwrap();
    let a = Store::new(w.join("a"));
    a.build(&recipe, recipe.sources(&dir.join("source")).unwrap())
        .unwrap();
    // Corpus B: a verbatim copy of the construction account and a press report.
    let src = w.join("press");
    fs::create_dir(&src).unwrap();
    fs::copy(
        dir.join("source/act-and-construction.md"),
        src.join("act-and-construction.md"),
    )
    .unwrap();
    fs::write(src.join("press-report.md"), PRESS).unwrap();
    let mut press = recipe.clone();
    press.corpus = "falkirk-press".into();
    let b = Store::new(w.join("b"));
    b.build(&press, press.sources(&src).unwrap()).unwrap();
    (a, b, src)
}

fn record(s: &Snapshot, row: &Row, field: &str) -> Record {
    let doc = s.original(&row.cite).unwrap();
    let quote: String = doc
        .text
        .chars()
        .skip(row.cite.start)
        .take(row.cite.end - row.cite.start)
        .collect();
    Record {
        provenance: Provenance {
            at: row.cite.at.clone(),
            document: row.cite.document.clone(),
            origin: doc.origin.clone(),
            custody: doc.custody.clone(),
        },
        fields: [
            ("subject".to_owned(), Value::Text(row.fact.subject.clone())),
            (field.to_owned(), Value::Text(row.fact.value.clone())),
        ]
        .into_iter()
        .collect(),
        text: doc.text.clone(),
        anchor: Some(TextAnchor {
            start: row.cite.start,
            end: row.cite.end,
            quote,
        }),
    }
}

#[test]
fn two_corpus_question_and_mismatch_trace_to_original_text() {
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    let (a_store, b_store, press_dir) = falkirk(w);
    let a = a_store.current().unwrap();
    let b = b_store.current().unwrap();
    let (pa, pb) = (Port(&a), Port(&b));
    let estate = Estate::new(vec![&pa, &pb]).unwrap();
    assert_eq!(
        estate.pins(),
        [a.reference().clone(), b.reference().clone()]
    );

    // Survey both corpora for the question's two targets.
    let contract = estate.survey(&Query::field("tram.contract"));
    let cost = estate.survey(&Query::field("tram.cost"));
    assert!(contract.failures().is_empty() && cost.failures().is_empty());
    assert_eq!(contract.rows().len(), 3, "A act, B copy, B press");
    assert_eq!(cost.rows().len(), 3);

    // Credit: the verbatim copy never corroborates; the press report does.
    let claims = estate.claims(&contract.rows()).unwrap();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].verdict, Verdict::Passed);
    assert_eq!(claims[0].witnesses.len(), 2);
    assert!(
        claims[0]
            .witnesses
            .iter()
            .all(|c| !(c.at == *b.reference() && c.document == "act-and-construction.md"))
    );
    let cost_claims = estate.claims(&cost.rows()).unwrap();
    for c in &cost_claims {
        assert_ne!(c.verdict, Verdict::Passed, "{:?}", c.row.fact);
    }

    // Align A against B on subject; compare the stated cost.
    let left: Vec<Record> = cost.corpora[0]
        .answer
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| record(&a, r, "cost"))
        .collect();
    let right: Vec<Record> = cost.corpora[1]
        .answer
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| record(&b, r, "cost"))
        .collect();
    let spec = AlignSpec {
        keys: vec![FieldPair {
            left: "subject".into(),
            right: "subject".into(),
        }],
        values: vec![FieldPair {
            left: "cost".into(),
            right: "cost".into(),
        }],
    };
    let alignment = align(&left, &right, &spec).unwrap();
    assert_eq!(alignment.count(Classification::Matched), 1);
    assert_eq!(alignment.count(Classification::Conflicting), 1);
    let conflict = alignment
        .candidates
        .iter()
        .find(|c| c.classification == Classification::Conflicting)
        .unwrap();
    assert_eq!(conflict.differences[0].left, Value::Text("£223,400".into()));
    assert_eq!(
        conflict.differences[0].right,
        Value::Text("£232,400".into())
    );

    // Trace both sides back through the read-only host to the original bytes.
    let reader_host = Host::new(Capability::ReadOnly).allowing(w);
    let rows: Vec<Row> = cost.rows();
    let sides = [
        (
            conflict.left.as_ref().unwrap(),
            w.join("a"),
            fixtures().join("falkirk/source"),
        ),
        (
            conflict.right.as_ref().unwrap(),
            w.join("b"),
            press_dir.clone(),
        ),
    ];
    for (side, root, source) in sides {
        // The candidate keeps (pin, document) but no record or quote hash, so
        // the exact selector comes from the survey row with that provenance.
        let row = rows
            .iter()
            .find(|r| {
                r.cite.at == side.provenance.at && r.cite.document == side.provenance.document
            })
            .unwrap();
        let passage = match reader_host
            .dispatch(
                PROTOCOL,
                Request::Read {
                    root: root.clone(),
                    citation: CitationInput::Exact(ExactSelector::from_citation(&row.cite)),
                },
            )
            .unwrap()
        {
            Reply::Passage(p) => p,
            other => panic!("{other:?}"),
        };
        let anchor = side.anchor.as_ref().unwrap();
        assert_eq!(passage.quote, anchor.quote);
        assert_eq!(passage.origin, side.provenance.origin);
        println!(
            "origin {:?} document {:?}",
            side.provenance.origin, side.provenance.document
        );
        let bytes = fs::read_to_string(source.join(&side.provenance.document)).unwrap();
        let exact: String = bytes
            .chars()
            .skip(anchor.start)
            .take(anchor.end - anchor.start)
            .collect();
        assert_eq!(exact, anchor.quote, "offsets index the original file");
        println!(
            "traced {} @ {}: {:?}",
            side.provenance.document,
            &side.provenance.at.revision[..12],
            anchor.quote
        );
        // A partial selector refuses before I/O.
        let mut partial = ExactSelector::from_citation(&row.cite);
        partial.quote_hash = None;
        assert!(matches!(
            reader_host.dispatch(
                PROTOCOL,
                Request::Read {
                    root,
                    citation: CitationInput::Exact(partial),
                },
            ),
            Err(HostError::MissingSelector("quote_hash"))
        ));
    }

    // A follow-up for the contract alone needs no acquisition.
    let mut parent = Parent::new(
        &estate,
        "What did the Port Falkirk tramway cost?",
        Budget {
            searches: 4,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();
    let mut acq = Counting(Cell::new(0), vec![]);
    let plan = |targets: Vec<Query>| Plan {
        question: "contract".into(),
        targets,
        searches: 2,
        fetches: 2,
        rounds: 1,
    };
    let out = estate
        .follow_up(
            &mut parent,
            plan(vec![Query::field("tram.contract")]),
            &mut acq,
        )
        .unwrap();
    assert!(out.gaps.is_empty() && !out.acquisition_requested);
    assert_eq!(acq.0.get(), 0);
}

/// Findings in rewrite/audits/reading.md. B1 and 3 pin the repaired
/// behaviour (653aa66); 2 and 4 pin the open behaviour the audit routes.
#[test]
fn probe_findings() {
    let work = tempfile::tempdir().unwrap();
    let w = work.path();
    let (recipe, docs, _) = wessex();
    let reader = Wessex {
        calls: Cell::new(0),
    };
    let store = Store::new(w.join("w"));
    let g = store
        .build_with_graph_reader(
            &recipe,
            docs.clone(),
            &reader,
            "scripted-wessex/1".into(),
            kinds(),
        )
        .unwrap();
    assert_eq!(g.identity().edges.len(), 5);

    // B1a: a subset of a graph source copies the readings and the graph
    // layer of the copied documents, re-validated at the subset's own pin.
    let saved = Store::new(w.join("saved"))
        .subset(&g, "saved".into(), docs.clone())
        .unwrap();
    assert_eq!(
        saved
            .query(&Query::field("coin.material"))
            .unwrap()
            .rows
            .len(),
        2,
        "readings were copied"
    );
    // B1 inverted: every ruling whose evidence lies in a copied document is kept.
    assert_eq!(saved.identity().edges.len(), g.identity().edges.len());
    assert_eq!(saved.identity().holders.len(), g.identity().holders.len());
    assert_eq!(saved.kinds(), g.kinds());
    assert_eq!(
        saved.identity().disagreements.len(),
        g.identity().disagreements.len()
    );
    assert!(
        w.join(format!("saved/{}/graph.json", saved.reference().revision))
            .exists()
    );
    // The same through the writer host: research, then reuse.
    let writer = Host::new(Capability::Writer).allowing(w);
    let plan = Plan {
        question: "Which coins are gold?".into(),
        targets: vec![Query {
            value: Some("gold".into()),
            ..Query::field("coin.material")
        }],
        searches: 2,
        fetches: 4,
        rounds: 2,
    };
    fs::write(w.join("plan.json"), serde_json::to_vec(&plan).unwrap()).unwrap();
    let run = match ok(
        &writer,
        Request::Research {
            root: w.join("w"),
            plan: w.join("plan.json"),
            run: w.join("run"),
            step: false,
        },
    ) {
        Reply::Run(run) => run,
        other => panic!("{other:?}"),
    };
    assert!(run.finished);
    let reused = at_of(ok(
        &writer,
        Request::Reuse {
            root: w.join("w"),
            run: w.join("run"),
            destination: w.join("reused"),
        },
    ));
    let reused = Store::new(w.join("reused")).open(&reused).unwrap();
    let held: Vec<_> = reused.documents().iter().map(|d| d.id.clone()).collect();
    let before: usize = g
        .identity()
        .edges
        .iter()
        .filter(|e| held.contains(&e.evidence.document().to_owned()))
        .count();
    println!(
        "F1 host reuse: {} documents, {before} edges before, {} after",
        held.len(),
        reused.identity().edges.len()
    );
    assert_eq!(before, 3);
    assert_eq!(reused.identity().edges.len(), before);
    assert_eq!(reused.kinds(), g.kinds());

    // B1b: a later build or forced refresh of the same root through the
    // ordinary reader path would seal no graph layer. Before 653aa66 it moved
    // CURRENT to a revision with an empty identity. Now it is refused, makes
    // no reader call and leaves CURRENT where it was.
    //
    let calls = reader.calls.get();
    let err = store
        .build_with_reader(&recipe, docs.clone(), &reader, "scripted-wessex/1".into())
        .err()
        .expect("graph-less build refused")
        .to_string();
    println!("B1 build_with_reader: {err}");
    assert!(err.contains("holds graph readings"), "{err}");
    assert_eq!(reader.calls.get(), calls);
    assert_eq!(store.head().unwrap(), *g.reference());
    let current = store.current().unwrap();
    assert_eq!(current.identity().edges.len(), 5);
    let err = store
        .refresh_with_reader(&recipe, docs.clone(), &reader, "scripted-wessex/1".into())
        .err()
        .expect("graph-less refresh refused")
        .to_string();
    println!("B1 refresh_with_reader: {err}");
    assert!(err.contains("holds graph readings"), "{err}");
    assert_eq!(store.head().unwrap(), *g.reference());
    // The refusal applies only over a graph head: a v1 root still builds
    // and refreshes, and an unchanged refresh keeps its revision. Its empty
    // identity is the v1 snapshot finding 2 uses below.
    let v1 = Store::new(w.join("v1"));
    let first = v1
        .build_with_reader(&recipe, docs.clone(), &reader, "plain/1".into())
        .unwrap();
    let second = v1
        .refresh_with_reader(&recipe, docs.clone(), &reader, "plain/1".into())
        .unwrap();
    assert_eq!(first.reference(), second.reference());
    let current = v1.current().unwrap();

    // Finding 2: relation lookups return a bare list. An undeclared kind and a
    // corpus with no graph reading both answer "no edges", like a real miss.
    assert!(
        g.identity()
            .edges_from("undeclared-kind", "coin:wd5")
            .is_empty()
    );
    assert!(g.identity().edges_from("dates", "person:offa").is_empty());
    assert!(
        current
            .identity()
            .edges_from("struck-at", "coin:wd5")
            .is_empty()
    );

    // Finding 3 (closed by 653aa66): each estate gap names its target's
    // subject or value, and that text is what acquisition receives.
    let (a_store, b_store, _) = falkirk(w);
    let a = a_store.current().unwrap();
    let b = b_store.current().unwrap();
    let (pa, pb) = (Port(&a), Port(&b));
    let estate = Estate::new(vec![&pa, &pb]).unwrap();
    let mut parent = Parent::new(
        &estate,
        "q",
        Budget {
            searches: 9,
            fetches: 9,
            rounds: 9,
        },
    )
    .unwrap();
    let mut acq = Counting(Cell::new(0), vec![]);
    let out = estate
        .follow_up(
            &mut parent,
            Plan {
                question: "subject-constrained".into(),
                targets: vec![
                    Query {
                        field: "tram.cost".into(),
                        subject: Some("Wrong subject".into()),
                        value: None,
                    },
                    Query {
                        field: "tram.contract".into(),
                        subject: None,
                        value: Some("£999".into()),
                    },
                ],
                searches: 2,
                fetches: 1,
                rounds: 1,
            },
            &mut acq,
        )
        .unwrap();
    println!("F3 gaps: {:?}", out.gaps);
    assert_eq!(out.gaps.len(), 2);
    let named = |c: &str| out.gaps.iter().any(|g| g.contains(c));
    assert!(named("subject \"Wrong subject\""));
    assert!(named("value \"£999\""));
    assert_eq!(acq.1[0], out.gaps);

    // Finding 4: a plan whose search budget is smaller than its targets sends
    // the unsearched targets to acquisition without any local survey, even
    // when local evidence exists.
    let mut acq = Counting(Cell::new(0), vec![]);
    let out = estate
        .follow_up(
            &mut parent,
            Plan {
                question: "zero-search".into(),
                targets: vec![Query::field("tram.contract")],
                searches: 0,
                fetches: 1,
                rounds: 1,
            },
            &mut acq,
        )
        .unwrap();
    println!("F4 gaps: {:?}", out.gaps);
    assert!(out.surveys.is_empty());
    assert!(out.acquisition_requested);
    assert_eq!(acq.0.get(), 1);

    // Boundary: origins are namespaced by corpus name, so a copy of the same
    // file in another corpus is caught only by its text hash. One appended
    // newline makes the copy an independent second witness.
    let dir = fixtures().join("falkirk");
    let recipe = Recipe::load(&dir.join("recipe.json")).unwrap();
    let src = w.join("near-copy");
    fs::create_dir(&src).unwrap();
    let mut text = fs::read_to_string(dir.join("source/act-and-construction.md")).unwrap();
    text.push('\n');
    fs::write(src.join("act-and-construction.md"), text).unwrap();
    let mut near = recipe.clone();
    near.corpus = "falkirk-copy".into();
    let c_store = Store::new(w.join("c"));
    let c = c_store.build(&near, near.sources(&src).unwrap()).unwrap();
    let pc = Port(&c);
    let estate = Estate::new(vec![&pa, &pc]).unwrap();
    let rows = estate.survey(&Query::field("tram.contract")).rows();
    let claims = estate.claims(&rows).unwrap();
    println!(
        "near-copy witnesses: {:?}",
        claims[0]
            .witnesses
            .iter()
            .map(|c| &c.at.corpus)
            .collect::<Vec<_>>()
    );
    assert_eq!(claims[0].verdict, Verdict::Passed);
}
```

</details>
