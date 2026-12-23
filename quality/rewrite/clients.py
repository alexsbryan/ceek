"""Differential client suite for CLI, MCP, chat, HTTP and the live views.

This module is a scenario owner for :mod:`trials`.  It accepts explicit paths
to a recipe, a prepared JSONL corpus and an edited copy of that corpus, plus a
candidate ``ceek`` binary.  It uses only public candidate commands and local
loopback HTTP, and never reads expected answers from an input.

The scenario:

* compares the writer and read-only capability manifests and the full
  registered operation inventory through CLI, MCP, chat and HTTP;
* runs the same requests through all four adapters and records the actual
  transport response before comparing normalized values;
* checks that a read-only client cannot install and leaves no root behind;
* checks that an unauthorized path is refused before I/O by MCP, chat and
  HTTP while the CLI explicitly authorizes paths it is given;
* checks partial selectors, a mismatched record hash and an absent original
  record, with no digest-only fallback;
* drives the live ``/map``, ``/explore`` and ``/claims`` assets and the read
  port behind them, including receipt navigation, revision refresh, stale
  views and an old pin that keeps its exact bytes;
* records a correction and a kept query, edits the source, and observes the
  changed journal state and the restored state.

Run from the repository root with explicit paths::

    python3 quality/rewrite/clients.py run \\
        --binary rewrite/target/debug/ceek \\
        --recipe /tmp/case/recipe.json \\
        --records /tmp/case/records.jsonl \\
        --records-edited /tmp/case/records-edited.jsonl \\
        --work /tmp/case/work

The command prints one detailed JSON observation object to stdout.  When
called as a trial scenario, ``run(ctx)`` writes the detailed observations and
the raw transport responses to the private raw directory and returns only
counts, pins, flags and normalized refusal fields so raw corpus text never
enters the redacted summary.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import urlencode

from trials import TrialError

GET_ROUTES = {
    "capabilities": "/v1/capabilities",
    "progress": "/v1/corpus/progress",
    "corrections": "/v1/corpus/corrections",
    "describe": "/v1/corpus/describe",
}

CLI_ALIASES = {
    "keep": "keep-query",
    "archive": "inspect-archive",
    "links": "join",
}

# Runs inside the candidate's environment as a separate command.  It starts
# one private loopback `ceek serve` child, performs a bounded list of HTTP
# exchanges and stops the child before printing the raw responses as JSON.
HTTP_RUNNER = r"""
import http.client
import json
import pathlib
import socket
import subprocess
import sys
import time

binary, config_path = sys.argv[1], sys.argv[2]
config = json.loads(pathlib.Path(config_path).read_text(encoding="utf-8"))
probe = socket.socket()
probe.bind(("127.0.0.1", 0))
port = probe.getsockname()[1]
probe.close()
argv = [binary, *config.get("global_args", []), "serve", "--bind", f"127.0.0.1:{port}"]
if config.get("write"):
    argv.append("--write")
proc = subprocess.Popen(
    argv,
    cwd=config["cwd"],
    env=config["env"],
    stdin=subprocess.DEVNULL,
    stdout=subprocess.PIPE,
    stderr=subprocess.PIPE,
)
try:
    deadline = time.time() + 10
    while True:
        try:
            connection = socket.create_connection(("127.0.0.1", port), timeout=0.2)
            connection.close()
            break
        except OSError:
            if proc.poll() is not None:
                err = proc.stderr.read().decode("utf-8", errors="replace")
                raise SystemExit("http runner: server exited: " + err)
            if time.time() > deadline:
                raise SystemExit("http runner: server did not listen")
            time.sleep(0.03)
    responses = []
    for request in config["requests"]:
        method = request.get("method", "GET")
        path = request["path"]
        query = request.get("query", "")
        headers = dict(request.get("headers", {}))
        headers.setdefault("Host", f"127.0.0.1:{port}")
        body = request.get("body")
        payload = None
        if body is not None:
            payload = json.dumps(body, ensure_ascii=False).encode("utf-8")
            headers.setdefault("Content-Type", "application/json")
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
        target = path + (("?" + query) if query else "")
        connection.request(method, target, body=payload, headers=headers)
        response = connection.getresponse()
        data = response.read()
        response_headers = {key.lower(): value for key, value in response.getheaders()}
        connection.close()
        responses.append(
            {
                "status": response.status,
                "headers": response_headers,
                "body": data.decode("utf-8", errors="replace"),
            }
        )
finally:
    if proc.poll() is None:
        proc.kill()
    try:
        proc.communicate(timeout=5)
    except Exception:
        proc.kill()
        proc.wait()
print(json.dumps({"responses": responses}, ensure_ascii=False))
"""


class ClientsError(TrialError):
    """A scenario input, candidate command or differential check did not hold."""


@dataclass(frozen=True)
class _Result:
    returncode: int
    stdout: bytes
    stderr: bytes


def _clean_env() -> dict[str, str]:
    return {
        "PATH": os.environ.get("PATH", ""),
        "LC_ALL": "C",
        "LANG": "C",
    }


class _LocalCommand:
    """Subprocess command surface matching the trial context's ``command``."""

    def __init__(self, work: Path):
        self.work = work

    def __call__(
        self,
        argv,
        *,
        cwd=None,
        env=None,
        timeout=None,
        check=True,
    ):
        try:
            completed = subprocess.run(
                [str(arg) for arg in argv],
                cwd=None if cwd is None else str(cwd),
                env=None if env is None else {str(k): str(v) for k, v in env.items()},
                capture_output=True,
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired:
            raise ClientsError("candidate command timed out") from None
        except OSError as error:
            raise ClientsError(
                f"candidate command could not start: {type(error).__name__}"
            ) from None
        result = _Result(completed.returncode, completed.stdout, completed.stderr)
        if check and result.returncode != 0:
            raise ClientsError(f"candidate command exited with code {result.returncode}")
        return result


def _write_json(path: Path, value) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
        encoding="utf-8",
    )
    return path


def _input_path(value, label: str) -> Path:
    path = Path(value)
    if not path.is_file():
        raise ClientsError(f"missing {label} input")
    return path.resolve()


def _parse_json(data, label: str):
    try:
        return json.loads(data)
    except (TypeError, ValueError, UnicodeDecodeError):
        raise ClientsError(f"{label} is not valid JSON") from None


def _operation_route(operation: str) -> tuple[str, str]:
    if operation in GET_ROUTES:
        return "GET", GET_ROUTES[operation]
    if operation == "recipe-test":
        return "POST", "/v1/recipe/test"
    return "POST", f"/v1/corpus/{operation}"


def _http_request(operation: str, args: dict) -> dict:
    method, path = _operation_route(operation)
    if method == "GET":
        query = urlencode(
            {key: str(value) for key, value in sorted(args.items()) if value is not None}
        )
        return {"method": method, "path": path, "query": query}
    return {"method": method, "path": path, "body": args}


def _normalize_cli_error(stderr: str) -> dict:
    text = stderr.strip()
    if text.startswith("Error: "):
        text = text[len("Error: ") :]
    message = text.splitlines()[0] if text else ""
    result = {"kind": "cli_error", "message": message}
    match = re.search(r"(read-only|writer) capability cannot perform ([\w-]+)", text)
    if match:
        result.update(
            kind="capability_denied",
            capability=match.group(1),
            operation=match.group(2),
        )
        return result
    match = re.search(r"missing exact selector: ([\w_]+)", text)
    if match:
        result.update(kind="missing_selector", field=match.group(1))
        return result
    match = re.search(r"missing field [`\"']?([\w_]+)", text)
    if match:
        result.update(
            kind="missing_selector",
            field=match.group(1),
            cli_serde=True,
        )
        return result
    if "outside allowed roots" in text or "outside allowed root" in text:
        result["kind"] = "path_denied"
        return result
    if "unsupported host version" in text:
        result["kind"] = "unsupported_version"
        return result
    if "mismatch" in text.lower():
        result["kind"] = "operation"
        return result
    if "not held" in text.lower():
        result["kind"] = "operation"
        result["refusal_kind"] = "missing"
        return result
    return result


def _normalize_structured_error(error: dict) -> dict:
    code = error.get("code", "error")
    kind = "operation" if code == "operation_failed" else code
    detail = error.get("detail")
    detail = detail if isinstance(detail, dict) else {}
    result = {"kind": kind, "message": error.get("message", "")}
    if "capability" in detail:
        result["capability"] = detail["capability"]
    if "operation" in detail:
        result["operation"] = detail["operation"]
    if "field" in detail:
        result["field"] = detail["field"]
    if "path" in detail:
        result["path"] = detail["path"]
    if isinstance(detail.get("kind"), str):
        result["refusal_kind"] = detail["kind"]
    return result


def _normalize_http_error(error: dict) -> dict:
    kind = error.get("kind", "error")
    result = {"kind": kind, "message": error.get("message", "")}
    if "capability" in error:
        result["capability"] = error["capability"]
    if "operation" in error:
        result["operation"] = error["operation"]
    if "selector" in error:
        result["field"] = error["selector"]
    if "path" in error:
        result["path"] = error["path"]
    detail = error.get("detail")
    if isinstance(detail, dict) and isinstance(detail.get("kind"), str):
        result["refusal_kind"] = detail["kind"]
    return result


