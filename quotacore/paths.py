"""Platform-aware paths and configuration helpers."""
from __future__ import annotations

import json
import os
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Any

IDS = ("claude", "codex", "gemini", "copilot", "openrouter", "deepseek", "jetbrains", "zai", "moonshot", "siliconflow", "openai_admin", "anthropic_admin")
DEFAULT_ORDER = list(IDS)
# Providers with an opt-in local log history permission.
HISTORY_PROVIDERS = ("claude", "codex", "gemini")


def home_dir() -> Path:
    override = os.environ.get("QUOTACORE_HOME")
    if override:
        return Path(override).expanduser()
    if os.name == "nt":
        return Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local")) / "quotacore"
    return Path(os.environ.get("XDG_STATE_HOME") or (Path.home() / ".local" / "state")) / "quotacore"


def config_dir() -> Path:
    override = os.environ.get("QUOTACORE_HOME")
    if override:
        return Path(override).expanduser()
    if os.name == "nt":
        return Path(os.environ.get("LOCALAPPDATA") or (Path.home() / "AppData" / "Local")) / "quotacore"
    return Path(os.environ.get("XDG_CONFIG_HOME") or (Path.home() / ".config")) / "quotacore"


def data_path(name: str) -> Path:
    return home_dir() / name


def load_config(detect: dict[str, bool] | None = None) -> dict[str, Any]:
    path = config_dir() / "config.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(data, dict):
            return normalize_config(data, detect)
    except (OSError, ValueError):
        pass
    result = {"providers": {key: {"enabled": False, "order": i} for i, key in enumerate(DEFAULT_ORDER)},
              "interval": 300, "initialized": False}
    try:
        atomic_json(path, result)
    except OSError:
        pass
    return result


def _config_int(value: Any, default: int) -> int:
    try:
        return int(value)
    except (TypeError, ValueError, OverflowError):
        return default


def normalize_config(data: dict[str, Any], detect: dict[str, bool] | None = None) -> dict[str, Any]:
    source = data.get("providers") if isinstance(data.get("providers"), dict) else {}
    providers = {}
    for key in dict.fromkeys([*DEFAULT_ORDER, *source]):
        item = source.get(key, {})
        if not isinstance(item, dict):
            if key not in IDS:
                continue
            item = {}
        providers[key] = {"enabled": item.get("enabled") is True,
                          "order": _config_int(item.get("order"), len(providers))}
        if key in HISTORY_PROVIDERS and item.get("local_history") is True:
            providers[key]["local_history"] = True
    interval = max(30, _config_int(data.get("interval"), 300))
    # Legacy files omitted initialized; explicit values must be boolean true.
    initialized = data["initialized"] is True if "initialized" in data else bool(source)
    return {"providers": providers, "interval": interval, "initialized": initialized}


def atomic_json(path: Path, data: Any) -> None:
    with atomic_file(path, "w", encoding="utf-8", newline="\n") as handle:
        json.dump(data, handle, ensure_ascii=False, indent=2)
        handle.write("\n")


@contextmanager
def atomic_file(path: Path, mode: str, **kwargs):
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=path.name + ".", suffix=".tmp", dir=str(path.parent))
    try:
        from .privacy import restrict_file
        try:
            restrict_file(Path(temporary))
        except Exception:
            os.close(fd)
            raise
        with os.fdopen(fd, mode, **kwargs) as handle:
            yield handle
            handle.flush()
            os.fsync(handle.fileno())
        for attempt in range(11):
            try:
                os.replace(temporary, path)
                break
            except PermissionError:
                if attempt == 10:
                    raise
                time.sleep(0.1)
    finally:
        try:
            os.unlink(temporary)
        except FileNotFoundError:
            pass
