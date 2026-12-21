# Deep Research (dr)

`dr deep-research "<question>"` gathers evidence within a search and fetch
budget, drafts an answer, and checks every claim with a local judge. The
output is a run directory holding the report.

## Build and run

```sh
cargo build -p sovereign-core --bin dr
SVRNMESH_DATA_DIR=~/corpora target/debug/dr deep-research \
  "How does Federalist No. 51 guard against majority tyranny?" \
  --search-source corpus --corpora federalist-starter
```

`dr deep-research --help` still prints `svrn deep-research`. See
[ROUGH_EDGES.md](ROUGH_EDGES.md).

`dr` is the name in a source build. The release `ceek` carries the same
command line as `ceek dr deep-research`, and `ceek research <record>
--question "..."` runs it over an installed record
([Connect a chat app](CONNECT_A_CHAT_APP.md), "Reading what comes back").

## The main flags

| Flag | What it does |
|---|---|
| `--search-source mock\|corpus\|web` | Where evidence comes from |
| `--corpora id1,id2` | Installed corpora to search, with the `corpus` source |
| `--consent public-web\|peer\|personal` | What a web leg may send. Denied by default. |
| `--max-rounds N`, `--search N`, `--fetch N` | The budget |
| `--backend auto\|mock`, `--mock-deck DIR` | The draft model, or a mock deck for tests |
| `--run-dir DIR`, `--resume DIR` | Where the run goes, or resume an interrupted one |

The usage text lists the rest.

## Config

`dr` reads its model names from `<data root>/config.toml`:

```toml
mcp_servers = []

[models]
primary = "/models/<draft-model>.gguf"   # only the file stem is read
embed = "/models/qwen3-embedding-0.6b.gguf"

[daemon]
loopback = "owner"
client_port = 9741
```

It reaches the model server at `SOVEREIGN_DAEMON_URL`, or else on localhost
at `client_port`. This config still has the old app's shape.

That server judges, and the judge is local, so where it serves is declared:
`SOVEREIGN_DR_MODEL_LOCUS=on_this_machine` (or `another_machine`,
`third_party`). Unset is undeclared whatever the address, since a loopback
service may forward, and nothing undeclared is local: a run or a resume is
refused, said, before anything is written. `on_this_machine` for an address
off loopback refuses too. The reader is the one ceek-serve's
`CEEK_SERVE_MODEL_LOCUS` is read with, `oicp_client::declared_locus`.

## What it holds itself to

- **Four verdicts.** Each claim is passed, failed, could not judge, or never
  ran. A failed claim stays in the report, flagged.
- **Absence is named.** A source that did not answer, or a budget that ran
  out, is stated in the report.
- **The judge is local.** A frontier writer can buy better prose, but never a
  pass.
- **Consent is deny by default.** Without a `--consent` grant, the web leg
  refuses any payload that is not public web.

The full statement is `NORTH_STAR.md`, and the design is `DESIGN.md`.
