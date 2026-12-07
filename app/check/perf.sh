# check.sh runs this at 840, only when named.

serve
! windows || powercfg -change -monitor-timeout-ac 0 || echo "perf: the display's timeout stays"
perf_dir="$out/perf"
engine_switch=
if [ -n "${engine:-}" ] && [ "$engine" != ublock ]; then
  perf_dir="$out/perf-$engine"
  engine_switch=--ad-block-engine=$engine
fi
rm -rf "$perf_dir"
mkdir -p "$perf_dir"
profile_dir="$PWD/$perf_dir/profile"
mkdir -p "$profile_dir"
on_cpu=$(runner_cpu)
perf_page

crlset_wait=300
crlset_flags() {
  crlset_file=$1
  ! windows || crlset_file="$(cygpath -w "$crlset_file")"
  echo "${2:+--component-updater=fast-update }--enable-logging --vmodule=component_installer=1" \
    "--log-file=$crlset_file"
}
crlset_in() {
  [ -f "$1" ] || return 0
  v=$(tr -d '\r' < "$1" |
    sed -n 's|^.*Component ready, version \([0-9][0-9]*\) in .*CertificateRevocation[/\\]\1$|\1|p' | tail -1)
  [ -z "$v" ] || [ ! -f "$2/CertificateRevocation/$v/crl-set" ] || echo "$v"
}
crlset_await() {
  until [ -n "$(crlset_in "$1" "$2")" ]; do
    if [ "$(date +%s)" -ge $(($3 + crlset_wait)) ]; then
      echo "perf: $4 CRLSet never arrived in the $crlset_wait s its first launch waited"
      return 0
    fi
    kill -0 "$pid" 2> /dev/null || fail "$4 first launch ended while it waited for its CRLSet"
    sleep 1
  done
  echo "perf: $4 CRLSet $(crlset_in "$1" "$2") arrived $(($(date +%s) - $3)) s into its first launch"
}
perf_memory() {
  perf_snap "memory-$1" kinds
  memory=$(python3 -I check/usage.py memory "$perf_dir/memory-$1.json")
  kinds=$(python3 -I check/usage.py kinds "$perf_dir/memory-$1.json")
  crlset_in "$crlset_log" "$crlset_dir" > "$perf_dir/crlset-$1"
  if [ -s "$perf_dir/crlset-$1" ]; then
    settled="; CRLSet $(cat "$perf_dir/crlset-$1") in"
  else
    settled="; not settled: $crlset_who CRLSet never arrived"
  fi
}
perf_painted() {
  if [ -n "${2:-}" ]; then
    sed -n "/^browser: drive $2: /,\$p" "$log"
  else
    cat "$log"
  fi | sed -n "s/^browser: title [0-9]* $1 fcp //p" | tail -1
}

perf_stamp
clock=$stamp
perf_stamp
clock=$((stamp - clock))

perf_launch() {
  log="$perf_dir/launch-$3.log"
  perf_stamp
  launched=$stamp
  if [ -n "$1" ]; then
    # shellcheck disable=SC2046,SC2086
    BROWSER_URL="$1" BROWSER_PROFILE_DIR="$profile_dir" "$browser" $engine_switch \
      $([ "$3" != warm ] || crlset_flags "$PWD/$perf_dir/crlset-warm.log" fast) \
      < /dev/null > "$log" 2>&1 &
  else
    BROWSER_PROFILE_DIR="$profile_dir" "$browser" $engine_switch < /dev/null > "$log" 2>&1 &
  fi
  pid=$!
  fcp=0
  for _ in $(seq 300); do
    fcp=$(sed -n "s/^browser: title [0-9]* $2 fcp //p" "$log" | sort -n | tail -1)
    [ "${fcp:-0}" -le "$launched" ] || break
    kill -0 "$pid" 2> /dev/null || gone
    sleep 0.1
  done
  [ "${fcp:-0}" -gt "$launched" ] || fail "launch $3's page $2 didn't paint"
  painted=$((fcp - launched))
  browser_on_screen=$(sed -n 's/^browser: window on screen at \([0-9.]*\) ms$/\1/p' "$log" | head -1)
  on_screen=$browser_on_screen
  if [ "$(uname)" = Darwin ] || windows; then
    on_screen=$(sed -n 's/^browser: launch window at \([0-9.]*\) ms$/\1/p' "$log" | head -1)
  fi
  held=$(sed -n 's/^.*browser: ad blocking held a page \([0-9]*\) ms.*$/\1/p' "$log" | head -1)
  [ "$3" != warm ] || crlset_await "$PWD/$perf_dir/crlset-warm.log" "$profile_dir" $((launched / 1000)) "ilo's"
  quit
}
: > "$perf_dir/link"
: > "$perf_dir/restore"
: > "$perf_dir/on-screen"
: > "$perf_dir/browser-on-screen"
: > "$perf_dir/held"
: > "$perf_dir/new"
: > "$perf_dir/new-held"
for n in 1 2 3; do
  rm -rf "$profile_dir"
  mkdir -p "$profile_dir"
  perf_launch "$page?new$n" "new$n" "new$n"
  echo "$painted" >> "$perf_dir/new"
  echo "${held:-0}" >> "$perf_dir/new-held"
done
perf_row launch-new "Launch, a new profile's first, link to page painted" \
  "$(perf_stats '%.0f' < "$perf_dir/new") ms, held $(perf_stats '%.0f' < "$perf_dir/new-held") ms" \
  "none: once a profile"
