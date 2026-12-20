# See your records

Once ceek has read a record (a folder of documents, a mailing list, a
dataset), you can look at it in your web browser as well as ask it
questions. ceek shows three pages, all on your own computer: nothing is
uploaded and no internet connection is needed. They are the same pictures
as in [the film](media/ceek-film.mp4), and they work for any record you
install, with nothing to set up for each one.

| Page | What it shows | Good for |
|---|---|---|
| **Explore** (`/explore`) | Your documents counted over time, by a field (an author, a company), and by the words they contain | Getting a feel for a record, finding who, when and how often, and showing that something is *not* there |
| **Map** (`/map`) | Every document placed on its conversation (an email thread, a meeting) through time | Records that are conversations, such as mail, chat and minutes |
| **Claims** (`/claims/<record>/`) | Every claim a model read from the record, placed by meaning | Records ceek has *read* with a model, such as the philosophy encyclopedia in the film |

## Open the pages

Start ceek's local server, which ceek calls the *door*. The door is the same
server a chat app connects to (see [Connect a chat app](CONNECT_A_CHAT_APP.md)):

```sh
ceek mcp
```

It prints the addresses of its pages. Leave it running, and open
**http://127.0.0.1:8790/explore** in your browser. The links at the top of
each page go between Map, Explore and Claims. If you have installed more
than one record, Explore lets you choose which one to look at.

To serve only one record, or to use another address, name them:
`ceek mcp --listen 127.0.0.1:28905 --corpus congress-119`.

Each tutorial chapter has a script that starts the door for you and prints
the addresses: `tutorial/quic/door.sh` (the mail record) and
`tutorial/congress/explore.sh` (Congress, with a link to each of the film's
pictures). See [the tutorial](TUTORIAL.md).

## Explore

![Explore on the Congress record: trades and floor speeches by week, one strip each, and the count of documents per member of Congress](media/explore-congress.png)

### What you see

- **The top line** says how many documents the record holds, how many
  fields each one has (fields are labels such as author, date or kind), and
  which field gives each document its date.
- **Three numbers** at the right: *In the record* (every document), *Kept by
  the filter* (the documents left after your conditions) and *Holding the
  words* (those that also contain what you typed).
- **Documents over time**: a bar for each day, week, month or year, chosen to
  fit the record's time span. If you pick a field in the first menu, each of
  its values gets a strip of its own, such as trades in one strip and
  speeches in the other. When you have typed words, the documents holding
  them are drawn in pink on top, with a pink mark under the axis wherever
  there is one, so even a single match among thousands shows.
- **By a field** (the panel on the right): how many documents each value of
  a field has, largest first, such as the members of Congress by number of
  documents. Tick *dates per value* to also see a row per value with a tick
  for each day it appears, so you can see when each one was active.
- **The squares**: when you have typed words, every document the filter
  keeps is drawn as a small square, oldest first, and the ones holding the
  words are lit. A grid with no lit squares is the answer "this was searched
  and is not there". (The squares appear when the filter keeps 4,000
  documents or fewer.)
- **Documents**: a list, newest first, each with the passage that matched.
  Click one to read it.

### What you can do

- **Type words** into the long box and press *Show*. A comma separates
  alternatives: `drug prices, Part D` finds documents with either. Matching
  is by whole words and ignores capitals, but spelling must be exact: `price`
  does not find `prices`. End a word with `*` to allow any ending: `price*`
  finds price, prices and priced. A phrase must appear exactly as typed.
- **Narrow by clicking.** Click a bar on the timeline to keep only that
  period, or a name in the right-hand panel to keep only that value. Each
  click adds a condition, shown as a small button under the search box; click
  its × to remove it.
- **Add a condition by hand**: pick a field, type a value (the box suggests
  the commonest ones) and press *Add condition*.
- **Read a document.** Click a row or a square. The document opens below with
  the passages that hold your words, a link to its original source when
  there is one, and *Its fields*: every label the document carries.
- **Share or save a view.** Everything you have chosen is kept in the page's
  address, so you can bookmark it or send it to someone. The link opens the
  same view for anyone running a door with the same record on their own
  computer.

