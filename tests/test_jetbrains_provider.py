import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from xml.etree import ElementTree as ET

from quotacore.providers import jetbrains


class JetBrainsProviderTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.path = self.root / "quota.xml"

    def write_quota(self, *, refill=None, quota=None):
        root = ET.Element("application")
        if quota is None:
            quota = {"type": "Available", "tariffQuota": {"current": 12000, "maximum": 20000}}
        ET.SubElement(root, "option", name="quotaInfo", value=json.dumps(quota))
        if refill is not None:
            ET.SubElement(root, "option", name="nextRefill", value=refill)
        ET.ElementTree(root).write(self.path, encoding="utf-8")

    @unittest.skipIf(os.name == "nt", "XDG configuration is Unix-only")
    def test_empty_xdg_config_home_uses_home_config(self):
        expected = self.root / ".config" / "JetBrains" / "IDE" / "options" / "AIAssistantQuotaManager2.xml"
        expected.parent.mkdir(parents=True)
        expected.touch()
        with patch.dict(os.environ, {"XDG_CONFIG_HOME": ""}), patch.object(Path, "home", return_value=self.root):
            self.assertEqual(jetbrains.quota_files(), [expected])

    def test_glob_metacharacters_in_config_path_are_literal(self):
        base = self.root / "config[1]"
        expected = base / "JetBrains" / "IDE" / "options" / "AIAssistantQuotaManager2.xml"
        expected.parent.mkdir(parents=True)
        expected.touch()
        env = "APPDATA" if os.name == "nt" else "XDG_CONFIG_HOME"
        with patch.dict(os.environ, {env: str(base)}):
            self.assertEqual(jetbrains.quota_files(), [expected])
            self.assertTrue(jetbrains.detect())

    def test_invalid_refill_does_not_discard_monthly_credits(self):
        self.write_quota(refill="{")
        meters = jetbrains.parse_file(self.path)
        self.assertEqual(meters[0]["used"], 0.12)
        self.assertIsNone(meters[0]["resets_at"])

    def test_unknown_xml_encoding_is_unsupported(self):
        self.path.write_bytes(b'<?xml version="1.0" encoding="unknown-fixture"?><application/>')
        self.assertIsNone(jetbrains.parse_file(self.path))

    def test_excessively_nested_quota_json_is_unsupported(self):
        root = ET.Element("application")
        ET.SubElement(root, "option", name="quotaInfo", value="[" * 12000 + "]" * 12000)
        ET.ElementTree(root).write(self.path, encoding="utf-8")
        self.assertIsNone(jetbrains.parse_file(self.path))

    def test_removal_during_selection_does_not_hide_surviving_file(self):
        self.write_quota()
        disappearing = self.root / "removed.xml"
        disappearing.touch()
        os.utime(disappearing, (1_600_000_000, 1_600_000_000))
        original_is_file = Path.is_file
        original_stat = Path.stat

        def is_file_then_remove(file):
            result = original_is_file(file)
            if file == disappearing:
                file.unlink(missing_ok=True)
            return result

        def stat_after_removal(file, *args, **kwargs):
            if file == disappearing:
                file.unlink(missing_ok=True)
            return original_stat(file, *args, **kwargs)

        with patch.object(jetbrains, "quota_files", return_value=[disappearing, self.path]), \
                patch.object(Path, "is_file", is_file_then_remove), \
                patch.object(Path, "stat", stat_after_removal):
            self.assertEqual(jetbrains.read()["state"], "OK")

    def test_removal_after_parse_keeps_the_observed_snapshot(self):
        self.write_quota()
        parse = jetbrains.parse_file

        def parse_then_remove(source):
            meters = parse(source)
            if hasattr(source, "close"):
                source.close()
            self.path.unlink()
            return meters

        with patch.object(jetbrains, "quota_files", return_value=[self.path]), \
                patch.object(jetbrains, "parse_file", side_effect=parse_then_remove):
            result = jetbrains.read()
        self.assertEqual(result["meters"][0]["used"], 0.12)
        self.assertEqual(result["captured_at"], result["last_success_at"])
        self.assertIsNotNone(result["captured_at"])

    def test_removal_of_newest_file_before_open_uses_surviving_quota(self):
        self.write_quota()
        os.utime(self.path, (1_600_000_000, 1_600_000_000))
        newest = self.root / "newest.xml"
        newest.touch()
        os.utime(newest, (1_700_000_000, 1_700_000_000))
        original_open = os.open

        def remove_before_open(path, *args, **kwargs):
            if Path(path) == newest:
                newest.unlink()
            return original_open(path, *args, **kwargs)

        with patch.object(jetbrains, "quota_files", return_value=[self.path, newest]), \
                patch.object(os, "open", remove_before_open):
            result = jetbrains.read()
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"][0]["used"], 0.12)
        self.assertEqual(result["captured_at"], "2020-09-13T12:26:40+00:00")

    @unittest.skipUnless(hasattr(os, "mkfifo") and hasattr(os, "O_NONBLOCK"), "FIFO requires POSIX")
    def test_fifo_replacing_newest_quota_does_not_block_the_reader(self):
        self.write_quota()
        os.utime(self.path, (1_600_000_000, 1_600_000_000))
        newest = self.root / "newest.xml"
        newest.touch()
        os.utime(newest, (1_700_000_000, 1_700_000_000))
        original_path_open, original_os_open = Path.open, os.open

        def replace_before_open(path):
            if Path(path) == newest:
                newest.unlink()
                os.mkfifo(newest)

        def path_open(path, *args, **kwargs):
            if path == newest:
                replace_before_open(path)
                self.fail("Blocking open would wait for a FIFO writer")
            return original_path_open(path, *args, **kwargs)

        def os_open(path, flags, *args, **kwargs):
            if Path(path) == newest:
                replace_before_open(path)
                self.assertTrue(flags & os.O_NONBLOCK)
            return original_os_open(path, flags, *args, **kwargs)

        with patch.object(jetbrains, "quota_files", return_value=[self.path, newest]), \
                patch.object(Path, "open", path_open), patch.object(os, "open", os_open):
            result = jetbrains.read()
        self.assertEqual(result["state"], "OK")
        self.assertEqual(result["meters"][0]["used"], 0.12)
        self.assertEqual(result["captured_at"], "2020-09-13T12:26:40+00:00")

    def test_newest_file_preserves_legacy_quota_and_zero_top_up(self):
        self.write_quota(quota={
            "current": 22000, "maximum": 20000, "tariffQuota": {"current": 0},
            "topUpQuota": {"available": 0},
        })
        older = self.root / "older.xml"
        older.write_text("<application/>", encoding="utf-8")
        os.utime(older, (1_600_000_000, 1_600_000_000))
        os.utime(self.path, (1_700_000_000, 1_700_000_000))
        with patch.object(jetbrains, "quota_files", return_value=[older, self.path]):
            result = jetbrains.read()
        monthly, top_up = result["meters"]
        self.assertEqual((monthly["used"], monthly["limit"], monthly["remaining"]), (0.22, 0.2, 0))
        self.assertEqual(top_up["remaining"], 0)
        self.assertEqual(result["captured_at"], "2023-11-14T22:13:20+00:00")

    def test_atomic_replacement_before_open_uses_the_read_files_timestamp(self):
        self.write_quota(quota={"current": 22000, "maximum": 30000})
        replacement = self.root / "replacement.xml"
        self.path.rename(replacement)
        os.utime(replacement, (1_700_000_000, 1_700_000_000))
        self.write_quota()
        os.utime(self.path, (1_600_000_000, 1_600_000_000))
        original_stat = Path.stat

        def replace_after_stat(path, *args, **kwargs):
            status = original_stat(path, *args, **kwargs)
            if path == self.path:
                replacement.replace(path)
            return status

        with patch.object(jetbrains, "quota_files", return_value=[self.path]), \
                patch.object(Path, "stat", replace_after_stat):
            result = jetbrains.read()
        self.assertEqual(result["meters"][0]["used"], 0.22)
        self.assertEqual(result["captured_at"], "2023-11-14T22:13:20+00:00")
