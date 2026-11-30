#!/bin/sh
set -eu

cd "$(dirname "$0")/../../.."
for dependency in node timeout xvfb-run openbox xprop tauri-driver WebKitWebDriver; do
  command -v "$dependency" >/dev/null || { echo "Missing command: $dependency" >&2; exit 1; }
done
if [ ! -x app/src-tauri/target/debug/ai-usage ]; then
  echo 'Missing debug binary. Run the native CI build first.' >&2
  exit 1
fi

mkdir -p native-artifacts
output=$(mktemp -d native-artifacts/repeat.XXXXXX)
echo "Native run logs and screenshots: $output"
failed=0
width_failures=0
for attempt in $(seq 1 20); do
  run_dir="$output/run-$attempt"
  mkdir "$run_dir"
  if CI=true AI_USAGE_NATIVE_ARTIFACTS="$run_dir" timeout --kill-after=5s 15m \
      xvfb-run -a -s '-screen 0 1920x1080x24' sh -eu -c '
        openbox >"$AI_USAGE_NATIVE_ARTIFACTS/window-manager.log" 2>&1 &
        wm=$!
        trap "kill $wm 2>/dev/null || true" EXIT
        for attempt in $(seq 1 50); do
          if xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"; then
            node docs/tools/acceptance/native-webdriver.mjs
            exit
          fi
          sleep 0.1
        done
        echo "Openbox did not become ready" >&2
        exit 1
      ' >"$run_dir/run.log" 2>&1; then
    echo "PASS $attempt/20"
  else
    status=$?
    failed=$((failed+1))
    if grep -q 'AssertionError.*Outer window exceeds screen width' "$run_dir/run.log"; then
      width_failures=$((width_failures+1))
    fi
    echo "FAIL $attempt/20 (exit $status), see $run_dir/run.log"
  fi
done
echo "Failed runs: $failed/20. Screen-width assertion failures: $width_failures/20."
test "$failed" -eq 0
