import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch


from landing import ahead, handoff, main


class LandingTests(unittest.TestCase):
    def setUp(self):
        self.rows = [dict(row=key, state="leased", age_s=30) for key in ("alpha", "beta", "gamma")]

    def test_one_turn_at_a_time_across_hosts(self):
        for key in ("alpha", "beta", "gamma"):
            self.assertEqual(
                [
                    r["row"]
                    for r in self.rows
                    if r["state"] == "leased" and not ahead(self.rows, r["row"])
                ],
                [key],
            )
            next(r for r in self.rows if r["row"] == key)["state"] = "landed"

    def test_no_wait_for_stale_missing_or_inactive_leases(self):
        for state in ("landed", "pending", "ready", "held", "parked"):
            self.rows[0]["state"] = state
            self.assertEqual(ahead(self.rows, "beta"), [])
        self.rows[0].update(state="leased", age_s=601)
        self.assertEqual(ahead(self.rows, "beta"), [])
        self.assertEqual(ahead(self.rows, "unlisted"), [])

    def test_wait_ends_on_publication_or_deadline(self):
        remaining = [70]

        def pause(seconds):
            remaining[0] -= seconds

        for release in (True, False):
            remaining[0] = 70
            self.rows[0]["state"] = "leased"

            def status():
                if release and remaining[0] < 70:
                    self.rows[0]["state"] = "landed"
                return self.rows

            handoff("beta", status, 0, now=lambda: -remaining[0], pause=pause)
            self.assertEqual(remaining[0], 40 if release else 0)

    def test_only_a_successful_done_waits_and_no_result_changes(self):
        with tempfile.TemporaryDirectory() as base:
            result = Path(base) / "gamma/control/result"
            result.parent.mkdir(parents=True)
            with patch.dict(os.environ, EUTROPIA_RESULT=str(result)):
                for content, code in [("done", 0), ("continue", 0), ("done", 1), ("", 0)]:
                    result.write_text(content)
                    with patch("landing.handoff") as wait:
                        self.assertEqual(
                            main("unused", [sys.executable, "-c", f"raise SystemExit({code})"]), code
                        )
                        self.assertEqual(result.read_text(), content)
                        if content == "done" and code == 0:
                            self.assertEqual(wait.call_args.args[0], "gamma")
                        else:
                            wait.assert_not_called()

    def test_status_failure_falls_back_to_eutropia(self):
        with tempfile.TemporaryDirectory() as base:
            result = Path(base) / "result"
            result.write_text("done")
            with patch.dict(os.environ, EUTROPIA_RESULT=str(result)):
                self.assertEqual(main(str(Path(base) / "missing"), [sys.executable, "-c", "pass"]), 0)

    def test_terminated_harness_waits_only_for_a_recorded_done(self):
        with tempfile.TemporaryDirectory() as base:
            result = Path(base) / "sessions/control/result"
            result.parent.mkdir(parents=True)
            with patch.dict(os.environ, EUTROPIA_RESULT=str(result)):
                for content in (None, "continue", "done"):
                    if content:
                        result.write_text(content)
                    with patch("landing.handoff") as wait:
                        code = main("unused", [sys.executable, "-c", "raise SystemExit(143)"])
                        self.assertEqual(code, 143)
                        self.assertEqual(wait.called, content == "done")