def _normalize_response(adapter: str, raw: dict) -> tuple[str, object]:
    if adapter == "cli":
        if raw["returncode"] == 0:
            try:
                return "ok", json.loads(raw["stdout"])
            except ValueError:
                return "text", raw["stdout"]
        return "error", _normalize_cli_error(raw["stderr"])
    if adapter == "mcp":
        response = raw["response"]
        if "error" in response:
            return "error", {
                "kind": "rpc_error",
                "message": response["error"].get("message", ""),
            }
        result = response.get("result", {})
        if result.get("isError"):
            error = result.get("structuredContent", {}).get("error", {})
            return "error", _normalize_structured_error(error)
        return "ok", result.get("structuredContent")
    if adapter == "chat":
        result = raw["response"]
        if result.get("is_error"):
            error = result.get("structured", {}).get("error", {})
            return "error", _normalize_structured_error(error)
        return "ok", result.get("structured")
    if adapter == "http":
        body = raw["body"]
        parsed = {}
        if body:
            try:
                parsed = json.loads(body)
            except ValueError:
                parsed = {}
        if raw["status"] >= 400 or (isinstance(parsed, dict) and "error" in parsed):
            error = parsed.get("error") if isinstance(parsed, dict) else None
            if not isinstance(error, dict):
                error = {"kind": "http_error", "message": body[:200]}
            return "error", _normalize_http_error(error)
        return "ok", parsed
    raise ClientsError(f"unknown adapter {adapter}")


