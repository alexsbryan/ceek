# Ceek breadth

Run `scripts/ceek-workers progress` for live percentages or add `--json` for structured output. Python 3.11 or later is required. See the [fixed completion criteria](../../../quality/rewrite/DONE.md) and [delivery milestones](../../../quality/rewrite/milestones.toml). The checked-out template can lag the live branch. The command reads both scope and evidence at the commit returned by Eutropia.

Four workers can start independently. This Mac is configured for two at a time. Eutropia assigns rows, leases worktrees and lands commits. The only task state is [STATE.md](STATE.md) on the queue branch. The CLI has one owner at a time. A second host may claim any ready row.

| First work | Owns | What it unlocks |
| --- | --- | --- |
| jsonl | Recipe input | Prepared Congress documents with original IDs, fields and custody |
| select | Pure record selection | Full counts, metadata filters and bounded literal hits for Congress and QUIC |
| replay | Pure research verification | Detect a changed report by reproducing committed rounds against a pinned snapshot |
| package | Layer checks | Verify a portable corpus before installation without writing a store |
| REVIEW-audit-breadth-1 | First audit | Check the four contracts, negative cases and line counts together |
| wire | Host and CLI | Expose the four operations to a user |
| groups | Record selection | Full group counts, paging and missing metadata |
| report | Research | Reopen evidence before producing a local report |
| drb-inputs | Evaluation | Project only the frozen prompts into a task list |
| REVIEW-audit-breadth-2 | Interface audit | Check the CLI and all three independent interfaces |
| demo-cli | Host and CLI | Rehearse the demo across a package install and changed revision |
| drb-pairs | Evaluation | Reject a partial or incomparable set before scoring |
| REVIEW-audit-parity-1 | Rehearsal audit | Reproduce both paths and document remaining gaps |
| REVIEW-spikes | Independent baseline audit | Test the original four cases even while coding rows are leased |

The first review unlocks four independent owners. The second unlocks two. The baseline review needs no new implementation and cannot reset the four-unit audit counter. All product I/O stays in adapters and the host. Python under quality/rewrite is for offline evaluation only. The frozen [acceptance cases](../../../quality/rewrite/acceptance.toml) define the target. Live product models, external data and benchmark spending stay out of this queue.

## Evidence for a case

A reviewer writes one TOML file at `quality/rewrite/proofs/<case>.toml`. Use these six nonempty strings. The revision is the full Git commit tested before the receipt commit. Name the audited row in `review`. Keep commands reproducible from the repository root and omit machine paths and private inputs.

```toml
review = "REVIEW-spikes"
revision = "<full tested commit>"
verdict = "could not judge"
command = "<exact commands run>"
positive = "<observations against every expected behavior, including missing proof>"
negative = "<rejection observed or the exact remaining gap>"
```

Use `passed` only with all positive and rejection evidence at the declared scope. Use `failed` for a demonstrated violation, `could not judge` for insufficient evidence and `never ran` when the check did not execute. A passing smoke test cannot establish a full case. The DRB cases require complete registered comparisons and independent grading. Synthetic data and historical scores cannot close them.

The architecture and release receipts use the same format. Link the recorded artifacts and commands. Only the independent reviewer may commit or replace a receipt. Collect all 17 receipts on the same candidate for sign-off. The live report separates different revisions. A new pass must be in the named review commit and use the fixed acceptance registry.

For a DRB pass, include the pinned `control` SHA and ordered `tasks`, plus `equal_budgets`, `valid_judge` and `final_pairs` set to true. DRB-I also needs the registered `query_sha256`. DRB-II needs `competitor_reported = true`. Include `[current]` and `[candidate]` tables with unrounded `race`, `citation_accuracy`, `coverage` and `unknown_rate` for DRB-I, or `total_score` and `blocked_rate` for DRB-II. Use fractions from zero to one for rates, coverage and accuracy. Link raw task results and conditions in the receipt. The counter checks these assertions and comparisons. The reviewer verifies the linked evidence.

## Check before launch

Use these commands at the repository root. The queue check reads local files. The compiler and tests require no inference server.

```sh
eutropia queue check ralph/next/ceek-breadth --json
eutropia prompt ralph/next/ceek-breadth replay
cargo xtask rewrite
```

[scripts/ceek-workers](../../../scripts/ceek-workers) gives Eutropia a host and ledger under this clone's Git directory. It uses the installed harness, with its permissions and credentials. Run `scripts/ceek-workers init` once per clone. This writes only local configuration. It selects this clone, `origin`, the single label `ceek-breadth` and two slots. Keep using the wrapper for host commands so another repository's queues stay separate.

## Activation requires operator approval

Check the committed tip and destination. Publishing creates `origin/eutropia/ceek-breadth` once at the current commit. Any other host already serving this repository could claim rows immediately. The dry run probes the configured coding model and can incur provider usage. Implementation uses `deepinfra/deepseek-ai/DeepSeek-V4.1-Flash-1214`. All `REVIEW-` rows and resolution use `claude-opus-5-5`. Each roster has a single model. The local Qwen reader is outside the worker loop.

```sh
git log -1 --oneline
git remote get-url origin
scripts/ceek-workers queue push ceek-breadth
scripts/ceek-workers run --dry-run
scripts/ceek-workers run
```

Use `scripts/ceek-workers status --line` or `scripts/ceek-workers status --you` from a second terminal. Use `scripts/ceek-workers stop --drain` to finish active rows and stop claiming new ones. Only the operator merges the queue branch.

The template runs `cargo xtask rewrite --prepare` to check the rewrite and compile parent tests and demo binaries before claims. [New lanes](../../../scripts/ceek-lane) clone the template's debug outputs using copy-on-write on APFS or a Linux filesystem with reflinks. Use a filesystem that supports this. Each lane has a private writable target. The wrapper clears an inherited `CARGO_TARGET_DIR`.

Workers run `cargo xtask rewrite --prepare` in the lane before reporting done. Some native libraries rebuild after a change of path. Finish this build before starting the gate. Two builds using a single target can replace a library while a documentation test reads it.

Each landing runs the full `cargo xtask gate`. Eutropia 0.1.0 at `4125d8b` allows 15 minutes for this step. Check disk use under `target/ceek-breadth-lanes/` and the first two landing times before increasing concurrency. A timeout is a capacity issue to investigate. Never skip a failed check.
