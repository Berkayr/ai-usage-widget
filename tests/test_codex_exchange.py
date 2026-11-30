import io
import json
import os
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

    def test_server_requests_do_not_consume_client_response_ids(self):
        request = {"id": 2, "method": "fixture/request", "params": {}}
        self.assertEqual(self.exchange(request, LIMITS, USAGE), (LIMITS["result"], USAGE["result"]))

    def test_non_object_results_do_not_consume_response_ids(self):
        invalid = ({"id": 2, "result": None}, {"id": 2, "result": []},
                   {"id": 3, "result": "invalid"})
        self.assertEqual(self.exchange(*invalid, USAGE, LIMITS), (LIMITS["result"], USAGE["result"]))

    def test_unpaired_surrogate_does_not_consume_response_id(self):
        invalid = {"id": 2, "result": {"rateLimits": {"planType": "\ud800"}}}
        self.assertEqual(self.exchange(invalid, LIMITS, USAGE), (LIMITS["result"], USAGE["result"]))

    def test_invalid_utf8_does_not_consume_response_id(self):
        invalid = b'{"id":2,"result":{"rateLimits":{"planType":"\xff"}}}\n'
        valid = b"".join(json.dumps(item).encode("utf-8") + b"\n" for item in (LIMITS, USAGE))
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb") as output, os.fdopen(write_fd, "wb") as writer:
            writer.write(invalid + valid)
            writer.close()
            child = mock.Mock(stdin=io.BytesIO(), stdout=output)
            with mock.patch.object(codex, "_executable", return_value="fixture"), \
                 mock.patch.object(codex.subprocess, "Popen", return_value=child):
                self.assertEqual(codex._exchange(), (LIMITS["result"], USAGE["result"]))

    def test_windows_data_arriving_after_peek_is_read_on_next_poll(self):
        notice = b'{"method":"fixture"}\n'
        replies = b"".join(json.dumps(item).encode("utf-8") + b"\n" for item in (LIMITS, USAGE))
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb") as output, os.fdopen(write_fd, "wb") as writer:
            writer.write(notice)
            writer.flush()

            if os.name == "nt":
                from _winapi import PeekNamedPipe as native_peek
                from msvcrt import get_osfhandle
            else:
                import array
                import fcntl
                import termios

                def native_peek(fd):
                    available = array.array("i", [0])
                    fcntl.ioctl(fd, termios.FIONREAD, available, True)
                    return available[0], 0

                def get_osfhandle(fd):
                    return fd

            def peek_with_arrival(handle):
                available = native_peek(handle)
                if peek_pipe.call_count == 1:
                    writer.write(replies)
                    writer.flush()
                return available

            peek_pipe = mock.Mock(side_effect=peek_with_arrival)
            modules = {"_winapi": mock.Mock(PeekNamedPipe=peek_pipe),
                       "msvcrt": mock.Mock(get_osfhandle=get_osfhandle)}
            child = mock.Mock(stdin=io.BytesIO(), stdout=output)
            windows_os = mock.Mock(wraps=os)
            windows_os.name = "nt"
            with mock.patch.dict(sys.modules, modules), \
                 mock.patch.object(codex, "os", windows_os), \
                 mock.patch.object(codex, "_executable", return_value="fixture"), \
                 mock.patch.object(codex.subprocess, "Popen", return_value=child):
                self.assertEqual(codex._exchange(timeout=1), (LIMITS["result"], USAGE["result"]))

    def test_unrecognized_ids_and_optional_error_do_not_block_limits(self):
        noise = [None, [], {"id": "2", "result": {}}, {"id": 2.0, "result": {}}]
        usage_error = {"id": 3, "error": {"code": -32601}}
        self.assertEqual(self.exchange(*noise, usage_error, LIMITS), (LIMITS["result"], None))

    def test_inherited_stdout_is_closed_after_the_exchange_times_out(self):
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb") as output, os.fdopen(write_fd, "wb") as inherited:
            child = mock.Mock(stdin=io.BytesIO(), stdout=output)
            inherited.write(json.dumps(LIMITS).encode("utf-8") + b'\n{"id":3')
            inherited.flush()
            with mock.patch.object(codex, "_executable", return_value="fixture"), \
                 mock.patch.object(codex.subprocess, "Popen", return_value=child):
                try:
                    self.assertEqual(codex._exchange(timeout=0.5), (LIMITS["result"], None))
                    self.assertTrue(output.closed)
                finally:
                    inherited.close()
            child.wait.assert_called_once()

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

    def test_quota_error_response_is_preserved(self):
        error = {"code": 429, "message": "fixture"}
        with self.assertRaises(codex.RateLimitsError) as failure:
            self.exchange({"id": 2, "error": error}, LIMITS)
        self.assertEqual(failure.exception.state, "RATE_LIMITED")

    def test_malformed_usage_reply_does_not_discard_the_next_valid_reply(self):
        usage = {"id": 3, "result": {"dailyUsageBuckets": [{"startDate": "2030-01-01", "tokens": 90}]}}
        for malformed in ({"result": None}, {"result": []}, {"error": "invalid"}):
            with self.subTest(malformed=malformed):
                self.assertEqual(
                    self.exchange({"id": 3, **malformed}, LIMITS, usage),
                    (LIMITS["result"], usage["result"]),
                )


if __name__ == "__main__":
    unittest.main()
