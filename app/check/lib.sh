cased() {
  if [ "$(uname)" = Darwin ]; then
    printf '%s\n' "$1"
    return
  fi
  printf '%s\n' "$1" | awk '{
    first = 1
    quoted = 0
    n = split($0, words, / /)
    for (i = 1; i <= n; i++) {
      word = words[i]
      noun = word
      sub(/,$/, "", noun)
      sub(/…$/, "", noun)
      if (word ~ /^“/) quoted = 1
      keep = first || quoted || noun ~ /^[A-Z][A-Z]+s?$/ || noun == "Space" || noun == "Spaces" || noun == "Library" || noun == "Markdown"
      printf "%s%s", (i > 1 ? " " : ""), (keep ? word : tolower(word))
      if (word ~ /”/) quoted = 0
      first = word ~ /,$/ || word == "›"
    }
    printf "\n"
  }'
}

colors=$(cased "Edit Theme Color…")
themed=$(cased "$colors, Remove Theme Color")
panel_at() {
  local glass=0
  [ "$(uname)" = Darwin ] && glass=1
  awk -v part="$1" -v a="${2:-0}" -v b="${3:-0}" -v glass="$glass" '
    /^\[/ { inside = ($0 == "[theme-panel]"); next }
    inside && $2 == "=" {
      t[$1] = $3
      if ($1 == "palette-colors") t[$1] = gsub(/,/, ",") + 1
    }
    END {
      p = t["padding"]; w = t["width"]; inner = w - 2 * p
      palettes = p + t["head"] + t["gap"] + t["label"] + t["palettes-gap"]
      pad = palettes + t["slot"] + t["gap"]
      chip = pad + t["pad-height"] - t["chip-inset"] - t["chip-height"] / 2
      bars = pad + t["pad-height"] + t["gap"]
      step = t["label"] + t["bar-label-gap"] + t["thumb"] + t["bar-gap"]
      note = bars + (glass ? 2 : 1) * step + t["label"] + t["bar-label-gap"] + t["thumb"] + t["gap"]
      if (part == "palette") {
        print p + t["slot"] / 2 + a * (inner - t["slot"]) / t["palette-colors"], palettes + t["slot"] / 2
      } else if (part == "look") {
        i = a == "light" ? 1 : a == "dark" ? 2 : 0
        print w - p - 3 * t["segment-width"] - t["segment-inset"] + (i + 0.5) * t["segment-width"], p + t["head"] / 2
      } else if (part == "field") {
        hue = atan2(b, a) / (2 * atan2(0, -1))
        if (hue < 0) hue += 1
        across = hue - t["hue-start"]
        if (across < 0) across += 1
        down = (sqrt(a * a + b * b) - t["light-top"]) / (t["light-bottom"] - t["light-top"])
        if (down < 0) down = 0
        if (down > 1) down = 1
        print p + t["dot-left"] + across * t["dot-pitch"] * (t["dots-across"] - 1), pad + t["dot-top"] + down * t["dot-pitch"] * (t["dots-down"] - 1)
      } else if (part == "plus") {
        print p + t["chip-inset"] + t["chip-left"] + a * (t["chip-dot"] + t["chip-gap"]) + t["plus"] / 2, chip
      } else if (part == "value") {
        print p + t["pad-width"] - t["chip-inset"] - t["field-width"] / 2, chip
      } else if (part == "bar") {
        if (a == "transparency" && !glass) exit 1
        i = a == "transparency" ? 1 : a == "grain" ? (glass ? 2 : 1) : 0
        print p + t["label-inset"] + t["thumb"] / 2 + b * (inner - 2 * t["label-inset"] - t["thumb"]), bars + i * step + t["label"] + t["bar-label-gap"] + t["thumb"] / 2
      } else if (part == "note") {
        print p + t["label-inset"] + a, note + t["label"] / 2
      } else if (part == "beside") {
        print t["beside"] + 0
      } else if (part == "size") {
        print w + 0, note + t["label"] + p
      }
    }' design/tokens.toml
}
panel_color() {
  awk -v n="$1" '
    /^\[/ { inside = ($0 == "[theme-panel]"); next }
    inside && $1 == "palette-colors" { line = $0; sub(/^[^[]*\[/, "", line); gsub(/[] ]/, "", line); split(line, counts, ",") }
    inside && $1 == "palettes" { line = $0; sub(/^[^[]*\[/, "", line); gsub(/[] ]/, "", line); split(line, colors, ",") }
    END { first = 1; for (i = 1; i < n; i++) first += counts[i]; c = colors[first]; sub(/^0x/, "", c); print c }' design/tokens.toml
}
channel() {
  echo $((0x$(printf %s "$1" | cut -c"$(($2 * 2 - 1))-$(($2 * 2))")))
}
near_color() {
  local i d
  for i in 1 2 3; do
    d=$(($(channel "$1" $i) - $(channel "$2" $i)))
    [ "$d" -le 2 ] && [ "$d" -ge -2 ] || return 1
  done
}
profile=$(cased "Set Profile › Default (checked), Set Profile › New Profile (disabled)")
into='\(Export “[^”]*” into Folder › [^,]*, \)*'
empty_profile=$(cased "Set Profile › Default (checked), Set Profile › New Profile")
app_name=$(cat branding/name)
product=$(cat branding/product)
checked_app_id=dev.browser.app
if [ "$(uname)" = Darwin ]; then
  checked_app_id=$(plutil -extract CFBundleIdentifier raw -o - "$app/Contents/Info.plist") || {
    echo "FAIL: $app has no CFBundleIdentifier for the check to quit it and keep its defaults by" >&2
    exit 1
  }
fi
app_id=$checked_app_id
cmd_key=metaKey
{ windows || [ "$(uname)" = Linux ]; } && cmd_key=ctrlKey
url_toast='^browser: toast shown Link copied \[share\]$'
[ "$(uname)" != Linux ] || url_toast='^browser: toast shown Link copied$'
page_point="600 400"
sidebar_point="100 400"

cleanup() {
  status=${1:-$?}
  if [ "$status" != 0 ] && [ -z "${failed:-}" ]; then
    echo "FAIL: ${run:-the check} stopped at a command that failed, with status $status, before saying why; the lines above are its last" >&2
  fi
  [ -z "${server:-}" ] || kill "$server" 2>/dev/null || true
  [ -z "${collector:-}" ] || kill "$collector" 2>/dev/null || true
  [ -z "${stuck:-}" ] || kill "$stuck" 2>/dev/null || true
  [ -z "${helper:-}" ] || kill "$helper" 2>/dev/null || true
  [ -z "${ilo_server:-}" ] || kill "$ilo_server" 2>/dev/null || true
  [ -z "${tls:-}" ] || kill "$tls" 2>/dev/null || true
  if [ -n "${others:-}" ] && windows; then
    for other in $others; do
      taskkill //F //T //PID "$(cat "/proc/$other/winpid" 2>/dev/null)" > /dev/null 2>&1 || true
    done
  elif [ -n "${others:-}" ]; then
    kill $others 2>/dev/null || true
  fi
  [ -z "${buses:-}" ] || kill $buses 2>/dev/null || true
  [ -z "${run_undo:-}" ] || $run_undo || true
  [ -z "${scratch:-}" ] || rm -rf "$scratch"
  [ -z "${dark_mode:-}" ] || switch_appearance "$dark_mode" ||
    echo "the check couldn't put the Mac's appearance back to dark mode $dark_mode, so the next check puts it back from $appearance_note" >&2
  [ -z "${bars:-}" ] || show_bars || true
  for _ in $(seq 60); do
    ls "$profile_dir"/Crashpad/new/*.dmp > /dev/null 2>&1 || break
    sleep 1
  done
  cp "$profile_dir"/Crashpad/*/*.dmp "$out/" 2>/dev/null || true
  kill -0 "$pid" 2>/dev/null || return 0
  if windows; then
    taskkill //F //T //PID "$(cat "/proc/$pid/winpid")" > /dev/null 2>&1 || true
    return 0
  fi
  kill "$pid" 2>/dev/null || return 0
  for _ in $(seq 10); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  kill -9 "$pid" 2>/dev/null || true
  pkill -9 -f "$procs" || true
}
fail() {
  failed=1
  echo "FAIL: $1" >&2
  if [ -n "${waited_for:-}" ]; then
    wait_report >&2
  else
    grep -v '^$' "$log" | tail -5 >&2
  fi
  if [ -n "${pid:-}" ] && [ -n "${out:-}" ] && kill -0 "$pid" 2>/dev/null; then
    end_captures
    ../tools/window-screenshot.sh "$pid" "$out/failed.png" > /dev/null 2>&1 || true
  fi
  exit 1
}
captures=
capturing() {
  captures="$captures$1 ${2:-}
"
}
end_captures() {
  while read -r capturer stop_file; do
    [ -n "$capturer" ] && kill -0 "$capturer" 2> /dev/null || continue
    if [ -n "$stop_file" ]; then
      touch "$stop_file"
      for _ in $(seq 50); do
        kill -0 "$capturer" 2> /dev/null || break
        sleep 0.1
      done
    fi
    kill "$capturer" 2> /dev/null || true
    wait "$capturer" 2> /dev/null || true
  done <<CAPTURES
$captures
CAPTURES
}
gone() {
  wait "$pid" 2>/dev/null && ended=0 || ended=$?
  fail "the app exited with status $ended"
}
count_off() {
  mkdir -p "$1"
  : > "$1/no-daily-count"
}
own_count_logs=
counted_nowhere() {
  waited_for=
  for counted in $(grep -rlx --include='*.log' 'browser: daily count sent' "$out" || true); do
    case " $own_count_logs " in
      *" $counted "*) ;;
      *)
        log=$counted
        fail "$counted says a daily count was sent with no server of the run's own: the launch needs count_off"
        ;;
    esac
  done
}
engine_changes=
engine_has() {
  local file said
  if [ -z "$engine_changes" ]; then
    if git rev-parse --is-inside-work-tree > /dev/null 2>&1; then
      said=$(../tools/engine-changes.sh 2>&1 > build/check/engine-changes) ||
        fail "the engine's changes couldn't be looked up, so whether it has ${*} is unknown: tools/engine-changes.sh said ${said:-nothing}"
      engine_changes=$(cat build/check/engine-changes)
    else
      [ -f build/engine-changes ] ||
        fail "this tree has no repository and build/engine-changes isn't there, so whether the engine has ${*} is unknown: build with ./build.sh where git is, and copy build/ with the app"
      engine_changes=$(cat build/engine-changes)
    fi
  fi
  for file in "$@"; do
    case $file in
      ../*) file=${file#../} ;;
      *) file=app/$file ;;
    esac
    ! printf '%s\n' "$engine_changes" | grep -qxF "$file" || return 1
  done
}
await() {
  wait_begins
  for _ in $(seq 300); do
    grep -q "$1" "$log" && return 0
    kill -0 "$pid" 2>/dev/null || {
      ran_out "$1" "" exited
      gone
    }
    sleep 0.1
  done
  ran_out "$1" ""
  return 1
}
wait_begins() {
  waited_for=
  wait_began=${SECONDS:-$(date +%s)}
}
ran_out() {
  waited_for=$1
  waited_from=$2
  waited_end=${3:-}
  waited_secs=$((${SECONDS:-$(date +%s)} - ${wait_began:-0}))
}
wait_report() {
  local plain= near= at=
  if [ "$waited_end" = exited ]; then
    echo "The app exited during a wait for a line matching: $waited_for"
  else
    echo "The wait ran out after ${waited_secs} s, for a line matching: $waited_for"
  fi
  if [ -n "$waited_from" ]; then
    echo "What the app logged from command $waited_from ($(sed -n "s/^browser: drive $waited_from: //p" "$log" | head -1)) on, the last 40 lines:"
    since "$waited_from" | grep -v '^$' | fold_alike | tail -40 | sed 's/^/  /'
    at=$(grep -n "^browser: drive $waited_from: " "$log" | head -1 | cut -d: -f1)
  else
    echo "What the app logged last, 40 lines:"
    grep -v '^$' "$log" | fold_alike | tail -40 | sed 's/^/  /'
  fi
  plain=$(printf '%s\n' "$waited_for" | sed 's/^\^//; s/[]$*.\\[].*//; s/ *$//')
  while [ "${plain% *}" != "$plain" ]; do
    near=$(awk -v plain="$plain" 'index($0, plain) == 1 { print NR ": " $0 }' "$log" | tail -5)
    if [ -n "$near" ]; then
      echo "The log's last lines starting \"$plain\", by line number${at:+ (command $waited_from is line $at)}:"
      printf '%s\n' "$near" | sed 's/^/  /'
      break
    fi
    plain=${plain% *}
  done
  [ -n "$near" ] || echo "No line in the log starts as the pattern does."
  waited_for=
}
fold_alike() {
  awk '
    function flush() {
      if (n == 1) print first
      else if (same) print first "  (" n " times)"
      else {
        print first
        if (n > 2) print "... " n - 2 " more like it ..."
        print last
      }
    }
    { key = $0; gsub(/[0-9]+/, "#", key) }
    n && key == run { n++; last = $0; if ($0 != first) same = 0; next }
    { if (n) flush(); run = key; first = last = $0; n = 1; same = 1 }
    END { if (n) flush() }'
}
forget_appearance() {
  rm -f "$profile_dir/Appearance"
  [ -e "$saved" ] || return 0
  sed 's/"appearance":[0-9]*/"appearance":0/' "$saved" > "$saved.forget" && mv "$saved.forget" "$saved"
  ! grep -q '"appearance":[12]' "$saved" ||
    fail "the profile kept its saved appearance, $(grep -o '"appearance":[0-9]*' "$saved")"
}
# Waits for a page of this launch to load, in any step, and sets $loaded_url, still encoded.
await_load() {
  local step=0
  event_within 30 core page.loaded '*' || fail "the page didn't load: $event_missed"
  loaded_url=$(field url)
}
stage() {
  grep '^browser: quit: ' "$log" | tail -1 | cut -c16- | grep . || echo "none"
}
hang_stacks() {
  local as=
  [ -z "${GITHUB_ACTIONS:-}" ] || as="sudo -n"
  command -v gdb > /dev/null || [ -z "$as" ] ||
    timeout 240 $as apt-get install -y -qq gdb > /dev/null 2>&1 ||
    { timeout 120 $as apt-get update -qq && timeout 240 $as apt-get install -y -qq gdb; } \
      > /dev/null 2>&1 || true
  echo "The app's threads, with each one's state:"
  for thread in /proc/"$1"/task/*; do
    echo "${thread##*/} $(cat "$thread/comm" 2>/dev/null)" \
      "$(sed 's/.*) //' "$thread/stat" 2>/dev/null | cut -d' ' -f1)"
  done
  command -v gdb > /dev/null || { echo "No gdb to read their stacks with."; return 0; }
  timeout 120 $as gdb -batch -nx -iex 'set print frame-arguments none' \
    -iex 'set print entry-values no' -p "$1" -ex 'thread apply all bt' 2>&1 |
    grep -v -e 'during file-backed mapping note processing' -e '^\[New LWP' \
      -e ': No such file or directory$'
}
exited() {
  if [ "$(uname)" = Darwin ] && kill -0 "$pid" 2>/dev/null &&
    grep -q '^browser: the last window closed, and the app keeps running without one$' "$log"; then
    # A Mac app stays running when its last window closes (#4406): quit it from the Dock.
    post quit 2>/dev/null || true
  fi
  exec 3>&-
  ticks=$((${1:-10} * 2))
  sampler=
  stopping=
  for tick in $(seq "$ticks"); do
    kill -0 "$pid" 2>/dev/null || break
    [ -n "$stopping" ] || ! grep -q '^browser: stopping$' "$log" || stopping=$tick
    if [ "$tick" = $((ticks - 3)) ] && [ "$(uname)" = Darwin ]; then
      sample "$pid" 2 -file "$out/hang.txt" > "$out/hang-sample.txt" 2>&1 &
      sampler=$!
    fi
    sleep 0.5
  done
  if ! kill -0 "$pid" 2>/dev/null; then
    [ -z "$sampler" ] || { wait "$sampler" || true; rm -f "$out/hang.txt" "$out/hang-sample.txt"; }
  else
    [ -z "$sampler" ] || wait "$sampler" || true
    late=
    for tick in $(seq 20); do
      kill -0 "$pid" 2>/dev/null || { late=$tick; break; }
      sleep 0.5
    done
    if [ -n "$late" ]; then
      why="the app quit late, within $(((late + 1) / 2)) s after the ${1:-10} s it had"
    else
      why="the app didn't quit in ${1:-10} s, nor in the 10 s after"
      ! windows || python3 -I check/app-windows.py list "$(cat "/proc/$pid/winpid")" \
        > "$out/hang.txt" 2>&1 || true
      if [ "$(uname)" = Linux ] && [ -z "${BROWSER_FLATPAK:-}" ]; then
        hang_stacks "$pid" > "$out/hang.txt" 2>&1 || true
        cat "$out/hang.txt"
      fi
    fi
    if [ -n "$stopping" ]; then
      why="$why; after stopping, its last stage was $(stage)"
    fi
    if [ -s "$out/hang.txt" ]; then
      fail "$why. Where it was: $out/hang.txt"
    elif [ -n "$sampler" ]; then
      fail "$why, and sample wrote nothing: $(tail -1 "$out/hang-sample.txt" 2>/dev/null)"
    fi
    fail "$why"
  fi
  wait "$pid" || fail "the app exited with status $?"
  if [ -n "$stopping" ] && [ $((tick - stopping)) -gt 4 ]; then
    echo "slow quit: the app ended $(((tick - stopping) * 500)) ms after stopping, its last stage $(stage)"
  fi
  for _ in $(seq 10); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.5
  done
  for _ in $(seq 10); do
    pgrep -f "$app/.*chrome_crashpad_handler" > /dev/null || break
    sleep 0.5
  done
  pgrep -f "$app/.*chrome_crashpad_handler" > /dev/null &&
    fail "Crashpad's handler outlived the app"
  pgrep -f "$procs" > /dev/null && fail "Chromium helper processes were left running"
  [ "$(uname)" != Darwin ] || echo "engine sites after the quit: $(engine_sites)"
  return 0
}
trace_categories=${CHECK_TRACE_CATEGORIES:-latency}
trace_mode=
[ "$trace_categories" = latency ] || trace_mode=--trace-startup-record-mode=record-continuously
quit_app() {
  if windows; then
    python3 -I check/app-windows.py close "$(cat "/proc/$pid/winpid")"
  elif [ "$(uname)" = Linux ]; then
    kill -INT "$(app_pid)"
  else
    osascript -e "tell application id \"$app_id\" to quit"
  fi
}
end_session() {
  if windows; then
    python3 -I check/app-windows.py end-session "$(cat "/proc/$pid/winpid")"
  else
    kill -TERM "$pid"
  fi
}
app_pid() {
  if [ -z "${BROWSER_FLATPAK:-}" ]; then
    echo "$pid"
    return
  fi
  for p in $(pgrep -f '^/app/ilo/chrome( |$)'); do
    tr '\0' '\n' < "/proc/$p/cmdline" 2>/dev/null | grep -q '^--type=' || { echo "$p"; return; }
  done
  echo "$pid"
}
window_pid() {
  awk '/^NSpid:/ { print $NF }' "/proc/$(app_pid)/status"
}
system_events_answers() {
  deadline=$((SECONDS + 30))
  while ! said=$(osascript -e 'with timeout of 5 seconds' \
    -e 'tell application "System Events" to get name' -e 'end timeout' 2>&1 > /dev/null); do
    case $said in
      *'(-600)'* | *'(-609)'* | *'(-1712)'*)
        if [ "$SECONDS" -lt "$deadline" ]; then
          sleep 0.5
          continue
        fi
        echo "System Events didn't answer an Apple event in 30 s: $said" >&2
        ;;
      *) echo "System Events turned an Apple event away: ${said:-osascript said nothing}" >&2 ;;
    esac
    return 1
  done
}
dark_mode_now() {
  system_events_answers &&
    osascript -e 'tell application "System Events" to tell appearance preferences to get dark mode'
}
appearance() {
  system_events_answers && osascript -e 'tell application "System Events"' \
    -e "tell appearance preferences to set dark mode to $1" -e 'end tell' > /dev/null
}
appearance_note="$HOME/Library/Caches/browser-app/check-appearance"
switch_appearance() {
  if [ "$1" = "$dark_mode" ]; then
    [ -f "$appearance_note" ] || return 0
    appearance "$1" && rm -f "$appearance_note"
    return
  fi
  mkdir -p "${appearance_note%/*}" && printf '%s\n' "$dark_mode" > "$appearance_note" || return
  system_events_answers || { rm -f "$appearance_note"; return 1; }
  appearance "$1" && return
  [ "$(dark_mode_now 2> /dev/null)" != "$dark_mode" ] || rm -f "$appearance_note"
  return 1
}
hide_bars() {
  system_events_answers || fail "System Events didn't answer, so the Dock couldn't hide"
  bars=$(osascript -e 'tell application "System Events" to get autohide of dock preferences') ||
    fail "System Events didn't say whether the Dock hides"
  bars="$bars $(defaults read -g _HIHideMenuBar 2>/dev/null || echo none)"
  osascript -e 'tell application "System Events" to set autohide of dock preferences to true' \
    > /dev/null || fail "System Events didn't hide the Dock"
  defaults write -g _HIHideMenuBar -bool true
}
show_bars() {
  set -- $bars
  bars=
  osascript -e "tell application \"System Events\" to set autohide of dock preferences to $1" \
    > /dev/null || echo "show_bars: System Events didn't put the Dock's autohide back to $1" >&2
  case $2 in
    none) defaults delete -g _HIHideMenuBar ;;
    1) defaults write -g _HIHideMenuBar -bool true ;;
    *) defaults write -g _HIHideMenuBar -bool false ;;
  esac
}
quit() {
  quit_app
  exited "$@"
}
ublock_stores() {
  local ublock=oghkpboejbohceocapipmnjifoklonij
  "$@" "$profile_dir/Default/IndexedDB/chrome-extension_${ublock}_0.indexeddb.leveldb" &&
    "$@" "$profile_dir/Default/Local Extension Settings/$ublock"
}
ublock_store_selfie() {
  local keys key
  keys=$(python3 -I check/leveldb_keys.py "$1") || return 1
  for key in staticMain staticExtFilteringEngine staticNetFilteringEngine; do
    printf '%s\n' "$keys" | LC_ALL=C grep -aq "selfie/$key\$" || return 1
  done
}
ublock_selfie() {
  ublock_stores ublock_store_selfie
}
ublock_store_note() {
  echo "$1"
  ls -lR "$1" "${1%.leveldb}.blob" 2> /dev/null || true
  python3 -I check/leveldb_keys.py "$1" | LC_ALL=C grep -ao 'selfie/.*' | sort | uniq -c
}
selfie_launch() {
  local run_log=$log stayed
  log=$2
  rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
  stayed=$(date +%s)
  BROWSER_URL="$1" BROWSER_PROFILE_DIR="$profile_dir" "$browser" < /dev/null > "$log" 2>&1 &
  pid=$!
  selfie_at=
  for _ in $(seq 180); do
    ublock_selfie && selfie_at=$(($(date +%s) - stayed)) && break
    kill -0 "$pid" 2> /dev/null || gone
    sleep 1
  done
  quit
  if [ -z "$selfie_at" ]; then
    ublock_stores ublock_store_note > "$out/selfie-stores.txt" 2>&1 || true
    fail "uBlock Origin wrote no selfie in a launch that stayed 180 s; its stores: $out/selfie-stores.txt"
  fi
  rm -f "$profile_dir/Spaces.json" "$profile_dir/launch-frame"
  log=$run_log
}
sway_xwayland() {
  [ "$(uname)" = Linux ] && [ "${BROWSER_HEADLESS:-xvfb}" != xvfb ] && [ -z "${WAYLAND_DISPLAY:-}" ]
}
skip_on_sway_xwayland() {
  sway_xwayland || return 0
  exec 3>&-
  quit
  echo "skip: $1: sway's Xwayland sends child windows' X focus back (#1646)"
  exit 0
}
kwin_blurs() {
  [ "${BROWSER_XVFB:-}" = kwin ] || return 1
  for _ in $(seq 20); do
    for window in $(xwininfo -root -children | awk '$1 ~ /^0x/ { print $1 }'); do
      xwininfo -id "$window" | grep -q 'Map State: IsViewable' || continue
      xprop -id "$window" _KDE_NET_WM_BLUR_BEHIND_REGION | grep -q ' = [0-9]' && return 0
    done
    sleep 0.1
  done
  return 1
}

