# The first 20 minutes, and the first question

> Two people in a ring. **Ana** will provide deep research. **Bo** wants a
> question answered. Neither wants a system to operate. This is the
> experience we owe them; the systems behind it are `DESIGN.md` and
> `docs/CORPUS_ENGINE_BOUNDARY.md`.

## 1. The bar

- **Ana:** the group's page gives her one line. She runs it, answers a
  short wizard, and the group sees **Research — Ana's, on now**. The
  corpus engine is either already in the ring (one member provides it) or
  the setup starts a local one; Ana configures neither its recipes nor its
  ontology. No TOML, no HuggingFace token, no search key. **At most a few
  commands and 20 minutes, the big download included.**
- **Bo:** opens the group's page, presses **Research**, types a question,
  presses **Ask**. The report is in the group's Research shelf before he
  has to think about it. **Under a minute to ask; no install.**
- **Cy on a phone:** the same page, the same report, no install.
- **When Ana's laptop sleeps:** the page says **asleep**; the reports are
  still in the shelf; Bo can ask Ana to wake it or Sam to lend his.
  Nothing silently substitutes.

## 2. Ana's first 20 minutes

The group's page has a line beside **Research**:

```sh
curl -fsSL <group-page>/dr-install.sh | sh
```

It installs `dr-serve` and `dr` into `~/.local/bin`, finds the group and
its folder (from the `svrngs` install), and opens the wizard:

```sh
dr-serve setup
```

The wizard **detects and proposes**; it does not interview her:

1. **The group.** "House — 14 people. Provide research to everyone, or
   only yourself?" The default is everyone; the folder is found.
2. **The writer.** It lists the live models the group already lends —
   "Sam's Qwen3-8B (on now)", "Ana's local llama-server" — and a
   "download a small one" option. The default is the live group model.
3. **The checker.** "Some claims must be checked on this computer. I
   found llama-server at 127.0.0.1:8080" — or "download a 2 GB checker".
   The checker is the local judge; it never runs on Sam's computer. This
   is the one step that may take 10–15 minutes on a fresh machine.
4. **The sources.** The wizard asks the ring first: "Sam's corpus engine
   is on now. Use it for the shared research?" If no corpus engine is
   on: "No one is providing a corpus engine. Start one here — one binary
   and a 0.6 GB embedder, about 2 minutes. You won't configure its
   recipes or ontology; the defaults are enough." The last option: "Run
   without an estate; the first report uses its own sources, and the 95%
   share waits for a corpus engine." The web search is the group's
   SearXNG (on now) or DuckDuckGo; the estate is the corpus engine's.
5. **The terms.** "Everyone in House; one report at a time; up to 20
   minutes per report; save reports to the group's Research shelf."
6. **Check and share.** It runs `dr-serve doctor` — the writer, the
   checker, the search, the corpus, the folder — prints one **ready**
   line, writes the card and calls `svrngs share` with the research
   port. The group's page now says **Research — Ana's, on now.**

The 20-minute budget:

| Minutes | What happens | What Ana does |
|---|---|---|
| 0–1 | the install line | paste, Enter |
| 1–3 | the group, the writer, the search | presses Next; the defaults |
| 3–13 | the checker model, if none is running | waits; the long step |
| 13–15 | the corpus engine, if none is on; the 0.6 GB embedder | waits 2 minutes, or uses Sam's |
| 15–17 | the terms, the check | reads one line; presses Share |
| 17–18 | the share | the group says Research — on now |
| 18–20 | the first question | asks the first report |

If a local model is already running and Sam's corpus engine is on, the 20
minutes is under 5; with a local corpus engine, under 7. If there
is no local model, the 2 GB checker is the long step; the group's big
model still writes, so the checker can be small. **No HuggingFace token,
no search key and no TOML are required for the first report.** The token
is only for publishing an estate later; the search key is only for a
backend that needs one.

The corpus engine is the one thing the story must not hide: the 95%
share needs it. A group with a technical member (Sam) has it as a
`kind=corpus` lend; Ana's setup uses it and no one in Ana's, Bo's or
Cy's steps installs it — Sam did. With no Sam, the setup starts the
sibling `corpus-serve` locally and downloads the 0.6 GB embedder; Ana
still configures no recipe. With neither, the first report works, but it
has no shared estate; the report says so.

The friction, by actor:

