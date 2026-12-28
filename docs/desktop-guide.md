# Desktop guide

[Project overview](../README.md)

## Install

[Release downloads](https://github.com/Berkayr/ai-usage-widget/releases/latest) · [CI workflow](../.github/workflows/ci.yml) · [MIT](../LICENSE)

| Platform (x64) | Install |
| --- | --- |
| Windows 10/11 | Run the `windows-x86_64-with-python-*_x64-setup.exe` installer. It includes Python. |
| Debian / Ubuntu | In the download folder, run `sudo apt install ./FILE`, with the name of the downloaded `.deb` as `FILE`. |
| Fedora | In the download folder, run `sudo dnf install ./FILE`, with the name of the downloaded `.rpm` as `FILE`. |
| Arch and other Linux distributions | Download the AppImage, make it executable, and run it. If it reports missing FUSE, run `APPIMAGE_EXTRACT_AND_RUN=1 ./FILE`. |

The Windows installers are unsigned, so Smart App Control can block them. Linux needs host Python 3.10+. See the [platform test matrix](#platforms) and [provider setup and limits](providers.md) before enabling real collection. Direct Gemini CLI quota collection is unavailable.

On Linux x64, the installer script selects a release package and checks its SHA-256 checksum:

```sh
curl -fsSL https://raw.githubusercontent.com/Berkayr/ai-usage-widget/main/scripts/install.sh | sh
```

The [packaging guide](../packaging/README.md) lists runtime dependencies, including AppImage requirements. Windows also has an MSI option and slim installers that require Python 3.10+. Install either the EXE or MSI to avoid duplicate entries. Install any provider CLIs your chosen sources require separately.

## Uninstall

Disable **Start at login** in Settings first. Then uninstall the app:

- **Windows 11:** Open **Settings → Apps → Installed apps → AI Usage → Uninstall**. Windows 10 uses **Apps & features**.
- **Debian / Ubuntu:** Run `sudo apt remove ai-usage`.
- **Fedora:** Run `sudo dnf remove ai-usage`.
- **Script-installed AppImage:** Run `curl -fsSL https://raw.githubusercontent.com/Berkayr/ai-usage-widget/main/scripts/install.sh | sh -s -- --uninstall`, or `sh scripts/install.sh --uninstall` from a checkout.
- **Manually downloaded AppImage:** Quit AI Usage and remove the exact AppImage file you downloaded and any launcher you created for that copy. The installer script removes only its own installed files.

To change from a script-installed AppImage to a package, uninstall the AppImage first. While both are installed, the app menu opens the AppImage.

If you removed an AppImage while **Start at login** was on, its entry stays in the autostart settings of your desktop and starts nothing. Delete `~/.config/autostart/ai-usage.desktop` if its `Exec` line names the file you removed.

Uninstalling keeps settings and quota state. To erase them, use the paths in the [configuration guide](configuration.md), including any XDG or `QUOTACORE_HOME` overrides. On a default Linux setup these are `~/.config/ai-usage`, `~/.config/quotacore` and `~/.local/state/quotacore`. The app's WebView may also leave data under `~/.local/share/ai-usage`. If you previously used AI Quota Widget, also remove its `settings.json` and `window.json` from `$XDG_CONFIG_HOME/ai-quota-widget` (normally `~/.config/ai-quota-widget`); otherwise AI Usage imports them again on its next first launch. Remove panel integrations separately from their desktop or bar configuration.

## Quick start

To preview the interface from a source checkout, use Node.js 22.12+ and npm:

```sh
cd app
npm ci
npm run dev
```

Open Vite's displayed URL with `?sample=a1` to see fictional data. For a native source build, follow the [contribution guide](../CONTRIBUTING.md) to set up Rust, Tauri and quotacore, then run `npm run tauri -- dev` in `app`. The [provider guide](providers.md) explains how to set up real quota sources, and the [Linux guide](linux.md) covers panels and placement.

## What you get

- **One view across tools.** Session and weekly windows, percentages and reset countdowns sit together in the [desktop view](store/hero.png).
- **A useful size for your workspace.** Compact rows and detailed cards adapt to the available width.
- **Clear failure states.** Cached and unavailable data remain distinguishable. Missing quota never becomes a reassuring zero.
- **A shared local core.** Desktop and panel readers use the same snapshot, with independent desktop and panel layouts.
- **Optional quota pacing.** The CLI labels usage as SAVE, NORMAL, SPARE, LAST_CALL or UNKNOWN; [pacing documentation](pace.md) explains ceilings and stale-data handling.
- **Time to limit in your terminal.** See quota forecasts in Claude Code and terminal status bars, or open the quota panel with `quotacore status --watch`. [Statusline setup](statusline.md)

## Make it yours

### Six shapes

Choose Portrait, Landscape, Square, Circle, Pill or Strip in **Settings → Shape & Size**. Circle and Pill show up to three selected providers. Square pages through additional providers. The shapes share size presets and provider colors.

In **Providers → Provider layout**, reorder or hide widget rows without disabling collection. A hidden provider also leaves the [terminal status line and panel](statusline.md); to stop collecting it, turn it off instead. Choose a featured provider or None; Portrait supports Top / Bottom placement. Changes preview immediately; **Save** keeps them. See [configuration](configuration.md) for shape-specific behavior.

In **Providers → Limits and pools**, choose **Automatic**, **Show** or **Hide** for any quota pool, turn on **Separate box for each pool** to split model pools into their own cards, or choose **Show everything** so new limits appear by themselves.

### A size for every workspace

Keep a compact row beside your editor or expand into detailed cards. Each theme uses the same local data.

Scale text and spacing together from 50% to 300%, with presets or Ctrl +/− and Ctrl+0. Numbers keep their proportions at every size.

### Find your signal

Every theme includes 12 palettes. In **Colors**, choose **New palette** or **Duplicate**, name it and edit its Dark and Light colors, then **Save**. **Export** copies palette JSON into the transfer field; paste an exported array there and choose **Import** to reuse it. Contrast warnings help flag unreadable combinations. The [native Linux widget](architecture.md#native-widget) offers the palettes you saved but cannot edit them: quit it, change them in `ai-usage --web`, then quit that too.

Choose a quiet Calm look, colorful Vivid palettes or pure black and white Mono. Seventeen themes change the layout as well as the colors. Theme cards in Settings switch designs immediately; every theme supports Auto, Light and Dark appearance.

### Show all limits

In **Settings → General → Widget content**, turn on **Show all limits** to inspect additional provider quotas, balances and credits. Open **All limits** or the **more limits** disclosure on the widget. The setting defaults to off and carries forward your previous **Show extra windows** choice. Pool choices under **Settings → Providers → Limits and pools** still apply.

The Codex section shows your available reset credits and the earliest upcoming expiry reported by Codex, with a count badge on wide Portrait cards when space allows. Claude Code can optionally show limit reset grants and per-grant expiry details when **Show limit reset grants** is enabled in **Settings → Providers** (off by default). Antigravity (Gemini) gets the same badge when agy reports banked resets.

### Know when data needs attention

Cached data stays marked, sign-in failures ask for attention, and unavailable quotas never become zero. Enabled providers without quota data keep an explanatory card, such as **No subscription found**, with setup guidance. Provider logos identify each source; Portrait cards keep equal heights.

### Your desktop, your settings

Settings open in a separate, resizable window with sidebar categories including **General**, **Quote**, **Theme**, **Colors**, **Shape & Size**, **Display**, **Providers**, **History** and **About**. Linux adds **Queue** and Windows adds **Taskbar**. The sidebar becomes horizontal tabs in narrow windows. Changes preview live; **Save** keeps them, while **Revert** or **Discard** restores saved settings. Change layout in General, the daily quote in Quote, themes in Theme, palettes and colors in Colors, card shape and size in Shape & Size, placement in Display, collection and card order in Providers, and optional log access in History. Calm uses neutral usage ink below 50%, soft amber from 50% and muted red from 80%. Mono adds hollow warning marks and inverse percentage labels. Choose 10, 20 or 30 meter marks; XS uses 10. Optional monitor scale compensation and the fixed type scale are explained in the [design standard](design-spec.md).

Prefer the familiar? System uses your desktop font, light/dark appearance and system accent where supported. It is the default theme.

### Tray icon and popup

On Windows and Linux, enable **Settings → General → Tray icon** to put a quota badge or ring in the system tray. Click it for session and weekly limits, resets, available forecasts and recent usage history. **Hide desktop widget (tray only)** keeps the desktop clear while a tray is available. See [Linux tray requirements](linux.md#system-tray).

The popup shows the primary limit's countdown and local reset time, including the day for resets beyond today. Enable **Settings → General → Widget content → Show local reset time** to show local reset times for the other limits as well. Hover over a reset time for the full date and UTC offset.

### Quota notifications

Open **Settings → Notifications** to opt into desktop alerts for quota thresholds, projected exhaustion, resets or unused quota close to reset. Quiet hours can span midnight. **Send test notification** checks desktop delivery while the feature is off. `quotacore notify --dry-run` shows eligible events from the current snapshot without sending them.

An optional HTTPS webhook sends the provider, quota window, used percentage, reset time and event type in JSON, Slack or Discord format. It sends quota metadata without account names or email addresses. The endpoint is stored in local `secrets.json`. [Notification settings and CLI details](configuration.md#notifications)

### Seventeen designs

[Theme gallery](store/themes.png) · [Clear Glass history view](store/history.png) · [Mono gallery](screenshots/mono.png).

Clear Glass and Layer request Acrylic on Windows 11 and Blur on Windows 10. Actual composition depends on the OS and needs native validation.

| Theme | Character |
| --- | --- |
| System | Familiar desktop typography and continuous meters; the default. |
| Dot Matrix | Dotted meters and bold display numbers. |
| Circular Rings | Concentric quota rings with centered totals. |
| Terminal | Monospaced readouts and ruled sections. |
| Frosted Glass | Soft translucent surfaces and capsule meters. |
| Brutalist | Oversized numbers and strong geometric contrast. |
| Compact Strip | Horizontal rows for a narrow desktop footprint. |
| Retro LCD | Segmented display styling and instrument-like columns. |
| Minimal Pace | Quiet typography and restrained progress marks. |
| Reactor | Instrument-style rings with optional motion. |
| Clear Glass | Transparent glass surfaces that let wallpaper show through. |
| Layer | Stacked panels and prominent provider logos. |
| Aurora | Glossy window frames and luminous segmented meters. |
| Crisp | Clean borders and compact, structured readouts. |
| Pebble | Rounded, tactile surfaces and soft tones. |
| Glyph | Expressive typography and graphic quota marks. |
| Pastel Pink | Rose, Blush and Bubblegum palettes with softly rounded cards. |

Windows has an optional taskbar strip with independent provider, window and theme settings. Linux integrations include KDE Plasma, GNOME Shell, Waybar, Polybar and i3blocks. The [KDE and tray](store/desktop-integration.png) and [Waybar](screenshots/waybar.png) illustrations use fictional data. Native desktop compatibility needs separate testing.

See [configuration](configuration.md) for every setting and environment override.

## Usage history

[Clear Glass history panel with daily quota peaks](store/history.png).

Choose a layout in **Settings → History**:

- **Under each card:** a compact 14-day chart with today and seven-day totals.
- **Click a card:** expand one card for a 30-day chart and Today / 7d / 30d totals; Enter or Space works too.
- **Side panel:** an attached panel with a provider selector and Today, 7 days, 30 days, 3 months and 6 months views for token charts. A standalone quota summary keeps its own fixed periods. The arrow remembers the panel's open state.

In the side panel, select a day in a multi-day **All tools** chart to see its total and a per-tool breakdown. Each count is marked **Account-wide** or **Local logs**, and a note appears if the total mixes both. Use the Left and Right arrow keys, Home or End to move between days. Empty slots are selectable and show **No data**.

In **Today**, the hourly chart uses available local logs. Daily totals may include account-wide usage. Providers without hourly records still show their daily total or missing-data status, labeled **no hourly data**, without an hourly chart color key.

Claude history comes only from Claude Code logs available on **this computer**, not account-wide activity. **Read Claude Code logs** is off by default and requires Save to enable. It reads local usage records to summarize tokens; it does not store or transmit conversation text or create a separate history database. Aggregated usage metadata is included in the local quota snapshot. Turning permission off stops future reads; refresh replaces the previous snapshot.

Optional extras include **API price equivalents** (estimates, not your subscription bill), model shares, an activity heatmap in the side panel, and computer splitting when logs contain two distinct machine types. Synced logs may include other computers; two computers of the same type cannot be distinguished. Model/activity breakdowns cover available parsed records; charts and price totals follow the selected range. The price total and the computer price estimates show **priced tokens only** if they exclude tokens without a known price, or **coverage unknown** if older records lack coverage data and no exclusion is known. The computer breakdown covers all available history, and shows **API price unavailable** for recorded tokens without a price estimate when the provider supports pricing. In the terminal, `quotacore history` identifies partial Claude price estimates both in the total and by computer; when no recorded model has a known price, the total shows **API price unavailable**.

Codex uses **account-wide** daily totals where available. Enable **Read Codex session logs** and save to fill gaps with this computer’s recorded session tokens. The widget labels local totals. Missing days leave a break in the chart and show **No data** on hover. A recorded zero shows **0**. Antigravity CLI (Gemini) history is opt-in and comes from local conversation logs, without prices; that log format is unofficial and may break. History display is separate from permission to read local logs. See [history configuration](configuration.md#widget-usage-history).

### Quota summaries and export

Open **Settings → History** and select **Side panel** to see a provider’s
14-day average, peak and daily peaks, usage streaks, and week comparison.
The comparison uses only the weekdays measured in both weeks and shows how many there are. The difference is in percentage points (`pp`), not relative percent change.
The same summary is available in **Click a card** after two measured days.
In the web widget, Tab to **Daily peaks** and use Left or Right to show a day's date and value. Home and End jump to the first and last day.
Use **Export CSV** or **Export JSON** in **Settings → History** and select
where to save the file. Desktop export includes all saved daily quota peaks across providers and dates. For a restricted 14-day CSV export to standard output, run `quotacore history --export csv --days 14`. [Quota history and CLI options](configuration.md#quota-history-and-export)

## Supported tools

| Tool | Status | What is shown |
| --- | --- | --- |
| Claude Code | Beta · fixture-tested only | 5-hour and 7-day quota with optional model windows |
| Codex | Beta · fixture-tested only | CLI app-server quota windows and account token history |
| Antigravity (Gemini) | Recorded live checks for agy | Local agy quota snapshot and explicit refresh |
| GitHub Copilot | Beta · fixture-tested only | Premium interactions and chat through an internal endpoint |
| OpenRouter | Beta · fixture-tested only | API key usage and optional account credits |
| DeepSeek API | Beta · fixture-tested only | Currency balances |
| JetBrains AI | Beta · fixture-tested only | Monthly AI credits and top-ups from the local IDE cache |
| Z.ai GLM Coding Plan | Experimental · fixture-tested only | 5-hour token and monthly tool-call windows |
| Moonshot / Kimi | Experimental · fixture-tested only | USD API balance |
| SiliconFlow | Experimental · fixture-tested only | CNY API balance |
| OpenAI API spend | Experimental · fixture-tested only | This month’s organization spend via admin key |
| Anthropic API spend | Experimental · fixture-tested only | This month’s organization spend via admin key |

Beta and experimental adapters have automated fixture coverage and still need live-account acceptance. [Sources, credentials and limitations](providers.md) are documented per provider. See [provider troubleshooting](provider-troubleshooting.md) for error states and recovery steps.
Gemini quota support requires Antigravity. Direct Gemini CLI quota collection is pending a documented local quota source. See [provider setup and limitations](providers.md).

The widget marks cached readings as stale and can show sign-in, rate-limit, subscription, source or response-format errors on an enabled provider’s card. Missing measurements appear as unknown. The widget hides disabled and not-installed providers. Open Settings → Providers for setup guidance.

If the OpenAI or Anthropic spend refresh fails, the stale total can come from an earlier UTC month.

## Platforms

| Environment | Status |
| --- | --- |
| Windows 10/11 | CI workflow includes native WebView2 window checks; broader live desktop testing wanted |
| KDE Plasma 6 Wayland | Tested: native layer-shell widget, 16-minute memory run, panel widget in plasmoidviewer |
| KDE X11, GNOME Wayland/X11 | Community testing wanted |
| Ubuntu 24.04 | Release workflow includes `.deb` installation and `.deb` and AppImage launch under Xvfb; desktop testing wanted |
| Fedora | Release workflow includes `.rpm` installation in a container; desktop launch testing wanted |
| Hyprland / Sway | Layer-shell and Waybar implemented; community testing wanted |
| Xfce, Cinnamon, MATE, i3 and other X11 desktops | Positioning/panel paths available; community testing wanted |

[Linux details](linux.md) explain the GTK3 layer-shell dependency, GNOME fallback and distribution differences.

## Command queue on Linux

The command queue is experimental and available only on Linux. Add jobs from the
command line, for example with
`quotacore queue add -- codex exec "Review the tests"` after a DEB or RPM
install. From a source checkout, use `python3 -m quotacore` instead of `quotacore`.
**Settings → Queue** shows read-only job status.

Run the worker as the user who added the jobs. It runs each command from the
directory where it was added, passes its arguments without invoking a shell,
and inherits that user's environment from the worker process. The worker
estimates when to start each job from the saved quota snapshot. The estimate
can be wrong. A job that leaves a background process running blocks later
jobs until that process exits.

The queue does not store or display job output. Jobs write to the
`queue run-due` process's stdout and stderr. The supplied systemd service
discards both streams. The optional timer requires manual installation and
activation. See the [queue setup instructions](plans/queue.md).

## How it works

The widget reads a local JSON snapshot. A separate Python collector calls the enabled providers through their APIs, installed CLIs or local quota caches and writes that snapshot. Panel integrations read the same file; passive reads do not collect quotas. [Set up providers and authentication](providers.md) before enabling real collection.

For integrations, see the [collector CLI and snapshot lifecycle](architecture.md), the [settings and snapshot file locations](configuration.md), and the [panel readers](linux.md#shared-panel-data).

While provider settings load, the widget keeps its saved layout and shows any available quota readings. If the widget reports a provider settings error, choose **Retry** to load and apply the settings again.

## Privacy & security

If provider setup is still pending, the widget asks which providers to track. All providers stay disabled until you choose **Start**. For CLI setup, use `quotacore init` with a deb or rpm install. From the repository root, run `python3 -m quotacore init` on Linux or `py -3 -m quotacore init` on Windows. New providers default off. The widget reads a local snapshot. Collection can contact provider services using existing credentials: Claude's `~/.claude/.credentials.json`, Codex/agy CLI-managed authentication, GitHub CLI's token, or API keys for OpenRouter, DeepSeek, Z.ai, Moonshot, SiliconFlow, OpenAI Admin and Anthropic Admin from environment variables or local `secrets.json`. JetBrains reads a local quota XML file.

Requests retrieve usage or balances; the collector does not submit prompts or request model completions. Optional Claude and Codex local history read session logs only after explicit permission; conversation text is not retained or sent. Codex account totals are available independently of the log permission. Passive panel reads make no network requests; explicit refresh runs the collector. There is no application telemetry or analytics code. Third-party CLIs retain their own networking behavior. Snapshots, observations and pace history stay local and can contain sensitive usage metadata; do not attach raw files to issues. See the [security model](security-model.md) for credential destinations, plaintext key storage, process limits, retention and verification; [provider data boundaries](providers.md) describe adapter support.

In **Settings → General → Privacy**, **Hide account details** replaces account identity shown in the widget, tray, and Settings preview with labels such as “Account 1”. It also redacts terminal output, including `"account": null` in `quotacore status --json`. This display setting defaults off. The local snapshot on disk retains its original contents.

**Show service status badges** also defaults off. When enabled and saved, the collector checks the public status JSON for active Claude, OpenAI and GitHub Copilot providers at most once per site every 10 minutes. The HTTPS requests use a generic User-Agent and carry no accounts, credentials or cookies. A **Service degraded** badge opens the provider’s public status page in your browser.

### Optional daily quote

Off by default. When on, AI Usage contacts en.wikiquote.org (and wikidata.org) once a day. No account or identifiers are sent.

`quotacore quote --mode mixed --json` explicitly opts into a daily fetch. All modes share `quote-cache.json` in the state directory, including a failed-attempt date to avoid retries until tomorrow. Offline results retain their original date. The daily round batches twelve same-date Wikiquote pages and one Wikidata sitelink lookup; it is at most two HTTP requests, with no redirects, cookies or credentials. Born/died modes fall back to the daily pick when no verified anniversary exists. The full-text dialog shows the source and CC BY-SA 4.0 attribution. Pill and Strip hide daily quotes.

## FAQ

**Why does this differ from the provider dashboard?** Sources refresh at different times; cached data, different quota windows and API balances are not interchangeable. Check the source and state before comparing.

**What happens when credentials expire?** The source reports an authentication error or marked cached data. Sign in again through the provider's tool; the widget does not renew credentials.

**Does it read my prompts?** The collector never submits prompts or requests completions. Optional local history reads Claude Code, Codex or Antigravity CLI logs to extract usage metadata. Log access defaults off, and the snapshot contains usage aggregates. Optional status-line hooks extract quota fields from their input. Share fictional hook payloads when reporting an issue.

**Why won't a corner stick on Wayland?** Fixed placement needs compositor layer-shell support and the GTK3 runtime. GNOME normally uses an ordinary window; choose its panel integration or the documented XWayland option.

**Can I use it without an account?** Open the source preview with `?sample=a1` for fictional data. Real quotas require the corresponding provider credentials; collection stays off until you opt in.

**Are installers available?** Yes, from GitHub Releases. The AUR recipes are drafts, and Flatpak distribution is deferred.

**Can I share my palette?** Export its JSON from Settings. Share only palette colors; snapshots and settings can contain sensitive usage or local metadata.

## Roadmap

Planned work includes AUR and winget distribution, release signing, more providers (including Cursor, Kiro, Amp and Grok), multi-monitor improvements and testing on more native desktops.
