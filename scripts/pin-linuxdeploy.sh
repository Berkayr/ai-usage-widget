#!/usr/bin/env bash
# Puts checksum-verified AppImage tools where Tauri looks before downloading them.
# Without this the appimage plugin and its runtime come from moving "continuous" releases.
# x86_64 only. Prints the runtime path, which the build passes on as LDAI_RUNTIME_FILE.
set -euo pipefail
cache="${XDG_CACHE_HOME:-$HOME/.cache}/tauri"

fetch() { # fetch <url> <sha256> <destination>
  mkdir -p "$(dirname "$3")"
  curl -fsSL --retry 3 -o "$3" "$1"
  echo "$2  $3" | sha256sum --check --quiet >&2 || { rm -f "$3"; exit 1; }
  chmod 755 "$3"
}

gh=https://github.com
# The file names follow tauri-bundler 2.13; check them when the Tauri CLI is upgraded.
fetch "$gh/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64" \
  f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f "$cache/AppRun-x86_64"
fetch "$gh/tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage" \
  36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62 \
  "$cache/linuxdeploy-07333c6-x86_64/linuxdeploy-07333c6-x86_64.AppImage"
fetch "$gh/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage" \
  992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3 \
  "$cache/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage"
fetch "$gh/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64" \
  2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d "$cache/runtime-x86_64"
echo "$cache/runtime-x86_64"