| Who | What they install/configure | Time |
|---|---|---|
| Sam, the group's corpus provider | `corpus-serve` (the research slice), a 0.6 GB embedder, the data root, the defaults, the `kind=corpus` lend | 20–30 min once |
| Ana, the research provider | `dr-serve`, the setup; a 2 GB checker; Sam's engine or a local one; the search; the share | 20 min; under 7 with a local engine; under 5 with Sam's |
| Bo, Cy, the askers | nothing; the group's page | under 1 min |
| Cy with her own service | `dr-serve`, the setup, an engine, the prebuilt install | 20 min; 0 if she uses Ana's |
| the first report without an engine | `dr-serve`, the checker | 20 min; no 95% share |

The code behind it: the corpus engine is the large half. Its own crate is
127,640 product lines (169,935 source); the full recipes + ontology +
atlas + enrichment + pipeline is 244,998 product (309,528 source). The
research slice is 40,000–60,000 product; the deep research is about
20,000; the standalone service wrapper is 2,000–5,000 new. The 20 minutes
is the surface; the engine is the system.

The advanced path is still there: `~/.config/deep-research/config.toml`,
`dr-serve doctor`, `dr-serve card`, the three model roles. The wizard
writes it; the operator reads it; nobody has to.

## 3. Bo's first question

Bo opens the group's page. **Research** is a row beside the other apps:

> **Research** — Ana's, on now  
> **Ask a question** · **Reports** (12)

He presses **Ask**:

```text
[ What do you want to find out?                    ]

[ Quick — about 5 minutes ] [ Deep — about 20 ] [x]
[x] Use the group's house-rules corpus
[x] Save the report to the group

Your question goes to Ana's computer and the model's computer.
The search goes to the public web. Ana can read the question.
[ Ask ]
```

He types a question, presses **Ask**, and the page shows four ordinary
words, not system states:

> Looking for sources · Reading · Checking · Writing

with the source count, the open gaps and a **Stop** button. It says he
can close the tab; the report will be in the group's Research shelf.

The report is one page:

- **The answer**, in a few paragraphs, every claim carrying **Checked**,
  **Failed**, **Couldn't check** or **Not reached**.
- **Open questions** — the claims that could not be checked, and why.
- **What we didn't cover** — the sources that failed, the budget that
  ran out, the question that remained unanswered.
- **Sources** — every citation opens the passage it came from; the
  report says which computer and which model read the question.
- **Ask a follow-up** — under the report; the estate is already there.
- **Save to the group** — already ticked; the report is in
  `Research/reports/`, the group's shelf.
- **Copy the link** — for the chat.

On a phone the same page opens from the group's page; the report is
readable, the follow-up is there, the shelf is there. No install.

## 4. Passing it on

Bo sends Cy the report link. Cy opens it in the group; the shelf shows the
report, and the page says **“Built on Ana's research — the sources are
already here.”**

If Cy uses Ana's service, nothing installs; the corpus engine behind it
(the group's or Ana's local one) already has the estate. If Cy has their
own service, that service's corpus engine installs the corpus from the
report's recipe/prebuilt: the HF archive is fetched, the sha and the
embedding model are checked, the chunk ids are the report's citations.
If neither has a corpus engine, there is no 95% share: the report is a
document and Cy's related question starts from its own sources. Cy
presses **Ask a related question**.

The new run surveys the installed corpus first; only the gaps go to the
web; the new evidence is a small delta. The new report cites Ana's corpus
and the new sources, names the parent, and the page says **“Built on
Ana's report; 3 new sources; 1 open question.”** The 95% is the installed
corpus; the 5% is the delta. The architecture makes the ratio possible;
the demo measures it, not promises it.

The next person asks a related question; the estate is already there.
The corpus's atlas and ontology travel with it; the report's citations
resolve on every machine that installed it; the shelf shows the chain.

## 5. The words

People see: **question, report, sources, checked, couldn't check,
failed, not reached, open questions, what we didn't cover, follow-up,
save to the group, on now, asleep, stop, 20 minutes**.

People never see: corpus, estate, recipe, atlas, ontology, protocol,
judge, embed, engine, run directory, tenant, consent grant, prebuilt,
HuggingFace, chunk id, token, TOML.

The four verdicts in people's words:

| The gate | The report |
|---|---|
| passed | **Checked** |
| failed | **Failed** |
| could-not-judge | **Couldn't check** — under Open questions |
| never-ran | **Not reached** — under What we didn't cover |

A failed claim is shown, not deleted. A couldn't-check is an open
question, not prose. The source count and the time are honest; the
report says when it stopped early.

## 6. When it doesn't work

