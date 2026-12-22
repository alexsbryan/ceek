# Recipes

A recipe is one TOML file that tells the corpus engine how to turn a data
source into a searchable corpus. You don't write code. You pick an
acquirer, an extractor and a chunker from a fixed menu and point them at
your data.

```
acquire → extract → filter → chunk → embed → index → (optional) enrich
```

## A folder of your own files

For a folder on disk you do not write the recipe: `ceek add` writes it.

```sh
ceek add ~/notes        # looks, reports, writes <data root>/recipes/notes/recipe.toml
ceek install notes      # reads the folder into a record
ceek tool documents '{"corpus":"notes","text_any":["budget"]}'   # search it, each passage quoted, no model
```

`add` looks through the folder and the folders inside it and says what it
found: the files it will read, counted by kind with their size, and every
file it will not read, each with the reason (a kind with no reader, no
extension, empty, not UTF-8 text, protected with a password, could not be
opened). It writes the recipe
where `install <recipe.toml>` copies one, and prints where it is, every
choice in it and the install command. The recipe is an ordinary file; open
it and change anything.

```toml
[corpus]
id = "notes"                 # from the folder's name; --id <id> picks another
name = "notes"
description = "The files in /home/you/notes and the folders inside it."
custody = "personal"         # your own files
mesh_sharing = false         # not offered to peers

[acquire]
type = "local_file"
path = "/home/you/notes"     # read where it is; nothing is copied

[extract]
type = "files"               # each file by its kind

[chunk]
type = "paragraph"
max_chars = 2000
overlap_chars = 200

[index]
fts = true
vector = true
```

`[extract] type = "files"` reads each file by its extension:

| Files | Read as |
|---|---|
| `.md`, `.markdown` | a part per heading |
| `.txt`, `.text` | the text whole |
| `.pdf` | its text, with its pages located; a scan has none |
| `.docx` | the text in order: headings, clause numbers as Word shows them, tables a row a line, then notes, comments, and page headers and footers. A tracked change is read as accepted |
| `.pptx` | a page a slide, in the order shown, with speaker notes |
| `.xlsx`, `.xlsm` | a part per sheet, a line per row, each cell with its column's name when the sheet has a row of names; dates and percentages as shown |
| `.csv`, `.tsv` | a line per row, the same way |
| `.html`, `.htm`, `.xhtml` | the page's text without its menus and scripts, tables a row a line |
| `.eml`, `.mbox` | a document per message, and one per message quoted inside it; attachments are listed, not read |
| source code, settings and plain text (`.py`, `.go`, `.rst`, `.yaml`, `.json` and others), and any other file that holds plain text (`Makefile`, `LICENSE`, `notes.old`) | the text whole |
| sound and video (`.mp3`, `.m4a`, `.wav`, `.flac`, `.ogg`, `.opus`, `.mp4`, `.mkv`, `.webm`, `.mov`, `.avi` and others) | what is said in it, heard by the speech-to-text model under `[transcribe]` (below), a paragraph a stretch of speech, each starting with its time (`[12:34]`), and speakers numbered when the model tells them apart. First comes what the file says of itself: its title, artist and date tags, or for a recording `add` fetched, the page's title, channel, date, address, description and chapters |

Not read: `.doc`, `.xls` and `.ppt` (the formats before 2007), `.odt`, `.rtf`,
pictures, hidden files (`.env`), private keys, and any other file that is not
plain text. A web page or CSV that is not Unicode is read in the encoding it
names, else as Windows-1252, and its record says which.

Each document is named by its file's path in the folder (`2024/letter.txt`),
so two files of one name in different folders are two documents; a mailbox's
messages are named under it (`mail.mbox#<message id>`). A folder whose name
starts with a dot (`.git`) or that a program fills (`node_modules`, build
output, a Python environment) is not opened, and a symbolic link is not
followed. Whatever is not read is counted by reason when the install ends:

```text
[notes] the extractor skipped 3 record(s): 1 .jpg file(s), a kind `files` does not read; 1 empty file(s); 1 hidden folder(s) (name starts with a dot), not opened
```

What `add` leaves out, and says it has:

- **No license.** None is known, so none is written. `validate` notes its
  absence; it matters only if you publish the record.
