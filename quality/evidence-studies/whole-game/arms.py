#!/usr/bin/env python3
"""arms.py: the whole-game arms, one answer schema, one budget (WHOLE_GAME.md section 4).

    arms.py --arm C|D|F|G|N --model flash|deepseek --questions Q.jsonl --source SOURCE.jsonl
            [--corpus GRAPH_ID] --out ANSWERS.jsonl [--run N] [--limit K] [--budget-usd X]

Arms:
- C, closed book: the question alone.
- F, flat search: the question, and tools over the same source bytes: `search` (full-text, BM25, SQLite
  FTS5), `similar` (vector search on the corpus's own embedding model, :18111), `read` (a document, paged).
  Up to 40 tool calls.
- G, the system: the graph's records named in the question (matched against the graph's own record names
  and aliases), each record's bundle as the engine renders it (`ceek-enrich ontology bundle`), and the answer
  given by item number. The harness turns each cited item into {doc, locator: the item's quote}, so the model
  never retypes a quotation (FINDINGS §37). Nothing here knows a family: the same steps for any question.
- N, the engine's query layer: the corpus's grammar (`ontology grammar`) and two tools, `query` (`ontology query`,
  a typed query) and `record` (`ontology bundle`); up to 12 calls; cites claim ids.
- D, the whole graph in one prompt: `ontology table` (every record and claim, one line each) and the question;
  one call; cites claim ids. It runs only while the table fits the model's slot.

Every arm answers in one schema: {"value": ..., "cites": [...]} (C and F cite {"doc", "locator"}; G cites
item numbers; N and D claim ids), or {"absent": true, "coverage": "..."}. scorer.py renders and scores all of them alike.

Models are OpenAI-compatible endpoints: flash (local, :9799, the GGUF's declared sampling) and deepseek
(DeepInfra, DeepSeek-V4.1-Flash-1017, thinking on). DeepInfra spend goes through a reserve-before-call ledger
beside --out (graph-ambition/partner.py's rule: reserve the whole allowance at published rates, no discount).
"""
import argparse
import collections
import hashlib
import json
import os
import pathlib
import re
import sqlite3
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
CEC = pathlib.Path(os.environ.get("CEEK_BIN", ROOT / "target/evidence/debug/ceek-enrich"))
DATA = pathlib.Path(os.environ.get("SOVEREIGN_DATA_DIR",
                                   pathlib.Path.home() / ".svrnmesh/bench-corpora/evidence-studies/test2-data"))
EMBED = "http://127.0.0.1:18111/v1/embeddings"
MAX_TOOL_CALLS = 40
PAGE = 6000
# The one per-question budget (frozen before a run; WHOLE_GAME section 4): tokens in plus out, and wall time.
BUDGET = {"tokens": 400_000, "seconds": 1800, "max_tokens": 16384}

MODELS = {
    "flash": {"url": "http://127.0.0.1:9799/v1/chat/completions", "model": "flash", "key": None,
              # the GGUF's declared sampling (WHOLE_GAME section 4)
              "sampling": {"temperature": 1.0, "top_p": 0.95, "top_k": 20}},
    "deepseek": {"url": "https://api.deepinfra.com/v1/openai/chat/completions",
                 "model": "deepseek-ai/DeepSeek-V4.1-Flash-1017", "key": "DEEPINFRA_KEY",
                 # thinking on: DeepInfra takes reasoning_effort (probed 2026-11-13: none gives 0 reasoning
                 # tokens; "high" gives reasoning). "max" and "xhigh" were accepted too, but are not documented
                 # values, so "high" is the strongest setting known to be honoured.
                 "sampling": {"reasoning_effort": "high"}, "rates": "https://api.deepinfra.com/models/deepseek-ai/DeepSeek-V4.1-Flash-1017"},
}

SCHEMA_TEXT = """Answer with one JSON object and nothing after it:
{"value": <the answer in the form asked: "majority" or "dissent"; a name; a list of names, [] for none; a list of cases>,
 "cites": <the evidence: CITES>}
If the source does not hold the answer, answer {"absent": true, "coverage": "<what you searched, over which documents, and what came back>"}."""
CITE_DOC = 'a list of {"doc": "<document id>", "locator": "<a phrase copied from that document, under 300 characters, that states the fact>"}'
CITE_ITEM = "a list of the item numbers (the n of [En]) whose quotes state the fact"


