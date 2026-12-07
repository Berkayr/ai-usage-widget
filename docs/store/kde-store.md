# KDE Store

## Title

AI Usage

## Short summary

AI coding quotas and reset times in your KDE Plasma 6 panel

## Description

See Claude Code, Codex and Gemini quotas in your Plasma 6 panel while you code. The AI Usage widget reads the local snapshot produced by quotacore. Click the panel display for per-provider quota windows, reset countdowns and snapshot age.

Choose the providers, session or weekly display, mini bars or dots, and how often the panel reads the snapshot. The widget follows Plasma’s light and dark appearance. Refresh explicitly requests new readings from enabled sources.

Requires Plasma 6, Kirigami, Plasma5Support’s executable data engine and quotacore. Provider access and setup depend on the source you enable.

The companion AI Usage desktop app for Windows and Linux includes a themed widget, a tray popup, token and quota history, and Codex reset credit expiry countdowns.

## Changelog

0.1.0

- Compact session and weekly quota display and an expandable view with reset countdowns.
- Popup sizing improvements and a Classic severity color scheme.
- Refresh errors stay visible until a refresh succeeds.

## Screenshot order

1. [Desktop integration](desktop-integration.png) — The companion app’s tray popup above an illustrated Plasma 6 panel.
2. [Hero](hero.png) — Companion desktop widget with three providers beside an editor.
3. [Themes](themes.png) — Companion widget in four themes.
4. [History](history.png) — Companion app token history and quota peaks.
5. [Reset credits](reset-credits.png) — Companion app Codex expiry countdowns.
6. [Settings](settings.png) — Companion app Settings in dark appearance.

Use the descriptions above as screenshot captions to distinguish the Plasma widget from its companion app. [Plasmoid requirements and installation](../../integrations/kde-plasmoid/README.md)
