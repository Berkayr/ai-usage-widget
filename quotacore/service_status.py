"""Opt-in, anonymous Statuspage checks shared by collector processes."""
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPException, HTTPSConnection
import json
import os
import subprocess
import sys
import threading
import time

from .paths import atomic_json, data_path, desktop_settings, file_lock, read_json_store, setting_enabled
from .providers.common import read_response

HOSTS = {
    "claude": "status.claude.com", "anthropic_admin": "status.claude.com",
    "codex": "status.openai.com", "openai_admin": "status.openai.com",
    "copilot": "www.githubstatus.com",
}
INTERVAL = 600


def parse_indicator(payload):
    status = payload.get("status") if isinstance(payload, dict) else None
    indicator = status.get("indicator") if isinstance(status, dict) else None
    return indicator if indicator in ("minor", "major", "critical", "maintenance") else None


def fetch_indicator(host, connection=HTTPSConnection):
    try:
        client = connection(host, timeout=5)
        try:
            client.putrequest("GET", "/api/v2/status.json", skip_accept_encoding=True)
            client.putheader("User-Agent", "AI Usage")
            client.endheaders()
            with client.getresponse() as response:
                if response.status == 200:
                    return parse_indicator(json.loads(read_response(response)))
        finally:
            client.close()
    except (OSError, HTTPException, ValueError, RecursionError):
        return None
    return None


def _hosts(providers):
    return list(dict.fromkeys(HOSTS[p["id"]] for p in providers
                              if p["id"] in HOSTS and p["state"] not in ("DISABLED", "NOT_INSTALLED")))


def _cache():
    try:
        return read_json_store(data_path("service-status.json"))
    except (OSError, ValueError, RecursionError):
        return {}


def _fresh(entry, now):
    stamp = entry.get("checked_at") if isinstance(entry, dict) else None
    return type(stamp) in (int, float) and now - INTERVAL < stamp <= now


def attach_cached_status(providers):
    cache = _cache()
    now = time.time()
    for provider in providers:
        provider.pop("service_status", None)
        if provider["state"] in ("DISABLED", "NOT_INSTALLED"):
            continue
        entry = cache.get(HOSTS.get(provider["id"]))
        if _fresh(entry, now) and parse_indicator({"status": entry}):
            provider["service_status"] = entry


def _refresh_cache(hosts):
    path = data_path("service-status.json")
    with file_lock(path):
        cache = _cache()
        now = time.time()
        due = [host for host in hosts if not _fresh(cache.get(host), now)]
        if not due:
            return False
        for host in due:
            cache[host] = {"checked_at": now, "indicator": None}
        # Claim before network I/O so another process cannot repeat the same request.
        atomic_json(path, cache)
    with ThreadPoolExecutor(max_workers=len(due)) as pool:
        indicators = dict(zip(due, pool.map(fetch_indicator, due)))
    with file_lock(path):
        cache = _cache()
        for host, indicator in indicators.items():
            entry = cache.get(host)
            if isinstance(entry, dict) and entry.get("checked_at") == now:
                entry["indicator"] = indicator
        atomic_json(path, cache)
    return True


def attach_service_status(providers):
    try:
        _refresh_cache(_hosts(providers))
        attach_cached_status(providers)
    except OSError:
        return


def refresh_snapshot_status(hosts):
    try:
        if not _refresh_cache([host for host in hosts if host in HOSTS.values()]):
            return
        path = data_path("snapshot.json")
        with file_lock(path):
            if not setting_enabled(desktop_settings(), "status_badge", "enabled"):
                return
            snapshot = read_json_store(path)
            providers = snapshot.get("providers")
            if not isinstance(providers, list) or not all(isinstance(p, dict) and "id" in p and "state" in p for p in providers):
                return
            before = [p.get("service_status") for p in providers]
            attach_cached_status(providers)
            if before != [p.get("service_status") for p in providers]:
                atomic_json(path, snapshot)
    except (OSError, ValueError, RecursionError):
        return


def _launch_worker(hosts):
    detached = ({"creationflags": subprocess.DETACHED_PROCESS | subprocess.CREATE_NEW_PROCESS_GROUP}
                if os.name == "nt" else {"start_new_session": True})
    command = [sys.executable, "-X", "utf8", "-m", "quotacore.service_status", *hosts]
    worker = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, **detached)
    threading.Thread(target=worker.wait, daemon=True).start()


def schedule_status_refresh(providers):
    cache, now = _cache(), time.time()
    due = [host for host in _hosts(providers) if not _fresh(cache.get(host), now)]
    if due:
        try:
            _launch_worker(due)
        except OSError:
            return


if __name__ == "__main__":
    if setting_enabled(desktop_settings(), "status_badge", "enabled"):
        refresh_snapshot_status(sys.argv[1:])
