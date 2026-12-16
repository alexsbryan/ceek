#!/usr/bin/env python3
"""measure_recipe.py OUT.toml: the court recipe for the whole-game measurement (WHOLE_GAME.md section 1).

The key never enters the source. The court recipe's `sat` kind reads SCDB's justice table (who sat, with
SCDB's stance), the very table the twin's key is drawn from. Here it is cut, and nothing else changes: the
parsed recipe equals court-graph/recipe.toml's with that one type removed, which is checked before writing.
Its companion is make_source.py run without --roster or --votes (the people and bench lines SCDB fills).
"""
import pathlib
import re
import sys
import tomllib

SRC = pathlib.Path(__file__).resolve().parent.parent / "court-graph/recipe.toml"
CUT = {"sat"}


def main():
    text = SRC.read_text()
    blocks = re.split(r"(?m)^(?=\[)", text)
    kept = [b for b in blocks
            if not (b.startswith("[[enrichment.ontology.types]]") and
                    re.search(r'(?m)^name = "([^"]+)"', b).group(1) in CUT)]
    out = "".join(kept)
    before, after = tomllib.loads(text), tomllib.loads(out)
    types = before["enrichment"]["ontology"]["types"]
    before["enrichment"]["ontology"]["types"] = [t for t in types if t["name"] not in CUT]
    if before != after or len(types) - len(after["enrichment"]["ontology"]["types"]) != len(CUT):
        raise SystemExit("the cut changed more than the named types")
    if re.search(r"votes\.csv|scdb", out, re.I) and re.search(r'(?m)^[^#]*(file|path)\s*=.*(votes\.csv|scdb)', out, re.I):
        raise SystemExit("an SCDB table is still read")
    pathlib.Path(sys.argv[1]).write_text(out)
    print(f"{sys.argv[1]}: {SRC.name} without {sorted(CUT)}")


if __name__ == "__main__":
    main()