| What happened | What Bo sees | What Ana sees |
|---|---|---|
| no one provides research | “No one is providing research now. Ask Ana to lend it, or set it up — about 20 minutes.” | — |
| the provider's computer sleeps | “Ana's research is asleep. The reports are still in the group's Research shelf.” | the service is off; the share remains until `unshare` |
| the writer model is down | “The model Ana chose isn't answering; the report can't be made now.” | `dr-serve doctor` names the model |
| the search is blocked | “The web search is blocked; the report uses what the group's corpus already has, and says what it couldn't reach.” | the search backend's name and the fallback |
| the corpus engine is down | “The sources Ana uses aren't answering; the report can't be made now.” | `dr-serve doctor` names the engine |
| the group has no corpus engine | “There's no shared source library yet; this report uses its own sources. The 95% share waits for a corpus engine.” | the setup offers a local `corpus-serve` or Sam's lend |
| the checker is down | “Some claims can't be checked; they will be open questions.” | the local checker is the one to start |
| a report is already running | “A report is already running; try again when it's done.” | one at a time; the name of the run |
| the report stops at 20 minutes | “The report stopped at 20 minutes; it says what it didn't cover.” | the limit is the group's; the card |
| the report has open questions | “Some claims couldn't be checked. Here they are.” | the gate's record |
| no model on the computer | — | “The checker must run here. Download a 2 GB checker, or run a local model.” |
| no group found | — | “Join the group first; the link is in the chat.” |

No silent fallback. Absence is named; a substitute, if one is used, is
named in the report.

## 7. On the group's page

- **The index:** Research is one row, with its provider and **on now** or
  **asleep**; the reports are one shelf.
- **The lend:** the wizard's Share writes the lend and the card; the
  group's page and the pantry see it. `svrngs unshare` stops it; the
  reports stay.
- **The pantry:** a provider who already uses it can run
  `pantry up research`; the pantry resolves the live writer, search and
  corpus and writes the same config. The explicit `dr-serve setup` is
  the v0; the pantry is the fluent path.
- **The corpus engine:** if it is its own system
  (`docs/CORPUS_ENGINE_BOUNDARY.md`), it is another lend
  (`kind=corpus`), ideally run by one technical member (Sam). The
  research setup uses Sam's engine; if there is none, it starts the
  sibling `corpus-serve` locally with a 0.6 GB embedder, or the report
  has no shared estate. The provider runs one setup; the engine's recipes
  and ontology are not theirs to configure in the first 20 minutes.
- **The report shelf:** `apps/research/` in the group's folder; the
  reports and the research recipes; the prebuilt estate comes from the
  store, not the folder.
- **The phone:** the group's page opens the research page; no install.
- **The second effort:** svrngs supplies the group, the door, the card,
  the shelf; the research system supplies the question and the report.

## 8. The first run, measured

A real lightly technical person, not the operator:

1. The group's page's one line; the wizard; the check; Share.
2. The stopwatch: the 20-minute bar, the download included; under 7 with
   a local corpus engine, under 5 with Sam's engine on.
3. Bo's first question; the report; the shelf; the phone; a follow-up.
4. Ana's laptop closes; the page says asleep; the reports remain; Sam
   lends his.
5. The corpus engine: Sam's on, then Sam's off; Ana's local engine; the
   95% share; the no-engine report.
6. A report with an open question; a report with a failed source; a
   report that stops at the limit.

Bars: the setup in 20 minutes; the first question under a minute; every
claim checked, failed or in open questions; every citation opens; the
report is in the shelf; the phone reads it; the asleep and no-provider
states say what to do; the words are the people's.

## 9. Open questions

- **The checker.** Which small model is the default? How small can it be
  and still judge? The 20-minute budget depends on the download; the
  quality depends on the checker.
- **The writer.** The group's model is a lend; the provider's local
  checker; the model provider sees the prompts. The page says so. Is a
  group's big model the default, or the local one?
- **The corpus engine.** Who provides it: one technical member (Sam) as
  a `kind=corpus` lend, or each research provider's local `corpus-serve`?
  The setup uses either; the 20 minutes includes the local one. The engine
  is a sibling; the 95% share needs it; the first report does not. The
  engine's own setup and embed model are its provider's, not Ana's.
- **The search.** DuckDuckGo is the no-key default; a group SearXNG is
  the better one; a keyed backend is the advanced. Which is the
  default when both are live?
- **The shelf.** The service writes the report to the provider's group
  folder; the asker's “Save to the group” means that folder. Is that the
  right place, or the asker's own? The group's shelf is the group's.
- **Publishing.** The first 20 minutes do not include HuggingFace. The
  “share the estate” button is a later, explicit act; the token is the
  provider's. The group shelf is the first share.
- **The words.** “Couldn't check” and “not reached” are honest; do they
  read as failure? The report's first page says what they mean.
- **The 20 minutes.** Measured on a real person, with the download; the
  setup's stopwatch is the bar, not the operator's stopwatch.