# Typed events (#2561). check.sh names each run's $events_stem in BROWSER_DRIVE_EVENTS, and each
# driven app writes its own file, the stem with the app's pid, one line an event:
#   <seq> <step> <layer> <name> <subject> [key=value ...]
# Values are percent-encoded ASCII, and the checks compare the encoded form.
drive_events_file() {
  [ -n "${drive_events:-}" ] && [ "${drive_events_pid:-}" = "${pid:-}" ] && return 0
  local own=$pid
  if windows; then
    own=$(cat "/proc/$pid/winpid" 2> /dev/null) || own=
  elif [ -n "${BROWSER_FLATPAK:-}" ]; then
    own=$(window_pid 2> /dev/null) || own=
  fi
  drive_events=
  drive_events_pid=$pid
  [ -n "${events_stem:-}" ] && [ -n "$own" ] && drive_events="$events_stem.$own"
  return 0
}
# Sets $event to the first event of layer $1 named $2 about $3 (or about anything, for '*'), sent
# in this step or later, whose fields include each key=value after $3. Reads once; fails only if
# there is none.
event_now() {
  local layer=$1 name=$2 subject=$3
  shift 3
  drive_events_file
  [ -n "$drive_events" ] && [ -f "$drive_events" ] || return 1
  event=$(awk -v step="$step" -v layer="$layer" -v name="$name" -v subject="$subject" -v want="$*" '
    $2 >= step + 0 && $3 == layer && $4 == name && (subject == "*" || $5 == subject) {
      n = split(want, w, " "); ok = 1
      for (i = 1; i <= n; i++) {
        found = 0
        for (f = 6; f <= NF; f++) if ($f == w[i]) found = 1
        ok = ok && found
      }
      if (ok) { print; exit }
    }' "$drive_events")
  [ -n "$event" ]
}
# Waits up to $1 s for event_now's event $2 $3 $4 [key=value ...]. On a miss, returns 1 with
# $event_missed naming what it waited for and the step's events; fails if the app exits first.
event_within() {
  local secs=$1 deadline
  shift
  deadline=$((SECONDS + secs))
  drive_events_file
  wait_begins
  while :; do
    event_now "$@" && return 0
    if [ -n "${pid:-}" ] && ! kill -0 "$pid" 2> /dev/null; then
      event_now "$@" && return 0
      fail "the app exited during a wait for $* in step $step; the step's events:
$(step_events)"
    fi
    [ "$SECONDS" -lt "$deadline" ] || break
    sleep 0.02
  done
  event_missed="waited $secs s for $* in step $step; the step's events:
$(step_events)"
  return 1
}
step_events() {
  [ -n "${drive_events:-}" ] && [ -f "$drive_events" ] ||
    { echo "(none: no file${drive_events:+ $drive_events})"; return; }
  awk -v step="$step" '$2 == step + 0' "$drive_events" | tail -20
}
# Waits up to 10 s for the event $1 $2 $3 [key=value ...], as event_now finds it.
event() {
  event_within 10 "$@" || fail "$event_missed"
}
# The value of field $1 in $event, still encoded.
field() {
  echo "$event" | tr ' ' '\n' | sed -n "s/^$1=//p"
}
# No event $1 $2 $3 [key=value ...] in this step, read once the step's step.done is in.
no_event() {
  local had=${event:-}
  event_within 30 driver step.done - || fail "the driver didn't finish step $step: $event_missed"
  event=$had
  ! event_now "$@"
}
# An older app writes no events; a run driving one sets $logged_driver for it.
send_logged() {
  await "^browser: drive $step done" || fail "the driver didn't finish \"$*\""
  grep -q "^browser: drive $step: can't do that" "$log" && fail "the driver can't do \"$*\""
  local done
  done=$(grep "^browser: drive $step done" "$log")
  key=$(echo "$done" | sed 's/.*key \([^,]*\),.*/\1/')
  focus=$(echo "$done" | sed 's/.*focus \([^,]*\),.*/\1/')
  active=$(echo "$done" | sed 's/.*active \([01]\).*/\1/')
  marked=$(echo "$done" | sed 's/.*marked //')
}
send() {
  step=$((step + 1))
  echo "$*" >&3
  if [ -n "${logged_driver:-}" ]; then
    send_logged "$@"
    return
  fi
  event_within 30 driver step.done - || fail "the driver didn't finish \"$*\": $event_missed"
  local done=$event
  ! event_now driver step.refused - || fail "the driver can't do \"$*\""
  event=$done
  key=$(field key)
  focus=$(field focus)
  active=$(field active)
  marked=$(field marked)
}
menu_window_gone() {
  [ "$(uname)" = Darwin ] || return 0
  menu_size=$(sed -n 's/^browser: menu window at [0-9-]*,[0-9-]* \([0-9]*x[0-9]*\)$/\1/p' "$log" | tail -1)
  [ -n "$menu_size" ] || fail "the menu window didn't log its size"
  send onscreen
  listed=$(since | sed -n 's/^browser: onscreen //p' | tail -1)
  case " $listed " in
    *" $menu_size "*) fail "$1, and a window of the menu's size, $menu_size, is still on screen: $listed" ;;
  esac
}
post() {
  step=$((step + 1))
  echo "$*" >&3
}
click_placed() {
  at=$(grep "^browser: site controls $2 at " "$log" | tail -1 | sed "s/^browser: site controls $2 at //")
  [ -n "$at" ] || fail "the Site Controls didn't draw $2"
  "$1" click $at
}
share='\(, Share…\( (disabled)\)\?\|, Share › [^,]*\(, Share › [^,]*\)*\)\?'
expect() {
  wait_begins
  for _ in $(seq 100); do
    logged "$1" "${3:-}" && return 0
    exited_without "$1" "$2" "${3:-}"
    sleep 0.1
  done
  ran_out "$1" "${3:-$step}"
  fail "$2"
}
expect_late() {
  wait_begins
  for _ in $(seq 300); do
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q "$1" && return 0
    sleep 0.1
  done
  ran_out "$1" "$step"
  fail "$2"
}
expect_soon() {
  wait_begins
  for _ in $(seq 1000); do
    logged "$1" && return 0
    exited_without "$1" "$2"
    sleep 0.01
  done
  ran_out "$1" "$step"
  fail "$2"
}
expect_after() {
  wait_begins
  for _ in $(seq 100); do
    logged_after "$1" "$3" && return 0
    [ -z "${pid:-}" ] || kill -0 "$pid" 2>/dev/null || logged_after "$1" "$3" || {
      ran_out "$1" "$step" exited
      fail "the app exited: $2"
    }
    sleep 0.1
  done
  ran_out "$1" "$step"
  fail "$2"
}
logged_after() {
  local at
  at=$(since | grep -n "$2" | head -1 | cut -d: -f1)
  [ -n "$at" ] && since | tail -n +$((at + 1)) | grep -q "$1"
}
logged() {
  sed -n "/^browser: drive ${2:-$step}: /,\$p" "$log" | grep -q "$1"
}
exited_without() {
  [ -z "${pid:-}" ] || kill -0 "$pid" 2>/dev/null || logged "$1" "${3:-}" || {
    ran_out "$1" "${3:-$step}" exited
    fail "the app exited: $2"
  }
}
settings_drew() {
  local drew="^browser: settings drew ${1:-.*}\$" seen=
  wait_begins
  for _ in $(seq 100); do
    logged "$drew" && return 0
    exited_without "$drew" "Settings didn't draw ${1:-its tab}"
    sleep 0.1
  done
  ran_out "$drew" "$step"
  seen=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: settings visibility ' | tail -1)
  if [ -n "$seen" ]; then
    fail "Settings didn't draw ${1:-its tab}; the last report of its window since the command: ${seen#browser: settings }"
  fi
  fail "Settings didn't draw ${1:-its tab}; no report of its window's visibility came since the command"
}
settings_on_general() {
  expect '^browser: settings shown Overview$' "$1"
  settings_drew Overview
  send clickkey $(drawn "toolbar General")
  expect '^browser: settings tab General$' "a click on General didn't show its section"
  settings_drew General
}
drawn() {
  for _ in $(seq 100); do
    sed -n "s/^browser: settings $1 at //p" "$log" | tail -1 | grep . && return 0
    sleep 0.1
  done
  return 1
}
drawn_after() {
  for _ in $(seq 100); do
    awk -v state="$2" -v name="browser: settings $1 at " '
      $0 ~ state { at = "" }
      index($0, name) == 1 { at = substr($0, length(name) + 1) }
      END { if (at == "") exit 1; print at }' "$log" && return 0
    sleep 0.1
  done
  return 1
}
in_sight() {
  if [ -n "${2:-}" ]; then
    at=$(drawn_after "$1" "$2") || return 1
  else
    at=$(drawn "$1") || return 1
  fi
  sight=$(grep '^browser: settings card shows ' "$log" | tail -1 | cut -d' ' -f5-)
  [ -n "$sight" ] || return 0
  top=${sight%% to *}
  bottom=${sight##* to }
  y=${at#* }
  [ "$y" -ge "$top" ] && [ "$y" -le "$bottom" ] && return 0
  if [ "$y" -gt "$bottom" ]; then by=$((y - bottom + 32)); else by=$((y - top - 32)); fi
  send scrollkey "${at% *}" $(((top + bottom) / 2)) "$by" 1
  at=$(drawn_after "$1" "^browser: drive $step: ") || return 1
  for _ in 1 2 3; do
    y=${at#* }
    [ "$y" -ge "$top" ] && [ "$y" -le "$bottom" ] && return 0
    if [ "$y" -gt "$bottom" ]; then by=$((y - bottom + 32)); else by=$((y - top - 32)); fi
    send scrollkey "${at% *}" $(((top + bottom) / 2)) "$by" 1
    rest=$(drawn_after "$1" "^browser: drive $step: ") || return 0
    at=$rest
  done
  return 0
}
click_in_sight() {
  local at sight top bottom y by rest
  in_sight "$1" "${3:-}" || fail "Settings didn't draw $1"
  send "${2:-clickkey}" $at
}
new_window_bar() {
  expect '^browser: command new-tab via new window$' "the new window didn't ask for ⌘T's bar"
  expect '^browser: resting field has the keyboard$' "the new window's resting bar didn't take the caret"
  [ -z "${1:-}" ] || ../tools/window-screenshot.sh "$pid" "$1" all || fail "no window to capture"
}
resting_key() {
  send key "$1" cmd
  field_keyboard "⌘$1 didn't give the $2's One Field the keyboard"
}
field_keyboard() {
  expect '^browser: ui2 field shown ' "$1"
  expect '^browser: field Search or enter an address has the keyboard$' "$1"
}
since() {
  sed -n "/^browser: drive ${1:-$step}: /,\$p" "$log"
}
none_since() {
  ! since "${2:-}" | grep -q "$1"
}
skip_step() {
  local at=
  for _ in $(seq 100); do
    at=$(awk -v settled="browser: onboarding step $1 settled" '
      $0 == settled { at = ""; on = 1; next }
      on && /^browser: onboarding skip at / { at = $5 " " $6 }
      END { print at }' "$log")
    [ -n "$at" ] && break
    sleep 0.1
  done
  [ -n "$at" ] || fail "the $1 step didn't say where its Skip is"
  send click $at
}
onboarding_steps() {
  await '^browser: onboarding steps ' || fail "first run's card didn't say its steps"
  grep '^browser: onboarding steps ' "$log" | tail -1 | cut -d' ' -f4-
}
step_settled() {
  local line="browser: onboarding step $1 settled"
  wait_begins
  for _ in $(seq 300); do
    awk -v want="$line" '
      $0 == "browser: onboarding started" || index($0, "browser: onboarding left ") == 1 { seen = 0 }
      $0 == want { seen = 1 }
      END { exit !seen }' "$log" && return 0
    kill -0 "$pid" 2>/dev/null || {
      ran_out "^$line\$" "" exited
      fail "the app exited: $2"
    }
    sleep 0.1
  done
  ran_out "^$line\$" ""
  fail "$2"
}
pass_step() {
  local how=return from=
  case $1 in
    1)
      send key tab
      send key return
      how=not-now
      ;;
    2)
      send key return
      from=$step
      send state
      if ! logged '^browser: onboarding left 2$' "$from"; then
        send key tab shift
        send key return
        how=just-the-browser
      fi
      ;;
    3 | 3b)
      skip_step "$1"
      how=skip
      ;;
    *) send key return ;;
  esac
  [ -n "${from:-}" ] && [ "$how" = return ] || from=$step
  expect "^browser: onboarding left $1\$" "${2:-}$how didn't leave first run's step $1" "$from"
}
walk_steps() {
  local each
  for each in $(onboarding_steps); do
    step_settled "$each" "${2:-}first run's step $each didn't come"
    [ "$each" = "${1:-}" ] && return 0
    pass_step "$each" "${2:-}"
  done
  [ -z "${1:-}" ] || fail "${2:-}first run's card showed no step $1, only $(onboarding_steps)"
  expect '^browser: onboarding done$' "${2:-}first run's card didn't end after its last step"
}
none_while() {
  ! sed -n "/^browser: drive $step: /,/^browser: drive $step done/p" "$log" | grep -q "$1"
}
kill_pages() {
  if windows; then
    renderers=$(powershell.exe -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process \
      -Filter \"Name = 'chrome.exe'\" | Where-Object { \$_.CommandLine -match '--type=renderer' -and \
      \$_.CommandLine -notmatch '--extension-process' -and \$_.ExecutablePath -like '*\\build\\Browser\\*' } |
      ForEach-Object { \$_.ProcessId }" | tr -d '\r')
    [ -n "$renderers" ] || return 1
    for renderer in $renderers; do
      taskkill //F //PID "$renderer" > /dev/null 2>&1
    done
    return 0
  fi
  renderers=$(ps -Ao pid=,args= | grep -e "$procs.*--type=rendere[r]" |
    grep -v -e '--extension-process' | awk '{ print $1 }')
  [ -n "$renderers" ] && kill -KILL $renderers
}
settings_close() {
  close="19 23"
  [ "$(uname)" = Darwin ] && return
  await '^browser: settings close at ' || fail "Settings didn't draw its close button"
  close=$(sed -n 's/^browser: settings close at //p' "$log" | tail -1)
}
detents() {
  grep -c '^browser: detent$' "$log" || true
}
quit_by_key() {
  post key q cmd
  expect "^browser: dialog shown Quit $product?\$" "⌘Q didn't ask before quitting"
  expect '^browser: dialog settled$' "the dialog asking to quit didn't settle"
  post key return
  exec 3>&-
}
in_browser() {
  [ "$key" = BrowserCoreNSWindow ] && [ "$focus" = "$1" ] ||
    fail "$2: the keyboard is in $key, on $focus"
}
page_shortcut() {
  send key "$1" cmd
  expect "^browser: command $2 via page$" "⌘$(echo "$1" | tr a-z A-Z) with the page focused didn't reach the UI"
}
ran_once() {
  ran=$(since | grep -c "^browser: command $1 via ")
  [ "$ran" = 1 ] || fail "$2 ran $1 $ran times"
}

last() { grep "^browser: $1 " "$log" | tail -1 | sed 's/.* //'; }
record() {
  case "$(uname):${BROWSER_HEADLESS:-}" in
  Darwin:* | Linux:xvfb) ;;
  *)
    recording=""
    echo "skip: recording $1, as tools/window-record.sh records only the Mac's windows and" \
      "Linux's Xvfb so far."
    return 0
    ;;
  esac
  recording="$out/$1.mp4"
  for try in 1 2; do
    ../tools/window-record.sh "$pid" "$2" "$recording" > "$out/$1-record.log" 2>&1 &
    recorder=$!
    capturing "$recorder"
    for _ in $(seq 300); do
      grep -q '^recording$' "$out/$1-record.log" && return 0
      kill -0 "$recorder" 2> /dev/null || break
      sleep 0.1
    done
    if kill -0 "$recorder" 2> /dev/null; then
      kill "$recorder" 2> /dev/null
      wait "$recorder" 2> /dev/null
      echo "the recording didn't start in 30 s" >> "$out/$1-record.log"
    fi
    unrecorded && return 0
    [ "$try" = 2 ] || echo "retry: recording $1, as it didn't start: $(tail -1 "$out/$1-record.log")"
  done
  echo "skip: recording $1, as it didn't start, twice: $(tail -1 "$out/$1-record.log")"
  recording=""
}
recorded() {
  [ -n "$recording" ] || return 0
  wait "$recorder" && return 0
  unrecorded && return 0
  said=$(grep '^the stream ended by itself' "${recording%.mp4}-record.log" | tail -1)
  [ -n "$said" ] || said=$(tail -1 "${recording%.mp4}-record.log")
  case "$said" in
  *Code=-5814*) fail "the window's recording ended early, as a still taken while it records ends it: $said" ;;
  esac
  fail "the window's recording didn't finish: $said"
}
unrecorded() {
  said=$(tail -1 "${recording%.mp4}-record.log")
  stopped=$(grep '^the stream ended by itself.*Code=-3821 ' "${recording%.mp4}-record.log" | tail -1)
  case "${GITHUB_ACTIONS:-}: $said" in
  true:*Code=-5822*)
    echo "skip: recording $(basename "$recording" .mp4), as the hosted Mac's recording got no first frame: $said" ;;
  *)
    [ -n "$stopped" ] || return 1
    echo "skip: recording $(basename "$recording" .mp4), as the system stopped it: $stopped" ;;
  esac
  recording=""
}
away() {
  send move $page_point
  for _ in $(seq 100); do
    [ "$(last 'sidebar hovered')" != 1 ] && [ "$(last 'sidebar tools')" != shown ] && return 0
    sleep 0.1
  done
  fail "the sidebar's tools stayed with the pointer over the page"
}
today() {
  grep '^browser: today' "$log" | tail -1 | sed 's/^browser: today *//'
}
expect_tabs() {
  expect "^browser: today $1\$" "$3: Today is \"$(today)\", not \"$1\""
  expect "^browser: selected $2\( in .*\)\{0,1\}\$" "$3: tab $2 isn't shown"
}
open_from_bar() {
  local typed=https://$1 url=https://$1/
  case $1 in http://*) typed=$1 url=$1 ;; esac
  before=$(today)
  send key t cmd
  field_keyboard "⌘T didn't open One Field with the keyboard"
  send type "$typed"
  send key return
  expect "^browser: today [0-9][0-9]*${before:+ $before}\$" "the tab for $1 didn't open at the top of Today"
  tab=$(today | cut -d' ' -f1)
  expect "^browser: selected $tab\$" "the tab for $1 wasn't shown"
  expect "^browser: loaded $tab $url\$" "$1 didn't load in its tab"
}
switch() {
  send key $1
  expect "^browser: selected $2 in " "key $1 didn't show tab $2 of \"$(today)\""
}
row() {
  echo "100 $((86 + 42 + 6 + 34 * ($1 + 1) + 17))"
}
cpu() {
  if windows; then
    local not=
    [ -z "${1:-}" ] || not=" -and \$_.CommandLine -notlike '*$1*'"
    powershell.exe -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process \
      -Filter \"Name = 'chrome.exe'\" | Where-Object { \$_.ExecutablePath -like '*\\build\\Browser\\*'$not } |
      ForEach-Object -Begin { \$n = 0; \$t = 0 } -Process { \$n++; \$t += \$_.UserModeTime + \$_.KernelModeTime } \
      -End { '{0:F2} {1}' -f (\$t / 1e7), \$n }" | tr -d '\r'
  elif [ -d /proc ]; then
    for p in $(pgrep -f -- "$procs"); do
      [ -z "${1:-}" ] || ! tr '\0' ' ' < "/proc/$p/cmdline" 2> /dev/null | grep -qF -e "$1" || continue
      sed 's/^.*) //' "/proc/$p/stat" 2> /dev/null
    done | awk -v hz="$(getconf CLK_TCK)" '{ n++; t += $12 + $13 } END { printf "%.2f %d\n", t / hz, n }'
  else
    ps -Ao time=,args= | grep -F -e "$procs" | grep -v -e 'grep -F' |
      awk -v not="${1:-}" 'not == "" || !index($0, not)' | awk '{
      n++; s = 0; k = split($1, part, ":"); for (i = 1; i <= k; i++) s = s * 60 + part[i]; t += s }
      END { printf "%.2f %d\n", t, n }'
  fi
}
summary() {
  sort -n | awk '{ v[NR] = $1 } END { if (NR) printf "median %.1f ms, max %.1f ms, %d switches", v[int((NR + 1) / 2)], v[NR], NR }'
}
runner_cpu() {
  local model count
  if windows; then
    local processor='HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0'
    model=$(powershell.exe -NoProfile -NonInteractive -Command \
      "(Get-ItemProperty '$processor').ProcessorNameString")
    count=${NUMBER_OF_PROCESSORS:-}
  elif [ "$(uname)" = Darwin ]; then
    model=$(sysctl -n machdep.cpu.brand_string 2> /dev/null)
    count=$(sysctl -n hw.ncpu 2> /dev/null)
  else
    model=$(grep -m1 '^model name' /proc/cpuinfo | cut -d: -f2-)
    [ -n "$model" ] || model=$(lscpu 2> /dev/null | sed -n 's/^Model name: *//p' | head -1)
    count=$(nproc 2> /dev/null)
  fi
  model=$(printf '%s' "$model" | tr -d '\r' | sed 's/^ *//; s/ *$//')
  echo "${model:-a CPU that names no model}, ${count:-an unknown number of} CPUs"
}

