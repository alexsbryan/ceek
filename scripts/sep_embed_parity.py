#!/usr/bin/env python3
"""Check the embed server against the stored SEP question vectors.

  python3 scripts/sep_embed_parity.py \
    --vectors quality/recall/sep-questions.json \
    --endpoint http://127.0.0.1:8082/v1 \
    --out quality/sep-eval/runs/2026-10-29/embedding-parity.json

The stored vectors are the daemon's `/v1/embeddings` of the query prompt,
the question text and the EOS token (docs/SEP_EVAL_PLAN.md step 3). This
embeds the same 21 inputs through the given server and compares each with
its stored vector. The bar: mean cosine >= 0.99 and minimum >= 0.98.

Exit: 0 passed, 1 failed, 3 could-not-judge (the server did not answer).
"""
import argparse
import json
import math
import pathlib
import sys
import urllib.error
import urllib.request


def embed(endpoint: str, model: str, text: str) -> list[float]:
    request = urllib.request.Request(
        endpoint.rstrip("/") + "/embeddings",
        data=json.dumps({"input": [text], "model": model}).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=120) as response:
        return json.load(response)["data"][0]["embedding"]


def cosine(a: list[float], b: list[float]) -> float:
    dot = sum(x * y for x, y in zip(a, b))
    norm = math.sqrt(sum(x * x for x in a)) * math.sqrt(sum(y * y for y in b))
    return dot / norm if norm else 0.0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--vectors", type=pathlib.Path, required=True)
    ap.add_argument("--endpoint", default="http://127.0.0.1:8082/v1")
    ap.add_argument("--out", type=pathlib.Path, default=None)
    ap.add_argument("--mean-bar", type=float, default=0.99)
    ap.add_argument("--min-bar", type=float, default=0.98)
    args = ap.parse_args()

    stored = json.loads(args.vectors.read_text())
    prompt = stored["query_prompt"]
    eos = stored["eos"]
    model = stored["embed_model"]
    rows = []
    try:
        for question in stored["questions"]:
            vector = embed(args.endpoint, model, prompt + question["text"] + eos)
            rows.append(
                {
                    "id": question["id"],
                    "cosine": cosine(vector, question["embedding"]),
                }
            )
    except (urllib.error.URLError, TimeoutError, KeyError, IndexError) as error:
        print(f"could not judge: {args.endpoint}: {error}")
        return 3

    cosines = [row["cosine"] for row in rows]
    mean = sum(cosines) / len(cosines) if cosines else 0.0
    minimum = min(cosines) if cosines else 0.0
    maximum = max(cosines) if cosines else 0.0
    passed = bool(cosines) and mean >= args.mean_bar and minimum >= args.min_bar
    run = {
        "vectors": str(args.vectors),
        "endpoint": args.endpoint,
        "model": model,
        "query_prompt": prompt,
        "eos": eos,
        "questions": rows,
        "mean": mean,
        "min": minimum,
        "max": maximum,
        "mean_bar": args.mean_bar,
        "min_bar": args.min_bar,
        "passed": passed,
    }
    print(
        f"{len(rows)} questions · mean {mean:.6f} (bar {args.mean_bar}) · "
        f"min {minimum:.6f} (bar {args.min_bar}) · "
        f"{'passed' if passed else 'FAILED'}"
    )
    for row in rows:
        print(f"  {row['id']:<52} {row['cosine']:.6f}")
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(run, indent=2) + "\n")
        print(f"wrote {args.out}")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
