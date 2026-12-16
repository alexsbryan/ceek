#!/usr/bin/env python3
"""Run the labelled quote bench against a live ceek-serve.

  python3 scripts/quote_bench.py \
    --bank quality/quotes/bank.json \
    --endpoint http://127.0.0.1:9843 \
    --out quality/quotes/runs/2026-10-29/align.json

The bench asks the service's `/oicp/v1/align` about each quote and records
whether it is verbatim, differs, or is nowhere. The red lines are the point
of the differentiator: a verbatim quote must be verbatim, a fabricated quote
must not be, and a quote must not align to the source it was falsely
attributed to. An ellipsis must be reported as an elision.

The verify part asks `/oicp/v1/verify` about a supported and a fabricated
claim and records false-pass and false-fail. The checker needs a judge
model; without one the route answers `could_not_judge` and this script says
so instead of inventing a verdict.

Exit: 0 passed, 1 a red line failed, 3 the align endpoint could not judge.
"""
import argparse
import json
import pathlib
import sys
import time
import urllib.error
import urllib.request


def post(endpoint: str, path: str, body: dict) -> dict:
    request = urllib.request.Request(
        endpoint.rstrip("/") + path,
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=120) as response:
        return json.load(response)


def align(endpoint: str, corpus: str, quote: str) -> dict:
    return post(endpoint, "/oicp/v1/align", {"quote": quote, "corpora": [corpus], "limit": 3})


def align_result(response: dict) -> dict:
    alignments = response.get("alignments") or []
    differences = sorted(
        {difference["kind"] for alignment in alignments for difference in alignment.get("differences", [])}
    )
    sources = sorted(
        {
            alignment["span"]["document"]["source"]["id"]
            for alignment in alignments
            if alignment.get("span", {}).get("document", {}).get("source", {}).get("id")
        }
    )
    if any(not alignment.get("differences") for alignment in alignments):
        result = "verbatim"
    elif alignments:
        result = "differs"
    else:
        result = "nowhere"
    return {
        "result": result,
        "differences": differences,
        "sources": sources,
        "coverage": max((alignment.get("coverage", 0.0) for alignment in alignments), default=None),
    }


def expected_ok(case: dict, measured: dict) -> bool:
    expect = case["expect"]
    if expect == "verbatim":
        return measured["result"] == "verbatim"
    if expect == "aligned":
        return measured["result"] in ("verbatim", "differs")
    if expect == "differs":
        return measured["result"] == "differs"
    if expect == "not_verbatim":
        return measured["result"] != "verbatim"
    if expect == "not_source":
        return case.get("source") not in measured["sources"]
    if expect == "any":
        return True
    return False


def verify(endpoint: str, corpus: str, unit: str) -> dict:
    return post(
        endpoint,
        "/oicp/v1/verify",
        {"unit": unit, "corpora": [corpus], "tier": "checker"},
    )