check_layout() {
  send layout
  layout=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout')
  content=$(echo "$layout" | sed 's/^browser: layout content \([0-9]*x[0-9]*\),.*/\1/')
  view=$(echo "$layout" | sed -n 's/.*WebContentsViewCocoa \([-0-9,]* [0-9x]*\).*/\1/p')
  radius=$(echo "$layout" | sed -n 's/.*WebContentsViewCocoa [-0-9,]* [0-9x]* radius \([0-9]*\).*/\1/p')
  ui=$(echo "$layout" | sed -n 's/.*GPUIView \([-0-9,]* [0-9x]*\).*/\1/p')
  width=${content%x*}
  height=${content#*x}
  left=228
  case "${2:-}" in [0-9]*) left=$2 ;; esac
  expected="$left,8 $((width - left - 8))x$((height - 16))"
  expected_radius=10
  [ "${2:-}" = fills ] && expected="0,0 $content" && expected_radius=
  [ "${2:-}" = inset ] && expected="0,0 $content" && expected_radius=
  [ "$view" = "$expected" ] || fail "$1: the page view is at $view in a $content window"
  [ "$radius" = "$expected_radius" ] ||
    fail "$1: the page's corners have a radius of ${radius:-0}, not ${expected_radius:-0}"
  [ "$ui" = "0,0 $content" ] || fail "$1: GPUI's view is at $ui in a $content window"
}

