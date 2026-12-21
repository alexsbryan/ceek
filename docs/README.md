# The ceek docs

New here? Start with the [README](../README.md): what ceek does, and how to
read a first record and ask it something.

## Use ceek

| I want to… | Read |
|---|---|
| Look through a record in my browser: over time, by author, by words | [See your records](EXPLORE.md) |
| Ask my records from Open WebUI or another chat app | [Connect a chat app](CONNECT_A_CHAT_APP.md) |
| Read my own folders, mail or exports | [Recipes](RECIPES.md) |
| Read a corpus against an ontology I write | [Typed records](ENRICH.md) |
| Work through an open question, with a checked report | [Deep research](DEEP_RESEARCH.md) |
| Search, align a quote or verify a passage from my own code | [The HTTP service](SERVICE.md) |
| Check an answer someone gave me against a published record | [Checking an answer](VERIFY_SPEC.md) |
| Know what will look strange, and why | [Rough edges](ROUGH_EDGES.md) |

## Understand it

| | |
|---|---|
| [What is different](WHAT_IS_DIFFERENT.md) | The design, set against a plain RAG stack |
| [Open layers](OPEN_LAYERS.md) | The corpus as open files, and the index as a cache |
| [Ontology layers](ONTOLOGY_LAYERS.md) | The read claims as a layer you can publish and reuse |
| [The chat layer](UI_LAYER_SPEC.md) | One window onto every evidence graph: the door and its receipts |
| [What is measured](PROOFS.md) | The claims, and the runs that measure them |

## Work on it

[Contributing](CONTRIBUTING.md) covers the build, the one gate, and where
each design record lives. The repository was named `corpus-engine-core`,
and comments in the code still call it that; ceek is its name now, and the
name of what it builds.

The rest of this folder is the project's working record: the evidence
goals, bars and ledger (`EVIDENCE_*.md`), the port from commonwealth-ai
(`LIFT_PLAN.md`, `PORT_*.md`, `LIVE_INVENTORY.md`), the two-systems charter
(`TWO_SYSTEMS*.md`, `PROTOCOL.md`) and the protocol versions (`oicp-*.md`).
Those are written for the people building ceek, not for using it.
