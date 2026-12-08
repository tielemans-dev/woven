# check.sh runs this at 10.

log="$out/load.log"
rm -f "$saved" "$launch_frame"
serve_tls wikipedia '<meta charset=utf-8><link rel=icon href="data:,"><title>Arc (web browser)</title>
<h1>Arc (web browser)</h1>' en.wikipedia.org
BROWSER_URL='https://en.wikipedia.org/wiki/Arc_(web_browser)' "$browser" \
  --host-resolver-rules="$tls_rules" --ignore-certificate-errors-spki-list="$tls_key" \
  < /dev/null > "$log" 2>&1 &
pid=$!
await_load
sized=
if [ "$(uname)" != Linux ]; then
  first=$(grep '^browser: window [0-9]* frame ' "$log" | head -1)
  [ "$(echo "$first" | cut -d" " -f7-8)" = "1280 800" ] ||
    fail "the first window didn't open 1280 by 800: ${first:-no frame logged}"
  sized=" The first window opened at $(echo "$first" | cut -d" " -f5-)."
else
  echo "skip: the first window at 1280 by 800: Linux leaves the window manager to place and size it."
fi
../tools/window-screenshot.sh "$pid" "$out/load.png" || fail "no window to capture"
icons=
if windows; then
  ico=platform/windows/package/Assets/woven.ico
  if python3 -I ../engine/icons.py group "$app/chrome.dll" '#101' "$ico" > /dev/null 2>&1; then
    python3 -I check/app-windows.py icon "$(cat "/proc/$pid/winpid")" "$ico" > "$out/icons.txt" ||
      fail "the window's icons aren't woven's: $(tr '\n' ';' < "$out/icons.txt")"
    icons=" The window's icons are woven's."
  else
    echo "skip: load's window icons. This engine's chrome.dll has Chromium's icon, from before" \
      "#1350."
  fi
fi
quit
kill "$tls" 2> /dev/null || true
tls=
loaded=$loaded_url
grep -qxF "wikipedia: GET $loaded" "$out/wikipedia-tls.log" ||
  fail "$loaded loaded, but not from the run's server: $(grep -v '^wikipedia: ' "$out/wikipedia-tls.log" | tail -3)"
echo "ok: $loaded loaded from the run's own server, quit cleanly.$icons$sized" \
  "Window: $out/load.png"