if [ -n "$held" ]; then
  : > "$perf_dir/unselfied"
  : > "$perf_dir/unselfied-held"
  for n in 1 2 3 4 5; do
    ! ublock_selfie ||
      fail "uBlock Origin wrote its selfie before launch unselfied$n, in one that quit seconds in"
    rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
    perf_launch "$page?unselfied$n" "unselfied$n" "unselfied$n"
    echo "$painted" >> "$perf_dir/unselfied"
    echo "${held:-0}" >> "$perf_dir/unselfied-held"
  done
  unselfied=$(perf_stats '%.0f' < "$perf_dir/unselfied")
  perf_row launch-unselfied "Launch with no uBlock Origin selfie, link to page painted" \
    "$unselfied ms, held $(perf_stats '%.0f' < "$perf_dir/unselfied-held") ms" \
    "none: after a list update, until a session lasts 53 s"
  selfie_launch "$page?selfie" "$perf_dir/launch-selfie.log"
  echo "perf: uBlock Origin wrote its selfie $selfie_at s into a launch that stayed;" \
    "the launches below are on it"
  selfied=", on uBlock Origin's selfie"
fi
rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
perf_launch "$page?warm" warm warm
if [ -n "${selfied:-}" ]; then
  urlhaus=$(python3 -I check/ublock_urlhaus.py \
    "$profile_dir/Default/Local Extension Settings/oghkpboejbohceocapipmnjifoklonij") ||
    urlhaus=unread
  selfied="$selfied, urlhaus $urlhaus"
fi
for n in 1 2 3 4 5; do
  rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
  perf_launch "$page?link$n" "link$n" "link$n"
  echo "$painted" >> "$perf_dir/link"
  echo "$on_screen" >> "$perf_dir/on-screen"
  echo "$browser_on_screen" >> "$perf_dir/browser-on-screen"
  echo "${held:-0}" >> "$perf_dir/held"
done
for n in 1 2 3 4 5; do
  perf_launch "" link5 "restore$n"
  echo "$painted" >> "$perf_dir/restore"
  echo "$on_screen" >> "$perf_dir/on-screen"
  echo "$browser_on_screen" >> "$perf_dir/browser-on-screen"
  echo "${held:-0}" >> "$perf_dir/held"
done
perf_row launch-link "Launch, link to page painted${selfied:-}" \
  "$(perf_stats '%.0f' < "$perf_dir/link") ms" "Ardia 413 ms, Chrome 484 ms"
perf_row launch-window "Launch, window on screen" "$(perf_stats '%.0f' < "$perf_dir/on-screen") ms" \
  "Ardia 280 ms, Chrome 424 ms (gate: ≤ Chrome)"
perf_row launch-browser-window "Launch, browser window on screen" \
  "$(perf_stats '%.0f' < "$perf_dir/browser-on-screen") ms" "none: on Linux it's the row above"
perf_row launch-restore "Launch, restored page painted${selfied:-}" \
  "$(perf_stats '%.0f' < "$perf_dir/restore") ms" "Ardia 360 ms, Helium 355 ms, Chrome 438 ms"
perf_row launch-held "Launch, the page held for uBlock Origin${selfied:-}" \
  "$(perf_stats '%.0f' < "$perf_dir/held") ms" "none: it's part of the two above"

log="$perf_dir/session.log"
step=0
rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
started=$(date +%s)
crlset_log="$PWD/$perf_dir/crlset-session.log"
crlset_dir=$profile_dir
crlset_who="ilo's"
# shellcheck disable=SC2046,SC2086
BROWSER_DRIVE=1 BROWSER_URL="$page?p1" BROWSER_PROFILE_DIR="$profile_dir" "$browser" $engine_switch \
  $(crlset_flags "$crlset_log") < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await "^browser: title [0-9]* p1 fcp " || fail "the session's first page didn't paint"
send click $page_point

