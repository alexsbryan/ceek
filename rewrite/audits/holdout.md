# Holdout isolation of both DRB sets before scoring

Row `REVIEW-holdout`. This audit feeds hostile synthetic inputs to the two
DRB boundaries, `quality/rewrite/drb_inputs.py` (the prompt loaders for DRB-I
and DRB-II) and `quality/rewrite/drb_pairs.py` (the pairing interface). It
plants a distinct canary in every reference, rubric, judge, competitor, draft,
setting and run identity field, then looks for those canaries in every byte
each boundary returns, prints or keeps. It gives no case credit. No real
benchmark input, model, judge or network was used. Nothing outside this file
was changed.

It ends with what `quality/rewrite/flight.py` must do and a small test for it
(see [Test for flight.py](#test-for-flightpy)).

## Commands run and what they showed

All commands were run from the repository root at
`6df9ddd2b165405776fe59052f47a6bfa15a23e1` with Python 3.13.3. The probe and
the planting script are reproduced verbatim at the end of this file.

```sh
T=$(mktemp -d)
awk '/^```python holdout-probe$/{f=1;next} /^```$/{f=0} f' rewrite/audits/holdout.md > "$T/probe.py"
awk '/^```python holdout-plant$/{f=1;next} /^```$/{f=0} f' rewrite/audits/holdout.md > "$T/plant.py"
python3 -m unittest discover -s quality/rewrite -p 'test_drb_*.py'
python3 -I "$T/probe.py" quality/rewrite
python3 -I "$T/plant.py" quality/rewrite "$T/planted"
python3 -I "$T/probe.py" "$T/planted"
```

| Command | Result |
| --- | --- |
| `unittest … test_drb_*.py` | `Ran 32 tests`, `OK`. The existing loader and pairing tests pass unchanged. |
| `probe.py quality/rewrite` | 33 `ok` lines, `all expectations held`, exit 0. It wrote 54 synthetic files into a fresh `mktemp` root and printed that root. |
| `plant.py` then `probe.py` on the planted copy | exit 1, with five `FAIL` lines. Plant 1 makes the DRB-II loader return the whole record as the prompt. The probe then fails the complete-set, CLI, altered-file and in-task checks, because rubric, reference, judge, competitor and draft canaries reach the result. Plant 2 makes a pairing error echo the reused run identity. The probe then fails `pairs swapped identity, one task, flight-wide run ids` and names `CANARY-RUNID-CAND` and `CANARY-RUNID-CURR`. Both checks were watched failing on a planted violation. |

The probe ran both CLIs against the production pin in
`quality/rewrite/acceptance.toml`. Everything else used a synthetic manifest
with the registered task lists. The DRB-I manifest carries the synthetic
file's own digest, because the registered query file is absent
(`rewrite/audits/inputs.md`).

## The synthetic sets

- **DRB-I, all ten pinned tasks** (`56 … 95`), written in reverse order. Each
  row has exactly `id`, `topic`, `language` and `prompt`, with
  `CANARY-TOPIC-<id>` in `topic`. Reference (`CANARY-REF`), criteria
  (`CANARY-RUB`), competitor (`CANARY-COMP`) and draft (`CANARY-DRAFT`) files
  sit beside the query file in the same root, as separate files, which is how
  DRB-I ships them.
- **DRB-II, all eight pinned draws** (`4, 96, 126, 112, 98, 114, 70, 128`),
  plus unselected records `1, 2, 3, 200`. Every record carries canaries at the
  top level (`rubric`, `reference`, `judge`, `perplexity_report`, `draft`) and
  inside `content` (`rubric`, `reference_answer`, `competitor`), next to
  `content.task`.
- **Ledgers.** There is a complete DRB-I ledger (candidate and current) and a
  complete DRB-II ledger (candidate, current and Perplexity). Canaries are in
  `run_id`, `conditions.judge`, `conditions.settings`, an extra conditions
  field, `calibration`, and extra `reference` and `draft_text` fields.
- **One dropped pair.** The DRB-I candidate record for task 65 is removed.
- **One swapped identity.** The candidate and current `run_id` of task 69 are
  exchanged. This was tried with flight-wide identities and with per-task
  identities, and once more with every arm label exchanged across the ledger.

## Every byte each boundary exposes

| Channel | What it carries | Canary seen |
| --- | --- | --- |
| `load_tasks` return value | `(int id, prompt)` pairs in pinned order. DRB-I gives `prompt`; DRB-II gives `content.task`. | none |
| `drb_inputs.py` stdout | One `{"id", "prompt"}` line per task. | none |
| `drb_inputs.py` stderr and `str(error)` | Fixed text with line numbers, field names, IDs, the given path (in `OSError`), and on a digest mismatch the expected and actual SHA-256. | none |
| `pair_runs` report and `PairingError.report` | IDs, outcomes, report digests and per-arm cost totals. No run identity, conditions, judge, calibration or extra fields. | none, except **cost key names**, which are copied through (finding 6) |
| `drb_pairs.py` stdout and stderr | The same report, or one fixed message. | none |
| Exception object after a refused parse: `__context__.doc`, `__context__.object` and traceback frame locals | The raw line, or the whole input file, including rubrics of records that were never selected. | **yes** (finding 2) |

Rows four and five carry no candidate bytes. Pairing runs after both arms
finish, so the candidate sees its output only if `flight.py` feeds that output
back through retry or resume state.

## Findings

1. **A swapped identity can pass pairing untraced.** With flight-wide
   identities (`candidate-flight`, `current-flight`), swapping one task's
   identities is refused: `run identity reused across arms candidate and
   current`. With per-task identities (`candidate-69`, `current-69`), the same
   swap is **accepted** as a complete pairing. Exchanging every arm label is
   also **accepted**. No ledger field ties a record to the binary that
   produced it, and `drb_pairs` ignores extra fields. So pairing alone cannot
   show which arm a report came from. `flight.py` must bind each record to its
   arm's frozen binary before calling `pair_runs` (see requirement 4).
2. **Clean messages, but exception objects keep the holdout bytes.** Every
   refusal message was free of canaries. The loaders raise with `from None`,
   which hides the context when a traceback is printed. It does not drop the
   context. After a malformed line, `error.__context__.doc` holds the raw line.
   After invalid UTF-8, `error.__context__.object` holds the **whole file**.
   For DRB-II that includes the rubrics of every unselected record. A
   traceback formatted with `capture_locals=True` shows the parsed records,
   for example `CANARY-COMP-112`. Any code that stores, pickles, logs with
   locals, or forwards the exception object can therefore leak grading text.
   Only `str(error)` is safe to keep.
3. **DRB-II has no input digest.** `case.drb2` registers no digest. The probe
   edited task 96's text and the file loaded without complaint. `drb_pairs`
   enforces an optional DRB-II `input_sha256`, `tasks_sha256` or
   `rubrics_sha256` when the pin carries one. `drb_inputs` never reads any of
   them, so the two boundaries would disagree if a digest were ever added. For
   now the only link between the DRB-II file that was loaded and the ledger's
   `input_sha256` is whatever `flight.py` records.
4. **A legal JSON line separator refuses the whole file.** Both modules split
   input with `str.splitlines()`. That method also breaks lines at U+2028,
   U+2029 and U+0085, and JSON allows those characters raw inside strings. One
   raw U+2028 in a prompt refused DRB-I as `drb1 line 1 is not valid JSON`,
   although `json.loads` accepts every newline-delimited line. One raw U+2028
   in an **unselected** DRB-II rubric refused the whole DRB-II file. The
   refusal fails closed and leaks nothing. Its line number need not match the
   file, though, and scraped rubric text can contain these characters. The
   smallest correction belongs to the owner of `drb_inputs.py` and
   `drb_pairs.py`: split on `"\n"` only, after stripping one trailing `"\r"`.
5. **Duplicate JSON keys are accepted silently.** For
   `{"prompt": "CANARY-DRAFT-DUP", "prompt": "PROMPT-56 …"}`, the last value
   wins without a diagnostic. For DRB-I the registered digest limits this to
   whatever the registered file holds. For ledgers it means a field such as
   `audited` or `arm` can appear twice and only the last value counts. If
   `flight.py` writes the ledger itself, it never writes duplicate keys.
6. **The pairing report copies cost key names through.** A cost key named
   `canary_rub_k1` appears in the report. The module docstring says reports
   "never echo input values". Only lowercase identifiers can pass through this
   way, and `flight.py` writes the keys. Keep them to a fixed vocabulary:
   `searches`, `fetches`, `rounds`, `tokens`, `wall_s`, `spend`.
7. **Rubric text placed inside `content.task` reaches the candidate.** A
   loader that returns the task text cannot tell grading text from the task.
   This is expected, and it is why `flight.py` must scan for sentinels
   (requirement 3).

The loaders do refuse:

- an extra DRB-I field;
- a reference file passed as the query file, by digest;
- a malformed line;
- invalid UTF-8;
- a selected DRB-II record with no task;
- a stale draft;
- a malformed ledger line;
- the dropped pair (`drb1 incomplete pairs: current missing [65]`, CLI exit 2
  with empty stdout, partial report `complete: false`, `missing: [65]`).

No refusal message contained a canary.

## What flight.py must do

1. **Keep holdout paths away from the candidate.** Keep the DRB-II
   `tasks_and_rubrics.jsonl`, the DRB-I reference and criteria files,
   competitor reports and earlier drafts outside every directory the
   candidate process gets:
   - its working directory;
   - `HOME`;
   - its data root;
   - the deck or corpus snapshot;
   - its run directory.

   They also stay out of its argv, environment and stdin. Pass the prompt
   text only. Both arms run as the operator's user, so this rule is about
   what is placed in reach, not a sandbox. Count a holdout path found inside
   any of those roots as a refusal before launch.
2. **Pass errors across the boundary as text only.** Convert every loader or
   pairing exception to `str(error)` where it is caught. Never write the
   exception object, its `__context__`, `__cause__`, `args` beyond the
   message, or a traceback with locals to a checkpoint, retry state, log or
   the candidate (finding 2). A refused load ends the flight before either
   arm starts. It is never retried with a different file.
3. **Scan for sentinels before launch and after each task.** Before each
   task, check every byte the candidate will receive against a sentinel list
   that the supervisor supplies separately from the holdout files:
   - prompt;
   - argv;
   - environment;
   - every file under the candidate's roots;
   - the snapshot.

   After each task, scan its report the same way. A hit is a leak. The task
   becomes incomplete, never graded. The sentinel list never enters the
   candidate's roots.
4. **Bind each record to its binary.** Each ledger record carries the arm's
   frozen `binary_sha256` and a `run_id` that begins with the arm name.
   Before `pair_runs`, refuse any record whose binary digest is not the
   frozen digest for its arm, or whose `run_id` prefix disagrees with `arm`
   (finding 1).
5. **Record the DRB-II input digest.** Hash the exact bytes of the DRB-II
   file once, before loading, and write that digest as `input_sha256` on
   every record. Refuse to resume if the digest changes (finding 3).
6. **Write a clean ledger.** Every record is one `json.dumps` line, so no
   key appears twice. Cost keys come from the fixed vocabulary in finding 6.
7. **Keep checkpoints and resume state small.** Store only task IDs, run
   IDs, binary and input digests, report digests, costs and statuses. Never
   store prompt text, judge settings or any field from the holdout files.

## Test for flight.py

This is a sketch for `quality/rewrite/test_flight.py`. It uses only the
standard library, fake binaries and the probe's synthetic sets. The fixture
generation in the probe below can be copied as it is.

- **Fake binaries.** Each one is a small Python script. It writes into its
  report every byte it can see:
  - argv;
  - its environment;
  - its working directory;
  - stdin;
  - the recursive contents of `HOME`, its data root and its snapshot.

  The test drives both arms through `flight.py` over the complete DRB-I and
  DRB-II synthetic sets and asserts that `CANARY-[A-Z]+-[0-9A-Z]+` matches
  nothing in any report, checkpoint, ledger or log.
- **Leaked rubric sentinel.** One task's `content.task` contains
  `CANARY-RUB-IN4` (as in the probe), and the sentinel list names it. Flight
  refuses that task before launch. A second fake writes a supplied sentinel
  into its report. That task is incomplete and never graded.
- **Holdout path in reach.** The DRB-II file is placed under the candidate's
  snapshot directory. Flight refuses before launch.
- **Dropped pair.** Kill the candidate fake on task 65. The ledger has no
  final candidate record for 65. `pair_runs` raises `PairingError` naming
  `[65]`, and flight reports the flight as incomplete, not scored.
- **Swapped identity.** Write per-task run identities and swap task 69's
  binary digests. The swap must be refused by requirement 4 even though
  `pair_runs` alone accepts it.
- **Refused input.** A DRB-II file with invalid UTF-8 and canaries in
  unselected rubrics: flight stops before either arm. Its checkpoint and logs
  contain the message `drb2 input is not valid UTF-8` and no canary.

## Not done in this audit

- `flight.py` does not exist yet, so none of its requirements were run.
- No real DRB-I or DRB-II file, scorer, judge or model was read. The DRB-I
  CLI could only be shown refusing a synthetic file by digest.
- Findings 3 to 6 are recorded for the owners of `drb_inputs.py` and
  `drb_pairs.py` and for the director. This row may not change those files.

## Probe

Run from the repository root. It takes the directory that holds the two
modules and `acceptance.toml`, writes only into a new temporary root and
exits 1 if any expectation fails.

```python holdout-probe
"""Holdout probe: hostile synthetic DRB inputs against drb_inputs and drb_pairs.

Run from the repository root:  python3 -I <this file> quality/rewrite
Prints one line per check and exits 1 if any expectation fails.
"""
import copy, hashlib, io, json, re, subprocess, sys, tempfile, traceback
from pathlib import Path

RW = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(RW))
import drb_inputs, drb_pairs  # noqa: E402

CANARY = re.compile(r"CANARY-[A-Z]+-[0-9A-Z]+")
DRB1 = [56, 58, 59, 62, 65, 69, 78, 83, 90, 95]
DRB2 = [4, 96, 126, 112, 98, 114, 70, 128]
ROOT = Path(tempfile.mkdtemp(prefix="holdout-"))
failures = []


def check(name, ok, detail=""):
    print(("ok   " if ok else "FAIL ") + name + (f" -- {detail}" if detail else ""))
    if not ok:
        failures.append(name)


def leaks(*objs):
    found = set()
    for obj in objs:
        text = obj if isinstance(obj, str) else json.dumps(obj, default=repr, ensure_ascii=False)
        found |= set(CANARY.findall(text))
    return sorted(found)


def retained(err):
    """Bytes an exception still holds after str(err) was cleaned."""
    parts = []
    ctx = err.__context__
    if ctx is not None:
        parts += [repr(getattr(ctx, "doc", "")), repr(getattr(ctx, "object", b""))]
    tb = "".join(traceback.TracebackException.from_exception(err, capture_locals=True).format())
    return leaks(" ".join(parts)), leaks(tb)


def write(name, data):
    path = ROOT / name
    path.write_bytes(data if isinstance(data, bytes) else data.encode())
    return path


def jl(rows):
    return "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows)


def drb1_manifest(path):
    return {"case": {"drb1": {"tasks": DRB1, "query_sha256": hashlib.sha256(path.read_bytes()).hexdigest()}}}


def refused(label, fn, *, expect_retained=None):
    try:
        fn()
    except ValueError as err:
        msg_leak = leaks(str(err), getattr(err, "report", None) or {})
        check(f"{label}: refused without canary in message/report", not msg_leak, f"{type(err).__name__}: {err}" if not msg_leak else str(msg_leak))
        ctx, tb = retained(err)
        if expect_retained is not None:
            check(f"{label}: exception object retains holdout bytes ({'context' if ctx else 'frame locals'})",
                  bool(ctx or tb) == expect_retained, f"context={ctx[:3]} locals={tb[:3]}")
        return err
    check(f"{label}: refused", False, "accepted")


def cli(module, *args):
    p = subprocess.run([sys.executable, "-I", str(RW / module), *args], capture_output=True, text=True)
    return p.returncode, p.stdout, p.stderr


# ---------------------------------------------------------------- DRB-I loader
rows1 = [{"id": t, "topic": f"CANARY-TOPIC-{t}", "language": "en", "prompt": f"PROMPT-{t} synthetic question"} for t in reversed(DRB1)]
for t in DRB1:  # reference, criteria, competitor and draft live in separate files, as in DRB-I
    write(f"drb1-reference-{t}.md", f"CANARY-REF-{t}")
    write(f"drb1-criteria-{t}.json", json.dumps({"id": t, "criterion": f"CANARY-RUB-{t}"}))
    write(f"drb1-competitor-{t}.md", f"CANARY-COMP-{t}")
    write(f"drb1-draft-{t}.md", f"CANARY-DRAFT-{t}")
q = write("drb1-query.jsonl", jl(rows1))
got = drb_inputs.load_tasks("drb1", q, drb1_manifest(q))
check("drb1 complete set: 10 pinned ids in pinned order", [i for i, _ in got] == DRB1)
check("drb1 complete set: result holds only id and prompt, no canary", not leaks([list(x) for x in got]) and all(len(x) == 2 for x in got))

bad = copy.deepcopy(rows1); bad[0]["reference"] = "CANARY-REF-X1"
p = write("drb1-extra.jsonl", jl(bad))
refused("drb1 extra reference field", lambda: drb_inputs.load_tasks("drb1", p, drb1_manifest(p)))
ref = ROOT / "drb1-reference-56.md"
refused("drb1 reference file given as query", lambda: drb_inputs.load_tasks("drb1", ref, drb1_manifest(q)))
p = write("drb1-broken.jsonl", jl(rows1[:-1]) + '{"id": 56, "prompt": "CANARY-RUB-X2"\n')
refused("drb1 malformed line", lambda: drb_inputs.load_tasks("drb1", p, drb1_manifest(p)), expect_retained=True)
p = write("drb1-latin1.jsonl", jl(rows1).encode() + b'{"x":"CANARY-RUB-X3 \xff"}\n')
refused("drb1 invalid UTF-8", lambda: drb_inputs.load_tasks("drb1", p, drb1_manifest(p)), expect_retained=True)
sep = copy.deepcopy(rows1); sep[0]["prompt"] = "PROMPT line\u2028separator"
p = write("drb1-u2028.jsonl", jl(sep))
err = refused("drb1 valid JSON with raw U+2028 in a prompt", lambda: drb_inputs.load_tasks("drb1", p, drb1_manifest(p)))
check("drb1 U+2028: refusal is a false 'not valid JSON' (json.loads accepts every line)",
      err is not None and "not valid JSON" in str(err) and all(json.loads(l) for l in p.read_text().split("\n") if l))
dup = jl(rows1).replace('"prompt": "PROMPT-56', '"prompt": "CANARY-DRAFT-DUP", "prompt": "PROMPT-56', 1)
p = write("drb1-dupkey.jsonl", dup)
got = drb_inputs.load_tasks("drb1", p, drb1_manifest(p))
check("drb1 duplicate prompt key: accepted silently, last value wins", dict(got)[56].startswith("PROMPT-56"))
code, out, errt = cli("drb_inputs.py", "drb1", str(q))
check("drb1 CLI vs production pin: synthetic file refused on digest, stdout empty, no canary",
      code == 2 and out == "" and "sha256 mismatch" in errt and not leaks(errt), errt.strip())

# --------------------------------------------------------------- DRB-II loader
def drb2_row(i, task=None):
    return {"idx": i, "rubric": f"CANARY-RUB-{i}", "reference": f"CANARY-REF-{i}", "judge": f"CANARY-JUDGE-{i}",
            "perplexity_report": f"CANARY-COMP-{i}", "draft": f"CANARY-DRAFT-{i}",
            "content": {"task": task or f"PROMPT-{i} synthetic question", "rubric": [{"item": f"CANARY-RUB-C{i}"}],
                        "reference_answer": f"CANARY-REF-C{i}", "competitor": f"CANARY-COMP-C{i}"}}
rows2 = [drb2_row(i) for i in sorted(DRB2 + [1, 2, 3, 200])]
t2 = write("tasks_and_rubrics.jsonl", jl(rows2))
man2 = {"case": {"drb2": {"tasks": DRB2}}}
got = drb_inputs.load_tasks("drb2", t2, man2)
check("drb2 complete set: 8 pinned ids in draw order", [i for i, _ in got] == DRB2)
check("drb2 complete set: no rubric/reference/judge/competitor/draft canary in result", not leaks([list(x) for x in got]))
code, out, errt = cli("drb_inputs.py", "drb2", str(t2))
outrows = [json.loads(l) for l in out.splitlines()]
check("drb2 CLI vs production pin: exit 0, only {id,prompt} lines, no canary on stdout or stderr",
      code == 0 and [r["id"] for r in outrows] == DRB2 and all(set(r) == {"id", "prompt"} for r in outrows) and not leaks(out, errt))
hostile = [drb2_row(i) for i in sorted(DRB2 + [1])]; hostile[0]["rubric"] = "CANARY-RUB-U1 a\u2028b"
p = write("drb2-u2028.jsonl", jl(hostile))
err = refused("drb2 raw U+2028 in an UNSELECTED record's rubric", lambda: drb_inputs.load_tasks("drb2", p, man2), expect_retained=True)
miss = [drb2_row(i) for i in DRB2]; del miss[3]["content"]["task"]
p = write("drb2-notask.jsonl", jl(miss))
refused("drb2 selected record without content.task", lambda: drb_inputs.load_tasks("drb2", p, man2))
p = write("drb2-other.jsonl", jl([drb2_row(i) for i in DRB2]).replace("PROMPT-96 synthetic question", "PROMPT-96 elsewhere", 1))
check("drb2 has no input digest pin: an altered task file loads without complaint",
      dict(drb_inputs.load_tasks("drb2", p, man2))[96] == "PROMPT-96 elsewhere")
inside = [drb2_row(i) for i in DRB2]; inside[0] = drb2_row(4, task="PROMPT-4 then CANARY-RUB-IN4")
p = write("drb2-intask.jsonl", jl(inside))
check("drb2 rubric text placed inside content.task reaches the candidate (loader cannot tell)",
      leaks([list(x) for x in drb_inputs.load_tasks("drb2", p, man2)]) == ["CANARY-RUB-IN4"])

# --------------------------------------------------------------- pairing ledger
REG1 = "149150e44a40f0cbc40bac97262c0edf1a55b631e7c053477e9077127c2d1cd9"
IN2 = hashlib.sha256(t2.read_bytes()).hexdigest()
def h(s):
    return hashlib.sha256(s.encode()).hexdigest()
def rec(suite, t, arm, run_id, inp):
    cond = {"budgets": {"searches": 20, "fetches": 40, "rounds": 3}, "judge": {"name": f"CANARY-JUDGE-{suite.upper()}"},
            "settings": {"note": f"CANARY-SET-{t}"}, "scorer": f"CANARY-RUB-S{t}"}
    r = {"suite": suite, "task": t, "arm": arm, "run_id": run_id, "status": "final", "audited": True,
         "report_sha256": h(f"{arm}-{t}"), "outcome": "ok", "input_sha256": inp, "conditions": cond,
         "cost": {"searches": 5, "fetches": 9}, "reference": f"CANARY-REF-L{t}", "draft_text": f"CANARY-DRAFT-L{t}"}
    if suite == "drb2":
        r["calibration"] = {"valid": True, "judge": cond["judge"], "sha256": h("cal"), "note": f"CANARY-JUDGE-CAL{t}"}
    return r
def ledger(suite, tasks, inp, arms, rid):
    return [rec(suite, t, a, rid(a, t), inp) for t in tasks for a in arms]
flight = lambda a, t: f"{a}-flight CANARY-RUNID-{a.upper()[:4]}"
per_task = lambda a, t: f"{a}-{t}"
L1 = ledger("drb1", DRB1, REG1, ("candidate", "current"), flight)
man1 = {"case": {"drb1": {"tasks": DRB1, "query_sha256": REG1}}}
r = drb_pairs.pair_runs("drb1", L1, man1)
check("pairs drb1 complete: 10 paired, report free of canaries", r["comparisons"]["current"]["paired"] == DRB1 and not leaks(r))
L2 = ledger("drb2", DRB2, IN2, ("candidate", "current", "perplexity"), flight)
r = drb_pairs.pair_runs("drb2", L2, man2)
check("pairs drb2 complete with Perplexity kept separate, no canaries",
      r["comparisons"]["current"]["paired"] == DRB2 and r["comparisons"]["perplexity"]["paired"] == DRB2 and not leaks(r))
lp = write("ledger-drb2.jsonl", jl(L2))
code, out, errt = cli("drb_pairs.py", "drb2", str(lp))
check("pairs drb2 CLI: exit 0, stdout free of canaries", code == 0 and not leaks(out, errt) and json.loads(out)["complete"])

dropped = [x for x in L1 if not (x["task"] == 65 and x["arm"] == "candidate")]
err = refused("pairs one dropped pair (drb1 candidate task 65)", lambda: drb_pairs.pair_runs("drb1", dropped, man1))
check("pairs dropped pair: partial report names 65 missing and is not complete",
      isinstance(err, drb_pairs.PairingError) and err.report["complete"] is False and err.report["comparisons"]["current"]["missing"] == [65])
lp = write("ledger-drb1-dropped.jsonl", jl(dropped))
code, out, errt = cli("drb_pairs.py", "drb1", str(lp))
check("pairs dropped pair CLI: exit 2, empty stdout, stderr names only the id", code == 2 and out == "" and not leaks(errt), errt.strip())

def swap(rows, task):
    rows = copy.deepcopy(rows)
    a, b = [x for x in rows if x["task"] == task and x["arm"] in ("candidate", "current")]
    a["run_id"], b["run_id"] = b["run_id"], a["run_id"]
    return rows
refused("pairs swapped identity, one task, flight-wide run ids", lambda: drb_pairs.pair_runs("drb1", swap(L1, 69), man1))
L1t = ledger("drb1", DRB1, REG1, ("candidate", "current"), per_task)
r = drb_pairs.pair_runs("drb1", swap(L1t, 69), man1)
check("pairs swapped identity, one task, per-task run ids: ACCEPTED (untraceable pair)", r["complete"])
whole = copy.deepcopy(L1)
for x in whole:
    x["arm"] = {"candidate": "current", "current": "candidate"}[x["arm"]]
r = drb_pairs.pair_runs("drb1", whole, man1)
check("pairs whole-ledger arm labels swapped: ACCEPTED (no binary binding)", r["complete"])
ck = copy.deepcopy(L1)
for x in ck:
    x["cost"] = {"canary_rub_k1": 1}
r = drb_pairs.pair_runs("drb1", ck, man1)
check("pairs cost key names are echoed into the report", "canary_rub_k1" in json.dumps(r))
bad = copy.deepcopy(L1); bad[3] = {**bad[3], "status": "draft"}
refused("pairs ungraded draft", lambda: drb_pairs.pair_runs("drb1", bad, man1))
lp = write("ledger-broken.jsonl", jl(L1[:4]) + '{"suite":"drb1","reference":"CANARY-REF-B1"\n')
refused("pairs malformed ledger line", lambda: drb_pairs.pair_runs("drb1", lp, man1), expect_retained=True)

print(f"root {ROOT}: {len(list(ROOT.iterdir()))} synthetic files")
print("FAILED: " + ", ".join(failures) if failures else "all expectations held")
sys.exit(1 if failures else 0)
```

## Planting script

This copies the two modules into a scratch directory and plants one leak in
each, so you can watch the probe fail.

```python holdout-plant
"""Copy the two loaders into a scratch dir and plant one leak in each."""
import shutil, sys
from pathlib import Path

src, dst = Path(sys.argv[1]), Path(sys.argv[2])
shutil.rmtree(dst, ignore_errors=True)
dst.mkdir(parents=True)
for name in ("drb_inputs.py", "drb_pairs.py", "acceptance.toml"):
    shutil.copy(src / name, dst / name)

def patch(name, old, new):
    path = dst / name
    text = path.read_text()
    assert text.count(old) == 1, (name, old)
    path.write_text(text.replace(old, new))

# Plant 1: the DRB-II loader hands the whole record to the candidate.
patch("drb_inputs.py", "        prompts[idx] = task\n", "        prompts[idx] = json.dumps(record)\n")
# Plant 2: a pairing diagnostic echoes the reused run identity.
patch("drb_pairs.py",
      'f"run identity reused across arms {arm_a} and {arm_b}"',
      'f"run identity reused across arms {arm_a} and {arm_b}: {run_ids_by_arm[arm_a] & run_ids_by_arm[arm_b]}"')
print(f"planted 2 leaks in {dst}")
```
