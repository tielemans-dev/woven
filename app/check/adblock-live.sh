# check.sh runs this at 720, only when named.

serve
printf '%s' '<title>loading</title>
<script>
function loaded() {
  const push = String(self.adsbygoogle && self.adsbygoogle.push);
  document.title = /^function *\(\) *\{\s*;\s*\}$/.test(push) ?
    "ad script blocked by a stand-in" : "ad script loaded";
}
</script>
<script src="https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js" onload="loaded()"
  onerror="document.title = &quot;ad script blocked&quot;"></script>' > "$out/site/live.html"
ublock=oghkpboejbohceocapipmnjifoklonij
profile_dir="$PWD/$out/adblock-live/profile"
rm -rf "$profile_dir"
mkdir -p "$profile_dir"
log="$out/adblock-live.log"
memory="$out/adblock-live/ublock-memory.txt"
rm -f "$memory"
step=0
ublock_process() {
  for _ in $(seq "$1"); do
    pgrep -f "$procs.*--extension-process" | head -1 | grep . && return 0
    sleep 0.1
  done
  return 1
}
sample_ublock() {
  if windows; then
    ID=$1 OUT=$(cygpath -w "$memory") powershell.exe -NoProfile -NonInteractive -Command '
      $p = Get-Process -Id $env:ID
      while (-not $p.HasExited) {
        $p.Refresh()
        [IO.File]::AppendAllText($env:OUT, ("{0} {1} {2}`n" -f
          [DateTimeOffset]::Now.ToUnixTimeMilliseconds(),
          [math]::Round($p.WorkingSet64 / 1MB), [math]::Round($p.PrivateMemorySize64 / 1MB)))
        Start-Sleep -Milliseconds 250
      }' 2> /dev/null
  elif [ "$(uname)" = Linux ]; then
    while rss=$(awk '/^VmRSS:/ { print int($2 / 1024) }' "/proc/$1/status" 2> /dev/null) &&
      [ -n "$rss" ]; do
      echo "$(date +%s%3N) $rss" >> "$memory"
      sleep 0.25
    done
  fi
}
ublock_peaks() {
  if windows; then
    ID=$1 powershell.exe -NoProfile -NonInteractive -Command '$p = Get-Process -Id $env:ID;
      "$([math]::Round($p.PeakWorkingSet64 / 1MB)) $([math]::Round($p.PeakPagedMemorySize64 / 1MB))"' |
      tr -d '\r'
  else
    awk '/^VmHWM:/ { print int($2 / 1024) }' "/proc/$1/status"
  fi
}
BROWSER_DRIVE=1 BROWSER_URL="${site}live.html" BROWSER_PROFILE_DIR="$profile_dir" \
  "$browser" --ad-block-engine=ublock < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
ublock_id=$(ublock_process 600) || fail "uBlock Origin had no process 60 s after the launch"
loaded=$(date +%s)
if ! [ "$(uname)" = Darwin ]; then
  loaded_ms=$(date +%s%3N)
  sample_ublock "$ublock_id" &
  ublock_sampler=$!
fi
await_load
tab=$(today | cut -d' ' -f1)
await "^browser: title $tab ad script " || fail "the page didn't say whether the ad script loaded"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: adblock-live. Browser wasn't the active app, so the page didn't get its keys."
  exit 0
fi
before=0
since=0
while ! grep -q "^browser: title $tab ad script blocked" "$log"; do
  before=$since
  since=$(($(date +%s) - loaded))
  [ "$since" -lt 120 ] ||
    fail "uBlock Origin's lists didn't block Google's ad script within 120 s of its loading"
  send key r cmd
  expect "^browser: title $tab ad script " "the page didn't report after ⌘R"
  for _ in $(seq 20); do
    none_since "^browser: title $tab ad script blocked" || break
    sleep 0.1
  done
done
loads=$(grep -c "^browser: title $tab ad script " "$log")
how=$(grep -m 1 "^browser: title $tab ad script blocked" "$log" | sed 's/.* ad script //')
echo "adblock-live: $how $before to $since s after uBlock Origin loaded, on load $loads"
blocked_ms=$(date +%s%3N)
../tools/window-screenshot.sh "$pid" "$out/adblock-live-script.png" || fail "no window to capture"
go_from_bar doubleclick.net
expect "^browser: loaded $tab chrome-extension://$ublock/document-blocked\.html" \
  "doubleclick.net opened, where uBlock Origin's page should have said it blocked it"
../tools/window-screenshot.sh "$pid" "$out/adblock-live-page.png" || fail "no window to capture"
if [ -n "${ublock_sampler:-}" ]; then
  idb="$profile_dir/Default/IndexedDB/chrome-extension_${ublock}_0.indexeddb"
  local_storage="$profile_dir/Default/Local Extension Settings/$ublock"
  selfie="no selfie within 180 s"
  for _ in $(seq 180); do
    if ublock_selfie; then
      selfie="its selfie in its cache $(($(date +%s) - loaded)) s after it loaded"
      break
    fi
    sleep 1
  done
  peaks=$(ublock_peaks "$ublock_id")
  cache=$(du -sk "$idb.leveldb" "$idb.blob" "$local_storage" 2> /dev/null |
    awk '{ kb += $1 } END { print int(kb / 1024) }')
fi
quit
if [ -n "${ublock_sampler:-}" ]; then
  wait "$ublock_sampler"
  sampled=$(awk -v t0="$loaded_ms" -v blocked="$blocked_ms" '
    $1 <= blocked && $NF > early { early = $NF }
    $1 > blocked && $NF > late { late = $NF; at = $1 }
    { last = $NF }
    END { printf "%d MB until its lists blocked, then %d MB %.1f s after it loaded, ending at %d MB", early, late, (at - t0) / 1000, last }' "$memory")
  if windows; then
    echo "adblock-live: uBlock Origin's process committed at most ${peaks#* } MB and held at most ${peaks%% *} MB, with $selfie. Its commit sampled each quarter second: $sampled. Its cache is $cache MB. The samples: $memory"
  else
    echo "adblock-live: uBlock Origin's process held at most $peaks MB, with $selfie. Its resident set sampled each quarter second: $sampled. Its cache is $cache MB. The samples: $memory"
  fi
fi
echo "ok: with the lists uBlock Origin ships, Google's ad script doesn't load, and doubleclick.net shows uBlock Origin's page saying it blocked it. Windows: $out/adblock-live-script.png, $out/adblock-live-page.png"
