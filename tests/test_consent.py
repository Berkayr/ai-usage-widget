import unittest

from quotacore.consent import DISCLOSURES


class ConsentTests(unittest.TestCase):
    def test_existing_disclosures_distinguish_passive_reads_from_cli_access(self):
        self.assertIn("no network", DISCLOSURES["jetbrains"])
        self.assertIn("explicit refresh runs agy", DISCLOSURES["gemini"])
        self.assertIn("codex app-server", DISCLOSURES["codex"])
        self.assertIn("separate permission", DISCLOSURES["codex"])
        self.assertIn("gh auth token --hostname github.com", DISCLOSURES["copilot"])
