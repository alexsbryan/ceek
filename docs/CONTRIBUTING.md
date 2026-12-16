# Contributing

Read `AGENTS.md` first. Three rules cover most of it: fork, don't rewrite;
behaviour comes first; one gate.

## Set up

Install the pre-push hook once:

```sh
git config core.hooksPath .githooks
```

The toolchain is pinned in `rust-toolchain.toml`. Debug builds are the norm.
A cold build of the workspace takes a while (the dependency tree is large);
incremental builds are quick.

## Check your change

```sh
cargo xtask gate
```

The gate checks formatting, runs the whole workspace's tests, runs clippy
and the roles check over the boundary crates, and runs the names, private, bundle, notbuilt
and lean checks. It gives one of four verdicts for each check: passed,
failed, could not judge, or never ran. A
check that is not built yet reads `never ran`, so it never passes by
silence. The roles check lives in `quality/ROLES.toml`.

## Where to read

| Start here | |
|---|---|
| `docs/LIFT_PLAN.md` | The current plan: what is live, the line, the stages |
| `docs/TWO_SYSTEMS.md` | The boundary charter: the two systems and their invariants |
| `docs/LIVE_INVENTORY.md` | What was lifted, what was dropped, and why |
| `docs/PROTOCOL.md` | The corpus protocol the boundary crates speak |
| `docs/OPEN_LAYERS.md` | The open layers: the index as a cache, and the footprint and recall the gate holds |
| `docs/ONTOLOGY_LAYERS.md` | The ontology as an open layer family |
| `NORTH_STAR.md`, `DESIGN.md`, `PLAN.md` | Deep Research's north star, design and execution detail |

| The port | |
|---|---|
| `docs/PORT_INVENTORY.md`, `docs/PORT_MANIFEST.md` | The fork table and map |
| `docs/INHERITANCE.md`, `docs/FAILURES.md` | What the port inherits, and what it has paid for |
| `docs/U_CORE_ZORACITE.md`, `docs/U_CORE_INTEGRATION_LESSON.md` | The second-client check, and its lesson |
| `docs/CORPUS_ENGINE_MAP.md`, `docs/ENRICHMENT_CORE.md`, `docs/CORPUS_ENGINE_BOUNDARY.md` | The corpus engine inventory |

| Deferred | |
|---|---|
| `docs/EUTROPIA_CAMPAIGN.md`, `docs/GATES.md`, `docs/LAYOUT.md`, `docs/TWO_SYSTEMS_PLAN.md`, `docs/PLAN_UNDERSTANDING.md`, `deploy/README.md`, `WORKER_PROMPT.md` | A later, larger re-derivation of the core |
