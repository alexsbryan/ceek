# ceek

**ceek turns a pile of records into something you can question, and every
answer shows the exact sentences it rests on.**

<a href="docs/media/ceek-film.mp4"><img src="docs/media/ceek-film.gif" alt="The ceek film: four public records, questioned and answered with their sources" width="100%"></a>

[Watch it as video](docs/media/ceek-film.mp4) (2 minutes, full resolution),
or offline from [demo/film](demo/film/index.html).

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
  Two other settings have the same problem.
- **An internet standard's decade of email**, 34,778 documents: which
  decisions from one meeting were left to be confirmed by email, and when
  they were, answered with the quotes.
- **Congress**: 17,967 House stock trades beside the same members' 4,906
  floor speeches, each trade linked to its official filing.
- **San Francisco city hall**: 9 sources and 23,795 records, read every
  night.

## Try it

You need Rust (pinned in `rust-toolchain.toml`), `protoc`, the bzip2
development headers, and an OpenAI-compatible model server, such as
llama.cpp's `llama-server`, running an embedding model and a chat model. We
use Qwen3-Embedding-0.6B and Qwen4-35B-A3B.

```sh
git clone https://github.com/alexsbryan/ceek.git ceek
cd ceek
cargo build -p ceek-enrich
```

Say where your models are, in `~/.config/ceek-enrich/models.toml`. ceek
never picks a model for you; if one is missing, it says which.

```toml
[embed]
model = "qwen3-embedding-0.6b"
base_url = "http://127.0.0.1:8081"

[reader]
model = "qwen4-35b-a3b"
base_url = "http://127.0.0.1:8080"
```

Read the sample record, twenty short documents about one coin hoard (about
ten minutes with Qwen4-35B-A3B; a rerun picks up where it stopped), then
open the door, ceek's local endpoint for chat apps:

```sh
target/debug/ceek-enrich install wessex-hoard-doc
target/debug/ceek-enrich mcp --query-model qwen4-35b-a3b --query-base-url http://127.0.0.1:8080
```

In Open WebUI, or any app that speaks the OpenAI API, add
`http://127.0.0.1:8790/v1`, pick **ceek: wessex-hoard-doc**, and ask
"Which coins are made of gold?". Or from a terminal:

```sh
curl -s http://127.0.0.1:8790/v1/chat/completions -H 'content-type: application/json' \
  -d '{"model": "ceek/wessex-hoard-doc", "messages": [{"role": "user", "content": "Which coins are made of gold?"}]}'
```

To read your own documents, write a [recipe](docs/RECIPES.md): a short TOML
file that says where they are and how to split them.

## How it works

A model reads your documents once, a window at a time, into claims, each
pinned to the exact words it came from. ceek joins the claims into a graph
of records and relations. When you ask, a model turns your question into a
query; code runs it, so the same question on the same graph returns the
same rows, each with its quote. The door serves this to your chat app as
models or as MCP tools. [What is different](docs/WHAT_IS_DIFFERENT.md) sets
the design against a plain RAG stack.

## More

- [Connect a chat app](docs/CONNECT_A_CHAT_APP.md)
- [Recipes](docs/RECIPES.md): your own folders, mail and exports
- [Deep research](docs/DEEP_RESEARCH.md): open questions, with quotes checked
- [Typed records](docs/ENRICH.md): read a corpus against an ontology you write
- [The HTTP service](docs/SERVICE.md)
- [The evidence](docs/PROOFS.md): what has been measured, and how
- [All the docs](docs/README.md) · [Contributing](docs/CONTRIBUTING.md)

ceek is AGPL-3.0-or-later.
