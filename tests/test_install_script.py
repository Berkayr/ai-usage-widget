import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "install.sh"


class InstallScriptTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.home = self.root / "home"
        self.home.mkdir()
        self.source = self.root / "source"
        self.source.mkdir()
        self.path = self.root / "bin"
        self.path.mkdir()
        self.calls = self.root / "calls"
        for name in ("sudo", "apt", "dnf", "ldconfig", "cp"):
            executable = self.path / name
            if name == "sudo":
                body = f"#!/bin/sh\nprintf '%s\\n' 'sudo $*' >> '{self.calls}'\nexec \"$@\"\n"
            elif name == "cp":
                body = f"#!/bin/sh\nprintf '%s\\n' 'cp $*' >> '{self.calls}'\nexec /bin/cp \"$@\"\n"
            else:
                body = f"#!/bin/sh\nprintf '%s\\n' '{name} $*' >> '{self.calls}'\n"
            executable.write_text(body)
            executable.chmod(0o755)
        self.env = {**os.environ, "HOME": str(self.home), "PATH": f"{self.path}:/usr/bin:/bin"}

    def tearDown(self):
        self.tmp.cleanup()

    def package(self, filename):
        payload = self.source / filename
        payload.write_text("synthetic package")
        digest = hashlib.sha256(payload.read_bytes()).hexdigest()
        (self.source / "SHA256SUMS.txt").write_text(f"{digest}  {filename}\n")

    def package_with_extra(self, filename):
        self.package(filename)
        extra = self.source / "windows-x86_64-installer.exe"
        extra.write_text("must not be copied")
        digest = hashlib.sha256(extra.read_bytes()).hexdigest()
        with (self.source / "SHA256SUMS.txt").open("a") as sums:
            sums.write(f"{digest}  {extra.name}\n")

    def run_script(self, *args):
        return subprocess.run(["sh", str(SCRIPT), *map(str, args)], env=self.env, text=True, capture_output=True)

    def test_appimage_installs_files(self):
        self.package("linux-x86_64-ai-usage_0.1.0_amd64.AppImage")
        result = self.run_script("--from-dir", self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.home / ".local/bin/ai-usage.AppImage").exists())
        self.assertTrue((self.home / ".local/share/applications/ai-usage.desktop").exists())
        self.assertFalse((self.home / ".local/share/icons/hicolor/128x128/apps/ai-usage.svg").exists())
        self.assertFalse((self.home / ".local/share/icons/hicolor/128x128/apps/ai-usage.png").exists())

    def install_launch_fixture(self, home, fuse):
        """Install an app under home that records how it was started."""
        marker = self.root / "launch.json"
        marker.unlink(missing_ok=True)
        name = "linux-x86_64-ai-usage_0.1.0_amd64.AppImage"
        (self.source / name).write_text(
            f"#!{sys.executable}\nimport json, os, sys\n"
            "if sys.argv[1:] == ['--appimage-extract']: sys.exit(1)\n"
            f"json.dump([sys.argv, os.environ.get('APPIMAGE_EXTRACT_AND_RUN')], open({str(marker)!r}, 'w'))\n"
        )
        digest = hashlib.sha256((self.source / name).read_bytes()).hexdigest()
        (self.source / "SHA256SUMS.txt").write_text(f"{digest}  {name}\n")
        ldconfig = self.path / "ldconfig"
        ldconfig.write_text("#!/bin/sh\necho 'libfuse.so.2 (libc6,x86-64) => /fake'\n" if fuse else "#!/bin/sh\n")
        home.mkdir(parents=True, exist_ok=True)
        env = {**self.env, "HOME": str(home)}
        result = subprocess.run(["sh", str(SCRIPT), "--from-dir", str(self.source)], env=env, text=True, capture_output=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result, env, marker, home / ".local/bin/ai-usage.AppImage"

    def launch_from_menu(self, home, fuse):
        """Open the installed entry with a real desktop reader."""
        _, env, marker, app = self.install_launch_fixture(home, fuse)
        subprocess.run(["gio", "launch", str(home / ".local/share/applications/ai-usage.desktop")], env=env, check=True, capture_output=True)
        for _ in range(100):
            if marker.exists() and marker.read_text():
                return json.loads(marker.read_text()), app
            time.sleep(0.05)
        self.fail(f"menu entry did not start the app under {home!r}")

    @unittest.skipUnless(shutil.which("gio"), "gio is the desktop entry reader")
    def test_menu_entry_opens_app_under_unusual_home_paths(self):
        for label in ("normal", "with space", "per%cent", "dollar$HOME", "back`tick", "quo'te", 'dou"ble', "back\\slash"):
            for fuse in (True, False):
                with self.subTest(label=label, fuse=fuse):
                    (argv, extract), app = self.launch_from_menu(self.root / "homes" / label, fuse)
                    self.assertEqual(argv, [str(app)])
                    self.assertEqual(extract, None if fuse else "1")

    def test_printed_terminal_command_starts_app_like_the_menu_entry(self):
        for label in ("normal", "with space", "dollar$HOME", "quo'te", 'dou"ble', "back\\slash"):
            for fuse in (True, False):
                with self.subTest(label=label, fuse=fuse):
                    result, env, marker, app = self.install_launch_fixture(self.root / "terminal" / label, fuse)
                    command = next(line.strip() for line in result.stdout.splitlines() if line.startswith("  "))
                    ran = subprocess.run(["sh", "-c", command], env=env, text=True, capture_output=True)
                    self.assertEqual(ran.returncode, 0, ran.stderr)
                    argv, extract = json.loads(marker.read_text())
                    self.assertEqual(argv, [str(app)])
                    self.assertEqual(extract, None if fuse else "1")

    def test_unsupported_home_is_refused_before_writing(self):
        self.package("linux-x86_64-ai-usage_0.1.0_amd64.AppImage")
        for name in ("line\nbreak", "equals=sign"):
            with self.subTest(name=name):
                home = self.root / name
                home.mkdir()
                self.env["HOME"] = str(home)
                result = self.run_script("--from-dir", self.source)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(list(home.iterdir()), [])

    def test_deb_and_rpm_use_package_managers(self):
        for filename, manager in (("linux-x86_64-ai-usage.deb", "apt"), ("linux-x86_64-ai-usage.rpm", "dnf")):
            for path in self.source.iterdir():
                path.unlink()
            self.package(filename)
            result = self.run_script("--from-dir", self.source)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(manager, self.calls.read_text())

    def test_apt_only_local_install_uses_appimage_when_deb_is_missing(self):
        (self.path / "dnf").unlink()
        for name in ("sh", "uname", "mktemp", "find", "rm", "awk", "sha256sum", "mkdir", "install", "sed", "grep", "chmod"):
            (self.path / name).symlink_to(shutil.which(name))
        self.env["PATH"] = str(self.path)
        (self.source / "linux-x86_64-ai-usage.rpm").write_text("wrong package format")
        self.package("linux-x86_64-ai-usage.AppImage")
        result = self.run_script("--from-dir", self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.home / ".local/bin/ai-usage.AppImage").is_file())
        self.assertNotIn("sudo", self.calls.read_text())

    def test_remote_install_uses_appimage_when_native_asset_is_missing(self):
        name = "linux-x86_64-ai-usage.AppImage"
        self.package(name)
        release = self.source / "release.json"
        release.write_text(json.dumps({"assets": [
            {"name": file, "browser_download_url": f"https://fixture.invalid/{file}"}
            for file in (name, "SHA256SUMS.txt")
        ]}, indent=2))
        curl = self.path / "curl"
        curl.write_text(f"""#!/bin/sh
case "$2" in
    */releases/latest) asset=release.json ;;
    https://fixture.invalid/*) asset=${{2##*/}} ;;
    *) exit 1 ;;
esac
exec /bin/cp "{self.source}/$asset" "$4"
""")
        curl.chmod(0o755)
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.home / ".local/bin/ai-usage.AppImage").is_file())
        self.assertNotIn("sudo", self.calls.read_text())

    def test_empty_local_directory_never_downloads(self):
        installed = self.home / ".local/bin/ai-usage.AppImage"
        installed.parent.mkdir(parents=True)
        installed.write_bytes(b"installed")
        curl = self.path / "curl"
        curl.write_text(f"#!/bin/sh\nprintf '%s\\n' \"curl $*\" >> '{self.calls}'\nexit 1\n")
        curl.chmod(0o755)
        result = self.run_script("--from-dir", "")
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("Usage:", result.stderr)
        self.assertFalse(self.calls.exists())
        self.assertEqual(installed.read_bytes(), b"installed")

    def test_bad_checksum_leaves_no_installation(self):
        self.package("linux-x86_64-ai-usage.AppImage")
        (self.source / "SHA256SUMS.txt").write_text("0" * 64 + "  linux-x86_64-ai-usage.AppImage\n")
        result = self.run_script("--from-dir", self.source)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.home / ".local").exists())

    def test_uninstall_removes_appimage_files(self):
        self.package("linux-x86_64-ai-usage.AppImage")
        self.assertEqual(self.run_script("--from-dir", self.source).returncode, 0)
        self.assertEqual(self.run_script("--uninstall").returncode, 0)
        self.assertFalse((self.home / ".local/bin/ai-usage.AppImage").exists())
        self.assertFalse((self.home / ".local/share/applications/ai-usage.desktop").exists())
        self.assertEqual([path for path in self.home.rglob("*") if path.is_file()], [])

    def test_invalid_uninstall_arguments_preserve_installed_files(self):
        files = [
            self.home / ".local/bin/ai-usage.AppImage",
            self.home / ".local/share/applications/ai-usage.desktop",
            self.home / ".local/share/icons/hicolor/128x128/apps/ai-usage.png",
        ]
        for args in (("--uninstall", "--help"), ("--uninstall", "--from-dir", "other"),
                     ("--from-dir", "other", "--uninstall")):
            with self.subTest(args=args):
                for path in files:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_bytes(b"installed")
                result = self.run_script(*args)
                self.assertEqual(result.returncode, 2)
                self.assertIn("Usage:", result.stderr)
                self.assertEqual([path.read_bytes() for path in files], [b"installed"] * 3)

    @unittest.skipUnless(all(shutil.which(tool) for tool in
                            ("xvfb-run", "xmessage", "xprop", "xwininfo", "setsid")), "requires X11 tools")
    def test_smoke_requires_main_widget_window(self):
        # xmessage does not publish its PID by default, so set it explicitly.
        client = """
xmessage -title "$1" -geometry 200x150 test &
child=$!
for n in 1 2 3 4 5 6 7 8 9 10; do
    xprop -name "$1" -f _NET_WM_PID 32c -set _NET_WM_PID "$child" && break
    sleep 0.2
done
wait "$child"
"""
        env = {**self.env, "SMOKE_WAIT": "4", "SMOKE_HOLD": "1"}
        for title, expected in (("AI Usage", 0), ("AI Usage · Settings", 1), ("AI Usage · Tray", 1)):
            with self.subTest(title=title):
                result = subprocess.run(
                    ["xvfb-run", "-a", str(ROOT / "scripts/smoke-window.sh"),
                     "sh", "-c", client, "sh", title],
                    env=env, capture_output=True, text=True, timeout=15,
                )
                self.assertEqual(result.returncode, expected, result.stdout + result.stderr)

    def test_release_smoke_opens_appimage_before_deb_dependencies_exist(self):
        workflow = (ROOT / ".github/workflows/build.yml").read_text(encoding="utf-8")
        step = workflow.split("- name: Install and launch", 1)[1].split("- name:", 1)[0]
        self.assertLess(step.index('smoke-window.sh "$HOME/.local/bin/ai-usage.AppImage"'),
                        step.index('--from-dir "$(dirname "$DEB")"'))

    def test_only_selected_file_is_copied(self):
        self.package_with_extra("linux-x86_64-ai-usage_0.1.0_amd64.AppImage")
        result = self.run_script("--from-dir", self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        copied = [line for line in self.calls.read_text().splitlines() if line.startswith("cp ")]
        self.assertEqual(len(copied), 2)
        self.assertTrue(all("windows-x86_64-installer.exe" not in line for line in copied))

    def test_missing_checksum_entry_aborts(self):
        self.package("linux-x86_64-ai-usage_0.1.0_amd64.AppImage")
        (self.source / "SHA256SUMS.txt").write_text("0" * 64 + "  some-other-file\n")
        result = self.run_script("--from-dir", self.source)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse((self.home / ".local" / "bin").exists())

    def test_uninstall_leaves_no_installed_files_in_temp_home(self):
        package = self.source / "linux-x86_64-ai-usage.AppImage"
        package.write_text("#!/bin/sh\nmkdir -p squashfs-root/usr/share/icons/hicolor/32x32/apps squashfs-root/usr/share/icons/hicolor/128x128/apps\nprintf 'small' > squashfs-root/usr/share/icons/hicolor/32x32/apps/ai-usage.png\nprintf 'large' > squashfs-root/usr/share/icons/hicolor/128x128/apps/ai-usage.png\n")
        package.chmod(0o755)
        digest = hashlib.sha256(package.read_bytes()).hexdigest()
        (self.source / "SHA256SUMS.txt").write_text(f"{digest}  {package.name}\n")
        self.assertEqual(self.run_script("--from-dir", self.source).returncode, 0)
        installed_icon = self.home / ".local/share/icons/hicolor/128x128/apps/ai-usage.png"
        self.assertEqual(installed_icon.read_text(), "large")
        self.assertEqual(self.run_script("--uninstall").returncode, 0)
        self.assertFalse((self.home / ".local/bin/ai-usage.AppImage").exists())
        self.assertFalse((self.home / ".local/share/applications/ai-usage.desktop").exists())

    def test_icon_falls_back_when_128_icon_is_missing(self):
        package = self.source / "linux-x86_64-ai-usage.AppImage"
        package.write_text("#!/bin/sh\nmkdir -p squashfs-root/usr/share/icons/hicolor/32x32/apps\nprintf 'small' > squashfs-root/usr/share/icons/hicolor/32x32/apps/ai-usage.png\n")
        package.chmod(0o755)
        digest = hashlib.sha256(package.read_bytes()).hexdigest()
        (self.source / "SHA256SUMS.txt").write_text(f"{digest}  {package.name}\n")
        result = self.run_script("--from-dir", self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.home / ".local/share/icons/hicolor/128x128/apps/ai-usage.png").read_text(), "small")

    def test_printed_uninstall_commands_work_when_pasted(self):
        curl = self.path / "curl"
        curl.write_text(f"#!/bin/sh\nexec cat '{SCRIPT}'\n")
        curl.chmod(0o755)
        for name, command in (
                ("linux-x86_64-ai-usage.AppImage", "curl -fsSL https://raw.githubusercontent.com/Berkayr/ai-usage-widget/main/scripts/install.sh | sh -s -- --uninstall"),
                ("linux-x86_64-ai-usage.deb", "sudo apt remove ai-usage"),
                ("linux-x86_64-ai-usage.rpm", "sudo dnf remove ai-usage")):
            with self.subTest(name=name):
                for path in self.source.iterdir():
                    path.unlink()
                self.package(name)
                result = self.run_script("--from-dir", self.source)
                self.assertEqual(result.returncode, 0, result.stderr)
                printed = result.stdout.strip().rpartition("Uninstall with: ")[2]
                self.assertEqual(printed, command)
                ran = subprocess.run(["sh", "-c", printed], env=self.env, text=True, capture_output=True)
                self.assertEqual(ran.returncode, 0, ran.stderr)
                self.assertFalse((self.home / ".local/bin/ai-usage.AppImage").exists())
        self.assertNotIn("not on PATH", result.stdout)

    def test_icon_extraction_failure_still_installs(self):
        package = self.source / "linux-x86_64-ai-usage.AppImage"
        package.write_text("#!/bin/sh\nexit 1\n")
        package.chmod(0o755)
        digest = hashlib.sha256(package.read_bytes()).hexdigest()
        (self.source / "SHA256SUMS.txt").write_text(f"{digest}  {package.name}\n")
        result = self.run_script("--from-dir", self.source)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue((self.home / ".local/bin/ai-usage.AppImage").exists())
        self.assertTrue((self.home / ".local/share/applications/ai-usage.desktop").exists())


if __name__ == "__main__":
    unittest.main()
