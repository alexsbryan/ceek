"""Offline llama.cpp record workflow for the ceek rewrite.

This module reproduces the observable work of the llama.cpp chapter without a
network call, model or old engine:

* The manual-against-code record reads a prepared ``manual.jsonl`` with the
  declarative rules in ``llama-cpp-findings.recipe.toml``.  The repeat_penalty
  trace is also measured through the public rewrite commands (``build``,
  ``ask`` and ``read``) on a small pattern recipe, so the product's own
  citation path is exercised for the README, server and source statements.
* The issue record reads saved GitHub GraphQL pages (or one normalized JSON
  file) and answers the five field-only shapes from row 42: ``one_hop``,
  ``empty``, ``by_a_file``, ``files_of_an_issue`` and ``openers``.  Relations
  are GitHub's own fields; rows never invent a quotation.  Because no reader
  read those documents, an empty result is ``NotSearched`` with no reader, not
  ``SearchedNotFound``.  The rewrite binary is asked a rule-free field through
  its public ``ask`` command to record the same absent coverage, and
  ``select``/``groups`` locate change 6127 and count documents.  Each shape is
  answered by building prepared issue, change and edge documents and reading
  the result through the public ``select`` and ``open-document`` commands, so
  each shape says ``computed_by: "candidate"``.  ``query_shape`` remains the
  pure evaluator-side reference used by the tests and is labelled
  ``computed_by: "evaluator"`` when called directly.
* The 17 queries in ``tutorial/llama/queries`` are answered through the
  public candidate query command (``ask --query``) over a root the candidate
  builds from the findings recipe's own translated rules.  The candidate
  reads the manual, evaluates the typed comparisons, negations and relations,
  and returns each row's attributes and citations, so ``candidates`` says
  ``computed_by: "candidate"`` (rewrite/audits/llama.md B2 closed by
  claims-read, claims-query and llama-queries).  The tracked queries' old
  ``(none)`` missing-value sentinel is mechanically translated to the public
  query grammar; the candidate still evaluates every filter, comparison and
  relation.  ``extract_records`` and ``evaluate_query`` remain evaluator-side
  references only.  A truncated candidate selection, group or query page is
  refused by name.  The number
  of queries, the number of candidate rows and any audited mismatch count
  are reported separately (``queries``, ``candidates`` and
  ``audited_mismatches``); an audit list is supplied explicitly and checked
  against the candidate rows, so no candidate count is ever presented as the
  audit's mismatches.
* A full-history claim requires an explicit sealed audit manifest whose
  question, key and source files exist and match their SHA-256 pins.  Its
  exact and total must agree with the question and key record counts, and its
  document count must be the registered 72,134-document population.  Without
  that manifest the result says ``absent``; nothing infers a 1000/1000 claim
  from a sample or from this chapter's synthetic inputs.

The module is also a trials.py scenario (``run(ctx)``) and a small CLI
(``case`` writes explicit candidate/case/assets/grant files; ``measure`` runs
one local measurement).  Raw quotes, titles and document text stay in the
private raw ``trace.json``; the trial summary carries identifiers, counts,
values, statuses and digests only.  Expected answers belong in evaluation
code, not in this module or in a case's assets.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from collections import defaultdict
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation
from pathlib import Path

from trials import TrialError

PINNED_REVISION = "d0a6dfeb28a09831d904fc4d910ddb740da82834"
FULL_HISTORY_POPULATION = 72134
SHAPES = ("one_hop", "empty", "by_a_file", "files_of_an_issue", "openers")
_SHA256 = re.compile(r"[0-9a-f]{64}")
_REVISION = re.compile(r"[0-9a-f]{40}")
_ALLOWED_OPS = frozenset(("eq", "lt", "le", "gt", "ge"))
_MISSING = "(none)"
_RELATION_FORBIDDEN_KEYS = frozenset(("quote", "cite", "citation", "cites"))
_DEFAULT_CEILINGS = {
    "wall_s": 60,
    "searches": 100,
    "fetches": 100,
    "rounds": 10,
    "tokens": 10000,
    "spend": 0.0,
}


class LlamaError(TrialError):
    """Fail-closed refusal for the llama.cpp record workflow.

    Deriving from ``TrialError`` keeps the reason when ``trials.py`` runs the
    scenario, instead of reducing it to the exception type name.
    """


# ---------------------------------------------------------------------------
# Input loading
# ---------------------------------------------------------------------------


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _sha256_file(path: Path) -> str:
    return _sha256_bytes(path.read_bytes())


def _read_json(path: Path, label: str):
    if not path.is_file():
        raise LlamaError(f"missing {label} input")
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        raise LlamaError(f"{label} input is not valid JSON") from None


def _read_jsonl(path: Path, label: str) -> list:
    if not path.is_file():
        raise LlamaError(f"missing {label} input")
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError):
        raise LlamaError(f"{label} input is not valid UTF-8") from None
    lines = text.splitlines()
    records = []
    for number, line in enumerate(lines, 1):
        if not line.strip():
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            raise LlamaError(f"{label} line {number} is not valid JSON") from None
        records.append(value)
    if not records:
        raise LlamaError(f"{label} input has no records")
    return records


def load_manual(path) -> list[dict]:
    """Load and validate a prepared ``manual.jsonl``.

    Each record needs nonempty ``id``, ``text`` (or ``content``) and
    ``revision`` strings, ``kind`` either ``doc`` or ``code``, and unique ids.
    A missing ``url`` is filled from the revision and path for the candidate
    JSONL source.  All records must carry the same revision; a mixed or absent
    revision is refused.
    """
    records = _read_jsonl(Path(path), "manual")
    docs: list[dict] = []
    seen: set[str] = set()
    revisions: set[str] = set()
    for number, record in enumerate(records, 1):
        if not isinstance(record, dict):
            raise LlamaError(f"manual record {number} is not an object")
        text = record.get("text", record.get("content"))
        if type(text) is not str or not text.strip():
            raise LlamaError(f"manual record {number} has no text")
        for field in ("id", "revision"):
            value = record.get(field)
            if type(value) is not str or not value.strip():
                raise LlamaError(f"manual record {number} has no {field}")
        kind = record.get("kind")
        if kind not in ("doc", "code"):
            raise LlamaError(f"manual record {number} kind must be doc or code")
        ident = record["id"]
        if ident in seen:
            raise LlamaError(f"manual repeats id {ident}")
        seen.add(ident)
        revisions.add(record["revision"])
        url = record.get("url")
        if type(url) is not str or not url.strip():
            path = record.get("path")
            if type(path) is str and path:
                url = (
                    "https://github.com/ggml-org/llama.cpp/blob/"
                    f"{record['revision']}/{path}"
                )
            else:
                url = f"llama.cpp:{ident}"
        doc = dict(record)
        doc["content"] = text
        doc["url"] = url
        docs.append(doc)
    if len(revisions) != 1:
        raise LlamaError("manual documents carry different revisions")
    docs.sort(key=lambda doc: doc["id"])
    return docs


def _validate_query(name: str, query) -> dict:
    if not isinstance(query, dict):
        raise LlamaError(f"query {name} is not an object")
    target = query.get("target_type")
    if type(target) is not str or not target:
        raise LlamaError(f"query {name} has no target_type")
    if query.get("aggregate", "none") != "none":
        raise LlamaError(f"query {name} aggregate must be none")
    filters = query.get("filters", [])
    if not isinstance(filters, list):
        raise LlamaError(f"query {name} filters must be a list")
    for item in filters:
        if not isinstance(item, dict):
            raise LlamaError(f"query {name} filter is not an object")
        if type(item.get("attribute")) is not str or not item["attribute"]:
            raise LlamaError(f"query {name} filter has no attribute")
        if item.get("op") not in _ALLOWED_OPS:
            raise LlamaError(f"query {name} filter has unknown op")
        if "value" not in item:
            raise LlamaError(f"query {name} filter has no value")
    relations = query.get("relations", [])
    if not isinstance(relations, list):
        raise LlamaError(f"query {name} relations must be a list")
    for relation in relations:
        _validate_relation(name, relation)
    return query


def _validate_relation(name: str, relation) -> None:
    if not isinstance(relation, dict):
        raise LlamaError(f"query {name} relation is not an object")
    text = relation.get("relation")
    if type(text) is not str or "." not in text:
        raise LlamaError(f"query {name} relation must name type.attribute")
    if type(relation.get("other_type")) is not str or not relation["other_type"]:
        raise LlamaError(f"query {name} relation has no other_type")
    if "negate" in relation and type(relation["negate"]) is not bool:
        raise LlamaError(f"query {name} relation negate must be bool")
    where = relation.get("where")
    if where is not None:
        if not isinstance(where, dict):
            raise LlamaError(f"query {name} relation where must be an object")
        filters = where.get("filters", [])
        if not isinstance(filters, list):
            raise LlamaError(f"query {name} where filters must be a list")
        for item in filters:
            if not isinstance(item, dict) or type(item.get("attribute")) is not str:
                raise LlamaError(f"query {name} where filter is invalid")
            if item.get("op") not in _ALLOWED_OPS or "value" not in item:
                raise LlamaError(f"query {name} where filter is invalid")
        nested = where.get("relations", [])
        if not isinstance(nested, list):
            raise LlamaError(f"query {name} where relations must be a list")
        for inner in nested:
            _validate_relation(name, inner)


def load_queries(path) -> dict[str, dict]:
    """Load the typed query files from a directory or one combined JSON file.

    Directory input uses every ``*.json`` file, named by its stem, sorted.
    Combined input is an object mapping query names to query objects.  Every
    query is validated against the small grammar used by
    ``tutorial/llama/queries`` (target_type, filters, relations, aggregate
    ``none``).
    """
    source = Path(path)
    queries: dict[str, dict] = {}
    if source.is_dir():
        files = sorted(source.glob("*.json"))
        if not files:
            raise LlamaError("missing queries input")
        for file in files:
            name = file.stem
            if name in queries:
                raise LlamaError(f"duplicate query name {name}")
            queries[name] = _validate_query(
                name, _read_json(file, f"query {name}")
            )
    elif source.is_file():
        value = _read_json(source, "queries")
        if not isinstance(value, dict) or not value:
            raise LlamaError("queries input must be a nonempty object")
        for name, query in value.items():
            if type(name) is not str or not name:
                raise LlamaError("query name must be a nonempty string")
            queries[name] = _validate_query(name, query)
    else:
        raise LlamaError("missing queries input")
    return dict(sorted(queries.items()))


# ---------------------------------------------------------------------------
# GitHub discussions input and field-only relation shapes
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Discussions:
    issues: tuple[dict, ...]
    changes: tuple[dict, ...]
    comments: tuple[dict, ...]
    document_ids: tuple[str, ...]


def _author_login(author) -> str | None:
    if isinstance(author, dict):
        login = author.get("login")
        return login.strip() if type(login) is str and login.strip() else None
    if type(author) is str and author.strip():
        return author.strip()
    return None


def _labels(labels) -> list[str]:
    if isinstance(labels, dict):
        labels = labels.get("nodes", [])
    if not isinstance(labels, list):
        return []
    result = []
    for label in labels:
        if isinstance(label, dict):
            name = label.get("name")
        else:
            name = label
        if type(name) is str and name:
            result.append(name)
    return sorted(set(result))


def _comments(raw, issue_number: int) -> list[dict]:
    if isinstance(raw, dict):
        raw = raw.get("nodes", [])
    if not isinstance(raw, list):
        return []
    result = []
    for position, item in enumerate(raw, 1):
        if not isinstance(item, dict):
            raise LlamaError(f"comment {position} of issue {issue_number} is invalid")
        ident = item.get("id")
        if type(ident) is not str or not ident.strip():
            raise LlamaError(f"comment {position} of issue {issue_number} has no id")
        result.append(
            {
                "id": ident,
                "url": item.get("url") if type(item.get("url")) is str else "",
                "body": item.get("body") if type(item.get("body")) is str else "",
                "createdAt": item.get("createdAt")
                if type(item.get("createdAt")) is str
                else "",
                "author": _author_login(item.get("author")),
                "issue": issue_number,
            }
        )
    return result


def _normalize_issue(node) -> tuple[dict, list[dict]]:
    if not isinstance(node, dict):
        raise LlamaError("issue node is not an object")
    number = node.get("number")
    if type(number) is not int or number <= 0:
        raise LlamaError("issue has no integer number")
    comments = _comments(node.get("comments", []), number)
    issue = {
        "number": number,
        "title": node.get("title") if type(node.get("title")) is str else "",
        "body": node.get("body") if type(node.get("body")) is str else "",
        "url": node.get("url") if type(node.get("url")) is str else "",
        "state": node.get("state") if type(node.get("state")) is str else "",
        "createdAt": node.get("createdAt")
        if type(node.get("createdAt")) is str
        else "",
        "closedAt": node.get("closedAt")
        if type(node.get("closedAt")) is str
        else None,
        "author": _author_login(node.get("author")),
        "labels": _labels(node.get("labels", [])),
        "comments": comments,
    }
    return issue, comments


def _normalize_change(node) -> dict:
    if not isinstance(node, dict):
        raise LlamaError("change node is not an object")
    number = node.get("number")
    if type(number) is not int or number <= 0:
        raise LlamaError("change has no integer number")
    closes_raw = node.get("closingIssuesReferences", node.get("closes", []))
    if isinstance(closes_raw, dict):
        closes_raw = closes_raw.get("nodes", [])
    if not isinstance(closes_raw, list):
        raise LlamaError(f"change {number} closes is invalid")
    closes = []
    for item in closes_raw:
        value = item.get("number") if isinstance(item, dict) else item
        if type(value) is int:
            closes.append(value)
    files_raw = node.get("files", [])
    if isinstance(files_raw, dict):
        files_raw = files_raw.get("nodes", [])
    if not isinstance(files_raw, list):
        raise LlamaError(f"change {number} files is invalid")
    files = []
    for item in files_raw:
        value = item.get("path") if isinstance(item, dict) else item
        if type(value) is str and value:
            files.append(value)
    merge = node.get("mergeCommit")
    if isinstance(merge, dict):
        merge = merge.get("oid")
    return {
        "number": number,
        "title": node.get("title") if type(node.get("title")) is str else "",
        "body": node.get("body") if type(node.get("body")) is str else "",
        "url": node.get("url") if type(node.get("url")) is str else "",
        "createdAt": node.get("createdAt")
        if type(node.get("createdAt")) is str
        else "",
        "mergedAt": node.get("mergedAt")
        if type(node.get("mergedAt")) is str
        else None,
        "baseRefName": node.get("baseRefName")
        if type(node.get("baseRefName")) is str
        else "",
        "author": _author_login(node.get("author")),
        "mergeCommit": merge if type(merge) is str else "",
        "closes": sorted(set(closes)),
        "files": sorted(set(files)),
    }


def _consume_page(value, issues: list[dict], changes: list[dict], comments: list[dict]) -> None:
    if not isinstance(value, dict):
        raise LlamaError("discussions page is not an object")
    repositories = []
    if isinstance(value.get("data"), dict) and isinstance(
        value["data"].get("repository"), dict
    ):
        repositories.append(value["data"]["repository"])
    if isinstance(value.get("repository"), dict):
        repositories.append(value["repository"])
    if repositories:
        for repository in repositories:
            issue_connection = repository.get("issues")
            if isinstance(issue_connection, dict):
                nodes = issue_connection.get("nodes", [])
                if isinstance(nodes, list):
                    for node in nodes:
                        issue, issue_comments = _normalize_issue(node)
                        issues.append(issue)
                        comments.extend(issue_comments)
            change_connection = repository.get("pullRequests")
            if isinstance(change_connection, dict):
                nodes = change_connection.get("nodes", [])
                if isinstance(nodes, list):
                    for node in nodes:
                        changes.append(_normalize_change(node))
        return
    if "issues" in value or "changes" in value:
        raw_issues = value.get("issues", [])
        raw_changes = value.get("changes", [])
        if not isinstance(raw_issues, list) or not isinstance(raw_changes, list):
            raise LlamaError("discussions issues and changes must be lists")
        for node in raw_issues:
            issue, issue_comments = _normalize_issue(node)
            issues.append(issue)
            comments.extend(issue_comments)
        for node in raw_changes:
            changes.append(_normalize_change(node))
        return
    raise LlamaError("unsupported discussions page")


def load_discussions(path) -> Discussions:
    """Load saved GitHub GraphQL pages or one normalized discussions file.

    A directory is read as sorted ``*.json`` pages, each in GitHub's
    ``data.repository.issues``/``pullRequests`` shape or as normalized
    ``issues``/``changes`` arrays.  Duplicate issue, change or comment ids are
    refused.  Only GitHub's own fields are retained: closing links, changed
    file paths, authors and dates; prose stays in the input documents.
    """
    source = Path(path)
    pages = []
    if source.is_dir():
        files = sorted(source.glob("*.json"))
        if not files:
            raise LlamaError("missing discussions input")
        for file in files:
            pages.append(_read_json(file, "discussions"))
    elif source.is_file():
        pages.append(_read_json(source, "discussions"))
    else:
        raise LlamaError("missing discussions input")

    issues: list[dict] = []
    changes: list[dict] = []
    comments: list[dict] = []
    for page in pages:
        _consume_page(page, issues, changes, comments)

    issue_numbers = set()
    for issue in issues:
        if issue["number"] in issue_numbers:
            raise LlamaError(f"discussions repeats issue {issue['number']}")
        issue_numbers.add(issue["number"])
    change_numbers = set()
    for change in changes:
        if change["number"] in change_numbers:
            raise LlamaError(f"discussions repeats change {change['number']}")
        change_numbers.add(change["number"])
    comment_ids = set()
    for comment in comments:
        if comment["id"] in comment_ids:
            raise LlamaError(f"discussions repeats comment {comment['id']}")
        comment_ids.add(comment["id"])

    issues.sort(key=lambda item: item["number"])
    changes.sort(key=lambda item: item["number"])
    comments.sort(key=lambda item: item["id"])
    document_ids = sorted(
        [f"issue:{item['number']}" for item in issues]
        + [f"comment:{item['id']}" for item in comments]
        + [f"change:{item['number']}" for item in changes]
    )
    return Discussions(
        issues=tuple(issues),
        changes=tuple(changes),
        comments=tuple(comments),
        document_ids=tuple(document_ids),
    )


def _discussion_maps(discussions: Discussions):
    issues = {issue["number"]: issue for issue in discussions.issues}
    changes = {change["number"]: change for change in discussions.changes}
    fixes: dict[int, list[int]] = defaultdict(list)
    touches: dict[str, list[int]] = defaultdict(list)
    authored: dict[str, list[int]] = defaultdict(list)
    reported: dict[str, list[int]] = defaultdict(list)
    for change in discussions.changes:
        number = change["number"]
        for issue in change["closes"]:
            fixes[issue].append(number)
        for path in change["files"]:
            touches[path].append(number)
        if change["author"]:
            authored[change["author"]].append(number)
    for issue in discussions.issues:
        if issue["author"]:
            reported[issue["author"]].append(issue["number"])
    return issues, changes, fixes, touches, authored, reported


def _relation_result(
    discussions: Discussions,
    shape: str,
    subject: dict,
    rows: list[dict],
) -> dict:
    return {
        "shape": shape,
        "subject": subject,
        "rows": rows,
        "count": len(rows),
        "status": "Stated" if rows else "NotSearched",
        # query_shape answers in Python; no candidate command computes it.
        "computed_by": "evaluator",
        "coverage": {
            "reader": None,
            "scope": "GitHub's own issue, change, author and file fields",
            "examined": [],
            "missing": list(discussions.document_ids),
        },
    }


def query_shape(discussions: Discussions, shape: str, subject: dict) -> dict:
    """Answer one of the five field-only relation shapes.

    ``one_hop`` asks for merged changes closing an issue; ``empty`` asks the
    same question for an issue drawn as empty; ``by_a_file`` asks for issues
    fixed by changes touching a file; ``files_of_an_issue`` asks for files
    touched by changes fixing an issue; ``openers`` asks for authors of changes
    fixing issues reported by a person.  Every row comes only from GitHub's
    own fields, so no row carries a quote or citation, and an empty answer
    with no reader is ``NotSearched`` rather than a searched absence.
    """
    if shape not in SHAPES:
        raise LlamaError(f"unknown query shape {shape}")
    if not isinstance(subject, dict):
        raise LlamaError(f"shape {shape} subject must be an object")
    issues, changes, fixes, touches, authored, reported = _discussion_maps(discussions)

    def issue_subject() -> int:
        value = subject.get("issue")
        if type(value) is not int:
            raise LlamaError(f"shape {shape} needs an integer issue")
        return value

    if shape in ("one_hop", "empty"):
        issue = issue_subject()
        rows = []
        for number in sorted(fixes.get(issue, [])):
            change = changes[number]
            rows.append(
                {
                    "kind": "change",
                    "number": number,
                    "url": change["url"],
                    "mergedAt": change["mergedAt"],
                    "author": change["author"],
                    "files": list(change["files"]),
                    "closes": list(change["closes"]),
                }
            )
        return _relation_result(discussions, shape, {"issue": issue}, rows)

    if shape == "by_a_file":
        path = subject.get("file")
        if type(path) is not str or not path:
            raise LlamaError("shape by_a_file needs a file path")
        found = set()
        for change_number in touches.get(path, []):
            found.update(changes[change_number]["closes"])
        rows = [
            {
                "kind": "issue",
                "number": number,
                "url": issues[number]["url"],
                "author": issues[number]["author"],
            }
            for number in sorted(found)
        ]
        return _relation_result(discussions, shape, {"file": path}, rows)

    if shape == "files_of_an_issue":
        issue = issue_subject()
        found = set()
        for change_number in fixes.get(issue, []):
            found.update(changes[change_number]["files"])
        rows = [{"kind": "file", "path": path} for path in sorted(found)]
        return _relation_result(discussions, shape, {"issue": issue}, rows)

    person = subject.get("person")
    if type(person) is not str or not person:
        raise LlamaError("shape openers needs a person login")
    issue_numbers = reported.get(person, [])
    openers = set()
    for issue in issue_numbers:
        for change_number in fixes.get(issue, []):
            author = changes[change_number]["author"]
            if author:
                openers.add(author)
    rows = [{"kind": "person", "login": login} for login in sorted(openers)]
    return _relation_result(discussions, shape, {"person": person}, rows)


# ---------------------------------------------------------------------------
# Manual recipe records and typed query evaluation
# ---------------------------------------------------------------------------


def _fold(value: str) -> str:
    return "".join(
        ch for ch in value.casefold() if ch.isalnum() or ch == "_"
    )


def _quantity(text: str):
    try:
        return Decimal(text)
    except (InvalidOperation, ValueError):
        return None


def _matches_documents(doc: dict, rule_documents) -> bool:
    if not isinstance(rule_documents, dict) or not rule_documents:
        return True
    kinds = rule_documents.get("kind")
    if isinstance(kinds, list) and doc.get("kind") not in kinds:
        return False
    exts = rule_documents.get("ext")
    if isinstance(exts, list) and doc.get("ext", "") not in exts:
        return False
    return True


def _split_with_spans(text: str, split_re: re.Pattern):
    last = 0
    for match in split_re.finditer(text):
        if match.start() > last:
            yield last, text[last : match.start()]
        last = match.end()
    if last < len(text):
        yield last, text[last:]


def _compile_rule(rule: dict):
    try:
        pattern = re.compile(rule["pattern"])
    except (KeyError, re.error):
        raise LlamaError("recipe rule pattern does not compile") from None
    each = rule.get("each")
    split = item = None
    if isinstance(each, dict):
        try:
            split = re.compile(each.get("split", r"\s+"))
        except re.error:
            raise LlamaError("recipe rule split does not compile") from None
        if each.get("item") is not None:
            try:
                item = re.compile(f"^(?:{each['item']})$")
            except re.error:
                raise LlamaError("recipe rule item does not compile") from None
    return pattern, each, split, item


def extract_records(docs: list[dict], recipe_path) -> list[dict]:
    """Read typed records from manual documents using a recipe's rules.

    This is a small generic interpreter of the recipe's declared entity
    metadata sources and claim rules: ``documents`` filters, named captures,
    fixed ``fields``, ``each`` item expansion, quantity values, duplicate
    suppression and the longer-span rule that keeps a shorter form of the
    same kind from double-reading a sentence.  The llama.cpp recipe is data;
    this function adds no llama-specific pattern of its own.
    """
    path = Path(recipe_path)
    if not path.is_file():
        raise LlamaError("missing recipe input")
    try:
        recipe = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        raise LlamaError("recipe input is not valid TOML") from None
    ontology = (
        recipe.get("enrichment", {}).get("ontology", {})
        if isinstance(recipe.get("enrichment"), dict)
        else {}
    )
    types = ontology.get("types", []) if isinstance(ontology, dict) else []
    if not isinstance(types, list):
        raise LlamaError("recipe ontology types must be a list")

    records: list[dict] = []
    seen_entities: set[tuple] = set()
    for decl in types:
        if not isinstance(decl, dict) or decl.get("kind") != "entity":
            continue
        name = decl.get("name")
        if type(name) is not str or not name:
            continue
        source = decl.get("source") if isinstance(decl.get("source"), dict) else {}
        metadata_keys = source.get("metadata", [])
        source_attrs = source.get("attributes", {})
        identity = decl.get("identity", [])
        if not isinstance(metadata_keys, list) or not isinstance(source_attrs, dict):
            continue
        if not isinstance(identity, list) or not identity:
            continue
        for doc in docs:
            for key in metadata_keys:
                raw = doc.get(key)
                values = raw if isinstance(raw, list) else [raw] if raw is not None else []
                for value in values:
                    if not isinstance(value, (str, int, bool)):
                        continue
                    attributes = {}
                    for attr, mapping in source_attrs.items():
                        if mapping == "value":
                            attributes[attr] = str(value)
                        else:
                            attributes[attr] = str(doc.get(mapping, ""))
                    identity_key = "\x1f".join(
                        _fold(attributes.get(attr, "")) for attr in identity
                    )
                    marker = (name, identity_key)
                    if marker in seen_entities:
                        continue
                    seen_entities.add(marker)
                    records.append(
                        {
                            "type": name,
                            "attributes": attributes,
                            "identity": identity_key,
                            "provenance": [],
                            "entity": True,
                        }
                    )

    compiled_by_type: dict[str, list[dict]] = defaultdict(list)
    attributes_by_type: dict[str, dict] = {}
    for decl in types:
        if not isinstance(decl, dict) or decl.get("kind") != "claim":
            continue
        name = decl.get("name")
        rules = decl.get("rules", [])
        if type(name) is not str or not name or not isinstance(rules, list) or not rules:
            continue
        attrs = {}
        for attribute in decl.get("attributes", []) or []:
            if isinstance(attribute, dict) and type(attribute.get("name")) is str:
                attrs[attribute["name"]] = attribute
        attributes_by_type[name] = attrs
        for rule in rules:
            if not isinstance(rule, dict) or type(rule.get("id")) is not str:
                raise LlamaError(f"recipe claim {name} has an invalid rule")
            pattern, each, split, item = _compile_rule(rule)
            compiled_by_type[name].append(
                {
                    "rule": rule,
                    "pattern": pattern,
                    "each": each,
                    "split": split,
                    "item": item,
                }
            )

    for claim_type, compiled in compiled_by_type.items():
        attrs = attributes_by_type[claim_type]
        quantities = {
            key
            for key, attr in attrs.items()
            if attr.get("type") == "quantity"
        }
        for compiled_rule in compiled:
            rule = compiled_rule["rule"]
            pattern = compiled_rule["pattern"]
            each = compiled_rule["each"]
            split = compiled_rule["split"]
            item_re = compiled_rule["item"]
            rule_id = rule["id"]
            rule_documents = rule.get("documents", {})
            fixed_fields = rule.get("fields", {})
            if not isinstance(fixed_fields, dict):
                fixed_fields = {}
            seen: set[tuple] = set()
            for doc in docs:
                if not _matches_documents(doc, rule_documents):
                    continue
                text = doc.get("content", "")
                raw_matches = list(pattern.finditer(text))
                if not raw_matches:
                    continue
                matches = []
                for match in raw_matches:
                    start, end = match.start(), match.end()
                    contained = False
                    for other in compiled:
                        if other["rule"]["id"] == rule_id:
                            continue
                        if not _matches_documents(doc, other["rule"].get("documents", {})):
                            continue
                        for longer in other["pattern"].finditer(text):
                            if (
                                longer.start() <= start
                                and end <= longer.end()
                                and (longer.end() - longer.start()) > (end - start)
                            ):
                                contained = True
                                break
                        if contained:
                            break
                    if not contained:
                        matches.append(match)
                for match in matches:
                    quote = match.group(0)
                    captures = match.groupdict()
                    if each is not None and split is not None:
                        group = each.get("group")
                        group_text = match.group(group) if group in captures else None
                        if group_text is None:
                            continue
                        items = []
                        base_offset = match.start(group)
                        for offset, segment in _split_with_spans(group_text, split):
                            segment = segment.strip()
                            if not segment:
                                continue
                            if item_re is not None:
                                found = item_re.match(segment)
                                if found is None:
                                    continue
                                groups = found.groupdict()
                                value = groups.get("value") or found.group(0)
                            else:
                                value = segment
                            items.append(value.strip())
                    else:
                        items = [None]
                    for item_value in items:
                        marker = (doc["id"], quote, item_value or "")
                        if marker in seen:
                            continue
                        seen.add(marker)
                        attributes = {}
                        for attr_name in attrs:
                            value = captures.get(attr_name)
                            if value is not None:
                                value = value.strip()
                            if value:
                                attributes[attr_name] = value
                        for attr_name, value in fixed_fields.items():
                            if attr_name in attrs:
                                attributes[attr_name] = str(value)
                        if each is not None and item_value is not None:
                            field_name = each.get("field")
                            if field_name in attrs:
                                attributes[field_name] = item_value
                        provenance = {
                            "document": doc["id"],
                            "start": match.start(),
                            "end": match.end(),
                            "quote": quote,
                            "quote_sha256": _sha256_bytes(quote.encode("utf-8")),
                        }
                        records.append(
                            {
                                "type": claim_type,
                                "attributes": attributes,
                                "identity": None,
                                "provenance": [provenance],
                                "entity": False,
                                "rule": rule_id,
                                "quantities": quantities,
                            }
                        )
    return records


def _attribute_value(record: dict, name: str):
    value = record["attributes"].get(name)
    if value is None or value == "":
        return None
    if name in record.get("quantities", ()):
        number = _quantity(value)
        if number is not None:
            return number
    return value


def _coerce_filter(record: dict, name: str, value):
    if value == _MISSING:
        return None
    actual = _attribute_value(record, name)
    if actual is None:
        return None
    if isinstance(actual, Decimal):
        if isinstance(value, bool) or not isinstance(value, (int, float, str)):
            return None
        try:
            return Decimal(str(value))
        except (InvalidOperation, ValueError):
            return None
    return str(value)


def _compare(actual, op: str, expected) -> bool:
    if actual is None or expected is None:
        return False
    if op == "eq":
        if isinstance(actual, Decimal) and isinstance(expected, Decimal):
            return actual == expected
        return str(actual) == str(expected)
    try:
        if isinstance(actual, Decimal) or isinstance(expected, Decimal):
            left, right = Decimal(str(actual)), Decimal(str(expected))
        else:
            left, right = str(actual), str(expected)
    except (InvalidOperation, ValueError):
        return False
    if op == "lt":
        return left < right
    if op == "le":
        return left <= right
    if op == "gt":
        return left > right
    if op == "ge":
        return left >= right
    return False


def _filter_matches(record: dict, item: dict, root: dict) -> bool:
    name = item["attribute"]
    value = item["value"]
    if isinstance(value, dict) and set(value) == {"target"}:
        target_name = value["target"]
        expected = _attribute_value(root, target_name)
        if expected is None:
            result = False
        else:
            actual = _attribute_value(record, name)
            result = _compare(actual, item["op"], expected)
    else:
        actual = _attribute_value(record, name)
        expected = _coerce_filter(record, name, value)
        if value == _MISSING:
            result = actual is None
        else:
            result = _compare(actual, item["op"], expected)
    return (not result) if item.get("negate") else result


def _identity_of(record: dict) -> str | None:
    if record.get("entity"):
        return record.get("identity")
    return None


def _related(records: list[dict], current: dict, relation: dict, by_type) -> list[dict]:
    rel = relation["relation"]
    rel_type, attr = rel.split(".", 1)
    other_type = relation["other_type"]
    if rel_type == current["type"]:
        # Forward: current's ref attribute points at an entity of other_type.
        value = current["attributes"].get(attr)
        if value is None:
            return []
        folded = _fold(str(value))
        return [
            record
            for record in by_type.get(other_type, [])
            if record.get("entity") and record.get("identity") == folded
        ]
    if rel_type == other_type:
        # Reverse: other_type's ref attribute points at the current entity.
        identity = _identity_of(current)
        if identity is None:
            return []
        result = []
        for record in by_type.get(other_type, []):
            value = record["attributes"].get(attr)
            if value is not None and _fold(str(value)) == identity:
                result.append(record)
        return result
    raise LlamaError(f"relation {rel} does not connect {current['type']} and {other_type}")


def _where_matches(record: dict, where, root: dict, records: list[dict], by_type) -> bool:
    if not where:
        return True
    for item in where.get("filters", []):
        if not _filter_matches(record, item, root):
            return False
    for relation in where.get("relations", []):
        candidates = _related(records, record, relation, by_type)
        matched = any(
            _where_matches(candidate, relation.get("where"), root, records, by_type)
            for candidate in candidates
        )
        if relation.get("negate"):
            if matched:
                return False
        elif not matched:
            return False
    return True


def evaluate_query(query: dict, records: list[dict]) -> list[dict]:
    """Evaluate one typed query over records and return its target rows.

    Filters compare target attributes (literal or another target attribute);
    relations follow ``type.attribute`` references in either direction and
    may be negated; nested ``where`` clauses apply to the related record.  A
    row carries the target record's attributes and its own source citations.
    """
    _validate_query("query", query)
    by_type: dict[str, list[dict]] = defaultdict(list)
    for record in records:
        by_type[record["type"]].append(record)
    rows = []
    for record in by_type.get(query["target_type"], []):
        if not all(
            _filter_matches(record, item, record)
            for item in query.get("filters", [])
        ):
            continue
        if not _where_matches(record, query, record, records, by_type):
            continue
        rows.append(
            {
                "target_type": record["type"],
                "attributes": {
                    key: value
                    for key, value in sorted(record["attributes"].items())
                    if value is not None
                },
                "citations": [dict(item) for item in record.get("provenance", [])],
                "rule": record.get("rule"),
            }
        )
    rows.sort(
        key=lambda row: (
            row["target_type"],
            json.dumps(row["attributes"], sort_keys=True, ensure_ascii=False),
            json.dumps(row["citations"], sort_keys=True, ensure_ascii=False),
        )
    )
    return rows


# ---------------------------------------------------------------------------
# Sealed audit
# ---------------------------------------------------------------------------


def _audit_entry(manifest_path: Path, name: str, value, label: str) -> tuple[Path, str]:
    if not isinstance(value, dict):
        raise LlamaError(f"sealed audit {label} must be an object")
    raw_path = value.get("path")
    digest = value.get("sha256")
    if type(raw_path) is not str or not raw_path.strip():
        raise LlamaError(f"sealed audit {label} has no path")
    if type(digest) is not str or not _SHA256.fullmatch(digest):
        raise LlamaError(f"sealed audit {label} sha256 is invalid")
    path = Path(raw_path)
    if not path.is_absolute():
        path = manifest_path.parent / path
    if not path.is_file():
        raise LlamaError(f"sealed audit {label} file is missing")
    if _sha256_file(path) != digest:
        raise LlamaError(f"sealed audit {label} digest mismatch")
    return path, digest


def _record_count(path: Path, label: str) -> int:
    if path.suffix == ".jsonl":
        try:
            return sum(
                1
                for line in path.read_text(encoding="utf-8").splitlines()
                if line.strip()
            )
        except (OSError, UnicodeDecodeError):
            raise LlamaError(f"sealed audit {label} file is unreadable") from None
    if path.suffix == ".json":
        try:
            value = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError):
            raise LlamaError(f"sealed audit {label} file is unreadable") from None
        if isinstance(value, list):
            return len(value)
        raise LlamaError(f"sealed audit {label} file must be a JSON list")
    raise LlamaError(f"sealed audit {label} file must be .jsonl or .json")


def full_history_claim(sealed_audit_path) -> dict:
    """Verify and return a full-history claim only from a sealed audit.

    The manifest is JSON with ``sealed: true``, ``documents``, entries
    ``questions``, ``key`` and ``source`` (each ``path`` and ``sha256``),
    ``source.documents`` equal to ``documents`` and ``result`` with integer
    ``exact`` and ``total`` (``0 <= exact <= total``).  Every referenced file
    must exist and match its digest.  The question and key record counts must
    each equal ``total`` (so ``exact`` and ``total`` cannot be copied from an
    unrelated manifest), the source record count must equal ``documents``, and
    ``documents`` must be the registered 72,134-document full-history
    population.  Missing or inconsistent evidence is refused with
    ``LlamaError``.
    """
    if sealed_audit_path is None:
        raise LlamaError("sealed audit is required for a full-history claim")
    manifest_path = Path(sealed_audit_path)
    manifest = _read_json(manifest_path, "sealed audit")
    if not isinstance(manifest, dict):
        raise LlamaError("sealed audit manifest must be an object")
    if manifest.get("sealed") is not True:
        raise LlamaError("sealed audit manifest is not sealed")
    documents = manifest.get("documents")
    if type(documents) is not int or documents <= 0:
        raise LlamaError("sealed audit documents must be a positive integer")
    result = manifest.get("result")
    if not isinstance(result, dict):
        raise LlamaError("sealed audit result must be an object")
    exact, total = result.get("exact"), result.get("total")
    if type(exact) is not int or type(total) is not int or total <= 0:
        raise LlamaError("sealed audit result counts are invalid")
    if exact < 0 or exact > total:
        raise LlamaError("sealed audit exact count exceeds total")
    if documents != FULL_HISTORY_POPULATION:
        raise LlamaError(
            "sealed audit population mismatch: "
            f"expected {FULL_HISTORY_POPULATION}, got {documents}"
        )
    questions_path, questions_digest = _audit_entry(
        manifest_path, "questions", manifest.get("questions"), "questions"
    )
    key_path, key_digest = _audit_entry(
        manifest_path, "key", manifest.get("key"), "key"
    )
    question_count = _record_count(questions_path, "questions")
    key_count = _record_count(key_path, "key")
    if total != question_count:
        raise LlamaError(
            f"sealed audit total {total} does not match {question_count} questions"
        )
    if key_count != total:
        raise LlamaError(
            f"sealed audit key count {key_count} does not match total {total}"
        )
    source_entry = manifest.get("source")
    source_path, source_digest = _audit_entry(
        manifest_path, "source", source_entry, "source"
    )
    if source_entry.get("documents") != documents:
        raise LlamaError("sealed audit source document count mismatch")
    if _record_count(source_path, "source") != documents:
        raise LlamaError("sealed audit source document count mismatch")
    return {
        "status": "sealed",
        "claimed": True,
        "documents": documents,
        "exact": exact,
        "total": total,
        "digests": {
            "questions": questions_digest,
            "key": key_digest,
            "source": source_digest,
        },
    }


# ---------------------------------------------------------------------------
# Candidate commands and the measurement
# ---------------------------------------------------------------------------


def _run(command, argv: list[str], check: bool = True):
    if command is not None:
        return command(argv, check=check)
    completed = subprocess.run(argv, capture_output=True, check=False)
    if check and completed.returncode != 0:
        raise LlamaError(
            f"candidate command exited with code {completed.returncode}"
        )
    return completed


def _stdout(result) -> bytes:
    data = result.stdout
    if isinstance(data, bytes):
        return data
    return str(data).encode("utf-8")


def _run_json(command, argv: list[str]) -> dict:
    result = _run(command, argv, check=True)
    try:
        return json.loads(_stdout(result).decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        raise LlamaError("candidate command returned invalid JSON") from None


class _CandidateRoot:
    """Public candidate commands over one pinned prepared corpus root.

    Every membership, group count, join edge and document field comes from a
    candidate command (``map``, ``select``, ``groups``, ``align`` or
    ``open-document``).  The caller only supplies prepared documents and
    composes the returned identifiers.
    """

    LIMIT = 1_000_000

    def __init__(self, command, root, workdir, name: str, known_keys=()):
        self.command = command
        self.root = Path(root)
        self.workdir = Path(workdir)
        self.name = name
        self.known_keys = set(known_keys)
        self._metadata: dict[str, dict] = {}
        self._select_cache: dict[tuple, tuple[frozenset, int]] = {}
        self._groups_cache: dict[tuple, dict] = {}
        self._align_count = 0
        self.pin_path = self.workdir / f"{name}-pin.json"
        mapped = _run_json(
            command, ["{binary}", "--root", str(self.root), "map"]
        )
        self.at = mapped["at"]
        self.pin_path.write_text(
            json.dumps(self.at, sort_keys=True) + "\n", encoding="utf-8"
        )
        self.hashes = {
            document["document"]: document["record_hash"]
            for document in mapped.get("documents", [])
        }

    def metadata(self, doc_id: str) -> dict:
        if doc_id not in self._metadata:
            digest = self.hashes.get(doc_id)
            if digest is None:
                raise LlamaError(f"candidate document {doc_id} is not held")
            opened = _run_json(
                self.command,
                [
                    "{binary}",
                    "--root",
                    str(self.root),
                    "open-document",
                    "--at",
                    str(self.pin_path),
                    doc_id,
                    digest,
                ],
            )
            self._metadata[doc_id] = opened.get("metadata", {})
        return self._metadata[doc_id]

    def select(self, fields: dict, limit: int | None = None) -> tuple[frozenset, int]:
        limit = self.LIMIT if limit is None else limit
        fields = {str(key): str(value) for key, value in fields.items()}
        marker = (tuple(sorted(fields.items())), limit)
        if marker not in self._select_cache:
            if any(key not in self.known_keys for key in fields):
                self._select_cache[marker] = (frozenset(), 0)
            else:
                argv = ["{binary}", "--root", str(self.root), "select"]
                for key, value in sorted(fields.items()):
                    argv += ["--field", f"{key}={value}"]
                argv += ["--limit", str(limit)]
                data = _run_json(self.command, argv)
                ids = frozenset(data.get("ids", []))
                total = int(data.get("total", 0))
                if len(ids) != total:
                    raise LlamaError(
                        "candidate select page is truncated: "
                        f"returned {len(ids)} of {total} for {sorted(fields.items())}"
                    )
                self._select_cache[marker] = (ids, total)
        return self._select_cache[marker]

    def groups(self, fields: dict, by: str, limit: int | None = None) -> dict:
        limit = self.LIMIT if limit is None else limit
        fields = {str(key): str(value) for key, value in fields.items()}
        marker = (tuple(sorted(fields.items())), by, limit)
        if marker not in self._groups_cache:
            if by not in self.known_keys or any(
                key not in self.known_keys for key in fields
            ):
                self._groups_cache[marker] = {
                    "counts": {},
                    "missing": 0,
                    "matched": 0,
                }
            else:
                argv = ["{binary}", "--root", str(self.root), "groups"]
                for key, value in sorted(fields.items()):
                    argv += ["--field", f"{key}={value}"]
                argv += ["--by", by, "--limit", str(limit)]
                data = _run_json(self.command, argv)
                counts = [
                    (str(pair[0]), int(pair[1]))
                    for pair in data.get("counts", [])
                ]
                total_groups = int(data.get("total_groups", 0))
                if len(counts) != total_groups:
                    raise LlamaError(
                        "candidate groups page is truncated: "
                        f"returned {len(counts)} of {total_groups} for by {by}"
                    )
                self._groups_cache[marker] = {
                    "counts": dict(counts),
                    "missing": int(data.get("missing", 0)),
                    "matched": int(data.get("matched", 0)),
                }
        return self._groups_cache[marker]

    def align_pairs(
        self, left_ids, right_ids, left_key: str, right_key: str
    ) -> list[tuple[str, str]]:
        left_ids = sorted(set(left_ids))
        right_ids = sorted(set(right_ids))
        if not left_ids or not right_ids:
            return []
        left_records = []
        right_records = []
        left_has = False
        right_has = False
        for doc_id in left_ids:
            meta = self.metadata(doc_id)
            fields = {"_v": {"text": "1"}}
            if left_key in meta:
                fields["key"] = {"text": str(meta[left_key])}
                left_has = True
            left_records.append({"document": doc_id, "fields": fields})
        for doc_id in right_ids:
            meta = self.metadata(doc_id)
            fields = {"_v": {"text": "1"}}
            if right_key in meta:
                fields["key"] = {"text": str(meta[right_key])}
                right_has = True
            right_records.append({"document": doc_id, "fields": fields})
        if not left_has or not right_has:
            return []
        self._align_count += 1
        input_path = (
            self.workdir / f"{self.name}-align-{self._align_count:04d}.json"
        )
        payload = {
            "left": left_records,
            "right": right_records,
            "spec": {
                "keys": [{"left": "key", "right": "key"}],
                "values": [{"left": "_v", "right": "_v"}],
            },
        }
        input_path.write_text(
            json.dumps(payload, sort_keys=True, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        reply = _run_json(
            self.command,
            [
                "{binary}",
                "--root",
                str(self.root),
                "align",
                str(self.root),
                str(self.root),
                str(input_path),
            ],
        )
        pairs = []
        for candidate in reply.get("candidates", []):
            if candidate.get("classification") not in ("matched", "conflicting"):
                continue
            left = candidate.get("left") or {}
            right = candidate.get("right") or {}
            left_doc = (left.get("provenance") or {}).get("document")
            right_doc = (right.get("provenance") or {}).get("document")
            if left_doc and right_doc:
                pairs.append((left_doc, right_doc))
        return pairs


def _build_candidate_root(command, workdir: Path, name: str, documents: list[dict]) -> _CandidateRoot:
    lines = []
    known_keys = set()
    for document in documents:
        metadata = {
            str(key): str(value)
            for key, value in document.get("metadata", {}).items()
        }
        known_keys.update(metadata)
        record = {
            "id": document["id"],
            "content": document.get("content") or document["id"],
            "url": document.get("url") or f"llama:{document['id']}",
        }
        record.update(metadata)
        lines.append(json.dumps(record, sort_keys=True, ensure_ascii=False) + "\n")
    source = workdir / f"{name}.jsonl"
    source.write_text("".join(lines), encoding="utf-8")
    recipe_path = workdir / f"{name}-recipe.json"
    recipe_path.write_text(
        json.dumps(
            {
                "corpus": f"llama-{name}",
                "scope": f"Prepared synthetic llama.cpp {name} records",
                "custody": "Personal",
                "split_headings": False,
                "ontology": {"fields": {"record.placeholder": "Many"}},
                "rules": [],
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    root_path = workdir / f"{name}-root"
    _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root_path),
            "build",
            str(recipe_path),
            str(source),
        ],
    )
    return _CandidateRoot(command, root_path, workdir, name, known_keys=known_keys)


def _candidate_recipe_from_toml(recipe_path) -> dict:
    """Mechanically translate the findings TOML recipe into the rewrite JSON recipe.

    Only recipe declarations are copied: claim and entity types, their
    attributes, metadata sources, document filters, capture rules and each
    expansion.  No document text is read here.  The old ``peer`` custody has
    no rewrite spelling, so the translated local recipe uses ``Personal``.
    """
    path = Path(recipe_path)
    if not path.is_file():
        raise LlamaError("missing recipe input")
    try:
        recipe = tomllib.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        raise LlamaError("recipe input is not valid TOML") from None
    enrichment = recipe.get("enrichment")
    ontology = enrichment.get("ontology") if isinstance(enrichment, dict) else None
    types = ontology.get("types") if isinstance(ontology, dict) else None
    if not isinstance(types, list):
        raise LlamaError("recipe ontology types must be a list")
    translated = []
    for decl in types:
        if not isinstance(decl, dict):
            raise LlamaError("recipe ontology type is not an object")
        name = decl.get("name")
        kind = decl.get("kind")
        if type(name) is not str or not name:
            raise LlamaError("recipe ontology type has no name")
        if kind not in ("entity", "claim"):
            raise LlamaError(f"recipe type {name} has unknown kind")
        attributes = []
        for attr in decl.get("attributes", []) or []:
            if not isinstance(attr, dict):
                raise LlamaError(f"recipe type {name} has an invalid attribute")
            attr_name = attr.get("name")
            attr_type = attr.get("type")
            if type(attr_name) is not str or not attr_name:
                raise LlamaError(f"recipe type {name} has an attribute with no name")
            if attr_type not in ("text", "quantity", "ref"):
                raise LlamaError(
                    f"recipe type {name} attribute {attr_name} has unknown type"
                )
            entry = {"name": attr_name, "type": attr_type}
            if attr_type == "ref":
                target = attr.get("of")
                if type(target) is not str or not target:
                    raise LlamaError(
                        f"recipe type {name} ref attribute {attr_name} has no target"
                    )
                entry["of"] = target
            attributes.append(entry)
        out = {"name": name, "kind": kind, "attributes": attributes}
        if kind == "entity":
            identity = decl.get("identity", [])
            if (
                not isinstance(identity, list)
                or not identity
                or not all(type(item) is str and item for item in identity)
            ):
                raise LlamaError(f"recipe entity {name} has an invalid identity")
            out["identity"] = list(identity)
            source = decl.get("source")
            if not isinstance(source, dict):
                raise LlamaError(f"recipe entity {name} has no metadata source")
            metadata = source.get("metadata", [])
            if (
                not isinstance(metadata, list)
                or not metadata
                or not all(type(item) is str and item for item in metadata)
            ):
                raise LlamaError(
                    f"recipe entity {name} has an invalid metadata source"
                )
            mappings = source.get("attributes", {})
            if not isinstance(mappings, dict):
                raise LlamaError(
                    f"recipe entity {name} has invalid source attributes"
                )
            readers = {}
            for attr_name, reader in mappings.items():
                if type(attr_name) is not str or not attr_name:
                    raise LlamaError(
                        f"recipe entity {name} has an invalid source attribute"
                    )
                if reader not in ("value", "field"):
                    raise LlamaError(
                        f"recipe entity {name} source attribute {attr_name} "
                        f"has unknown reader {reader!r}"
                    )
                readers[attr_name] = reader
            out["source"] = {"metadata": list(metadata), "attributes": readers}
        else:
            rules = []
            for rule in decl.get("rules", []) or []:
                if not isinstance(rule, dict):
                    raise LlamaError(f"recipe claim {name} has an invalid rule")
                rule_id = rule.get("id")
                pattern = rule.get("pattern")
                if type(rule_id) is not str or not rule_id:
                    raise LlamaError(f"recipe claim {name} has a rule with no id")
                if type(pattern) is not str or not pattern:
                    raise LlamaError(
                        f"recipe claim {name} rule {rule_id} has no pattern"
                    )
                out_rule = {"id": rule_id, "pattern": pattern}
                fields = rule.get("fields")
                if fields:
                    if not isinstance(fields, dict):
                        raise LlamaError(
                            f"recipe claim {name} rule {rule_id} has invalid fields"
                        )
                    out_rule["fields"] = {
                        str(key): str(value) for key, value in fields.items()
                    }
                each = rule.get("each")
                if each is not None:
                    if not isinstance(each, dict):
                        raise LlamaError(
                            f"recipe claim {name} rule {rule_id} has invalid each"
                        )
                    out_each = {}
                    for key in ("group", "field", "split", "item"):
                        value = each.get(key)
                        if value is not None:
                            if type(value) is not str or not value:
                                raise LlamaError(
                                    f"recipe claim {name} rule {rule_id} "
                                    f"has invalid each.{key}"
                                )
                            out_each[key] = value
                    if "group" not in out_each or "field" not in out_each:
                        raise LlamaError(
                            f"recipe claim {name} rule {rule_id} each needs group and field"
                        )
                    out_rule["each"] = out_each
                documents = rule.get("documents")
                if documents:
                    if not isinstance(documents, dict):
                        raise LlamaError(
                            f"recipe claim {name} rule {rule_id} has invalid documents"
                        )
                    out_documents = {}
                    for key, accepted in documents.items():
                        if (
                            type(key) is not str
                            or not key
                            or not isinstance(accepted, list)
                            or not all(type(item) is str for item in accepted)
                        ):
                            raise LlamaError(
                                f"recipe claim {name} rule {rule_id} "
                                f"has invalid documents.{key}"
                            )
                        out_documents[key] = list(accepted)
                    out_rule["documents"] = out_documents
                rules.append(out_rule)
            if rules:
                out["rules"] = rules
        translated.append(out)
    corpus = recipe.get("corpus") if isinstance(recipe.get("corpus"), dict) else {}
    corpus_id = corpus.get("id")
    scope = corpus.get("name")
    return {
        "corpus": corpus_id
        if type(corpus_id) is str and corpus_id
        else "llama-cpp-findings",
        "scope": scope
        if type(scope) is str and scope
        else "llama.cpp findings recipe",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"record.placeholder": "Many"}},
        "rules": [],
        "types": translated,
    }


def _write_manual_candidate_source(docs: list[dict], path: Path) -> Path:
    """Write the loaded manual as a candidate JSONL source.

    Document text stays in ``content``; every other prepared input field is
    carried as metadata for the recipe's entity sources and document filters.
    """
    lines = []
    for doc in docs:
        record = {
            "id": doc["id"],
            "content": doc["content"],
            "url": doc["url"],
        }
        for key, value in doc.items():
            if key in ("id", "content", "url", "text"):
                continue
            record[key] = value
        lines.append(json.dumps(record, sort_keys=True, ensure_ascii=False) + "\n")
    path.write_text("".join(lines), encoding="utf-8")
    return path


def _translate_candidate_query(
    name: str, query: dict, schema: dict[str, dict[str, str]]
) -> dict:
    """Translate one tracked query into the public claim-query grammar.

    The tracked queries use ``(none)`` as a missing-value sentinel, as the old
    atlas did.  Claim records omit absent attributes, and a positive ``ne``
    against the empty string keeps only records carrying a nonempty text
    value.  The candidate command evaluates the translated query; Python only
    performs this mechanical filter translation.
    """

    def translate_filter(item: dict, current_type: str) -> dict:
        value = item.get("value")
        if value == _MISSING:
            kind = schema.get(current_type, {}).get(item.get("attribute"))
            if (
                item.get("op") == "eq"
                and item.get("negate") is True
                and kind == "text"
            ):
                return {
                    "attribute": item["attribute"],
                    "op": "ne",
                    "value": "",
                    "negate": False,
                }
            raise LlamaError(
                f"query {name}: filter {current_type}.{item.get('attribute')} "
                "with the missing sentinel cannot be expressed"
            )
        return dict(item)

    def translate_where(where: dict, current_type: str) -> dict:
        out = {}
        if "filters" in where:
            out["filters"] = [
                translate_filter(item, current_type)
                for item in where["filters"]
            ]
        if "relations" in where:
            out["relations"] = [
                translate_relation(relation, current_type)
                for relation in where["relations"]
            ]
        return out

    def translate_relation(relation: dict, current_type: str) -> dict:
        out = dict(relation)
        if relation.get("where") is not None:
            out["where"] = translate_where(
                relation["where"], relation["other_type"]
            )
        return out

    target_type = query["target_type"]
    out = {
        "target_type": target_type,
        "aggregate": query.get("aggregate", "none"),
    }
    if "filters" in query:
        out["filters"] = [
            translate_filter(item, target_type) for item in query["filters"]
        ]
    if "relations" in query:
        out["relations"] = [
            translate_relation(relation, target_type)
            for relation in query["relations"]
        ]
    return out


def _candidate_queries(
    command, workdir: Path, docs: list[dict], recipe, loaded_queries: dict
) -> dict:
    """Build the manual through the candidate recipe and ask the 17 queries.

    The findings recipe's own rules read the manual inside the candidate, and
    each tracked query runs through the public ``ask --query`` command at the
    built pin.  Rows and counts are the candidate command's answers; the
    evaluator's ``extract_records`` and ``evaluate_query`` are not consulted.
    """
    translated = _candidate_recipe_from_toml(recipe)
    recipe_path = workdir / "query-records-recipe.json"
    recipe_path.write_text(
        json.dumps(translated, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    source_path = _write_manual_candidate_source(
        docs, workdir / "query-records.jsonl"
    )
    root_path = workdir / "query-records-root"
    _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root_path),
            "build",
            str(recipe_path),
            str(source_path),
        ],
    )
    root = _CandidateRoot(command, root_path, workdir, "query-records")
    schema = {
        decl["name"]: {
            attribute["name"]: attribute["type"]
            for attribute in decl["attributes"]
        }
        for decl in translated["types"]
    }
    query_dir = workdir / "queries"
    query_dir.mkdir(parents=True, exist_ok=True)
    query_rows = {}
    per_query = {}
    for name, query in loaded_queries.items():
        candidate_query = _translate_candidate_query(name, query, schema)
        query_path = query_dir / f"{name}.json"
        query_path.write_text(
            json.dumps(candidate_query, sort_keys=True, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        reply = _run_json(
            command,
            [
                "{binary}",
                "--root",
                str(root_path),
                "ask",
                "--query",
                str(query_path),
                "--at",
                str(root.pin_path),
                "--limit",
                str(root.LIMIT),
            ],
        )
        if reply.get("at") != root.at:
            raise LlamaError(f"candidate query {name} returned a different revision")
        raw_rows = reply.get("rows", [])
        total = int(reply.get("total", 0))
        if not isinstance(raw_rows, list):
            raise LlamaError(f"candidate query {name} rows must be a list")
        if len(raw_rows) != total:
            raise LlamaError(
                f"candidate query {name} page is truncated: "
                f"returned {len(raw_rows)} of {total}"
            )
        rows = []
        for raw in raw_rows:
            if not isinstance(raw, dict):
                raise LlamaError(f"candidate query {name} row is not an object")
            rows.append(
                {
                    "id": raw.get("id"),
                    "target_type": query["target_type"],
                    "attributes": dict(raw.get("attributes", {})),
                    "citations": list(raw.get("citations", [])),
                }
            )
        query_rows[name] = rows
        per_query[name] = total
    return {
        "computed_by": "candidate",
        "count": sum(per_query.values()),
        "per_query": per_query,
        "rows": query_rows,
    }


def _candidate_manual_recipe() -> dict:
    return {
        "corpus": "llama-manual-trace",
        "scope": "Synthetic or checked-in llama.cpp manual and code statements",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {
            "fields": {
                "manual.doc_default": "One",
                "manual.code_reads": "Many",
                "manual.code_default": "One",
            }
        },
        "rules": [
            {
                "field": "manual.doc_default",
                "pattern": "(?m)^`(?P<name>[a-z_][a-z0-9_]*)`:[^\\n]*?Default: `(?P<value>-?[0-9][0-9.]*)`",
                "subject": "${name}",
            },
            {
                "field": "manual.code_reads",
                "pattern": "json_value\\(\\s*\\w+,\\s*\"(?P<name>[a-z_][a-z0-9_]*)\",\\s*(?:\\w+(?:\\.|->))+(?P<value>[a-z_][a-z0-9_]*)\\s*\\)",
                "subject": "${name}",
            },
            {
                "field": "manual.code_reads",
                "pattern": "field_\\w+\\(\\s*\"(?P<name>[a-z_][a-z0-9_]*)\",\\s*(?:\\w+(?:\\.|->))+(?P<value>[a-z_][a-z0-9_]*)\\s*\\)",
                "subject": "${name}",
            },
            {
                "field": "manual.code_default",
                "pattern": "(?m)^[ \\t]*(?:int|int32_t|int64_t|uint32_t|size_t|float|double)\\s+(?P<name>[a-z_][a-z0-9_]*)\\s*=\\s*(?P<value>-?[0-9][0-9.]*(?:e-?[0-9]+)?)f?\\s*;",
                "subject": "${name}",
            },
        ],
    }


def _candidate_discussions_recipe() -> dict:
    return {
        "corpus": "llama-discussions-synthetic",
        "scope": "Synthetic GitHub issues, comments and merged pull requests",
        "custody": "Personal",
        "split_headings": False,
        "ontology": {"fields": {"issue.fixes": "Many"}},
        "rules": [],
    }


def _discussion_documents(discussions: Discussions) -> list[dict]:
    documents = []
    for issue in discussions.issues:
        content = f"{issue['title']}\n\n{issue['body']}".strip()
        documents.append(
            {
                "id": f"issue:{issue['number']}",
                "content": content or f"issue {issue['number']}",
                "url": issue["url"] or f"https://example.invalid/issue/{issue['number']}",
                "kind": "issue",
                "issue_number": str(issue["number"]),
                "author": issue["author"] or "",
                "createdAt": issue["createdAt"],
            }
        )
    for comment in discussions.comments:
        documents.append(
            {
                "id": f"comment:{comment['id']}",
                "content": comment["body"].strip() or f"comment {comment['id']}",
                "url": comment["url"]
                or f"https://example.invalid/comment/{comment['id']}",
                "kind": "comment",
                "issue": str(comment["issue"]),
                "thread": str(comment["issue"]),
                "author": comment["author"] or "",
                "createdAt": comment["createdAt"],
            }
        )
    for change in discussions.changes:
        content = f"{change['title']}\n\n{change['body']}".strip()
        documents.append(
            {
                "id": f"change:{change['number']}",
                "content": content or f"change {change['number']}",
                "url": change["url"]
                or f"https://example.invalid/pull/{change['number']}",
                "kind": "change",
                "change_number": str(change["number"]),
                "author": change["author"] or "",
                "createdAt": change["createdAt"],
                "mergedAt": change["mergedAt"] or "",
                "closes": ",".join(str(item) for item in change["closes"]),
                "files": ",".join(change["files"]),
            }
        )
    documents.sort(key=lambda doc: doc["id"])
    return documents


def _reopen_candidate_rows(
    command,
    root: Path,
    workdir: Path,
    field: str,
    docs_by_id: dict[str, dict],
) -> list[dict]:
    answer = _run_json(
        command, ["{binary}", "--root", str(root), "ask", field]
    )
    rows = []
    for index, row in enumerate(answer.get("answer", {}).get("rows", [])):
        fact = row.get("fact", {})
        cite = row.get("cite", {})
        document = cite.get("document")
        doc = docs_by_id.get(document)
        if doc is None:
            continue
        if field == "manual.doc_default" and doc.get("kind") != "doc":
            continue
        if field == "manual.code_reads" and doc.get("kind") != "code":
            continue
        if field == "manual.code_default" and doc.get("ext") != "h":
            continue
        cite_path = workdir / f"cite-{field.replace('.', '-')}-{index}.json"
        cite_path.write_text(
            json.dumps(cite, sort_keys=True) + "\n", encoding="utf-8"
        )
        passage = _run_json(
            command, ["{binary}", "--root", str(root), "read", str(cite_path)]
        )
        quote = passage.get("quote", "")
        rows.append(
            {
                "subject": fact.get("subject"),
                "value": fact.get("value"),
                "document": document,
                "start": cite.get("start"),
                "end": cite.get("end"),
                "quote": quote,
                "quote_sha256": _sha256_bytes(quote.encode("utf-8")),
                "origin": passage.get("origin"),
            }
        )
    rows.sort(
        key=lambda row: (
            str(row["subject"]),
            str(row["value"]),
            str(row["document"]),
            row["start"] or 0,
        )
    )
    return rows


def _candidate_trace(
    command,
    workdir: Path,
    docs: list[dict],
    discussions: Discussions,
    field_name: str,
) -> dict:
    docs_by_id = {doc["id"]: doc for doc in docs}
    recipe_path = workdir / "candidate-manual-recipe.json"
    recipe_path.write_text(
        json.dumps(_candidate_manual_recipe(), indent=2) + "\n", encoding="utf-8"
    )
    candidate_source = workdir / "candidate-manual.jsonl"
    candidate_source.write_text(
        "".join(
            json.dumps(
                {
                    "id": doc["id"],
                    "content": doc["content"],
                    "url": doc["url"],
                    "kind": doc["kind"],
                    "ext": doc.get("ext", ""),
                    "path": doc.get("path", ""),
                    "revision": doc["revision"],
                },
                ensure_ascii=False,
            )
            + "\n"
            for doc in docs
        ),
        encoding="utf-8",
    )
    root = workdir / "manual-root"
    _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root),
            "build",
            str(recipe_path),
            str(candidate_source),
        ],
    )
    doc_rows = _reopen_candidate_rows(
        command, root, workdir, "manual.doc_default", docs_by_id
    )
    read_rows = _reopen_candidate_rows(
        command, root, workdir, "manual.code_reads", docs_by_id
    )
    default_rows = _reopen_candidate_rows(
        command, root, workdir, "manual.code_default", docs_by_id
    )
    reopened = len(doc_rows) + len(read_rows) + len(default_rows)

    documentation = next(
        (row for row in doc_rows if row["subject"] == field_name), None
    )
    server = next((row for row in read_rows if row["subject"] == field_name), None)
    source_rows = []
    if server is not None:
        source_rows = [
            row for row in default_rows if row["subject"] == server["value"]
        ]
    if documentation is None:
        raise LlamaError(f"{field_name} has no documented default")
    if server is None:
        raise LlamaError(f"{field_name} has no server read")
    if not source_rows:
        raise LlamaError(f"{field_name} member {server['value']} has no code default")
    source = source_rows[0]

    doc_number = _quantity(str(documentation["value"]))
    conflict = False
    for candidate in source_rows:
        code_number = _quantity(str(candidate["value"]))
        if doc_number is not None and code_number is not None:
            if doc_number != code_number:
                conflict = True
        elif str(documentation["value"]) != str(candidate["value"]):
            conflict = True

    change = next(
        (item for item in discussions.changes if item["number"] == 6127), None
    )
    if change is None:
        raise LlamaError("change 6127 is absent from discussions")
    return {
        "field": field_name,
        "documentation": {
            key: documentation[key]
            for key in ("document", "value", "start", "end", "quote", "quote_sha256")
        },
        "server": {
            "document": server["document"],
            "member": server["value"],
            "start": server["start"],
            "end": server["end"],
            "quote": server["quote"],
            "quote_sha256": server["quote_sha256"],
        },
        "source": {
            "document": source["document"],
            "member": source["subject"],
            "value": source["value"],
            "start": source["start"],
            "end": source["end"],
            "quote": source["quote"],
            "quote_sha256": source["quote_sha256"],
        },
        "conflict": conflict,
        "change": {
            "number": change["number"],
            "title": change["title"],
            "title_sha256": _sha256_bytes(change["title"].encode("utf-8")),
            "mergedAt": change["mergedAt"],
            "files": list(change["files"]),
            "closes": list(change["closes"]),
            "url": change["url"],
            "author": change["author"],
        },
        "candidate_commands": {
            "doc_default_rows": len(doc_rows),
            "code_reads_rows": len(read_rows),
            "code_default_rows": len(default_rows),
            "reopened": reopened,
        },
    }


def _discussion_graph_documents(discussions: Discussions) -> list[dict]:
    documents = []
    for issue in discussions.issues:
        metadata = {
            "kind": "issue",
            "issue_number": str(issue["number"]),
            "page_url": issue["url"],
        }
        if issue["author"] is not None:
            metadata["author"] = issue["author"]
        documents.append(
            {
                "id": f"issue:{issue['number']}",
                "url": issue["url"]
                or f"https://example.invalid/issue/{issue['number']}",
                "metadata": metadata,
            }
        )
    for change in discussions.changes:
        metadata = {
            "kind": "change",
            "change_number": str(change["number"]),
            "page_url": change["url"],
            "files_json": json.dumps(change["files"]),
            "closes_json": json.dumps(change["closes"]),
        }
        if change["mergedAt"] is not None:
            metadata["mergedAt"] = change["mergedAt"]
        if change["author"] is not None:
            metadata["author"] = change["author"]
        documents.append(
            {
                "id": f"change:{change['number']}",
                "url": change["url"]
                or f"https://example.invalid/pull/{change['number']}",
                "metadata": metadata,
            }
        )
        for issue_number in change["closes"]:
            documents.append(
                {
                    "id": f"fixes:{change['number']}:{issue_number}",
                    "url": f"https://example.invalid/fixes/{change['number']}/{issue_number}",
                    "metadata": {
                        "kind": "fixes",
                        "change_number": str(change["number"]),
                        "issue_number": str(issue_number),
                    },
                }
            )
        for path in change["files"]:
            documents.append(
                {
                    "id": f"touches:{change['number']}:{path}",
                    "url": f"https://example.invalid/touches/{change['number']}/{path}",
                    "metadata": {
                        "kind": "touches",
                        "change_number": str(change["number"]),
                        "file": path,
                    },
                }
            )
    for issue in discussions.issues:
        if issue["author"]:
            documents.append(
                {
                    "id": f"reported:{issue['number']}",
                    "url": f"https://example.invalid/reported/{issue['number']}",
                    "metadata": {
                        "kind": "reported",
                        "author": issue["author"],
                        "issue_number": str(issue["number"]),
                    },
                }
            )
    documents.sort(key=lambda document: document["id"])
    return documents


def _candidate_shapes(
    root: _CandidateRoot, discussions: Discussions, subjects: dict
) -> dict:
    def ids_for(fields: dict) -> frozenset:
        return root.select(fields)[0]

    def meta_of(doc_id: str) -> dict:
        return root.metadata(doc_id)

    results = {}
    for shape in SHAPES:
        subject = subjects[shape]
        if not isinstance(subject, dict):
            raise LlamaError(f"shape {shape} subject must be an object")
        if shape in ("one_hop", "empty"):
            issue = subject.get("issue")
            if type(issue) is not int:
                raise LlamaError(f"shape {shape} needs an integer issue")
            change_numbers = set()
            for edge_id in ids_for(
                {"kind": "fixes", "issue_number": str(issue)}
            ):
                number = meta_of(edge_id).get("change_number")
                if number is not None:
                    change_numbers.add(number)
            rows = []
            for number in sorted(change_numbers, key=int):
                for change_id in ids_for(
                    {"kind": "change", "change_number": str(number)}
                ):
                    meta = meta_of(change_id)
                    rows.append(
                        {
                            "kind": "change",
                            "number": int(meta.get("change_number", number)),
                            "url": meta.get("page_url"),
                            "mergedAt": meta.get("mergedAt"),
                            "author": meta.get("author"),
                            "files": json.loads(meta.get("files_json", "[]")),
                            "closes": json.loads(meta.get("closes_json", "[]")),
                        }
                    )
            rows.sort(key=lambda row: row["number"])
            subject_out = {"issue": issue}
        elif shape == "by_a_file":
            path = subject.get("file")
            if type(path) is not str or not path:
                raise LlamaError("shape by_a_file needs a file path")
            issue_numbers = set()
            for touch_id in ids_for({"kind": "touches", "file": path}):
                change_number = meta_of(touch_id).get("change_number")
                for fix_id in ids_for(
                    {"kind": "fixes", "change_number": str(change_number)}
                ):
                    number = meta_of(fix_id).get("issue_number")
                    if number is not None:
                        issue_numbers.add(number)
            rows = []
            for number in sorted(issue_numbers, key=int):
                for issue_id in ids_for(
                    {"kind": "issue", "issue_number": str(number)}
                ):
                    meta = meta_of(issue_id)
                    rows.append(
                        {
                            "kind": "issue",
                            "number": int(meta.get("issue_number", number)),
                            "url": meta.get("page_url"),
                            "author": meta.get("author"),
                        }
                    )
            rows.sort(key=lambda row: row["number"])
            subject_out = {"file": path}
        elif shape == "files_of_an_issue":
            issue = subject.get("issue")
            if type(issue) is not int:
                raise LlamaError(
                    "shape files_of_an_issue needs an integer issue"
                )
            change_numbers = set()
            for fix_id in ids_for(
                {"kind": "fixes", "issue_number": str(issue)}
            ):
                number = meta_of(fix_id).get("change_number")
                if number is not None:
                    change_numbers.add(number)
            paths = set()
            for change_number in change_numbers:
                for touch_id in ids_for(
                    {"kind": "touches", "change_number": str(change_number)}
                ):
                    path = meta_of(touch_id).get("file")
                    if path:
                        paths.add(path)
            rows = [{"kind": "file", "path": path} for path in sorted(paths)]
            subject_out = {"issue": issue}
        else:
            person = subject.get("person")
            if type(person) is not str or not person:
                raise LlamaError("shape openers needs a person login")
            issue_numbers = set()
            for reported_id in ids_for(
                {"kind": "reported", "author": person}
            ):
                number = meta_of(reported_id).get("issue_number")
                if number is not None:
                    issue_numbers.add(number)
            logins = set()
            for issue_number in issue_numbers:
                for fix_id in ids_for(
                    {"kind": "fixes", "issue_number": str(issue_number)}
                ):
                    change_number = meta_of(fix_id).get("change_number")
                    for change_id in ids_for(
                        {"kind": "change", "change_number": str(change_number)}
                    ):
                        login = meta_of(change_id).get("author")
                        if login:
                            logins.add(login)
            rows = [
                {"kind": "person", "login": login} for login in sorted(logins)
            ]
            subject_out = {"person": person}
        results[shape] = {
            "shape": shape,
            "subject": subject_out,
            "rows": rows,
            "count": len(rows),
            "status": "Stated" if rows else "NotSearched",
            "computed_by": "candidate",
            "coverage": {
                "reader": None,
                "scope": "GitHub's own issue, change, author and file fields",
                "examined": [],
                "missing": list(discussions.document_ids),
            },
        }
    return results


def _candidate_discussions(
    command,
    workdir: Path,
    discussions: Discussions,
    subjects: dict,
) -> dict:
    source = workdir / "discussions.jsonl"
    source.write_text(
        "".join(
            json.dumps(doc, sort_keys=True) + "\n"
            for doc in _discussion_documents(discussions)
        ),
        encoding="utf-8",
    )
    recipe_path = workdir / "candidate-discussions-recipe.json"
    recipe_path.write_text(
        json.dumps(_candidate_discussions_recipe(), indent=2) + "\n",
        encoding="utf-8",
    )
    root = workdir / "discussions-root"
    _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root),
            "build",
            str(recipe_path),
            str(source),
        ],
    )
    answer = _run_json(
        command,
        ["{binary}", "--root", str(root), "ask", "issue.fixes"],
    )
    answer_body = answer.get("answer", {})
    coverage = answer_body.get("coverage", {})
    field_only_coverage = {
        "field": "issue.fixes",
        "status": answer_body.get("status"),
        "reader": coverage.get("reader"),
        "examined": len(coverage.get("examined", [])),
        "missing": len(coverage.get("missing", [])),
    }
    selected = _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root),
            "select",
            "--field",
            "kind=change",
            "--field",
            "change_number=6127",
            "--limit",
            "10",
        ],
    )
    ids = selected.get("ids", [])
    selected_total = int(selected.get("total", 0))
    if len(ids) != selected_total:
        raise LlamaError(
            "candidate select page is truncated: "
            f"returned {len(ids)} of {selected_total} for change 6127"
        )
    if "change:6127" not in ids:
        raise LlamaError("change 6127 is absent from discussions")
    grouping = _run_json(
        command,
        [
            "{binary}",
            "--root",
            str(root),
            "groups",
            "--by",
            "kind",
            "--limit",
            "10",
        ],
    )
    grouping_counts = grouping.get("counts", [])
    grouping_total = int(grouping.get("total_groups", 0))
    if len(grouping_counts) != grouping_total:
        raise LlamaError(
            "candidate groups page is truncated: "
            f"returned {len(grouping_counts)} of {grouping_total} for by kind"
        )
    graph_root = _build_candidate_root(
        command,
        workdir,
        "discussions-graph",
        _discussion_graph_documents(discussions),
    )
    shapes = _candidate_shapes(graph_root, discussions, subjects)
    return {
        "field_only_coverage": field_only_coverage,
        "selected_change_6127": {
            "at": selected.get("at"),
            "total": selected.get("total"),
            "ids": list(ids),
        },
        "kind_groups": {
            "matched": grouping.get("matched"),
            "missing": grouping.get("missing"),
            "total_groups": grouping.get("total_groups"),
            "counts": [list(pair) for pair in grouping.get("counts", [])],
        },
        "shapes": shapes,
    }


def _derive_subjects(discussions: Discussions) -> dict:
    issues, changes, fixes, touches, authored, reported = _discussion_maps(discussions)
    fixed_issues = sorted(number for number in issues if fixes.get(number))
    empty_issues = sorted(number for number in issues if not fixes.get(number))
    if not fixed_issues:
        raise LlamaError("cannot derive one_hop subject: no fixed issue")
    one_issue = fixed_issues[0]
    if not empty_issues:
        raise LlamaError("cannot derive empty subject: no unfixed issue")
    empty_issue = empty_issues[0]
    file_subject = None
    for change_number in sorted(
        number for number in changes if changes[number]["closes"] and changes[number]["files"]
    ):
        file_subject = changes[change_number]["files"][0]
        break
    if file_subject is None:
        raise LlamaError("cannot derive by_a_file subject: no change touches a file")
    person_subject = None
    for issue_number in fixed_issues:
        author = issues[issue_number]["author"]
        if author:
            person_subject = author
            break
    if person_subject is None:
        raise LlamaError("cannot derive openers subject: no fixed issue has an author")
    return {
        "one_hop": {"issue": one_issue},
        "empty": {"issue": empty_issue},
        "by_a_file": {"file": file_subject},
        "files_of_an_issue": {"issue": one_issue},
        "openers": {"person": person_subject},
    }


def load_mismatch_audit(path, queries: dict, candidates: dict) -> dict:
    """Load an explicit audited mismatch list and match it to candidate rows.

    The file is a JSON object ``{"audited": [{"query": name, "attributes":
    {...}}, ...]}``.  Every entry must name a supplied query and match at
    least one candidate row for that query; the count is reported separately
    from the candidate count and is never inferred from it.
    """
    value = _read_json(Path(path), "mismatch audit")
    if not isinstance(value, dict):
        raise LlamaError("mismatch audit must be an object")
    audited = value.get("audited")
    if not isinstance(audited, list) or not audited:
        raise LlamaError("mismatch audit must contain a nonempty audited list")
    entries = []
    seen = set()
    for position, item in enumerate(audited, 1):
        if not isinstance(item, dict):
            raise LlamaError(f"mismatch audit entry {position} is not an object")
        query = item.get("query")
        attributes = item.get("attributes")
        if type(query) is not str or query not in queries:
            raise LlamaError(f"mismatch audit entry {position} names an unknown query")
        if not isinstance(attributes, dict) or not attributes:
            raise LlamaError(
                f"mismatch audit entry {position} must name attributes"
            )
        rows = candidates.get(query, [])
        matched = False
        for row in rows:
            row_attributes = row.get("attributes", {})
            if all(
                key in row_attributes and str(row_attributes[key]) == str(expected)
                for key, expected in attributes.items()
            ):
                matched = True
                break
        if not matched:
            raise LlamaError(
                f"mismatch audit entry {position} does not match a candidate row"
            )
        marker = (
            query,
            json.dumps(attributes, sort_keys=True, ensure_ascii=False),
        )
        if marker in seen:
            raise LlamaError(f"mismatch audit entry {position} is repeated")
        seen.add(marker)
        entries.append({"query": query, "attributes": dict(attributes)})
    return {
        "status": "audited",
        "claimed": True,
        "count": len(entries),
        "mismatches": entries,
    }


def measure(
    binary,
    *,
    manual,
    discussions,
    recipe,
    queries,
    workdir,
    sealed_audit=None,
    mismatch_audit=None,
    shape_subjects=None,
    command=None,
) -> dict:
    """Run one local llama.cpp measurement with explicit input paths.

    ``binary`` is the rewrite ``ceek`` executable.  ``manual`` is a prepared
    ``manual.jsonl`` at the pinned revision, ``discussions`` saved GraphQL
    pages or one normalized JSON file, ``recipe`` the findings recipe TOML,
    and ``queries`` a query directory or combined JSON file.  ``workdir`` is a
    fresh or existing private scratch directory.  ``command`` optionally wraps
    a subprocess call (trials.py supplies its context command); it receives
    ``(argv, check=...)`` and returns an object with ``stdout``/``returncode``.

    The returned mapping contains the full evidence, including source quotes
    and PR titles.  Use ``run(ctx)`` (or ``_summary_from_result``) to redact
    raw text for a trial summary.
    """
    docs = load_manual(manual)
    revision = docs[0]["revision"]
    if revision != PINNED_REVISION:
        raise LlamaError(
            f"manual revision is not the pinned revision {PINNED_REVISION}"
        )
    disc = load_discussions(discussions)
    loaded_queries = load_queries(queries)
    workdir = Path(workdir)
    workdir.mkdir(parents=True, exist_ok=True)

    if command is not None:
        def wrapped(argv, check=True):
            if argv and argv[0] == "{binary}":
                argv = [str(binary), *argv[1:]]
            return command(argv, check=check)
    else:
        def wrapped(argv, check=True):
            if argv and argv[0] == "{binary}":
                argv = [str(binary), *argv[1:]]
            return _run(None, [str(arg) for arg in argv], check=check)

    trace = _candidate_trace(wrapped, workdir, docs, disc, "repeat_penalty")
    candidates = _candidate_queries(
        wrapped, workdir, docs, recipe, loaded_queries
    )
    query_rows = candidates["rows"]
    per_query = candidates["per_query"]
    candidate_total = candidates["count"]
    if mismatch_audit is not None:
        audited_mismatches = load_mismatch_audit(
            mismatch_audit, loaded_queries, query_rows
        )
    else:
        audited_mismatches = {
            "status": "absent",
            "claimed": False,
            "count": None,
            "reason": "mismatch audit not supplied",
        }

    subjects = (
        dict(shape_subjects)
        if shape_subjects is not None
        else _derive_subjects(disc)
    )
    if set(subjects) != set(SHAPES):
        raise LlamaError("shape subjects must name exactly the five query shapes")
    discussions_candidate = _candidate_discussions(
        wrapped, workdir, disc, subjects
    )
    shapes = discussions_candidate["shapes"]
    quote_fields = 0
    for result in shapes.values():
        for key in ("quote", "citation"):
            if key in result:
                quote_fields += 1
        for row in result["rows"]:
            quote_fields += len(_RELATION_FORBIDDEN_KEYS & set(row))

    if sealed_audit is not None:
        full_history = full_history_claim(sealed_audit)
    else:
        full_history = {
            "status": "absent",
            "claimed": False,
            "reason": "sealed audit not supplied",
        }

    return {
        "revision": revision,
        "manual": {
            "documents": len(docs),
            "repeat_penalty": trace,
            "queries": {
                "count": len(loaded_queries),
                "names": sorted(loaded_queries),
            },
            "candidates": {
                "computed_by": candidates["computed_by"],
                "count": candidate_total,
                "per_query": per_query,
                "rows": query_rows,
            },
            "audited_mismatches": audited_mismatches,
            "candidate_commands": trace["candidate_commands"],
        },
        "discussions": {
            "documents": {
                "issue": len(disc.issues),
                "comment": len(disc.comments),
                "change": len(disc.changes),
                "total": len(disc.document_ids),
            },
            "change_6127": next(
                (
                    {
                        "number": change["number"],
                        "title": change["title"],
                        "title_sha256": _sha256_bytes(
                            change["title"].encode("utf-8")
                        ),
                        "mergedAt": change["mergedAt"],
                        "files": list(change["files"]),
                        "closes": list(change["closes"]),
                        "url": change["url"],
                        "author": change["author"],
                    }
                    for change in disc.changes
                    if change["number"] == 6127
                ),
                None,
            ),
            "field_only_coverage": discussions_candidate["field_only_coverage"],
            "selected_change_6127": discussions_candidate["selected_change_6127"],
            "kind_groups": discussions_candidate["kind_groups"],
            "shapes": shapes,
            "field_only_quote_fields": quote_fields,
        },
        "full_history": full_history,
    }


def _compact_quote_node(node: dict) -> dict:
    return {
        "document": node["document"],
        "value": node["value"],
        "start": node["start"],
        "end": node["end"],
        "quote_sha256": node["quote_sha256"],
    }


def _compact_change(change: dict) -> dict:
    return {
        "number": change["number"],
        "title_sha256": change["title_sha256"],
        "mergedAt": change["mergedAt"],
        "files": list(change["files"]),
        "closes": list(change["closes"]),
        "url": change["url"],
        "author": change["author"],
    }


def _compact_shape(result: dict) -> dict:
    coverage = result["coverage"]
    return {
        "shape": result["shape"],
        "subject": result["subject"],
        "rows": [dict(row) for row in result["rows"]],
        "count": result["count"],
        "status": result["status"],
        "computed_by": result["computed_by"],
        "coverage": {
            "reader": coverage["reader"],
            "scope": coverage["scope"],
            "examined": len(coverage["examined"]),
            "missing": len(coverage["missing"]),
        },
    }


def _summary_from_result(result: dict) -> dict:
    trace = result["manual"]["repeat_penalty"]
    manual = result["manual"]
    discussions = result["discussions"]
    full_history = result["full_history"]
    if full_history.get("status") == "sealed":
        compact_history = {
            "status": "sealed",
            "claimed": True,
            "documents": full_history["documents"],
            "exact": full_history["exact"],
            "total": full_history["total"],
            "digests": dict(full_history["digests"]),
        }
    else:
        compact_history = {
            "status": full_history.get("status", "absent"),
            "claimed": False,
            "reason": full_history.get("reason", "sealed audit not supplied"),
        }
    return {
        "revision": result["revision"],
        "manual": {
            "documents": manual["documents"],
            "repeat_penalty": {
                "field": trace["field"],
                "documentation": _compact_quote_node(trace["documentation"]),
                "server": {
                    "document": trace["server"]["document"],
                    "member": trace["server"]["member"],
                    "start": trace["server"]["start"],
                    "end": trace["server"]["end"],
                    "quote_sha256": trace["server"]["quote_sha256"],
                },
                "source": {
                    "document": trace["source"]["document"],
                    "member": trace["source"]["member"],
                    "value": trace["source"]["value"],
                    "start": trace["source"]["start"],
                    "end": trace["source"]["end"],
                    "quote_sha256": trace["source"]["quote_sha256"],
                },
                "conflict": trace["conflict"],
                "change": _compact_change(trace["change"]),
            },
            "queries": {
                "count": manual["queries"]["count"],
                "names": list(manual["queries"]["names"]),
            },
            "candidates": {
                "computed_by": manual["candidates"]["computed_by"],
                "count": manual["candidates"]["count"],
                "per_query": dict(manual["candidates"]["per_query"]),
            },
            "audited_mismatches": {
                **manual["audited_mismatches"],
                **(
                    {
                        "mismatches": [
                            dict(item)
                            for item in manual["audited_mismatches"]["mismatches"]
                        ]
                    }
                    if manual["audited_mismatches"].get("status") == "audited"
                    else {}
                ),
            },
            "candidate_commands": dict(manual["candidate_commands"]),
        },
        "discussions": {
            "documents": dict(discussions["documents"]),
            "change_6127": _compact_change(discussions["change_6127"])
            if discussions["change_6127"]
            else None,
            "field_only_coverage": dict(discussions["field_only_coverage"]),
            "selected_change_6127": dict(discussions["selected_change_6127"]),
            "kind_groups": dict(discussions["kind_groups"]),
            "shapes": {
                shape: _compact_shape(result)
                for shape, result in discussions["shapes"].items()
            },
            "field_only_quote_fields": discussions["field_only_quote_fields"],
        },
        "full_history": compact_history,
    }


# ---------------------------------------------------------------------------
# trials.py scenario and runnable case builder
# ---------------------------------------------------------------------------


def run(ctx) -> dict:
    """trials.py scenario entry point.

    Required assets are ``manual``, ``discussions``, ``recipe`` and
    ``queries``; optional assets are ``subjects`` and ``sealed_audit``.  The
    full result (including quotes and titles) is written privately to
    ``raw/trace.json``.  The returned summary carries no raw document text.
    """
    assets = ctx.assets
    required = ("manual", "discussions", "recipe", "queries")
    for name in required:
        if name not in assets:
            raise LlamaError(f"missing asset: {name}")
    subjects = None
    if "subjects" in assets:
        subjects = _read_json(assets["subjects"], "subjects")
        if not isinstance(subjects, dict):
            raise LlamaError("subjects asset must be an object")
    sealed = assets.get("sealed_audit")
    mismatch_audit = assets.get("mismatch_audit")

    def command(argv, check=True):
        return ctx.command([str(arg) for arg in argv], check=check)

    with tempfile.TemporaryDirectory(prefix="llama-", dir=ctx.output_dir) as work:
        result = measure(
            ctx.candidate.binary,
            manual=assets["manual"],
            discussions=assets["discussions"],
            recipe=assets["recipe"],
            queries=assets["queries"],
            workdir=Path(work),
            sealed_audit=sealed,
            mismatch_audit=mismatch_audit,
            shape_subjects=subjects,
            command=command,
        )
    ctx.write_raw(
        "trace.json",
        json.dumps(result, sort_keys=True, indent=2, ensure_ascii=False) + "\n",
    )
    return _summary_from_result(result)


def _combine_queries(path: Path, target: Path) -> Path:
    queries = load_queries(path)
    target.write_text(
        json.dumps(queries, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    return target


def _combine_discussions(path: Path, target: Path) -> Path:
    disc = load_discussions(path)
    payload = {
        "issues": [
            {
                "number": issue["number"],
                "title": issue["title"],
                "body": issue["body"],
                "url": issue["url"],
                "state": issue["state"],
                "createdAt": issue["createdAt"],
                "closedAt": issue["closedAt"],
                "author": {"login": issue["author"]} if issue["author"] else None,
                "labels": [{"name": label} for label in issue["labels"]],
                "comments": [
                    {
                        "id": comment["id"],
                        "url": comment["url"],
                        "body": comment["body"],
                        "createdAt": comment["createdAt"],
                        "author": {"login": comment["author"]}
                        if comment["author"]
                        else None,
                    }
                    for comment in issue["comments"]
                ],
            }
            for issue in disc.issues
        ],
        "changes": [
            {
                "number": change["number"],
                "title": change["title"],
                "body": change["body"],
                "url": change["url"],
                "createdAt": change["createdAt"],
                "mergedAt": change["mergedAt"],
                "baseRefName": change["baseRefName"],
                "author": {"login": change["author"]} if change["author"] else None,
                "mergeCommit": {"oid": change["mergeCommit"]},
                "closingIssuesReferences": {
                    "nodes": [{"number": number} for number in change["closes"]]
                },
                "files": {
                    "nodes": [{"path": path} for path in change["files"]]
                },
            }
            for change in disc.changes
        ],
    }
    target.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    return target


def write_case(
    directory,
    *,
    candidate_binary,
    candidate_revision,
    manual,
    discussions,
    recipe,
    queries,
    subjects=None,
    sealed_audit=None,
    mismatch_audit=None,
    ceilings=None,
    grant_id="llama-case",
    private_sentinels=(),
) -> dict:
    """Write candidate/case/assets/grant files for a runnable trials.py case.

    All input paths are explicit.  ``queries`` may be the tracked query
    directory or a combined JSON file; a directory is combined into the case
    directory as ``queries.json``.  ``discussions`` may likewise be a directory
    of saved pages or one normalized JSON file; a directory is combined into
    ``discussions.json``.  The returned mapping names the four files plus the
    case directory.
    """
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    binary = Path(candidate_binary)
    if not binary.is_file():
        raise LlamaError("candidate binary is missing")
    if type(candidate_revision) is not str or not _REVISION.fullmatch(
        candidate_revision
    ):
        raise LlamaError("candidate revision must be 40 lowercase hexadecimal digits")

    manual_path = Path(manual).resolve()
    discussions_path = Path(discussions).resolve()
    recipe_path = Path(recipe).resolve()
    if not manual_path.is_file():
        raise LlamaError("missing manual input")
    if not recipe_path.is_file():
        raise LlamaError("missing recipe input")
    if discussions_path.is_dir():
        discussions_path = _combine_discussions(
            discussions_path, directory / "discussions.json"
        ).resolve()
    elif not discussions_path.is_file():
        raise LlamaError("missing discussions input")
    queries_source = Path(queries).resolve()
    if queries_source.is_dir():
        queries_path = _combine_queries(
            queries_source, directory / "queries.json"
        ).resolve()
    elif queries_source.is_file():
        queries_path = queries_source
    else:
        raise LlamaError("missing queries input")

    assets = [
        ("manual", manual_path),
        ("discussions", discussions_path),
        ("recipe", recipe_path),
        ("queries", queries_path),
    ]
    if subjects is not None:
        subjects_path = Path(subjects).resolve()
        if not subjects_path.is_file():
            raise LlamaError("missing subjects input")
        if not isinstance(_read_json(subjects_path, "subjects"), dict):
            raise LlamaError("subjects input must be an object")
        assets.append(("subjects", subjects_path))
    if sealed_audit is not None:
        audit_path = Path(sealed_audit).resolve()
        if not audit_path.is_file():
            raise LlamaError("missing sealed audit input")
        assets.append(("sealed_audit", audit_path))
    if mismatch_audit is not None:
        mismatch_path = Path(mismatch_audit).resolve()
        if not mismatch_path.is_file():
            raise LlamaError("missing mismatch audit input")
        assets.append(("mismatch_audit", mismatch_path))

    assets_payload = {
        "case": "llama",
        "assets": [
            {
                "name": name,
                "path": str(path),
                "sha256": _sha256_file(path),
            }
            for name, path in assets
        ],
    }
    assets_file = directory / "assets.json"
    assets_file.write_text(
        json.dumps(assets_payload, indent=2) + "\n", encoding="utf-8"
    )

    case_payload = {
        "case": "llama",
        "scope": "Offline llama.cpp manual, issue and file relation records",
        "expected": [
            "Trace the documented repeat_penalty default through the server member to the code default and change 6127.",
            "Measure the supplied typed queries, candidates and any audited mismatches separately.",
            "Answer all five field-only relation shapes without inventing quotations.",
            "Report absent reader coverage and refuse a full-history claim without a sealed audit.",
        ],
        "rejected": [
            "A field-only relation invents no quote.",
            "An empty answer with no reader is not searched.",
            "A full-history claim without a sealed audit is refused.",
        ],
        "scenario": str(Path(__file__).resolve()),
    }
    case_file = directory / "case.json"
    case_file.write_text(json.dumps(case_payload, indent=2) + "\n", encoding="utf-8")

    candidate_payload = {
        "name": "ceek-rewrite",
        "revision": candidate_revision,
        "binary": str(binary.resolve()),
        "binary_sha256": _sha256_file(binary),
    }
    candidate_file = directory / "candidate.json"
    candidate_file.write_text(
        json.dumps(candidate_payload, indent=2) + "\n", encoding="utf-8"
    )

    ceiling_values = dict(_DEFAULT_CEILINGS)
    if ceilings is not None:
        ceiling_values = dict(ceilings)
    if isinstance(private_sentinels, str):
        private_sentinels = [private_sentinels]
    grant_payload = {
        "grant": grant_id,
        "case": "llama",
        "revision": candidate_revision,
        "binary_sha256": candidate_payload["binary_sha256"],
        "case_sha256": _sha256_file(case_file),
        "assets_sha256": _sha256_file(assets_file),
        "scenario_sha256": _sha256_file(Path(__file__).resolve()),
        "ceilings": ceiling_values,
        "private_sentinels": list(private_sentinels),
    }
    grant_file = directory / "grant.json"
    grant_file.write_text(
        json.dumps(grant_payload, indent=2) + "\n", encoding="utf-8"
    )
    return {
        "directory": directory,
        "candidate": candidate_file,
        "case": case_file,
        "assets": assets_file,
        "grant": grant_file,
    }


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _parse_ceilings(values) -> dict:
    ceilings = {}
    for text in values:
        if "=" not in text:
            raise LlamaError("ceiling must be KEY=VALUE")
        key, raw = text.split("=", 1)
        if key in ceilings:
            raise LlamaError(f"duplicate ceiling {key}")
        try:
            ceilings[key] = int(raw) if re.fullmatch(r"[+-]?[0-9]+", raw) else float(raw)
        except ValueError:
            raise LlamaError(f"ceiling {key} must be a number") from None
    return ceilings


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    case_parser = sub.add_parser("case", help="write runnable trials.py case files")
    case_parser.add_argument("--directory", required=True)
    case_parser.add_argument("--candidate-binary", required=True)
    case_parser.add_argument("--candidate-revision", required=True)
    case_parser.add_argument("--manual", required=True)
    case_parser.add_argument("--discussions", required=True)
    case_parser.add_argument("--recipe", required=True)
    case_parser.add_argument("--queries", required=True)
    case_parser.add_argument("--subjects")
    case_parser.add_argument("--sealed-audit")
    case_parser.add_argument("--mismatch-audit")
    case_parser.add_argument("--grant-id", default="llama-case")
    case_parser.add_argument("--ceiling", action="append", default=[])
    case_parser.add_argument("--private-sentinel", action="append", default=[])

    measure_parser = sub.add_parser("measure", help="run one local measurement")
    measure_parser.add_argument("--binary", required=True)
    measure_parser.add_argument("--manual", required=True)
    measure_parser.add_argument("--discussions", required=True)
    measure_parser.add_argument("--recipe", required=True)
    measure_parser.add_argument("--queries", required=True)
    measure_parser.add_argument("--workdir", required=True)
    measure_parser.add_argument("--subjects")
    measure_parser.add_argument("--sealed-audit")
    measure_parser.add_argument("--mismatch-audit")
    measure_parser.add_argument("--output")

    args = parser.parse_args(argv)
    try:
        if args.command == "case":
            ceilings = _parse_ceilings(args.ceiling) if args.ceiling else None
            paths = write_case(
                args.directory,
                candidate_binary=args.candidate_binary,
                candidate_revision=args.candidate_revision,
                manual=args.manual,
                discussions=args.discussions,
                recipe=args.recipe,
                queries=args.queries,
                subjects=args.subjects,
                sealed_audit=args.sealed_audit,
                mismatch_audit=args.mismatch_audit,
                ceilings=ceilings,
                grant_id=args.grant_id,
                private_sentinels=args.private_sentinel,
            )
            print(
                json.dumps(
                    {key: str(value) for key, value in paths.items()},
                    sort_keys=True,
                    indent=2,
                )
            )
            return 0
        subjects = None
        if args.subjects:
            subjects = _read_json(Path(args.subjects), "subjects")
        result = measure(
            args.binary,
            manual=args.manual,
            discussions=args.discussions,
            recipe=args.recipe,
            queries=args.queries,
            workdir=args.workdir,
            sealed_audit=args.sealed_audit,
            mismatch_audit=args.mismatch_audit,
            shape_subjects=subjects,
        )
        text = json.dumps(result, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
        if args.output:
            Path(args.output).write_text(text, encoding="utf-8")
        else:
            sys.stdout.write(text)
    except LlamaError as error:
        print(f"llama: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