def verify_result(response: dict) -> tuple[str, str]:
    claims = response.get("claims") or []
    if not claims:
        return "could_not_judge", "no claims in the response"
    verdict = claims[0].get("verdict") or {}
    kind = verdict.get("kind", "could_not_judge")
    if kind == "could_not_judge":
        return kind, verdict.get("reason", "")
    return kind, claims[0].get("rung", "")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bank", type=pathlib.Path, required=True)
    ap.add_argument("--endpoint", default="http://127.0.0.1:9843")
    ap.add_argument("--out", type=pathlib.Path, default=None)
    ap.add_argument("--no-verify", action="store_true")
    args = ap.parse_args()
    bank = json.loads(args.bank.read_text())
    corpus = bank["corpus"]

    align_cases = []
    align_unavailable = []
    for case in bank.get("align", []):
        started = time.time()
        try:
            response = align(args.endpoint, corpus, case["quote"])
        except (urllib.error.URLError, TimeoutError) as error:
            align_unavailable.append(f"{case['id']}: {error}")
            align_cases.append(
                {
                    "id": case["id"],
                    "kind": case["kind"],
                    "expect": case["expect"],
                    "result": "could_not_judge",
                    "reason": str(error),
                    "ok": False,
                }
            )
            continue
        measured = align_result(response)
        unavailable = response.get("corpora_unavailable") or []
        if unavailable:
            measured["result"] = "could_not_judge"
            measured["reason"] = unavailable[0].get("reason", "")
        align_cases.append(
            {
                "id": case["id"],
                "kind": case["kind"],
                "expect": case["expect"],
                "result": measured["result"],
                "differences": measured["differences"],
                "sources": measured["sources"],
                "coverage": measured["coverage"],
                "reason": measured.get("reason"),
                "ok": measured["result"] != "could_not_judge" and expected_ok(case, measured),
                "elapsed_ms": int((time.time() - started) * 1000),
            }
        )

    def count(result: str) -> int:
        return sum(1 for case in align_cases if case["result"] == result)

    verbatim = [case for case in align_cases if case["kind"] == "verbatim"]
    fabricated = [case for case in align_cases if case["kind"] == "fabricated"]
    wrong_source = [case for case in align_cases if case["kind"] == "wrong_source"]
    ellipsis = [case for case in align_cases if case["kind"] == "ellipsis"]
    summary = {
        "cases": len(align_cases),
        "verbatim": count("verbatim"),
        "differs": count("differs"),
        "nowhere": count("nowhere"),
        "could_not_judge": count("could_not_judge"),
        "verbatim_recall": (
            sum(1 for case in verbatim if case["ok"]) / len(verbatim) if verbatim else None
        ),
        "fabricated_not_verbatim": (
            sum(1 for case in fabricated if case["ok"]) / len(fabricated) if fabricated else None
        ),
        "wrong_source_misses": sum(1 for case in wrong_source if not case["ok"]),
        "ellipsis_elided": (
            sum(1 for case in ellipsis if "elided" in case.get("differences", [])) / len(ellipsis)
            if ellipsis
            else None
        ),
    }
    align_passed = all(case["ok"] for case in align_cases) and not align_unavailable

    verify_report = {"available": False, "cases": [], "false_pass": 0, "false_fail": 0, "could_not_judge": 0}
    if not args.no_verify:
        for case in bank.get("verify", []):
            try:
                response = verify(args.endpoint, corpus, case["unit"])
                kind, detail = verify_result(response)
            except (urllib.error.URLError, TimeoutError) as error:
                kind, detail = "could_not_judge", str(error)
            entry = {"id": case["id"], "kind": case["kind"], "verdict": kind, "detail": detail}
            if kind == "could_not_judge":
                verify_report["could_not_judge"] += 1
            elif case["kind"] == "fabricated":
                if kind == "supported":
                    verify_report["false_pass"] += 1
                    entry["false_pass"] = True
            elif kind != "supported":
                verify_report["false_fail"] += 1
                entry["false_fail"] = True
            verify_report["cases"].append(entry)
        verify_report["available"] = verify_report["could_not_judge"] < len(bank.get("verify", []))
        verify_report["passed"] = (
            (verify_report["false_pass"] == 0 and verify_report["false_fail"] == 0)
            if verify_report["available"]
            else None
        )
    else:
        verify_report["passed"] = None

    run = {
        "bank": str(args.bank),
        "endpoint": args.endpoint,
        "corpus": corpus,
        "align": {"cases": align_cases, "summary": summary, "passed": align_passed},
        "verify": verify_report,
        "passed": align_passed
        and (verify_report.get("passed") is not False),
    }
    print(
        f"align: {summary['cases']} cases · verbatim {summary['verbatim']} · "
        f"differs {summary['differs']} · nowhere {summary['nowhere']} · "
        f"could-not-judge {summary['could_not_judge']}"
    )
    print(
        f"  verbatim recall {fmt(summary['verbatim_recall'])} · "
        f"fabricated not-verbatim {fmt(summary['fabricated_not_verbatim'])} · "
        f"wrong-source misses {summary['wrong_source_misses']} · "
        f"ellipsis elided {fmt(summary['ellipsis_elided'])}"
    )
    for case in align_cases:
        if not case["ok"]:
            print(f"  FAILED {case['id']}: expected {case['expect']}, got {case['result']}")
    if not args.no_verify:
        if verify_report["available"]:
            print(
                f"verify: {len(verify_report['cases'])} cases · "
                f"false-pass {verify_report['false_pass']} · "
                f"false-fail {verify_report['false_fail']} · "
                f"could-not-judge {verify_report['could_not_judge']}"
            )
        else:
            print(
                "verify: could not judge — "
                + (verify_report["cases"][0]["detail"] if verify_report["cases"] else "no checker")
            )
    print("passed" if run["passed"] else "failed")
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(run, indent=2) + "\n")
        print(f"wrote {args.out}")
    if summary["could_not_judge"]:
        return 3
    return 0 if run["passed"] else 1


def fmt(value):
    return "none" if value is None else f"{value:.4f}"


if __name__ == "__main__":
    sys.exit(main())