expect_page() {
  local url=https://$1/
  case $1 in http://*) url=$1 ;; esac
  expect "^browser: page $tab back $2 forward $3 loading 0 $url\$" "$4: the tab isn't at $1 with back $2 and forward $3: $(grep "^browser: page $tab" "$log" | tail -1)"
}
await_active() {
  for try in 1 2; do
    for _ in $(seq 50); do
      send state
      [ "$active" = 1 ] && return 0
      sleep 0.1
    done
    [ "$try" = 2 ] || open -a "$app"
  done
  fail "$1: $(grep '^browser: app activated ' "$log" | tail -1)"
}
go_from_bar() {
  [ "$(uname)" != Darwin ] || await_active "ilo wasn't the active app to type $1 in the command bar"
  send key l cmd
  event_within 10 ui overlay.shown command-bar placement=Address ||
    fail "⌘L didn't open One Field over the address: $event_missed"
  expect '^browser: field Search or enter an address has the keyboard$' "⌘L didn't give One Field the keyboard"
  send type "$1"
  send key return
  event_within 10 ui overlay.hidden command-bar || fail "going to $1 didn't close One Field: $event_missed"
}
# Waits for One Field's command-bar overlay to show or hide ($1: shown or hidden, $2: the failure's words,
# $3: the step to read from, default this one).
bar_event() {
  local was=$step
  step=${3:-$step}
  event_within 10 ui "overlay.$1" command-bar || fail "$2: $event_missed"
  step=$was
}
bar_shown() { bar_event shown "$@"; }
bar_hidden() { bar_event hidden "$@"; }
bar_command() {
  send key l cmd
  event_within 10 ui overlay.shown command-bar || fail "⌘L didn't open the command bar: $event_missed"
  send type "$3"
  expect "^browser: command bar commands \"$3\": $2" "the command bar didn't find $2 first"
  send key return
  expect "^browser: command $1 via command bar\$" "$2 didn't run from the command bar"
}
history_key() {
  send key "$1" cmd
  expect "^browser: command $2 via $3\$" "⌘$1 with the $3 focused didn't run $2"
}

