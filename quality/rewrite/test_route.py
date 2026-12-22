import unittest
from pathlib import Path

from route import validate

ROOT = Path(__file__).resolve().parents[2]
QUEUE = (ROOT / "ralph/next/ceek-breadth/STATE.md").read_text()


class RouteTests(unittest.TestCase):
    def test_reaches_all_17_from_one_graph(self):
        graph = validate(QUEUE)
        self.assertEqual(set(graph), graph["REVIEW-close"] | {"REVIEW-close"})

    def test_catches_broken_dependencies_before_dispatch(self):
        for old, new in [
            ("depends [REVIEW-pin] — needs [macos]", "depends [] — needs [macos]"),
            (
                "depends [REVIEW-audit-integrity, REVIEW-control, REVIEW-holdout]",
                "depends [REVIEW-audit-clients, REVIEW-control, REVIEW-holdout]",
            ),
            ("needs [fedora]", "needs [macos]"),
            ("depends [REVIEW-pin, HUMAN-web]", "depends [REVIEW-pin]"),
            ("quality/rewrite/proofs/drb2.toml", "quality/rewrite/proofs/drb1.toml"),
            ("depends [REVIEW-audit-state]", "depends [REVIEW-close]"),
            ("ceek-records/src/identity.rs,", "ceek-research/src/gaps.rs,"),
        ]:
            with self.subTest(old=old):
                self.assertIn(old, QUEUE)
                with self.assertRaises(ValueError):
                    validate(QUEUE.replace(old, new, 1))