class _Scenario:
    def __init__(self, binary, work: Path, command, charge, write_raw):
        self.binary = Path(binary)
        self.work = work
        self.command = command
        self._charge = charge or (lambda key, amount=1: None)
        self._write_raw = write_raw
        self._counter = 0
        self.transport: dict[str, dict[str, object]] = {
            "cli": {},
            "mcp": {},
            "chat": {},
            "http": {},
        }

    def charge(self, key: str, amount=1) -> None:
        self._charge(key, amount)

    def temp_json(self, label: str, value) -> Path:
        self._counter += 1
        safe = re.sub(r"[^A-Za-z0-9_.-]+", "-", label).strip("-") or "input"
        path = self.work / "derived" / f"{self._counter:03d}-{safe}.json"
        return _write_json(path, value)

    def run(self, argv, *, charge: str | None = "searches", label: str = "command"):
        if charge is not None:
            self.charge(charge)
        result = self.command(
            [str(arg) for arg in argv],
            cwd=self.work,
            env=_clean_env(),
            timeout=60,
            check=False,
        )
        return result

    def cli_argv(self, operation: str, args: dict, *, read_only: bool):
        root = args.get("root")
        argv = [str(self.binary)]
        if read_only:
            argv.append("--read-only")
        if root is not None:
            argv.extend(["--root", str(root)])
        argv.extend(self._cli_operation(operation, args))
        return argv

    def _cli_operation(self, operation: str, args: dict) -> list[str]:
        if operation == "capabilities":
            return ["capabilities"]
        if operation == "recipe-test":
            return ["recipe-test", str(args["recipe"]), str(args["source"])]
        if operation in ("progress", "describe", "rebuild"):
            return [operation]
        if operation == "select":
            out = ["select"]
            for key, value in sorted(args.get("fields", {}).items()):
                out.extend(["--field", f"{key}={value}"])
            if args.get("contains") is not None:
                out.extend(["--contains", str(args["contains"])])
            out.extend(["--limit", str(args["limit"])])
            return out
        if operation == "groups":
            out = ["groups"]
            for key, value in sorted(args.get("fields", {}).items()):
                out.extend(["--field", f"{key}={value}"])
            if args.get("contains") is not None:
                out.extend(["--contains", str(args["contains"])])
            out.extend(["--by", str(args["by"])])
            out.extend(["--offset", str(args.get("offset", 0))])
            out.extend(["--limit", str(args["limit"])])
            return out
        if operation == "ask":
            out = ["ask", str(args["field"])]
            if args.get("subject") is not None:
                out.extend(["--subject", str(args["subject"])])
            if args.get("value") is not None:
                out.extend(["--value", str(args["value"])])
            return out
        if operation == "search":
            return ["search", str(args["input"])]
        if operation == "rulings":
            out = ["rulings"]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("rulings-at", args["at"]))])
            return out
        if operation == "join":
            out = [
                "join",
                str(args["left_root"]),
                str(args["right_root"]),
                "--left-field",
                str(args["left_field"]),
                "--right-field",
                str(args["right_field"]),
                "--offset",
                str(args.get("offset", 0)),
                "--limit",
                str(args["limit"]),
            ]
            if args.get("left_at") is not None:
                out.extend(["--left-at", str(self.temp_json("left-at", args["left_at"]))])
            if args.get("right_at") is not None:
                out.extend(
                    ["--right-at", str(self.temp_json("right-at", args["right_at"]))]
                )
            return out
        if operation == "align":
            out = [
                "align",
                str(args["left_root"]),
                str(args["right_root"]),
                str(args["input"]),
            ]
            if args.get("left_at") is not None:
                out.extend(["--left-at", str(self.temp_json("align-left-at", args["left_at"]))])
            if args.get("right_at") is not None:
                out.extend(
                    [
                        "--right-at",
                        str(self.temp_json("align-right-at", args["right_at"])),
                    ]
                )
            return out
        if operation in (
            "verify",
            "prove",
            "falsify",
            "consult",
            "citation-chain",
            "challenge",
            "questions",
        ):
            out = [operation, str(args["input"])]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json(f"{operation}-at", args["at"]))])
            return out
        if operation == "survey":
            out = ["survey", *[str(root) for root in args["roots"]]]
            if args.get("pins") is not None:
                out.extend(["--pins", str(self.temp_json("survey-pins", args["pins"]))])
            query = args["query"]
            out.extend(["--field", str(query["field"])])
            if query.get("subject") is not None:
                out.extend(["--subject", str(query["subject"])])
            if query.get("value") is not None:
                out.extend(["--value", str(query["value"])])
            return out
        if operation == "map":
            out = ["map"]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("map-at", args["at"]))])
            if args.get("since") is not None:
                out.extend(["--since", str(self.temp_json("map-since", args["since"]))])
            if args.get("group_by") is not None:
                out.extend(["--group-by", str(args["group_by"])])
            if args.get("time_by") is not None:
                out.extend(["--time-by", str(args["time_by"])])
            return out
        if operation == "explore":
            out = ["explore"]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("explore-at", args["at"]))])
            if args.get("since") is not None:
                out.extend(["--since", str(self.temp_json("explore-since", args["since"]))])
            for key, value in sorted(args.get("fields", {}).items()):
                out.extend(["--field", f"{key}={value}"])
            if args.get("contains") is not None:
                out.extend(["--contains", str(args["contains"])])
            if args.get("by") is not None:
                out.extend(["--by", str(args["by"])])
            out.extend(["--limit", str(args.get("limit", 10))])
            return out
        if operation == "claims":
            out = ["claims"]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("claims-at", args["at"]))])
            if args.get("since") is not None:
                out.extend(["--since", str(self.temp_json("claims-since", args["since"]))])
            return out
        if operation == "open-document":
            at_path = self.temp_json("open-document-at", args["at"])
            return [
                "open-document",
                "--at",
                str(at_path),
                str(args["document"]),
                str(args.get("record_hash", "")),
            ]
        if operation == "read":
            citation = args["citation"]
            if isinstance(citation, str):
                path = Path(citation)
            else:
                path = self.temp_json("read-citation", citation)
            return ["read", str(path)]
        if operation in ("corrections",):
            return ["corrections", str(args["journal"])]
        if operation == "keep-query":
            query = args["query"]
            out = [
                "keep",
                str(args["journal"]),
                str(args["name"]),
                str(query["field"]),
            ]
            if query.get("subject") is not None:
                out.extend(["--subject", str(query["subject"])])
            if query.get("value") is not None:
                out.extend(["--value", str(query["value"])])
            return out
        if operation == "update-journal":
            return ["update-journal", str(args["journal"])]
        if operation == "inspect-archive":
            return ["archive", str(args["journal"])]
        if operation == "verify-package":
            return ["verify-package", str(args["package"]), str(args["reference"])]
        if operation == "pack":
            return ["pack", str(args["directory"])]
        if operation == "install":
            return ["install", str(args["directory"]), str(args["reference"])]
        if operation == "check":
            out = ["check", str(args["row"])]
            if args.get("citation_only"):
                out.append("--citation-only")
            return out
        if operation == "compare":
            return ["compare", str(args["receipt"])]
        if operation == "correction":
            out = ["correction", str(args["journal"]), str(args["input"])]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("correction-at", args["at"]))])
            return out
        if operation == "build":
            out = ["build", str(args["recipe"]), str(args["source"])]
            if args.get("refresh"):
                out.append("--refresh")
            return out
        if operation == "refresh":
            out = ["build", str(args["recipe"]), str(args["source"]), "--refresh"]
            return out
        if operation == "publish":
            out = [
                "publish",
                str(args["directory"]),
                "--license",
                str(args["license"]),
                "--grant",
                str(args["grant"]),
            ]
            if args.get("at") is not None:
                out.extend(["--at", str(self.temp_json("publish-at", args["at"]))])
            return out
        if operation == "research":
            out = ["research", str(args["plan"]), str(args["run"])]
            if args.get("step"):
                out.append("--step")
            return out
        if operation == "resume":
            out = ["resume", str(args["run"])]
            if args.get("plan") is not None:
                out.extend(["--plan", str(args["plan"])])
            return out
        if operation == "reuse":
            return ["reuse", str(args["run"]), str(args["destination"])]
        if operation == "verify-run":
            return ["verify-run", str(args["report"]), str(args["plan"])]
        if operation == "render-verified":
            return ["render-verified", str(args["report"]), str(args["plan"])]
        raise ClientsError(f"CLI mapping is missing for {operation}")

    def call_cli(self, operation: str, args: dict, *, read_only: bool = False) -> dict:
        result = self.run(
            self.cli_argv(operation, args, read_only=read_only), label=operation
        )
        return {
            "returncode": result.returncode,
            "stdout": result.stdout.decode("utf-8", errors="replace"),
            "stderr": result.stderr.decode("utf-8", errors="replace"),
        }

    def _run_mcp_batch(self, calls: list[tuple[str, str, dict]], *, root, read_only):
        lines = [
            json.dumps(
                {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": {"protocolVersion": "2025-06-18"},
                }
            )
        ]
        id_to_label = {}
        for index, (label, operation, args) in enumerate(calls, start=2):
            id_to_label[index] = label
            lines.append(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": index,
                        "method": "tools/call",
                        "params": {"name": operation, "arguments": args},
                    }
                )
            )
        self._counter += 1
        stdin_path = self.work / "derived" / f"mcp-{self._counter:03d}.jsonl"
        stdin_path.parent.mkdir(parents=True, exist_ok=True)
        stdin_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        global_args = []
        if root is not None:
            global_args.extend(["--root", str(root)])
        if read_only:
            global_args.append("--read-only")
        argv = [
            "sh",
            "-c",
            'stdin=$1; shift; exec "$@" < "$stdin"',
            "sh",
            str(stdin_path),
            str(self.binary),
            *global_args,
            "mcp",
        ]
        if not read_only:
            argv.append("--write")
        result = self.run(argv, label="mcp")
        if result.returncode != 0:
            raise ClientsError(f"MCP command exited with code {result.returncode}")
        stdout = result.stdout.decode("utf-8", errors="replace")
        raw_by_id = {}
        for line in stdout.splitlines():
            if not line.strip():
                continue
            parsed = _parse_json(line, "MCP response")
            raw_by_id[parsed.get("id")] = {"line": line, "response": parsed}
        output = {}
        for index, label in id_to_label.items():
            if index not in raw_by_id:
                raise ClientsError(f"MCP response missing for {label}")
            output[label] = raw_by_id[index]
        return output

    def _run_chat_batch(self, calls: list[tuple[str, str, dict]], *, root, read_only):
        payload = [
            {
                "id": label,
                "type": "function",
                "function": {
                    "name": operation,
                    "arguments": json.dumps(args, ensure_ascii=False, sort_keys=True),
                },
            }
            for label, operation, args in calls
        ]
        self._counter += 1
        calls_path = self.work / "derived" / f"chat-{self._counter:03d}.json"
        calls_path.parent.mkdir(parents=True, exist_ok=True)
        calls_path.write_text(
            json.dumps(payload, ensure_ascii=False, sort_keys=True, indent=2) + "\n",
            encoding="utf-8",
        )
        argv = [str(self.binary)]
        if read_only:
            argv.append("--read-only")
        if root is not None:
            argv.extend(["--root", str(root)])
        argv.extend(["chat", str(calls_path)])
        result = self.run(argv, label="chat")
        if result.returncode != 0:
            raise ClientsError(f"chat command exited with code {result.returncode}")
        parsed = _parse_json(result.stdout.decode("utf-8", errors="replace"), "chat output")
        if not isinstance(parsed, list):
            raise ClientsError("chat output must be a list")
        by_id = {item.get("tool_call_id"): item for item in parsed if isinstance(item, dict)}
        output = {}
        for label, _, _ in calls:
            if label not in by_id:
                raise ClientsError(f"chat result missing for {label}")
            output[label] = {"response": by_id[label]}
        return output

    def _run_http_batch(
        self, calls: list[tuple[str, str, dict]], *, root, read_only
    ):
        requests = [_http_request(operation, args) for _, operation, args in calls]
        global_args = []
        if root is not None:
            global_args.extend(["--root", str(root)])
        if read_only:
            global_args.append("--read-only")
        self._counter += 1
        config_path = self.work / "derived" / f"http-{self._counter:03d}.json"
        _write_json(
            config_path,
            {
                "global_args": global_args,
                "write": not read_only,
                "cwd": str(self.work),
                "env": _clean_env(),
                "requests": requests,
            },
        )
        result = self.run(
            ["python3", "-c", HTTP_RUNNER, str(self.binary), str(config_path)],
            label="http",
        )
        if result.returncode != 0:
            detail = result.stderr.decode("utf-8", errors="replace").strip()
            raise ClientsError(f"HTTP runner failed: {detail[:300]}")
        parsed = _parse_json(result.stdout.decode("utf-8", errors="replace"), "HTTP output")
        responses = parsed.get("responses", [])
        if len(responses) != len(calls):
            raise ClientsError("HTTP runner returned the wrong response count")
        return {
            label: response
            for (label, _, _), response in zip(calls, responses)
        }

    def run_batches(
        self,
        calls_by_adapter: dict[str, list[tuple[str, str, dict]]],
        *,
        root=None,
        read_only: bool = False,
    ) -> dict[str, dict[str, dict]]:
        output: dict[str, dict[str, dict]] = {}
        for adapter in ("cli", "mcp", "chat", "http"):
            calls = calls_by_adapter.get(adapter, [])
            if not calls:
                output[adapter] = {}
                continue
            if adapter == "cli":
                output[adapter] = {
                    label: self.call_cli(operation, args, read_only=read_only)
                    for label, operation, args in calls
                }
            elif adapter == "mcp":
                output[adapter] = self._run_mcp_batch(
                    calls, root=root, read_only=read_only
                )
            elif adapter == "chat":
                output[adapter] = self._run_chat_batch(
                    calls, root=root, read_only=read_only
                )
            else:
                output[adapter] = self._run_http_batch(
                    calls, root=root, read_only=read_only
                )
            for label, raw in output[adapter].items():
                self.transport[adapter][label] = raw
        return output

    def mcp_tools(self, *, root=None, read_only=False):
        lines = [
            json.dumps(
                {
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "initialize",
                    "params": {"protocolVersion": "2025-06-18"},
                }
            ),
            json.dumps({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        ]
        self._counter += 1
        stdin_path = self.work / "derived" / f"mcp-tools-{self._counter:03d}.jsonl"
        stdin_path.parent.mkdir(parents=True, exist_ok=True)
        stdin_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        global_args = []
        if root is not None:
            global_args.extend(["--root", str(root)])
        if read_only:
            global_args.append("--read-only")
        argv = [
            "sh",
            "-c",
            'stdin=$1; shift; exec "$@" < "$stdin"',
            "sh",
            str(stdin_path),
            str(self.binary),
            *global_args,
            "mcp",
        ]
        if not read_only:
            argv.append("--write")
        result = self.run(argv, label="mcp-tools")
        if result.returncode != 0:
            raise ClientsError("MCP tools/list command exited nonzero")
        responses = {}
        for line in result.stdout.decode("utf-8", errors="replace").splitlines():
            if line.strip():
                parsed = _parse_json(line, "MCP response")
                responses[parsed.get("id")] = parsed
        tools = responses.get(2, {}).get("result", {}).get("tools", [])
        return [tool.get("name") for tool in tools if isinstance(tool, dict)]

def _cli_help_operations(scenario: _Scenario) -> list[str]:
    result = scenario.run([str(scenario.binary), "--help"], label="help")
    if result.returncode != 0:
        raise ClientsError("CLI --help failed")
    text = result.stdout.decode("utf-8", errors="replace")
    start = text.find("Commands:")
    operations = []
    if start >= 0:
        for line in text[start:].splitlines()[1:]:
            if not line.startswith("  "):
                if operations:
                    break
                continue
            token = line.strip().split()[0]
            if token in ("help", "serve", "mcp", "chat"):
                continue
            operations.append(CLI_ALIASES.get(token, token))
    if "refresh" not in operations:
        operations.append("refresh")
    return sorted(set(operations))


def _record_doc(records_path: Path, document: str) -> str:
    for line in records_path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        record = json.loads(line)
        if record.get("id") == document:
            return record.get("content", "")
    raise ClientsError(f"record {document} is missing from input")


def _execute(
    binary,
    *,
    recipe: Path,
    records: Path,
    records_edited: Path,
    work: Path,
    command,
    charge,
    write_raw,
):
    if work.exists():
        if not work.is_dir() or any(work.iterdir()):
            raise ClientsError("work directory must be new or empty")
    else:
        work.mkdir(parents=True)
    scenario = _Scenario(binary, work, command, charge, write_raw)
    inputs_dir = work / "inputs"
    inputs_dir.mkdir()
    staged_recipe = inputs_dir / recipe.name
    staged_records = inputs_dir / records.name
    staged_records_edited = inputs_dir / records_edited.name
    staged_recipe.write_bytes(recipe.read_bytes())
    staged_records.write_bytes(records.read_bytes())
    staged_records_edited.write_bytes(records_edited.read_bytes())
    recipe_value = _parse_json(staged_recipe.read_text(encoding="utf-8"), "recipe input")
    fields = list(recipe_value.get("ontology", {}).get("fields", {}))
    if not fields:
        raise ClientsError("recipe input must declare at least one field")
    field = sorted(fields)[0]
    root = work / "store"
    root_edited = work / "store-edited"
    derived = work / "derived"
    derived.mkdir()
    outside_root = work.parent / f"{work.name}-outside-corpus"
    suffix = 1
    while outside_root.exists():
        suffix += 1
        outside_root = work.parent / f"{work.name}-outside-corpus-{suffix}"

    pin1 = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "build",
                str(staged_recipe),
                str(staged_records),
            ],
            label="build",
        ).stdout.decode("utf-8", errors="replace"),
        "initial build pin",
    )
    pin2_alt = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root_edited),
                "build",
                str(staged_recipe),
                str(staged_records_edited),
            ],
            label="build-edited",
        ).stdout.decode("utf-8", errors="replace"),
        "edited build pin",
    )

    initial_map = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "map",
                "--group-by",
                "bucket",
                "--time-by",
                "date",
            ],
            label="map-setup",
        ).stdout.decode("utf-8", errors="replace"),
        "initial map",
    )
    documents = initial_map.get("documents", [])
    if not documents:
        raise ClientsError("initial map has no documents")
    document = documents[0]["document"]
    old_hash = documents[0]["record_hash"]
    old_text = _record_doc(staged_records, document)

    initial_claims = _parse_json(
        scenario.run(
            [str(binary), "--root", str(root), "claims"], label="claims-setup"
        ).stdout.decode("utf-8", errors="replace"),
        "initial claims",
    )
    claims = initial_claims.get("claims", [])
    if not claims:
        raise ClientsError("initial claims are empty")
    chosen_claim = next(
        (
            claim
            for claim in claims
            if claim.get("citation", {}).get("document") == document
            and claim.get("fact", {}).get("field") == field
        ),
        claims[0],
    )
    old_citation = chosen_claim["citation"]

    edited_claims = _parse_json(
        scenario.run(
            [str(binary), "--root", str(root_edited), "claims"],
            label="claims-edited-setup",
        ).stdout.decode("utf-8", errors="replace"),
        "edited claims",
    )
    edited_claim = next(
        (
            claim
            for claim in edited_claims.get("claims", [])
            if claim.get("citation", {}).get("document") == document
            and claim.get("fact", {}).get("field") == chosen_claim["fact"]["field"]
        ),
        None,
    )
    if edited_claim is None:
        raise ClientsError("edited claims lost the chosen claim")

    ask_receipt = _parse_json(
        scenario.run(
            [str(binary), "--root", str(root), "ask", field], label="ask-setup"
        ).stdout.decode("utf-8", errors="replace"),
        "ask receipt",
    )
    ask_file = _write_json(derived / "ask-receipt.json", ask_receipt)
    row_file = _write_json(derived / "ask-row.json", ask_receipt["answer"]["rows"][0])

    statements = [
        {
            "text": f"Record {document} has {chosen_claim['fact']['value']}.",
            "claim": chosen_claim["fact"],
            "witnesses": [old_citation],
        },
        {
            "text": f"Record {document} has a contradicted value.",
            "claim": {
                "subject": chosen_claim["fact"]["subject"],
                "field": chosen_claim["fact"]["field"],
                "value": "£999999",
            },
            "witnesses": [old_citation],
        },
    ]
    statements_path = _write_json(derived / "statements.json", statements)
    correction_input = {
        "statement_index": 1,
        "statement": statements[1],
        "corrected": statements[0]["text"],
        "reason": "matches the reopened witness",
        "witnesses": [old_citation],
    }
    correction_path = _write_json(derived / "correction.json", correction_input)
    consult_path = _write_json(
        derived / "consult.json",
        {"text": chosen_claim["quote"], "stretch": None, "limit": 10},
    )
    chain_path = _write_json(
        derived / "chain.json",
        {"citation": old_citation, "depth": 1, "limit": 5},
    )
    challenge_path = _write_json(
        derived / "challenge.json",
        {"claim": chosen_claim["fact"], "witnesses": [old_citation]},
    )
    question_path = _write_json(
        derived / "question.json",
        {
            "question": "What do the records declare?",
            "proposal": {
                "subquestions": [
                    {
                        "id": "sq-main",
                        "text": f"What is {field}?",
                        "targets": [
                            {"field": field, "subject": None, "value": None}
                        ],
                    }
                ],
                "drafts": [],
            },
            "budget": {"searches": 1, "fetches": 2, "rounds": 1},
            "committed": [],
        },
    )
    prove_path = _write_json(
        derived / "prove.json",
        {"query": "holder", "claim": field, "claimed": "record"},
    )
    search_path = _write_json(
        derived / "search.json",
        {"words": "record", "meaning": None, "embeddings": None, "limit": 5},
    )
    left_text = _record_doc(staged_records, document)
    right_text = _record_doc(staged_records_edited, document)
    left_anchor = {
        "start": old_citation["start"],
        "end": old_citation["end"],
        "quote": chosen_claim["quote"],
    }
    right_citation = edited_claim["citation"]
    right_anchor = {
        "start": right_citation["start"],
        "end": right_citation["end"],
        "quote": edited_claim["quote"],
    }
    align_input = {
        "left": [
            {
                "document": document,
                "fields": {
                    "key": {"text": "same"},
                    "value": {"text": chosen_claim["fact"]["value"]},
                },
                "anchor": left_anchor,
            }
        ],
        "right": [
            {
                "document": document,
                "fields": {
                    "key": {"text": "same"},
                    "value": {"text": edited_claim["fact"]["value"]},
                },
                "anchor": right_anchor,
            }
        ],
        "spec": {
            "keys": [{"left": "key", "right": "key"}],
            "values": [{"left": "value", "right": "value"}],
        },
    }
    align_path = _write_json(derived / "align.json", align_input)

    package = work / "package"
    pack_result = scenario.run(
        [
            str(binary),
            "--root",
            str(root),
            "pack",
            str(package),
        ],
        label="pack-setup",
    )
    if pack_result.returncode != 0:
        raise ClientsError("pack setup failed")
    reference_path = _write_json(
        derived / "reference.json",
        _parse_json(pack_result.stdout.decode("utf-8", errors="replace"), "pack reference"),
    )

    correction_journal = work / "corrections.json"
    keep_journal = work / "kept.json"
    scenario.run(
        [
            str(binary),
            "--root",
            str(root),
            "correction",
            str(correction_journal),
            str(correction_path),
        ],
        label="correction-setup",
    )
    scenario.run(
        [
            str(binary),
            "--root",
            str(root),
            "keep",
            str(keep_journal),
            "main",
            field,
            "--subject",
            chosen_claim["fact"]["subject"],
        ],
        label="keep-setup",
    )

    # Capability manifests through all four adapters, writer and read-only.
    capability_calls = [("capabilities", "capabilities", {})]
    writer_caps_raw = scenario.run_batches(
        {adapter: capability_calls for adapter in ("cli", "mcp", "chat", "http")},
        root=root,
        read_only=False,
    )
    read_only_caps_raw = scenario.run_batches(
        {adapter: capability_calls for adapter in ("cli", "mcp", "chat", "http")},
        root=root,
        read_only=True,
    )
    writer_caps = {
        adapter: _normalize_response(adapter, raw["capabilities"])[1]
        for adapter, raw in writer_caps_raw.items()
    }
    read_only_caps = {
        adapter: _normalize_response(adapter, raw["capabilities"])[1]
        for adapter, raw in read_only_caps_raw.items()
    }
    registered = list(writer_caps["cli"].get("operations", []))
    operation_count = len(registered)

    mcp_tool_names = scenario.mcp_tools(root=root, read_only=False)
    cli_inventory = _cli_help_operations(scenario)
    reachability_calls = [
        (f"reachability:{op}", op, {}) for op in registered
    ]
    reachability_raw = scenario.run_batches(
        {adapter: reachability_calls for adapter in ("mcp", "chat", "http")},
        root=root,
        read_only=False,
    )
    chat_inventory = []
    http_inventory_actual = []
    for op in registered:
        chat_normalized = _normalize_response(
            "chat", reachability_raw["chat"][f"reachability:{op}"]
        )
        chat_error = (
            chat_normalized[1].get("code")
            if chat_normalized[0] == "error" and isinstance(chat_normalized[1], dict)
            else None
        )
        if chat_error != "unknown_tool":
            chat_inventory.append(op)
        http_normalized = _normalize_response(
            "http", reachability_raw["http"][f"reachability:{op}"]
        )
        http_error_kind = (
            http_normalized[1].get("kind")
            if http_normalized[0] == "error" and isinstance(http_normalized[1], dict)
            else None
        )
        if http_error_kind != "not_found":
            http_inventory_actual.append(op)

    def adapter_missing(adapter, inventory):
        return sorted(set(registered) - set(inventory))

    def adapter_extra(inventory):
        return sorted(set(inventory) - set(registered))

    disagreement = []
    for adapter, inventory in (
        ("cli", cli_inventory),
        ("mcp", mcp_tool_names),
        ("chat", chat_inventory),
        ("http", http_inventory_actual),
    ):
        missing = adapter_missing(adapter, inventory)
        extra = adapter_extra(inventory)
        if missing or extra:
            disagreement.append(
                {"adapter": adapter, "missing": missing, "extra": extra}
            )
    writer_manifest_disagreement = [
        adapter
        for adapter in ("mcp", "chat", "http")
        if writer_caps[adapter] != writer_caps["cli"]
    ]
    read_only_manifest_disagreement = [
        adapter
        for adapter in ("mcp", "chat", "http")
        if read_only_caps[adapter] != read_only_caps["cli"]
    ]
    if writer_manifest_disagreement or read_only_manifest_disagreement:
        disagreement.append(
            {
                "adapter": "manifest",
                "writer": writer_manifest_disagreement,
                "read_only": read_only_manifest_disagreement,
            }
        )
    writer_ops = set(registered)
    read_only_ops = set(read_only_caps["cli"].get("operations", []))
    read_only_missing = sorted(writer_ops - read_only_ops)
    read_only_unexpected = sorted(read_only_ops - writer_ops)
    unreachable = sorted(
        op
        for op in registered
        if op not in cli_inventory
        or op not in mcp_tool_names
        or op not in chat_inventory
        or op not in http_inventory_actual
    )

    # The HTTP runner accepts custom headers only through its request map; use
    # a direct config for the version disagreement probe.
    scenario._counter += 1
    version_config = scenario.work / "derived" / f"http-version-{scenario._counter:03d}.json"
    _write_json(
        version_config,
        {
            "global_args": ["--root", str(root), "--read-only"],
            "write": False,
            "cwd": str(scenario.work),
            "env": _clean_env(),
            "requests": [
                {
                    "method": "GET",
                    "path": "/v1/capabilities",
                    "headers": {"x-ceek-version": "2"},
                }
            ],
        },
    )
    version_result = scenario.run(
        ["python3", "-c", HTTP_RUNNER, str(binary), str(version_config)],
        label="http-version",
    )
    if version_result.returncode != 0:
        raise ClientsError("HTTP version probe failed")
    version_body = _parse_json(
        version_result.stdout.decode("utf-8", errors="replace"), "version probe"
    )["responses"][0]
    scenario.transport["http"]["version-disagreement"] = version_body
    version_kind = _normalize_response("http", version_body)[1].get("kind")

    # Differential valid requests.  Each adapter gets its own correction
    # journal so the mutation is compared without appending twice.
    differential_specs = [
        (
            "recipe-test",
            {"recipe": str(staged_recipe), "source": str(staged_records)},
        ),
        ("progress", {"root": str(root)}),
        ("describe", {"root": str(root)}),
        (
            "select",
            {
                "root": str(root),
                "fields": {},
                "contains": "note",
                "limit": 10,
            },
        ),
        (
            "groups",
            {
                "root": str(root),
                "fields": {},
                "contains": "note",
                "by": "author",
                "offset": 0,
                "limit": 10,
            },
        ),
        ("ask", {"root": str(root), "field": field}),
        ("search", {"root": str(root), "input": str(search_path)}),
        ("rulings", {"root": str(root)}),
        (
            "join",
            {
                "left_root": str(root),
                "right_root": str(root_edited),
                "left_field": "author",
                "right_field": "author",
                "offset": 0,
                "limit": 10,
            },
        ),
        (
            "align",
            {
                "left_root": str(root),
                "right_root": str(root_edited),
                "input": str(align_path),
            },
        ),
        (
            "verify",
            {
                "root": str(root),
                "at": pin1,
                "input": str(statements_path),
            },
        ),
        (
            "prove",
            {"root": str(root), "at": pin1, "input": str(prove_path)},
        ),
        (
            "falsify",
            {
                "root": str(root),
                "at": pin1,
                "input": str(statements_path),
            },
        ),
        (
            "consult",
            {"root": str(root), "at": pin1, "input": str(consult_path)},
        ),
        (
            "citation-chain",
            {"root": str(root), "at": pin1, "input": str(chain_path)},
        ),
        (
            "challenge",
            {"root": str(root), "at": pin1, "input": str(challenge_path)},
        ),
        (
            "questions",
            {"root": str(root), "at": pin1, "input": str(question_path)},
        ),
        (
            "survey",
            {
                "roots": [str(root)],
                "pins": [pin1],
                "query": {"field": field, "subject": None, "value": None},
            },
        ),
        (
            "map",
            {
                "root": str(root),
                "group_by": "bucket",
                "time_by": "date",
            },
        ),
        (
            "explore",
            {
                "root": str(root),
                "fields": {},
                "contains": "note",
                "by": "bucket",
                "limit": 10,
            },
        ),
        ("claims", {"root": str(root)}),
        (
            "open-document",
            {
                "root": str(root),
                "at": pin1,
                "document": document,
                "record_hash": old_hash,
            },
        ),
        ("read", {"root": str(root), "citation": old_citation}),
        ("corrections", {"root": str(root), "journal": str(correction_journal)}),
        (
            "keep-query",
            {
                "root": str(root),
                "journal": str(keep_journal),
                "name": "main",
                "query": {
                    "field": field,
                    "subject": chosen_claim["fact"]["subject"],
                    "value": None,
                },
            },
        ),
        (
            "inspect-archive",
            {"root": str(root), "journal": str(keep_journal)},
        ),
        (
            "verify-package",
            {"package": str(package), "reference": str(reference_path)},
        ),
        ("check", {"root": str(root), "row": str(row_file)}),
        ("compare", {"root": str(root), "receipt": str(ask_file)}),
    ]
    differential_calls = {adapter: [] for adapter in ("cli", "mcp", "chat", "http")}
    for operation, args in differential_specs:
        for adapter in differential_calls:
            differential_calls[adapter].append((operation, operation, args))
    diff_journals = work / "diff-journals"
    diff_journals.mkdir()
    for adapter in differential_calls:
        journal_path = diff_journals / f"{adapter}.json"
        differential_calls[adapter].append(
            (
                "correction",
                "correction",
                {
                    "root": str(root),
                    "journal": str(journal_path),
                    "input": str(correction_path),
                },
            )
        )
    differential_raw = scenario.run_batches(
        differential_calls, root=root, read_only=False
    )
    differential_ops = [op for op, _ in differential_specs] + ["correction"]
    differential = {}
    disagreements = []
    for operation in differential_ops:
        normalized = {}
        for adapter in ("cli", "mcp", "chat", "http"):
            label = operation
            normalized[adapter] = _normalize_response(
                adapter, differential_raw[adapter][label]
            )
        reference = normalized["cli"]
        equal = all(value == reference for value in normalized.values())
        differential[operation] = {
            "equal": equal,
            "adapters": {
                adapter: {
                    "status": status,
                    "kind": value.get("kind")
                    if status == "error" and isinstance(value, dict)
                    else None,
                }
                for adapter, (status, value) in normalized.items()
            },
        }
        if not equal:
            disagreements.append(operation)

    # Authority: a read-only install is refused before creating a root.
    clean_root = work / "clean-install"
    install_args = {
        "root": str(clean_root),
        "directory": str(package),
        "reference": str(reference_path),
    }
    install_calls = {
        adapter: [("install", "install", install_args)]
        for adapter in ("cli", "mcp", "chat", "http")
    }
    install_raw = scenario.run_batches(
        install_calls, root=root, read_only=True
    )
    install_normalized = {
        adapter: _normalize_response(adapter, install_raw[adapter]["install"])
        for adapter in ("cli", "mcp", "chat", "http")
    }
    install_root_created = clean_root.exists()
    install_equal = all(
        value == install_normalized["cli"] for value in install_normalized.values()
    )

    # Authority: an outside path is refused by the shared host, while the CLI
    # explicitly authorizes the paths its user names.
    outside_pin = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(outside_root),
                "build",
                str(staged_recipe),
                str(staged_records),
            ],
            label="build-outside",
        ).stdout.decode("utf-8", errors="replace"),
        "outside pin",
    )
    outside_args = {"root": str(outside_root)}
    outside_calls = {
        adapter: [("unauthorized", "progress", outside_args)]
        for adapter in ("cli", "mcp", "chat", "http")
    }
    outside_raw = scenario.run_batches(
        outside_calls, root=root, read_only=True
    )
    outside_normalized = {
        adapter: _normalize_response(adapter, outside_raw[adapter]["unauthorized"])
        for adapter in ("cli", "mcp", "chat", "http")
    }
    outside_after = _parse_json(
        scenario.run(
            [str(binary), "--root", str(outside_root), "progress"],
            label="progress-outside-after",
        ).stdout.decode("utf-8", errors="replace"),
        "outside progress",
    )
    outside_unchanged = outside_after.get("at") == outside_pin

    # Exact selectors: a partial citation refuses before I/O everywhere.
    partial_citation = dict(old_citation)
    partial_citation.pop("quote_hash", None)
    never_root = work / "never-created"
    partial_args = {"root": str(never_root), "citation": partial_citation}
    partial_calls = {
        adapter: [("partial-read", "read", partial_args)]
        for adapter in ("cli", "mcp", "chat", "http")
    }
    partial_raw = scenario.run_batches(
        partial_calls, root=root, read_only=True
    )
    partial_normalized = {
        adapter: _normalize_response(adapter, partial_raw[adapter]["partial-read"])
        for adapter in ("cli", "mcp", "chat", "http")
    }
    partial_root_created = never_root.exists()
    partial_all_refused = all(
        status == "error" for status, _ in partial_normalized.values()
    )
    partial_cli_serde = bool(
        partial_normalized["cli"][0] == "error"
        and partial_normalized["cli"][1].get("cli_serde")
    )
    partial_fields = {
        adapter: value.get("field")
        for adapter, (_, value) in partial_normalized.items()
    }

    partial_open_args = {
        "root": str(root),
        "at": pin1,
        "document": document,
    }
    partial_open_calls = {
        adapter: [("partial-open", "open-document", partial_open_args)]
        for adapter in ("mcp", "chat", "http")
    }
    partial_open_raw = scenario.run_batches(
        partial_open_calls, root=root, read_only=True
    )
    partial_open_normalized = {
        adapter: _normalize_response(
            adapter, partial_open_raw[adapter]["partial-open"]
        )
        for adapter in ("mcp", "chat", "http")
    }
    partial_open_all_refused = all(
        status == "error" for status, _ in partial_open_normalized.values()
    )
    partial_open_fields = {
        adapter: value.get("field")
        for adapter, (_, value) in partial_open_normalized.items()
    }

    mismatch_args = {
        "root": str(root),
        "at": pin1,
        "document": document,
        "record_hash": "f" * 64,
    }
    mismatch_calls = {
        adapter: [("mismatch", "open-document", mismatch_args)]
        for adapter in ("cli", "mcp", "chat", "http")
    }
    mismatch_raw = scenario.run_batches(
        mismatch_calls, root=root, read_only=True
    )
    mismatch_normalized = {
        adapter: _normalize_response(adapter, mismatch_raw[adapter]["mismatch"])
        for adapter in ("cli", "mcp", "chat", "http")
    }
    mismatch_all_refused = all(
        status == "error" for status, _ in mismatch_normalized.values()
    )

    missing_args = {
        "root": str(root),
        "at": pin1,
        "document": "no-such-document",
        "record_hash": old_hash,
    }
    missing_calls = {
        adapter: [("missing-document", "open-document", missing_args)]
        for adapter in ("cli", "mcp", "chat", "http")
    }
    missing_raw = scenario.run_batches(
        missing_calls, root=root, read_only=True
    )
    missing_normalized = {
        adapter: _normalize_response(
            adapter, missing_raw[adapter]["missing-document"]
        )
        for adapter in ("cli", "mcp", "chat", "http")
    }
    missing_all_refused = all(
        status == "error" for status, _ in missing_normalized.values()
    )

    # Live views: assets and the HTTP read port, initial revision.
    def live_batch(root_path, calls):
        return scenario._run_http_batch(
            calls, root=root_path, read_only=False
        )

    asset_paths = ["/map", "/explore", "/claims", "/app.js", "/port.js", "/style.css"]
    # Asset requests are plain GETs without an operation route.
    asset_config = {
        "global_args": ["--root", str(root)],
        "write": True,
        "cwd": str(scenario.work),
        "env": _clean_env(),
        "requests": [
            {"method": "GET", "path": path} for path in asset_paths
        ],
    }
    scenario._counter += 1
    asset_config_path = scenario.work / "derived" / f"http-assets-{scenario._counter:03d}.json"
    _write_json(asset_config_path, asset_config)
    asset_result = scenario.run(
        ["python3", "-c", HTTP_RUNNER, str(binary), str(asset_config_path)],
        label="http-assets",
    )
    if asset_result.returncode != 0:
        raise ClientsError("HTTP asset runner failed")
    asset_responses = _parse_json(
        asset_result.stdout.decode("utf-8", errors="replace"), "asset responses"
    )["responses"]
    assets = {}
    markers = {
        "/map": "port.js",
        "/explore": "port.js",
        "/claims": "port.js",
        "/app.js": "export function createViewer",
        "/port.js": "httpReadPort",
        "/style.css": ":focus-visible",
    }
    for path, response in zip(asset_paths, asset_responses):
        scenario.transport["http"][f"asset:{path}"] = response
        body = response["body"]
        assets[path] = {
            "status": response["status"],
            "content_type": response["headers"].get("content-type"),
            "marker": markers[path] in body,
        }

    initial_live_calls = [
        (
            "describe",
            "describe",
            {"root": str(root)},
        ),
        (
            "map",
            "map",
            {
                "root": str(root),
                "group_by": "bucket",
                "time_by": "date",
            },
        ),
        (
            "explore",
            "explore",
            {
                "root": str(root),
                "fields": {},
                "contains": "note",
                "by": "bucket",
                "limit": 10,
            },
        ),
        ("claims", "claims", {"root": str(root)}),
        (
            "open-document",
            "open-document",
            {
                "root": str(root),
                "at": pin1,
                "document": document,
                "record_hash": old_hash,
            },
        ),
        (
            "read",
            "read",
            {"root": str(root), "citation": old_citation},
        ),
    ]
    initial_live_raw = scenario.run_batches(
        {"http": initial_live_calls}, root=root, read_only=False
    )["http"]
    initial_live = {
        label: _normalize_response("http", raw)[1]
        for label, raw in initial_live_raw.items()
    }
    initial_doc = initial_live["open-document"]
    initial_doc_text = initial_doc.get("text", "")
    initial_doc_quote = initial_doc.get("quote", "")
    initial_doc_start = initial_doc.get("start")
    initial_doc_end = initial_doc.get("end")
    initial_doc_highlight_ok = (
        isinstance(initial_doc_start, int)
        and isinstance(initial_doc_end, int)
        and initial_doc_text[initial_doc_start:initial_doc_end] == initial_doc_quote
    )
    initial_read = initial_live["read"]
    initial_claim_quote = chosen_claim["quote"]
    claim_start = old_citation["start"]
    claim_end = old_citation["end"]
    initial_claim_highlight_ok = (
        initial_read.get("quote") == initial_claim_quote
        and initial_doc_text[claim_start:claim_end] == initial_claim_quote
    )

    # Journal state before the edit.
    initial_corrections = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "corrections",
                str(correction_journal),
            ],
            label="corrections-initial",
        ).stdout.decode("utf-8", errors="replace"),
        "initial corrections",
    )
    initial_keep_update = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "update-journal",
                str(keep_journal),
            ],
            label="update-initial",
        ).stdout.decode("utf-8", errors="replace"),
        "initial journal update",
    )

    # Edit the main root and check refresh, stale views, old pins and journals.
    edited_pin = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "build",
                str(staged_recipe),
                str(staged_records_edited),
            ],
            label="build-edited",
        ).stdout.decode("utf-8", errors="replace"),
        "edited pin",
    )
    edited_pin_file = _write_json(derived / "pin-edited.json", edited_pin)
    edited_map_current = _parse_json(
        scenario.run(
            [str(binary), "--root", str(root), "map"],
            label="map-edited-current",
        ).stdout.decode("utf-8", errors="replace"),
        "edited map",
    )
    edited_doc = next(
        item
        for item in edited_map_current.get("documents", [])
        if item.get("document") == document
    )
    new_hash = edited_doc["record_hash"]
    edited_claim_map = next(
        claim
        for claim in _parse_json(
            scenario.run(
                [str(binary), "--root", str(root), "claims"],
                label="claims-edited",
            ).stdout.decode("utf-8", errors="replace"),
            "edited claims",
        ).get("claims", [])
        if claim.get("citation", {}).get("document") == document
        and claim.get("fact", {}).get("field") == chosen_claim["fact"]["field"]
    )

    edited_live_calls = [
        ("describe", "describe", {"root": str(root)}),
        (
            "map-current",
            "map",
            {
                "root": str(root),
                "group_by": "bucket",
                "time_by": "date",
            },
        ),
        (
            "map-old",
            "map",
            {
                "root": str(root),
                "at": pin1,
                "group_by": "bucket",
                "time_by": "date",
            },
        ),
        (
            "map-delta",
            "map",
            {
                "root": str(root),
                "at": edited_pin,
                "since": pin1,
                "group_by": "bucket",
                "time_by": "date",
            },
        ),
        (
            "open-old",
            "open-document",
            {
                "root": str(root),
                "at": pin1,
                "document": document,
                "record_hash": old_hash,
            },
        ),
        (
            "open-new",
            "open-document",
            {
                "root": str(root),
                "at": edited_pin,
                "document": document,
                "record_hash": new_hash,
            },
        ),
        (
            "open-old-at-new",
            "open-document",
            {
                "root": str(root),
                "at": edited_pin,
                "document": document,
                "record_hash": old_hash,
            },
        ),
        (
            "open-new-at-old",
            "open-document",
            {
                "root": str(root),
                "at": pin1,
                "document": document,
                "record_hash": new_hash,
            },
        ),
        (
            "read-new",
            "read",
            {"root": str(root), "citation": edited_claim_map["citation"]},
        ),
        ("claims-new", "claims", {"root": str(root), "at": edited_pin}),
    ]
    edited_live_raw = scenario.run_batches(
        {"http": edited_live_calls}, root=root, read_only=False
    )["http"]
    edited_live_normalized = {
        label: _normalize_response("http", raw)
        for label, raw in edited_live_raw.items()
    }
    edited_live = {}
    for label, (status, value) in edited_live_normalized.items():
        edited_live[label] = {"status": status, "value": value}
    describe_edited = edited_live["describe"]["value"]
    map_old = edited_live["map-old"]["value"]
    old_map_at = map_old.get("at", {})
    current_pin = describe_edited.get("current", {})
    stale_view = old_map_at.get("revision") != current_pin.get("revision")
    old_doc_receipt = edited_live["open-old"]["value"]
    new_doc_receipt = edited_live["open-new"]["value"]
    old_pin_ok = (
        edited_live["open-old"]["status"] == "ok"
        and old_doc_receipt.get("at", {}).get("revision") == pin1.get("revision")
        and old_doc_receipt.get("record_hash") == old_hash
        and old_doc_receipt.get("text") == left_text
    )
    new_pin_ok = (
        edited_live["open-new"]["status"] == "ok"
        and new_doc_receipt.get("at", {}).get("revision")
        == edited_pin.get("revision")
        and new_doc_receipt.get("record_hash") == new_hash
        and new_doc_receipt.get("text") == right_text
    )
    old_hash_at_new_refused = (
        edited_live["open-old-at-new"]["status"] == "error"
    )
    new_hash_at_old_refused = (
        edited_live["open-new-at-old"]["status"] == "error"
    )
    delta = edited_live["map-delta"]["value"].get("delta") or {}
    delta_changed_document = f"document:{document}" in delta.get("changed", [])
    edited_read = edited_live["read-new"]["value"]
    edited_new_text = new_doc_receipt.get("text", "")
    new_citation = edited_claim_map["citation"]
    new_claim_highlight_ok = (
        edited_live["read-new"]["status"] == "ok"
        and edited_read.get("quote") == edited_claim_map["quote"]
        and edited_new_text[new_citation["start"] : new_citation["end"]]
        == edited_claim_map["quote"]
    )

    # Journal state after the edit.
    after_edit_corrections = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "corrections",
                str(correction_journal),
            ],
            label="corrections-edited",
        ).stdout.decode("utf-8", errors="replace"),
        "edited corrections",
    )
    after_edit_keep_update = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "update-journal",
                str(keep_journal),
            ],
            label="update-edited",
        ).stdout.decode("utf-8", errors="replace"),
        "edited journal update",
    )

    # Restore the source and observe the restored journal state.
    restored_pin = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "build",
                str(staged_recipe),
                str(staged_records),
            ],
            label="build-restored",
        ).stdout.decode("utf-8", errors="replace"),
        "restored pin",
    )
    restored_corrections = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "corrections",
                str(correction_journal),
            ],
            label="corrections-restored",
        ).stdout.decode("utf-8", errors="replace"),
        "restored corrections",
    )
    refreshed_pin = _parse_json(
        scenario.run(
            [
                str(binary),
                "--root",
                str(root),
                "build",
                str(staged_recipe),
                str(staged_records),
                "--refresh",
            ],
            label="refresh-restored",
        ).stdout.decode("utf-8", errors="replace"),
        "refreshed pin",
    )

    def correction_state(reply):
        entries = reply.get("entries", [])
        if not entries:
            return {"state": None, "source_changed": None}
        entry = entries[0]
        return {
            "state": entry.get("state"),
            "source_changed": entry.get("source_changed"),
        }

    initial_keep_findings = initial_keep_update.get("journal", {}).get("findings", [])
    after_edit_findings = after_edit_keep_update.get("journal", {}).get("findings", [])
    finding = after_edit_findings[0] if after_edit_findings else None

    observations = {
        "case": "clients",
        "pins": {
            "initial": pin1,
            "edited": edited_pin,
            "restored": restored_pin,
            "refreshed": refreshed_pin,
            "edited_alt": pin2_alt,
        },
        "capabilities": {
            "writer": writer_caps,
            "read_only": read_only_caps,
            "operations": registered,
            "operation_count": operation_count,
            "cli_inventory": cli_inventory,
            "mcp_inventory": sorted(mcp_tool_names),
            "chat_inventory": sorted(chat_inventory),
            "http_inventory": sorted(http_inventory_actual),
            "disagreement": disagreement,
            "writer_manifest_disagreement": writer_manifest_disagreement,
            "read_only_manifest_disagreement": read_only_manifest_disagreement,
            "read_only_missing": read_only_missing,
            "read_only_unexpected": read_only_unexpected,
            "unreachable": unreachable,
            "version_disagreement": {
                "status": version_body["status"],
                "kind": version_kind,
            },
        },
        "differential": {
            "operations": differential,
            "disagreements": disagreements,
            "compared": differential_ops,
        },
        "authority": {
            "read_only_install": {
                "adapters": {
                    adapter: {
                        "status": status,
                        "kind": value.get("kind"),
                        "capability": value.get("capability"),
                        "operation": value.get("operation"),
                        "message": value.get("message"),
                    }
                    for adapter, (status, value) in install_normalized.items()
                },
                "equal": install_equal,
                "root_created": install_root_created,
            },
            "unauthorized_path": {
                "adapters": {
                    adapter: {
                        "status": status,
                        "kind": value.get("kind"),
                    }
                    for adapter, (status, value) in outside_normalized.items()
                },
                "cli_explicit_allowed": outside_normalized["cli"][0] == "ok",
                "outside_unchanged": outside_unchanged,
            },
            "partial_read": {
                "adapters": {
                    adapter: {
                        "status": status,
                        "kind": value.get("kind"),
                        "field": value.get("field"),
                        "cli_serde": value.get("cli_serde"),
                    }
                    for adapter, (status, value) in partial_normalized.items()
                },
                "all_refused": partial_all_refused,
                "fields": partial_fields,
                "cli_serde_mapped": partial_cli_serde,
                "root_created": partial_root_created,
            },
            "partial_open_document": {
                "adapters": {
                    adapter: {
                        "status": status,
                        "kind": value.get("kind"),
                        "field": value.get("field"),
                    }
                    for adapter, (status, value) in partial_open_normalized.items()
                },
                "all_refused": partial_open_all_refused,
                "fields": partial_open_fields,
            },
            "mismatch_hash": {
                "all_refused": mismatch_all_refused,
                "kinds": {
                    adapter: value.get("kind")
                    for adapter, (_, value) in mismatch_normalized.items()
                },
            },
            "missing_document": {
                "all_refused": missing_all_refused,
                "kinds": {
                    adapter: value.get("kind")
                    for adapter, (_, value) in missing_normalized.items()
                },
            },
        },
        "live_views": {
            "assets": assets,
            "initial": {
                "describe": initial_live["describe"],
                "map": {
                    "at": initial_live["map"].get("at"),
                    "documents": len(initial_live["map"].get("documents", [])),
                    "groups": len(initial_live["map"].get("groups", [])),
                },
                "explore": {
                    "at": initial_live["explore"].get("at"),
                    "matched": initial_live["explore"].get("matched"),
                    "documents": len(initial_live["explore"].get("documents", [])),
                },
                "claims": {
                    "at": initial_live["claims"].get("at"),
                    "claims": len(initial_live["claims"].get("claims", [])),
                },
                "document_receipt": {
                    "document": document,
                    "record_hash": old_hash,
                    "text_matches_original": initial_doc_text == old_text,
                    "highlight_ok": initial_doc_highlight_ok,
                    "quote": initial_doc_quote,
                },
                "claim_receipt": {
                    "quote": initial_claim_quote,
                    "highlight_ok": initial_claim_highlight_ok,
                },
                "initial_text": old_text,
            },
            "edited": {
                "pin_changed": edited_pin != pin1,
                "restored_equals_initial": restored_pin == pin1,
                "refreshed_equals_initial": refreshed_pin == pin1,
                "describe": describe_edited,
                "stale_view": stale_view,
                "old_view_at": old_map_at,
                "old_pin_ok": old_pin_ok,
                "new_pin_ok": new_pin_ok,
                "old_hash_at_new_refused": old_hash_at_new_refused,
                "new_hash_at_old_refused": new_hash_at_old_refused,
                "delta_changed_document": delta_changed_document,
                "delta": delta,
                "new_claim_highlight_ok": new_claim_highlight_ok,
                "new_quote": edited_claim_map["quote"],
            },
        },
        "journal": {
            "corrections": {
                "initial": correction_state(initial_corrections),
                "after_edit": correction_state(after_edit_corrections),
                "restored": correction_state(restored_corrections),
            },
            "kept": {
                "initial_changed": bool(initial_keep_update.get("changed")),
                "initial_findings": len(initial_keep_findings),
                "after_edit_changed": bool(after_edit_keep_update.get("changed")),
                "after_edit_finding_state": finding.get("state") if finding else None,
                "after_edit_source_changed": bool(
                    finding and finding.get("source_changed")
                ),
                "after_edit_answer_changed": bool(
                    finding and finding.get("answer_changed")
                ),
                "after_edit_findings": len(after_edit_findings),
            },
        },
        "transport_responses": scenario.transport,
    }
    return observations


