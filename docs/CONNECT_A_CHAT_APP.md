# Connect a chat app to ceek

ceek's door is `ceek mcp`. It serves the records installed on this machine to any chat app that
speaks MCP (tools) or the OpenAI wire (models), and nothing is installed into the app. What it is and why:
`docs/UI_LAYER_SPEC.md`.

With no chat app, or from a script or an agent that runs commands, `ceek ask` asks the same `ask`
from the shell: `ceek ask <record> "<question>"` prints the receipt a chat app would show, and
`--json` the structured result. The query model is `--query-model` and `--query-base-url`, else `[query]`
in the models file (`ceek guide` says where that is and whether its server answers); `--query
'<typed query JSON>'` needs no model.

## Start the door

```sh
ceek mcp                                         # every installed record, on http://127.0.0.1:8790
ceek mcp --corpus my-record                      # only these records (repeat, or comma-separate)
ceek mcp --query-model <model> --query-base-url <url>
                                                # let the engine write queries itself, with that model
```

```sh
ceek mcp --research-model <model> --research-base-url <url>
                                                # also offer `research`, run by the deep-research system
```

`--research-model` turns on `research` (below). The release `ceek` carries the deep-research system and runs it as
`ceek dr` in its own process; a development `ceek-enrich` needs the `dr` binary beside it (or `CEEK_DR_BIN`),
and a model service on this machine: the deep-research judge runs here, so a service at any other address is
refused by the run. The run also embeds its searches with the record's own embedding model; when the chat service
does not serve it (a llama-server started without `--embeddings`), name the one that does with
`--research-embed-base-url <url>`. Without it the run degrades by name to keyword search.

`--query-model` is needed for the OpenAI face, and for any chat model that cannot write a typed query from
`grammar` itself. A model on another machine is refused unless `--query-consent` names the custody you accept
for what leaves, or its `[query]` section in the config file says `consent = "personal"`. A hosted service's key
is named there too, as `api_key_env`, the variable holding it.

**The config file** (`ceek guide` says where it is) holds the same, so the door needs no flags; a flag
outranks its section:

```toml
[query]                     # writes the typed query (the OpenAI face, `ask`)
model = "<chat model>"
base_url = "http://127.0.0.1:8080"
# api_key_env = "OPENROUTER_API_KEY"  # a hosted service: the variable holding its key
# consent = "personal"                # a server off this machine: your questions may go to it

[research]                  # the deep-research model (on this machine)
model = "<chat model>"
base_url = "http://127.0.0.1:8080"
# embed_base_url = "..."    # what its searches embed with; else [embed]'s base_url
# source = "web"            # search the web by default, not the record

[search]                    # the web search service a web run uses
provider = "searxng"        # or duckduckgo (no key), brave, tavily
base_url = "http://127.0.0.1:8888"   # searxng: your instance, with `json` in its search.formats
# api_key_env = "BRAVE_API_KEY"      # brave, tavily: the variable holding the key (or api_key = "...")
```

A `[research]` the door cannot use (no `dr`, a `[search]` that does not check) is named when the door starts and
the door serves without research; the same given as flags stops it. A web run's search queries, formed from the
question, go to the `[search]` service: the run carries a personal consent grant for them, recorded in its
manifest, and only a web run does.

## Two ways in

**As models (OpenAI): the default.** Start here. Add `http://127.0.0.1:8790/v1` as an OpenAI-compatible
connection. Each record appears as the model `ceek/<record>`; pick it and ask. Every message is a question to
that record, answered by the engine from the graph: the engine writes the query with its `--query-model`, and
no model writes the reply, which is the receipt itself (the answer word, each row with its quote and token,
what was searched, the link). So there is nothing to switch on, and nothing can answer from a model's memory:
there is no model in the reply to remember anything. A follow-up is read with the earlier questions of the
chat; reply **more** to see the rows a reply did not show.

