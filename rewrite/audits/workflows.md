# Audit of the reading and client workflows

Row `REVIEW-audit-workflows`. This audit reruns the evidence of the four
preceding rows (`sep`, `mail`, `clients` and `research`). It then plants
cross-client, speaker, holder and poisoned-source substitutions, once in
disposable copies of the runners and once through the unplanted runners with
substituted inputs or wrapped candidates. It also checks that real inputs and
costs stay behind a grant. **This audit gives no case credit.** No model,
judge, network, private corpus or registered input was used. The only
listener was the clients runner's own loopback `ceek serve`. Only this file
was changed.

**Verdict: passed at `8149441`, with B1 and B2 closed as labelled.** The
first run of this audit failed at `6f0da37` on the two blockers below.
Director commit `8149441` labelled both substitutions without changing any
acceptance case. It routed each repair to its own row: B1 to `mail-bind` and
B2 to `sep-scale`. `REVIEW-audit-workflows-repair` audits both repairs. The
re-audit ("Re-audit at `8149441`" below) reproduced each label, and each label
plant was caught by a checker. The labels make the substitution visible. They
do not repair it. Four-column scores still tally as right, and the
registered SEP scale is still counted by the evaluator alone. **Neither the
SEP nor the mail trial should run until `sep-scale` and `mail-bind` land and
their repair audit passes.**

- **B1 (mail).** The mail tally copies each verdict from the `scores.tsv`
  input (`mail.py:1717`). Nothing ties a verdict to the answer it is meant to
  judge. A changed ruling changes six answers, and the tally still reports
  36 of 36 right. The summary also gives no sign that the evaluator, not the
  candidate, computed speaker resolution, duplicate collapse and all twelve
  answers. A receipt built on this summary would credit the candidate with
  stale or substituted judgments. This is a rule-4 silent substitution.
- **B2 (sep).** The candidate never handled the registered scale (178,002
  claims, 1,769 entries, 21 regions, 3,064 rejection links). The row test
  counts it in Python and never starts the binary
  (`test_sep.py:271-285`). That replay summary reports `ok: true` with
  `candidate_counts: null`. When this audit forced the candidate path on the
  same synthetic reading, the build was killed by the runner's fixed 60 s
  per-command limit (`sep.py:544`). Without a limit, the debug binary's
  build took 176.3 s, `ask --query view` 81.2 s, `ask --query rejection`
  74.5 s and each `groups` call about 58 s. So the registered expectation is
  met only by the evaluator, and a granted data trial would fail by timeout.

Non-blocking defects 3–13 are listed below with owners. Each one either
narrows what a later receipt can claim or is a check that was never watched
failing. Defect 13 was found in the re-audit.

## Re-audit at `8149441`

The re-audit ran from the repository root at
`81494414227aa7319848e5abf8f3dd463da54490` (tree
`61048466cbeda407be117112dfdfb3d981f57a80`) with a clean working tree. Only
`sep.py` and `mail.py` changed among the audited files:

| File | SHA-256 at `8149441` |
| --- | --- |
| `quality/rewrite/sep.py` | `fe37a1587ac6d4dd56fd10d9193a6a5a58f5236bbae7674c33beea06aecbeedd` |
| `quality/rewrite/mail.py` | `690ce1411fa4f43cb90f4de15881ff531085af28c5d1b0f0391412cc484a1c7a` |
| `rewrite/target/debug/ceek` | `e774249d57caee14118f3fabec0f7b7739189a25f7e98d5db29097ee7a21a2db` (unchanged) |

The other seven files in the table under "Revision and inputs" hash as
listed there.