def _redacted(observations: dict) -> dict:
    capabilities = observations["capabilities"]
    differential = observations["differential"]
    authority = observations["authority"]
    live = observations["live_views"]
    journal = observations["journal"]
    install = authority["read_only_install"]
    outside = authority["unauthorized_path"]
    partial = authority["partial_read"]
    partial_open = authority["partial_open_document"]
    return {
        "case": "clients",
        "pins": {
            name: value.get("revision")
            for name, value in observations["pins"].items()
        },
        "capabilities": {
            "operation_count": capabilities["operation_count"],
            "disagreement_count": len(capabilities["disagreement"]),
            "unreachable_count": len(capabilities["unreachable"]),
            "writer_manifest_disagreement": capabilities[
                "writer_manifest_disagreement"
            ],
            "read_only_manifest_disagreement": capabilities[
                "read_only_manifest_disagreement"
            ],
            "read_only_missing": capabilities["read_only_missing"],
            "read_only_unexpected": capabilities["read_only_unexpected"],
            "version_disagreement_status": capabilities["version_disagreement"][
                "status"
            ],
            "version_disagreement_kind": capabilities["version_disagreement"]["kind"],
        },
        "differential": {
            "compared": len(differential["compared"]),
            "disagreements": differential["disagreements"],
        },
        "authority": {
            "read_only_install": {
                "equal": install["equal"],
                "root_created": install["root_created"],
                "kind": install["adapters"]["mcp"]["kind"],
                "capability": install["adapters"]["mcp"]["capability"],
                "operation": install["adapters"]["mcp"]["operation"],
            },
            "unauthorized_path": {
                "mcp_kind": outside["adapters"]["mcp"]["kind"],
                "chat_kind": outside["adapters"]["chat"]["kind"],
                "http_kind": outside["adapters"]["http"]["kind"],
                "cli_explicit_allowed": outside["cli_explicit_allowed"],
                "outside_unchanged": outside["outside_unchanged"],
            },
            "partial_read": {
                "all_refused": partial["all_refused"],
                "field": partial["fields"]["mcp"],
                "cli_serde_mapped": partial["cli_serde_mapped"],
                "root_created": partial["root_created"],
            },
            "partial_open_document": {
                "all_refused": partial_open["all_refused"],
                "field": partial_open["fields"]["mcp"],
            },
            "mismatch_hash_refused": authority["mismatch_hash"]["all_refused"],
            "missing_document_refused": authority["missing_document"]["all_refused"],
        },
        "live_views": {
            "assets": {
                path: {
                    "status": value["status"],
                    "marker": value["marker"],
                }
                for path, value in live["assets"].items()
            },
            "initial": {
                "document_receipt_highlight": live["initial"]["document_receipt"][
                    "highlight_ok"
                ],
                "claim_receipt_highlight": live["initial"]["claim_receipt"][
                    "highlight_ok"
                ],
                "documents": live["initial"]["map"]["documents"],
                "groups": live["initial"]["map"]["groups"],
                "matched": live["initial"]["explore"]["matched"],
                "claims": live["initial"]["claims"]["claims"],
            },
            "edited": {
                "pin_changed": live["edited"]["pin_changed"],
                "restored_equals_initial": live["edited"]["restored_equals_initial"],
                "refreshed_equals_initial": live["edited"]["refreshed_equals_initial"],
                "stale_view": live["edited"]["stale_view"],
                "old_pin_ok": live["edited"]["old_pin_ok"],
                "new_pin_ok": live["edited"]["new_pin_ok"],
                "old_hash_at_new_refused": live["edited"]["old_hash_at_new_refused"],
                "new_hash_at_old_refused": live["edited"]["new_hash_at_old_refused"],
                "delta_changed_document": live["edited"]["delta_changed_document"],
                "new_claim_highlight": live["edited"]["new_claim_highlight_ok"],
            },
        },
        "journal": {
            "corrections": {
                "initial_state": journal["corrections"]["initial"]["state"],
                "initial_source_changed": journal["corrections"]["initial"][
                    "source_changed"
                ],
                "after_edit_state": journal["corrections"]["after_edit"]["state"],
                "after_edit_source_changed": journal["corrections"]["after_edit"][
                    "source_changed"
                ],
                "restored_state": journal["corrections"]["restored"]["state"],
                "restored_source_changed": journal["corrections"]["restored"][
                    "source_changed"
                ],
            },
            "kept": {
                "initial_changed": journal["kept"]["initial_changed"],
                "initial_findings": journal["kept"]["initial_findings"],
                "after_edit_changed": journal["kept"]["after_edit_changed"],
                "after_edit_finding_state": journal["kept"][
                    "after_edit_finding_state"
                ],
                "after_edit_source_changed": journal["kept"][
                    "after_edit_source_changed"
                ],
                "after_edit_answer_changed": journal["kept"][
                    "after_edit_answer_changed"
                ],
            },
        },
    }


