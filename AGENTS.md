# Agent instructions — ceek

ceek is a Rust workspace. Start with `README.md`, then `docs/README.md`;
the evidence engine starts at `docs/EVIDENCE_START_HERE.md`, the corpus
protocol at `docs/PROTOCOL.md`.

## The rules

1. **One gate.** `cargo xtask gate` is the land check: formatting, clippy,
   the tests, and the roles, names, private, bundle, notbuilt, lean and
   demo checks (private: no tracked file names your home folder or a line
   of `.git/info/private-patterns`, which stays out of the tree; bundle:
   the engine, `ceek-enrich`, and the deep-research crates, `sovereign-core`
   and `dr-*`, never depend on each other, though the release binary,
   `crates/ceek`, carries both). Four
   verdicts: passed, failed, could not judge, never ran. A check that did
   not run is never ran, not failed. A new check counts only after it has
   been watched failing on a planted violation.
2. **The core is closed; the periphery evolves.** The cores link no store,
   source, pass, service or model. `quality/ROLES.toml` and
   `cargo xtask roles` hold that line.
3. **Behaviour first.** Existing tests pass unchanged. A change in
   behaviour says what changed.
4. **No silent substitution.** A missing recipe, source, chunk, record,
   pass, model, judge or corpus is named, never defaulted. An absence is
   reported.
5. **Local first.** ceek runs on one person's computer. No registry,
   accounts, marketplace or central catalogue.
6. **Write for the next reader.** A doc changes in the commit that changes
   what it describes; a comment says why, in a way someone can check. A
   claim in a commit body names the command run and what it showed.
7. **The goals are fixed.** Do not edit `docs/EVIDENCE_GOALS.md` or
   `docs/EVIDENCE_BARS.md`; `sh demo/goals.sh` fails when either moves.
8. **Commit freely; push only when the maintainer says.** No assistant
   attribution in commits.

## Building

The clean rewrite lives in the separate `rewrite/` workspace. Its workers
start with `rewrite/README.md` and their assigned row in
`ralph/next/ceek-breadth/STATE.md`. From the repository root,
`cargo xtask rewrite` runs its offline checks. The full `cargo xtask gate`
includes those checks. Live model tests require a separately named server.

Rust is pinned in `rust-toolchain.toml`. The build also needs `protoc` with
its standard includes and the bzip2 development headers. Debug builds are
the norm. Do not `cargo clean`: if a build links against the wrong system
libraries, move `target/debug` aside and rebuild.
