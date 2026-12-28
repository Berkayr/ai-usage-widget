# Quota pacing

`py -3 -m quotacore pace` collects a fresh snapshot and prints each provider's pacing profile (`SAVE`, `NORMAL`, `SPARE`, `LAST_CALL`, or `UNKNOWN`) with window usage, schedule gap, reset time, and projected unused quota. Use `--line` for one compact line, `--json` for machine-readable output, `--from-file PATH` to evaluate a saved snapshot, or `--no-log` to skip the JSONL run log.

Optional pacing ceilings can be set in `pace.json` beside `snapshot.json` in the quotacore data directory:

```json
{"ceilings": {"codex": 90, "gemini": 100, "claude": 90}, "max_age_minutes": 30}
```

Recent stale snapshots remain usable up to `max_age_minutes`; older or undated stale data is reported as `UNKNOWN`. Expired windows are treated as reset, with zero usage for the new period.

Other providers default to a 90% ceiling. Live pace runs append compact records to `pace-log.jsonl`; profile history is stored in `pace-state.json` to preserve SPARE hysteresis.

History is private (Unix 0600) and pruned to 30 days and 1 MiB on each logged run. With live collection, `--no-log` skips the run log and still saves profile state for hysteresis. `--from-file` can read local pacing inputs, but does not collect or write the run log or profile state, even without `--no-log`. It cannot be combined with `--purge`.

Eligible windows in `pace --json` also include a forecast. It uses the earliest fresh sample from the previous 90 minutes in the same reset period when usage rose by at least 1 percentage point over at least 10 minutes. Otherwise it uses the window average once enough of the window has elapsed. Windows of a day or longer need at least 24 hours for the average. Forecast pace uses the full quota as its baseline. The pacing profile and gap use the configured ceilings.

Snapshot and Claude observation writes retain up to eight days and 512 KiB of samples in the private `usage-samples.jsonl` file. `quotacore pace --purge` removes the run log, pacing state, usage samples and the saved [daily quota peaks](configuration.md#quota-history-and-export) without collecting. To keep the peaks, first run `quotacore history --export json --out FILE`. Retention runs on writes. See the [security model](security-model.md#local-storage) for local storage details.