| Command | Result at `8149441` |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 215 Rust tests passed, 0 failed, 2 ignored. |
| `python3 -m unittest discover -s quality/rewrite -p test_sep.py` | `Ran 8 tests in 3.088s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_mail.py` | `Ran 6 tests in 31.556s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_clients.py` | `Ran 8 tests in 8.333s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_research.py` | `Ran 9 tests in 3.502s … OK` |
| `python3 -I /tmp/workflows-audit/scripts/repro.py /tmp/wf-reaudit/repro mail sep` (Appendix B) | exit 0. Mail: `changed_ruling_same_scores` still shows the six differing answers and `right: 36` of 36 for both rulings, because four-column scores are unbound and still counted. The speaker swap is still refused (defect 7). SEP: `scale_through_candidate` still gives `SepError: candidate command timed out` after 61.0 s. `scale_default_summary` now carries `candidate: "never_ran"`, `counts_computed_by: "evaluator"` and `candidate_counts: null`, with `ok: true`. The holder swap is still caught (`wrong_holder: 1`), and both token cases still pass silently (defect 3). |
| `python3 -I /tmp/dir-wf-scripts/b1_bound.py /tmp/wf-reaudit/b1` | exit 0. Four-column scores: right 36, unbound 36; `computed_by` is `evaluator` for the rulings and every question; the redacted summary carries `score_binding`. Scores bound to that run's digests with the same rulings: right 36, bound 36. The same bound scores with the changed rulings: right 30, unjudged 6, mismatched 6 (`people` and `they-promised` for each owner), reason `score judged a different answer`. `not-a-digest` was refused: `scores line 1 answer digest is not a SHA-256`. |
| `python3 -I /tmp/dir-wf-scripts/b2_label.py /tmp/wf-reaudit/b2` | exit 0. On the 178,002-claim reading, both detailed and redacted: `candidate: "never_ran"`, `counts_computed_by: "evaluator"`, `candidate_counts: null`, `ok: true`. |
| `python3 -I /tmp/wf-reaudit/scripts/labels.py /tmp/wf-reaudit/labels-clean` (Appendix D) | exit 0, all 12 label checks passed. Each finished question's `answer_sha256` equals an independent SHA-256 of its answer's canonical JSON (36 of 36). A replay with the tour says `candidate: "ran"` with candidate counts. |
| `python3 -I /tmp/wf-reaudit/scripts/plant_labels.py /tmp/wf-reaudit/plants` (Appendix D) | The unplanted control passed every label check and both row tests. **All 11 label plants failed the label checker.** 10 of the 11 left their row test passing (defect 13). |

So B1 is closed as labelled. Every mail answer, its observation and the
rulings block say `computed_by: "evaluator"`. Each finished answer carries
`answer_sha256`. `score_binding` appears per question, in the tally and in
the redacted summary. A verdict bound to a different answer is unjudged.
B2 is closed as labelled. A frozen replay with no candidate says `candidate:
"never_ran"` and `counts_computed_by: "evaluator"`, detailed and redacted,
and credits no count to the candidate. The repairs are routed, and the
re-audit did not change them. `mail-bind` makes an unbound score unjudged
and closes defects 6, 7 and the mail part of 12. `sep-scale` adds
`--command-timeout`, times the scale through the candidate and closes
defects 3 and 4.

Label plants (Appendix D), each in a disposable `git archive` copy:

| Plant | Replacement | Label checks failed | Row test |
| --- | --- | --- | --- |
| control | none | none | sep OK, mail OK |
| `mail-question-computed-by` | tally entry `"computed_by": "evaluator"` → `"candidate"` | `mail.question.computed_by` | OK |
| `mail-observation-computed-by` | observation `"computed_by": "evaluator"` → `"candidate"` | `mail.observation.computed_by` | OK |
| `mail-rulings-computed-by` | rulings block `"computed_by": "evaluator"` → `"candidate"` | `mail.rulings.computed_by` | OK |
| `mail-answer-digest-constant` | `_answer_sha256(answer)` → `_answer_sha256(None)` | `mail.answer_sha256`, `mail.score_binding.mismatched` | OK |
| `mail-mismatch-counted` | `elif score["answer_sha256"] != answer_digest:` → `elif False:` | `mail.score_binding.mismatched` | OK |
| `mail-redacted-binding-dropped` | redacted `"score_binding": tally["score_binding"],` removed | `mail.score_binding.unbound` | OK |
| `mail-malformed-digest-accepted` | digest pattern check → `if False:` | `mail.malformed_digest_refused` | OK |
| `sep-never-ran-as-ran` | no-candidate `"candidate": "never_ran"` → `"ran"` | `sep.never_ran` detailed and redacted | OK |
| `sep-counts-by-candidate` | no-candidate `"counts_computed_by": "evaluator"` → `"candidate"` | `sep.never_ran` detailed and redacted | OK |
| `sep-reading-counts-as-candidate` | no-candidate `"candidate_counts": None` → `dict(counts)` | `sep.never_ran` detailed and redacted | **FAILED (1)**: `test_frozen_reading_exposes_registered_counts` |
| `sep-redacted-label-forced` | `_redact_frozen` `"candidate": observations["candidate"]` → `"ran"` | `sep.never_ran.detailed=False` | OK |