- **No typed records.** The record can be searched and read, with quotes
  (`ceek tool documents`, the [explorer](EXPLORE.md)), and `ceek ask` answers
  from the passages it finds: the model under `[query]` names what to search
  for and reads what is found, and a sentence whose quoted words are not in
  the file it names is taken out of the answer. That the words mean what the
  sentence says is the model's reading, and "not found" means by the searches
  it lists. For answers from a graph, which counts what it searched, declare
  what to read for: [Typed records](ENRICH.md).

### Sound and video

A sound or video file is heard at install, not by `add`. ffmpeg takes the
sound out of it and the model under `[transcribe]` in the models file hears
it ten minutes at a time (a word spoken across a cut can be lost); any server
that answers OpenAI's `POST /v1/audio/transcriptions` will do, such as
NVIDIA's nemo-speech (Parakeet, which also tells speakers apart) or
whisper.cpp's server behind a wrapper:

```toml
[transcribe]
model = "parakeet-tdt-0.6b-v3.oss-align.q8_0"
base_url = "http://127.0.0.1:8102"
```

What a file was heard to say is kept under the data root (`heard/`, by the
file's sha256 and the model's name), so reading the folder again does not
hear it twice. A file whose bytes are unchanged is not heard again when
`[transcribe]` names another model: `ceek refresh <record>` reads every file
afresh. With no `[transcribe]`, no ffmpeg, or a server that does not answer,
the install lists the file as failed with the reason, and reads the rest.

