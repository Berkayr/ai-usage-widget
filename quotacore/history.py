"""Bounded private pace history: at most 1 MiB and 30 days, no backup copies."""
import json
import time
from datetime import datetime
from .paths import atomic_file, file_lock

MAX_BYTES = 1024 * 1024
MAX_AGE = 30 * 86400


def append_history(path, records):
    with file_lock(path):
        _append_history(path, records)


def _append_history(path, records):
    retained = []
    try:
        # Oversize old files are discarded rather than read into memory.
        if path.stat().st_size <= MAX_BYTES:
            for raw in path.read_bytes().splitlines():
                try:
                    line = raw.decode("utf-8")
                    value = json.loads(line)
                    stamp = value.get("generated_at") or value.get("at") or value.get("timestamp")
                    if stamp and datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp() >= time.time() - MAX_AGE:
                        retained.append(line)
                except (ValueError, TypeError, AttributeError, RecursionError, OverflowError, OSError):
                    pass
    except FileNotFoundError:
        pass
    retained.extend(json.dumps({"generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), **r}, ensure_ascii=False, separators=(",", ":")) for r in records)
    output, size = [], 0
    for line in reversed(retained):
        try:
            item = (line + "\n").encode("utf-8")
        except UnicodeEncodeError:
            continue
        if len(item) > MAX_BYTES:
            continue
        if size + len(item) > MAX_BYTES: break
        output.append(item)
        size += len(item)
    with atomic_file(path, "wb") as handle:
        handle.write(b"".join(reversed(output)))
