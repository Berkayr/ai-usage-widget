# Security model

AI Usage runs as the current user. Do not run it elevated. It reads quota
metadata and, after provider selection, may use existing credentials to retrieve
usage or balances. The collector does not request model completions. Optional Claude history opens local
Claude Code conversation logs to extract usage metadata after explicit permission;
message content is not retained or transmitted. There is no application telemetry, analytics, developer upload,
background update check, or remote webview content in the product code.
Third-party tools retain their own networking and telemetry behavior.

## Consent and diagnostics

A new installation starts with every provider disabled. The shared **Choose what
to track** screen lists access disclosures and unchecked choices across all 17
themes. **Start** persists the choices; only selected providers can then collect.
The same controls remain in settings. CLI users run `quotacore init` (interactive)
or `quotacore configure claude codex` (explicit selection). See
[collector configuration](configuration.md#collector-configuration) for how to
disable every provider. Existing configurations retain their explicit provider
entries. Providers introduced by an upgrade default disabled.

Before consent, detection checks directory/file existence and executable paths;
it never opens credential contents, runs provider CLIs, or sends provider
requests. An API provider may be marked detected when a shared secrets file
exists, even if that file contains only the other provider's key. Detection is
an availability hint, not an account check.

The widget starts a local Python collector on startup and every 300 seconds.
With no consent this writes disabled records without calling provider readers.
`doctor` shows cached diagnostics and resolved Python/module/CLI paths without
provider access. `doctor --live` reads **enabled** providers only. Passive panel
readers use the saved snapshot. Explicit `refresh-gemini`, hooks and `key set`
are independent user-invoked operations; they do not silently enable providers.

Implementation: [configuration](../quotacore/paths.py),
[CLI and collection](../quotacore/__main__.py),
[disclosures](../quotacore/consent.py),
[shared provider controls](../app/src/themes/shared/providers.js).

The Linux [command queue](plans/queue.md) reads the saved quota snapshot. Its
opt-in worker executes user-supplied argument vectors with the current user's
permissions and no shell interpreter. The queue directory and files are private
to that UID, with ownership checks before use. Processes with the same UID
share this trust boundary. Settings can request a read-only summary of job
metadata and exit codes through a fixed command.

## Credentials and destinations

| Provider | What is read or executed after selection | Credential destination |
| --- | --- | --- |
| Claude | `~/.claude/.credentials.json`; fallback quota observations and `~/.claude.json` cached usage | Access token to `api.anthropic.com`; no refresh-token exchange, credential-file writes or keychain access |
| Codex | `codex app-server`; JSON-RPC `initialize`, `initialized`, `account/rateLimits/read` | The installed CLI manages credentials, endpoints and possible renewal; this adapter does not directly open `auth.json` |
| Gemini/agy | Passive reads of local `gemini-kota.json`; explicit `refresh-gemini` runs `agy -p /usage --output-format json` | CLI-managed credentials and endpoints only on explicit refresh; passive reads make no network requests |
| Copilot | `gh auth token` stdout, kept in process memory | Token to `api.github.com` |
| OpenRouter | `OPENROUTER_API_KEY`, otherwise `openrouter` in local `secrets.json` | Key to `openrouter.ai` |
| DeepSeek | `DEEPSEEK_API_KEY`, otherwise `deepseek` in local `secrets.json` | Key to `api.deepseek.com` |
| Z.ai | `ZAI_API_KEY`, otherwise `zai` | Key to `api.z.ai` |
| Moonshot | `MOONSHOT_API_KEY`, otherwise `moonshot` | Key to `api.moonshot.ai` |
| SiliconFlow | `SILICONFLOW_API_KEY`, otherwise `siliconflow` | Key to `api.siliconflow.cn` |
| OpenAI Admin | `OPENAI_ADMIN_KEY`, otherwise `openai_admin` | Admin key to `api.openai.com` |
| Anthropic Admin | `ANTHROPIC_ADMIN_KEY`, otherwise `anthropic_admin` | Admin key to `api.anthropic.com` |
| JetBrains | Quota XML in the platform JetBrains config directory | No credential read or network request |

Direct provider HTTP calls are bodyless GETs to these fixed HTTPS URLs:

| Endpoint | Headers carrying credentials / request identity |
| --- | --- |
| `https://api.anthropic.com/api/oauth/usage` | `Authorization: Bearer …`, `anthropic-beta: oauth-2025-04-20`, `User-Agent: quotacore/0.1` |
| `https://api.github.com/copilot_internal/user` | `Authorization: Bearer …`, `Accept: application/json`, `User-Agent: quotacore/0.2` |
| `https://openrouter.ai/api/v1/key` | Same common headers |
| `https://openrouter.ai/api/v1/credits` | Same common headers |
| `https://api.deepseek.com/user/balance` | Same common headers |
| `https://api.z.ai/api/monitor/usage/quota/limit` | Bearer key |
| `https://api.moonshot.ai/v1/users/me/balance` | Bearer key |
| `https://api.siliconflow.cn/v1/user/info` | Bearer key |
| `https://api.openai.com/v1/organization/costs` | Bearer organization admin key |
| `https://api.anthropic.com/v1/organizations/cost_report` | Admin key and `anthropic-version` |

[Provider adapters](../quotacore/providers/) reject HTTP redirects. They use normal
system TLS verification, including the user's configured trust store and proxy
environment; there is no certificate pinning. Each direct request has a 15-second
timeout and a 1 MiB response limit before JSON decoding. Codex/agy/gh may use
services or proxies configured in those tools; their indirect traffic is outside
this app's fixed-endpoint boundary.

## Optional provider status and account redaction

**Show service status badges** defaults off. After saving the opt-in, quota
collection can also check `https://status.claude.com/api/v2/status.json`,
`https://status.openai.com/api/v2/status.json` and
`https://www.githubstatus.com/api/v2/status.json` for the corresponding enabled
providers. Each HTTPS GET uses system TLS verification, a five-second timeout
and a 1 MiB response limit. Requests send the standard Host header and a
generic `User-Agent: AI Usage`. They carry no cookies, credentials or account
identifiers and follow no redirects. A local `service-status.json` cache limits
attempts, including failures, to one per site per ten minutes across collectors.
Status requests run in a background process after quota publication. Failures
suppress the badge. A badge opens a fixed public status page in the system
browser when selected.

**Hide account details** also defaults off. It redacts display data for the
widget, tray popup, tooltips, Settings preview and terminal output. The display
suppresses plan text and uses generic names for provider-supplied quota labels.
`quotacore status --json` sets `account` to null, and `status --line` keeps
its plain-text format. Shared quota history exports use locally keyed, opaque
window and pool identifiers while privacy is on. The original measurements and
provider labels can remain in private local state, including the snapshot and
pace log.

## Local storage

`key set` reads stdin and saves **unencrypted plaintext** keys in `secrets.json`.
No operating-system credential vault or encryption is provided. Environment keys
take precedence. The dependency-free [privacy helper](../quotacore/privacy.py)
applies Unix mode 0600, or a protected Windows DACL granting file access only to
the current user's SID. Atomic temporary files receive this restriction **before**
secret contents are written; failure aborts the save. Administrators can still
take ownership, and malware running as the same user can read these files.

| Written locally | Contents / purpose |
| --- | --- |
| `config.json` | Provider consent, enabled flags, display ordering, interval |
| `secrets.json` | Optional OpenRouter, DeepSeek, Z.ai, Moonshot, SiliconFlow, OpenAI Admin and Anthropic Admin keys and notification webhook URL, plaintext |
| `notification-state.json`, `notification-state.backup.json`, `notification-delivery.json` | Optional notification rule state, delivery queue and failure timestamps, private local files |
| `snapshot.json` | Plan labels, usage/balances, reset/capture times, source, state, error summaries |
| `history-export.key` | Local key used to derive opaque identifiers in private history exports |
| `claude-observation.json`, `gemini-kota.json` | Quota fields extracted from explicitly supplied hooks or Gemini refresh |
| `pace-log.jsonl`, `pace-state.json` | Usage timing, percentages, profiles, reset events and pacing state |
| `usage-samples.jsonl` | Observation time, provider and window IDs, quota percentage and reset time, plus local daily quota peaks and sample counts |
| `queue/jobs.json` | Linux command arguments, working directories, quota conditions, dispatch state and exit codes in plaintext |
| `settings.json`, `window.json` | Widget appearance, taskbar preferences and geometry |
| Webview local storage | Theme/display preferences |

Collector files are under the user's state/config directories; widget settings
are under the user's platform config directory. Windows defaults stay inside the
user profile (`LOCALAPPDATA` / platform config). `QUOTACORE_HOME`, XDG variables
and other documented overrides are explicit relocation controls. Unix JSON files
and both JSONL histories are saved as 0600; native settings/geometry writes also restrict
existing files before truncation. Windows native appearance settings inherit
profile permissions; Python JSON and JSONL files receive the restricted DACL above.

Pace history retains at most 1 MiB and records from the last 30 days, pruning on
each logged run without keeping backup copies. The usage sample file retains at
most 512 KiB and eight days of raw samples, plus up to 512 KiB and 180 local
days of daily quota aggregates. Snapshot and Claude observation writes prune the file.
`pace --purge` removes both JSONL files and pace state without collecting.
`--no-log` skips the pace run log and still updates profile state. Expired records are not removed while the app is idle. Deleting
files is not secure erasure. Snapshots and diagnostics are private metadata;
error truncation is not a general secret-redaction guarantee.

Implementation: [atomic files](../quotacore/paths.py),
[pace history](../quotacore/history.py), [forecast samples](../quotacore/forecast.py), [native writes](../app/src-tauri/src/lib.rs).

## Optional token usage history

**Read Claude Code logs** defaults off. Saving this permission in History settings
(or explicitly running `quotacore local-history on`) enables reading JSONL files
under Claude Code's local projects directory. The standalone `quotacore history`
command is an explicit one-time read, independent of the saved permission.
The parser opens log records, selects assistant usage metadata and aggregates
tokens, model names, day/hour, inferred machine types and estimated API prices.
Message content is not kept or transmitted. Source logs are not modified.
There is no separate token-history database: aggregates travel in the local
`snapshot.json` and are private metadata. This differs from the separate pacing
log and its purge command described above.

Claude history covers locally available logs within the parser's 180-day window,
not all account activity. Synced logs can include other computers; machine types
are inferred from paths, so two machines of the same type cannot be separated.
Disabling permission stops future reads; refreshing replaces the previous
snapshot. Hiding history in the widget alone does not revoke log access.
**Read Antigravity CLI logs** is a separate permission, also off by default
(`quotacore local-history on --provider gemini`; one-time read: `quotacore
history --provider gemini`). It opens the SQLite conversation databases under
`~/.gemini/antigravity-cli/conversations` read-only and keeps only token counts,
model names and times. The format is unofficial and may break; unreadable
records are skipped, and no history is shown if nothing can be read. No prices
are estimated.

**Read Codex session logs** defaults off. Saving it in History settings
(or running `quotacore local-history on --provider codex`) lets the collector
open rollout JSONL files in `sessions` and `archived_sessions` under
`$CODEX_HOME` and `~/.codex`. The files can contain prompts and responses.
The collector selects token-count events and retains only aggregate daily and
hourly counts in the private snapshot. It leaves source files untouched and
keeps conversation text out of the snapshot and network requests. Account daily
totals are available through the Codex CLI independently of this permission.
Local totals fill gaps in the account series and are labeled in the widget.
Turning permission off stops collector rollout reads and the next snapshot
refresh clears the previous local aggregates.

Implementation: [local parser](../quotacore/local_history.py),
[Claude adapter](../quotacore/providers/claude.py),
[Gemini adapter](../quotacore/providers/gemini.py),
[Codex parser](../quotacore/codex_history.py),
[Codex adapter](../quotacore/providers/codex.py).

## Processes and hooks

The native app loads quotacore only from its packaged resource directory on
Windows and Linux (debug source builds may use the checkout). `PYTHONPATH` is set
to that directory; the old `QUOTACORE_PYTHONPATH` module override is not used by
the native app. Interpreter selection is `QUOTACORE_PYTHON` (an executable path,
without arguments), then embedded Python, then system Python 3.10+. Versions are
probed with `--version` under a five-second deadline; no failed collection is
retried with another interpreter. Explicit invalid overrides and damaged bundled
runtimes are errors. About / Diagnostics runs passive `doctor` and displays the
selected runtime source, interpreter path and version. Direct CLI launches report
`direct`. Diagnostics contain private paths; do not attach them unredacted.

Windows with-Python builds include python.org's official AMD64 embeddable Python
3.13.17. The URL and SHA-256 are pinned in
[`scripts/python-runtime.json`](../scripts/python-runtime.json), matching the
[official release page](https://www.python.org/downloads/release/python-31317/)
and its published Sigstore message digest. Build scripts reject a digest mismatch
before extraction; Windows also requires valid Python Software Foundation
Authenticode signatures on python.exe and python313.dll. The PSF license travels
with the runtime. This pin must be reviewed for upstream security updates before
release; Python 3.13.18 is source-only and has no official embeddable binary.

`python313._pth` includes only the standard-library zip, runtime directory and
parent application resource directory; `import site` remains disabled. The native
collector disables `site` for system interpreters too, removes `PYTHONHOME`, and
runs from the resource directory. No user site-packages are installed or needed:
quotacore uses only the standard library. Runtime binaries remain ordinary
upstream files: no PyInstaller/Nuitka onefile executable, runtime self-extraction,
first-launch download or privilege elevation. Linux uses the host Python security
updates; deb/rpm require 3.10+ and AppImage gives installation guidance. Windows
slim omits Python entirely. Both Windows editions embed Microsoft's WebView2 bootstrapper, which downloads WebView2 from Microsoft during setup only if it is missing.

Host interpreters, explicit runtime overrides, provider executables, PATH,
library and proxy environment are trusted local inputs. Selecting an interpreter
is not a sandbox for a malicious executable. The Python install-manager automatic
installation flags are disabled on child processes.

The [native collector runner](../app/src-tauri/src/collector.rs) has a 120-second
deadline, a 1 MiB stdout limit and generic UI errors (raw stderr is discarded).
It isolates the process tree in a Unix process group or Windows Job Object with
kill-on-close, and cleans it up on completion or timeout. Provider CLIs also have
adapter deadlines (Codex 20s, gh 10s, explicit agy refresh 45s). Provider CLI
capture sizes are not all bounded independently; the direct HTTP and native
collector-output limits do not impose an operating-system memory limit on a
third-party CLI. Windows `.cmd` Codex shims explicitly invoke `cmd.exe`; normal
native commands use argument arrays. No provider response generates a command.

[Status-line hooks](../quotacore/hooks.py) extract quota fields from stdin and do
not modify Claude/Gemini settings. Hook input is limited to 1 MiB. Optional
`--chain-cmd '["program","argument"]'` (alias `--chain`) uses `shell=False`.
Only explicit `--chain-shell 'command'` invokes a shell. Both forward the complete
original hook input to the user-selected command: choose commands you trust.
Runtime is limited to 5 seconds and stdout to 64 KiB; stderr is discarded. Unix
chains are cleaned up as a process group. On Windows hook timeout terminates the
direct child; arbitrary commands may detach descendants. Hooks are explicit
user configuration, not installed or activated automatically.

## Desktop and webview

Start at login is an explicit toggle: only this application's HKCU Run value
(Windows), or per-user autostart desktop entry (Linux), is added/removed.
Executable paths are quoted. No startup entry is created by installation tests.

The optional Windows taskbar strip creates no GUI thread/window/hook while off.
Enabling starts its GUI thread; disabling ends it, calls `UnhookWinEvent` and
destroys its tooltip and strip window. `SetWinEventHook` listens only for Explorer
location changes, filtered to its PID with `WINEVENT_OUTOFCONTEXT` and
`WINEVENT_SKIPOWNPROCESS`. It does not capture keys or inject code into Explorer.
The transparent topmost, non-activating window draws quota text without stealing
focus. GDI/GDI+ draw the strip; registry reads obtain the system theme.
See [taskbar lifecycle](../app/src-tauri/src/taskbar.rs) and
[Windows autostart](../app/src-tauri/src/autostart.rs).

Linux optionally loads `libgtk-layer-shell.so.0` for compositor-supported
placement. Its library search environment must be trusted. Bundled constant JS
coordinates focus/placement; it is not generated from provider content.

The production frontend is bundled locally. CSP restricts resources and IPC.
No generic filesystem, shell or opener plugin is enabled, but specific native
commands can collect data, save settings and change autostart. Snapshot text is
escaped; state classes use a fixed allowlist through the
[shared safety helper](../app/src/themes/shared/safety.js). Treat snapshots as
private local data even though renderer injection is defended against.

## Releases and verification

External GitHub Actions are pinned to full commit SHAs, Rust has a fixed version,
and release Cargo builds require `--locked`. Release-please explicitly dispatches the installer workflow at the released
tag, using a narrowly scoped job permission.
Dependabot proposes Actions/npm/Cargo/pip updates. Installer builds request
GitHub artifact provenance attestations. This requires GitHub attestation support
for the repository/plan; YAML validation alone does not prove a release ran or
was attested. Verify an actual installer against its repository's attestation
before trusting it. SHA-256 checksums detect modification but do not authenticate
the publisher. Authenticode signing and SmartScreen/antivirus reputation have
not been established by these changes.

AUR recipes remain unpublished drafts with deliberately invalid checksum
placeholders. Follow the [packaging release gate](../packaging/README.md) before
publishing. Documentation screenshots use only fictional fixtures and keep the
browser sandbox enabled by default; `SCREENSHOT_NO_SANDBOX=1` is an explicit
restricted-development override, never an application startup flag.

Reproduce local boundary checks with fictional data:

```sh
python3 -m unittest discover -s tests
node tests/render-security.mjs
cd app
npm run build
npx tauri build --debug --no-bundle
cd src-tauri
cargo test --lib collector::tests --locked
cargo check --target x86_64-pc-windows-gnu --locked
```

Do not attach raw diagnostics, credentials, snapshots or hook input to issues.
Use [SECURITY.md](../SECURITY.md) for private reporting. These tests do not replace
Windows runtime lifecycle/ACL testing, release attestation verification or an
up-to-date dependency vulnerability scan.

## For AI reviewers

- [Collection](../quotacore/__main__.py) requires provider selection; new providers default off.
- [Detection and doctor](../quotacore/__main__.py) avoid credential contents; live diagnosis is explicit and respects disabled providers.
- [Direct HTTP](../quotacore/providers/common.py) uses fixed HTTPS GET endpoints, rejects redirects and bounds response size.
- [Claude](../quotacore/providers/claude.py) never renews tokens or writes provider credentials; Codex/agy delegate authentication to their CLIs.
- [Keys](../quotacore/privacy.py) are plaintext with Unix 0600 / current-user Windows DACLs, not encrypted vault storage.
- [History](../quotacore/history.py) is local, bounded and purgeable; snapshots still contain private usage metadata.
- [Hooks](../quotacore/hooks.py) use argv by default; only explicit shell chaining runs a shell and all chains receive raw stdin.
- [Native collection](../app/src-tauri/src/collector.rs) has deadlines, bounded stdout and process-tree cleanup.
- [Renderers](../app/src/themes/shared/safety.js) escape text and allowlist state classes in every theme.
- [Windows strip](../app/src-tauri/src/taskbar.rs) observes Explorer location events only when enabled; no keylogging or injection.
- [Release builds](../.github/workflows/build.yml) pin external actions and request provenance; signing and AV reputation remain unverified.

### Optional daily quote

Off by default. When on, AI Usage contacts en.wikiquote.org (and wikidata.org) once a day. No account or identifiers are sent.

`quotacore quote --mode mixed --json` explicitly opts into a daily fetch. All modes share `quote-cache.json` in the state directory, including a failed-attempt date to avoid retries until tomorrow. Offline results retain their original date. The daily round batches twelve same-date Wikiquote pages and one Wikidata sitelink lookup; it is at most two HTTP requests, with no redirects, cookies or credentials. Born/died modes fall back to the daily pick when no verified anniversary exists. Source and CC BY-SA 4.0 attribution are accessible from every shape. Pill uses a quote button and full-text dialog because its quota strip has no space for a readable quote.
