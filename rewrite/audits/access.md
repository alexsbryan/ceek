# Audit: evidence access (REVIEW-audit-access)

Audited at lane commit `c4142cc73070a069f564c3e12d4eedb96ccce0b5` on
2026-12-22. The audit covers the four contracts before this row in
`ralph/next/ceek-breadth/STATE.md`: portable, sentences, acquisition and
questions. Paths are relative to `rewrite/crates/` unless they start at the
repository root.

**Verdict: closed. The two blocking defects, B1 and B2, both in
`ceek/src/acquisition.rs`, were repaired by the director in `5b6e632`
and re-verified on that commit (see
[Re-verification at 5b6e632](#re-verification-at-5b6e632)).** Findings
3–10 do not block. Each stays routed to the row that first consumes the
value involved.

- B1 (**repaired**): the grant's destination check and the HTTP transport
  read a URL's host differently. `http://attacker.test\x.example.org/`
  passed a `*.example.org` grant, but ureq connects to `attacker.test`. The
  admitted original's provenance then named the granted domain. It is now
  refused as `InvalidDestination` with zero calls.
- B2 (**repaired**): `GapAcquisition` capped external searches by the
  child plan, but not fetches. A child plan that debited one fetch from its
  parent made three external fetches. It now makes one.

All other checks passed: the four row tests, `cargo xtask rewrite`, the
four-core Wasm check, the Python suite and the integrated reproducer. Of
ten planted mutants, nine were caught. M1 survived because a second gate
refuses the same input, and M1b, which removes both gates, was caught.
Specifically:

- Publication without a licence, and with a grant that does not release
  Personal custody, is refused, and nothing appears at the destination.
- A research follow-up with no egress grant is refused with zero transport
  calls, and the parent budget is refunded.
- A real Falkirk question answered locally makes zero calls through a
  granted fake transport, even though the grant exists.
- A licensed package reinstalls in an empty root with the same documents,
  typed answers, quotes, and word and meaning hits.
- Credentials stay out of every serialized or debug artifact.
- The two package verifiers agree on damaged bytes and on wrong references.
  They disagree on five reference-consistent forgeries, which the Rust
  loader refuses and the standard-library verifier passes (finding 6).

This audit changed no product code. The reproducer and mutants ran in a
disposable copy of `rewrite/` and `quality/rewrite/verify_layers.py` under
`/tmp`. Everything ran offline, with no inference server, network, DNS
lookup or private corpus. B1 was shown with a fake transport and ureq's own
URL parser (`Request::request_url`). Nothing connected anywhere.

## Ledger

| Row | Unit commit | Paths touched (all owned) | Signature | Source / test lines (claimed = measured) |
| --- | --- | --- | --- | --- |
| portable | `b46465c` | `ceek-corpus/src/{lib,store,layers,portable}.rs`, `quality/rewrite/verify_layers.py`, `ceek/tests/portable.rs` | `Store::export(&self, &CorpusRef, &ExportOptions, &Path) -> Result<CorpusRef>`; `Snapshot::search_restored(&self, &SearchRequest) -> Result<SearchResult, Refusal>`; `verify_layers.verify(package, reference=None)` | +733−16 / +678 |
| sentences | `1527a22` | `ceek-evidence/src/{lib,sentences}.rs`, `ceek/tests/sentences.rs` | `assess(&impl Read, &impl Rulings, &[Statement]) -> Assessment`; `correction(..) -> Correction`; `falsifications(&Assessment) -> Vec<Falsification>` | +633 / +831 |
| acquisition | `60cc923` | `ceek/src/{lib,acquisition}.rs`, `ceek/tests/acquisition.rs` | `Acquirer::{local_only, new, http}`; `SearchPort`/`FetchPort`; `GapAcquisition<A>: ceek_research::Acquisition` | +1160 / +966 |
| questions | `c97ef81` | `ceek-research/src/{lib,questions}.rs`, `ceek/tests/questions.rs` | `plan_question(&str, &QuestionProposal, &Ontology, &[EvidenceRow], &[Query], &Budget) -> Result<QuestionPlan, Refusal>`; `audit_drafts(&QuestionProposal, &Ontology, &[EvidenceRow], &[JudgeDecision]) -> Result<QuestionAudit, Refusal>` | +652 / +692 |

Line counts come from `git diff --numstat <c>^ <c>`, and each matches its
commit body. For each row, `git diff --stat <c> HEAD -- <its paths>`
printed nothing, so its files are byte-identical at HEAD to its unit
commit. `git diff --stat 7824cbc HEAD` (the reading audit's landing) lists
exactly these 15 files plus `ralph/next/ceek-breadth/STATE.md`, so no row
wrote outside its ownership. The same command over `rewrite/Cargo.toml`,
`rewrite/Cargo.lock` and every crate's `Cargo.toml` printed nothing. No
dependency moved: acquisition's `ureq` was already a host dependency. Each
commit body names a failing caller, a passing command, skipped proof and
the delta.

None of the four modules is reachable from the CLI yet. `ceek --help` has
no export or acquisition command, and `grep` finds no caller of
`acquisition::`, `Store::export`, `sentences::` or `plan_question` under
`ceek/src/` outside the modules themselves. The `actions` and `investigate`
rows wire them up. The audit therefore exercised them through the library,
and the CLI only where a CLI path exists (`pack`, `install`, `research`).

## Commands run

| Command (from) | Result |
| --- | --- |
| `cargo test --locked --offline --test portable --test sentences --test acquisition --test questions` (`rewrite/`) | passed: 4 + 4 + 12 + 7 = 27 tests |
| `cargo xtask rewrite` (root) | passed: fmt, clippy, workspace tests and 4 `ceek-research` compile-fail doctests. `local_model` is ignored because it needs a named server. |
| `python3 -m unittest discover -s quality/rewrite` (root) | passed: 41 tests |
| `cargo check --offline --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` (copy, identical to the lane by `diff -rq`) | passed. `grep -n "std::\|extern crate std"` finds nothing in `sentences.rs` or `questions.rs`. |
| `cargo test --offline --locked -p ceek --test zz_access` (copy) | passed: 3 tests (`integrated_access`, `probe_findings`, `keep_package_for_inspection`) |
| `cargo clippy --offline --locked -p ceek --test zz_access -- -D warnings`, `cargo fmt -p ceek` (copy) | clean |
| `python3 -I mutants.py /tmp/access-audit` (copy) | 9 of 10 caught. M1 is refused by a second gate, and M1b, which removes both, is caught (table below). |
| `cargo run --offline --locked -q -p ceek -- --root $w/a build fixtures/falkirk/recipe.json fixtures/falkirk/source` (copy) | revision `5abbbbd9…1e30`, the same as the state audit's Falkirk build |
| `cargo run … -- --root $w/a export $w/pkg-export` | exit 2: `unrecognized subcommand 'export'` |
| `cargo run … -- --root $w/a pack $w/pkg`, then `python3 -I quality/rewrite/verify_layers.py $w/pkg --reference $w/ref.json`, then `cargo run … -- --root $w/b install $w/pkg $w/ref.json` | pack prints the same revision. The manifest has no `license` key (`grep -c license` = 0). Python prints `passed`, and install into an empty root succeeds (finding 4). |
| `cargo run … -- --root $w/b research plan.json $w/run` with targets `tram.engineer` subject "Tram depot" and `tram.cost` | `finished: true`. The gap is recorded with a broadened local follow-up (Amelia Voss). Both claims are `CouldNotJudge`. The research CLI has no egress path. |
| `python3 -I compare_records.py /tmp/access-audit/out/package` | for all 5 Falkirk documents, `numbering[i].record == reading.json[i].record`. `grep -c access-audit` over every JSON layer = 0, so no machine path appears in the package. |
| `diff -rq --exclude=target --exclude=zz_access.rs <lane>/rewrite /tmp/access-audit/rewrite` and `diff -q` of `verify_layers.py` | no output after every mutant was restored |

Setup: `python3 -I setup.py <lane> /tmp/access-audit` copied `rewrite/`
(including `target`) and `quality/rewrite/verify_layers.py` with
`shutil.copytree`. The test file `crates/ceek/tests/zz_access.rs` (992
lines, SHA-256 `000bf84d…9c6e4d`) was added there. Its re-verified form
(1033 lines, see [Re-verification](#re-verification-at-5b6e632)) is
reproduced in full at the end of this file. `$w` is `/tmp/access-audit/cli`.

## The integrated reproducer

`integrated_access` builds the Falkirk fixture. Its recipe custody is
`Personal`, so every document is Personal. Line numbers refer to the final
`zz_access.rs` below.

| Step | Observed |
| --- | --- |
| 1. Publication without a licence (l. 230) | `export` with licence `""` or `"   "` is refused (`export refused: missing license`). A `Public` grant over Personal documents is refused (`grant Public does not release act-and-construction.md with Personal custody`). Nothing exists at the destination after any refusal. The local v1 `pack` of the same revision succeeds without a licence. It installs into an empty root, and the Python verifier passes it (finding 4). |
| 2. Licensed export (l. 267) | `CC-BY-4.0` with a `Personal` grant and toy three-wide embeddings over all passages. `Store::verify_package` and `verify_layers.py --reference` both pass. |
| 3. Verifier comparison (l. 287) | Ten packages, each with the manifest digest recomputed so that only the semantic checks can refuse. See [the verifier matrix](#the-two-package-verifiers). Without `--reference`, the Python verifier passes a package whose grant was forged. |
| 4. Empty-root reinstall (l. 371) | Same documents and the same `tram.cost` rows (`£223,400`). Each citation reopens to the same quote. `search_restored` with no supplied embeddings gives `Hits`. Its word and meaning passage IDs equal the source's with explicit embeddings, and no encoder is called. |
| 5. No egress grant (l. 424) | `Estate::follow_up` with a gap (`tram.engineer` subject "Tram depot") through `GapAcquisition` over `Acquirer::new(provider, fake, None, ..)` is refused with `external acquisition requires an explicit consent grant (local-only default)`. The fake records 0 calls, the admit hook runs 0 times, `spent()` is zero, and the parent budget is refunded to exactly 4/4/2. `Acquirer::local_only()` is also refused, again with the parent refunded. |
| 6. Local-only question (l. 484) | The question is "What did the Port Falkirk tramway finally cost, and who engineered its cable section?". `plan_question` makes no search intents because both targets are answered from reopened evidence. The proposed `tram.architect` target is rejected by name, and that keeps the engineer subquestion unresolved. `follow_up` through a **granted** fake makes 0 calls with `acquisition_requested == false`. `audit_drafts` returns: the `£223,400` cost draft with one supported decision → `CouldNotJudge` (single origin); the engineer draft without a decision → `NeverRan`; `£223,401` rejected as an unsupported fact. `sentences::assess` returns: `£223,400` → `Supported` with 1 independent origin; `£223,401` on the same witness → `Contradicted`, plus one falsification record quoting `£223,400`; a witness pinned to another revision → `Reopening::Failed` and `CitationInvalid`. |
| 7. Artifacts (l. 679) | One granted search and fetch, then a fetch to `elsewhere.test`, which is refused (`DestinationDenied`) with no third call. The credential canary goes only to the search POST, and the fetch carries no headers. These all exclude the canary: the JSON of the search response, the original with its provenance and the grant, and the debug forms of the acquirer, provider, transport requests and original. The original's custody is `Public`, and `Original::verify` passes. No package file contains the temporary path. |

### The two package verifiers

`Store::verify_package` loads the package in memory through the same
loader as install. `verify_layers.py` reads only the manifest, the JSON
layers and digests, and never decodes Parquet. Each row below is a copy of
the licensed package with one change, and the manifest's reference is
recomputed except where noted.

| Case | Change | Rust | Python |
| --- | --- | --- | --- |
| intact | none | pass | pass |
| parquet-byte | one byte flipped in `documents.parquet`, original reference | refuse | refuse |
| wrong-reference | reference revision `0…0` | refuse | refuse |
| license-null | `license: null` | refuse | refuse |
| grant-public | `grant: "Public"` over Personal documents | refuse | **pass** |
| record-digest | `numbering[0].record` replaced | refuse | **pass** |
| numbering-swap | first two numbering IDs swapped | refuse | **pass** |
| embed-unknown-passage | one vector's `passage_id` replaced, layer digest patched | refuse | **pass** |
| embed-drop-one | one vector removed, layer digest patched | refuse | **pass** |
| encoder-renamed | encoder renamed consistently in layer and manifest | pass | pass |

The last row is expected: a holder of both the package and its reference
can rename an encoder, as `rewrite/README.md` says of digests. At install,
a query stamped with the original encoder is refused, as the row test
`encoder_mismatch_damaged_embeddings_and_local_v1_shape` shows. The five
bold rows are finding 6.

## Negative controls

`python3 -I /tmp/access-scripts/mutants.py /tmp/access-audit` makes each
change as one exact, unique string replacement (asserted). It runs
`cargo test --offline --locked -p ceek --no-fail-fast --test zz_access
--test <row test>`, restores the original bytes and checks their digest.
The final run used the formatted reproducer below.

| # | File | Planted change | Caught by |
| --- | --- | --- | --- |
| M1 | `ceek-corpus/src/portable.rs` | `export`: drop `ensure!(!license.is_empty(), …)` | **not caught**: the staged package's own load refuses it with `missing license` (`validate_identity`). This is defence in depth, not a gap. |
| M1b | `portable.rs` | drop both licence checks (export and `validate_identity`) | `integrated_access`, `portable::export_requires_license_and_sufficient_grant_and_promotes_privately` |
| M2 | `portable.rs` | `Grant::Public` releases `Personal` | `integrated_access`, `portable::export_requires_license_…` |
| M3 | `portable.rs` | `validate_identity`: skip the record-numbering comparison | `integrated_access` (record-digest row), `portable::refuses_wrong_version_renumbering_and_damaged_layers` |
| M4 | `quality/rewrite/verify_layers.py` | skip the reference revision comparison | `integrated_access` (wrong-reference row), `portable::portable_reinstall_restores_parity_without_inference` |
| M5 | `ceek/src/acquisition.rs` | `search` without a grant falls back to an implicit `*.example.org` grant | `integrated_access` (step 5: calls ≠ 0), `acquisition::no_grant_is_local_only_and_makes_zero_calls` |
| M6 | `acquisition.rs` | `check_common`: skip `allows_host` | `integrated_access` (step 7), `probe_findings`, `acquisition::scope_release_and_destination_are_enforced_before_any_call` |
| M7 | `ceek-evidence/src/sentences.rs` | every reopened witness is `Supported` | `integrated_access` (step 6), 3 of 4 `sentences` tests |
| M8 | `ceek-research/src/questions.rs` | a missing judge decision yields `Passed` | `integrated_access` (step 6), `questions::missing_judge_cannot_pass_and_unassessed_is_never_ran` |
| M9 | `questions.rs` | `independent`: any two distinct citations count, whatever their origin or text | `questions::missing_judge_cannot_pass_…` only. The reproducer's local question has one origin per fact, so it cannot see this. |

## Re-verification at 5b6e632

The director's commit `5b6e632` changed only `ceek/src/acquisition.rs`
(+21 −2) and `ceek/tests/acquisition.rs` (+105). In `parse_url`, it
refuses any URL that contains `\` before splitting the authority (B1). In
`acquire_gaps`, it caps external fetches at `child.plan.fetches` and
decrements the cap after each fetch (B2). The two new row tests are
`backslash_in_url_is_refused_before_any_call` and
`gap_acquisition_caps_external_fetches_at_the_child_plan`. On 2026-12-22,
at `5b6e632`:

| Command (from) | Result |
| --- | --- |
| `python3 -I setup.py <lane> /tmp/access-recheck`, then the reproducer extracted from this file (copy) | 992 lines, SHA-256 `000bf84d…9c6e4d`, the same as the original run. `diff -rq --exclude=target --exclude=zz_access.rs` against the lane printed nothing. |
| `cargo test --offline --locked -p ceek --no-fail-fast --test zz_access`, unchanged reproducer (copy) | 2 passed, 1 failed. `probe_findings` panicked at l. 789: `unwrap()` on `Err(InvalidDestination("URL must not contain a backslash"))`. The probe pinned the old behaviour, so the repair broke it as expected. |
| The same command after the edits below, plus `cargo fmt -p ceek` and `cargo clippy --offline --locked -p ceek --test zz_access -- -D warnings` (copy) | passed: 4 tests (`integrated_access`, `probe_findings`, `probe_b1_entry_points`, `keep_package_for_inspection`). Clippy was clean. |
| `cargo test --locked --offline --test portable --test sentences --test acquisition --test questions` (`rewrite/`) | passed: 4 + 4 + 14 + 7 = 29 tests |
| `cargo xtask rewrite` (root) | passed |
| `python3 -I /tmp/access-scripts/replant.py /tmp/access-recheck` (copy) | R1 and R2 were both caught (table below). The original bytes were restored and their digests checked, and `diff -rq` against the lane printed nothing afterwards. |

Reproducer edits, all in the disposable copy:

- B1, `probe_findings` (l. 769): the backslash fetch under a
  `*.example.org` grant now expects `InvalidDestination`, 0 fake calls and
  `spent() == Budget::default()`. ureq still parses the host as
  `attacker.test`, so the refusal is what keeps the two parsers apart.
- B2, `probe_findings` (l. 820): the case is the same as before (parent
  4/4/2, child plan `searches: 2, fetches: 1`,
  `GapAcquisition::with_limits(3, 3)`, acquirer 4/4, three hits). It now
  expects `spent() == {searches: 1, fetches: 1}`, exactly 2 fake calls (one
  search, one fetch), one admitted original and `parent.budget.fetches ==
  3`. The child debited one fetch and made one fetch.
- New `probe_b1_entry_points` (l. 999): B1's correction named three entry
  points, and the row test covers only fetch. `Provider::new` with
  `https://attacker.test\x.example.org/api` is `InvalidDestination`. A
  search whose response contains the hit
  `http://attacker.test\x.example.org/payload` is refused as
  `InvalidDestination` after the one search POST, and no fetch is spent.

Each plant reverts one hunk of `5b6e632` in the copy with an exact, unique
string replacement:

| # | Planted change in `ceek/src/acquisition.rs` | Caught by |
| --- | --- | --- |
| R1 | `parse_url`: `if raw.contains('\\')` → `if false && raw.contains('\\')` | `acquisition::backslash_in_url_is_refused_before_any_call` (panics on `http://attacker.test\x.example.test/`), `zz_access::probe_findings` (`unwrap_err()` on an `Ok` original whose origin names `x.example.org`), `zz_access::probe_b1_entry_points` |
| R2 | `acquire_gaps`: drop the `external_fetches == 0` guard and the decrement together. Dropping only the guard would fail on a `usize` underflow, not on the cap. | `acquisition::gap_acquisition_caps_external_fetches_at_the_child_plan` (`left: 4, right: 2` calls), `zz_access::probe_findings` (`spent()` was `{searches: 1, fetches: 3}`, which is the original B2 observation, and 1 was expected) |

Each repair is checked by its own new row test, which fails when the
repair is reverted. Finding 10 (a credential over plain `http`) did not
ride with the B1 repair. `Provider::new` still accepts an `http://`
endpoint with a credential. The finding stays routed as written.

## Findings

### Blocking

Both were repaired in `5b6e632` and re-verified (see
[Re-verification](#re-verification-at-5b6e632)). Each finding below
describes the code at `c4142cc` as it was observed then.

**B1 (repaired in `5b6e632`). The destination policy can be bypassed with
a backslash (`acquisition.rs:989`).** `parse_url` ends the authority at
`/`, `?` or `#`. The WHATWG parser that ureq uses (`url` 2.5.9 under ureq
2.12.1) also ends it at `\` for http and https. So the grant and the
transport see different hosts. Reproducer as first run (`zz_access.rs`
l. 769, now asserting the refusal):

```rust
let url = "http://attacker.test\\x.example.org/payload";
// grant destinations ["*.example.org"]
acquirer.fetch(&FetchRequest { scope: "run-1".into(), url: url.into(), release: ReleaseClass::PublicWeb })
// -> Ok(original); fake transport called once
ureq::get(url).request_url().unwrap().host()  // -> "attacker.test"
original.provenance.origin                    // -> the URL naming x.example.org
```

The same fetch to `http://attacker.test/payload` is `DestinationDenied`. A
hostile search hit can therefore send a granted acquirer to any host on
port 80 or 443. It can also plant bytes whose provenance names the granted
domain. This violates the acquisition contract ("enforce … destination
policy … before each request") and the research case's reject clause "no
… unsafe egress".

*Smallest correction:* in `parse_url`, refuse any URL containing `\`
(`InvalidDestination("URL must not contain a backslash")`). Add a row test
in `ceek/tests/acquisition.rs`: fetch
`http://attacker.test\x.example.org/` under `*.example.org` and expect
`InvalidDestination` with zero fake calls. Apply the same test to a search
hit URL. Both `Provider::new` and search hits go through `parse_url`, so
the one change covers all three entry points.

*Repair:* `5b6e632` applied this correction. Its row test checks four
backslash URLs through fetch. `probe_b1_entry_points` in the reproducer
checks the provider endpoint and a search hit.

**B2 (repaired in `5b6e632`). External fetches ignore the child plan's
fetch allowance (`acquisition.rs:1102-1140`).** `acquire_gaps` bounds
external searches by `child.plan.searches − surveyed` (l. 1107-1108).
Fetches are bounded only by `fetch_per_search` and the acquirer's own
budget (l. 1128). Reproducer as first run (`zz_access.rs` l. 820, now
asserting the cap): the parent budget is 4/4/2, and a child plan with
`searches: 2, fetches: 1` debits one fetch from it. Through
`GapAcquisition::with_limits(3, 3)` over an acquirer budget of 4/4, the run
made 1 search and **3** fetches (`spent() == {searches: 1, fetches: 3}`),
while `parent.budget.fetches == 3`. Equal budgets on searches *and* fetches
are a hard condition for the DRB flights (`quality/rewrite/DONE.md`). The
`investigate` row composes exactly this bridge.

*Smallest correction:* track `external_fetches = child.plan.fetches` in
`acquire_gaps`, as `external_searches` is tracked. Stop fetching at zero
and decrement after each fetch, including one whose transport fails, since
`Acquirer` debits before sending. Add a row test reusing the reproducer's
numbers, expecting `spent().fetches == 1` and exactly 2 fake calls.

*Repair:* `5b6e632` applied this correction. The cap is decremented only
after `fetch` returns `Ok`. A failed fetch returns from `acquire_gaps`
through `?`, so no later fetch in that call can exceed the cap.

### Not blocking

3. **The release class of an outgoing query is declared by the caller, not
   derived (`acquisition.rs:1120-1125`).** In the reproducer (l. 886), every
   document in the estate is Personal. `GapAcquisition` still sends
   `tram.engineer subject Tram depot` as `public-web`, because that is the
   class it was constructed with. In the row's own
   `gap_acquisition_uses_remaining_plan_search_after_local_survey` the
   corpus is Personal as well. Plan targets are operator-authored today.
   Gap-derived follow-ups (`gaps.rs`) can carry subject and value strings
   read from the corpus. *Route to `investigate`:* derive the floor from
   the custody of `child.pins`, or refuse `PublicWeb` when a constrained
   target comes from a Personal pin.
4. **The licence gate covers only `Store::export`.** The CLI has no export
   command. `ceek pack` publishes a Personal corpus with no licence or
   grant, `install` accepts the package, and both verifiers pass it. This
   preserves local v1 semantics, as the portable row required. However,
   case.portability's "missing license or grant … refuse" holds only for
   portable packages. *Route to `actions`* ("permitted install and
   publication"). Route publication through `export`, and decide whether
   installing an unlicensed v1 package counts as permitted.
5. **A passed claim about another field closes a subquestion
   (`questions.rs:512-639`).** `audit_drafts` never checks that a draft's
   fact matches one of its subquestion's targets. In the reproducer
   (l. 897), a subquestion targets `x.cost`. A draft filed under it asserts
   `x.owner = Ada`, has two independent supported witnesses and gets
   `Passed`, and `unresolved` is then empty. No claim answers the cost.
   *Route to `investigate`*, which first consumes `QuestionAudit`, or to a
   questions repair. Reject a draft whose fact matches none of its
   subquestion's accepted targets, reason `"irrelevant to subquestion"`.
6. **The standard-library verifier passes five forgeries that the Rust
   loader refuses**, all with a consistent reference (see the matrix). Two
   are checkable without Parquet. `numbering[i].record` equals
   `reading.json[i].record` for every Falkirk document, so a changed record
   digest is visible. When documents take the recipe's custody, the grant
   can be checked against `recipe.json`'s `custody`. Without `--reference`
   the script prints `passed` for an internally consistent but forged
   package. *Route to the portability final reviewer.* "Validate
   independently" is partial: independent of the engine, but blind to
   custody, document IDs and passage sets. Its docstring should say so, and
   `--reference` should probably be required.
7. **No production `Rulings` exists.** The only snapshot adapter is in
   `ceek/tests/sentences.rs:273-330`, and it takes `graph_recorded` from a
   caller-supplied bool. *Route to `actions`* (prove, falsify): implement
   `Rulings` beside `Snapshot`, deriving `graph_recorded` from the
   manifest's graph layer.
8. **`rewrite/README.md` is stale.** Line 214 says v1 "explicitly has no
   embedding space", but a portable package now carries one. The README
   does not mention export, licence, grant, `verify_layers.py` or the
   consent-bound HTTP adapter. None of the four rows owned the README
   (AGENTS rule 6). *Route to the director* for the next README owner.
9. **`EvidenceRow` origin and text hash are trusted as supplied.**
   `audit_drafts` credits independence from those strings (`questions.rs`
   `independent`). The pure core cannot reopen them. *Route to
   `investigate`:* build every `EvidenceRow` only from `Read::reopen` at
   the row's own pin, as `evidence_rows` does in the reproducer.
10. **A credential can be sent over plain HTTP.** `Provider::new` accepts
    an `http://` search endpoint and attaches `Authorization` to it
    (`acquisition.rs:191-217`, `816-818`). This is minor. *Ride with the B1
    repair if the director agrees:* refuse a credential unless the endpoint
    is `https`, or loopback for local tests.

## Boundaries and what was not proved

- Offline only. B1 was shown on ureq's parsed host, not on a live socket.
  No DNS lookup or connection was made. `HttpTransport` itself
  (`acquisition.rs:367-414`) was not exercised: proxies off, redirects 0,
  bounded read.
- Synthetic scale: one five-document Falkirk corpus and toy three-wide
  embeddings. No live model, real encoder, large real layer or second
  corpus custody mix. Recall parity covers the top 3 word and meaning hits.
- Nothing was published. No receipt under `quality/rewrite/proofs/` was
  written or changed. This audit awards no case credit. case.portability
  still needs "acquire from a recipe" at declared scale, and case.research
  still needs the consented live web run, which only the supervisor can
  perform.

## The reproducer

`rewrite/crates/ceek/tests/zz_access.rs` in the disposable copy, verbatim,
as re-verified at `5b6e632` (1033 lines, SHA-256 `6bd73608…53145caf`). It
differs from the original run in only three places: the B1 and B2 edits
in `probe_findings` and the new `probe_b1_entry_points`. All three are
described under [Re-verification](#re-verification-at-5b6e632):

```rust
//! REVIEW-audit-access integrated reproducer. Disposable copy only.
//!
//! `integrated_access` walks one Falkirk corpus through publication without a
//! licence, a licensed portable export, both package verifiers, an empty-root
//! reinstall, a research follow-up with no egress grant and a local-only
//! question with a granted fake transport, then inspects the artifacts.
//! `probe_findings` pins the audit's numbered findings as observed behaviour.
use ceek::acquisition::{
    Acquirer, AcquisitionError, AdmitOriginal, Budget, FetchPort, FetchRequest, GapAcquisition,
    Grant, Original, Provider, ReleaseClass, SearchPort, SearchRequest, Transport, TransportError,
    TransportRequest, TransportResponse,
};
use ceek_corpus::portable::{ExportOptions, Grant as ExportGrant};
use ceek_corpus::retrieval::{
    EmbeddingStamp, Embeddings, Normalization, PassageEmbedding, RetrievalState,
    SearchRequest as CorpusSearch, VectorQuery,
};
use ceek_corpus::{Recipe, Snapshot, Store};
use ceek_evidence::sentences::{self, Conflict, NoRulings, Reopening, Statement};
use ceek_research::{
    Budget as ResearchBudget, Cardinality, DraftClaim, Estate, EvidenceRow, JudgeDecision,
    Ontology, Parent, Plan, ProposedSubquestion, QuestionProposal, ResearchPort, Verdict,
    audit_drafts, plan_question,
};
use corpus_protocol::{
    Answer, Citation, CorpusRef, Custody, Fact, Passage, Query, Read, Refusal, Row, SemanticSupport,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

const CANARY: &str = "Bearer SECRET-CANARY-7f3a";

// ---------- fake transport ----------
#[derive(Clone, Default)]
struct Fake {
    state: Rc<RefCell<(Vec<TransportRequest>, VecDeque<TransportResponse>)>>,
}
impl Fake {
    fn with(replies: Vec<TransportResponse>) -> Self {
        let fake = Self::default();
        fake.state.borrow_mut().1 = replies.into();
        fake
    }
    fn calls(&self) -> Vec<TransportRequest> {
        self.state.borrow().0.clone()
    }
}
impl Transport for Fake {
    fn send(&mut self, request: &TransportRequest) -> Result<TransportResponse, TransportError> {
        let mut state = self.state.borrow_mut();
        state.0.push(request.clone());
        state
            .1
            .pop_front()
            .ok_or_else(|| TransportError::new("unexpected fake call"))
    }
}
fn ok(body: &[u8]) -> TransportResponse {
    TransportResponse::new(200, vec![], body.to_vec())
}
fn hits(urls: &[&str]) -> Vec<u8> {
    let results: Vec<Value> = urls.iter().map(|u| json!({ "url": u })).collect();
    serde_json::to_vec(&json!({ "results": results })).unwrap()
}
fn provider() -> Provider {
    Provider::new("fake", "https://search.example.org/api")
        .unwrap()
        .with_credential(CANARY)
}
fn grant(destinations: &[&str]) -> Grant {
    Grant {
        id: "g-1".into(),
        provider: "fake".into(),
        scope: "run-1".into(),
        release_floor: ReleaseClass::PublicWeb,
        destinations: destinations.iter().map(|d| d.to_string()).collect(),
    }
}
struct NoAdmit(Rc<RefCell<usize>>);
impl AdmitOriginal for NoAdmit {
    fn admit(&mut self, _: &Original) -> Result<Vec<Row>, AcquisitionError> {
        *self.0.borrow_mut() += 1;
        Ok(vec![])
    }
}

// ---------- corpus helpers ----------
fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/falkirk")
}
fn falkirk(root: &Path) -> Snapshot {
    let recipe = Recipe::load(&fixtures().join("recipe.json")).unwrap();
    let docs = recipe.sources(&fixtures().join("source")).unwrap();
    Store::new(root).build(&recipe, docs).unwrap()
}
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
fn toy_embeddings(snapshot: &Snapshot) -> Embeddings {
    let vectors = snapshot
        .passages()
        .into_iter()
        .map(|p| {
            let money = p.text.contains('£') as u8 as f32;
            PassageEmbedding {
                document_id: p.document_id,
                passage_id: p.passage_id,
                vector: vec![
                    money + 0.1,
                    1.0 - money + 0.1,
                    (p.text.len() % 7) as f32 + 0.1,
                ],
            }
        })
        .collect();
    Embeddings {
        stamp: EmbeddingStamp {
            encoder: "toy/1".into(),
            normalization: Normalization::None,
            dimension: 3,
            pin: snapshot.reference().clone(),
        },
        vectors,
    }
}
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
}
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
/// Rewrite the manifest and return the matching reference, as a forger
/// holding both the package and its reference would.
fn forge(package: &Path, change: impl FnOnce(&mut Value)) -> CorpusRef {
    let path = package.join("manifest.json");
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(&path, &bytes).unwrap();
    CorpusRef {
        version: 1,
        corpus: value["corpus"].as_str().unwrap().into(),
        revision: sha(&bytes),
    }
}
/// Rewrite a JSON layer and patch its digest into the manifest.
fn forge_layer(
    package: &Path,
    file: &str,
    key: &str,
    change: impl FnOnce(&mut Value),
) -> CorpusRef {
    let path = package.join(file);
    let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    change(&mut value);
    let bytes = serde_json::to_vec(&value).unwrap();
    fs::write(&path, &bytes).unwrap();
    let digest = sha(&bytes);
    forge(package, |m| m[key] = json!(digest))
}
fn python(package: &Path, reference: Option<&CorpusRef>, scratch: &Path) -> (bool, String) {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../quality/rewrite/verify_layers.py");
    let mut command = Command::new("python3");
    command.arg("-I").arg(script).arg(package);
    if let Some(reference) = reference {
        let path = scratch.join("ref.json");
        fs::write(&path, serde_json::to_vec(reference).unwrap()).unwrap();
        command.arg("--reference").arg(path);
    }
    let out = command.output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).trim().to_string(),
    )
}
fn evidence_rows(port: &Port<'_>, query: &Query) -> Vec<EvidenceRow> {
    port.query(query)
        .unwrap()
        .rows
        .into_iter()
        .map(|row| {
            let passage = port.reopen(&row.cite).unwrap();
            EvidenceRow::new(row, passage.origin, passage.text_hash)
        })
        .collect()
}

#[test]
fn integrated_access() {
    let temp = tempfile::tempdir().unwrap();
    let source_root = temp.path().join("source-root");
    let source = falkirk(&source_root);
    let at = source.reference().clone();
    assert!(
        source
            .documents()
            .iter()
            .all(|d| d.custody == Custody::Personal)
    );
    let store = Store::new(&source_root);
    let mut ledger = Vec::new();

    // 1. Publication without a licence or with an insufficient grant.
    for (license, grant, needle) in [
        ("", ExportGrant::Personal, "missing license"),
        ("   ", ExportGrant::Personal, "missing license"),
        ("CC-BY-4.0", ExportGrant::Public, "does not release"),
    ] {
        let out = temp.path().join(format!("refused-{}", ledger.len()));
        let err = store
            .export(
                &at,
                &ExportOptions {
                    license: license.into(),
                    grant,
                    embeddings: None,
                },
                &out,
            )
            .unwrap_err();
        assert!(format!("{err:#}").contains(needle), "{err:#}");
        assert!(!out.exists(), "refused export left {}", out.display());
        ledger.push(format!(
            "export license={license:?} grant={grant:?}: {err:#}"
        ));
    }
    // The local v1 pack carries no licence and is still accepted (finding 4).
    let v1 = temp.path().join("v1");
    store.pack(&at, &v1).unwrap();
    let v1_manifest: Value =
        serde_json::from_slice(&fs::read(v1.join("manifest.json")).unwrap()).unwrap();
    assert!(v1_manifest.get("license").is_none());
    let v1_root = Store::new(temp.path().join("v1-root"));
    assert_eq!(
        v1_root.install(&v1, &at).unwrap().documents(),
        source.documents()
    );
    assert_eq!(python(&v1, Some(&at), temp.path()), (true, String::new()));

    // 2. Licensed export with embeddings, then both verifiers on intact bytes.
    let embeddings = toy_embeddings(&source);
    let package = temp.path().join("package");
    let portable = store
        .export(
            &at,
            &ExportOptions {
                license: "CC-BY-4.0".into(),
                grant: ExportGrant::Personal,
                embeddings: Some(embeddings.clone()),
            },
            &package,
        )
        .unwrap();
    Store::verify_package(&package, &portable).unwrap();
    assert_eq!(
        python(&package, Some(&portable), temp.path()),
        (true, String::new())
    );

    // 3. Verifier comparison: every tamper recomputes the manifest reference.
    let mut matrix: Vec<(&str, bool, bool)> = Vec::new();
    let mut case = |name: &'static str, tamper: &dyn Fn(&Path) -> CorpusRef| {
        let dir = temp.path().join(format!("tamper-{name}"));
        copy_dir(&package, &dir);
        let reference = tamper(&dir);
        let rust = Store::verify_package(&dir, &reference).is_ok();
        let (py, _) = python(&dir, Some(&reference), temp.path());
        matrix.push((name, rust, py));
    };
    case("intact", &|_| portable.clone());
    case("parquet-byte", &|dir| {
        let mut bytes = fs::read(dir.join("documents.parquet")).unwrap();
        let last = bytes.len() / 2;
        bytes[last] ^= 0x55;
        fs::write(dir.join("documents.parquet"), bytes).unwrap();
        portable.clone()
    });
    case("wrong-reference", &|_| CorpusRef {
        revision: "0".repeat(64),
        ..portable.clone()
    });
    case("license-null", &|dir| {
        forge(dir, |m| m["license"] = Value::Null)
    });
    case("grant-public", &|dir| {
        forge(dir, |m| m["grant"] = json!("Public"))
    });
    case("record-digest", &|dir| {
        forge(dir, |m| m["numbering"][0]["record"] = json!("a".repeat(64)))
    });
    case("numbering-swap", &|dir| {
        forge(dir, |m| {
            let a = m["numbering"][0]["id"].clone();
            m["numbering"][0]["id"] = m["numbering"][1]["id"].clone();
            m["numbering"][1]["id"] = a;
        })
    });
    case("embed-unknown-passage", &|dir| {
        forge_layer(dir, "embeddings.json", "embeddings", |layer| {
            layer["vectors"][0]["passage_id"] = json!("no-such-passage");
        })
    });
    case("embed-drop-one", &|dir| {
        forge_layer(dir, "embeddings.json", "embeddings", |layer| {
            layer["vectors"].as_array_mut().unwrap().pop();
        })
    });
    case("encoder-renamed", &|dir| {
        let path = dir.join("embeddings.json");
        let mut layer: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        layer["stamp"]["encoder"] = json!("other/1");
        let bytes = serde_json::to_vec(&layer).unwrap();
        fs::write(&path, &bytes).unwrap();
        let digest = sha(&bytes);
        forge(dir, |m| {
            m["embeddings"] = json!(digest);
            m["embed_space"]["encoder"] = json!("other/1");
        })
    });
    eprintln!("verifier matrix (case, rust passes, python passes): {matrix:#?}");
    let expect: BTreeMap<&str, (bool, bool)> = BTreeMap::from([
        ("intact", (true, true)),
        ("parquet-byte", (false, false)),
        ("wrong-reference", (false, false)),
        ("license-null", (false, false)),
        ("grant-public", (false, true)),
        ("record-digest", (false, true)),
        ("numbering-swap", (false, true)),
        ("embed-unknown-passage", (false, true)),
        ("embed-drop-one", (false, true)),
        ("encoder-renamed", (true, true)),
    ]);
    for (name, rust, py) in &matrix {
        assert_eq!(
            expect[name],
            (*rust, *py),
            "verifier disagreement changed for {name}"
        );
    }
    // Without --reference the stdlib verifier passes a forged manifest.
    let forged = temp.path().join("tamper-grant-public");
    assert!(python(&forged, None, temp.path()).0);

    // 4. Empty-root reinstall: documents, typed answers, citations, recall.
    let installed_store = Store::new(temp.path().join("installed"));
    let installed = installed_store.install(&package, &portable).unwrap();
    assert_eq!(installed.documents(), source.documents());
    let cost = Query::field("tram.cost");
    let before = source.query(&cost).unwrap();
    let after = installed.query(&cost).unwrap();
    assert_eq!(before.rows.len(), after.rows.len());
    for (a, b) in before.rows.iter().zip(&after.rows) {
        assert_eq!(a.fact, b.fact);
        assert_eq!(
            source.reopen(&a.cite).unwrap().quote,
            installed.reopen(&b.cite).unwrap().quote
        );
    }
    let query_vector = embeddings.vectors[0].vector.clone();
    let meaning = |snapshot: &Snapshot, embeddings: Option<Embeddings>| {
        let stamp = EmbeddingStamp {
            pin: snapshot.reference().clone(),
            ..embeddings_stamp_of(snapshot, &embeddings)
        };
        snapshot
            .search_restored(&CorpusSearch {
                words: Some("cost".into()),
                meaning: Some(VectorQuery {
                    stamp,
                    vector: query_vector.clone(),
                    min_score: None,
                }),
                embeddings,
                limit: 3,
            })
            .unwrap()
    };
    let src_hits = meaning(&source, Some(embeddings.clone()));
    let inst_hits = meaning(&installed, None);
    assert_eq!(inst_hits.meaning.state, RetrievalState::Hits);
    let ids = |r: &ceek_corpus::retrieval::SearchResult| {
        (
            r.word
                .hits
                .iter()
                .map(|h| h.passage_id.clone())
                .collect::<Vec<_>>(),
            r.meaning
                .hits
                .iter()
                .map(|h| h.passage_id.clone())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(ids(&src_hits), ids(&inst_hits));

    // 5. Research follow-up with no egress grant: refused, zero calls, refund.
    let port = Port(&installed);
    let estate = Estate::new(vec![&port]).unwrap();
    let budget = ResearchBudget {
        searches: 4,
        fetches: 4,
        rounds: 2,
    };
    let mut parent = Parent::new(&estate, "Who designed the tram depot?", budget.clone()).unwrap();
    let gap_plan = || Plan {
        question: "depot".into(),
        targets: vec![Query {
            field: "tram.engineer".into(),
            subject: Some("Tram depot".into()),
            value: None,
        }],
        searches: 2,
        fetches: 1,
        rounds: 1,
    };
    let fake = Fake::with(vec![ok(&hits(&["https://docs.example.org/a"])), ok(b"x")]);
    let admitted = Rc::new(RefCell::new(0));
    let no_grant = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        None,
        Budget {
            searches: 4,
            fetches: 4,
        },
    )
    .unwrap();
    let mut acquisition = GapAcquisition::new(
        no_grant,
        NoAdmit(admitted.clone()),
        "run-1",
        ReleaseClass::PublicWeb,
    );
    let err = estate
        .follow_up(&mut parent, gap_plan(), &mut acquisition)
        .unwrap_err();
    assert!(err.to_string().contains("explicit consent grant"), "{err}");
    assert_eq!(fake.calls().len(), 0);
    assert_eq!(*admitted.borrow(), 0);
    assert_eq!(parent.budget, budget, "refused child must be refunded");
    assert_eq!(acquisition.acquirer().spent(), Budget::default());
    let local_only = Acquirer::local_only();
    let mut acquisition = GapAcquisition::new(
        local_only,
        NoAdmit(admitted.clone()),
        "run-1",
        ReleaseClass::PublicWeb,
    );
    assert!(
        estate
            .follow_up(&mut parent, gap_plan(), &mut acquisition)
            .is_err()
    );
    assert_eq!(parent.budget, budget);

    // 6. A real local-only question with a granted fake transport.
    let question =
        "What did the Port Falkirk tramway finally cost, and who engineered its cable section?";
    let ontology = Ontology {
        fields: Recipe::load(&fixtures().join("recipe.json"))
            .unwrap()
            .ontology
            .fields
            .keys()
            .map(|f| (f.clone(), Cardinality::One))
            .collect(),
    };
    let subject = Some("Port Falkirk".to_string());
    let cost_q = Query {
        field: "tram.cost".into(),
        subject: subject.clone(),
        value: None,
    };
    let eng_q = Query {
        field: "tram.engineer".into(),
        subject: subject.clone(),
        value: None,
    };
    let proposal = |drafts: Vec<DraftClaim>| QuestionProposal {
        subquestions: vec![
            ProposedSubquestion {
                id: "cost".into(),
                text: "Final cost?".into(),
                targets: vec![cost_q.clone()],
            },
            ProposedSubquestion {
                id: "engineer".into(),
                text: "Cable engineer?".into(),
                targets: vec![eng_q.clone(), Query::field("tram.architect")],
            },
        ],
        drafts,
    };
    let mut evidence = evidence_rows(&port, &cost_q);
    evidence.extend(evidence_rows(&port, &eng_q));
    let plan = plan_question(
        question,
        &proposal(vec![]),
        &ontology,
        &evidence,
        &[],
        &budget,
    )
    .unwrap();
    assert!(
        plan.intents.is_empty(),
        "answered locally: {:?}",
        plan.intents
    );
    assert_eq!(plan.rejected_targets.len(), 1);
    assert!(plan.rejected_targets[0].reason.contains("tram.architect"));
    assert!(plan.subquestions[0].resolved);
    assert!(
        !plan.subquestions[1].resolved,
        "rejected target keeps engineer visible"
    );

    let granted = Fake::with(vec![]);
    let acquirer = Acquirer::new(
        provider(),
        Box::new(granted.clone()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 4,
            fetches: 4,
        },
    )
    .unwrap();
    let mut acquisition = GapAcquisition::new(
        acquirer,
        NoAdmit(admitted.clone()),
        "run-1",
        ReleaseClass::PublicWeb,
    );
    let local = Plan {
        question: question.into(),
        targets: vec![cost_q.clone(), eng_q.clone()],
        searches: 2,
        fetches: 2,
        rounds: 1,
    };
    let outcome = estate
        .follow_up(&mut parent, local, &mut acquisition)
        .unwrap();
    assert!(!outcome.acquisition_requested, "gaps: {:?}", outcome.gaps);
    assert_eq!(
        granted.calls().len(),
        0,
        "local evidence must make zero calls"
    );
    assert_eq!(acquisition.acquirer().spent(), Budget::default());

    let cost_row = evidence
        .iter()
        .find(|e| e.row.fact.field == "tram.cost")
        .unwrap();
    assert_eq!(cost_row.row.fact.value, "£223,400");
    let eng_row = evidence
        .iter()
        .find(|e| e.row.fact.field == "tram.engineer")
        .unwrap();
    let draft = |id: &str, sq: &str, row: &EvidenceRow| DraftClaim {
        id: id.into(),
        subquestion: sq.into(),
        fact: row.row.fact.clone(),
        witnesses: vec![row.row.cite.clone()],
    };
    let mut wrong = draft("wrong", "cost", cost_row);
    wrong.fact.value = "£223,401".into();
    let drafts = vec![
        draft("d-cost", "cost", cost_row),
        draft("d-eng", "engineer", eng_row),
        wrong,
    ];
    let decisions = vec![JudgeDecision {
        draft: "d-cost".into(),
        witness: cost_row.row.cite.clone(),
        support: SemanticSupport::Supported,
    }];
    let audit = audit_drafts(&proposal(drafts), &ontology, &evidence, &decisions).unwrap();
    let verdicts: BTreeMap<&str, &Verdict> = audit
        .claims
        .iter()
        .map(|c| (c.draft.as_str(), &c.claim.verdict))
        .collect();
    assert_eq!(
        verdicts["d-cost"],
        &Verdict::CouldNotJudge,
        "single origin never passes"
    );
    assert_eq!(
        verdicts["d-eng"],
        &Verdict::NeverRan,
        "missing judge never passes"
    );
    assert!(
        audit
            .rejected
            .iter()
            .any(|r| r.id == "wrong" && r.reason.contains("unsupported fact"))
    );
    assert_eq!(audit.unresolved.len(), 2, "{:?}", audit.unresolved);

    // Sentences: every presented statement is checked against the pin.
    let mut stale = cost_row.row.cite.clone();
    stale.at = at.clone();
    stale.at.revision = "f".repeat(64);
    let statement = |text: &str, value: &str, witnesses: Vec<Citation>| Statement {
        text: text.into(),
        claim: Some(Fact {
            subject: "Port Falkirk".into(),
            field: "tram.cost".into(),
            value: value.into(),
        }),
        claim_id: None,
        holder: None,
        witnesses,
    };
    let statements = vec![
        statement(
            "The tramway finally cost £223,400.",
            "£223,400",
            vec![cost_row.row.cite.clone()],
        ),
        statement(
            "The tramway finally cost £223,401.",
            "£223,401",
            vec![cost_row.row.cite.clone()],
        ),
        statement("It cost £223,400 (stale pin).", "£223,400", vec![stale]),
    ];
    let assessment = sentences::assess(&installed, &NoRulings, &statements);
    assert_eq!(assessment.statements[0].support, SemanticSupport::Supported);
    assert_eq!(assessment.statements[0].corroboration.independent, 1);
    assert_eq!(
        assessment.statements[1].support,
        SemanticSupport::Contradicted
    );
    assert!(matches!(
        assessment.statements[2].reopening,
        Reopening::Failed { total: 1 }
    ));
    assert!(matches!(
        assessment.statements[2].conflicts[0],
        Conflict::CitationInvalid { .. }
    ));
    let falsified = sentences::falsifications(&assessment);
    assert_eq!(falsified.len(), 1);
    assert!(falsified[0].quote.contains("£223,400"));

    // 7. Artifacts: a granted fetch keeps the credential out of every value.
    let fake = Fake::with(vec![
        ok(&hits(&["https://docs.example.org/a"])),
        ok("original bytes".as_bytes()),
    ]);
    let mut acquirer = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 1,
            fetches: 1,
        },
    )
    .unwrap();
    let found = acquirer
        .search(&SearchRequest {
            scope: "run-1".into(),
            query: "tram.cost".into(),
            release: ReleaseClass::PublicWeb,
            limit: 1,
        })
        .unwrap();
    let original = acquirer
        .fetch(&FetchRequest {
            scope: "run-1".into(),
            url: found.hits[0].url.clone(),
            release: ReleaseClass::PublicWeb,
        })
        .unwrap();
    let refused = acquirer
        .fetch(&FetchRequest {
            scope: "run-1".into(),
            url: "https://elsewhere.test/x".into(),
            release: ReleaseClass::PublicWeb,
        })
        .unwrap_err();
    assert_eq!(
        refused,
        AcquisitionError::DestinationDenied {
            host: "elsewhere.test".into()
        }
    );
    assert_eq!(fake.calls().len(), 2);
    let calls = fake.calls();
    assert!(
        calls[0].headers.iter().any(|(_, v)| v == CANARY),
        "credential goes to the search endpoint"
    );
    assert!(
        calls[1].headers.is_empty(),
        "no credential on a fetched URL"
    );
    let artifacts = [
        serde_json::to_string(&found).unwrap(),
        serde_json::to_string(&original).unwrap(),
        serde_json::to_string(&grant(&["*.example.org"])).unwrap(),
        format!(
            "{acquirer:?} {:?} {:?} {refused} {:?}",
            provider(),
            calls,
            original
        ),
    ];
    for text in &artifacts {
        assert!(!text.contains("SECRET-CANARY"), "credential leaked: {text}");
    }
    assert_eq!(original.provenance.custody, Custody::Public);
    original.verify().unwrap();
    // Package and source-root bytes never name the machine path.
    let tmp = temp.path().to_string_lossy().to_string();
    for entry in fs::read_dir(&package).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(&tmp));
    }
    eprintln!("refusal ledger: {ledger:#?}");
}

/// The supplied embeddings' stamp, or the stamp restored from the package.
fn embeddings_stamp_of(snapshot: &Snapshot, supplied: &Option<Embeddings>) -> EmbeddingStamp {
    supplied
        .as_ref()
        .or(snapshot.stored_embeddings())
        .unwrap()
        .stamp
        .clone()
}

#[test]
fn probe_findings() {
    // B1 (repaired in 5b6e632): a backslash ends the authority for ureq's
    // WHATWG parser but not for the grant check, so the URL is now refused
    // before any call.
    let url = "http://attacker.test\\x.example.org/payload";
    let fake = Fake::with(vec![ok(b"planted text")]);
    let mut acquirer = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 1,
            fetches: 1,
        },
    )
    .unwrap();
    let refused = acquirer
        .fetch(&FetchRequest {
            scope: "run-1".into(),
            url: url.into(),
            release: ReleaseClass::PublicWeb,
        })
        .unwrap_err();
    assert!(
        matches!(refused, AcquisitionError::InvalidDestination(_)),
        "{refused:?}"
    );
    assert_eq!(fake.calls().len(), 0, "no call for a backslash URL");
    assert_eq!(acquirer.spent(), Budget::default());
    let connects_to = ureq::get(url).request_url().unwrap().host().to_string();
    assert_eq!(connects_to, "attacker.test");
    let rejected = Acquirer::new(
        provider(),
        Box::new(Fake::default()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 1,
            fetches: 1,
        },
    )
    .unwrap()
    .fetch(&FetchRequest {
        scope: "run-1".into(),
        url: "http://attacker.test/payload".into(),
        release: ReleaseClass::PublicWeb,
    })
    .unwrap_err();
    assert!(matches!(
        rejected,
        AcquisitionError::DestinationDenied { .. }
    ));

    // B2 (repaired in 5b6e632): external fetches are now capped by the child
    // plan's fetch allowance, not only by the acquirer and per-search limit.
    let temp = tempfile::tempdir().unwrap();
    let snapshot = falkirk(&temp.path().join("root"));
    let port = Port(&snapshot);
    let estate = Estate::new(vec![&port]).unwrap();
    let mut parent = Parent::new(
        &estate,
        "parent",
        ResearchBudget {
            searches: 4,
            fetches: 4,
            rounds: 2,
        },
    )
    .unwrap();
    let urls = [
        "https://docs.example.org/1",
        "https://docs.example.org/2",
        "https://docs.example.org/3",
    ];
    let fake = Fake::with(vec![ok(&hits(&urls)), ok(b"1"), ok(b"2"), ok(b"3")]);
    let acquirer = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 4,
            fetches: 4,
        },
    )
    .unwrap();
    let admitted = Rc::new(RefCell::new(0));
    let mut gap = GapAcquisition::new(
        acquirer,
        NoAdmit(admitted.clone()),
        "run-1",
        ReleaseClass::PublicWeb,
    )
    .with_limits(3, 3);
    let plan = Plan {
        question: "depot".into(),
        targets: vec![Query {
            field: "tram.engineer".into(),
            subject: Some("Tram depot".into()),
            value: None,
        }],
        searches: 2,
        fetches: 1,
        rounds: 1,
    };
    let outcome = estate.follow_up(&mut parent, plan, &mut gap).unwrap();
    assert_eq!(outcome.child.plan.fetches, 1);
    assert_eq!(
        gap.acquirer().spent(),
        Budget {
            searches: 1,
            fetches: 1
        }
    );
    assert_eq!(fake.calls().len(), 2, "one search and one fetch");
    assert_eq!(*admitted.borrow(), 1);
    assert_eq!(
        parent.budget.fetches, 3,
        "parent debited only the plan's one fetch"
    );
    // Finding 3: the outgoing query carries the plan's subject text under the
    // caller-declared public-web class although the estate is Personal.
    let body = String::from_utf8(fake.calls()[0].body.clone().unwrap()).unwrap();
    assert!(body.contains("Tram depot"), "{body}");
    assert!(
        snapshot
            .documents()
            .iter()
            .all(|d| d.custody == Custody::Personal)
    );

    // Finding 5: a passed claim about another field closes a subquestion.
    let pin = snapshot.reference().clone();
    let cite = |doc: &str| Citation {
        at: pin.clone(),
        document: doc.into(),
        record_hash: "r".into(),
        start: 0,
        end: 1,
        quote_hash: doc.into(),
    };
    let fact = |field: &str, value: &str| Fact {
        subject: "tram".into(),
        field: field.into(),
        value: value.into(),
    };
    let evidence = vec![
        EvidenceRow::new(
            Row {
                fact: fact("x.cost", "£1"),
                cite: cite("a"),
            },
            "a.md",
            "ha",
        ),
        EvidenceRow::new(
            Row {
                fact: fact("x.owner", "Ada"),
                cite: cite("b"),
            },
            "b.md",
            "hb",
        ),
        EvidenceRow::new(
            Row {
                fact: fact("x.owner", "Ada"),
                cite: cite("c"),
            },
            "c.md",
            "hc",
        ),
    ];
    let ontology = Ontology {
        fields: BTreeMap::from([
            ("x.cost".into(), Cardinality::One),
            ("x.owner".into(), Cardinality::Many),
        ]),
    };
    let proposal = QuestionProposal {
        subquestions: vec![ProposedSubquestion {
            id: "cost".into(),
            text: "What did it cost?".into(),
            targets: vec![Query::field("x.cost")],
        }],
        drafts: vec![DraftClaim {
            id: "off-topic".into(),
            subquestion: "cost".into(),
            fact: fact("x.owner", "Ada"),
            witnesses: vec![cite("b"), cite("c")],
        }],
    };
    let decisions: Vec<JudgeDecision> = ["b", "c"]
        .iter()
        .map(|d| JudgeDecision {
            draft: "off-topic".into(),
            witness: cite(d),
            support: SemanticSupport::Supported,
        })
        .collect();
    let audit = audit_drafts(&proposal, &ontology, &evidence, &decisions).unwrap();
    assert_eq!(audit.claims[0].claim.verdict, Verdict::Passed);
    assert_eq!(audit.claims[0].subquestion, "cost");
    assert!(
        audit.unresolved.is_empty(),
        "cost subquestion closed by an owner claim"
    );
}

/// Keep one licensed Falkirk package on disk for the by-hand artifact checks.
#[test]
fn keep_package_for_inspection() {
    let out = Path::new("/tmp/access-audit/out");
    let _ = fs::remove_dir_all(out);
    let source = falkirk(&out.join("root"));
    let portable = Store::new(out.join("root"))
        .export(
            source.reference(),
            &ExportOptions {
                license: "CC-BY-4.0".into(),
                grant: ExportGrant::Personal,
                embeddings: Some(toy_embeddings(&source)),
            },
            &out.join("package"),
        )
        .unwrap();
    fs::write(
        out.join("reference.json"),
        serde_json::to_vec(&portable).unwrap(),
    )
    .unwrap();
}

#[test]
fn probe_b1_entry_points() {
    // B1's other two entry points: a provider endpoint and a search hit.
    let endpoint = Provider::new("fake", "https://attacker.test\\x.example.org/api").unwrap_err();
    assert!(
        matches!(endpoint, AcquisitionError::InvalidDestination(_)),
        "{endpoint:?}"
    );
    let fake = Fake::with(vec![ok(&hits(&[
        "http://attacker.test\\x.example.org/payload",
    ]))]);
    let mut acquirer = Acquirer::new(
        provider(),
        Box::new(fake.clone()),
        Some(grant(&["*.example.org"])),
        Budget {
            searches: 1,
            fetches: 1,
        },
    )
    .unwrap();
    let refused = acquirer
        .search(&SearchRequest {
            scope: "run-1".into(),
            query: "tram".into(),
            release: ReleaseClass::PublicWeb,
            limit: 3,
        })
        .unwrap_err();
    assert!(
        matches!(refused, AcquisitionError::InvalidDestination(_)),
        "{refused:?}"
    );
    assert_eq!(fake.calls().len(), 1, "only the search POST");
    assert_eq!(acquirer.spent().fetches, 0);
}
```
