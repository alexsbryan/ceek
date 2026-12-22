import unittest
from unittest.mock import patch

from qwen4_smoke import MODEL, chat


class ResidentJudgeTests(unittest.TestCase):
    def probe(self, *, alias=MODEL, sleeping=False, free=2, reply=MODEL):
        props = {"model_alias": alias, "is_sleeping": sleeping, "total_slots": 4}
        slots = [{"is_processing": i >= free} for i in range(4)]
        answer = {
            "model": reply,
            "choices": [{"finish_reason": "stop", "message": {"content": "ok"}}],
        }
        calls = []

        def request(path, body=None):
            if body is not None:
                calls.append(body)
            return {"/props": props, "/slots": slots, "/v1/chat/completions": answer}[
                path
            ]

        with patch("qwen4_smoke.request", request):
            if alias != MODEL or sleeping or free < 2 or reply != MODEL:
                with self.assertRaises(RuntimeError):
                    chat("synthetic")
            else:
                self.assertEqual(chat("synthetic"), "ok")
        return calls

    def test_never_wake_switch_or_take_last_slot(self):
        self.assertEqual(self.probe(alias="another"), [])
        self.assertEqual(self.probe(sleeping=True), [])
        self.assertEqual(self.probe(free=1), [])

    def test_only_qwen4_and_no_fallback(self):
        self.assertEqual([p["model"] for p in self.probe()], [MODEL])
        self.assertEqual(len(self.probe(reply="another")), 1)
