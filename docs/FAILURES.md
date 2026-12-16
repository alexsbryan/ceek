# Failures the fork must not re-learn

The measured record is `research/deep-research/demo/README.md` at
`4b029d3d0`. These are the scars the standalone system carries; each
becomes a test in this repository before the behaviour that fixed it is
changed.

## The loop's own

| Failure | What happened | The fix / the rule |
|---|---|---|
| **F16 — the empty estate refused the web** | the loop refused to search an empty estate, so the web leg never ran | `precondition_empty_estate_is_searchable`: an empty estate is searchable; the web is the first source, not a fallback |
| **Empty results killed the run** | a blocked DuckDuckGo result was an `Err`, which aborted the run | `empty_results_are_a_record`: an empty search is a record, never a failure |
| **Budget exhaustion had no transition** | max rounds at `(Rounding, BudgetExhausted)` had no row; the loop died instead of finishing | `(Rounding, BudgetExhausted) => Synthesizing`: a truncated report, declared |
| **The estate snippet was nav chrome** | the first 240 chars anchored the draft on a donate blurb; the gap query drifted to museum grants | `estate_snippet_centers_on_query_terms_not_nav_chrome`: the deepest query term, 200 chars of lead, function words filtered |
| **The empty-window gap queried nothing** | a round with no evidence produced no gap query | `empty_window_gap_queries_the_question` |
| **The estate chunk count read the wrong schema** | a 28-chunk corpus said `chunks_count: 0` | read `chunks_expected` then `next_chunk_id`; the schema's owner wins |
| **The budget ledger leaked to the CWD** | a placeholder decider journaled `budget-ledger.json` at the repo root, empty run id | `start_journals_the_budget_ledger_only_inside_the_run_dir`: the decider is born with identity; every artifact is in the run dir |
| **The terminal poll asked `/models`** | the daemon's canonical surface is `/v1/models` | the model base is normalized once; the poll asks `/v1/models` |

## The gate's

| Failure | What happened | The fix / the rule |
|---|---|---|
| **The dual-string premise was dead** | two judges agreed on 100% of 100 labeled claims; the second judge added nothing | the containment witness replaced it: a deterministic presence check over the claim's specifics; the witness only downgrades |
| **The phantom specific** | the extractor invented "Date: 1973 (inauguration)", absent from claim and evidence; the witness flipped to all-absent | the anchor filter: a specific must anchor in the claim |
| **The paraphrase miss** | "launched from Cape Kennedy" vs "pad 39A": the same fact, token-different, judged absent | case-insensitive body containment, not token equality |
| **The vacuous pass** | a false-negative claim ("none of the sources list the crew") passed as un-witnessable | the negative-claim rule: a negative must be witnessable or it is could-not-judge |
| **The three T1a false downgrades** | ap-02, ap-03, ap-05 were I→C without evidence | the witness fix; the adversarial re-read: 0 downgrades, 0 upgrades, 34 claims; the three recovered |

The gate's failure posture is the system's: a judge that did not run is
**could-not-judge**, never a pass; a single-origin support is
could-not-judge at the corroboration floor; unknown provenance refuses; a
failed claim is shown, not deleted.

## The host's (this system's findings)

| Failure | What happened | The fix / the rule |
|---|---|---|
| **One provider for two models** | `RemoteApiProvider` pins one `model_id` for chat and embed; `launch::prepare` builds it with the draft; `embed_model` is only the corpus label. A separate embedder lend would embed with the chat model | three model refs: `judge` (local I), `embed` (local I), `draft` (G); the port holds draft/embed, `run` takes the judge |
| **The judge could be the writer** | the same provider is used for the audit and the draft; a frontier draft would judge itself | the judge is local and never the draft; `dr-serve doctor` refuses a non-local judge |
| **`SetupConfig` was the host** | the loop read a local daemon endpoint, models, search and indexes; a model lend or a local model could not be named cleanly | `HostConfig` is the only resource reader; no `SetupConfig`, no daemon port |
| **The global job table** | `static RESEARCH_JOBS` has no owner; two services in one process share it | the service owns its job table; the tenant is the svrngs integration |
| **The estate's embedding space was assumed** | the loop opens a corpus and embeds the query with the host's model; a corpus built with a different embedder is retrieved incoherently. The gym's F27 names the stamp as corpus-engine's, not a loop-port shape | the system carries the corpus's embed model in the estate listing and refuses a mismatch; the engine stamps, the loop checks |
| **The estate was mistaken for its index** | the report's citations name chunk ids; a rebuilt index renumbered them; a published report's citations no longer resolved | the evidence is the artifact; the chunk ids are part of the evidence; the index is derived; a rebuild that renumbers is refused; the install verifies the report and evidence |
| **A bundle could publish personal or peer evidence** | a report + recipe + evidence could leave the machine without the run's grant; the source licenses were unchecked | publish only public-web or a granted class; the recipe names the sources' licenses; the install refuses a bundle it cannot honour |
| **The provider's `run_dir` leaked** | the ack and the started frame return the provider's filesystem path | the shared service returns the run id, not the path (integration) |
| **The collapse bar was not met** | the estate answer worked; the re-ask still fetched 4 sources and took 37 s (run 2: 43 s) | do not promise zero fetch; measure what the estate saved; the estate answer is proven |
| **The loop had two hosts and no service** | the desktop and the CLI drove it separately; the daemon had no route | one HTTP surface; one host assembly; the service |

## The rule

Each row is a test in this repository. A change that touches a row runs
the test and watches it fail before the fix. A new failure gets a row and
a test in the same commit. The demo's `README.md` is the evidence; the
system's `docs/FAILURES.md` is the index.
