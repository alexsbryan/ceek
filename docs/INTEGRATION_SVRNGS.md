# Integration with svrngs — the second effort

> **This is Step 2.** The system must pass its standalone demo first. The
> integration adds a card, a need, a lend, a report shelf and a tenant;
> it adds no research code to svrngs and no svrngs code here. The
> systems are siblings and link nothing. The exploration that led here
> is svrn-docs `rings/current/DR_IN_THE_MIX.md`; this document is the
> system's authority for the integration.

## 1. The boundary

The research system is a localhost service. Svrngs is the group's record,
door and reach. The integration is one direction each way:

- **The system** exposes `/v1/research` on loopback and a service page. It
  knows no group, no member, no key and no folder.
- **Svrngs** lends the port, names the person, and carries the requests.
  It never holds a question, a source, a corpus or a report.
- **The card** describes the lend; **the need** says what a person wants;
  **the pantry** matches them; **the report shelf** keeps the group's
  reports in the group's folder.

No new act type in svrngs. No new wire. The seven research routes are the
wire; the card and the need are the model design's data; the folder is
the group's.

## 2. What svrngs gains

| Change | Where | Size | Why |
|---|---|---|---|
| the opaque `card` on a lend | `crates/svrngs-node` | 40–70 product + tests | the pantry reads `web`, `corpora`, `max_seconds`, `max_rounds`, `sees_questions`, `one_at_a_time`; the same field the model design needs |
| `research` in the pantry's kind set and facts | `apps/pantry/` | 100–200 | `want=research`; `where=mine|group`; `web`; `corpora` |
| `apps/research/` report shelf | `apps/research/` | 300–600 | lists the reports and recipes (`reports/<run-id>/` and `recipe.toml`); a carried app, not the ask; the estate itself comes from the store |

The `card` field is the only svrngs product change. A raise is the
operator's, after an economizing pass; the pantry and the shelf are apps
and are apart from the budget. If the card field waits, the v0 can lend
`--kind research` and pin the provider; the card-driven matching waits.

## 3. What the system gains

For the integration, the system adds:

- **a card printer** — `dr-serve card` from the host config: `kind`,
  `api`, `web`, `corpora`, `max_seconds`, `max_rounds`, `sees_questions`,
  `one_at_a_time`, `license`, `checked`;
- **the tenant** — the service reads `x-svrngs-key`; per-owner run dirs,
  jobs, shelf, progress, abort and report; a missing key is refused in
  shared mode; another owner's run is `404`; the 409 does not name
  another person's run; `run_dir` is not returned;
- **the shared corpora allowlist** — the request's `corpora` is
  intersected with the host's `shared`; a private corpus is refused;
- **the consent cap** — the host's `max` is the most releasing class it
  will grant; a request above it is refused;
- **the `--share` wrapper** — `dr-serve serve --share` prints the card,
  calls `svrngs share <port> --kind research --card <tmp> --limit 1`, and
  unshares on exit.

If the corpus engine is its own system (`docs/CORPUS_ENGINE_BOUNDARY.md`),
it can be another lend (`kind=corpus`) and the research service's
`[corpus]` points at it; the group's corpus provider serves search/read/
atlas, and the research package references its recipe. The research
service remains a client.

The service's page (the no-install asker) and `dr estate publish` /
`install` are the system's own — Step 1 and Step 1f. The integration uses
them; it does not reimplement them. The group's folder never carries the
evidence or the index; the report + recipe is the shareable pair, and the
estate comes from the store.

These are Step 2 because they depend on the svrngs door. The standalone
service is single-user; the tenant is the integration.

## 4. The flows

**Provider.** `pantry up research --model … --embed … --search … --share`
(the fluent path): the pantry resolves the live lends, writes the host
config, starts `dr-serve serve`, writes the card and calls `svrngs
share`. The explicit v0 is `dr-serve doctor`, `dr-serve serve --config
--share`. The provider's computer and the model's computer read the
question; the page says so.

**Asker on a computer.** The group's page opens the service page; or
`dr ask "…" --at <lend> --corpora house-rules --consent public-web`.
`--to-folder <group>` writes `report.md`, `report.json` and
`manifest.json` into `apps/research/reports/<run-id>/`.