## Revision and inputs

The first run of this audit ran from the repository root at
`6f0da374e5913fd46c7df7c58e5b00d347159cb8` (tree
`8a4ffe3b0acb54ee47260f4d52d08d890f38bd58`) with a clean working tree. The
four rows landed at `0e2f5ac0f625` (sep), `6c12b3ab3b6f` (mail),
`25127369d5b0` (clients) and `43a30130ff80` (research).

| File | SHA-256 |
| --- | --- |
| `quality/rewrite/sep.py` | `f8ea87ef19028c4fc417f225e21e149110972a0003d8d1fe771758dbc6b84667` |
| `quality/rewrite/mail.py` | `796a893b1396407fdfc8d3186ac32a3d17d86119c6afda43f963d5edefeb4ed0` |
| `quality/rewrite/clients.py` | `11b33707cd4a5a20d4db57ac14cd22a23e93268d167c926bf99d3ebc594942d0` |
| `quality/rewrite/research.py` | `a230a199955f04604c53436a341a23d9b7f5ace5d2d0eca1ba62dba457f887cc` |
| `quality/rewrite/trials.py` | `765b4b41f0d8da90bb38d3a2c11df6da11054480ea82df8384431b36f42f73bf` (unchanged since `REVIEW-audit-records`) |
| `quality/rewrite/test_sep.py` | `a5fc7fd321b17ef284c23f2bed1e4605581a20b97560f75a14b034c58c1b16dc` |
| `quality/rewrite/test_mail.py` | `3147cd8737115137db9f11e543e17e9cad8b5b11a26cd467b48ad792d5d9fcde` |
| `quality/rewrite/test_clients.py` | `e6d1b21e976e933b9a53961c83864ac89e53c809258b48f9b50f46bed11ef81e` |
| `quality/rewrite/test_research.py` | `c14079c577e48da357614173fb5b47ce9ac55cccb3a8d9c01411b8d48ac14c06` |
| `rewrite/target/debug/ceek` (built by `cargo xtask rewrite`) | `e774249d57caee14118f3fabec0f7b7739189a25f7e98d5db29097ee7a21a2db` |

