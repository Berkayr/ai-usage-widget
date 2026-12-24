"""Runtime metadata and offline supply-chain regression checks (no real accounts)."""
import ast
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from quotacore import __main__ as cli
from quotacore.providers import PROVIDERS

ROOT = Path(__file__).resolve().parents[1]


class RuntimePackagingTests(unittest.TestCase):
    def test_core_only_imports_standard_library(self):
        imports = set()
        for path in (ROOT / 'quotacore').rglob('*.py'):
            for node in ast.walk(ast.parse(path.read_text(encoding='utf-8'))):
                if isinstance(node, ast.Import):
                    imports.update(alias.name.split('.')[0] for alias in node.names)
                elif isinstance(node, ast.ImportFrom) and not node.level and node.module:
                    imports.add(node.module.split('.')[0])
        self.assertFalse(imports - sys.stdlib_module_names - {'quotacore'})

    @unittest.skipIf(os.name == 'nt', 'POSIX file modes')
    def test_panel_launcher_is_executable(self):
        # deb and rpm copy the source mode; panels look the launcher up on PATH.
        self.assertTrue(os.access(ROOT / 'packaging/bin/quotacore', os.X_OK))

    def test_panel_launcher_finds_packaged_sources(self):
        with tempfile.TemporaryDirectory() as root:
            launcher = Path(root, 'bin', 'quotacore')
            launcher.parent.mkdir()
            shutil.copy(ROOT / 'packaging/bin/quotacore', launcher)
            package = Path(root, 'lib', 'ai-usage', 'quotacore')
            package.mkdir(parents=True)
            (package / '__init__.py').touch()
            (package / '__main__.py').write_text('def main(): return print("packaged")', encoding='utf-8')
            result = subprocess.run([sys.executable, '-I', str(launcher)], capture_output=True, text=True)
        self.assertEqual(result.stdout.strip(), 'packaged', result.stderr)

    @unittest.skipUnless(os.name == 'posix' and shutil.which('bash'), 'PKGBUILD is a Bash script')
    def test_source_package_installs_the_sources_the_widget_runs(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder, 'src/ai-usage-widget-1')
            for name in ('quotacore', 'packaging', 'integrations', 'app/src-tauri/icons'):
                shutil.copytree(ROOT / name, source / name, ignore=shutil.ignore_patterns('__pycache__'))
            binary = source / 'app/src-tauri/target/release/ai-usage'
            binary.parent.mkdir(parents=True)
            binary.touch()
            # The wheel goes to site-packages, which the widget never searches.
            script = 'source "$1"; python() { :; }; pkgver=1; set -e; cd "$2/src"; pkgdir="$2/pkg"; package'
            result = subprocess.run(['bash', '-c', script, 'bash', str(ROOT / 'packaging/aur/PKGBUILD'), folder],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            installed = Path(folder, 'pkg/usr/lib/ai-usage/quotacore')
            for path in (ROOT / 'quotacore').rglob('*.py'):
                self.assertTrue((installed / path.relative_to(ROOT / 'quotacore')).is_file(), path)

    def test_doctor_identifies_native_selection_without_reading_providers(self):
        with tempfile.TemporaryDirectory() as home, mock.patch.dict(os.environ, {
            'QUOTACORE_HOME': home, 'QUOTACORE_RUNTIME_SOURCE': 'embedded',
            'QUOTACORE_PYTHON': 'fictional-python',
        }), mock.patch.object(cli, 'detect_all', return_value={key: False for key in PROVIDERS}):
            with mock.patch.object(PROVIDERS['claude'], 'read', side_effect=AssertionError('provider access')):
                paths = cli.doctor()['paths']
        self.assertEqual(paths['runtime_source'], 'embedded')
        self.assertEqual(paths['python_override'], 'fictional-python')
        self.assertEqual(paths['python_version'], sys.version.split()[0])
        self.assertEqual(paths['python'], sys.executable)

    @unittest.skipUnless(os.name == 'posix' and shutil.which('bash'), 'Bash fetcher runs on Linux')
    def test_fetch_rejects_corrupt_download_before_installing(self):
        with tempfile.TemporaryDirectory() as folder:
            curl = Path(folder) / 'curl'
            curl.write_text('#!/bin/sh\nfor arg do destination="$arg"; done\nprintf corrupt > "$destination"\n')
            curl.chmod(0o755)
            result = subprocess.run(['bash', str(ROOT / 'scripts/fetch-python.sh')],
                                    cwd=folder, env={**os.environ, 'PATH': folder + os.pathsep + os.environ['PATH']},
                                    text=True, capture_output=True, timeout=20)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('SHA-256 mismatch; refusing to extract', result.stderr)


if __name__ == '__main__':
    unittest.main()
