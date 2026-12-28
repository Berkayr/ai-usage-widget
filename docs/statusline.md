# Claude Code statusline and terminal status

## Setup

The DEB and RPM packages install the `quotacore` CLI. An AppImage desktop installation requires a separate CLI setup for terminal integrations. Install the Python module in a virtual environment as described in the [packaging guide](../packaging/README.md), then use its absolute interpreter path (for example, `/absolute/path/to/.venv/bin/python -m quotacore`) in the examples below. The same goes for Windows: the Python inside the `with-python` installers serves only the app.

Add the following entry to `~/.claude/settings.json`. Use a Python environment that can import `quotacore` from Claude Code's working directory.

```json
{"statusLine": {"type": "command", "command": "python3 -m quotacore statusline", "refreshInterval": 30}}
```

On Windows, use `py -3 -m quotacore statusline` as the command. The DEB and RPM packages install a launcher, so use `quotacore statusline` there. Claude Code supplies the statusline JSON on stdin. The command displays fresh usage for each Claude window supplied by Claude Code and falls back to the local snapshot for windows missing from stdin. It also writes the same local observation as `quotacore hook claude`, so one command handles both jobs.

### Keep an existing statusline

Pass the existing executable and arguments as a JSON array with `--chain-cmd`. The command receives the original input and its output appears first.

```json
{
  "statusLine": {
    "type": "command",
    "command": "python3 -m quotacore statusline --chain-cmd '[\"python3\",\"/absolute/path/to/statusline.py\"]'",
    "refreshInterval": 30
  }
}
```

For a trusted pipeline or shell expression, pass it with `--chain-shell`. The exit code of the chained command is ignored: what it printed is shown also when it failed, and the usage line follows either way. Quota reads use local files. A chained command has its own runtime and access.

## Layout and options

- `compact` (default) displays session and weekly usage with the earliest time to limit beside its window.
- `full` includes all available segments on one line by default.
- `two-line` puts model, session, and pace on the first line. Weekly usage, context, and other providers go on the second line when available. The limit countdown goes on the line for its window.

```text
CL 38% 3h49 · ~1h18m · W 72%
CL 30% 2h59 · W 60% ~2d00h
```

Forecasts and reset countdowns of 24 hours or more use days and whole hours, such as `2d16h`. After a window's reset time passes, the displayed usage is estimated at `~0%` and its forecast is hidden until a fresh window is available. Stored forecasts are also hidden when the snapshot, or the quota reading behind the forecast, is more than 10 minutes old.

```sh
python3 -m quotacore statusline --preset full --segments model,session,limit,context --width 60 --no-color
```

| Segment | Display |
| --- | --- |
| `model` | Claude Code model name from stdin |
| `session` | Five-hour usage and time until reset |
| `limit` | Earliest projected exhaustion across the displayed Claude windows. A standalone weekly forecast shows `W ~2d00h`, and a scoped forecast uses its model pool label. Hidden when neither window is projected to exhaust before reset |
| `pace` | Difference from the elapsed share of the quota window, such as `⇡8%` ahead or `⇣5%` behind. Uses the session forecast when available |
| `weekly` | Seven-day usage |
| `context` | Context window usage from stdin |
| `others` | Usage for other providers with quota data and visible windows |

Limits you hid in the widget are left out, including Claude's own: a provider hidden under **Settings → Providers → Provider layout**, or a pool set to **Hide** under **Limits and pools**. The model and context segments stay. The same choices apply to `quotacore status` and the panel below. `quotacore bar` follows only the pool choices; pick its providers with `--providers`.

Use `--ascii` for ASCII arrows and separators. `--width N` defaults to `COLUMNS` when set and drops lower-priority segments first; it does not cut the output of a chained command. Percentages use green below 50%, yellow from 50%, and red from 80%. Set `NO_COLOR` or pass `--no-color` to disable ANSI color.

For persistent options, put `statusline.json` beside `snapshot.json` in the [collector state directory](architecture.md#file-locations):

```json
{"preset": "full", "segments": ["model", "session", "limit", "weekly"], "color": true}
```

Explicit flags override file settings. `--preset` replaces only the saved preset, so a saved `segments` list still decides what is shown; pass `--segments` as well to change it once. Invalid configuration uses the defaults and displays `!cfg` when space permits.

## Quota panel in a terminal

`quotacore status --panel` prints every visible limit with a usage bar, its reset countdown and its projected time to limit. `quotacore status --watch` keeps that panel open and redraws it from the stored snapshot every 5 seconds, or every `SECONDS` with `--watch SECONDS`. Press `j` or `k` to page through limits that do not fit on the screen (a page that continues a provider repeats its name), and `q`, Esc or Ctrl+C to close it.

```text
Claude Code · Pro
  5 hour  ███████░░░░░░░░░░░░░   34%  resets 2h39 · limit in ~1h18m
  7 day   ████████████░░░░░░░░   61%  resets 1d14h

OpenAI Codex · Plus · cached 12m ago
  5 hour  ██░░░░░░░░░░░░░░░░░░    8%  resets 3h27
```

The panel never contacts a provider. It follows the providers and pools hidden in the widget and **Hide account details**. Enable **Settings → General → Widget content → Show local reset time** and save to replace countdowns with local clock times in both terminal panel modes. For example, `resets 14:30 +0200` means today at 14:30 UTC+02:00; other days include the full date. The offset distinguishes repeated clock times during daylight saving changes. Expired limits show `awaiting refresh`. A running panel picks up the saved setting on its next redraw. `--no-color`, `--ascii` and `--width N` work as they do for the statusline, but the panel ignores `COLUMNS`: give it a width when you save or pipe it, as in `quotacore status --panel --width 60 > quota.txt`. `--watch` needs a terminal.

To open it as a small menu over any tmux session, bind a key in `~/.tmux.conf`. The first line is for DEB and RPM packages, the second for a virtual environment. Keep the inner quotes when the path has spaces:

```tmux
bind u display-popup -E -w 72 -h 20 'quotacore status --watch'
bind u display-popup -E -w 72 -h 20 '"/absolute/path/to/.venv/bin/python" -m quotacore status --watch'
```

## tmux, Starship, and Zellij

`quotacore status --line` reads only the stored snapshot and prints one entry per enabled provider that is not hidden in the widget. Each entry displays the primary visible quota window and its stored limit countdown when available. For example, a Gemini window past its reset time displays `GM ~0%`. `quotacore status --json` prints an array with `provider`, `window`, `used`, `resets_at`, and `forecast` for each window that the provider does not hide by default. Limits hidden in the widget stay in the array, so scripts keep working, and carry `"hidden": true`. A rolled window with a known usage value reports `used: 0` and `forecast: null`. Use either command in a terminal status plugin.

For tmux, add the following to `~/.tmux.conf`:

```tmux
set -g status-interval 30
set -g status-right '#(quotacore status --line)'
```

With a virtual environment, use `'#("/absolute/path/to/.venv/bin/python" -m quotacore status --line)'`.