### Example: showing an absence

![Explore on Buddy Carter's 419 floor speeches: none of them holds the words drug prices, Part D or Big Pharma, and every square in the grid is unlit](media/explore-absence.png)

In the film, Rep. Buddy Carter's floor speeches are searched for drug-price
words. The conditions keep his 419 speeches; the squares show all 419, and
none is lit. The page says *Searched, not found* and how many documents were
searched. A blank grid proves the search covered all 419 speeches, which an
empty result list on its own does not show.

### The calls behind the page

Every chart is one question put to the door's `documents` tool, the same tool
a chat app's model uses. Open *The calls behind this page* at the bottom of
the right-hand column to see them, and press *Copy* to take them. Each call
names the tool and its `arguments`; an agent, or you on the command line
with `ceek tool documents '<the arguments>'`, gets the same numbers from the
same arguments, so a chart can be checked or reproduced without the page.

## Map

`/map` places every document on its conversation, such as an email thread
or a meeting, with time running left to right. Busy periods swell. Vertical
lines are events, such as meetings. Type in *Find a subject or a person* to
light up their conversations, or press *Replay the archive* to watch the
record grow. When a chat app has checked an answer with ceek's `check` tool,
the conversations it cited are lit on the map. Chapter 1 of the tutorial
builds the film's map over ten years of an internet standards group's mail.

## Claims

![The claims map of the Stanford Encyclopedia of Philosophy: 178,002 claims placed by meaning, with regions named for the philosophers most their own](media/claims-map.png)

Some records are *read* by a model, which turns each passage into claims
such as "Searle rejects strong AI", each one quoting the sentence it came
from. The claims page shows every claim as a point, with similar claims near
each other, and names each region for the people most associated with it.
Zoom in to see more, type in *Find a name* to go to a person, and click a
point to read the claim and its quote.

This page needs one step first, because placing a large record's claims
takes a while (about 2 minutes and 5 GB of memory for the encyclopedia's
178,002 claims). The film's map was written with these options:

```sh
ceek claims-map sep-all --group entry_title --colour stance --text theory \
  --against stance=rejects,criticizes --title "This is philosophy."
```

Each option names a field of the record:

- `--group entry_title`: the points are grouped by encyclopedia entry.
- `--colour stance`: each claim is coloured by whether it holds, proposes or
  rejects a view, and the page gets a *Colour by stance* button.
- `--text theory`: the view each claim is about is shown as its words.
- `--against stance=rejects,criticizes`: red lines join each claim that
  rejects or criticizes someone to the person it names.
- `--title`: the page's heading.

Without options you get a plainer map of the same claims. The door then
shows it at `/claims/sep-all/`, and a *Claims* link appears on the other two
pages.
Chapter 5 of [the tutorial](TUTORIAL.md) adds an answer to tour through.

## What can look strange

- **No timeline.** The record has no dates, or none that ceek recognises as
  a date. Everything else still works. The encyclopedia is like this.
- **"N dated outside that span not drawn".** A few documents have dates far
  from the rest, often typing mistakes in the source (the Congress data has
  a trade dated 3031). The timeline and the list leave them out so the rest
  stays readable, and say how many; they still count in the numbers at the
  top.
- **Fewer documents than you expected.** Look at the conditions under the
  search box. Explore starts with one already set on mail records that hold
  quoted copies of other messages, so that each message is counted once;
  remove it with its × to count the copies too.
- **No squares.** The squares appear only after you type words, and only
  when the filter keeps 4,000 documents or fewer. Add a condition to bring
  the number down.
- **A word you know is there is not found.** The spelling must match exactly;
  try a `*` ending or another spelling as an alternative after a comma. The
  search does not look for words with the same meaning; asking a question in
  a chat app connected to the door does.
- **"This door serves no record yet".** Install a record first (the
  [README](../README.md) starts with a sample), then reload the page.
- **The claims page says there is no map.** Run `ceek claims-map <record>`
  once, as above.
- **The page does not load.** Check that `ceek mcp` is still running, and
  that the address and port match what it printed.
