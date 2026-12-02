import http.client
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import tempfile
import threading
import unittest
from unittest.mock import patch

from quotacore import __main__ as cli
from quotacore import service_status as status
from quotacore.schema import provider_record

FIXTURES = Path(__file__).with_name("fixtures") / "service-status"


class ServiceStatusTests(unittest.TestCase):
    def test_parser(self):
        for name, expected in (("none", None), ("minor", "minor"), ("major", "major")):
            with self.subTest(name=name):
                self.assertEqual(status.parse_indicator(json.loads((FIXTURES / f"{name}.json").read_bytes())), expected)
        for malformed in (None, [], {"status": []}, {"status": {"indicator": ["major"]}}):
            self.assertIsNone(status.parse_indicator(malformed))

    def test_local_request_success_redirect_and_unreachable(self):
        requests = []
        fixture = (FIXTURES / "major.json").read_bytes()

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                requests.append((self.path, dict(self.headers)))
                if len(requests) == 1:
                    self.send_response(200)
                    self.end_headers()
                    self.wfile.write(fixture)
                else:
                    self.send_response(302)
                    self.send_header("Location", "https://example.invalid/elsewhere")
                    self.end_headers()

        with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
            background = threading.Thread(target=server.serve_forever)
            background.start()
            host = f"127.0.0.1:{server.server_port}"
            try:
                self.assertEqual(status.fetch_indicator(host, http.client.HTTPConnection), "major")
                self.assertIsNone(status.fetch_indicator(host, http.client.HTTPConnection))
            finally:
                server.shutdown()
                background.join()
        self.assertIsNone(status.fetch_indicator(host, http.client.HTTPConnection))
        self.assertEqual(requests, [("/api/v2/status.json", {"Host": host, "User-Agent": "AI Usage"})] * 2)

    def test_cache_shares_host_throttles_and_clears_on_failure(self):
        def providers():
            return [provider_record(id, id, state=state) for id, state in
                    [("claude", "OK"), ("anthropic_admin", "OK"), ("codex", "DISABLED")]]
        with tempfile.TemporaryDirectory() as root, patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
                patch.object(status.time, "time", return_value=2000) as now, \
                patch.object(status, "fetch_indicator", side_effect=["minor", None]) as fetch:
            records = providers()
            status.attach_service_status(records)
            self.assertEqual(records[0]["service_status"], {"indicator": "minor", "checked_at": 2000})
            self.assertEqual(records[0]["service_status"], records[1]["service_status"])
            self.assertNotIn("service_status", records[2])
            fetch.assert_called_once_with("status.claude.com")
            now.return_value = 2599.99
            status.attach_service_status(providers())
            self.assertEqual(fetch.call_count, 1)
            now.return_value = 2600
            records = providers()
            status.attach_service_status(records)
            self.assertEqual(fetch.call_count, 2)
            self.assertEqual(records[0]["state"], "OK")
            self.assertNotIn("service_status", records[0])
            now.return_value = 2601
            status.attach_service_status(providers())
            self.assertEqual(fetch.call_count, 2)

    def test_collection_requires_exact_opt_in(self):
        with tempfile.TemporaryDirectory() as root, patch.dict(os.environ, {"QUOTACORE_HOME": root}), \
                patch.object(cli, "desktop_settings") as settings, \
                patch.object(status, "attach_service_status") as attach:
            for value in ({}, {"status_badge": {"enabled": False}}, {"status_badge": {"enabled": "true"}}):
                settings.return_value = value
                cli.collect()
            attach.assert_not_called()
            settings.return_value = {"status_badge": {"enabled": True}}
            cli.collect()
            attach.assert_called_once()
