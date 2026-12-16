#!/usr/bin/env python3
"""select_cases.py N OUT_DIR: the whole-game court corpus, Test 2's selection extended to N cases.

lean/test2/make_cases.py's rules, unchanged: argued, signed, non-unanimous cases with a low citation count, both
opinions and an oral argument held here, at most 120,000 characters, taken least cited first in its seeded order.
Test 2's 30 are the first 30, so N > 30 keeps them and adds the next ones in the same order. N is set by
the pilot's power (WHOLE_GAME section 0c), not by any arm's result.
make_cases.py writes beside itself; here its outputs go to OUT_DIR, and Test 2's files are untouched.
Prints the case ids, comma-separated.
"""
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent / "lean/test2"))
import make_cases as m  # noqa: E402

n, out = int(sys.argv[1]), pathlib.Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)
m.N_CASES, m.OUT_DIR, m.HERE = n, out, out
m.main()
import json  # noqa: E402
print(",".join(c["case_id"] for c in json.load(open(out / "cases.json"))["cases"]))