def run_case(
    binary,
    *,
    recipe,
    records,
    records_edited,
    work,
    command=None,
    charge=None,
    write_raw=None,
    detailed: bool = False,
) -> dict:
    """Run the synthetic client differential suite against ``binary``.

    ``recipe``, ``records`` and ``records_edited`` are explicit input paths.
    ``work`` must be a new or empty directory; all roots, pins, packages,
    journals and derived request files are written beneath it.  ``command``,
    ``charge`` and ``write_raw`` default to local subprocess execution and
    no-ops; a trial scenario passes the context's methods instead.
    ``detailed`` returns raw observations for the explicit scenario CLI and
    tests; otherwise the result is redacted and detailed observations are
    written through ``write_raw`` when supplied.
    """
    if not Path(binary).is_file():
        raise ClientsError("candidate binary is missing")
    if not os.access(binary, os.X_OK):
        raise ClientsError("candidate binary is not executable")
    inputs = {
        "recipe": _input_path(recipe, "recipe"),
        "records": _input_path(records, "records"),
        "records-edited": _input_path(records_edited, "records-edited"),
    }
    work_path = Path(work)
    if work_path.exists():
        if not work_path.is_dir() or any(work_path.iterdir()):
            raise ClientsError("work directory must be new or empty")
    local = _LocalCommand(work_path)
    observations = _execute(
        binary,
        recipe=inputs["recipe"],
        records=inputs["records"],
        records_edited=inputs["records-edited"],
        work=work_path,
        command=command or local,
        charge=charge,
        write_raw=write_raw,
    )
    if write_raw is not None:
        write_raw(
            "observations.json",
            json.dumps(observations, ensure_ascii=False, sort_keys=True, indent=2)
            + "\n",
        )
    if detailed:
        return observations
    return _redacted(observations)


