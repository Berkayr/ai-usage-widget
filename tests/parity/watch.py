"""Check how both cores close `status --watch`: python3 tests/parity/watch.py <binary>.

Every case draws the panel on its own pseudo terminal, closes it and checks that the terminal is as it was.
"""
import fcntl
import os
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
# What closes the panel, and the exit code.
CASES = {
    "q": (b"q", 0),
    "two keys in one read": (b"jq", 0),
    "escape": (b"\x1b", 0),
    "Ctrl+C": (b"\x03", 0),
    "SIGINT": (signal.SIGINT, 0),
    "SIGTERM": (signal.SIGTERM, 128 + signal.SIGTERM),
}


def close(command, action):
    """The exit code, and what went wrong with the terminal."""
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
    before, seen = termios.tcgetattr(slave), b""

    def read_until(text):
        nonlocal seen
        deadline = time.monotonic() + 10
        while text not in seen and time.monotonic() < deadline:
            if select.select([master], [], [], 0.1)[0]:
                seen += os.read(master, 65536)
        return text in seen

    with tempfile.TemporaryDirectory() as home:
        # The size in the environment is older than the terminal's own.
        env = {"HOME": home, "QUOTACORE_HOME": home, "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "TERM": "xterm",
               "COLUMNS": "9", "LINES": "3", "PYTHONPATH": str(REPO), "PYTHONDONTWRITEBYTECODE": "1"}
        process = subprocess.Popen([*command, "status", "--watch", "30"], stdin=slave, stdout=slave, stderr=slave, env=env,
                                   start_new_session=True, preexec_fn=lambda: fcntl.ioctl(0, termios.TIOCSCTTY, 0))
        try:
            checks = {"the panel was not drawn": read_until(b"q closes"),
                      "the panel used the old size": b"quotacore write" in seen}
            if isinstance(action, bytes):
                os.write(master, action)
            else:
                process.send_signal(action)
            code = process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            code = "timeout"
        finally:
            process.kill()
            process.wait()
    checks["the screen was not restored"] = read_until(b"\x1b[?25h\x1b[?1049l")
    checks["the keyboard was not restored"] = termios.tcgetattr(slave) == before
    os.close(slave)
    os.close(master)
    return code, [problem for problem, is_fine in checks.items() if not is_fine]


def main(binary):
    failed = 0
    for core, command in {"python": [sys.executable, "-m", "quotacore"], "rust": [binary]}.items():
        for name, (action, expected) in CASES.items():
            code, problems = close(command, action)
            if code != expected:
                problems.append(f"exit code {code}, expected {expected}")
            failed += bool(problems)
            print(f"{core}, {name}: {'; '.join(problems) or 'ok'}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(str(Path(sys.argv[1]).resolve())))
