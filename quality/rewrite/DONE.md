# Ceek rewrite completion, v1

The operator fixed the target on 2026-12-21. One candidate must reproduce the demos and match or beat current ceek on both registered DRB sets at equal budgets. Competitor results are reported separately. Only the operator can change this target, in a new version with a reason. Extra queue rows never change the denominator.

**Done means 17 of 17 independently reviewed checks passed at one Git revision.** Count each once. A failed check, missing proof, inconclusive result or unrun check earns zero. Never add passes across revisions. Queue milestones measure delivery separately. A row, test, feature, historical score or rehearsal cannot stand in for a whole check.

## The fixed scorecard

| Checks | Count | Required evidence |
| --- | ---: | --- |
| Demonstrations | 4 | Falkirk, reuse after interruption, Wessex reader and revision recovery |
| Real workflows | 9 | QUIC, llama.cpp, Congress, City Hall, SEP, mail, portability, clients and deep research |
| Benchmark parity | 2 | DRB-I and DRB-II as defined below |
| Architecture | 1 | The independent workspace passes the boundary and state checks below |
| Release | 1 | The tested candidate builds, installs and runs from clean roots |

The first 15 checks are exactly [acceptance.toml](acceptance.toml) as registered at `df2a5503e7fd3ffd4df576f0d5cc54ce1e18e1ba`. Each case must satisfy every expected behavior, reject its negative controls and include the named inputs at their declared scale. The stage labels describe the original work plan. A spike has the same proof burden as any other case. Missing corpora, permissions, services or judges stay visible. The separately ratified evidence-goals-v1 studies retain their own scope and ledger.

## Equal-budget benchmark decision

Use current ceek at `35b662887184968bb5b758c2eef0f07b1211f9bf` as the control. Freeze and record both binaries, exact inputs, tool access, retrieval snapshot, models, settings, scorer, seeds and per-task budgets before either arm runs. Use the same limits on searches, fetches, rounds, tokens, time and spend for both arms. Retain actual usage and cost per arm. Grade only complete paired final reports after audit. Keep rubrics, answers, reference and competitor reports outside retrieval. Preserve task-level results, judge calibration, uncertainty and artifact hashes. A missing pair, non-finite score, budget breach or invalid calibration prevents a pass.

- **DRB-I** requires all ten frozen tasks and the registered input digest. Compare mean RACE overall and pooled FACT citation accuracy separately, using the pinned scorers. Both candidate values must be at least the control values. Require coverage at least as high and an unknown rate no higher, using the same denominator rules for both arms. Preserve the historical dr-verdict definition for any comparison using it.
- **DRB-II** requires the eight pinned draws, original tasks and a calibrated judge. Compare mean per-task TotalScore on paired tasks. The candidate must match or exceed the control with no increase in blocked rate. Reproduce the separate Perplexity comparison with its original paired interval and report blocked rates. A competitor win is optional.

Compare unrounded values. A tie qualifies. No averaging across suites and no substitution of single-task, leaderboard or mock results. This decision concerns the two registered sets only. It makes no claim of statistical superiority. This plan does not authorize paid scoring or external data release.

## Architecture and release

1. **Architecture.** In `rewrite/`, run `cargo check --locked --target wasm32-unknown-unknown -p corpus-protocol -p ceek-records -p ceek-evidence -p ceek-research` and inspect the locked dependency graph and source. The four cores remain `no_std` with alloc and have no concrete store, model, filesystem, service or legacy runtime dependency. Only the host composes corpus and research. Demonstrate pinned reads, atomic single-writer publication, deterministic replay without double spending, and model-free reopening after reinstall. Include a failing boundary or tamper control. Trace delivered commands to the rewrite, with no fallback to the old engine.
2. **Release.** Run `cargo xtask gate` from the root, then `cargo build --locked --release -p ceek` in `rewrite/`. Record the candidate commit, executable hash per supported target, commands, platform and archived evidence. Reproduce the documented install and offline demo from an empty root on macOS and Fedora using the candidate artifacts. Reject a damaged package and a modified report. Retain unrun gate rows by name. A required check that never ran stays open. Close all blocking findings. Publishing binaries and merging to main remain separate operator decisions.

## Recording progress

Run `scripts/ceek-workers progress` from the repository root. Add `--json` for the full result. The command reads the live queue at one commit, [milestones.toml](milestones.toml) and landed [review receipts](../../ralph/next/ceek-breadth/README.md#evidence-for-a-case). Each tested revision gets its own score. A missing receipt is distinct from a recorded “never ran” verdict. A receipt records the reviewer's judgment and links the reproducer. The counter does not run a judge or a benchmark.

Set a delivery milestone by adding its name and row IDs to the milestones table in the queue commit that adds the work. Assign each row once. Split an oversized task before starting it. Report landed rows divided by planned rows, including audits, with no partial credit for leases. This percentage measures scope delivered, not elapsed effort.