def run(ctx):
    """Trial scenario entry point using only the context's public surface."""
    required = ("recipe", "records", "records-edited")
    for name in required:
        if name not in ctx.assets:
            raise ClientsError(f"missing asset: {name}")
    work = Path(ctx.output_dir) / "work"
    if work.exists():
        raise ClientsError("work directory already exists")
    return run_case(
        ctx.candidate.binary,
        recipe=ctx.assets["recipe"],
        records=ctx.assets["records"],
        records_edited=ctx.assets["records-edited"],
        work=work,
        command=ctx.command,
        charge=ctx.charge,
        write_raw=ctx.write_raw,
        detailed=False,
    )


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    run_parser = sub.add_parser("run", help="run the synthetic client differential suite")
    run_parser.add_argument("--binary", required=True)
    run_parser.add_argument("--recipe", required=True)
    run_parser.add_argument("--records", required=True)
    run_parser.add_argument("--records-edited", required=True)
    run_parser.add_argument("--work", required=True)
    args = parser.parse_args(argv)
    try:
        result = run_case(
            args.binary,
            recipe=args.recipe,
            records=args.records,
            records_edited=args.records_edited,
            work=args.work,
            detailed=True,
        )
    except TrialError as error:
        print(f"clients: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, ensure_ascii=False, sort_keys=True, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
