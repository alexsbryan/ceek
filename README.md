# ceek

**ceek turns a pile of records into something you can question, and every
answer shows the exact sentences it rests on.**

<a href="docs/media/ceek-film.mp4"><img src="docs/media/ceek-film.gif" alt="The ceek film: five public records, questioned and answered with their sources" width="100%"></a>

[Watch it as video](docs/media/ceek-film.mp4) (2 minutes, full resolution),
or offline from [demo/film](demo/film/index.html). To rebuild what it shows on
your own computer, follow [the tutorial](docs/TUTORIAL.md).

## What it does that a chatbot over your files doesn't

- **Answers you can check.** Each row of an answer quotes the sentence it
  came from and reopens in its source. Code runs the query and checks the
  quotes; the model's prose is never the answer.
- **It says what isn't there.** When your records don't say something, the
  answer is "searched, not found", not a guess.
- **It keeps up.** New and changed files are read again, the old claims are
  kept as history, and the questions you kept are asked again, so you see
  which answers changed.
- **It's yours.** It runs on your computer with the models you choose. No
  accounts, no hosted backend.

## What it has done, on public records

- **llama.cpp**, 72,134 issues, comments and changes: 1,000 of 1,000
  questions right against a hidden answer key, with no model needed to
  answer them. Claude Opus alone, searching the same files: 83 of 100.
- **The manual against the code**: llama.cpp's README says the repeat
  penalty defaults to 1.1; the code turned it off (1.0) on 19 March 2024.
  Four other settings have the same problem.
- **An internet standard's decade of email**, 34,778 documents: which
  decisions from one meeting were left to be confirmed by email, and when
  they were, answered with the quotes.
- **Congress**: 17,967 House stock trades beside the same members' 4,906
  floor speeches, each trade linked to its official filing.
- **San Francisco city hall**: 9 sources and 23,795 records on one page
  (14 November 2026), built by [cityhall](https://github.com/alexsbryan/cityhall).

[The tutorial](docs/TUTORIAL.md) rebuilds these from their public sources
and says, chapter by chapter, what you can check yourself. The manual
against the code rebuilds to the same graph, byte for byte. The
1,000-question test does not yet: its questions, answer key and grader are
on the computer that ran it, not in this repository.

## Try it

Download ceek for your computer from
[Releases](https://github.com/alexsbryan/ceek/releases): Linux (x86-64),
macOS (Apple silicon) or Windows (x86-64). Unpack it and run it with no
arguments:

```sh
./ceek
```

You can see a real answer before you choose any model. With no models file,
the first thing it prints is two commands to paste: `ceek install
wessex-hoard-read` installs a sample that ships inside the program already
read (twenty short documents about one coin hoard, read on 2026-12-20 by
`qwen/qwen4-35b-a3b`, not by a model of yours), and the second asks it which
coins are made of gold, written as a typed query. The answer is the record's
two gold coins, each with the sentence it rests on and a citation token,
with no model called; the install says what stays out of reach until you
name models: a question in plain words, and a search by meaning.

It looks at your machine and prints the next step as a command to copy:
which models it needs and whether they answer, a first record to read (the
sample is twenty short documents about one coin hoard), and a first
question. Run it again after each step.

ceek works with models you run or name: any server that speaks the OpenAI
API, such as llama.cpp's `llama-server`, LM Studio, vLLM or a hosted
service. It never picks one for you. We use Qwen3-Embedding-0.6B and
Qwen4-35B-A3B on `llama-server`.

Until your models file names them, that first step also asks this machine
what is already answering, at the usual ports of `llama-server`, Ollama,
LM Studio and vLLM, and prints each server's address and the models it
lists, for you to copy into the file. It only looks: it writes no file,
chooses no model, and asks nothing beyond `127.0.0.1`. A server on another
port or another machine is written in the file the same way.

A hosted service takes two more lines under each section of the models file
that names it: the environment variable holding your key, and your consent
for text to leave this computer. Without the consent line ceek sends that
server nothing, and says which line to add.

```toml
[reader]
model = "<a model the service lists>"
base_url = "https://openrouter.ai/api"
api_key_env = "OPENROUTER_API_KEY"   # the key itself is never written here
consent = "personal"                 # your documents' text may go to this server
```

The reader is sent your documents, `[embed]` every passage, and `[query]`
your questions. Deep research's model stays on this computer. On 2026-12-20
the sample was installed and asked through OpenRouter, embedded by
`baai/bge-m3` and read and queried by `qwen/qwen4-35b-a3b`, the open model
we run ourselves: 102 seconds to install, 2 to answer, one US cent. Any
other hosted service is untried until you try it.

**Your own files**: `ceek add <folder>` looks at a folder of your files
(notes, PDF, Word, PowerPoint, Excel, web pages, mail, code, and sound and
video, heard by a speech-to-text model you name), says what it found and what
it will not read, writes the [recipe](docs/RECIPES.md) for it and prints the
install command. `ceek add <web address>` does the same for a video or a
recording on the web, such as a YouTube page, fetched with yt-dlp
([Sound and video](docs/RECIPES.md#sound-and-video)). The record
can then be searched, read and asked: `ceek ask` answers from the passages it
finds, each quote checked against its file. Answers from a graph need
[typed records](docs/ENRICH.md), which you declare.

**From a script or an agent**, everything is a command with plain or JSON
output:

```sh
ceek guide --json                                    # where things stand, as data
ceek install wessex-hoard-doc                        # read the sample
ceek ask wessex-hoard-doc "Which coins are made of gold?" --json
ceek tool documents '{"corpus":"wessex-hoard-doc","text_any":["gold"]}' --json   # any door tool, no model
```

**In your browser**, `ceek mcp` also serves pages to look at a record:
open `http://127.0.0.1:8790/explore` to see its documents counted over time,
by author or any other field, and by the words they hold, and click through
to read them. It works for any record, offline: [See your records](docs/EXPLORE.md).

**From a chat app**, `ceek mcp` serves every record over MCP and the
OpenAI API: [Connect a chat app](docs/CONNECT_A_CHAT_APP.md). With a research model,
and a web search service you name (SearXNG, Brave, Tavily or DuckDuckGo), it also
runs deep research over a record or the web. To read a source that is not
a folder of files (mail, an export, an API), write a
[recipe](docs/RECIPES.md): a short TOML file that says where it is.

To build from source: Rust (pinned in `rust-toolchain.toml`) and `protoc`,
then `cargo build --release -p ceek`: one binary, `ceek`. In development
the two systems build apart: `ceek-enrich` (the engine) and `dr` (deep
research).

## How it works

A model reads your documents once, a window at a time, into claims, each
pinned to the exact words it came from. ceek joins the claims into a graph
of records and relations. When you ask, a model turns your question into a
query; code runs it, so the same question on the same graph returns the
same rows, each with its quote. The door serves this to your chat app as
models or as MCP tools. [What is different](docs/WHAT_IS_DIFFERENT.md) sets
the design against a plain RAG stack.

## More

- [See your records](docs/EXPLORE.md): the explorer, the map and the claims map
- [Connect a chat app](docs/CONNECT_A_CHAT_APP.md)
- [Recipes](docs/RECIPES.md): your own folders, mail and exports
- [Deep research](docs/DEEP_RESEARCH.md): open questions, with quotes checked
- [Typed records](docs/ENRICH.md): read a corpus against an ontology you write
- [The HTTP service](docs/SERVICE.md)
- [The evidence](docs/PROOFS.md): what has been measured, and how
- [All the docs](docs/README.md) · [Contributing](docs/CONTRIBUTING.md)

ceek is AGPL-3.0-or-later.