perf_open() {
  send key t cmd
  bar_step=$step
  expect '^browser: command bar shown$' "⌘T didn't open the command bar for $1"
  expect '^browser: command bar first frame in ' "the command bar for $1 logged no first frame"
  send type "$page?$1"
  perf_stamp
  typed=$stamp
  send key return
  expect_late "^browser: title [0-9]* $1 fcp " "$1 didn't paint in its new tab"
  echo $(($(perf_painted "$1" "$step") - typed)) >> "$perf_dir/$2"
  loaded=$(date +%s)
  sed -n "/^browser: drive $bar_step: /,/^browser: drive $((bar_step + 1)): /p" "$log" \
    > "$perf_dir/bar-open"
  sed -n 's/^browser: command bar first frame in \([0-9.]*\) ms$/\1/p' "$perf_dir/bar-open" >> "$perf_dir/$2-bar"
  sed -n 's/^browser: command bar frame drawn in \([0-9.]*\) ms$/\1/p' "$perf_dir/bar-open" >> "$perf_dir/$2-drawn"
}
perf_every() {
  echo "$(perf_stats '%.1f' < "$1") ms over $2 opens; each: $(tr '\n' ' ' < "$1" | sed 's/ $//')"
}
perf_switches() {
  : > "$perf_dir/$1"
  : > "$perf_dir/$1-core"
  : > "$perf_dir/$1-keys"
  : > "$perf_dir/$1-rows"
  i=0
  for k in 2 3 4 5 6 7 8 1 2 3 4 5 6 7 8 1; do
    i=$((i + 1))
    perf_stamp
    pressed=$stamp
    send key "$k" cmd
    echo "$pressed" >> "$perf_dir/$1-keys"
    expect "^browser: selected [0-9]* in " "⌘$k didn't switch tabs"
    since=$(sed -n "/^browser: drive $step: /,\$p" "$log")
    tab=$(echo "$since" | sed -n 's/^browser: selected \([0-9]*\) in .*/\1/p' | head -1)
    echo "$since" | sed -n 's/^browser: selected [0-9]* in \([0-9.]*\) ms$/\1/p' | head -1 \
      >> "$perf_dir/$1-core"
    expect "^browser: title $tab [^ ]* shown " "tab $tab didn't say it was shown after ⌘$k"
    title=$(sed -n "/^browser: drive $step: /,\$p" "$log" |
      sed -n "s/^browser: title $tab \([^ ]* shown [0-9]* [0-9]*\)$/\1/p" | tail -1)
    shown=${title##* }
    echo $((shown - pressed)) >> "$perf_dir/$1"
    echo "loaded $step ${title% *} $pressed $shown" | sed 's/ shown / /' >> "$perf_dir/$1-rows"
    [ -z "${2:-}" ] || [ "$i" -gt 8 ] || sleep 1
  done
}
perf_session() {
  perf_until $((started + 30))
  perf_memory 1
  perf_row memory-1 "Memory, 1 tab" "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" \
    "Ardia 298 MB, Chrome 370 MB (gate: ≤ Chrome)"
  perf_idle idle-1
  perf_row idle-cpu-1 "Idle CPU, 1 tab" "$cpu" "Ardia 0.16 %, Chrome 0.2 %"
  perf_row idle-wakeups-1 "Idle wakeups, 1 tab" \
    "$wakeups /s ($wake_kinds over the minute)" "Ardia 5.27 /s, Chrome 6.77 /s"
  perf_until $((started + 120))
  perf_idle settled-1
  perf_row settled-cpu-1 "Idle CPU, 1 tab, settled" "$cpu" "Ardia 0.05 %"
  perf_row settled-wakeups-1 "Idle wakeups, 1 tab, settled" \
    "$wakeups /s ($wake_kinds over the minute)" "Ardia 3.11 /s"

  : > "$perf_dir/newtab"
  : > "$perf_dir/newtab-bar"
  : > "$perf_dir/newtab-drawn"
  for n in 2 3 4 5 6 7 8 9 10; do
    perf_open "p$n" newtab
  done
  perf_until $((loaded + 10))
  perf_memory 10
  perf_row memory-10 "Memory, 10 tabs" "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" \
    "Ardia 714 MB, Chrome 692 MB (gate: ≤ Chrome)"
  for n in 11 12 13 14 15 16 17 18 19 20; do
    perf_open "p$n" newtab
  done
  perf_until $((loaded + 15))
  perf_memory 20
  perf_row memory-20 "Memory, 20 tabs" "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" \
    "Ardia 1082 MB, Chrome 919 MB (gate: ≤ Chrome)"
  perf_row newtab "New tab, ↩ in ⌘T's bar to page painted" \
    "$(perf_stats '%.0f' < "$perf_dir/newtab") ms" "Ardia 54.9 ms, Chrome 54.3 ms (gate: ≤ Chrome)"
  perf_row newtab-bar "⌘T to its bar's first frame on screen, every open" \
    "$(perf_every "$perf_dir/newtab-bar" "$(wc -l < "$perf_dir/newtab" | tr -d ' ')")" "none of its own"
  perf_row newtab-drawn "⌘T to its bar's first frame drawn, every open" \
    "$(perf_every "$perf_dir/newtab-drawn" "$(wc -l < "$perf_dir/newtab" | tr -d ' ')")" "none of its own"
  perf_idle idle-20
  perf_row idle-cpu-20 "Idle CPU, 20 tabs" "$cpu" "Ardia 0.45 %, Chrome 0.62 % (gate: ≤ Chrome)"
  perf_row idle-wakeups-20 "Idle wakeups, 20 tabs" "$wakeups /s ($wake_kinds over the minute)" \
    "Ardia 13.56 /s, Chrome 30.86 /s (gate: ≤ Chrome)"
  perf_until $((loaded + 120))
  perf_idle settled-20
  perf_row settled-cpu-20 "Idle CPU, 20 tabs, settled" "$cpu" "Ardia 0.31 %"
  perf_row settled-wakeups-20 "Idle wakeups, 20 tabs, settled" \
    "$wakeups /s ($wake_kinds over the minute)" "Ardia 11.82 /s"

  perf_switches switch
  perf_row switch "Tab switch, key to page shown" "$(perf_stats '%.0f' < "$perf_dir/switch") ms on $on_cpu" \
    "Ardia 14 ms, Chrome 8 ms (gate: 16 ms)"
  perf_row switch-core "Tab switch, key to the core's report" \
    "$(perf_stats '%.1f' < "$perf_dir/switch-core") ms on $on_cpu" "none of its own"

  : > "$perf_dir/newwindow"
  for _ in 1 2 3; do
    send key n cmd
    expect_late '^browser: new window first frame at [0-9.]* ms$' "⌘N's window drew no frame"
    sed -n "/^browser: drive $step: /,\$p" "$log" |
      sed -n 's/^browser: new window first frame at \([0-9.]*\) ms$/\1/p' | head -1 >> "$perf_dir/newwindow"
    opened=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
    expect_late '^browser: field Search or enter address has the keyboard$' "⌘N's window didn't give its field the caret"
    send key w cmd shift
    expect "^browser: window closed $opened\$" "⇧⌘W didn't close ⌘N's window"
  done
  perf_row newwindow "New window, ⌘N to first frame" \
    "$(perf_stats '%.1f' < "$perf_dir/newwindow") ms" "Ardia 79.9 ms, Chrome 100 ms"

  : > "$perf_dir/library"
  for _ in 1 2 3 4 5; do
    send key l cmd shift
    expect_late '^browser: library [a-z]* first frame at [0-9.]* ms$' "⇧⌘L's Library drew no frame"
    sed -n "/^browser: drive $step: /,\$p" "$log" |
      sed -n 's/^browser: library [a-z]* first frame at \([0-9.]*\) ms$/\1/p' | head -1 >> "$perf_dir/library"
    expect '^browser: library shown$' "⇧⌘L didn't open the Library"
    send key l cmd shift
    expect '^browser: library hidden$' "⇧⌘L didn't close the Library"
  done
  perf_row library "Library, ⇧⌘L to first frame" \
    "$(perf_stats '%.1f' < "$perf_dir/library") ms" "none of its own"

  for _ in $(seq 19); do
    send key w cmd
    expect '^browser: today ' "⌘W didn't close a tab"
    expect '^browser: selected [0-9]' "⌘W didn't show another tab"
  done
  [ "$(today | wc -w | tr -d ' ')" = 1 ] || fail "⌘W 19 times didn't leave 1 tab: $(today)"
  perf_until $(($(date +%s) + 30))
  perf_memory closed
  perf_row memory-closed "Memory, back to 1 tab after 20" "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" \
    "Ardia 358 MB, Chrome 406 MB"
}
if [ "$active" = 1 ]; then
  perf_session
else
  echo "skip: perf's session. Browser wasn't the active app, so the page didn't get its keys."
fi
exec 3>&-
quit

traced_tsv="$perf_dir/traced-switches.tsv"
perf_traced() {
  perf_trace_file=$1 perf_trace_log=$2
  shift 2
  since=$(wc -l < "$perf_trace_log")
  echo "trace start $trace_categories" >&5
  perf_cdp_await "$perf_trace_log" "$since" '^cdp: tracing$' "DevTools didn't start tracing"
  "$@"
  since=$(wc -l < "$perf_trace_log")
  echo "trace end $perf_dir/$perf_trace_file" >&5
  perf_cdp_await "$perf_trace_log" "$since" "^cdp: traced $perf_dir/$perf_trace_file" \
    "DevTools didn't write $perf_trace_file"
  ! tail -n +$((since + 1)) "$perf_trace_log" | grep -q "^cdp: traced .* lossy$" ||
    echo "perf: $perf_trace_file: the browser dropped some of the trace"
}
perf_trace() {
  perf_trace_browser=$3 perf_trace_rows=$4 perf_trace_app=$5
  perf_trace_at=$1 perf_trace_via=$2
  shift 5
  perf_traced "$perf_trace_at" "$perf_trace_via" "$@"
  [ -s "$traced_tsv" ] || printf 'browser\tkind\tpage\tshown\tkey_ms\tshown_ms\ttab_state\tspan_ms\tselected_ms\tlet_go_ms\n' > "$traced_tsv"
  python3 -I check/switch_table.py "$perf_trace_browser" "$perf_dir/$perf_trace_file" \
    "$perf_dir/$perf_trace_rows" ${perf_trace_app:+"$perf_trace_app"} >> "$traced_tsv" 2> "$perf_dir/traced-missing" ||
    fail "$perf_trace_file lacks spans ($trace_categories): $(tr '\n' ';' < "$perf_dir/traced-missing")"
}
perf_cdp_await() {
  for _ in $(seq 600); do
    tail -n +$(($2 + 1)) "$1" | grep -q "$3" && return 0
    kill -0 "$pid" 2> /dev/null || fail "the browser exited, waiting for: $4"
    sleep 0.1
  done
  fail "$4: $(tail -3 "$1")"
}
perf_saw() {
  for _ in $(seq 100); do
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q "$1" && return 0
    sleep 0.1
  done
  return 1
}
perf_traced_ilo() {
  perf_switches traced-switch spaced
  : > "$perf_dir/traced-unloaded"
  send age 7200
  perf_stamp
  pressed=$stamp
  send key 2 cmd
  perf_saw 'browser: idle tabs checked$' ||
    { echo "perf: unseen 2 hours, ⌘2 didn't check for idle tabs, so no switches to tabs without their page"; return 0; }
  perf_saw "^browser: title [0-9]* t19 shown " &&
    title=$(sed -n "/^browser: drive $step: /,\$p" "$log" | sed -n "s/^browser: title [0-9]* \(t19 shown [0-9]* [0-9]*\)$/\1/p" | tail -1) &&
    echo "check $step ${title% *} $pressed ${title##* }" | sed 's/ shown / /' >> "$perf_dir/traced-switch-rows"
  for k in 3 4 5 6; do
    unloaded=t$((21 - k))
    perf_stamp
    pressed=$stamp
    send key "$k" cmd
    perf_saw "^browser: selected [0-9]* in " || { echo "perf: ⌘$k didn't switch to $unloaded"; return 0; }
    tab=$(sed -n "/^browser: drive $step: /,\$p" "$log" | sed -n 's/^browser: selected \([0-9]*\) in .*/\1/p' | head -1)
    if ! perf_saw "browser: tab $tab has its page" || ! perf_saw "^browser: title $tab $unloaded shown 0 "; then
      echo "perf: tab $tab, $unloaded by ⌘$k, didn't get its page back and say it was shown"
      return 0
    fi
    shown=$(sed -n "/^browser: drive $step: /,\$p" "$log" | sed -n "s/^browser: title $tab $unloaded shown 0 //p" | tail -1)
    echo $((shown - pressed)) >> "$perf_dir/traced-unloaded"
    echo "unloaded $step $unloaded 0 $pressed $shown" >> "$perf_dir/traced-switch-rows"
  done
}
perf_traced_rows() {
  perf_row "$1" "$2, traced, to page shown" "$(perf_stats '%.0f' < "$perf_dir/$1") ms" "untraced's"
  perf_row "$1-span" "$2, traced, Chrome's span, tab strip to frame shown" \
    "$(awk -F '\t' -v b="$3" '$1 == b && $2 == "loaded" { print $8 }' "$traced_tsv" | perf_stats '%.1f') ms" \
    "Chrome 8 ms (gate: 16 ms)"
}
if [ -n "${CHECK_TRACE_CATEGORIES:-}" ] && [ "$active" = 1 ]; then
  log="$perf_dir/traced.log"
  cdp_log="$perf_dir/traced-cdp.log"
  step=0
  rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
  scratch=$(mktemp -d)
  start_with_cdp "$page?t1" "$profile_dir" ""
  await "^browser: title [0-9]* t1 fcp " || fail "the traced launch's first page didn't paint"
  send click $page_point
  [ "$active" = 1 ] || fail "Browser wasn't the active app for the traced switches"
  : > "$perf_dir/traced-newtab"
  : > "$perf_dir/traced-newtab-bar"
  : > "$perf_dir/traced-newtab-drawn"
  perf_traced_opens() {
    for n in 2 3 4; do
      perf_open "t$n" traced-newtab
    done
  }
  perf_traced trace-ilo-newtab.json "$cdp_log" perf_traced_opens
  for n in $(seq 5 20); do
    perf_open "t$n" traced-newtab
  done
  perf_until $((loaded + 15))
  perf_trace trace-ilo.json "$cdp_log" ilo traced-switch-rows "$log" perf_traced_ilo
  perf_traced_rows traced-switch "Tab switch" ilo
  [ ! -s "$perf_dir/traced-unloaded" ] || perf_row traced-unloaded \
    "Tab switch to a tab without its page, traced, key to page shown" \
    "$(perf_stats '%.0f' < "$perf_dir/traced-unloaded") ms" "none of its own"
  quit
  exec 5>&-
  kill "$helper" 2> /dev/null || true
  helper=
  rm -rf "$scratch"
  scratch=
fi

if [ -n "${CHECK_CHROME:-}" ]; then
  chrome=$CHECK_CHROME
  chrome_procs=${chrome%/MacOS/*}
  [ "$(uname)" = Darwin ] || chrome_procs=$chrome
elif [ -z "${CI:-}" ]; then
  chrome=none
elif [ "$(uname)" = Darwin ]; then
  chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
  chrome_procs="/Applications/Google Chrome.app/Contents"
elif windows; then
  chrome="/c/Program Files/Google/Chrome/Application/chrome.exe"
  chrome_procs="C:/Program Files/Google/Chrome/Application/chrome.exe"
else
  chrome=/opt/google/chrome/chrome
  chrome_procs=/opt/google/chrome/chrome
fi
chrome_dir="$PWD/$perf_dir/chrome-profile"
chrome_profile=$chrome_dir
! windows || chrome_profile="$(cygpath -w "$chrome_profile")"
chrome_launches=0
chrome_at=
if [ "$(uname)" = Darwin ] && [ "$chrome" != none ]; then
  chrome_display=$(display_bounds)
  chrome_at=$(echo "$chrome_display" | awk '{ print $1 + 40, $2 + 40 }')
fi
chrome_launch() {
  chrome_url="$page?$1"
  shift
  chrome_launches=$((chrome_launches + 1))
  log="$perf_dir/chrome-$chrome_launches.log"
  rm -f "$chrome_dir/DevToolsActivePort"
  perf_stamp
  launched=$stamp
  # shellcheck disable=SC2046
  "$chrome" --user-data-dir="$chrome_profile" --no-first-run --no-default-browser-check \
    --use-mock-keychain --password-store=basic --remote-debugging-port=0 \
    $([ -z "$chrome_at" ] || echo "--window-position=${chrome_at% *},${chrome_at#* }" \
      --window-size=1280,800) "$@" "$chrome_url" < /dev/null >> "$perf_dir/chrome.log" 2>&1 &
  pid=$!
  chrome_pid=$pid
  echo "$pid" >> "$perf_dir/chrome-pids"
  tries=0
  until grep -q '^/devtools/browser/' "$chrome_dir/DevToolsActivePort" 2> /dev/null; do
    kill -0 "$pid" 2> /dev/null || return 1
    tries=$((tries + 1))
    [ "$tries" -le 600 ] || fail "Chrome's DevTools didn't listen within 60 s of its launch"
    sleep 0.1
  done
  chrome_socket="ws://127.0.0.1:$(tr -d '\r' < "$chrome_dir/DevToolsActivePort" | sed -n 1p)$(
    tr -d '\r' < "$chrome_dir/DevToolsActivePort" | sed -n 2p)"
  case $chrome_socket in
  ws://127.0.0.1:[0-9]*/devtools/browser/*) ;;
  *) fail "Chrome's DevToolsActivePort didn't say where it listens: $chrome_socket" ;;
  esac
  rm -f "$perf_dir/chrome-cdp"
  mkfifo "$perf_dir/chrome-cdp"
  cat "$perf_dir/chrome-cdp" | python3 -I -u check/cdp.py --socket "$chrome_socket" > "$log" 2>&1 &
  exec 5> "$perf_dir/chrome-cdp"
  echo titles >&5
  if [ -n "$chrome_at" ]; then
    echo window >&5
    chrome_await "^cdp: window " "Chrome's DevTools didn't say where its window is"
    at=$(grep '^cdp: window ' "$log" | tail -1 | cut -d' ' -f3-)
    if ! echo "$chrome_display $at" | awk '{ exit !($5 >= $1 && $6 >= $2 && $5 + $7 <= $1 + $3 &&
      $6 + $8 <= $2 + $4) }'; then
      chrome_quit
      fail "Chrome's window opened at $at, not inside the app's display, $chrome_display"
    fi
  fi
}
chrome_await() {
  for _ in $(seq 300); do
    tail -n +$((${3:-0} + 1)) "$log" | grep -q "$1" && return 0
    kill -0 "$pid" 2> /dev/null || fail "Chrome exited, waiting for: $2"
    sleep 0.1
  done
  fail "$2"
}
chrome_stamp() {
  tail -n +$((${3:-0} + 1)) "$log" | sed -n "s/^cdp: title [^ ]* $1 $2 \([0-9]* \)\{0,1\}//p" | head -1
}
chrome_histogram() {
  for _ in $(seq 50); do
    since=$(wc -l < "$log")
    echo "histogram $1" >&5
    chrome_await "^cdp: histogram $1 " "Chrome's DevTools didn't answer for $1" "$since"
    sum=$(tail -n +$((since + 1)) "$log" | sed -n "s/^cdp: histogram $1 \([0-9]*\) [0-9]*$/\1/p" | head -1)
    [ -z "$sum" ] || { echo "$sum"; return; }
    sleep 0.1
  done
}
chrome_open() {
  since=$(wc -l < "$log")
  echo "open $page?$1" >&5
  chrome_await "^cdp: title [^ ]* $1 fcp " "Chrome's $1 didn't paint in its new tab" "$since"
  typed=$(tail -n +$((since + 1)) "$log" | sed -n 's/^cdp: opening at \([0-9]*\)$/\1/p' | head -1)
  echo $(($(chrome_stamp "$1" fcp "$since") - typed)) >> "$perf_dir/$2"
  loaded=$(date +%s)
}
chrome_switches() {
  : > "$perf_dir/$2"
  : > "$perf_dir/$2-keys"
  : > "$perf_dir/$2-rows"
  i=0
  for k in 2 3 4 5 6 7 8 1 2 3 4 5 6 7 8 1; do
    i=$((i + 1))
    n=$((21 - k))
    [ "$k" != 1 ] || n=20
    tab=$(sed -n "s/^cdp: title \([^ ]*\) $1$n fcp .*/\1/p" "$log" | head -1)
    since=$(wc -l < "$log")
    echo "activate $tab" >&5
    chrome_await "^cdp: title $tab $1$n shown " "Chrome's $1$n didn't say it was shown" "$since"
    pressed=$(tail -n +$((since + 1)) "$log" | sed -n "s/^cdp: activating $tab at \([0-9]*\)$/\1/p" | head -1)
    count=$(tail -n +$((since + 1)) "$log" | sed -n "s/^cdp: title $tab $1$n shown \([0-9]*\) .*/\1/p" | head -1)
    shown=$(chrome_stamp "$1$n" shown "$since")
    echo "$pressed" >> "$perf_dir/$2-keys"
    echo $((shown - pressed)) >> "$perf_dir/$2"
    echo "loaded - $1$n $count $pressed $shown" >> "$perf_dir/$2-rows"
    [ -z "${3:-}" ] || [ "$i" -gt 8 ] || sleep 1
  done
}
chrome_quit() {
  exec 5>&-
  if windows; then
    taskkill //PID "$(cat "/proc/$chrome_pid/winpid")" > /dev/null 2>&1 || true
  else
    kill -INT "$chrome_pid" 2> /dev/null || true
  fi
  for _ in $(seq $((${1:-20} * 2))); do
    perf_snap chrome-left
    python3 -I check/usage.py memory "$perf_dir/chrome-left.json" | grep -q ' 0$' && return 0
    sleep 0.5
  done
  echo "Chrome didn't quit in ${1:-20} s, so it's ended"
  python3 -I -c 'import json, sys; sys.stdout.buffer.write("".join("%s\n" % p for p in json.load(open(sys.argv[1]))["procs"]).encode())' \
    "$perf_dir/chrome-left.json" | while read -r left; do
    if windows; then taskkill //F //PID "$left" > /dev/null 2>&1; else kill -9 "$left" 2> /dev/null; fi
  done || true
  for _ in $(seq 20); do
    perf_snap chrome-left
    python3 -I check/usage.py memory "$perf_dir/chrome-left.json" | grep -q ' 0$' && return 0
    sleep 0.5
  done
  fail "Chrome's processes outlived it: $(python3 -I check/usage.py kinds "$perf_dir/chrome-left.json")"
}
if [ "$active" != 1 ]; then
  :
elif [ ! -x "$chrome" ]; then
  if [ -n "${CI:-}" ] || [ -n "${CHECK_CHROME:-}" ]; then
    echo "skip: perf's Chrome on this runner. It has none at $chrome."
  else
    echo "skip: perf's Chrome. Off CI, CHECK_CHROME names the one to run, as the owner's own never is."
  fi
elif [ -z "${CI:-}" ] && [ "$(uname)" = Darwin ] && [ "$(defaults read "$chrome_procs/Info" \
  CFBundleIdentifier 2> /dev/null)" = com.google.Chrome ]; then
  echo "skip: perf's Chrome. CHECK_CHROME names a Google Chrome, which a run off CI never" \
    "launches; name a copy of its own, such as Chrome for Testing."
else
  snap_procs=$chrome_procs
  : > "$perf_dir/chrome.log"
  # shellcheck disable=SC2046
  if ! chrome_launch warm $(crlset_flags "$PWD/$perf_dir/crlset-chrome-warm.log" fast) ||
    ! sleep 15 || ! kill -0 "$pid" 2> /dev/null; then
    echo "skip: perf's Chrome on this runner. It didn't stay open: $(tail -3 "$perf_dir/chrome.log")"
  else
    crlset_await "$PWD/$perf_dir/crlset-chrome-warm.log" "$chrome_dir" $((launched / 1000)) \
      "Chrome's"
    chrome_quit
    : > "$perf_dir/chrome-link"
    : > "$perf_dir/chrome-on-screen"
    for n in 1 2 3 4 5; do
      chrome_launch "cl$n" || fail "Chrome didn't stay open for launch $n: $(tail -3 "$perf_dir/chrome.log")"
      chrome_await "^cdp: title [^ ]* cl$n fcp " "Chrome's launch $n didn't paint its page"
      echo $(($(chrome_stamp "cl$n" fcp) - launched)) >> "$perf_dir/chrome-link"
      shown=$(chrome_histogram Startup.BrowserWindowDisplay)
      [ -n "$shown" ] || fail "Chrome's launch $n timed no window shown"
      main=$(chrome_histogram Startup.LoadTime.ProcessCreateToApplicationStart)
      [ -n "$main" ] || fail "Chrome's launch $n timed no start to its main"
      if [ "$(uname)" = Linux ]; then
        fraction=$(python3 -I -c 'import time
boot = next(int(l.split()[1]) for l in open("/proc/stat") if l.startswith("btime "))
print(int((time.clock_gettime(time.CLOCK_REALTIME) - time.clock_gettime(time.CLOCK_BOOTTIME) - boot) * 1000))')
        echo "$main $fraction" >> "$perf_dir/chrome-start-to-main"
        main=$((main - fraction))
      fi
      echo $((main + shown)) >> "$perf_dir/chrome-on-screen"
      chrome_quit
    done
    perf_row chrome-launch-link "Chrome here, launch, link to page painted" \
      "$(perf_stats '%.0f' < "$perf_dir/chrome-link") ms" "ilo's"
    perf_row chrome-launch-window "Chrome here, launch, window on screen" \
      "$(perf_stats '%.0f' < "$perf_dir/chrome-on-screen") ms" "ilo's, the gate"

    crlset_log="$PWD/$perf_dir/crlset-chrome.log"
    crlset_dir=$chrome_dir
    crlset_who="Chrome's"
    # shellcheck disable=SC2046
    chrome_launch c1 $(crlset_flags "$crlset_log") ||
      fail "Chrome didn't stay open for its session: $(tail -3 "$perf_dir/chrome.log")"
    chrome_await "^cdp: title [^ ]* c1 fcp " "Chrome's session's first page didn't paint"
    started=$((launched / 1000))
    perf_until $((started + 30))
    perf_memory chrome-1
    perf_row chrome-memory-1 "Chrome here, memory, 1 tab" \
      "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" "ilo's, the gate"
    echo "titles off" >&5
    perf_idle chrome-idle-1
    perf_row chrome-idle-cpu-1 "Chrome here, idle CPU, 1 tab" "$cpu" "ilo's"
    perf_row chrome-idle-wakeups-1 "Chrome here, idle wakeups, 1 tab" \
      "$wakeups /s ($wake_kinds over the minute)" "ilo's"
    perf_until $((started + 120))
    perf_idle chrome-settled-1
    perf_row chrome-settled-cpu-1 "Chrome here, idle CPU, 1 tab, settled" "$cpu" "ilo's"
    perf_row chrome-settled-wakeups-1 "Chrome here, idle wakeups, 1 tab, settled" \
      "$wakeups /s ($wake_kinds over the minute)" "ilo's"
    echo titles >&5
    : > "$perf_dir/chrome-newtab"
    for n in 2 3 4 5 6 7 8 9 10; do
      chrome_open "c$n" chrome-newtab
      perf_until $((typed / 1000 + 2))
    done
    perf_until $(($(date +%s) + 10))
    perf_memory chrome-10
    perf_row chrome-memory-10 "Chrome here, memory, 10 tabs" \
      "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" "ilo's, the gate"
    for n in 11 12 13 14 15 16 17 18 19 20; do
      chrome_open "c$n" chrome-newtab
      perf_until $((typed / 1000 + 2))
    done
    perf_until $(($(date +%s) + 15))
    perf_memory chrome-20
    perf_row chrome-memory-20 "Chrome here, memory, 20 tabs" \
      "${memory% *} MiB, ${memory#* } processes ($kinds)$settled" "ilo's, the gate"
    perf_row chrome-newtab "Chrome here, new tab, cdp.py's stamp to page painted" \
      "$(perf_stats '%.0f' < "$perf_dir/chrome-newtab") ms" "ilo's, the gate"
    echo "titles off" >&5
    perf_idle chrome-idle-20
    perf_row chrome-idle-cpu-20 "Chrome here, idle CPU, 20 tabs" "$cpu" "ilo's, the gate"
    perf_row chrome-idle-wakeups-20 "Chrome here, idle wakeups, 20 tabs" \
      "$wakeups /s ($wake_kinds over the minute)" "ilo's, the gate"
    perf_until $((loaded + 120))
    perf_idle chrome-settled-20
    perf_row chrome-settled-cpu-20 "Chrome here, idle CPU, 20 tabs, settled" "$cpu" "ilo's"
    perf_row chrome-settled-wakeups-20 "Chrome here, idle wakeups, 20 tabs, settled" \
      "$wakeups /s ($wake_kinds over the minute)" "ilo's"
    echo titles >&5
    chrome_switches c chrome-switch
    perf_row chrome-switch "Chrome here, tab switch, cdp.py's stamp to page shown" \
      "$(perf_stats '%.0f' < "$perf_dir/chrome-switch") ms on $on_cpu" "ilo's, the gate"
    chrome_quit
    if [ -n "${CHECK_TRACE_CATEGORIES:-}" ]; then
      chrome_launch t1 || fail "Chrome didn't stay open for its traced switches: $(tail -3 "$perf_dir/chrome.log")"
      chrome_await "^cdp: title [^ ]* t1 fcp " "Chrome's traced launch didn't paint its page"
      : > "$perf_dir/chrome-traced-newtab"
      chrome_traced_opens() {
        for n in $(seq "$1" "$2"); do
          chrome_open "t$n" chrome-traced-newtab
          perf_until $((typed / 1000 + 2))
        done
      }
      perf_traced trace-chrome-newtab.json "$log" chrome_traced_opens 2 4
      chrome_traced_opens 5 20
      perf_until $((loaded + 15))
      perf_trace trace-chrome.json "$log" chrome chrome-traced-switch-rows "" \
        chrome_switches t chrome-traced-switch spaced
      perf_traced_rows chrome-traced-switch "Chrome here, tab switch" chrome
      chrome_quit
    fi
    python3 -I - "$perf_dir" << 'PY' | tee "$perf_dir/gate.txt"
import json, os, statistics, sys

d = sys.argv[1]
def memory(name):
    with open(os.path.join(d, f"memory-{name}.json")) as f:
        return sum(p[3] for p in json.load(f)["procs"].values()) / 1048576
def unsettled(*samples):
    for who, name in samples:
        with open(os.path.join(d, f"crlset-{name}")) as f:
            if not f.read().strip():
                yield f"{who} CRLSet never arrived"
def idle(name, column):
    with open(os.path.join(d, f"{name}.txt")) as f:
        return statistics.median(float(line.split()[column]) for line in f)
def median(name):
    with open(os.path.join(d, name)) as f:
        return statistics.median(float(line) for line in f if line.strip())
def sets(n):
    return list(unsettled(("ilo's", n), ("Chrome's", f"chrome-{n}")))
for label, ilo, chrome, unit, fails, apart in [
    ("launch, link to page painted", median("link"), median("chrome-link"), "ms", False, []),
    ("launch, window on screen", median("on-screen"), median("chrome-on-screen"), "ms", False, []),
    # ilo's from the shell's clock, whose process start is in it, Chrome's from cdp.py's.
    ("new tab to page painted, ilo's with its clock's start", median("newtab"),
     median("chrome-newtab"), "ms", False, []),
    ("tab switch to page shown, ilo's with its clock's start", median("switch"),
     median("chrome-switch"), "ms", False, []),
    ("idle CPU, 1 tab, settled", idle("settled-1", 0), idle("chrome-settled-1", 0), "%", False, []),
    ("idle CPU, 20 tabs, settled", idle("settled-20", 0), idle("chrome-settled-20", 0), "%", False,
     []),
    ("idle wakeups, 1 tab, settled", idle("settled-1", 1), idle("chrome-settled-1", 1), "/s", False,
     []),
    ("idle wakeups, 20 tabs, settled", idle("settled-20", 1), idle("chrome-settled-20", 1), "/s",
     False, []),
    ("memory, 1 tab", memory("1"), memory("chrome-1"), "MiB", False, sets("1")),
    ("memory, 10 tabs", memory("10"), memory("chrome-10"), "MiB", True, sets("10")),
    ("memory, 20 tabs", memory("20"), memory("chrome-20"), "MiB", True, sets("20")),
    ("idle CPU, 1 tab", idle("idle-1", 0), idle("chrome-idle-1", 0), "%", False, []),
    ("idle CPU, 20 tabs", idle("idle-20", 0), idle("chrome-idle-20", 0), "%", False, []),
    ("idle wakeups, 1 tab", idle("idle-1", 1), idle("chrome-idle-1", 1), "/s", False, []),
    ("idle wakeups, 20 tabs", idle("idle-20", 1), idle("chrome-idle-20", 1), "/s", False, []),
]:
    by = f"{(ilo / chrome - 1) * 100:+.0f} %" if chrome else "Chrome none"
    if apart:
        missed = "not settled: " + ", ".join(apart)
    elif fails and chrome and ilo > chrome * 1.1:
        missed = "missed"
    else:
        missed = "fails over +10 %" if fails else "reports"
    print(f"perf: gate, {label}: ilo {ilo:.2f} {unit}, Chrome here {chrome:.2f} {unit} ({by}), {missed}")
PY
  fi
  snap_procs=
fi
missed=$(grep ', missed$' "$perf_dir/gate.txt" 2> /dev/null | sed 's/^perf: gate, //; s/: ilo .*(\(.*\)), missed$/ \1/' |
  tr '\n' ';' | sed 's/;$//; s/;/; /g')
[ -z "$missed" ] || fail "ilo took more than 10 % over Chrome on this runner: $missed (#456), on $on_cpu"
apart=$(grep -E '^perf: gate, memory, (10|20) tabs: .*, not settled: ' "$perf_dir/gate.txt" 2> /dev/null |
  sed 's/^perf: gate, memory, \([0-9]*\) tabs: .*, not settled: /\1 tabs, /' | tr '\n' ';' |
  sed 's/;$//; s/;/; /g')
[ -z "$apart" ] || echo "skip: the gate on memory, as a browser's CRLSet hadn't arrived: $apart"
within="ilo's memory at 10 and 20 tabs within 10 % of Chrome's here"
[ -z "$apart" ] || within="ilo's memory within 10 % of Chrome's where both had their CRLSet"
echo "ok: perf measured $(wc -l < "$perf_dir/rows.tsv" | tr -d ' ') rows against #456's targets," \
  "and $within; each time from a key" \
  "includes the shell's clock ($perf_clock), $clock ms. Rows:" \
  "$perf_dir/rows.tsv, usage snapshots: $perf_dir/"