class Ledger:
    """Reserve before every paid call; settle after. The run stops when the budget would be passed."""
    def __init__(self, path, budget_usd, rates_url):
        self.path, self.budget, self.inflight = path, budget_usd, 0.0
        contract = json.load(urllib.request.urlopen(rates_url, timeout=30))
        self.rates = contract["pricing"]
        (path.parent / "provider.json").write_text(json.dumps(contract, indent=1))

    def spent(self):
        if not self.path.exists():
            return 0.0
        return sum(json.loads(l).get("cost_usd", json.loads(l).get("reserved_usd", 0)) for l in open(self.path))

    lock = threading.Lock()

    def reserve(self, body):
        with self.lock:
            return self._reserve(body)

    def _reserve(self, body):
        inp = len(json.dumps(body).encode())  # a byte per token: a conservative bound
        r = (inp * self.rates["cents_per_input_token"] + body.get("max_tokens", 0) * self.rates["cents_per_output_token"]) / 100
        # in flight: reservations not yet settled count against the budget too
        if self.spent() + self.inflight + r > self.budget:
            raise SystemExit(f"budget: ${self.spent():.4f} + ${r:.4f} > ${self.budget:.2f}")
        self.inflight += r
        return r

    def settle(self, purpose, reserved, usage):
        with self.lock:
            self._settle(purpose, reserved, usage)

    def _settle(self, purpose, reserved, usage):
        self.inflight -= reserved
        cost = (usage.get("prompt_tokens", 0) * self.rates["cents_per_input_token"]
                + usage.get("completion_tokens", 0) * self.rates["cents_per_output_token"]) / 100
        with open(self.path, "a") as f:
            f.write(json.dumps({"purpose": purpose, "reserved_usd": reserved, "cost_usd": cost, "usage": usage}) + "\n")


def chat(model, messages, tools=None, ledger=None, purpose="", timeout=None, max_tokens=None):
    m = MODELS[model]
    body = {"model": m["model"], "messages": messages, "max_tokens": max_tokens or BUDGET["max_tokens"], **m["sampling"]}
    if tools:
        body["tools"] = tools
    headers = {"Content-Type": "application/json"}
    if m["key"]:
        headers["Authorization"] = f"Bearer {os.environ[m['key']]}"
    reserved = ledger.reserve(body) if ledger else 0
    o = json.load(urllib.request.urlopen(urllib.request.Request(m["url"], json.dumps(body).encode(), headers),
                                         timeout=timeout or BUDGET["seconds"]))
    if ledger:
        ledger.settle(purpose, reserved, o.get("usage") or {})
    return o


def last_json(text):
    """The last top-level JSON object in a reply."""
    text = re.sub(r"(?s)<think>.*?</think>", "", text or "")
    dec, i, last = json.JSONDecoder(), 0, None
    while True:
        i = text.find("{", i)
        if i < 0:
            return last
        try:
            obj, end = dec.raw_decode(text, i)
        except ValueError:
            i += 1
            continue
        if isinstance(obj, dict):
            last = obj
        i = end  # skip past it: an object nested inside is not a top-level answer