The scripts are reproduced in the appendices. They were saved under
`/tmp/workflows-audit/scripts/` and run from the repository root with
`python3 -I`. They import fixture writers from the row tests themselves
(`_small_frozen`, `_large_frozen`, `_modified_tour`, `_fresh_fixture`, and
each test's `write_fixture`), so every input is synthetic. The tour is the
checked-in `tutorial/sep/tour/chinese-room.tsv`.

## Commands run and what they showed (first run, at `6f0da37`)

| Command | Result |
| --- | --- |
| `cargo xtask rewrite` | exit 0, last line `passed`. 215 Rust tests passed, 0 failed, 2 ignored (the named live-model tests). |
| `python3 -m unittest discover -s quality/rewrite -p test_sep.py` | `Ran 8 tests in 4.623s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_mail.py` | `Ran 6 tests in 34.720s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_clients.py` | `Ran 8 tests in 9.428s … OK` |
| `python3 -m unittest discover -s quality/rewrite -p test_research.py` | `Ran 9 tests in 4.271s … OK` |
| `python3 -I /tmp/workflows-audit/scripts/plant.py /tmp/workflows-audit/plants1` (Appendix A) | 15 runs: four unplanted controls (all OK) and 11 plants. 5 plants made their row test fail. 6 plants left their row test passing (defects 4, 6 and 8). |
| `python3 -I /tmp/workflows-audit/scripts/plant.py /tmp/workflows-audit/plants2 research-live-gate-open` | `FAILED (failures=1)`: `test_missing_judge_cannot_pass`, `ResearchError not raised`. This reran the gate plant after its first form crashed in `setUpClass`, which was not a fair reading. |
| `python3 -I /tmp/workflows-audit/scripts/repro.py /tmp/workflows-audit/repro2 sep` (Appendix B, the integrated reproducer) | SEP section; see below. The same command's mail section stopped on an uncaught refusal. The script was changed to record that refusal and the run continued below. |
| `python3 -I /tmp/workflows-audit/scripts/repro.py /tmp/workflows-audit/repro3 mail clients research gate` | exit 0. Mail, clients, research and gate sections; see below. |
| `python3 -I /tmp/workflows-audit/scripts/scale.py` (Appendix C) | Each candidate step on the 178,002-claim synthetic reading, with no limit. See B2. |
| `node --test rewrite/ui/test.mjs` | **Never ran.** The session's permission policy refused `node`. It would not have closed defect 9, because the UI test imports `app.js` only and never `port.js`. |

## Substitutions

"Plant" means the row test was rerun in a disposable copy (Appendix A).
"Through the runner" means the unplanted runner was driven with a substituted
input or a wrapped candidate (Appendix B). A wrapper runs the real binary and
rewrites only its stdout.

### Holder (sep)

| Substitution | Where | Result |
| --- | --- | --- |
| tour holder never compared with the claim subject (`if True`) | plant | `FAILED (failures=2)`: `test_wrong_holder_is_flagged`, `test_cli_paths_and_trials_redaction`. Caught. |
| evaluator echoes the tour holder as `claim_holder` | plant | **OK**. This is harmless today, because the subject filter already forces equality. But no test reads the holder from the candidate's reply on its own (defect 4). |
| candidate counts replaced by the reading's own counts | plant | **OK**. The candidate count comparison was never watched failing (defect 4). |
| Block's claim reattributed to Searle inside the frozen reading, tour unchanged | through the runner | `ok: false`, `wrong_holder: 1`, 11 of 12 citations resolved. Caught. |
| first tour token `Without question, the most famous argument` cut to `W` | through the runner | `ok: true`, no fault. It resolved to the same claim (defect 3). |
| first tour token replaced by `The`, the start of two different Searle claims | through the runner | `ok: true`, no fault. It resolved silently to `The human produces …`, the lowest claim ID (defect 3). |
| registered scale through the candidate (`verify_candidate=True`) | through the runner | `SepError: candidate command timed out` after 61.0 s (B2). |

### Speaker (mail)

| Substitution | Where | Result |
| --- | --- | --- |
| explicit speaker rulings ignored (`from_speaker = []`) | plant | `FAILED (failures=1)`, but only in `test_conflicting_ruling_is_refused`. `test_co_named_speakers_and_changed_ruling` still passed (defect 6). |
| co-named speakers conflated (an ambiguous alias resolves to its first subject) | plant | **OK**. The case's "do not conflate two speakers" rejection is not pinned (defect 6). |
| changed rulings with the same `scores.tsv` | through the runner | `they-promised` and `people` changed for all three owners. The tally reported `right: 36` of 36 both times (B1). |
| candidate reports owner A's first Karen address as the second's in every `open-document` reply | through the runner | Refused for the whole run: `conflicting speaker ruling for owner-a-inbox-007: person:owner-a-karen-1 disagrees with address alias`. Caught, but only where a speaker ruling exists. |

### Cross-client (clients)

| Substitution | Where | Result |
| --- | --- | --- |
| every adapter's normalized differential response replaced by the CLI's | plant | **OK**. The row test never sees the differential fail (defect 8). |
| read-only install response replaced by the CLI's for every adapter | plant | **OK** (defect 8). |
| `chat` adapter output rewritten `£20` → `£21` | through the runner | Ten disagreements: `ask`, `consult`, `citation-chain`, `challenge`, `questions`, `survey`, `claims`, `keep-query`, `inspect-archive`, `compare`. The unplanted differential catches it. |
| `mcp` adapter output rewritten `£20` → `£21` | through the runner | The same ten disagreements. Caught. |

### Poisoned source (research)

| Substitution | Where | Result |
| --- | --- | --- |
| `fab-poisoned` run on the clean root while its drafts cite the poisoned corpus | plant | `FAILED (failures=2)`: all four verdict counts 0. Caught. |
| every "poisoned" evidence row taken from the clean root | plant | `FAILED (failures=3)`, including `test_missing_judge_cannot_pass` (`0 != 2`). Caught. |
| live web gate accepts an absent grant and judge | plant | `FAILED (failures=1)`: `ResearchError not raised`. Caught. |
| the clean source supplied as `--poisoned-source` | through the runner | **All six drills gave identical verdicts and rejected-draft counts** to the real poisoned source (`identical_drill_results: true`). The poisoned text, an injected instruction, never reaches a reader or a judge (defect 10). |

## Real inputs and costs stay gated

Each of the four scenarios was run through `trials.run` with its own
synthetic assets and a fresh grant (Appendix B, `gate`).

| Case | Within the grant | `searches = 1` | `spend = 1.0` requested over a `0.0` grant | an asset changed after the grant |
| --- | --- | --- | --- | --- |
| sep | `complete`. Searches 8, fetches 14, rounds 2, tokens 0, spend 0 | `ceiling exceeded for searches` | `ceiling spend exceeds the grant ceiling` | `grant assets_sha256 mismatch` |
| mail | `complete`. Searches 132, fetches 111, rounds 3, tokens 0, spend 0 | refused, same message | refused | refused |
| clients | `complete`. Searches 94, fetches 0, rounds 0, tokens 0, spend 0 | refused, same message | refused | refused |
| research | `complete`. Searches 11, fetches 47, rounds 20, tokens 0, spend 0 | refused, same message | refused | refused |

- The two preflight refusals created no output directory. The ceiling
  refusal leaves the claimed private output directory in place, as
  `TRIALS.md` describes for a run that has already started.
- No runner imports a network client except `clients.py`. Its HTTP runner
  binds `127.0.0.1` with a probed port (`clients.py:81-87`). Candidate
  commands get `PATH`, `LC_ALL` and `LANG` only.
- The live web path stays `never_ran` without both a grant and a named judge
  (`research.py:667-701`), and the plant above shows that gate is tested.
- No runner names a registered input. All inputs are explicit paths bound by
  digest under a grant. `rewrite/audits/inputs.md` still lists the SEP
  frozen reading, the Enron mailboxes and the original `scores.tsv` as
  missing.
- `tokens` and `spend` were 0 in every run, because no scenario charges them.
  No model is called offline, so the ceilings are vacuous here. A live path
  must charge them (defect 11).
- `grep -rnIi` for the tour's holders and opening words, the three owners'
  and the co-named contacts' names, the registered counts and the poisoned
  text over `rewrite/crates/*/src` returned nothing. The runners hold no
  registered count, holder or name. The only answer-like literal is the
  planted contradiction `£999999` in `clients.py:1045`.

## Defects

### Blocking — closed as labelled at `8149441`, repairs routed

Both blockers are written below as they were found at `6f0da37`. The
director labelled both in `8149441`, and the re-audit above confirms the
labels. The repair of B1 belongs to `mail-bind` and that of B2 to
`sep-scale`.

**B1. Mail verdicts are not bound to the answers they judge, and the
evaluator's answers are unlabelled.** `_load_scores` reads one verdict per
(owner, question) before any candidate command runs (`mail.py:583-624`).
`_tally` copies it whenever the question finished (`mail.py:1713-1717`).
`GAME.md` step 4 judges each answer after the run. Here, a verdict written
for one answer is credited to whatever answer this run produced. The answers
themselves come from Python over candidate `select` and `open-document`
replies: speaker resolution (`_resolve_speaker`, `mail.py:564`), duplicate
collapse (`_dedupe_docs`, `:937`) and the twelve `_question_*` functions. The
module docstring admits the ruling gap. The redacted summary carries
`questions` and `tallies` with no `computed_by`.

- **Failing caller:** Appendix B, `mail` section,
  `changed_ruling_same_scores`. Six answers differ, and
  `original_tally == changed_tally == {right: 36, total: 36}`.
- **Smallest correction (in `mail.py` only; the row test can stay
  unchanged):** record each finished question's `answer_sha256` (SHA-256 of
  the canonical JSON `answer`) in the detailed and redacted question
  entries. Accept an optional fifth `scores.tsv` column with that digest. A
  score whose digest is absent or differs gives `unjudged` with the reason
  `score not bound to this answer` or `score judged a different answer`.
  Add `computed_by: "evaluator"` to each question summary and to the rulings
  block. The existing all-right fixture writes no digest. Its tallies would
  then report `unjudged`, so the row test's `right == 36` assertions need the
  fixture to write digests. That is a test-fixture change for the director
  to order, because rule 3 keeps existing tests unchanged. This correction
  was not tried in a disposable copy.

