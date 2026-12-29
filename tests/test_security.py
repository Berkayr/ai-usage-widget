"""Security boundaries tested with fictional inputs and temporary state only."""
import contextlib
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPResponse, IncompleteRead
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
from threading import Event
import time
import unittest
from unittest import mock

from quotacore import __main__ as cli
from quotacore import hooks
from quotacore.history import append_history, MAX_BYTES
from quotacore.paths import atomic_json, config_dir, data_path, load_config, normalize_config
from quotacore.providers import PROVIDERS, common, claude, openrouter
from quotacore.schema import provider_record


class SecurityTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        patch = mock.patch.dict(os.environ, {"QUOTACORE_HOME": temp.name})
        patch.start(); self.addCleanup(patch.stop)
        # No test calls real provider readers or detection.
        detect = mock.patch.object(cli, "detect_all", return_value={key: True for key in PROVIDERS})
        detect.start(); self.addCleanup(detect.stop)

    def readers(self):
        stack = contextlib.ExitStack()
        readers = {key: stack.enter_context(mock.patch.object(module, "read", return_value={"state":"OK"}))
                   for key, module in PROVIDERS.items()}
        self.addCleanup(stack.close)
        return readers

    def test_fresh_collection_never_reads_detected_providers(self):
        readers = self.readers()
        value = cli.collect()
        self.assertTrue(all(p["state"] == "DISABLED" for p in value["providers"]))
        for read in readers.values(): read.assert_not_called()

    def test_new_provider_does_not_inherit_detection(self):
        value = normalize_config({"providers":{"claude":{"enabled":True}}}, {key:True for key in PROVIDERS})
        self.assertTrue(value["providers"]["claude"]["enabled"])
        self.assertFalse(value["providers"]["codex"]["enabled"])

    def test_doctor_live_only_reads_enabled_providers(self):
        readers = self.readers()
        atomic_json(config_dir()/"config.json", {"initialized":True,"providers":{"claude":{"enabled":True}}})
        cli.doctor()
        for read in readers.values(): read.assert_not_called()
        cli.doctor(live=True)
        readers["claude"].assert_called_once()
        for key, read in readers.items():
            if key != "claude": read.assert_not_called()

    def test_doctor_does_not_report_cached_disabled_record_as_active(self):
        atomic_json(data_path("snapshot.json"), {"providers":[{"id":"claude","state":"OK"}]})
        self.assertEqual(cli.doctor()["providers"][0]["state"], "DISABLED")

    def test_init_and_configure_persist_explicit_choices(self):
        with mock.patch("builtins.input", side_effect=["y"] + ["n"]*(len(PROVIDERS)-1)), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(cli.main(["init"]), 0)
        config = load_config()
        self.assertTrue(config["initialized"])
        self.assertEqual([k for k,v in config["providers"].items() if v["enabled"]], ["claude"])
        self.assertEqual(cli.main(["configure"]), 0)
        self.assertFalse(any(v["enabled"] for v in load_config()["providers"].values()))

    def test_configure_keeps_what_another_version_wrote(self):
        path = config_dir() / "config.json"
        atomic_json(path, {"schema": 2, "providers": {
            "claude": {"enabled": True, "local_history": "yes", "team": "x"},
            "newer": {"enabled": True, "plan": [1]}, "later": "on"}})
        self.assertEqual(cli.main(["configure", "codex"]), 0)
        written = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(written["schema"], 2)
        self.assertEqual(written["providers"]["claude"], {"enabled": False, "order": 0, "team": "x"})
        self.assertEqual(written["providers"]["newer"], {"enabled": False, "order": 12, "plan": [1]})
        self.assertEqual(written["providers"]["later"], "on")

    def test_configure_rejects_unknown_provider_and_accepts_empty_selection(self):
        self.assertEqual(cli.main(["configure", "claude"]), 0)
        before = load_config()
        self.assertTrue(before["providers"]["claude"]["enabled"])

        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr), self.assertRaises(SystemExit) as failure:
            cli.main(["configure", "codex", "unknown-provider"])
        self.assertEqual(failure.exception.code, 2)
        choices = ", ".join(map(repr, PROVIDERS))
        self.assertIn(
            f"quotacore configure: error: argument providers: invalid choice: 'unknown-provider' (choose from {choices})\n",
            stderr.getvalue(),
        )
        self.assertEqual(load_config(), before)

        self.assertEqual(cli.main(["configure"]), 0)
        self.assertFalse(any(item["enabled"] for item in load_config()["providers"].values()))

    def test_init_preserves_history_change_made_during_provider_selection(self):
        self.assertEqual(cli.main(["local-history", "on"]), 0)
        self.assertEqual(cli.main(["local-history", "on", "--provider", "gemini"]), 0)
        answers = iter(["y"] + ["n"] * (len(PROVIDERS) - 1))

        def answer(_prompt):
            choice = next(answers)
            if choice == "y":
                self.assertEqual(cli.main(["local-history", "off"]), 0)
            return choice

        with mock.patch("builtins.input", side_effect=answer), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(cli.main(["init"]), 0)
        providers = load_config()["providers"]
        self.assertTrue(providers["claude"]["enabled"])
        self.assertFalse(providers["claude"].get("local_history", False))
        self.assertTrue(providers["gemini"]["local_history"])
        with mock.patch.object(claude, "detect", return_value=False), \
             mock.patch("quotacore.local_history.claude_history") as history_reader:
            cli.collect()
        history_reader.assert_not_called()

    def test_key_update_preserves_unreadable_or_invalid_store(self):
        path = self.root / "secrets.json"
        for content, read_error in ((b'{"deepseek": "fixture"}', True),
                                    (b'{', False), (b'[]', False),
                                    (b'{"deepseek": []}', False)):
            for command in ("set", "clear"):
                with self.subTest(read_error=read_error, command=command, content=content):
                    path.write_bytes(content)
                    with contextlib.ExitStack() as stack:
                        stack.enter_context(mock.patch.object(sys, "stdin", io.StringIO("fixture\n")))
                        stack.enter_context(contextlib.redirect_stderr(io.StringIO()))
                        if read_error:
                            stack.enter_context(mock.patch.object(Path, "read_text", side_effect=PermissionError))
                        self.assertEqual(cli.main(["key", command, "openrouter"]), 2)
                    self.assertEqual(path.read_bytes(), content)

    def test_key_set_retains_another_update_while_waiting_for_input(self):
        class Input:
            def read(inner_self):
                self.assertEqual(cli.main(["key", "clear", "openrouter"]), 0)
                return "fixture"

        path = self.root / "secrets.json"
        atomic_json(path, {"openrouter": "fixture", "zai": "fixture"})
        with mock.patch.object(sys, "stdin", Input()):
            self.assertEqual(cli.main(["key", "set", "deepseek"]), 0)
        self.assertEqual(set(json.loads(path.read_text(encoding="utf-8"))), {"deepseek", "zai"})

    def test_parallel_cli_processes_keep_distinct_api_key_updates(self):
        def set_key(provider):
            return subprocess.run(
                [sys.executable, "-m", "quotacore", "key", "set", provider],
                input="fixture\n", text=True, capture_output=True, timeout=15,
            )

        with ThreadPoolExecutor(max_workers=2) as workers:
            results = list(workers.map(set_key, ("deepseek", "zai")))
        for result in results:
            self.assertEqual(result.returncode, 0, result.stderr)
        path = self.root / "secrets.json"
        self.assertEqual(set(json.loads(path.read_text(encoding="utf-8"))), {"deepseek", "zai"})

    def test_initialization_false_overrides_enabled_fields(self):
        atomic_json(config_dir()/"config.json", {"initialized":False,"providers":{"claude":{"enabled":True}}})
        readers = self.readers()
        cli.collect(); cli.doctor(True)
        for read in readers.values(): read.assert_not_called()

    def test_detection_never_opens_api_key_file(self):
        keyed = {key for key, meta in cli.METADATA.items() if meta["auth"] == "api-key"}
        (self.root / "secrets.json").write_text("{}")
        with contextlib.ExitStack() as stack:
            stack.enter_context(mock.patch.dict(os.environ, {"QUOTACORE_HOME": str(self.root)}, clear=True))
            for key, module in PROVIDERS.items():
                if key not in keyed:
                    stack.enter_context(mock.patch.object(module, "detect", return_value=True))
            stack.enter_context(mock.patch("pathlib.Path.open", side_effect=AssertionError("file contents read")))
            self.assertTrue(all(PROVIDERS[key].detect() for key in keyed))
            self.assertTrue(all(original_detect().values()))

    def test_invalid_order_preserves_other_config_and_disk_contents(self):
        path = config_dir() / "config.json"
        original = {"initialized": True, "interval": 90, "providers": {
            "claude": {"enabled": True, "order": "invalid", "local_history": True},
            "gemini": {"enabled": True, "order": 8, "local_history": True},
            "unused": {"enabled": True, "order": None},
        }}
        path.write_text(json.dumps(original))
        result = load_config()
        self.assertEqual(result["providers"]["claude"], {"enabled": True, "order": 0, "local_history": True})
        self.assertEqual(result["providers"]["gemini"], original["providers"]["gemini"])
        self.assertTrue(result["providers"]["unused"]["enabled"])
        self.assertEqual(result["interval"], 90)
        self.assertEqual(json.loads(path.read_text()), original)

    def test_only_json_true_allows_collection(self):
        path = config_dir() / "config.json"
        readers = self.readers()
        for config in (
            {"initialized": "false", "providers": {"claude": {"enabled": True}}},
            {"initialized": True, "providers": {"claude": {"enabled": "false"}}},
            {"initialized": 1, "providers": {"claude": {"enabled": True}}},
            {"initialized": True, "providers": {"claude": {"enabled": 1}}},
        ):
            with self.subTest(config=config):
                path.write_text(json.dumps(config))
                self.assertTrue(all(p["state"] == "DISABLED" for p in cli.collect()["providers"]))
                readers["claude"].assert_not_called()
        path.write_text(json.dumps({"providers": {"claude": {"enabled": True}}}))
        cli.collect()
        readers["claude"].assert_called_once()

    def test_truncated_response_does_not_abort_snapshot(self):
        claude_read, openrouter_read = claude.read, openrouter.read
        readers = self.readers()
        readers["codex"].return_value = provider_record("codex", "Codex", state="OK")
        for provider in (claude, openrouter):
            with self.subTest(provider=provider.META["id"]):
                key = provider.META["id"]
                readers["codex"].reset_mock()
                atomic_json(config_dir() / "config.json", {"initialized": True, "providers": {
                    key: {"enabled": True, "order": 0}, "codex": {"enabled": True, "order": 1},
                }})
                readers[key].side_effect = claude_read if key == "claude" else openrouter_read
                with mock.patch.object(claude, "detect", return_value=True), \
                     mock.patch.object(claude, "_oauth", return_value={"accessToken": "fictional"}), \
                     mock.patch.object(claude, "_read_observation", return_value=(None, None)), \
                     mock.patch.object(claude, "_read_cache", return_value=(None, None)), \
                     mock.patch.object(openrouter, "api_key", return_value="fictional"), \
                     mock.patch("urllib.request.build_opener") as opener:
                    response = opener.return_value.open.return_value.__enter__.return_value
                    response.read.side_effect = IncompleteRead(b'{"partial":')
                    records = cli.write_snapshot()["providers"]
                enabled = [(p["id"], p["state"]) for p in records if p["state"] != "DISABLED"]
                self.assertEqual(enabled, [(key, "SOURCE_UNAVAILABLE"), ("codex", "OK")])
                readers["codex"].assert_called_once()
                self.assertEqual(json.loads(data_path("snapshot.json").read_text())["providers"], records)

    def test_concurrent_history_appends_preserve_both_records(self):
        path = self.root / "pace-log.jsonl"
        append_history(path, [{"event": "initial"}])
        first_read, second_started, second_done = Event(), Event(), Event()
        read_bytes = Path.read_bytes

        def pause_after_first_read(target, *args, **kwargs):
            value = read_bytes(target, *args, **kwargs)
            if target == path and not first_read.is_set():
                first_read.set()
                self.assertTrue(second_started.wait(5))
                second_done.wait(0.5)
            return value

        def second_append():
            second_started.set()
            append_history(path, [{"event": "second"}])
            second_done.set()

        with mock.patch.object(Path, "read_bytes", pause_after_first_read), ThreadPoolExecutor(2) as pool:
            first = pool.submit(append_history, path, [{"event": "first"}])
            self.assertTrue(first_read.wait(5))
            second = pool.submit(second_append)
            first.result(timeout=5)
            second.result(timeout=5)
        events = [json.loads(line)["event"] for line in path.read_text().splitlines()]
        self.assertCountEqual(events, ["initial", "first", "second"])

    def test_history_publish_failure_preserves_previous_records(self):
        path = self.root / "pace-log.jsonl"
        append_history(path, [{"event": "initial"}])
        previous = path.read_bytes()
        with mock.patch("os.replace", side_effect=OSError("fixture write failure")):
            with self.assertRaisesRegex(OSError, "fixture write failure"):
                append_history(path, [{"event": "next"}])
        self.assertEqual(path.read_bytes(), previous)
        self.assertEqual(list(self.root.glob("*.tmp")), [])

    def test_oversized_history_record_preserves_other_entries(self):
        path = self.root / "pace-log.jsonl"
        append_history(path, [{"event": "initial"}])
        append_history(path, [{"event": "reset"}, {"detail": "x" * MAX_BYTES}])
        events = [json.loads(line)["event"] for line in path.read_text().splitlines()]
        self.assertEqual(events, ["initial", "reset"])

    def test_unencodable_history_record_does_not_block_valid_entries(self):
        path = self.root / "pace-log.jsonl"
        append_history(path, [{"event": "initial"}])
        append_history(path, [
            {"event": "run", "label": "Modèle"},
            {"event": "reset", "window": "\ud800"},
            {"event": "reset", "window": "weekly"},
        ])
        records = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]
        self.assertEqual([record["event"] for record in records], ["initial", "run", "reset"])
        self.assertEqual(records[1]["label"], "Modèle")
        self.assertEqual(records[2]["window"], "weekly")

    def test_corrupt_history_lines_do_not_block_appending(self):
        path = self.root / "pace-log.jsonl"
        append_history(path, [{"event": "first"}, {"event": "second"}])
        first, second = path.read_bytes().splitlines(keepends=True)
        invalid_utf8 = first.replace(b"first", b"\xff")
        deeply_nested = b"[" * 2000 + b"0" + b"]" * 2000 + b"\n"
        for invalid in (invalid_utf8, deeply_nested):
            with self.subTest(byte_length=len(invalid)):
                path.write_bytes(first + invalid + second)
                append_history(path, [{"event": "third"}])
                events = [json.loads(line)["event"] for line in path.read_bytes().splitlines()]
                self.assertEqual(events, ["first", "second", "third"])

    def test_private_json_and_history_permissions(self):
        atomic_json(self.root/"private.json", {"fixture":True})
        append_history(self.root/"history.jsonl", [{"generated_at":"2026-11-01T00:00:00Z"}])
        if os.name != "nt":
            for name in ("private.json", "history.jsonl"):
                self.assertEqual(stat.S_IMODE((self.root/name).stat().st_mode), 0o600)

    def test_permission_failure_does_not_publish_secret(self):
        with mock.patch("quotacore.privacy.restrict_file", side_effect=OSError("fixture ACL denial")):
            with self.assertRaises(OSError): atomic_json(self.root/"secret.json", {"key":"fictional"})
        self.assertFalse((self.root/"secret.json").exists())
        self.assertEqual(list(self.root.iterdir()), [])

    def test_history_retention_size_and_purge_do_not_collect(self):
        path = data_path("pace-log.jsonl")
        path.write_text(json.dumps({"generated_at":"2000-01-01T00:00:00Z"})+'\n')
        append_history(path, [{"generated_at":"2099-01-01T00:00:00Z", "fixture":"new"}])
        self.assertNotIn("2000",path.read_text())
        append_history(path, [{"fixture":"x"*1024} for _ in range(1100)])
        self.assertLessEqual(path.stat().st_size,MAX_BYTES)
        atomic_json(data_path("pace-state.json"),{})
        with mock.patch.object(cli,"collect",side_effect=AssertionError("collection")):
            cli.main(["pace","--purge"])
        self.assertFalse(path.exists()); self.assertFalse(data_path("pace-state.json").exists())

    def test_http_body_limit_and_exact_boundary(self):
        response = io.BytesIO(b"x"*common.MAX_HTTP_BYTES)
        self.assertEqual(len(common.read_response(response)),common.MAX_HTTP_BYTES)
        with self.assertRaises(ValueError): common.read_response(io.BytesIO(b"x"*(common.MAX_HTTP_BYTES+1)))
        with mock.patch("urllib.request.build_opener") as opener:
            opener.return_value.open.return_value.__enter__.return_value = io.BytesIO(b"x"*(common.MAX_HTTP_BYTES+1))
            self.assertEqual(claude._live({"accessToken": "fictional"})[1], "SOURCE_UNAVAILABLE")

    def test_short_content_length_response_is_unavailable(self):
        sock = mock.Mock()
        sock.makefile.return_value = io.BytesIO(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n{}")
        with HTTPResponse(sock) as response, mock.patch("urllib.request.build_opener") as opener:
            response.begin()
            opener.return_value.open.return_value = response
            payload, state, _, _ = common.get_json("https://example.invalid", "fictional")
        self.assertEqual((payload, state), (None, "SOURCE_UNAVAILABLE"))

    def test_chain_arguments_are_literal_and_stdin_is_preserved(self):
        attack = "$(echo unsafe); & <tag>"
        command = [sys.executable,"-c","import sys;print(sys.argv[1]);print(sys.stdin.read())",attack]
        code, output = hooks._chain(command, "fictional raw hook")
        self.assertEqual(code,0)
        self.assertIn(attack.encode(),output); self.assertIn(b"fictional raw hook",output)

    def test_chain_timeout_and_output_cap(self):
        with mock.patch.object(hooks,"CHAIN_TIMEOUT",0.15):
            start=time.monotonic()
            code,_ = hooks._chain([sys.executable,"-c","import time;time.sleep(30)"],"")
            self.assertEqual(code,124); self.assertLess(time.monotonic()-start,3)
        code,output=hooks._chain([sys.executable,"-c","import sys;sys.stdout.write('x'*1000000)"],"")
        self.assertEqual(code,125); self.assertEqual(output,b"")

    def test_explicit_shell_and_invalid_legacy_string(self):
        code,output=hooks._chain("echo fictional", "", shell=True)
        self.assertEqual(code,0); self.assertIn(b"fictional",output)
        with mock.patch("sys.stdin",io.StringIO("{}")):
            self.assertEqual(hooks.run_hook("claude","echo unsafe"),2)

    def test_chain_waits_for_slow_stdin_close(self):
        original_popen = subprocess.Popen

        class SlowClose:
            def __init__(self, stream): self.stream = stream
            def write(self, value): return self.stream.write(value)
            def close(self):
                time.sleep(0.1)
                self.stream.close()

        def popen(*args, **kwargs):
            process = original_popen(*args, **kwargs)
            process.stdin = SlowClose(process.stdin)
            return process

        with mock.patch.object(subprocess, "Popen", side_effect=popen):
            code, output = hooks._chain("echo fictional", "", shell=True)
        self.assertEqual(code, 0)
        self.assertIn(b"fictional", output)

    def test_no_log_still_saves_private_state_without_history(self):
        with contextlib.redirect_stdout(io.StringIO()):
            cli._pace({"providers":[]}, no_log=True, mode="json")
        self.assertTrue(data_path("pace-state.json").exists())
        self.assertFalse(data_path("pace-log.jsonl").exists())

    def test_invalid_chain_cli_is_rejected(self):
        with contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit): cli.main(["hook","claude","--chain-cmd",'"echo unsafe"'])