A door with a research model also serves `ceek/<record>/research` ("ceek research: <record>"): a message there
starts a deep-research run over the record, the reply streams what the run is doing while it works (minutes),
then the report, research grade (below). With a `[search]` service there is also
`ceek/<record>/research-web`, whose run searches the web instead. A chat app that does not stream waits for the
report, and may give up first: turn streaming on.

- Open WebUI (0.12.5): Admin → Settings → Connections → OpenAI API, add `http://127.0.0.1:8790/v1` (no key on
  this machine). The records appear in the model menu as "ceek: <record>". Checked on 2026-12-06 in its
  chat page: a new chat with `ceek/wessex-hoard-doc`, nothing switched on, answered "Which coins are made of
  gold?" with the two coins, their quoted words and tokens, and the receipt link.

**As tools (MCP).** Add `http://127.0.0.1:8790/mcp` as an MCP tool server. The chat model then calls `corpora`,
`grammar`, `ask`, `check`, `changed`, `documents` and `read` itself, writes the prose, and cites what it says. With a
research model it can also call `research` for an open question no typed query can express. Use it when you want
your own model to talk the answer over; it is only as faithful as that model, which may also answer from its
memory when the tools are not on.

- Open WebUI (0.12.5): Admin → Settings → External Tools, type MCP, ID `ceek`. Its tools are off in every chat
  unless something turns them on: the chat's Integrations menu (the icon left of the model name) → Tools → the
  server, or a **model preset** with the server among its tools. Make the preset once, in Workspace → Models →
  New model: base model your chat model, Tools: tick the server, and a system prompt such as "Every question
  here is about the record <record>. Answer only from the evidence engine's tools; never from your own memory;
  if the tools are not available, say so and stop." Or through its API (the tool id is `server:mcp:` and the
  connection's ID), with an API key from Settings → Account (an admin may first have to allow API keys); we
  ran it with a sign-in token, which works the same:

  ```sh
  curl http://localhost:8080/api/v1/models/create -H "authorization: Bearer $OPENWEBUI_KEY" \
    -H 'content-type: application/json' -d '{
      "id": "evidence-my-record", "name": "Evidence: my-record (tools)", "base_model_id": "<your chat model>",
      "meta": {"toolIds": ["server:mcp:ceek"]},
      "params": {"system": "Every question here is about the record my-record. Answer only from the evidence engine'"'"'s tools; never from your own memory; if the tools are not available, say so and stop."}}'
  ```

  What holds and what does not, checked on 2026-12-06 in its chat page with Qwen4-35B-A3B: picking the preset
  in the model menu turns the tools on (a wrench with 1 appears beside the +), and so does **New Chat** in the
  sidebar when the preset is your default model; the chat then answered from the record with its tokens. The
  first chat on a page just loaded or reloaded, or opened by a `?models=` link, does **not** get the preset's
  tools, even with the preset selected: Open WebUI applies a model's tools only when the model is chosen or a
  new chat is started in a page already open. Nor does picking another preset in that same page afterwards:
  Open WebUI takes the tools the first chat missed for ones you turned off. In those chats the preset's system
  prompt made the model say the tools were not available instead of answering. Look for the wrench before you ask. Without a preset the
  model has no door, and with Open WebUI's own tools on it may answer from an earlier chat: seen on
  2026-12-06, a plain Qwen4 chat found the answer in a previous conversation and repeated it.

## Keeping a question

Ask the chat model to keep a question ("keep this", "follow this"): it calls `ask` with `keep: true`, and the
answer's text says "Kept". The engine stores the question, the query it was answered with and the answer under
`<data root>/kept/<record>/`, and runs the query again at the end of every `ceek update`, `reindex` and
`refresh` of that record (after the update has read the graph again from the changed documents), and of
`install`, `resolve` and `build`, which read its graph again. Nothing runs in the background, and no model is
asked by the kept question: the stored query is run as it is. From a shell:

```sh
ceek keep my-record --question "What is the timeout?" --query '{"target_type":"timeout_setting"}'
ceek kept changed my-record                  # the saved answers that changed, before and now
ceek kept seen my-record                     # mark them seen
```