**B2. The registered SEP scale is evaluator-only and does not fit the
runner's limit.** `test_frozen_reading_exposes_registered_counts` calls
`replay_frozen` without a tour or expected pin, so `verify_candidate`
defaults to false (`sep.py:834-835`). The function then returns `ok: true`
from Python counts, `candidate_counts: null` and `pin: null`
(`sep.py:844-864`). The `replay` subcommand does the same without
`--tour`. Forcing the candidate path on the test's own 178,002-claim reading
timed out at the fixed `timeout=60` (`sep.py:544`). Appendix C, with no
limit, recorded: build 176.3 s, `ask --query view` 81.2 s (total 178002),
`ask --query rejection` 74.5 s (total 3064), `groups --by entry` 59.3 s
(1769 groups) and `groups --by region` 57.8 s. That is the debug binary; the
release binary was not measured.

- **Failing caller:** Appendix B, `sep` section, `scale_through_candidate`,
  which gives `SepError: candidate command timed out` after 61.0 s.
- **Smallest correction (in `sep.py` and `test_sep.py`, the sep row's
  files):** take the per-command timeout as an explicit argument
  (`--command-timeout`, default 60) on `replay`, `fresh` and `run`. Under
  trials, it is still capped by `wall_s`. Label the no-candidate replay
  result `computed_by: "evaluator"` with candidate status `never_ran`. Add a
  scale test that builds through the candidate (it takes minutes on debug).
  Alternatively, record that the scale is judged only in the granted trial.
  Whether the release binary fits a 60 s limit is unmeasured. Measure it
  before choosing a default.