space() {
  grep '^browser: space [0-9]' "$log" | tail -1 | cut -d' ' -f3
}

pinned() {
  grep -E '^browser: pinned( [0-9]+)* ?$' "$log" | tail -1 | sed 's/^browser: pinned *//'
}
expect_lists() {
  expect "^browser: pinned $1\$" "$3: the pinned tabs are \"$(pinned)\", not \"$1\""
  expect "^browser: today $2\$" "$3: Today is \"$(today)\", not \"$2\""
}
plus_adds() {
  if [ "$(uname)" = Darwin ]; then
    echo 'Add File or Folder…'
  else
    echo 'Add Files…, Add Folder…'
  fi
}
pinned_row() {
  echo "100 $((86 + 42 + 34 * $1 + 17))"
}
pinned_close() {
  echo "202 $((86 + 42 + 34 * $1 + 17))"
}
pinned_favicon() {
  echo "26 $((86 + 42 + 34 * $1 + 17))"
}

engine_sites() {
  prefs="$profile_dir/Default/Preferences"
  [ -e "$prefs" ] || { echo "{}"; return 0; }
  python3 -I -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    engine = json.load(f).get("browser_core", {}).get("system_engine", {})
print(json.dumps({kind: engine[kind] for kind in ("sites", "closed_notes", "listed_off") if kind in engine}))
' "$prefs"
}
forget_engine_sites() {
  [ "$(uname)" = Darwin ] || return 0
  local _ left
  for _ in $(seq 200); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.1
  done
  left=$(pgrep -f "$procs" | tr '\n' ' ')
  [ -z "$left" ] ||
    fail "the app is still running ($left), and its last write of its preferences would undo the forget of Safari's engine's sites"
  prefs="$profile_dir/Default/Preferences"
  echo "engine sites before the forget: $(engine_sites)"
  [ -e "$prefs" ] || return 0
  python3 -I -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    prefs = json.load(f)
engine = prefs.get("browser_core", {}).get("system_engine", {})
for kind in ("sites", "closed_notes", "listed_off"):
    engine.pop(kind, None)
with open(sys.argv[1], "w", encoding="utf-8") as f:
    json.dump(prefs, f)
' "$prefs" || fail "the profile's sites for Safari's engine couldn't be reset"
  [ "$(engine_sites)" = "{}" ] ||
    fail "the profile kept Safari's engine's sites through the forget: $(engine_sites)"
}