# Preserve the original function before setUp patches it.
original_detect = cli.detect_all

class WindowsAclTests(unittest.TestCase):
    @unittest.skipUnless(os.name == "nt", "Windows DACL runtime test")
    def test_secret_dacl_is_protected_and_has_one_current_user_entry(self):
        import ctypes as c
        from ctypes import wintypes as w
        from quotacore.privacy import restrict_file
        with tempfile.TemporaryDirectory() as root:
            path = Path(root)/"fictional-secret.json"
            path.write_text("{}")
            restrict_file(path)
            adv = c.WinDLL("advapi32",use_last_error=True)
            kernel = c.WinDLL("kernel32",use_last_error=True)
            adv.GetNamedSecurityInfoW.argtypes = [w.LPWSTR,c.c_int,w.DWORD,w.LPVOID,w.LPVOID,c.POINTER(w.LPVOID),w.LPVOID,c.POINTER(w.LPVOID)]
            adv.GetSecurityDescriptorControl.argtypes = [w.LPVOID,c.POINTER(w.WORD),c.POINTER(w.DWORD)]
            kernel.LocalFree.argtypes = [w.LPVOID]
            class ACL(c.Structure):
                _fields_ = [("revision",w.BYTE),("reserved",w.BYTE),("size",w.WORD),("count",w.WORD),("reserved2",w.WORD)]
            acl, descriptor = w.LPVOID(), w.LPVOID()
            self.assertEqual(adv.GetNamedSecurityInfoW(str(path),1,4,None,None,c.byref(acl),None,c.byref(descriptor)),0)
            try:
                control,revision=w.WORD(),w.DWORD()
                self.assertTrue(adv.GetSecurityDescriptorControl(descriptor,c.byref(control),c.byref(revision)))
                self.assertTrue(control.value & 0x1000)  # SE_DACL_PROTECTED
                self.assertEqual(c.cast(acl,c.POINTER(ACL)).contents.count,1)
                adv.GetAce.argtypes=[w.LPVOID,w.DWORD,c.POINTER(w.LPVOID)]
                adv.OpenProcessToken.argtypes=[w.HANDLE,w.DWORD,c.POINTER(w.HANDLE)]
                adv.GetTokenInformation.argtypes=[w.HANDLE,c.c_int,w.LPVOID,w.DWORD,c.POINTER(w.DWORD)]
                adv.EqualSid.argtypes=[w.LPVOID,w.LPVOID]
                kernel.GetCurrentProcess.restype=w.HANDLE
                kernel.CloseHandle.argtypes=[w.HANDLE]
                ace,token=w.LPVOID(),w.HANDLE()
                self.assertTrue(adv.GetAce(acl,0,c.byref(ace)))
                self.assertTrue(adv.OpenProcessToken(kernel.GetCurrentProcess(),8,c.byref(token)))
                try:
                    size=w.DWORD()
                    adv.GetTokenInformation(token,1,None,0,c.byref(size))
                    user=c.create_string_buffer(size.value)
                    self.assertTrue(adv.GetTokenInformation(token,1,user,size,c.byref(size)))
                    sid=c.cast(user,c.POINTER(w.LPVOID))[0]
                    self.assertTrue(adv.EqualSid(sid,ace.value+8))
                finally:
                    kernel.CloseHandle(token)
            finally:
                kernel.LocalFree(descriptor)