### Non-blocking

3. **SEP tour tokens match by prefix, and ambiguity is silent.**
   `value.startswith(token)` (`sep.py:650`) followed by the lowest-ID
   `matching[0]` (`:704-705`) resolves a cut token (`W`) and a token shared
   by two claims (`The`) with no fault. The tour format is "opening words",
   so prefix matching is by design. A token that matches more than one claim
   by the same holder should be an `ambiguous_token` fault. Owner: sep.
4. **Two SEP checks were never watched failing.** The candidate-count
   comparison (`sep.py:999-1004`) and the use of the candidate's subject as
   `claim_holder` (`:749`) survive substitution by the evaluator's values.
   Neither row test fixture has a candidate that disagrees with the reading.
   Owner: sep.
5. **No producer exists for the SEP frozen format.** `ceek-sep-reading/1` is
   named only in `sep.py` (`git grep -l ceek-sep-reading`). The registered
   material is the published `svrnmesh/sep-all` layer set
   (`rewrite/audits/inputs.md:235-259`). Nothing converts it into this
   format, so the data trial needs an extra, unowned step whose output the
   grant must bind. Owner: director, before `HUMAN-data`.
6. **The mail speaker rejections are not pinned.** Conflating co-named
   speakers passes the row test. Ignoring speaker rulings is caught only by
   the conflicting-ruling test, so no test shows a speaker ruling changing
   an answer on its own. Owner: mail.
7. **A mail candidate fault on one message aborts the whole run.** The
   speaker-swap candidate raised `MailError` out of `run_case` instead of
   marking the affected questions `never finished`. That is a refusal, not
   a silent pass, but one fault erases the per-owner and per-kind tallies
   the case asks to keep. Owner: mail.
8. **The client differential and install comparisons were never watched
   failing in the row test.** Both CLI-substitution plants pass. The
   unplanted runner does catch real `chat` and `mcp` disagreements
   (above). The row test should keep one wrapped-candidate disagreement as a
   rejection case. Owner: clients.
9. **The live pages are fetched but not exercised.** `/map`, `/explore` and
   `/claims` are checked for status, content type and the substring
   `port.js` (`clients.py:1712-1727`). Receipt navigation and highlighting
   are recomputed in Python from HTTP API replies. `port.js`, which joins
   `reopen` with `open-document` in the viewer, is not executed by this
   runner or by `rewrite/ui/test.mjs`. Until a runner executes it against
   the loopback server, live page navigation is "could not judge". Owner:
   clients.
10. **The poisoned drills do not depend on the poisoned source.** The model
    drafts and judge decisions are recorded inputs built by the runner
    (`research.py:811-978`). Replacing the poisoned corpus with the clean one
    leaves all six drills unchanged. The drills test the product's grounding
    rules (two independent origins, available witnesses, a declared judge),
    not resistance to injected text. A receipt must not describe them as
    poisoned-source resistance. Owner: research.