When a saved answer changes, `corpora` says how many ("1 of your saved answers changed"), so does every answer
from that record, and `changed` with only the record shows each one: the answer word before and now, the rows
added and removed with their quoted words, document and revision, and the rows whose cited words changed. They
stay listed until they are marked seen: the model passes `mark_seen: true` once it has shown them to you, or you
run `kept seen`. An update reads the graph again before it runs the saved questions: for a record the document
reader reads, only the windows whose words changed are read again, with the reader from the same flags or
models file as `install` (`--reader-model` and `--reader-base-url`, or `--models <file>`). Given no reader, the
update still updates the documents, says the graph is behind and names the command that brings it current;
until then a saved answer rests on the old words, marked as not the current source, and `changed` says the
graph is behind. The
`ceek/<record>` route cannot keep a question yet; the tools route and the shell can.

## Saying who is who

The documents cannot always say whether two of a record's people are one: a person's work and personal
addresses, each named by its own header ("Causholli, Monika", "Monika Causholli"). An answer that names
such a person says so ("'Monika Causholli' names 2 person records with the same name in another order ...
no record is picked") rather than picking one. The one who knows can rule it, and the engine keeps the
ruling apart from the documents in `<data root>/rulings/<record>/identity.jsonl`, one JSON line a ruling:

```json
{"id":"rul-0001","v":1,"type":"person","verdict":"same","records":["monika@work.example","mc@home.example"],
 "by":"owner","at":"2026-12-09T22:00:00Z","shown":"","supersedes":null,"why":""}
```

`records` are the type's identity values (here email addresses, case aside), never record ids, so a ruling
outlives a rebuild. `same` makes them one record at the next `resolve` (named by its most frequent display
name, holding the others as names, and carrying `ruled_by`); every answer that rests on it says "one person by
the owner's ruling rul-0001". `different` joins nothing and is kept on both records (`ruled_different`);
`unsure` applies nothing. `name` gives one record the names the owner calls it by, which no header pairs with its
address (`{"verdict":"name","records":["nielsenj@x.example"],"names":["Jim Nielsen","Jim"]}`): the record holds
them as names and carries the ruling in `ruled_by`. The file is append-only: to change a ruling, add a line that names it in
`supersedes`. A ruling naming a value no document carries applies nothing and is counted in `resolve`'s report;
a line that does not read refuses the whole file, named, and `resolve` stops on it. No file: nothing changes.
Rulings apply to types keyed by one identity value.

Two more things `resolve` settles about mail people without asking anyone. A statement read in its message's own
voice is said by the message's sender: the address or display name of a one-mailbox `From`, or, for a message
embedded in another whose header gives only a name ("From: Davis, Pete"), the one person record carrying exactly
that name (none, or several, attribute nothing). And a statement read twice, once in its own message and once in
a later message's embedded copy of it (a reply's quoted original, a forward), is one claim: same kind, same
speaker, same words, and the two documents dated to the same minute with at least one embedded. The claim from
the stored message is kept and lists the copy in `also_read_in`; two stored messages saying the same thing stay
two claims. `resolve` reports how many it folded.

## A chat app in a container

The door answers processes on this machine. A container on podman's default network is not one, so give the
door a token and listen where the container can reach it:

```sh
ceek mcp --listen 0.0.0.0:8790 --token-file ~/.config/ceek/door.token
```

The file is made, owner-only, if it does not exist. In the chat app, use `http://host.containers.internal:8790`
with Bearer auth and the file's contents as the key. Anything that can reach that address and holds the token
can use the door.

## Reading what comes back

- **The answer word** says what kind of answer it is: stated, derived, searched and not found, or not searched.
  "Searched, not found" means the record was read for it and does not say it; when the engine cannot vouch for
  that (a name no record carries, a condition the query could not express, an empty answer its own "not"
  conditions or its pick of one listed value caused), the answer is "not searched" and says why.
