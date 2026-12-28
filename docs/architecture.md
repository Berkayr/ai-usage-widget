# AI Usage architecture

The `quotacore` collector converts provider-specific data into a shared JSON
snapshot. It exists twice: the Python package, and a Rust crate in
`app/src-tauri/core` with the same commands, files and output. On Linux the
desktop app runs the Rust crate inside the web widget process unless `nativeCollector` is
`false`; on Windows it starts the Python package. The Tauri desktop app reads that snapshot and sends it to the
widget and Settings webviews. Linux panel integrations can read the same data
through `quotacore bar` while the desktop app or a daemon writes snapshots.

```mermaid
flowchart LR
    sources[Provider APIs, CLI output, and local files] --> adapters[quotacore provider adapters]
    adapters --> collector[quotacore collection]
    collector --> snapshot[(snapshot.json)]
    snapshot --> tauri[Tauri snapshot reader]
    tauri --> webviews[Widget and Settings webviews]
    tauri --> taskbar[Windows taskbar]
    snapshot --> bar[quotacore bar / Linux panels]
```

## Data flow

1. `quotacore` reads provider consent and ordering from `config.json`. Enabled
   adapters read the relevant API, CLI, or local cache. Adapters receive the
   previous provider record so they can retain stale observations when supported.
2. The [snapshot schema](../quotacore/schema.py) stores `schema`, `generated_at`,
   and ordered provider records. Each record carries its identity, plan, source,
   freshness and availability state, and quota windows or balance meters. Unknown
   usage is `null`. Providers can attach optional usage history. Eligible windows
   can carry a schema-v1 `forecast` with its method (`recent` or `window_avg`),
   hourly rate, projected usage at reset, pace, and computation time. Forecasts
   include an ISO exhaustion time and minutes to limit when `will_last` is false.
3. `quotacore write` publishes `snapshot.json` by atomic replacement. A collection
   that changes only `generated_at` or `forecast.computed_at` keeps the existing
   file. A new provider capture timestamp or a change to any other forecast field
   still counts as a change. Snapshot and Claude hook writes share the private
   `usage-samples.jsonl` store.
4. The native app invokes `quotacore` for collection and serves the local snapshot
   through `get_snapshot` and `snapshot` events. The widget applies visibility,
   pool, ordering, and history settings before rendering. Settings previews
   display drafts while Save persists provider and display settings separately.

## Settings and diagnostics commands

Tauri runs `get_provider_config`, `configure_providers`, `set_local_history`,
and `get_runtime_diagnostics` as async commands. Collection runs on blocking
workers, so the desktop event loop remains available meanwhile. The three provider configuration commands share
a lock acquired on a worker to serialize desktop reads and writes. Runtime
diagnostics do not take that lock.

## File locations

| Files | Linux | Windows |
| --- | --- | --- |
| Collector config and optional keys (`config.json`, `secrets.json`) | `$XDG_CONFIG_HOME/quotacore` or `~/.config/quotacore` | `%LOCALAPPDATA%/quotacore` |
| Collector state (`snapshot.json`, provider caches, optional pace files) | `$XDG_STATE_HOME/quotacore` or `~/.local/state/quotacore` | `%LOCALAPPDATA%/quotacore` |
| Desktop preferences and window geometry (`settings.json`, `window.json`, `window-<id>.json`) | `$XDG_CONFIG_HOME/ai-usage` or `~/.config/ai-usage` | Windows Roaming AppData, normally `%APPDATA%/ai-usage` |

`QUOTACORE_HOME` puts collector config and state in a single directory and
points Tauri at its `snapshot.json`. Desktop preferences and geometry still use
the platform config directory. See [Configuration](configuration.md) for the
settings fields and the [Security model](security-model.md) for credential storage.

## Refresh cycle

- **Desktop collection.** At startup, the Tauri app starts a background
  collection, then waits 300 seconds after each attempt. A manual refresh invokes
  the same collector. The app reports collector failures and can still display a
  readable snapshot from disk.
- **Snapshot delivery.** Tauri reads the cached snapshot at startup, watches its
  parent directory for snapshot changes, coalesces bursts of events, and uses a
  five-minute fallback read. It emits a snapshot event when the parsed content
  changes. A visible widget also reads the cache when shown and every five
  minutes as recovery and to check freshness. Snapshots older than ten minutes
  are marked stale in the widget.
- **Standalone collection.** `quotacore daemon` writes independently of Tauri.
  Its configured interval defaults to 300 seconds, with a 30-second minimum and
  backoff for provider errors. `quotacore bar` only reads the shared snapshot.

## Native widget