11. **No scenario charges `tokens` or `spend`.** These are offline runs with
    no model, so this is correct today. A live research or fresh-SEP path
    must debit both before the grant's ceilings mean anything. Owner:
    handoff.
12. **Fixed per-command limits elsewhere.** `mail.py:673` and
    `clients.py:397` use 60 s and `research.py:250` uses 120 s. These
    fixtures are tiny. The real three-mailbox case is unmeasured and may hit
    the same limit as B2. Owner: mail, clients and research, together with
    B2.
13. **The B1 and B2 labels are not pinned by any row test at `8149441`.**
    Ten of the eleven label plants (Appendix D) leave `test_mail.py` or
    `test_sep.py` passing. Only `sep-reading-counts-as-candidate` is caught,
    by `test_frozen_reading_exposes_registered_counts`. The director
    recorded that both row tests pass unchanged, so this is expected until
    the repair rows land. `sep-scale`'s check names the no-candidate replay
    labelled `never_ran`. `mail-bind`'s check names an unbound score, a
    malformed digest and a changed ruling with bound scores. Neither check
    names `computed_by` on the mail answers and rulings, nor `score_binding`
    in the redacted summary. Owners: `mail-bind` and `sep-scale`.
    `REVIEW-audit-workflows-repair` should rerun these plants against the
    repaired row tests.

## Boundaries

- All runs used the debug binary above. Release timings and macOS were not
  measured.
- Every input was synthetic or checked in. The real SEP layers, Enron
  mailboxes, original scores, `demo/p5` and DRB inputs were neither present
  nor sought.
- The browser path of the live viewer was not run (defect 9), and the UI test
  did not run in this session.
- No receipt under `quality/rewrite/proofs/` was written or changed.
- The re-audit at `8149441` reran Appendix B's mail and sep sections only.
  It did not rerun Appendix A, Appendix B's clients, research and gate
  sections, or Appendix C. `clients.py`, `research.py` and `trials.py` are
  byte-identical to the first run. The 176.3 s unlimited build time was not
  remeasured. `node --test rewrite/ui/test.mjs` was not run in the re-audit.

## Line delta

The first run added this file only (source 0, tests 0). The re-audit
changes this file only (source 0, tests 0).

## Appendix A — plant runner

`/tmp/workflows-audit/scripts/plant.py`. Each plant extracts
`quality/rewrite` and `tutorial/sep` at `HEAD` with `git archive`, requires
the replaced text to occur exactly once, and runs the row test with
`CEEK_<ROW>_BINARY` set to the built binary.

| Plant | File | Replacement | Row test |
| --- | --- | --- | --- |
| control (×4) | — | none | all OK |
| `sep-holder-ignored` | `sep.py` | `if claim["fact"].get("subject") == holder` → `if True` | FAILED (2) |
| `sep-holder-echo` | `sep.py` | `"claim_holder": chosen["fact"]["subject"]` → `"claim_holder": holder` | OK |
| `sep-counts-from-reading` | `sep.py` | before `counts_match = …`: `candidate_counts = dict(counts)` | OK |
| `mail-speaker-rulings-ignored` | `mail.py` | `from_speaker = rulings["speaker_map"].get(document_id, [])` → `from_speaker = []` | FAILED (1) |
| `mail-co-named-conflated` | `mail.py` | `if len(subjects) == 1: … list(subjects)` → `if len(subjects) >= 1: … [sorted(subjects)[0]]` | OK |
| `clients-cli-substituted` | `clients.py` | differential `_normalize_response(adapter, differential_raw[adapter][label])` → `("cli", differential_raw["cli"][label])` | OK |
| `clients-install-cli-substituted` | `clients.py` | install `_normalize_response(adapter, install_raw[adapter]["install"])` → `("cli", install_raw["cli"]["install"])` | OK |
| `research-fab-poisoned-on-clean` | `research.py` | `"fab-poisoned", ["poisoned"]` → `["clean"]` | FAILED (2) |
| `research-poison-rows-from-clean` | `research.py` | both `_ask(scenario, poisoned_root, …)` → `clean_root` | FAILED (3) |
| `research-live-gate-open` | `research.py` | body of `require_live_consent` → `return {"grant": grant, "judge": judge}` | FAILED (1) |

