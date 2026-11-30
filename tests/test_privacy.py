import errno
import os
import tempfile
import unittest
from pathlib import Path

from quotacore.privacy import restrict_file


class PrivacyTests(unittest.TestCase):
    def test_missing_file_propagates_permission_setup_error(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "missing.json"
            with self.assertRaises(OSError) as failure:
                restrict_file(path)
            if os.name == "nt":
                self.assertEqual(failure.exception.winerror, 2)
            else:
                self.assertEqual(failure.exception.errno, errno.ENOENT)
            self.assertFalse(path.exists())
