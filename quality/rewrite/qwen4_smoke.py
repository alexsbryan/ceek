"""Supervisor-only synthetic grading probe. No trial data, scoring receipts or model management."""

import argparse
import http.client
import json
from pathlib import Path
import runpy
import sys
from types import SimpleNamespace

MODEL = "qwen4-35b-a3b"
TASK = (
    "State the number of crates delivered and explain the change from the previous day."
)
REPORT = (
    "The depot received 12 crates, up from 8 yesterday because a second truck arrived."
)


def request(path, body=None):
    # One fixed llama-server. Avoid proxy settings, redirects and provider retries.
    conn = http.client.HTTPConnection("127.0.0.1", 28081, timeout=60)
    try:
        if body is None:
            conn.request("GET", path)
        else:
            conn.request(
                "POST", path, json.dumps(body), {"Content-Type": "application/json"}
            )
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError(f"Qwen4 probe stopped at {path}, HTTP {response.status}")
        return json.load(response)
    finally:
        conn.close()


def chat(prompt):
    props = request("/props")
    if props.get("model_alias") != MODEL or props.get("is_sleeping") is not False:
        raise RuntimeError("Qwen4 is absent or asleep")
    slots = request("/slots")
    if (
        len(slots) != props.get("total_slots")
        or sum(slot.get("is_processing") is False for slot in slots) < 2
    ):
        raise RuntimeError("Insufficient spare slots")
    reply = request(
        "/v1/chat/completions",
        {
            "model": MODEL,
            "messages": [{"role": "user", "content": prompt}],
            "temperature": 0,
            "max_tokens": 1200,
            "chat_template_kwargs": {"enable_thinking": False},
        },
    )
    choice = reply["choices"][0]
    if reply.get("model") != MODEL or choice["finish_reason"] != "stop":
        raise RuntimeError("Unexpected model or incomplete reply")
    return choice["message"]["content"]


def fact(root):
    sys.path.insert(0, str(root / "drb"))
    from vendor.utils.validate import prompt_template_en

    prompt = prompt_template_en.format(
        reference=REPORT,
        statements="1. The depot received 12 crates.\n2. The depot received 87 crates.",
    )
    rows = json.loads(chat(prompt).replace("```json", "").replace("```", ""))
    return [(r["idx"], r["result"]) for r in rows] == [
        (1, "supported"),
        (2, "unsupported"),
    ]


def drb2(root):
    instrument = runpy.run_path(str(root / "drb2/drb2-score.py"))
    items = ["Reports 12 crates received.", "Reports 87 crates received."]
    rows, _ = instrument["query_batch"](
        items, TASK, {}, REPORT, SimpleNamespace(call=chat), 1
    )
    return rows and [(r["rubric_item"], r["score"]) for r in rows] == list(
        zip(items, [1, 0])
    )


def race(root):
    instrument = runpy.run_path(str(root / "drb/overall-derivation/score_race.py"))
    instrument["check_clone"]()
    dims = instrument["DIMS"]
    criteria = {
        "dimension_weight": dict.fromkeys(dims, 1 / len(dims)),
        "criterions": {
            d: [
                {
                    "criterion": d,
                    "explanation": "Assess " + d.replace("_", " "),
                    "weight": 1,
                }
            ]
            for d in dims
        },
    }
    prompt = instrument["build_prompt"](TASK, REPORT, "A truck.", criteria)
    raw = instrument["extract_json_from_markdown"](chat(prompt))
    verdict = json.loads(raw)
    if instrument["unscorable"](verdict):
        return False
    record = instrument["compute_record"](0, verdict, TASK, {0: criteria})
    return 0.5 < record["overall_score"] <= 1


if __name__ == "__main__":
    probes = {"fact": fact, "race": race, "drb2": drb2}
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("instrument", choices=probes)
    parser.add_argument(
        "history", type=Path, help="Trusted research/deep-research checkout"
    )
    args = parser.parse_args()
    if not probes[args.instrument](args.history.resolve()):
        sys.exit("Qwen4 synthetic control failed")
    print(f"{MODEL} synthetic {args.instrument} control passed. No parity credit.")
