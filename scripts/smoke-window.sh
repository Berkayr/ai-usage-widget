#!/usr/bin/env bash
# Pass only when the command keeps running and shows its own main AI Usage window.
# A process that waits without a window, or somebody else's window, must fail.
set -euo pipefail
[ $# -gt 0 ] || { echo "Usage: smoke-window.sh COMMAND [ARG...]" >&2; exit 2; }
wait_seconds=${SMOKE_WAIT:-60}
hold_seconds=${SMOKE_HOLD:-10}

# The session id marks every descendant, so an AppImage's child process counts too.
setsid "$@" &
app=$!
trap 'pkill -TERM -s "$app" 2>/dev/null || true' EXIT

own_window() {
  local id pid info title
  for id in $(xwininfo -root -tree | grep -oE '^ +0x[0-9a-f]+'); do
    pid=$(xprop -id "$id" _NET_WM_PID 2>/dev/null | sed -n 's/.*= //p')
    [ -n "$pid" ] && [ "$(ps -o sid= -p "$pid" 2>/dev/null | tr -d ' ')" = "$app" ] || continue
    info=$(xwininfo -id "$id" 2>/dev/null) || continue
    grep -q 'Map State: IsViewable' <<<"$info" || continue
    # GTK publishes the UTF-8 title; older X11 clients can use WM_NAME.
    title=$(xprop -id "$id" _NET_WM_NAME 2>/dev/null) || continue
    if [[ "$title" != *' = '* ]]; then
      title=$(xprop -id "$id" WM_NAME 2>/dev/null) || continue
    fi
    [[ "$title" == *' = "AI Usage"' ]] || continue
    # GTK keeps tiny helper windows; only a readable size counts.
    awk '/Width:/{w=$2} /Height:/{h=$2} END{exit !(w >= 100 && h >= 100)}' <<<"$info" && return 0
  done
  return 1
}

alive() { kill -0 "$app" 2>/dev/null || { echo "The app exited" >&2; exit 1; }; }

deadline=$((SECONDS + wait_seconds))
until own_window; do
  alive
  [ "$SECONDS" -lt "$deadline" ] || { echo "No visible window after ${wait_seconds}s" >&2; exit 1; }
  sleep 1
done
sleep "$hold_seconds"
alive
own_window || { echo "The window closed within ${hold_seconds}s" >&2; exit 1; }
echo "Visible window confirmed"
