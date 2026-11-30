import json
from pathlib import Path
import unittest


class ReleasePolicyTests(unittest.TestCase):
    def test_pre_major_breaks_and_features_bump_minor(self):
        config = Path(__file__).resolve().parents[1] / "release-please-config.json"
        package = json.loads(config.read_text())["packages"]["."]
        self.assertIs(package["bump-minor-pre-major"], True)
        self.assertIs(package.get("bump-patch-for-minor-pre-major", False), False)