launch_browser() {
  case $browser in
  */*) exec "$browser" "$@" ;;
  *) "$browser" "$@" ;;
  esac
}
start_with_cdp() {
  cdp_url=$1 cdp_profile=$2 cdp_page=$3
  shift 3
  : > "$log"
  mkfifo "$scratch/cdp"
  if windows; then
    (
      export BROWSER_DRIVE=1 BROWSER_PROFILE_DIR="$cdp_profile"
      [ -z "$cdp_url" ] || export BROWSER_URL="$cdp_url"
      launch_browser --remote-debugging-port=0 "$@"
    ) < "$out/drive" > "$log" 2>&1 &
    pid=$!
    exec 3> "$out/drive"
    await '^DevTools listening on ws://' || fail "DevTools didn't say where it listens"
    socket=$(grep -m1 '^DevTools listening on ws://' "$log" | cut -d' ' -f4 | tr -d '\r')
    cat "$scratch/cdp" 3>&- | python3 -I -u check/cdp.py --socket "$socket" "${cdp_page#/}" \
      3>&- > "$cdp_log" 2>&1 &
  else
    mkfifo "$scratch/to-browser" "$scratch/from-browser"
    (
      export BROWSER_DRIVE=1 BROWSER_PROFILE_DIR="$cdp_profile"
      [ -z "$cdp_url" ] || export BROWSER_URL="$cdp_url"
      launch_browser --remote-debugging-pipe "$@"
    ) < "$out/drive" 3< "$scratch/to-browser" 4> "$scratch/from-browser" > "$log" 2>&1 &
    pid=$!
    python3 -I -u check/cdp.py "$scratch/to-browser" "$scratch/from-browser" "$cdp_page" \
      < "$scratch/cdp" > "$cdp_log" 2>&1 &
    exec 3> "$out/drive"
  fi
  helper=$!
  exec 5> "$scratch/cdp"
}
display_bounds() {
  [ "$(uname)" = Darwin ] || fail "display_bounds is the Mac's"
  osascript -l JavaScript -e '
    ObjC.import("AppKit");
    ObjC.import("CoreGraphics");
    const screens = $.NSScreen.screens.js;
    const main = screens[0].frame;
    const builtin = ObjC.unwrap(
      $.NSProcessInfo.processInfo.environment.objectForKey("BROWSER_DISPLAY")) == "builtin";
    const own = screens.find((screen) => builtin &&
      $.CGDisplayIsBuiltin(screen.deviceDescription.objectForKey("NSScreenNumber").unsignedIntValue));
    const frame = (own || screens[0]).frame;
    [frame.origin.x, main.size.height - frame.origin.y - frame.size.height, frame.size.width,
     frame.size.height].map(Math.round).join(" ");' || fail "the displays didn't say where the Mac's own is"
}
token() {
  awk -v section="[$1]" -v key="$2" '
    /^\[/ { in_section = ($0 == section) }
    in_section && $1 == key && $2 == "=" { sub(/\.0$/, "", $3); print $3; exit }' design/tokens.toml
}
serve() {
  [ -n "${site:-}" ] || . check/site.sh
}
searching() {
  local line="^browser: page ${3:-[0-9]*} back [0-9]* forward [0-9]* loading [01] https://duckduckgo\.com/?q=$1\$"
  expect "$line" "$2"
  searched=$(grep "$line" "$log" | tail -1 | cut -d' ' -f3)
}
google_asked() {
  hosts='\(dl\.google\.com\|[a-z0-9.-]*\.gvt1\.com\|www\.google\.com/dl\)'
  ids='\(hfnkpimlhhgieaddgfemjhofmfblmnib\|efniojlnjndmcbiieegkicadnoecjjef\)'
  grep -i '^[a-z]*://[^/]*\(google\|gstatic\|gvt1\|9oo91e\|qjz9zk\)' |
    grep -v -e '^https://update\.googleapis\.com/service/update2/json\(?[^/]*\)\{0,1\}$' \
      -e "^https://$hosts/.*/${ids}_[0-9.]*_[a-z0-9_]*\.crx3\$" \
      -e "^https://$hosts/.*/diffgen-puffin/$ids/[0-9a-f]*\$" \
      -e "^https://$hosts/.*/[0-9.]*_all_sslErrorAssistant\.crx3\$" || true
}
clipboard_holds() {
  case "${BROWSER_HEADLESS:-xvfb}" in xvfb) return 0 ;; esac
  command -v wl-paste > /dev/null || fail "reading the clipboard needs wl-clipboard's wl-paste"
  for _ in $(seq 30); do
    [ "$(WAYLAND_DISPLAY="$BROWSER_HEADLESS" wl-paste -n 2>/dev/null)" = "$1" ] && return 0
    sleep 0.1
  done
  return 1
}
served() {
  for _ in $(seq 100); do
    grep -q "$1" "$out/site.log" && return 0
    sleep 0.1
  done
  sent=
  [ -z "${3:-}" ] || sent=": $(grep -- "$3" "$out/site.log" | head -2 | tr '\n' ' ')"
  fail "$2$sent"
}
serve_tls() {
  local name=$1 page=$2 sans= host
  shift 2
  [ -z "${tls:-}" ] || fail "$name's https server started while another of the run's still served"
  for host in "$@"; do
    sans="${sans:+$sans,}DNS:$host"
  done
  MSYS2_ARG_CONV_EXCL=/CN= openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$1" \
    -addext "subjectAltName=$sans" -keyout "$out/$name-tls.key" -out "$out/$name-tls.pem" 2> /dev/null ||
    fail "openssl didn't make $name's certificate"
  tls_key=$(openssl x509 -in "$out/$name-tls.pem" -pubkey -noout | openssl pkey -pubin -outform der |
    openssl dgst -sha256 -binary | base64)
  expr "$tls_key" : '[A-Za-z0-9+/]\{43\}=$' > /dev/null ||
    fail "openssl gave \"$tls_key\" as $name's certificate's key, not a SHA-256 in base64"
  printf '%s' "$page" > "$out/$name-tls.html"
  rm -f "$out/$name-tls.port"
  mkfifo "$out/$name-tls.port"
  python3 -I -u -c '
import http.server, socket, socketserver, ssl, sys
name, page = sys.argv[3], open(sys.argv[4], "rb").read()
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(sys.argv[1], sys.argv[2])
class Handler(http.server.BaseHTTPRequestHandler):
    # A connection that opens with a TLS handshake record is https, and any other plain http.
    def setup(self):
        self.scheme = "http"
        try:
            if self.request.recv(1, socket.MSG_PEEK) == b"\x16":
                self.request = tls.wrap_socket(self.request, server_side=True)
                self.scheme = "https"
        except OSError as error:
            print("handshake failed: %s" % error, file=sys.stderr, flush=True)
            raise
        super().setup()
    def parse_request(self):
        parsed = super().parse_request()
        if parsed:
            host = self.headers.get("Host", "")
            print("%s: %s %s://%s%s" % (name, self.command, self.scheme, host, self.path),
                  file=sys.stderr, flush=True)
        return parsed
    def answer(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(page)))
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(page)
    do_GET = do_POST = do_HEAD = answer
    def log_message(self, *args):
        pass