class Source:
    """F's source. With `reach` (F-reach, --reach-fields), each document also has a header of those metadata fields,
    which search ranks on and grep scans, each hit marked "header:". The rule a header field follows: index a field
    only if the text does not already give it, i.e. the corpus's tables rendered per document (llama.cpp: a PR's
    file_paths is touches.csv, its author is authored.csv). A field the text already gives (llama.cpp's
    issue_mentions, the mention regex over the text) adds no reach and is left out. F-reach is a different arm from
    F: court's F numbers stand under F, and a run declares which it used (operator 2026-11-18, oc-gjdisu)."""

    def __init__(self, path, reach=None):
        self.path = pathlib.Path(path)
        self.reach = list(reach or [])
        self.docs = {}
        for l in open(path):
            d = json.loads(l)
            self.docs[d["id"]] = d
        self.sha = hashlib.sha256(self.path.read_bytes()).hexdigest()[:16]
        # shared by the worker threads, under one lock (a per-thread connection would need its own index)
        self.db = sqlite3.connect(":memory:", check_same_thread=False)
        self.lock = threading.Lock()
        if self.reach:
            self.db.execute("create virtual table t using fts5(id unindexed, case_name, title, text, header)")
            self.db.executemany("insert into t values (?,?,?,?,?)",
                                [(d["id"], d.get("case_name") or "", d.get("title") or "", d.get("text") or "",
                                  self.header(d)) for d in self.docs.values()])
        else:
            self.db.execute("create virtual table t using fts5(id unindexed, case_name, title, text)")
            self.db.executemany("insert into t values (?,?,?,?)",
                                [(d["id"], d.get("case_name") or "", d.get("title") or "", d.get("text") or "") for d in self.docs.values()])
        self._vec = None

    def header(self, d):
        """The reach fields as "field: value" lines; a list's items joined by ", "."""
        lines = []
        for f in self.reach:
            v = d.get(f)
            if v in (None, "", []):
                continue
            lines.append(f"{f}: {', '.join(map(str, v)) if isinstance(v, list) else v}")
        return "\n".join(lines)

    def head(self, d):
        return f"{d['id']} [{d.get('kind')}] {d.get('title') or ''}"

    def grep(self, pattern, max_lines=300):
        """Every line matching a regular expression (case-insensitive), with its document id, as Claude Code's Grep
        gives round 2's F-R: one call can enumerate a corpus-wide pattern, which ranked search cannot."""
        try:
            rx = re.compile(pattern, re.I)
        except re.error as e:
            return f"error: bad pattern: {e}"
        out, n = [], 0
        for d in self.docs.values():
            lines = [("", l) for l in (d.get("text") or "").splitlines()]
            lines += [("header: ", l) for l in self.header(d).splitlines()] if self.reach else []
            for mark, line in lines:
                if rx.search(line):
                    n += 1
                    if len(out) < max_lines:
                        out.append(f"{d['id']}: {mark}{line.strip()[:300]}")
        more = f"\n... {n - len(out)} more matching lines; narrow the pattern" if n > len(out) else ""
        return ("\n".join(out) + more) if out else "no match"

    def search(self, query, k=10):
        k = max(1, min(int(k or 10), 50))
        q = " OR ".join(f'"{w}"' for w in re.findall(r"[\w’']+", query) if len(w) > 1)
        if not q:
            return "no terms"
        with self.lock:
            if self.reach:
                # a document found by its header shows the header's snippet, marked, not a text snippet without a hit
                rows = [(i, s if "[" in s else f"header: {h}") for i, s, h in self.db.execute(
                    "select id, snippet(t, 3, '[', ']', ' … ', 24), snippet(t, 4, '[', ']', ' … ', 24) from t "
                    "where t match ? order by rank limit ?", (q, k)).fetchall()]
            else:
                rows = self.db.execute("select id, snippet(t, 3, '[', ']', ' … ', 24) from t where t match ? order by rank limit ?",
                                       (q, k)).fetchall()
        return "\n".join(f"{self.head(self.docs[i])}\n    {s}" for i, s in rows) or "no match"

    def vectors(self):
        with self.lock:
            return self._vectors()

    def _vectors(self):
        if self._vec is None:
            import numpy as np
            cache = HERE / f".cache/vec-{self.sha}.npz"
            chunks = []
            for d in self.docs.values():
                t = d.get("text") or ""
                for i in range(0, max(len(t), 1), 1600):
                    chunks.append((d["id"], i, t[i:i + 2000]))
            if cache.exists():
                z = np.load(cache, allow_pickle=True)
                vec = z["vec"]
            else:
                vec = []
                for i in range(0, len(chunks), 64):
                    vec += embed([c[2] for c in chunks[i:i + 64]])
                vec = np.array(vec, dtype="float32")
                cache.parent.mkdir(exist_ok=True)
                np.savez(cache, vec=vec)
            vec /= np.linalg.norm(vec, axis=1, keepdims=True) + 1e-9
            self._vec = (chunks, vec)
        return self._vec

    def similar(self, query, k=10):
        import numpy as np
        chunks, vec = self.vectors()
        q = np.array(embed([f"Instruct: Given a question, retrieve passages that answer it\nQuery: {query}"])[0], dtype="float32")
        q /= np.linalg.norm(q) + 1e-9
        top = np.argsort(-(vec @ q))[:k]
        return "\n".join(f"{self.head(self.docs[chunks[i][0]])} @{chunks[i][1]}\n    {chunks[i][2][:240]!r}" for i in top)

    def read(self, doc, page=1):
        d = self.docs.get(doc)
        if not d:
            return f"no document {doc}"
        t = d.get("text") or ""
        pages = max(1, -(-len(t) // PAGE))
        meta = {k: v for k, v in d.items() if k not in ("text",)}
        return f"{json.dumps(meta, ensure_ascii=False)}\npage {page} of {pages}\n{t[(page - 1) * PAGE:page * PAGE]}"


def embed(texts):
    body = {"model": "qwen3-embedding-0.6b", "input": texts}
    o = json.load(urllib.request.urlopen(urllib.request.Request(EMBED, json.dumps(body).encode(),
                                                                {"Content-Type": "application/json"}), timeout=600))
    return [x["embedding"] for x in o["data"]]


TOOLS = [
    {"type": "function", "function": {"name": "search", "description": "Full-text search (BM25) over every document. Returns up to k (default 10, at most 50) document ids, kinds, titles and snippets.",
                                      "parameters": {"type": "object", "properties": {"query": {"type": "string"}, "k": {"type": "integer"}}, "required": ["query"]}}},
    {"type": "function", "function": {"name": "grep", "description": "Every line of every document matching a regular expression (case-insensitive), each with its document id; up to 300 lines, with a count of the rest.",
                                      "parameters": {"type": "object", "properties": {"pattern": {"type": "string"}}, "required": ["pattern"]}}},
    {"type": "function", "function": {"name": "similar", "description": "Vector search over every document by meaning. Returns document ids, titles and passages.",
                                      "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}}},
    {"type": "function", "function": {"name": "read", "description": f"Read a document by id: its fields, and its text in pages of {PAGE} characters.",
                                      "parameters": {"type": "object", "properties": {"doc": {"type": "string"}, "page": {"type": "integer"}}, "required": ["doc"]}}},
]


# What the corpus is, as the prompts say it. The defaults are the court text, so a court run's prompts are byte-identical
# to before --about existed; --about replaces both with one description, and drops the court answer forms from
# SCHEMA_TEXT (m4, the llama.cpp slice, 2026-11-18: arms.py was court-specific in its prompts, its answer examples
# and its start-up probe).
ABOUT = "a corpus of United States Supreme Court cases"
ABOUT_F = "a corpus of United States Supreme Court cases (reports, opinions, and oral argument turns)"


def arm_c(q, model, ledger):
    msgs = [{"role": "user", "content": f"{q['question']}\n\n{SCHEMA_TEXT.replace('CITES', CITE_DOC)}"}]
    o = chat(model, msgs, ledger=ledger, purpose=f"C {q['qid']}")
    return o, msgs + [o["choices"][0]["message"]]


def arm_f(q, model, src, ledger):
    sys_msg = (f"You answer questions about {ABOUT_F} using only the corpus, through the tools. "
               "Cite the documents that state the fact.")
    msgs = [{"role": "system", "content": sys_msg},
            {"role": "user", "content": f"{q['question']}\n\n{SCHEMA_TEXT.replace('CITES', CITE_DOC)}"}]
    calls, usage = 0, {"prompt_tokens": 0, "completion_tokens": 0}
    t0 = time.time()
    final = False
    # The budget is reserved before a call, not checked after it (oc-x94dkx, 2026-11-15): F-Q's dissent-from-0388
    # finished at 460,824 tokens against 400,000, because a check of completed usage lets the next call, whose prompt
    # is the whole conversation, run past it. A tool call is sent only if it fits; else the answer turn is taken now,
    # and the answer turn is always granted, its overrun recorded (budget_enforced_at) and counted in the cost. Only
    # the tool call is reserved, not the answer after it: reserving both left F at 60-75% of the nominal budget,
    # stricter than the check behind check 7's F-R, and an arm's enforcement may not be stricter than the one behind
    # a number it is compared with (oc-x94dkx, 2026-11-15). A call's cost is reserved as the last prompt and
    # completion, the messages added since at 3 characters a token, and max_tokens; time as the longest call so far.
    last_tokens, added_from, longest, budget_at = 0, 0, 0.0, None
    while True:
        spent = usage["prompt_tokens"] + usage["completion_tokens"]
        reserve = last_tokens + len(json.dumps(msgs[added_from:])) // 3 + BUDGET["max_tokens"]
        elapsed = time.time() - t0
        over = (f"{MAX_TOOL_CALLS} tool calls" if calls >= MAX_TOOL_CALLS else
                f"{BUDGET['tokens']} tokens" if spent + reserve > BUDGET["tokens"] else
                f"{BUDGET['seconds']} seconds" if elapsed + longest > BUDGET["seconds"] else None)
        if over and not final:
            budget_at = {"call": calls, "over": over, "spent": spent, "reserved": reserve, "seconds": round(elapsed, 1)}
            # Every budget is told, and the answer asked for, whichever runs out first. Stopping in silence left the
            # model no turn to answer in: at the call cap in dev run 2 (18 of 200 empty), and at the token budget
            # in check 7's F2 (17 of 76, in the cross-case families).
            msgs.append({"role": "user", "content": f"The budget ({over}) is used up. Give your final answer now, "
                         f"from what you have found, as the JSON object asked for."})
            final = True
        c0 = time.time()
        o = chat(model, msgs, tools=None if final else TOOLS, ledger=ledger, purpose=f"F {q['qid']} {calls}")
        longest = max(longest, time.time() - c0)
        u = o.get("usage") or {}
        for k in usage:
            usage[k] += u.get(k, 0)
        last_tokens = u.get("prompt_tokens", 0) + u.get("completion_tokens", 0)
        m = o["choices"][0]["message"]
        msgs.append({k: v for k, v in m.items() if k in ("role", "content", "tool_calls", "reasoning_content") and v})
        added_from = len(msgs)
        tc = m.get("tool_calls") or []
        if final or not tc:
            o["usage"] = usage
            o["tool_calls_made"] = calls
            o["budget_enforced_at"] = budget_at
            return o, msgs
        for c in tc:
            calls += 1
            try:
                a = json.loads(c["function"]["arguments"] or "{}")
                f = c["function"]["name"]
                out = (src.search(a["query"], a.get("k")) if f == "search" else src.grep(a["pattern"]) if f == "grep" else src.similar(a["query"]) if f == "similar"
                       else src.read(a["doc"], int(a.get("page") or 1)) if f == "read" else f"no tool {f}")
            except Exception as e:  # a malformed call is answered, not fatal: the model sees what went wrong
                out = f"error: {e}"
            msgs.append({"role": "tool", "tool_call_id": c["id"], "content": out})


# N, the engine answering (operator, 2026-11-16: "no study-side answer or query path; a study calls engine
# verbs"). The model is shown the corpus's declared ontology and the typed-query grammar as the engine prints them
# (`ceek-enrich ontology grammar`), and it has two engine verbs as tools: `query`, a typed query run by `ceek-enrich
# ontology query` (the engine's matcher, tally and cited rows), and `record`, one record's view (`ontology bundle`).
# It cites the claims the rows carry, by id, and the harness turns each into {doc, locator: the claim's quote}. This
# file does no matching, linking or ranking of its own.
N_MAX_CALLS = 12
RECORD_CHARS = 24000


def engine(args, stdin_file=None):
    out = subprocess.run([str(CEC), *args], capture_output=True, text=True,
                         env={**os.environ, "SOVEREIGN_DATA_DIR": str(DATA)})
    if out.returncode:
        raise RuntimeError(out.stderr.strip()[-400:])
    return out.stdout


N_TOOLS = [
    {"type": "function", "function": {"name": "query", "description": "Run one typed query over the knowledge base (the grammar is in the system message). Returns the matching records, each with the statements (claim ids, documents, quotes, fields) that put it in the answer, and notes on what could not be judged.",
                                      "parameters": {"type": "object", "properties": {"query": {"type": "object", "description": "The typed query JSON object."}}, "required": ["query"]}}},
    {"type": "function", "function": {"name": "record", "description": "One record's whole view by name or id: every statement about it, numbered, with quotes and documents.",
                                      "parameters": {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}}},
]


def n_query(corpus, q, said):
    import tempfile
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
        json.dump(q, f)
    try:
        o = json.loads(engine(["ontology", "query", corpus, "--file", f.name, "--json"]))
    finally:
        os.unlink(f.name)
    lines = [o.get("headline") or ""]
    for r in o.get("rows") or []:
        lines.append(f"- {r['name']}")
        for c in r.get("cites") or []:
            said[c["claim"]] = c
            fields = {k: (v.get("name") if isinstance(v, dict) else v) for k, v in (c.get("fields") or {}).items()}
            lines.append(f"    {c['claim']} [{c.get('kind')}] about {c.get('about')!r} {json.dumps(fields, ensure_ascii=False)} \"{' '.join((c.get('quote') or '').split())[:240]}\" (in {c.get('doc')})")
    lines += [f"note: {n}" for n in o.get("notes") or []]
    return "\n".join(lines)


def record_view(corpus, name, limit=None):
    """N's `record` tool: one record's view as the engine renders it (`ontology bundle`), cut to `limit` characters
    (RECORD_CHARS) at the last whole line inside it, so a citation token is either shown whole or not shown, with a
    visible note when the cut leaves evidence out (oc-eaagai, 2026-11-22; the maintainer check's N saw a silent cut)."""
    limit = RECORD_CHARS if limit is None else limit
    full = engine(["ontology", "bundle", corpus, name])
    if len(full) <= limit:
        return full
    shown = full[:limit]
    shown = shown[: shown.rfind("\n") + 1] if "\n" in shown else ""
    return shown + f"[cut: shown {len(shown)} of {len(full)} characters; the rest of this record is not shown]\n"


def arm_n(q, model, corpus, grammar, ledger):
    sys_msg = (f"You answer questions about {ABOUT} from its knowledge base, "
               "only through the tools: `query` runs a typed query, `record` shows one record's statements. "
               "Write the typed query the question asks for; check the rows and notes; query again if the first "
               "query was too narrow or too broad. Cite statements by their claim ids.\n\n" + grammar)
    cite = ('a list of the citation tokens (each "cite:..." exactly as a tool result shows it under a statement) '
            'of the statements that state the fact; an item label such as E1 is not a citation')
    msgs = [{"role": "system", "content": sys_msg},
            {"role": "user", "content": f"{q['question']}\n\n{SCHEMA_TEXT.replace('CITES', cite)}"}]
    said, calls, usage, final = {}, 0, {"prompt_tokens": 0, "completion_tokens": 0}, False
    while True:
        if calls >= N_MAX_CALLS and not final:
            msgs.append({"role": "user", "content": f"The budget ({N_MAX_CALLS} tool calls) is used up. Give your final answer now, as the JSON object asked for."})
            final = True
        o = chat(model, msgs, tools=None if final else N_TOOLS, ledger=ledger, purpose=f"N {q['qid']} {calls}")
        for k in usage:
            usage[k] += (o.get("usage") or {}).get(k, 0)
        m = o["choices"][0]["message"]
        msgs.append({k: v for k, v in m.items() if k in ("role", "content", "tool_calls", "reasoning_content") and v})
        tc = m.get("tool_calls") or []
        a = last_json(m.get("content")) or {}
        # A final message that is a typed query, not an answer (dissents-across-0384: the model wrote the right
        # query as its reply instead of calling the tool), is run as the query it is and counted as a call.
        if not final and not tc and "target_type" in a and not ({"value", "absent"} & a.keys()):
            calls += 1
            try:
                out = n_query(corpus, a, said)
            except Exception as e:
                out = f"error: {e}"
            msgs.append({"role": "user", "content": f"That was a typed query, not the answer; it was run:\n{out}\n\n"
                                                    "Answer with the JSON object asked for, or call a tool."})
            continue
        if final or not tc:
            o["rendered_cites"] = [{"doc": said[c]["doc"], "locator": said[c]["quote"], "item": c} if c in said
                                   else {"doc": None, "locator": None, "item": str(c)} for c in (a.get("cites") or [])]
            o["usage"], o["tool_calls_made"] = usage, calls
            return o, msgs
        for c in tc:
            calls += 1
            try:
                a = json.loads(c["function"]["arguments"] or "{}")
                f = c["function"]["name"]
                if f == "query":
                    tq = a["query"] if isinstance(a["query"], dict) else json.loads(a["query"])
                    out = n_query(corpus, tq, said)
                elif f == "record":
                    out = record_view(corpus, a["name"])
                else:
                    out = f"no tool {f}"
            except Exception as e:  # a refused query is answered, not fatal: the engine's refusal is the feedback
                out = f"error: {e}"
            msgs.append({"role": "tool", "tool_call_id": c["id"], "content": out})


def graph_names(corpus):
    atoms = json.load(open(DATA / "indexes" / corpus / "atlas/atoms.json"))["atoms"]
    names = []
    for a in atoms:
        if a["atom_type"] == "Entity":
            d = a["data"]
            for n in [d["canonical_name"], *(d.get("aliases") or [])]:
                if n and len(n) > 2:
                    names.append((n, d["canonical_name"]))
    return names


def link(question, names):
    """The graph's records whose name or alias the question contains, longest first, none inside another."""
    found, spans = [], []
    for n, canon in sorted(names, key=lambda x: -len(x[0])):
        for m in re.finditer(rf"(?i)(?<![\w]){re.escape(n)}(?![\w])", question):
            if any(a <= m.start() and m.end() <= b for a, b in spans):
                continue
            spans.append(m.span())
            if canon not in found:
                found.append(canon)
    return found


def bundle(corpus, record, as_json):
    out = subprocess.run([str(CEC), "ontology", "bundle", corpus, record] + (["--json"] if as_json else []),
                         capture_output=True, text=True, env={**os.environ, "SOVEREIGN_DATA_DIR": str(DATA)})
    if out.returncode:
        raise RuntimeError(out.stderr.strip()[-400:])
    return json.loads(out.stdout) if as_json else out.stdout



# D, the whole graph in one prompt (pilot 2 dev; oc-x94dkx, 2026-11-17): the engine's `ontology table` (every record and
# every claim, one line each, as the query verb cites a claim; no quotes, 153,169 tokens on wg-base) in the system
# message, the question after it, one call, no tools. It is the rival a name match cannot be on questions about records
# they do not name, and it exists only while the table fits the slot. The table is first so the server can reuse it as a
# cached prefix across questions; each answer records the server's timings (prompt_n, cache_n) so that reuse is measured.
# A cited claim id is turned into {doc, locator: the claim's quote} from the table's JSON, as N's are from the query's.
# D's call timeout: its answer cap (BUDGET max_tokens) at the measured decode rate with the table in context, 7.4
# tokens a second on Flash (dev, 2026-11-17: 16,384 tokens is about 2,200 s), so the token cap ends an answer, never
# the clock. BUDGET's 1,800 s cut D's first answer in the cache check while it was still writing.
D_SECONDS = 3600


def d_system(text):
    return (f"You answer questions about {ABOUT} from its knowledge base, "
            "given whole below: every record and every claim, one line each. Cite statements by their claim ids.\n\n" + text)


def d_warm(model, table):
    """Prefill the table once, before any question, so its cost is its own line and not the first question's
    (the cache check: 153,401 tokens took 1,657 s, and the second question reused 153,251 of them)."""
    t0 = time.time()
    o = chat(model, [{"role": "system", "content": d_system(table[0])}, {"role": "user", "content": "Ready?"}],
             timeout=D_SECONDS * 2, max_tokens=1)
    return {"seconds": round(time.time() - t0, 1), "usage": o.get("usage"), "timings": o.get("timings")}


def arm_d(q, model, table, ledger):
    text, claims = table
    sys_msg = d_system(text)
    cite = 'a list of the claim ids (e.g. "claim-1773") of the statements, from the knowledge base, that state the fact'
    msgs = [{"role": "system", "content": sys_msg},
            {"role": "user", "content": f"{q['question']}\n\n{SCHEMA_TEXT.replace('CITES', cite)}"}]
    o = chat(model, msgs, ledger=ledger, purpose=f"D {q['qid']}", timeout=D_SECONDS)
    a = last_json(o["choices"][0]["message"].get("content")) or {}
    o["rendered_cites"] = [{"doc": claims[c]["doc"], "locator": claims[c]["quote"], "item": c} if c in claims
                           else {"doc": None, "locator": None, "item": str(c)} for c in map(str, a.get("cites") or [])]
    # the trace keeps the question and the answer, not the 400 KB table it was asked under (its hash is in the row)
    return o, [{"role": "system", "content": f"<ontology table, sha256 {hashlib.sha256(text.encode()).hexdigest()[:16]}>"}] + msgs[1:] + [o["choices"][0]["message"]]


def arm_g(q, model, corpus, names, ledger):
    records = link(q["question"], names)
    views, items = [], {}
    for r in records:
        b = bundle(corpus, r, True)
        for it in b["items"]:
            items[(r, it["n"])] = it
        views.append(f"=== {r} ===\n" + bundle(corpus, r, False))
    if not records:
        views.append("(the question names no record of the graph)")
    many = len(records) > 1
    cite = CITE_ITEM if not many else 'a list of "RECORD#n" strings: the record\'s name as headed, # and the item number'
    msgs = [{"role": "user", "content": "The evidence graph's view of the records the question names:\n\n" + "\n\n".join(views)
             + f"\n\nQuestion: {q['question']}\n\n{SCHEMA_TEXT.replace('CITES', cite)}"}]
    o = chat(model, msgs, ledger=ledger, purpose=f"G {q['qid']}")
    a = last_json(o["choices"][0]["message"].get("content")) or {}
    cites = []
    for c in a.get("cites") or []:
        r, n = (str(c).rsplit("#", 1) if many and "#" in str(c) else (records[0] if records else None, c))
        try:
            it = items.get((r, int(str(n).strip().lstrip("E[").rstrip("]"))))
        except ValueError:
            it = None
        cites.append({"doc": it["document"], "locator": it["quote"], "item": str(c)} if it else {"doc": None, "locator": None, "item": str(c)})
    o["rendered_cites"] = cites
    o["records"] = records
    return o, msgs


def rare_word(src):
    """The least frequent word of five or more letters in the corpus's middle document (ties by the word)."""
    docs = list(src.docs.values())
    df = collections.Counter(w for d in docs for w in set(re.findall(r"[a-z]{5,}", (d.get("text") or "").lower())))
    mid = docs[len(docs) // 2]
    words = set(re.findall(r"[a-z]{5,}", (mid.get("text") or "").lower()))
    return min(words, key=lambda w: (df[w], w)) if words else "the"


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--arm", choices=["C", "D", "F", "G", "N"], required=True)
    ap.add_argument("--model", choices=list(MODELS), required=True)
    ap.add_argument("--questions", required=True)
    ap.add_argument("--source", required=True)
    ap.add_argument("--corpus")
    ap.add_argument("--out", type=pathlib.Path, required=True)
    ap.add_argument("--run", type=int, default=1)
    ap.add_argument("--limit", type=int)
    ap.add_argument("--qids")
    ap.add_argument("--budget-usd", type=float, default=0.0)
    ap.add_argument("--workers", type=int, default=1)
    ap.add_argument("--about", help="what the corpus is, for the prompts (default: the court corpus's text)")
    ap.add_argument("--reach-fields", help="F-reach: comma-separated metadata fields F's search and grep also cover "
                    "(see Source); without it F is the F court's numbers were made with")
    args = ap.parse_args()
    if args.about:
        global ABOUT, ABOUT_F, SCHEMA_TEXT
        ABOUT = ABOUT_F = args.about
        SCHEMA_TEXT = SCHEMA_TEXT.replace('"majority" or "dissent"; ', "")
    qs = [json.loads(l) for l in open(args.questions)]
    if args.qids:
        want = set(args.qids.split(","))
        qs = [q for q in qs if q["qid"] in want]
    qs = qs[:args.limit] if args.limit else qs
    src = Source(args.source, args.reach_fields.split(",") if args.reach_fields else None) if args.arm == "F" else None
    if src:
        # every tool answers before any question is asked: a tool that errors would otherwise reach the model
        # as an error string and come back as "absent" (dev run 1, 2026-11-13: SQLite across threads, and no
        # numpy, failed every search and every vector call without stopping the run)
        # Probed with a word of a middle document that few documents hold, so the probe exercises retrieval, not only
        # a non-empty index (oc-gjdisu, m4): "court" or "cuda" is in most documents of its corpus.
        word = rare_word(src)
        for name, probe in (("search", lambda: src.search(word)), ("grep", lambda: src.grep(word)), ("similar", lambda: src.similar(word)),
                            ("read", lambda: src.read(next(iter(src.docs))))):
            out = probe()
            if not out or out.startswith(("error", "no ")):
                sys.exit(f"tool {name} is not working: {out[:200]!r}")
    names = graph_names(args.corpus) if args.arm == "G" else None
    # The answering server's geometry, recorded apart from read-config (which describes the read): the server
    # may be restarted between the read and the answers with another context or slot count (oc-x94dkx).
    server = None
    if not MODELS[args.model]["key"]:
        props = json.load(urllib.request.urlopen(MODELS[args.model]["url"].replace("/v1/chat/completions", "/props"), timeout=30))
        server = {"build": props.get("build_info"), "model": props.get("model_path"), "slots": props.get("total_slots"),
                  "n_ctx": (props.get("default_generation_settings") or {}).get("n_ctx")}
    read_config = graph_sha = view_bin = None
    grammar = engine(["ontology", "grammar", args.corpus]) if args.arm == "N" else None
    table = None
    if args.arm == "D":
        table = (engine(["ontology", "table", args.corpus]),
                 {c["claim"]: c for c in json.loads(engine(["ontology", "table", args.corpus, "--json"]))["claims"]})
        warm = d_warm(args.model, table)
        with open(args.out.with_suffix(".warm.jsonl"), "a") as f:
            f.write(json.dumps({"run": args.run, "table_sha256": hashlib.sha256(table[0].encode()).hexdigest(), **warm}) + "\n")
        print(f"table prefilled: {warm['seconds']}s {warm['timings']}", flush=True)
    if args.arm in ("D", "G", "N"):
        rc = DATA / "enrichment" / args.corpus / "read-config.json"
        if not rc.exists():
            sys.exit(f"no read-config for {args.corpus}: its graph was not read by whole-game/read.sh")
        read_config = json.load(open(rc))["id"]
        # the graph G answers from, by its atoms' hash: a base pass and a placebo pass are exchangeable only when
        # this is equal (and the server geometry is)
        graph_sha = hashlib.sha256((DATA / "indexes" / args.corpus / "atlas/atoms.json").read_bytes()).hexdigest()
        # the binary that renders G's view (CEEK_BIN), recorded apart from the binary that read the graph (read_config):
        # since record-bundle-v13 the view is rendered by target/evidence-answer while the read binary stays frozen
        # (oc-x94dkx, 2026-11-15)
        view_bin = {"path": str(CEC), "sha256": hashlib.sha256(CEC.read_bytes()).hexdigest()}
    ledger = Ledger(args.out.with_suffix(".usage.jsonl"), args.budget_usd, MODELS[args.model]["rates"]) if MODELS[args.model]["key"] else None
    done = set()
    if args.out.exists():
        done = {json.loads(l)["qid"] for l in open(args.out)}
    trace = args.out.with_suffix(".trace.jsonl")
    write = threading.Lock()
    stop = threading.Event()

    def one(q):
        if stop.is_set():
            return
        t0 = time.time()
        try:
            o, msgs = (arm_c(q, args.model, ledger) if args.arm == "C" else
                       arm_f(q, args.model, src, ledger) if args.arm == "F" else
                       arm_n(q, args.model, args.corpus, grammar, ledger) if args.arm == "N" else
                       arm_d(q, args.model, table, ledger) if args.arm == "D" else
                       arm_g(q, args.model, args.corpus, names, ledger))
            content = o["choices"][0]["message"].get("content")
            a = last_json(content) or {}
            ans = {"qid": q["qid"], "value": a.get("value"), "absent": bool(a.get("absent")), "coverage": a.get("coverage"),
                   "cites": o.get("rendered_cites", a.get("cites") or []), "parsed": bool(a),
                   "usage": o.get("usage"), "tool_calls": o.get("tool_calls_made"), "budget_enforced_at": o.get("budget_enforced_at"),
                   "seconds": round(time.time() - t0, 1),
                   "finish": o["choices"][0].get("finish_reason"), "arm": args.arm, "reach_fields": args.reach_fields, "model": args.model, "run": args.run,
                   "read_config": read_config, "server": server,
                   "graph_sha256": graph_sha if args.arm in ("D", "G", "N") else None,
                   "view_binary": view_bin if args.arm in ("D", "G", "N") else None,
                   # the server's own prompt accounting: prompt_n processed, cache_n reused from the slot's cache
                   "timings": o.get("timings")}
        except SystemExit as e:  # the budget: stop taking questions, record nothing for this one
            stop.set()
            print(f"{q['qid']}: stopped: {e}", flush=True)
            return
        except Exception as e:  # an arm that fails on a question is recorded as such, never skipped
            ans, msgs = {"qid": q["qid"], "value": None, "cites": [], "error": str(e)[-500:], "arm": args.arm,
                         "model": args.model, "run": args.run, "seconds": round(time.time() - t0, 1)}, []
        with write:
            with open(args.out, "a") as f:
                f.write(json.dumps(ans, ensure_ascii=False) + "\n")
            with open(trace, "a") as f:
                f.write(json.dumps({"qid": q["qid"], "messages": msgs}, ensure_ascii=False) + "\n")
        print(f"{q['qid']}: {ans.get('value')!r} cites={len(ans.get('cites') or [])} {ans.get('error', '')[:80]} {ans['seconds']}s", flush=True)

    with ThreadPoolExecutor(args.workers) as pool:
        list(pool.map(one, [q for q in qs if q["qid"] not in done]))
    if stop.is_set():
        sys.exit("stopped at the budget")


if __name__ == "__main__":
    main()