**Asker on a phone.** The group's page opens the service page; the page
asks, shows progress and renders the report. A computer's `dr ask
--to-folder` is the durable group copy; the phone holds no folder.

**The report shelf.** `apps/research/` is a carried reference app; it
lists and renders the reports and recipes in `apps/research/reports/`.
The report is the group's artifact; the corpus stays on the machine that
built it. The shelf is v1; the v0 is the folder and the report.

**The published estate.** A member publishes a run:
`dr estate publish <run> --repo hf:<org>/<repo>`. The group's folder gets
the report and the recipe (small); the evidence and index are in the
store. Another member runs `dr estate install hf:<org>/<repo>@<rev>`: the
evidence is verified, the index is reused or rebuilt with the pinned
embedder, and the corpus is registered. A follow-up run cites the
installed estate; the new report names the parent. The group's shelf
shows the chain; the estate is not synced through the folder, and the
corpus is local again.

## 5. The svrngs mix

- **The lend:** `svrngs share <port> --kind research --card … --limit 1`.
  The research kind is the lender's word; the card is the host's facts.
- **The need:** `want=research`, `where=mine|group`, `web=true`,
  `corpora`, `max_seconds`, `for=group`.
- **The matching:** `where=group` requires `sees_questions=true`;
  `where=mine` is the asker's own computer. `web=false` runs corpus-only.
  The card's `max_seconds`/`max_rounds` are ceilings; the need's are
  minimums.
- **The home page:** the research lend appears beside the models; “copy
  its address for a program” gives the `/v1/research` base `dr ask --at`
  uses; the group's page opens the service page.
- **The door:** `x-svrngs-key` is the tenant; `x-svrngs-person` is the
  name; the service is `LocalOnly` behind the door. The door's `--limit 1`
  is the second gate; the service's one-at-a-time is the first.
- **The folder:** the report and recipe; the evidence and index come from
  the store, never the folder; the search keys never enter either. The
  recipe is the invitation; the install is the riff.

## 6. Privacy and custody

The page says the one sentence: **Ana's computer and the model's computer
read your question; the search goes to the public web through Ana's
search.** The research card covers the service; the model lend's card
covers the model; the page names both.

- The model lend sees the prompts and the evidence window; the search
  backend sees the queries; the public web sees the fetches. The report's
  manifest records the consent floor.
- The judge is local and never the frontier; the draft may be a frontier
  endpoint only with the local judge and the grant.
- The lender can read the run dirs on their own disk; the API does not
  show one member's runs to another. The tenant is the key.
- A report carries citations, verdicts, `not_covered`, budget and
  consent. A could-not-judge is an open question; a failed claim is shown
  with its flag; a truncated run says so on page one.
- A published bundle carries only `public-web` evidence or the
  publisher's own; a peer or personal chunk needs the grant. The recipe
  names the sources' licenses; the install refuses what it cannot honour.
  A source whose license forbids redistribution is published in `mode =
  "sources"`: the recipe names the source; the reader fetches it; the
  report says what could not be bundled. The evidence is the artifact;
  the index is derived.

## 7. Distribution

- The group's page serves `dr-serve` and `dr` under `get/`, with one
  `SHA256SUMS` and a `dr-install.sh` (`--service`/`--client`); the page
  already serves `svrngs` the same way.
- The pantry recipe pins the `dr-serve` version and sum; the provider's
  one command.
- An appliance may run `dr-serve serve` under a user unit or a Podman
  Quadlet with `Network=host` (never Docker). The service binds
  `127.0.0.1`; the door is the only outside path.
- The `dr` client is small; the phone uses the service page, not the
  client.

## 8. The integration demo

Four people; two postures; one report shelf.

- **Ana** runs the group's one line, `dr-serve setup`, and shares —
  under 20 minutes, with the group's model, a local checker, **Sam's
  corpus engine** (or a local `corpus-serve` if Sam has none) and Cy's
  search. The group's page says **Research — Ana's, on now.** **Sam**
  lends a chat model and runs the group's corpus engine.
- **Bo** opens the group's page, presses Research, types the question and
  presses Ask (or runs `dr-serve ask --local` with Sam's model, Cy's
  search and his own corpus); the report lands in
  `apps/research/reports/dr-…/`. **Cy's phone** opens Ana's research page
  through the group's page and asks the same question; Ana's computer and
  Sam's model are named; Cy cannot see Bo's runs, Bo cannot see Cy's.
- A second run asks a related question; the estate has the first run's
  evidence; the report says **“Built on Ana's report; N new sources; M
  open questions”**; the demo measures the reuse, not a zero-fetch
  promise. The installed corpus is the 95%; the new sources are the
  delta. If Sam's corpus engine is off and Ana runs no local one, the
  report is a document: the 95% share waits for an engine.
- Bo publishes the house-rules run: `dr estate publish` writes the report
  + recipe to the group's folder and the bundle to the store. A housemate
  installs it from HuggingFace and asks a follow-up; the new report names
  the parent. The shelf shows the chain.
- The operator holdout: a question of the operator's own, read by them.

**Bars:** the provider's setup is under 20 minutes; the asker's question
is under a minute; every claim has a citation or a could-not-judge; a
failed source is named; a truncated run says so; the run replays from its
artifacts; the model/search lends and the consent floor are named; one
member's runs are not another's; the report is in the folder and the
corpus is not; the provider's one command works from a clean machine.

## 9. What waits

| Waits | Trigger |
|---|---|
| the card-driven matching | the card field lands; until then `--kind research` and a pinned provider |
| the report shelf | the first group wants more than a Markdown file |
| the group's report+recipe shelf and a member's install | a group publishes a report + recipe and a member installs the estate from the store |
| the group's corpus engine lend | one technical member runs `corpus-serve` and lends it; the research setup uses it |
| a queue/fair-share | a second member is refused while a long run is in flight, counted |
| the frontier draft | the operator judges a local report worse than a frontier draft; the local judge and the grant are explicit |
| updates from the group's page | a provider runs an old `dr-serve` after a fix, counted |
| an A2A wrapper | an app delegates a research task to another member's agent, counted |