# TCPServer, as site.sh binds: HTTPServer looks 127.0.0.1 up by name, 35 s on the hosted Mac.
server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
# As bytes: text stdout on Windows ends a line with \r, which the driver typed as return (#1196).
sys.stdout.buffer.write(b"%d\n" % server.server_address[1])
sys.stdout.close()
server.serve_forever()
' "$out/$name-tls.pem" "$out/$name-tls.key" "$name" "$out/$name-tls.html" > "$out/$name-tls.port" \
    2> "$out/$name-tls.log" 3>&- 4>&- 5>&- &
  tls=$!
  tls_port=
  read -r tls_port < "$out/$name-tls.port" || true
  [ -n "$tls_port" ] || fail "$name's https server didn't start: $(cat "$out/$name-tls.log")"
  tls_rules=
  for host in "$@"; do
    tls_rules="${tls_rules:+$tls_rules, }MAP $host 127.0.0.1:$tls_port"
  done
}
pixel() {
  if windows; then
    to_bmp "$1" "$out/pixel.bmp" || fail "PowerShell couldn't read $1"
  elif [ "$(uname)" = Linux ]; then
    magick "$1" BMP3:"$out/pixel.bmp" || fail "ImageMagick couldn't read $1"
  else
    sips -s format bmp "$1" --out "$out/pixel.bmp" > /dev/null || fail "sips couldn't read $1"
  fi
  python3 -I - "$out/pixel.bmp" "$2" "$3" << 'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
offset, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
x = int(float(sys.argv[2]) * width)
y = int(float(sys.argv[3]) * abs(height))
row = y if height < 0 else abs(height) - 1 - y
stride = (bits * width + 31) // 32 * 4
b, g, r = data[offset + row * stride + x * bits // 8:][:3]
print(r, g, b)
PY
}
dark() {
  set -- $1
  [ "$1" -lt 64 ] && [ "$2" -lt 64 ] && [ "$3" -lt 64 ]
}
brighter() {
  set -- $1 $2
  [ "$1" -ge $(($4 + 8)) ] && [ "$2" -ge $(($5 + 8)) ] && [ "$3" -ge $(($6 + 8)) ]
}
other_app_click() {
  if [ -z "${other_app:-}" ]; then
    cargo build -q --release --manifest-path check/drag/Cargo.toml --target-dir target ||
      fail "check/drag didn't build"
    rm -f "$out/other-app-in"
    : > "$out/other-app.log"
    mkfifo "$out/other-app-in"
    target/release/drag 1280x800 window < "$out/other-app-in" > "$out/other-app.log" 2>&1 &
    other_app=$!
    exec 4> "$out/other-app-in"
    other_app_says 0 '^drag: ready$' "check/drag's window didn't show"
    swaymsg '[app_id=ilo-drag] move absolute position 1220 740' > /dev/null
  fi
  swaymsg '[app_id=ilo-drag] focus' > /dev/null
  set -- "$(wc -l < "$out/other-app.log")"
  printf '%s\n' 'move 1244 764' press release >&4
  other_app_says "$1" '^drag: pressed$' "the click in check/drag's window didn't reach it"
  set -- "$(wc -l < "$out/other-app.log")"
  echo token >&4
  other_app_says "$1" '^drag: token ' "check/drag got no activation token for its click"
  other_app_token=$(tail -n "+$(($1 + 1))" "$out/other-app.log" | sed -n 's/^drag: token //p')
}
other_app_says() {
  for _ in $(seq 100); do
    tail -n "+$(($1 + 1))" "$out/other-app.log" | grep -q "$2" && return 0
    sleep 0.05
  done
  fail "$3: $(tr '\n' ' ' < "$out/other-app.log")"
}
other_app_closes() {
  [ -n "${other_app:-}" ] || return 0
  exec 4>&-
  wait "$other_app" || true
  other_app=
  other_app_token=
}
perf_page() {
  cat > "$out/site/perf.html" << 'HTML'
<!doctype html><meta charset=utf-8><title>loading</title>
<style>
body { font: 14px/1.4 sans-serif; margin: 16px }
.box { display: inline-block; width: 72px; height: 40px; margin: 4px; border-radius: 6px }
</style>
<h1>ilo perf page</h1><p id=clock></p><div id=boxes></div><div id=text></div>
<script>
const id = location.search.slice(1);
for (let i = 0; i < 60; i++) {
  const box = document.createElement("div");
  box.className = "box";
  box.style.background = `hsl(${i * 6} 60% 60%)`;
  boxes.append(box);
}
for (let i = 0; i < 120; i++) {
  const p = document.createElement("p");
  p.textContent = `Paragraph ${i}: the quick brown fox jumps over the lazy dog, again and again.`;
  text.append(p);
}
setInterval(() => clock.textContent = new Date().toLocaleTimeString(), 1000);
// Unix ms as the shell's clock reads it: Date.now() is the system's clock now, where timeOrigin's is
// the one the renderer took at its start, which a VM's clock drifts from, by 70 ms in 10 minutes.
const at = (t) => Math.round(Date.now() - performance.now() + t);
new PerformanceObserver((list) => {
  for (const entry of list.getEntries()) {
    if (entry.name == "first-contentful-paint") {
      document.title = `${id} fcp ${at(entry.startTime)}`;
      performance.mark(document.title);
    }
  }
}).observe({ type: "paint", buffered: true });
// Each stamp is also a mark, which a trace with blink.user_timing has on its own clock, to pair the
// trace's events with the run's Unix ms.
const stamped = (n) => requestAnimationFrame(() => requestAnimationFrame(() => {
  document.title = `${id} shown ${n} ${Date.now()}`;
  performance.mark(document.title);
}));
let shown = 0;
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState == "visible") {
    stamped(++shown);
  }
});
// A page loaded again in its tab as it's shown, as a tab without its page gets it back, has no
// visibilitychange, so it's stamped shown 0. A new tab's page, which perf times to its paint, isn't.
if (document.visibilityState == "visible" && performance.getEntriesByType("navigation")[0]?.type != "navigate") {
  stamped(0);
}
</script>
HTML
  page="${site}perf.html"
}
if [ -n "${EPOCHREALTIME:-}" ]; then
  perf_clock=bash