- **Asked as** is the query in plain words. Read it beside the question: a condition missing from it, or one
  the question did not hold, means the answer is to a different question. A model writing its own query lists
  what it could not express in the query's `not_expressed`, and gives each "not" condition (`negate`) the
  question's own words that ask for it in `asked_by` ("not", "without", "other than"). Send the `question`
  with the `query`: the engine then refuses (`query_invalid`) a "not" condition whose words are missing or are
  not in the question, naming it. Without a `question` it cannot check, and the answer's notes say so.
  When the engine writes the query itself and its retry still excludes what the question does not ask for, it
  runs the query without those conditions and **asked as** ends "dropped: ..., which the question does not
  ask for".
- **Tokens** (`[cite:...]`) are what `check` reopens. An answer whose rows carry none says so in its own text
  ("do not present it as checked"): its graph was built before claims were pinned to their words, or the record
  keeps no documents here. `corpora` says the same per record (`checkable`).
- **The receipt.** Each answer carries a link, `http://127.0.0.1:8790/receipt/<id>`, to its receipt page: the
  answer word, each row with its words and token, and what was searched. Each receipt is a file,
  `<data root>/receipts/<id>.json` (the data root is `~/.svrnmesh` unless `SOVEREIGN_DATA_DIR` says otherwise),
  kept until you delete it, so a link still opens after the door is restarted. Delete a file and its link
  answers that it is not kept. A chat app that renders MCP Apps shows the receipt inline instead; Open WebUI
  0.12.5 does not, so the answer's text carries a short receipt too (the word, each row with its quote and
  token, what was searched, the link), which a `ceek/<record>` reply shows as is and a tool-calling model is
  asked to show as is. A door over stdio has no page to link, so it names the receipt's file
  (`receipt_file`) instead; the receipt is kept all the same.
- **Checked answers on the map.** The door's `/map` page lights the threads and meetings each `check`ed answer
  cites, read from the receipts. After `update`, `reindex` or `refresh`, an answer that cites a document the
  record no longer holds as it was (its text changed, so its key did) is flagged: the verb names it, and its
  matter is drawn red on the map until the answer is checked again.
- **Long answers** are fitted to what the reader can hold: the `ask` call's `budget` (tokens), else
  `--result-budget` (default 4000), else for a turn the request's `max_tokens`. Coverage detail gives way first,
  then the passages about each record, then rows; the rest is counted and the answer says where the next page
  starts (`rows_from`).
- **Research** is a different grade of answer: the deep-research system's report, not one of the answer words.
  A run takes minutes, so the first `research` call (with `corpus` and `question`) starts it and returns a
  `task`; call `research` with that `task` until the result comes back (while it runs, the reply says how long
  and what it is doing). Only the report's quotes are checked: each is aligned against the record's own text,
  an aligned quote carries a `[cite:...]` token when a pinned claim of the graph stands at that place (the same
  token `check` reopens), and a quote the record does not hold is marked UNALIGNED. The report's other sentences
  are the model's. `source: "web"` searches the web through the door's `[search]` service instead of the
  record. The same run from a terminal: `ceek research <record> --question "..."` (the model from
  `[research]`, or `--model` and `--base-url`; `--source web` for the web).
- **Gathering** (`documents`, `read`) reaches the record's own documents with no model in the way: filters on
  their fields (`where`), exact whole-word matches in their text (`text_any`, `text_all`, `text_none`, and
  `text_groups` for any of these AND any of those; a trailing `*` matches any ending), counts, groups, a `join`
  of two filters on a shared field (a member's speeches beside the same member's trades), and the passages
  around each match. Each result says what it searched. Each passage carries a token,
  `[cite:<record>:text:<text sha256>:<start>-<end>]`, and `check` reopens it and holds each phrase the citing
  sentence puts in double quotes against it (VERIFY_SPEC.md, "Passages").
- **A record asked for by itself** ("which philosophers does it discuss?") cites the passages about it: the
  claims whose subject it is, each with its token, marked `mention`.
- **Names.** A name that matches no record exactly is read as the one record every word of it is in
  ("Beonna" as "Beonna of East Anglia"), or the one within a letter or two of it, and the answer says so in its
  notes. A name several records could be is not guessed: the notes name them. `--name-match exact` turns this
  off.
