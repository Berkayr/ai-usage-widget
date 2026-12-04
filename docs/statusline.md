# Claude Code statusline and terminal bars

`quotacore statusline` prints one line, for example `5h 42% · 7d 61% · codex 12%`. It reads Claude Code's `rate_limits` from standard input and fills missing readings from the local `snapshot.json`. Codex and Gemini use the snapshot and show their main session window, or the main weekly window if only that window is available. The command performs no collection and writes no files.

With `quotacore` on your PATH, add this entry to `~/.claude/settings.json` (merge it into your existing settings).

```json
{
  "statusLine": {
    "type": "command",
    "command": "quotacore statusline --provider claude,codex --no-color"
  }
}
```

Deb and rpm packages include the launcher. For a CLI-only install from a checkout, use `python3 -m pip install .` in your virtual environment. Claude Code can use the full path to that environment's launcher if it cannot find `quotacore` on PATH. From the repository root, `python3 -m quotacore statusline` also works. On Windows the module can be run with `py -3 -m quotacore statusline`.

- `--provider claude,codex,gemini` selects providers in the given order and is the default.
- `--format plain` is the default. `--format json` returns `text`, `stale` and the selected providers with their displayed windows. Unknown percentages are `null` in JSON.
- `--format powerline` replaces dots with Powerline separators. It uses ANSI colors for elevated usage on a terminal. `--no-color` or `NO_COLOR` disables ANSI colors. Redirected output contains no ANSI colors.
- A missing reading is `?`. Cached readings, snapshot or provider timestamps older than ten minutes, and readings past their recorded reset time are marked with `stale` at the end of the line.

A terminal-bar configuration that launches the command without providing input should close stdin, for example `quotacore statusline --provider codex,gemini </dev/null` on Linux. See [configuration](configuration.md) for the snapshot location.