`ceek add <web address>` takes a video or a recording on the web in place of
a folder (a YouTube page, a podcast episode, a playlist: whatever
[yt-dlp](https://github.com/yt-dlp/yt-dlp) can fetch, which must be
installed). It fetches the sound, not the pictures, into a folder of its own
under the data root (`fetched/<id>`, the id from the page's title unless
`--id` gives one), keeps yt-dlp's account of each page in that folder's
hidden `.about` folder, and writes the recipe for the folder. A page with a
video that is also in a playlist fetches the video alone.

```sh
ceek add https://www.youtube.com/watch?v=<id>
ceek install <the id it prints>
ceek ask <the id> "Summarize this video."
```

`add` refuses, and writes nothing, when the folder is not there or holds
nothing it can read, and when a recipe of that id exists: it names the one
there and what it reads, and gives the two ways on, `--id <another-id>` for
a record of its own, or `ceek update <recipe.toml>` to bring the installed
record up to the folder as it is now (new and changed files are read, the
old kept as history). `reindex` takes a record of a `jsonl` source and
refuses a `files` one by name.

## A small one

```toml
[corpus]
id = "wikipedia"
name = "Wikipedia"
license = "CC BY-SA 4.0"          # the license of the source data

[acquire]
type = "bulk_download"
url = "https://dumps.wikimedia.org/enwiki/latest/enwiki-latest-pages-articles.xml.bz2"
resume = true

[extract]
type = "mediawiki_xml"
namespace_filter = [0]
skip_redirects = true
decompress = "bzip2"

[chunk]
type = "paragraph"
max_chars = 2048
overlap_chars = 256
```

## Make your own

Start from the annotated template, not a blank file:

```sh
cp crates/corpus-engine-recipes/_templates/annotated/recipe.toml my-corpus.toml
# edit my-corpus.toml, then install it
ceek install my-corpus.toml --embed-model qwen3-embedding-0.6b
```

`ceek install` reads the `[corpus] id`, copies the recipe into your
data root, and installs that id. Every option is in
`crates/corpus-engine-recipes/SCHEMA.md`. The authored walkthrough is
`crates/corpus-engine-recipes/GETTING_STARTED.md`.

## Custody, filters and parameters

Three keys decided by the operator on 2026-11-07 (`docs/OPEN_LAYERS.md`
§10.1):

```toml
[corpus]
license = "CC0-1.0"
custody = "public-web"     # public-web | peer | personal; absent stays unknown

[filter_mode]
mode = "all"               # every filter must keep a document

[[filter]]
type = "field"
field = "court_full_name"  # a metadata field; omit it to test the text
equals = "Supreme Court of the United States"

[[filter]]
type = "field"
field = "citations"        # a list passes when any element does
list_file = "~/data/scdb-uscite.txt"   # one value per line
# also: one_of = ["a", "b"], min_chars = 1000
```

`publish` releases a document only when its custody is released by the grant
floor; with no `custody` and none in the record, nothing is released. It also
refuses a recipe with `mesh_sharing = false`. The install prints what each
filter dropped, and what the extractor skipped and why.

A recipe's `[parameters]` are given at install:

```sh
ceek install scotus-opinions.toml --embed-model qwen3-embedding-0.6b \
  --param start_date=2026-06-01 --param-env api_token=COURT_LISTENER_KEY
```

`--param-env` reads the value from the environment variable, so it is never in
your shell history or the process list, and the install never prints or
writes it. `ceek validate` takes the same flags, and refuses what
`install` would refuse, by install's own checks.

## Templates, list columns and zip members

Three more keys, decided by the operator on 2026-11-07 (`docs/OPEN_LAYERS.md`
§10.1):

```toml
[acquire]
type = "local_file"
path = "~/data/finer139.zip"
member = "test.jsonl"      # one member of a zip of several; by path or unique file name

[extract]
type = "jsonl"
content_template = "{tokens}"   # a list of strings joins by one space
```

```toml
[extract]
type = "parquet"
explode = "opinions"            # one document per element of a list of structs
content_column = "opinion_text" # an element field, or a column
label_column = "case_name"      # ids are <slug>:<i>
```

```toml
[extract]
type = "parquet"
content_template = "{source_folder} reported {label} = {val_text} {unit_type} for the period ending {end} ({form}, filed {filed})"
```

A template field that is missing or null skips the record, and the install
says which field. A template has no optional fields: name only fields every
record you want has. Set `content_column` (or `content_field`) or
`content_template`, not both; `validate` refuses both, and an unknown zip
member, naming the members there are.

## Several members, tokens, joins, parents, records and PDFs

Five more keys and a PDF reader, decided by the operator on 2026-11-07
(`docs/OPEN_LAYERS.md` §10.1, third batch):

```toml
[acquire]
type = "bulk_download"
url = "https://huggingface.co/datasets/nlpaueb/finer-139/resolve/main/finer139.zip"
members = ["train.jsonl", "validation.jsonl", "test.jsonl"]   # read as one folder

[extract]
type = "jsonl"
content_tokens = "tokens"     # "$ 11 million" reads "$11 million"
token_labels = "ner_tags"     # IOB2 runs become metadata `spans`
```

## Linked resources, budgets, GraphQL and code

Decided by the operator on 2026-11-07 (lane B; `docs/OPEN_LAYERS.md` §10.1),
for the CourtListener, GitHub and llama.cpp recipes:

```toml
[acquire]
type = "http_api"
daily_request_budget = 120   # requests in any 24 hours; a spent budget stops, the next run resumes
timeout_secs = 300           # one request's limit (60 when absent)

# Each record's related resource, its page's ids in one request, each fetched once.
[[acquire.link]]
records = "$.results[*]"
field = "cluster_id"
url = "{base_url}/search/?type=o&q=cluster_id:({ids})"
ids_separator = " OR "       # "," when absent
results = "$.results[*]"
key = "cluster_id"           # "id" when absent
keep = ["caseName", "dateFiled", "docketNumber"]
prefix = "case_"             # copied as case_caseName, ...
```

```toml
[[acquire.requests]]
url = "{base_url}/graphql"
method = "POST"
body = '''{"query": "query($after: String) { ... }", "variables": {"after": {after}}}'''

[acquire.pagination]
type = "body_cursor"         # {after} is null, then each page's cursor
param = "after"
response_path = "$.data.repository.issues.pageInfo.endCursor"

# A nested list longer than one answer holds, asked for to its end.
[[acquire.nested]]
records = "$.data.repository.issues.nodes[*]"
connection = "comments"      # the record's { pageInfo { hasNextPage endCursor } nodes }
key = "number"               # {record} in the body
body = '''{"query": "query($n: Int!, $after: String) { ... issue(number: $n) { comments(first: 100, after: $after) { ... } } }", "variables": {"n": {record}, "after": {after}}}'''
response = "$.data.repository.issue.comments"

[extract]
type = "json"
document_path = "$.data.repository.issues.nodes[*]"
content_template = "{title}\n\n{body}\n\n{$.comments.nodes[*].body}"   # a $ field is a JSONPath
```

Several kinds of document from one pull (operator Addition, approved
2026-12-17): in place of the one `document_path`, `[[extract.documents]]`
entries, each a `kind` and its own `document_path`, text, `title_field`,
`url_field` and `id_field`. A document's id is its kind and its id
(`issue:5`, `change:5`), so two kinds may share numbers. `each` makes one
document per match of a JSONPath inside each record (a comment of an issue);
a field of such a document that starts with `^` reads the record it came from
(`^.number`, the issue's). `fields` names a document's fields as JSONPaths
into its object: one match is a value, several a list
(`closes = "$.closingIssuesReferences.nodes[*].number"`). Every document
carries its `kind` and its id (`id`) as fields, so a rule or a relation can
keep one kind.

```toml
[[extract.documents]]
kind = "issue"
document_path = "$.data.repository.issues.nodes[*]"
content_template = "{title}\n\n{body}"
title_field = "title"
url_field = "url"
id_field = "number"
fields = { author = "$.author.login" }

[[extract.documents]]
kind = "comment"
document_path = "$.data.repository.issues.nodes[*]"
each = "$.comments.nodes[*]"
content_field = "body"
id_field = "id"
fields = { issue = "^.number", author = "$.author.login" }
```

```toml
[extract]
type = "jsonl"
content_field = "text"
title_field = "case_title"

[[extract.join]]              # another member of the zip, or a file beside it
file = "cases.jsonl"
on = "meta.case_id"           # a dotted path into the record
fields = { case_title = "title", term = "year" }
```

```toml
[extract]
type = "parquet"
explode = "opinions"
content_column = "opinion_text"
parent_content_column = "headmatter"   # the case's own document, its text once
```

```toml
[records]                     # typed rows beside the documents: records/records.parquet

[[records.column]]
name = "cik"
from = "source_folder"
type = "int"                  # string | int | float | date (YYYY-MM-DD)
pattern = "^CIK(\\d+)_"     # the first capture group is the value
```

Ask the records with `ceek records <corpus> --where cik=2488 --where
tag=DerivativeNotionalAmount --group-by end --sum value`; `--min` and `--max`
filter by value. A value absent is null; one present and not readable as its
type is null and counted by the install.

ceek reads PDFs: `[extract] type = "custom"`, `kind = "pdf"`,
`extension = "pdf"` gives one document per file with its pages located, so a
span names its page. `[extract] type = "files"` reads a folder's PDFs the same
way, beside its markdown and text files.

```toml
[extract]
type = "code"                # C, C++, Python, JS, TS, Go, Rust
context_lines = 0            # line_start..line_end is the symbol's own span
max_lines_per_chunk = 150
```

```toml
[corpus]
strip_think_blocks = false   # keep <think>...</think> as written (true when absent)
```

A link id the response does not answer stops the pull, as does a GraphQL
answer with no cursor. A record without the link's field is kept as it is.
The code route does not read a file with a line over 5,000 characters
(minified or generated) or one that is not UTF-8; the install counts each.

## Tables of records, pinned files and unknown keys

Decided by the operator on 2026-11-07 (fourth batch; `docs/OPEN_LAYERS.md`
§10.1):

```toml
[acquire]
type = "local_file"           # or bulk_download with url
path = "~/data/scdb/case-centered-citation.csv.zip"
sha256 = "4d8f34d5...e73f7"   # 64 hex digits; another file is refused, naming both hashes

[records]                     # the documents' own records, as before
[[records.column]]
name = "majVotes"
from = "majVotes"
type = "int"

# Typed rows read straight from a file of their own: no document is made of
# them. records/votes.parquet beside records/records.parquet.
[[records.table]]
name = "votes"
path = "~/data/scdb/justice-centered-citation.csv.zip"   # or url = "https://..."
sha256 = "c2298a26...d8c12"   # optional pin
# member = "x.csv"            # in a zip of several

[[records.table.column]]      # none: [records]' own columns
name = "justice"
from = "justiceName"          # a column of the file; one it lacks is refused
type = "string"
```

Ask a table with `ceek records scdb --table votes --where
caseId=2019-009 --group-by majority`; the documents' own is `--table
records`, the default. A query reads a batch at a time and only the columns
it names, so a table of 122M rows (the SEC mirror's Facts_UsGaap) is never
held whole.

A recipe key no recipe type reads is refused by `validate` and `install`,
naming where it is and the nearest valid key there:

```text
1 unknown recipe key, which this build would ignore: `content_feild` in
[extract] (the nearest valid key there is `content_field`)
```

## Keeping a corpus current

A source that changes (a city's nightly open-data sync, a meeting calendar)
is pulled again with `refresh`, decided by the operator on 2026-11-13:

```sh
ceek refresh sf-lobbying --embed-model qwen3-embedding-0.6b --until documents
ceek refresh my-corpus.toml --embed-model qwen3-embedding-0.6b   # registers the edited recipe first
```

The build goes to `<indexes>/_refresh/<id>` with a fresh fetch journal and is
renamed in over the corpus's dir, partitions and journal only when it
succeeds. Running `install` again on an installed corpus is not a refresh:
it resumes the journal, so no page is fetched again, and appends a second
documents layer (its records double). A schedule is the host's: a systemd
timer or cron line running `refresh` per corpus.

## Where recipes live

| Kind | Location | Rebuild needed? |
|---|---|---|
| Just for you | `<data root>/recipes/<id>/recipe.toml` | No. Edit and re-install. |
| Shipped | `crates/corpus-engine-recipes/<id>/recipe.toml`, listed in `registry.toml` and `RECIPES` in `src/lib.rs` | Yes, it ships on the next build |

`ceek install <id>` uses the recipe already in `<data root>/recipes/`, else
writes the shipped one there; it fetches no recipe. When the HTTP service
installs by id, the engine looks in this order: a local override, then the
recipe's `toml_url` (used only when the registry carries its SHA-256 and it
matches; no entry carries one), then the copy bundled into the binary.
Passing the recipe as `recipe_toml` skips the lookup.

A shipped recipe may ship its record already read as well: its open layers
under `crates/corpus-engine-recipes/<id>/layers/`, listed in `READS` in
`src/lib.rs`, with its `[prebuilt] manifest_sha256` pinning them. `ceek
install wessex-hoard-read` installs the hoard sample that way, with no model
and no download ([Open layers](OPEN_LAYERS.md), section 9).

## What this build reads

| Stage | Supported | Refused in this build |
|---|---|---|
| Acquire | `bulk_download`, `huggingface_dataset`, `http_api`, `local_file`, `inline`, `custom` | `web_crawl` |
| Extract | `mediawiki_xml`, `wikipedia_jsonl`, `wikipedia_structured`, `wikipedia_catalog`, `wikipedia_api_article`, `stackexchange_xml`, `jsonl`, `json`, `html`, `html_sections`, `xml_sections`, `csv`, `parquet`, `plaintext`, `markdown`, `files`, `email`, `gutenberg_catalog`, `chatgpt_export`, `anthropic_export`, `alignment_workspace`, `custom`; `code` with the `code` feature (on in ceek-enrich); ceek-enrich registers `pdf` | `described_asset`, `tabular_atoms` (typed facts go through `[records]`) |
| Chunk | `paragraph`, `sentence`, `fixed`, `passthrough` | `semantic`, `threaded_turns`, `portal_event_bullet` |

Given a folder, three of the extractors keep one kind of file and pass over
every other without counting it: `plaintext` the `.txt` files (those in the
folders inside it too), `markdown` the `.md` files directly in it (not those
in the folders inside it), and `custom` with `kind = "pdf"` the files of its
one `extension`. `plaintext` and `custom` name a document by its file's name
without the extension, so two files of one name in different folders are
stored as one document. `files` reads all three kinds, names each document
by its path, and counts what it does not read.

A refused stage names why at dispatch rather than failing quietly. The
`custom` acquirer and extractor are extension points, registered with
`CorpusEngine::register_acquirer` and `register_extractor`.

Which stages are live, and why each cut was made, is in
`docs/LIVE_INVENTORY.md`.
