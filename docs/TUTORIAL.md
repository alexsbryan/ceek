# Rebuild the film

The [film](media/ceek-film.mp4) shows ceek on four public records. This
tutorial rebuilds each one on your own computer, from the public source,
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
| 2. What Congress says and trades | A speech next to the trades; what isn't there | Being moved into this repository |
| 3. The manual and the code (llama.cpp) | The manual and the code disagree; 1,000 questions | Being moved into this repository |
| 4. City hall | Every night, a city's decisions in one place | Its own project, built on ceek: [cityhall](https://github.com/alexsbryan/cityhall) |

## Before you start

Run `ceek` with no arguments and follow it until its first step, the
models, says done. This chapter needs only an embedding model (the models
file's `[embed]`): the records are searched, not read by a model. The
answers come from the chat app you connect, with its own model.

The scripts need `bash`, `rsync`, `jq`, `curl`, `perl`, `pandoc` and
`pdftotext` (poppler). They keep everything under `~/ceek-tutorial`
(`CEEK_TUTORIAL` moves it) in a data root of its own, so nothing mixes with
records you already have. `CEEK` names the program if `ceek` is not on your
PATH.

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
