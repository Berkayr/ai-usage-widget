import json
import subprocess
import sys
import unittest
from unittest import mock

from quotacore.providers import codex

SERVER = """
import json, sys
for line in sys.stdin:
    if json.loads(line).get("id") == 3:
        break
for message in json.loads(sys.argv[1]):
    print(json.dumps(message), flush=True)
"""
LIMITS = {"id": 2, "result": {"rateLimits": {"primary": {"usedPercent": 5}}}}
USAGE = {"id": 3, "result": {"summary": {}}}


class ExchangeOrder(unittest.TestCase):
    def exchange(self, *messages):
        with mock.patch.object(codex, "_executable", return_value="codex"), \
             mock.patch.object(codex, "_command", return_value=[sys.executable, "-c", SERVER, json.dumps(messages)]):
            return codex._exchange(timeout=10)

    def test_usage_before_limits(self):
        self.assertEqual(self.exchange(USAGE, LIMITS), (LIMITS["result"], USAGE["result"]))

    def test_limits_before_usage(self):
        self.assertEqual(self.exchange(LIMITS, USAGE), (LIMITS["result"], USAGE["result"]))

    def test_server_exits_without_limits(self):
        with self.assertRaises(RuntimeError):
            self.exchange(USAGE)

    def test_server_exits_without_usage(self):
        self.assertEqual(self.exchange(LIMITS), (LIMITS["result"], None))

    def test_first_usage_result_is_retained(self):
        later = {"id": 3, "result": {"summary": {"lifetimeTokens": 10}}}
        self.assertEqual(self.exchange(USAGE, later, LIMITS), (LIMITS["result"], USAGE["result"]))

    def test_usage_wait_shares_exchange_deadline_and_reaps_child(self):
        server = """
import json, sys, time
for line in sys.stdin:
    if json.loads(line).get("id") == 3:
        break
print(sys.argv[1], flush=True)
time.sleep(2)
print(sys.argv[2], flush=True)
"""
        children = []
        popen = subprocess.Popen

        def start(*args, **kwargs):
            child = popen(*args, **kwargs)
            children.append(child)
            return child

        with mock.patch.object(codex, "_executable", return_value="codex"), \
             mock.patch.object(codex, "_command", return_value=[
                 sys.executable, "-c", server, json.dumps(LIMITS), json.dumps(USAGE)]), \
             mock.patch.object(codex.subprocess, "Popen", side_effect=start):
            self.assertEqual(codex._exchange(timeout=1), (LIMITS["result"], None))
        self.assertIsNotNone(children[0].poll())
        self.assertTrue(children[0].stdout.closed)

    def test_exchange_output_budget_includes_other_messages(self):
        notice = {"method": "fixture", "params": "example" * 30}
        with mock.patch.object(codex, "_MAX_EXCHANGE_BYTES", 256, create=True):
            with self.assertRaises(RuntimeError):
                self.exchange(notice, LIMITS)


if __name__ == "__main__":
    unittest.main()
