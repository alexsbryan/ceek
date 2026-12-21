# Rebuild the film

The [film](media/ceek-film.mp4) shows ceek on five public records. Its own source,
the page and the recorder, is [`demo/film/`](../demo/film/README.md). This
tutorial rebuilds each record on your own computer, from the public source,
with the `ceek` program from
[Releases](https://github.com/alexsbryan/ceek/releases) and the models you
choose. Each chapter is a folder of short scripts under `tutorial/`; read
them, they are the method.

The sources keep moving (new mail, new filings, new issues), so your numbers
will be today's, not the film's. The film's are as of mid-December
2026.

| Chapter | The film's scenes | State |
|---|---|---|
| [1. A working group's ten years of mail](#1-a-working-groups-ten-years-of-mail) | It reads everything; ask, with sources; it checks its own work; it stays up to date | Ready |
| [2. What Congress says and trades](#2-what-congress-says-and-trades) | What Congress says, next to what it trades; a speech next to the trades; what isn't there | Ready |
| [3. The manual and the code (llama.cpp)](#3-the-manual-and-the-code-llamacpp) | The manual and the code disagree; 1,000 questions | The manual against the code: ready. The issues and pull requests: ready, checked on one week of them. The 1,000-question test: not here (the chapter says what is missing) |
| 4. City hall | Every night, a city's decisions in one place | Its own project, built on ceek: [cityhall](https://github.com/alexsbryan/cityhall) |
| [5. The Stanford Encyclopedia of Philosophy](#5-the-stanford-encyclopedia-of-philosophy) | Every claim in philosophy, on one map; an answer that shows its sources; every citation checked | Ready |

## Before you start

Run `ceek` with no arguments and follow it until its first step, the
models, says done. These chapters need only an embedding model (the models
file's `[embed]`): the records are searched, not read by a model. Chapter
5's record was read by one, and installs ready-read; building it yourself
needs a `[reader]` too. Answers come from the chat app you connect, with its
own model, or from the door's tools run by hand with `ceek tool` (no model at
all).

The scripts need `bash`, `jq` and `curl`; chapter 1 also `rsync`, `perl`,
`pandoc` and `pdftotext` (poppler), chapter 2 also Rust's `cargo`, chapter 3
also `git` and `cargo`, and a GitHub token for its second record. They keep
everything under `~/ceek-tutorial` (`CEEK_TUTORIAL` moves it), each chapter
in a data root of its own, so nothing mixes with records you already have.
`CEEK` names the program if `ceek` is not on your PATH.

**Seeing a record.** The film's pictures are pages the door serves, for
any record you install, with no network: `ceek mcp --listen 127.0.0.1:28904`,
then open

- `/explore`: a record's documents counted over time (split by a field such
  as kind), by a field (an author, a company, an entry) and by words, with
  every document a filter keeps drawn as a square, so an absence shows; click
  to narrow and to read. Each figure is one call to the door's `documents`
  tool, listed on the page, the same call a chat app's model makes. The
  fields and the date come from the record's own `describe`; nothing is set
  up per record.
- `/map`: every document on its conversation through time, the answers you
  checked lit on it (chapter 1).
- `/claims/<record>/`: a record's claims as a map of meaning, once
  `ceek claims-map <record>` has written one (chapter 5).

[See your records](EXPLORE.md) walks through each page: what the charts
show, what clicking does, and what can look strange.

## 1. A working group's ten years of mail

The QUIC working group at the IETF designed the protocol under HTTP/3 in
public: every message on its list since 2016, the minutes of every meeting
and the chat of every session are on the IETF's servers.

**Fetch it.** From the IETF's rsync server, about 300 MB:

```sh
tutorial/quic/fetch.sh               # everything, 2016 on
tutorial/quic/fetch.sh --since 2025-01   # or a quicker first run: a year of mail
tutorial/quic/notes.sh               # the minutes and chat logs, as one file
```

**Read it into two records**, `quic-mail` and `quic-notes`. Every message
and meeting is indexed for search and embedded; no model reads them. The
whole list takes about 50 minutes on a laptop's CPU, a year of it a few:

```sh
tutorial/quic/install.sh
```

**Open the door and the map.**

```sh
tutorial/quic/door.sh
```

leaves ceek serving the two records on `127.0.0.1:28904` and prints how to
add it to your chat app (Claude Code:
`claude mcp add --transport http ceek-quic http://127.0.0.1:28904/mcp`;
others in [Connect a chat app](CONNECT_A_CHAT_APP.md)). Open
`http://127.0.0.1:28904/map`: every message on its thread and every meeting,
through time.

**Ask, and have the answer checked.** The film's question, in your chat app:

> For the record of our first meeting as a working group: the Seoul minutes
> left some room decisions to be confirmed on the list. Which were they,
> when did the list confirm each (and how many days after the meeting), did
> anyone object, and where had the byte-order question first come up on the
> list? Cite every sentence, then check your answer with ceek's `check` tool.

The app searches and reads through the door; each passage it reads carries a
citation token. `check` holds every sentence against the words it cites and
marks any it can't back up. Each checked answer is kept as a receipt in the
data root, and the map lights the threads and meetings it rests on: open the
map again (it updates itself).

**Stay up to date.** Later, pull what the list has said since, and update:

```sh
tutorial/quic/fetch.sh
tutorial/quic/update.sh
```

Only new and changed messages are read; the map shows them arrive. The
update ends by naming every checked answer that cites a message the record
no longer holds as it was.

**See a flag.** The IETF seldom corrects its archive, so make the change
yourself: change one word of a message your answer cites, then update.

```sh
tutorial/quic/change-one-word.sh     # the latest checked answer, or give a receipt id
tutorial/quic/update.sh              # names the answer as flagged
```

The update names the answer, and on the map its matter turns red: a source
it rests on changed after it was checked. Fetch again and update again, and
the archive's own text comes back and the flag clears.

What the film showed that this chapter does not: the film's meeting record
also held 40 session recordings transcribed on this machine with a speech
model that ceek does not ship. The scripts that made them are in
`demo/quic/` (`recordings.sh`, `transcribe.sh`).

## 2. What Congress says and trades

Members of the House disclose their stock trades, and what they say on the
floor is printed in the Congressional Record. Both are public; this chapter
puts them in one record, so a member's trades and speeches meet.

**Fetch the sources**, each at the revision the film used (about 70 MB,
every file checked against its sha256 in `tutorial/congress/sources.txt`):
the House members' trades as read from the House Clerk's periodic
transaction reports (Hugging Face `OptimistFi/house-stock-trades`), every
floor speech of the 119th Congress (`kvenanzi/congressional-record-speeches-1995-2026`)
and the members' names and seats (`unitedstates/congress-legislators`).

```sh
tutorial/congress/fetch.sh           # HF_TOKEN, if Hugging Face asks for one
```

**Prepare them** as one file of documents: every trade since 3 January 2025
by a House member, matched to the member, and those members' floor speeches,
each under the heading its page of the Record prints (the prep fetches those
pages from govinfo.gov, about 2,000, in about 12 minutes). The prep is a Rust
program in `tutorial/congress/prep/`; with the film's sources it writes the
film's record byte for byte, and says so.

```sh
tutorial/congress/prep.sh
tutorial/congress/install.sh         # the record congress-119, about 25 minutes
```

**Ask.** `questions.sh` asks the film's questions with the door's own
`documents` tool, run by `ceek tool`: each call is printed with its answer,
so you can send the same call from a chat app (`ceek mcp`) or change it.

```sh
tutorial/congress/questions.sh
```

- **The record**: 17,967 trades and 4,906 speeches, from 137 members; 6,842
  trades were read from scanned paper forms by the dataset's publisher, not
  by ceek.
- **A speech next to the trades**: Rep. Ro Khanna on the floor on 10 June
  2025, naming the five trillion-dollar companies in his district to tax them
  ("Apple, Google, Invidia, Broadcom, and Tesla"), quoted with its citation;
  and the 110 disclosed trades in those five companies, nearly all held by
  his dependent child or spouse, by company and day.
- **What isn't there**: Rep. Buddy Carter's 419 floor speeches, none of which
  uses any of the drug-price words searched (each is listed), and the
  nearest he came: the speeches with a drug word and a price word together.

**See it.** `explore.sh` serves the record and prints the explorer's address
for each of those pictures: the trades and the speeches by week, a strip
each; Khanna's trades in the five companies, a row per company and a tick
per day; Carter's 419 speeches, a square each, none lit. Each figure is one
of the calls above, listed under the page; change the words, click a bar or
a name to narrow, click a square or a row to read the document.

```sh
tutorial/congress/explore.sh         # http://127.0.0.1:28905/explore
```

The film's last Congress scene, a score against an independent audit, is
not in this chapter: those ten answers were given over another record and
scored by their author, so they are not something you can rebuild.

## 3. The manual and the code (llama.cpp)

llama.cpp runs language models on ordinary computers. Its manual (the README
files), its code, its issues and its pull requests are all public on GitHub.
This chapter builds two records from them, and no model reads either: one of
the files at the film's commit, where the manual is set against the code, and
one of the issues and pull requests, which the film's 1,000 questions were
asked of.

### The manual against the code

**Fetch the commit and prepare it.** The film's is d0a6dfeb (7 April 2026),
fetched alone from github.com with git, no token (about 30 MB). The prep, a
Rust program in `tutorial/llama/prep/`, writes one document per tracked
file: 105 documentation files and 1,536 code files, each code file with a
list of what it spells (its identifiers, and the options, paths and programs
it names).

```sh
tutorial/llama/code.sh               # or code.sh <another commit's full id>
tutorial/llama/install.sh            # the record llama-cpp-findings and its graph
```

**How the two sides are read.** The recipe,
`tutorial/llama/llama-cpp-findings.recipe.toml`, declares twelve kinds of
statement and the patterns that read them: seven the documentation makes ("this
field defaults to 1.1", "this option exists", "this program is run") and five
the code makes ("this field is read into that member", "that member starts at
1.00"). Every statement is pinned to its file's own text. A name in a
statement resolves to the one thing the code spells by that name, or to
nothing. `install.sh` builds the graph from these rules alone, in about 6
minutes with a debug build on a laptop: 3,735 statements at the film's
commit, and a graph that is the one the film's finding was read from, byte
for byte (the ledger's row 33 gives its sha256, 7b12715b...; `install.sh`
checks yours and says which it is).

**Ask where they disagree.** Each question is a typed query, a JSON file in
`tutorial/llama/queries/`, run by `ceek ask --query`: a documented default
joined through the shared name to the code's, kept where the code gives a
value and none agrees; or a documented name the code spells nowhere.

```sh
tutorial/llama/manual.sh             # two queries in full, fifteen counted; --all prints every row
```

- **The film's finding**: the server's README says "`repeat_penalty`: Control
  the repetition of token sequences in the generated text. Default: `1.1`";
  the server reads the field into `defaults.sampling.penalty_repeat`, and
  `common/common.h` starts that member at `1.00f`. Each of the three is
  quoted from its file, and the row ends with a citation token: an answer
  that cites it is checked by `ceek tool check`, which refuses a token the
  record never issued.
- **Four like it**, from the second query: `--ctx-size` ("The default is
  4096", against `n_ctx = 0`), `--top-p` (0.9 against `0.95f`), `--min-p`
  (0.1 against `0.05f`) and `--diffusion-steps` (256 against `128`).
- **The rest**: 60 rows from the 17 queries. A row is where the rules found
  the two sides apart, not yet a fault. The audit of 29 November 2026 (ledger
  row 33) read every candidate against the code, at each place that sets the
  value, and those five stood. Among those that fell: `t_max_predict_ms`,
  documented 0 against -1, where both mean off; `--parallel`, which the server
  sets before it reads its options; `--header` and `--data`, options of
  `curl` in an example the rules took for llama.cpp's. They stay in the output
  so you can see what the rules also return.

When the code changed is in the other record: pull request 6127, "common :
disable repeat penalties by default", merged on 19 March 2024.
`questions.sh` prints it when your fetch reaches back that far.

### The issues and pull requests

**Fetch them** from GitHub's GraphQL API, which answers only with a token
(any token that can read public repositories; it is sent to api.github.com
and never printed or kept). The pages are kept as GitHub answered them.

```sh
GH_TOKEN=$(gh auth token) tutorial/llama/fetch.sh --since 2026-12-14   # what was opened since that day
GH_TOKEN=$(gh auth token) tutorial/llama/fetch.sh                      # or the whole record, oldest first
```

The week from 14 December 2026 was 9 requests and 25 seconds: 156 issues,
their 170 comments and 162 merged pull requests. The whole record is about
430 requests by the shipped recipe's count, and more for the long threads; it
was not fetched for this chapter. A stopped fetch goes on from its last whole
page. `fetch.sh` ends by counting what its pages hold, from GitHub's own
fields.

**Install** (the same script; it builds whichever records have a source):

```sh
tutorial/llama/install.sh            # the record llama-cpp-discussions and its graph
```

One document per issue, comment and merged pull request, and four relations
read from GitHub's own fields, not from anyone's prose: `fixes` (a pull
request and the issues GitHub records it closing), `touches` (the files it
changed), `authored` and `reported` (who opened each). The recipe is the
shipped `github-repository` recipe reading the saved pages. The graph of that
week held what `fetch.sh` had counted: 10 `fixes`, 1,109 `touches`, 162
`authored` and 156 `reported`.

**Ask.** `questions.sh` counts the documents with the door's `documents`
tool, then asks the graph the five shapes of question the film's 1,000 were
drawn in, of an issue, a file and a person you name (`--issue`, `--file`,
`--person`), or of ones it takes from your record:

```sh
tutorial/llama/questions.sh
```

- which merged pull requests fixed an issue, and the same for an issue with
  none (no rows, and the answer word is "not searched", not "searched, not
  found": no reader read these documents, so the engine does not call the
  absence judged);
- which issues were fixed by pull requests that changed a file;
- which files were changed by the pull requests that fixed an issue;
- who opened the pull requests that fixed the issues one person reported.

Each is one typed query, printed before its rows. The rows are records, with
no quotation: a relation here is a field of GitHub's, and ceek's own note
under each answer says it carries no citation token. The script asks for
names matched exactly; left to the default, an issue number your record does
not hold is read as a number one or two digits from it.

### The 1,000 questions

The film's count is ledger row 42, 30 November 2026. An auditor drew 1,000
questions over the whole record of that day (72,134 documents), 200 of each
of the five shapes, from a seed that was never shown. The key was GitHub's
own record: its closing links, changed files and authors. A session given
only the questions, the graph's grammar and a rule for reading them wrote one
typed query for each; a runner asked them twice with the network refused; a
grader sealed beforehand scored them 1,000 of 1,000, with no model request.
Claude Opus 5.5, searching the same documents, was given 100 of them and got
83.

This chapter does not rebuild that count. What it gives you is the graph,
from the same public source and the same fields, and the five shapes answered
on it. What is not in this repository:

- the 1,000 questions, their key, and the program that drew them;
- the program that wrote the queries, the runner and the grader;
- the 100 questions the model was given, and its answers.

They are in the audit's own folder on the computer that ran it, named in row
42 with their sha256. Because the seed was never shown, the same 1,000 cannot
be drawn again; they can only be read back from those files. And the record
has moved since: a fetch today holds issues and pull requests the 30 November
record did not, and open issues, which that record left out.

**What was checked, and how.** On 20 December 2026 every script of this
chapter ran as written, the fetch on one week. No embedding model was running
on that computer, so `install.sh` ran against a stand-in that gives every
text the same vector. What was checked is therefore the fetches, the
documents, both graphs and every answer above. Search by meaning over these
two records was not; nor was the whole record of issues and pull requests,
so `questions.sh` has not printed pull request 6127: its title and date
above were read from GitHub directly.

## 5. The Stanford Encyclopedia of Philosophy

Unlike chapters 1 and 2 this record is **read** by a chat model, claim by
claim: who holds, proposes or rejects which view, each claim pinned to its
sentence. The film's build read all 1,769 entries with DeepSeek V4.1 Flash
for $40.44 of hosted calls (its relay ledger), into 178,002 mapped claims
about 19,953 people. You can install that record, or build your own.

**Install the film's record.** The build is published as open layers on
Hugging Face, in the private repo `svrnmesh/sep-all` (979 MB): its documents,
chunks and vectors, the graph, and the graph's own search vectors, so the
install calls no model at all. Ask for access, then `hf auth login` (or set
`HF_TOKEN`). The models file's `[embed]` must be `qwen3-embedding-0.6b`, the
space the record was embedded in (install checks, before it fetches
anything), with its server up for the searches that follow.

```sh
tutorial/sep/install.sh       # the record sep-all: about 10 minutes
```

**The map and the answer.** `map.sh` writes the Chinese Room answer against
your record and checks it (below, "An answer, lit"), then the claims map with
that answer as its tour, and serves the map on your own computer
(`ceek claims-map serve`): open the address it prints. Up to 20 minutes and
6 GB of memory the first time; then it only serves.

```sh
tutorial/sep/map.sh           # http://127.0.0.1:8791/
```

- **The record**: 178,002 claims in 1,769 entries and 21 regions, each region
  named for the philosophers most its own ("Descartes · Leibniz ·
  Malebranche", "Aquinas · Augustine · Scotus", "Mencius · Zhuangzi ·
  Xunzi"), and 3,064 lines from a philosopher to one a claim of theirs
  rejects.
- **The answer**: nine sentences on the Chinese Room argument and its
  critics, each lighting the claims it cites; the checker finds no fault in
  them (each cited claim is held by the person its sentence names).

**The film's scenes** are drawn from that map and that check:
`demo/film/sep-data.sh ~/ceek-tutorial/sep/map ~/ceek-tutorial/sep/chinese-room.answer.json.check.json`,
then `demo/film/build.sh`. Your map places the same claims a little
differently from the film's (below), so the film keeps its own `data/sep.json`.

### Build it yourself

This needs a `[reader]` in the models file as well. Budget a day or two and
tens of dollars of hosted calls for all of it; a few entries are minutes.

**Prepare the source**: the public parquet mirror of the encyclopedia
(Hugging Face `AiresPucrs/stanford-encyclopedia-philosophy`, one row a
paragraph), and the encyclopedia's own table of contents for each entry's
title, which the parquet does not carry. `sep-prep` is a Rust program in
`tutorial/sep/prep/`.

```sh
curl -o contents.html https://plato.stanford.edu/contents.html
(cd tutorial/sep/prep && cargo build --release)
tutorial/sep/prep/target/release/sep-prep sep.parquet jsonl all.jsonl 10 --titles contents.html --all
```

Each line is one section of ten paragraphs, with its entry's title
(`entry_title`, "Spinoza, Baruch: physical theory") as the contents page
gives it. The title is the documents' metadata, not part of what the reader is
shown, so adding it to a record already read (`ceek refresh` with the titled
file) asks the model nothing: every window's question is the one it answered.

**Read and build** the record `sep-all` (resumable; run again to continue):

```sh
ceek install tutorial/sep/sep-all.recipe.toml --param source=all.jsonl --models models.toml
```

**The map.** `claims-map` writes the record's claims as a map of meaning, an
`index.html`, its `claims-map.json` and the claims' texts in `texts/`, from
the record alone: the claims from its atlas, each placed by its vector in the
record's own search index, grouped and labelled by the entry titles, the
entries gathered into regions named for the philosophers most their own, with
a line from a philosopher to each one a rejecting claim names as the one
opposed. Without `--out` it goes to the record's own enrichment folder, and
the door serves it at `/claims/sep-all/` beside the map and the explorer;
a folder of its own is served by `ceek claims-map serve <folder>`, or any
static web server (the page fetches its data).

```sh
ceek claims-map sep-all --out map --group entry_title --colour stance --text theory \
  --against stance=rejects,criticizes --title "This is philosophy." \
  --answer chinese-room.answer.json
```

The groups, regions, names, counts and lines are the same each time for the
same record; the places of the points are not, quite (the layout's neighbour
search draws from the system's entropy), so a map meant to stay put keeps its
`claims-map.json`.

**An answer, lit.** `--answer` takes an answer record, and the page plays it:
each sentence in turn, the claims it cites lit where they lie. The answer is
written by any agent that asks the record through ceek's tools (`ceek tool
ask`, or the MCP door) and cites what it returns; `ceek answer` records it
against the record's snapshot, and `ceek tool check` finds its faults (a
sentence citing a claim whose holder is not the one it names, say).
`tutorial/sep/tour/` holds the Chinese Room answer's sentences, each with the
holder and the opening words of the quote it cites, and the script that finds
those claims in a new build and writes the record.

```sh
tutorial/sep/tour/write-answer.sh tutorial/sep/tour/chinese-room.tsv \
  "What does the Chinese Room argue, and how did its critics answer it?" chinese-room.answer.json
```

**Publish it** as the film's build was, to a Hugging Face dataset repo of
your own (create it private first, `hf repos create <you>/sep-all
--repo-type dataset --private`, or `hf upload` makes it public):

```sh
ceek publish sep-all --out sep-all-published --no-snapshot --hf-repo <you>/sep-all --upload
```

It prints the `[prebuilt]` block to add to the recipe for installing, as
`tutorial/sep/sep-all.hub.recipe.toml` does, and reads the uploaded manifest
back to check it.
