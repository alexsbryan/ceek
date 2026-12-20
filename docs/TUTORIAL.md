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
| 3. The manual and the code (llama.cpp) | The manual and the code disagree; 1,000 questions | Being moved into this repository |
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
`pandoc` and `pdftotext` (poppler), chapter 2 also Rust's `cargo`. They keep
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