class PackagingGateTests(unittest.TestCase):
    def test_default_gate_checks_nested_binary_recipe(self):
        import shutil
        import subprocess

        gate = Path(__file__).resolve().parents[1] / "packaging" / "check-release.py"
        with tempfile.TemporaryDirectory() as root:
            staging = Path(root) / "packaging"
            binary = staging / "aur" / "ai-usage-widget-bin" / "PKGBUILD"
            binary.parent.mkdir(parents=True)
            shutil.copyfile(gate, staging / gate.name)
            valid = "sha256sums=('" + "a" * 64 + "')\n"
            for name in ("PKGBUILD", "PKGBUILD-bin"):
                (staging / "aur" / name).write_text(valid, encoding="utf-8")

            for content, expected in (("sha256sums=('SKIP')\n", 1), (None, 1), (valid, 0)):
                with self.subTest(content=content):
                    if content is None:
                        binary.unlink(missing_ok=True)
                    else:
                        binary.write_text(content, encoding="utf-8")
                    result = subprocess.run(
                        [sys.executable, "packaging/check-release.py"], cwd=root,
                        capture_output=True, text=True, timeout=5,
                    )
                    self.assertEqual(result.returncode, expected, result.stderr)
                    if expected:
                        self.assertIn("ai-usage-widget-bin", result.stderr)
                        self.assertNotIn("Traceback", result.stderr)
                    else:
                        self.assertEqual(result.stderr, "")

    def test_rejects_skip_and_placeholder_but_accepts_verified_shape(self):
        import subprocess
        gate = Path(__file__).resolve().parents[1]/"packaging"/"check-release.py"
        with tempfile.TemporaryDirectory() as root:
            recipe = Path(root)/"PKGBUILD"
            for checksum, expected in (("SKIP",1),("REPLACE_WITH_VERIFIED_SHA256",1),("a"*64,0)):
                recipe.write_text(f"sha256sums=('{checksum}')\n",encoding="utf-8")
                result = subprocess.run([sys.executable,str(gate),str(recipe)],capture_output=True,timeout=5)
                self.assertEqual(result.returncode,expected)