`app/native-widget` is an experiment: the widget drawn on the CPU by
[Slint](https://slint.dev) on a Wayland layer surface, without a web view, GTK
or the GPU. It is a separate Cargo workspace. The Linux packages carry it as
`ai-usage-native` beside the app, and the web widget stays the default.

```sh
ai-usage --native   # this start only; --web does the opposite
```

At the first start it asks which providers to track, as the web widget does; a
later change of that choice needs the web widget. To keep the native widget, also
for the start at login, add `"nativeWidget": true` to `settings.json`. The app then
becomes the native widget before it loads WebKit, and that collects the quota data
itself. Where the desktop has no layer-shell, as on X11 and GNOME, the web widget
opens instead. Only one of the two can be open: both hold `window.lock` in the state
directory. If no widget appears, start it from a terminal to see why, or use `--web`.

To work on it, run it from the source. It does not collect without the option:

```sh
cd app/native-widget
cargo run --release -- --collect
```

It reads the same snapshot and `settings.json` as the web widget and has:

- all 17 themes, their color modes and opacities, and all six shapes
- the usage history, the quote, service status badges and the list of all limits
- a tray icon with a popup, and a settings window

These need the web widget: quit the native one, run `ai-usage --web`, and quit that
when you are done. `nativeWidget` keeps its value.

- creating, editing, importing and exporting palettes; a saved one can be chosen here
- which data is collected, once the first start is over
- **Start at login**, which is separate from `nativeWidget`
- the export buttons for quota history; `quotacore history --export csv --out FILE`
  works with either widget
- [additional widgets](configuration.md#additional-widget-records): only the main one opens here
- the keyboard: the native widget never takes the focus, so the questions of the first
  start and the days of a chart need a pointer

As in the web widget, the pill and the strip have no quote, and round shapes show
their history only in the side panel, which stands beside them.

The popup closes when it loses the keyboard focus, like that of the desktop app. A
click on a surface that never takes the focus, such as most panels, leaves it open:
Wayland tells a client nothing about clicks outside its own surfaces.

Some rules exist twice. Change these files together:

| `native-widget/src` | Web widget |
| --- | --- |
| `look.rs`, `custom.rs` | `appearance.js` |
| `style.rs` | each `theme.css` |
| `providers.rs`, `limits.rs` | `limits.js`, `provider-layout.js` |
| `service.rs` | `service-status.js` |
| `shape.rs`, `dial.rs`, `sizing.rs` | `sizing.js`, `themes/shared/round.js` and `shapes.css` |
| `placement.rs` | the desktop app |

Slint cannot read WOFF2, so `fonts/` holds the JetBrains Mono files of
`app/src/fonts` as TrueType, converted with fontTools and under the same license.
DotGothic16 comes from there too. The Inter files are the weights 400, 600 and
900 of the variable font there, with the same Latin characters as JetBrains Mono.

With `lockPosition` off, dragging the header moves the widget. Reserved edges are
those of the panels that the compositor reports; `reservedTop` and
`reservedBottom` are not read.

Slint draws the contents on a transparent buffer, then `paint.rs` puts the
translucent surface below them. The compositor blurs the desktop behind it when
it supports `ext-background-effect-v1` or KDE's blur protocol.

With `quoteEnabled`, `quote.rs` shows the daily quote. It asks the core, which
contacts Wikiquote once a day at most and shares its cache with the desktop app.

Usage history opens below a card, under every card or in a side panel. `usage.rs`
and `blocks.rs` repeat the sums and texts of `history.js`, `history.rs` its choices
of place, and `history.slint` draws the resulting blocks; change them together.
Reading local logs is a permission of the collector that only the desktop app sets.

With `tray.enabled`, `tray.rs` offers a StatusNotifierItem and its menu over
`session_bus.rs` of the core, without a D-Bus library. `readout.rs` and
`tray_icon.rs` follow `tray/model.rs` of the desktop app; change them together.
The widget only hides while a panel shows the icon. A click on the icon opens
`popup.slint`, whose contents `popup.rs` takes from the rules of `tray-popup.js`.

`settings.rs` lists what the settings window offers and which keys of
`settings.json` each choice writes; all other keys keep their values, and a file that
cannot be read is not overwritten. A change applies at once, as does one made by the
desktop app. `custom.rs` adds the custom colors, the alert levels and the quiet hours.

It needs a compositor with layer-shell, such as KDE Plasma or Sway. X11 and
fractional scales without rounding are not covered.

**License.** The source here is MIT. Slint is available under GPL-3.0, a
royalty-free license or a commercial one. The packages use the
[royalty-free license](https://github.com/slint-ui/slint/blob/v1.19.0/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md),
which asks for the Slint attribution badge on a public page where visitors easily
find it, or for the `AboutSlint` widget in the program. The badge is under
**Install** in the README: keep it there while a package carries the native
widget. That license excludes embedded systems. A distribution that accepts only
free software licenses would have to ship the binary under GPL-3.0.
