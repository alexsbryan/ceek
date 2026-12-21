# Ceek breadth

Four workers can start independently. This Mac is configured for two at a time. Eutropia assigns rows, leases worktrees and lands commits. The only task state is [STATE.md](STATE.md) on the queue branch. The CLI has one owner after the first review.

| First work | Owns | What it unlocks |
| --- | --- | --- |
| jsonl | Recipe input | Prepared Congress documents with original IDs, fields and custody |
| select | Pure record selection | Full counts, metadata filters and bounded literal hits for Congress and QUIC |
| replay | Pure research verification | Detect a changed report by reproducing committed rounds against a pinned snapshot |
| package | Layer checks | Verify a portable corpus before installation without writing a store |
| REVIEW-audit-breadth-1 | First audit | Check the four contracts, negative cases and line counts together |
| wire | Host and CLI | Expose the four operations to a user |
| REVIEW-audit-breadth-2 | Acceptance notes | Reproduce the offline path from empty roots |

This is the first shared implementation work toward [parity](../../../quality/rewrite/acceptance.toml). It does not close a tutorial or DRB case. Choose the next rows from the final audit. Keep source adapters, queries and client wiring separate. Live models, external data and benchmark spending stay out of this queue.

## Check before launch

Use these commands at the repository root. The queue check reads local files. The compiler and tests require no inference server.

```sh
eutropia queue check ralph/next/ceek-breadth --json
eutropia prompt ralph/next/ceek-breadth replay
cargo xtask rewrite
```

[scripts/ceek-workers](../../../scripts/ceek-workers) gives Eutropia a host and ledger under this clone's Git directory. It uses the installed harness, with its permissions and credentials. Run `scripts/ceek-workers init` once per clone. This writes only local configuration. It selects this clone, `origin`, the single label `ceek-breadth` and two slots. Keep using the wrapper for host commands so another repository's queues stay separate.

## Activation requires operator approval

Check the committed tip and destination. Publishing creates `origin/eutropia/ceek-breadth` once at the current commit. Any other host already serving this repository could claim rows immediately. The dry run probes the configured coding model and can incur provider usage. The roster uses `claude-opus-5-5` for implementation, review and resolution. Review is a separate session on the same model. The local Qwen reader is outside the worker loop.

```sh
git log -1 --oneline
git remote get-url origin
scripts/ceek-workers queue push ceek-breadth
scripts/ceek-workers run --dry-run
scripts/ceek-workers run
```

Use `scripts/ceek-workers status --line` or `scripts/ceek-workers status --you` from a second terminal. Use `scripts/ceek-workers stop --drain` to finish active rows and stop claiming new ones. Only the operator merges the queue branch.

The template runs `cargo xtask rewrite` before claims. Each landing runs the repository's full `cargo xtask gate`, including the independent workspace. Keep room for separate Rust targets under `target/ceek-breadth-lanes/`. Check disk use after the first two builds before increasing concurrency. Never share a writable target between workers.