elif [ "$(uname)" = Darwin ]; then
  perf_clock=perl
else
  perf_clock=date
fi
perf_stamp() {
  case $perf_clock in
    bash)
      stamp=$EPOCHREALTIME
      stamp_us=${stamp#*[.,]}
      stamp="${stamp%[.,]*}${stamp_us%???}"
      ;;
    perl) stamp=$(perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000') ;;
    *) stamp=$(date +%s%3N) ;;
  esac
}
perf_stats() {
  sort -n | awk -v f="$1" '{ v[NR] = $1 } END {
    if (!NR) { print "no samples"; exit }
    m = NR % 2 ? v[(NR + 1) / 2] : (v[NR / 2] + v[NR / 2 + 1]) / 2
    printf "median " f " (" f "–" f ", n=%d)", m, v[1], v[NR], NR }'
}
perf_row() {
  echo "perf: $2: $3; target $4"
  printf '%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" >> "$perf_dir/rows.tsv"
}
perf_snap() {
  # shellcheck disable=SC2086
  python3 -I check/usage.py snap "${snap_procs:-$procs}" "$perf_dir/$1.json" ${2:-} ||
    fail "the browser's usage didn't read"
}
perf_until() {
  while [ "$(date +%s)" -lt "$1" ]; do
    kill -0 "$pid" 2> /dev/null || gone
    sleep 1
  done
}
perf_idle() {
  files=
  for n in 0 1 2 3 4 5 6; do
    [ "$n" = 0 ] || perf_until $(($(date +%s) + 10))
    perf_snap "$1-$n"
    files="$files $perf_dir/$1-$n.json"
  done
  # shellcheck disable=SC2086
  python3 -I check/usage.py idle $files > "$perf_dir/$1.txt"
  cpu=$(cut -d' ' -f1 < "$perf_dir/$1.txt" | perf_stats '%.2f')
  wakeups=$(cut -d' ' -f2 < "$perf_dir/$1.txt" | perf_stats '%.1f')
  cpu="$cpu % ($(python3 -I check/usage.py idle-kinds "$perf_dir/$1-0.json" "$perf_dir/$1-6.json") over the minute)"
  wake_kinds=$(python3 -I check/usage.py wake-kinds "$perf_dir/$1-0.json" "$perf_dir/$1-6.json")
}
claude_box_signed_in() {
  (umask 077 && mkdir -p "$profile_dir/Assistants/Claude" &&
    : > "$profile_dir/Assistants/Claude/.credentials.json") ||
    fail "the stand-in claude's sign-in couldn't be put in the profile's Assistants/Claude"
}