## Appendix B — integrated reproducer

`/tmp/workflows-audit/scripts/repro.py OUTDIR [sep|mail|clients|research|gate]`.
It prints one JSON line per check.

- `sep`: `replay_frozen` on `_large_frozen` with `verify_candidate=True`,
  then the default no-candidate replay. Next, a frozen reading with Block's
  claim given to Searle. Last, the tour's first token cut to `W` and
  replaced by `The`.
- `mail`: `run_case` with `rulings.json`, then with `rulings-changed.json`,
  using the same `scores.tsv`. The script compares the `they-promised`,
  `people` and `asked-me` answers and the overall tally. Then it runs a
  wrapper candidate that rewrites `karen.carter@example.test` to
  `karen.carter@partner.test` in `open-document` stdout.
- `clients`: wrapper candidates that rewrite `£20` to `£21` in `chat` and in
  `mcp` stdout. The script records `differential.disagreements`.
- `research`: `run_case` twice, once with the poisoned source and once with
  the clean source passed as `poisoned_source`. The script compares
  per-drill verdicts and rejected-draft counts.
- `gate`: for each case, it writes the candidate, case, assets and grant
  files. Then it runs `trials.run` within the grant, with `searches = 1`,
  with a `spend = 1.0` preflight against a `0.0` grant, and with one asset
  changed after the grant.

## Appendix C — scale timing

`/tmp/workflows-audit/scripts/scale.py` runs, with no limit, the candidate
steps `sep.py` issues on the reading written by Appendix B into
`large-work/`: `build`, `ask --query` for `view` and `rejection`, and
`groups --field kind=entry` by `entry` and by `region`, each with `--limit 1`.
It then runs `claims`. That step had not finished when this file was
committed (the run had taken more than 7.5 minutes by then), so its time is
unrecorded. `sep.py` would also call `claims` once per tour.

## Appendix D — label checker and label plants

`/tmp/wf-reaudit/scripts/labels.py OUTDIR` runs from a repository root, or
from a copy that holds `rewrite/target/debug/ceek`. It prints one JSON line
per label and exits 1 if any label fails. The director's `b1_bound.py` and
`b2_label.py` print values but judge none, so this script was written to
watch the labels fail. Its inputs come from `test_mail.write_fixture(…,
changed=True)` and `test_sep._small_frozen`.

- `mail.question.computed_by`, `mail.observation.computed_by`: all 36 tally
  entries and observations say `evaluator`.
- `mail.rulings.computed_by`: the detailed and redacted rulings blocks say
  `evaluator`.
- `mail.answer_sha256`: each finished observation's digest equals an
  independent SHA-256 of `json.dumps(answer, ensure_ascii=False,
  sort_keys=True, separators=(",", ":"))`, and the tally's digests equal the
  observations'.
- `mail.score_binding.unbound`: four-column scores give `{bound 0, unbound
  36, mismatched 0}`, the same in the redacted `tallies`, and `unbound` on
  every entry.
- `mail.score_binding.bound`: scores bound to that run's digests give right
  36 and bound 36.
- `mail.score_binding.mismatched`: the same bound scores with
  `rulings-changed.json` give right 30, unjudged 6 and six mismatched
  entries, each unjudged with `score judged a different answer`.
- `mail.malformed_digest_refused`: a fifth column `not-a-digest` raises
  `MailError`.
- `sep.never_ran.detailed={True,False}`: a replay with no tour says
  `candidate: "never_ran"`, `counts_computed_by: "evaluator"` and
  `candidate_counts: null`.
- `sep.ran.detailed={True,False}`: a replay with the checked-in tour says
  `candidate: "ran"`, `counts_computed_by: "evaluator"` and non-null
  candidate counts.

`/tmp/wf-reaudit/scripts/plant_labels.py OUTDIR [NAME …]` works like
Appendix A. It extracts `quality/rewrite` and `tutorial/sep` at `HEAD` with
`git archive` and symlinks the built binary into the copy. It then applies
one replacement that must occur exactly once. Finally it runs `labels.py`
and the row test in the copy, with `CEEK_<ROW>_BINARY` set. The control runs
both row tests. The plants and their results are listed in the table under
"Re-audit at `8149441`".
