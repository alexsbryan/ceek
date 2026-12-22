# Ceek breadth

Run `scripts/ceek-workers progress` for live percentages or add `--json` for structured output. Python 3.11 or later is required. See the [fixed completion criteria](../../../quality/rewrite/DONE.md) and [delivery milestones](../../../quality/rewrite/milestones.toml). See the [route from every check to its implementation and review](../../../quality/rewrite/PATH.md). The checked-out template can lag the live branch. The command reads both scope and evidence at the commit returned by Eutropia.

Four implementation rows can start independently. The Mac has two slots and Fedora has one. Eutropia assigns rows, leases worktrees and lands commits. The only task state is [STATE.md](STATE.md) on the queue branch. The CLI has one owner at a time. Both hosts can claim general work. In the local Eutropia host configuration set the top-level provides list to `["macos"]` on the Mac or `["fedora"]` on Fedora. The smoke and final build rows require the matching platform.

The queue runs four independent implementation rows per audit. The second rehearsal includes joins and refresh. Independent reviews inventory available inputs, verify the architectural baseline, check control execution and holdout isolation, and rehearse clean installs before the freeze. The [case registry](../../../quality/rewrite/acceptance.toml) defines the behavior. Only a supervisor with specific authority runs restricted trials. Product I/O stays in adapters and the host.

## Landing order on the two hosts

The local host configurations run [landing.py](../../../quality/rewrite/landing.py) around the normal harness. Both machines can work and run their first checks in parallel. When the harness exits with 0 or 143 and a recorded `done`, a later row lets earlier leased rows finish first. Fedora sometimes exits 143 after recording a successful gate. Eutropia still lands that result. The wrapper preserves the exit code and keeps the original session slot while waiting.

For this queue only, install a reviewed copy at `<git-common-dir>/ceek-breadth/landing.py`. Prefix the original harness argv with the absolute Python executable, `-I`, that copy and the absolute Eutropia executable for this host. Preserve the model and prompt placeholders. Remove that prefix to restore ordinary scheduling. Do not run a worker-editable copy as the host wrapper.

The wrapper polls every 30 seconds. It ignores leases older than the default 600-second lifetime and waits at most two 15-minute gates, reserving five minutes of this queue's 90-minute session. If status is unavailable, or the wait expires, normal Eutropia behavior resumes. A race can still occur. Eutropia always merges, runs the full gate, checks the lease and retries a changed tip. The wrapper never writes results or pushes commits.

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
python3 quality/rewrite/route.py
python3 -m unittest discover -s quality/rewrite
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
