# check.sh runs this at 280.

serve
log="$out/links.log"
step=0
fast=
via_msix=
if windows; then
  switches=$(sed -n 's/^Root: HKCU; Subkey: "Software\\Classes\\WovenHTML\\shell\\open\\command";.* ValueData: """{app}\\chrome\.exe"" \(.*\) %1"$/\1/p' \
    platform/windows/package/woven.iss)
  [ -n "$switches" ] || fail "woven.iss registers no command for links"
  grep -q '^Root: HKCU; Subkey: "Software\\Clients\\StartMenuInternet\\{#AppName}\\shell\\open\\command"; ValueType: string; ValueData: """{app}\\chrome\.exe"""$' \
    platform/windows/package/woven.iss || fail "woven.iss no longer starts the browser by chrome.exe alone"
  engines="$(cygpath -u "$LOCALAPPDATA")/woven"
  if [ -e "$engines/User Data" ]; then
    echo "skip: links by chrome.exe's fast way, as Windows hands them over: the run keeps its" \
      "profile, as $engines/User Data is a woven's of the user's here."
  else
    fast=1
    made="$engines/User Data"
    [ -e "$engines" ] || made=$engines
    trap 'cleanup; rm -rf "$made" 2> /dev/null || true' EXIT
    check_saved=$saved
    check_launch_frame=$launch_frame
    profile_dir="$engines/User Data"
    BROWSER_PROFILE_DIR="$(cygpath -w "$profile_dir")"
    export BROWSER_PROFILE_DIR
    saved="$profile_dir/Spaces.json"
    launch_frame="$profile_dir/launch-frame"
    mkdir -p "$profile_dir"
  fi
fi
rules_file="$(dirname "$saved")/Link rules"
rm -f "$saved" "$launch_frame" "$rules_file"
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
first=$(space)
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
window=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
link_line() {
  echo "^browser: link from another app ${site}$1: tab [1-9][0-9]* in space $2 of window $3\$"
}
registered() {
  run=
  [ "$1" = exec ] && { run=exec; shift; }
  [ $# = 0 ] || set -- $switches "$1"
  if [ -n "$fast" ]; then
    $run "$app/chrome.exe" "$@"
  else
    $run "$app/chrome.exe" "--user-data-dir=$(cygpath -w "$profile_dir")" "$@"
  fi
}
send_link() {
  sent=$(wc -l < "$log")
  what="the link ${1:-}"
  [ $# = 1 ] || what="the launch with no link"
  if [ "$(uname)" = Darwin ]; then
    open -a "$app" "$@"
  elif [ -n "$via_msix" ]; then
    python3 -I check/msix.py "$CHECK_MSIX" "$1" >> "$out/links-sent.log" 2>&1 ||
      fail "Windows didn't activate the MSIX for $what: $(tail -1 "$out/links-sent.log")"
    for _ in $(seq 100); do
      pgrep -f "/WindowsApps/$CHECK_MSIX/" > /dev/null || break
      sleep 0.1
    done
    if pgrep -f "/WindowsApps/$CHECK_MSIX/" > /dev/null; then
      pkill -9 -f "/WindowsApps/$CHECK_MSIX/" || true
      fail "the MSIX's chrome.exe didn't hand $what over and end"
    fi
  elif windows; then
    status=0
    registered "$@" < /dev/null > "$out/links-sent-now.log" 2>&1 || status=$?
    cat "$out/links-sent-now.log" >> "$out/links-sent.log"
    if [ -n "$fast" ]; then
      [ "$status" = 0 ] && [ ! -s "$out/links-sent-now.log" ] ||
        fail "$what didn't go chrome.exe's fast way to the running browser ($status):" \
          "$(tr '\n' ' ' < "$out/links-sent-now.log")"
    fi
  elif [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ] && [ -n "${link_token:-}" ]; then
    XDG_ACTIVATION_TOKEN=$link_token "$browser" "$@" >> "$out/links-sent.log" 2>&1 ||
      fail "the second launch with $what failed"
  elif [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
    activation_token="$PWD/$out/activation-token"
    rm -f "$activation_token"
    printf '%s\n' 'printf %s "$XDG_ACTIVATION_TOKEN" > "$1.part" && mv "$1.part" "$1"' \
      > "$out/activation-token.sh"
    swaymsg exec "sh '$PWD/$out/activation-token.sh' '$activation_token'" > "$out/swaymsg.log" 2>&1 ||
      fail "sway didn't run the command that gets $what an activation token: $(cat "$out/swaymsg.log")"
    for _ in $(seq 100); do
      [ ! -e "$activation_token" ] || break
      sleep 0.05
    done
    [ -s "$activation_token" ] || fail "sway gave $what no activation token"
    XDG_ACTIVATION_TOKEN=$(cat "$activation_token") "$browser" "$@" >> "$out/links-sent.log" 2>&1 ||
      fail "the second launch with $what failed"
  else
    "$browser" "$@" >> "$out/links-sent.log" 2>&1 || fail "the second launch with $what failed"
  fi
}
tabs_loading() {
  tail -n "+$(($2 + 1))" "$log" | awk -v url="$1" '
    $1 == "browser:" && $2 == "page" && $(NF - 2) == "loading" && $NF == url && !seen[$3]++ { n++ }
    END { print n + 0 }'
}
opened_once() {
  tabs=$(tabs_loading "$1" "$sent")
  [ "$tabs" = 1 ] || fail "the link $1 loaded in $tabs tabs, not one: Chrome opened one of its own too"
}
little_line() {
  echo "^browser: link from another app ${site}$1: tab [1-9][0-9]* in little window [0-9]* of space $2\$"
}
open_little_link() {
  send_link "${site}$1"
  await "$(little_line "$1" "$2")" ||
    fail "the link ${site}$1 didn't open in Little ilo for Space $2: $(grep '^browser: link' "$log" | tail -1)"
  tab=$(grep "$(little_line "$1" "$2")" "$log" | tail -1 | sed 's/.*: tab \([0-9]*\) .*/\1/')
  little=$(grep "$(little_line "$1" "$2")" "$log" | tail -1 | sed 's/.* little window \([0-9]*\) .*/\1/')
  await "^browser: loaded $tab ${site}$1\$" || fail "the link ${site}$1 didn't load in tab $tab"
  opened_once "${site}$1"
}
open_link() {
  send_link "${site}$1"
  await "$(link_line "$1" "$2" "$3")" ||
    fail "the link ${site}$1 didn't open in Space $2 of window $3: $(grep '^browser: link' "$log" | tail -1)"
  tab=$(grep "$(link_line "$1" "$2" "$3")" "$log" | tail -1 | sed 's/.*: tab \([0-9]*\) .*/\1/')
  await "^browser: loaded $tab ${site}$1\$" || fail "the link ${site}$1 didn't load in tab $tab"
  opened_once "${site}$1"
}
open_little_link "?ext" "$first"
await "^browser: window $little shows $tab\$" || fail "the Little ilo window doesn't show the link"
grep -q "^browser: link from another app .* of window " "$log" &&
  fail "the link from another app opened as a tab too"
send window 2
../tools/window-screenshot.sh "$pid" "$out/links-little.png" all || fail "no window to capture"
send window 1
expect "^browser: key window $window\$" "the regular window didn't come to the front"
link_token=
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  other_app_click
  link_token=$other_app_token
fi
send_link "${site}?ext"
expect_late "^browser: link from another app ${site}?ext: little window $little again\$" \
  "the same link again didn't bring its Little ilo window back: $(grep '^browser: link' "$log" | tail -1)"
expect "^browser: key window $little\$" "the link's Little ilo window didn't come to the front"
other_app_closes
link_token=
[ "$(grep -c "$(little_line "?ext" "[0-9]*")" "$log")" = 1 ] ||
  fail "the same link again opened a second Little ilo window"
send window 2
[ "$(tabs_loading "${site}?ext" "$sent")" = 0 ] ||
  fail "the same link again loaded in a tab of Chrome's own beside its Little ilo window"
send key w cmd
await "^browser: window closed $little\$" || fail "⌘W didn't close the link's Little ilo window"
printf '%s' '<title>sign-in</title><script>
addEventListener("load", () => setTimeout(() => location = "/bounce?to=" +
  encodeURIComponent("http://127.0.0.1:" + location.port + "/signed-in.html" + location.search), 100));
</script>' > "$out/site/signin.html"
printf '%s' '<title>signed in</title>' > "$out/site/signed-in.html"
callback="http://127.0.0.1:$port/signed-in.html"
provider="http://localhost:$port"
sign_in_link() {
  sign_in_line="^browser: link from another app $1: tab [1-9][0-9]* in little window [0-9]* of space $first\$"
  send_link "$1"
  await "$sign_in_line" ||
    fail "the link $1 didn't open in Little ilo: $(grep '^browser: link' "$log" | tail -1)"
  tab=$(grep "$sign_in_line" "$log" | tail -1 | sed 's/.*: tab \([0-9]*\) .*/\1/')
  little=$(grep "$sign_in_line" "$log" | tail -1 | sed 's/.* little window \([0-9]*\) .*/\1/')
}
sign_in_link "$provider/signin.html?code=abc"
await "^browser: loaded $tab $callback?code=abc\$" || fail "the sign-in didn't come back to its callback"
await "^browser: little window $little sign-in done\$" ||
  fail "the callback with a code didn't end the sign-in"
grep -q "^browser: tab $tab page forgotten\$" "$log" || fail "the sign-in's callback page wasn't forgotten"
await "^browser: little bar closing true\$" || fail "the sign-in's Little ilo bar didn't say it was closing"
../tools/window-screenshot.sh "$pid" "$out/links-sign-in-closing.png" all ||
  echo "note: the sign-in's Little ilo window closed before its capture"
await "^browser: little window $little closed after its sign-in\$" ||
  fail "the sign-in's Little ilo window didn't close after its pause"
await "^browser: window closed $little\$" || fail "the sign-in's Little ilo window stayed open"
send window 1
send key t cmd shift
expect "^browser: little window [0-9]* reopened [0-9]* as [0-9]*\$" \
  "⇧⌘T didn't bring back the Little ilo window closed before the sign-in's: $(grep '^browser: little window' "$log" | tail -1)"
grep '^browser: little window [0-9]* reopened ' "$log" | tail -1 | grep -q " reopened $tab as " &&
  fail "⇧⌘T brought back the sign-in's callback page, whose code the browser keeps nowhere"
send window "$(grep -c '^browser: window opened ' "$log")"
send key w cmd
expect "^browser: window closed [0-9]*\$" "⌘W didn't close the reopened Little ilo window"
sign_in_link "$provider/signin.html?error=denied"
await "^browser: loaded $tab $callback?error=denied\$" || fail "the failed sign-in didn't come back to its callback"
send window "$(grep -c '^browser: window opened ' "$log")"
send key w cmd
expect "^browser: window closed $little\$" "⌘W didn't close the failed sign-in's Little ilo window"
grep -q "^browser: little window $little \(sign-in done\|closed\)" "$log" &&
  fail "a failed sign-in's Little ilo window closed by itself: $(grep "^browser: little window $little " "$log" | tail -1)"
send window 1
send key t cmd
bar_shown "⌘T didn't open the command bar for the user's sign-in"
send type "$provider/signin.html?code=user"
send key return
await "^browser: loaded [0-9]* $callback?code=user\$" || fail "the user's sign-in page didn't reach its callback"
user_sign_in=$(sed -n "s|^browser: loaded \([0-9]*\) $callback?code=user\$|\1|p" "$log" | tail -1)
send key w cmd
expect "^browser: tab $user_sign_in closed\$" "⌘W didn't close the user's sign-in tab"
[ "$(grep -c ' sign-in done$' "$log")" = 1 ] ||
  fail "a sign-in in a tab the user opened counted as done: $(grep ' sign-in done$' "$log" | tail -1)"
msix=
if windows; then
  if [ -z "${CHECK_MSIX:-}" ]; then
    echo "skip: a link sent to the Store's MSIX. None of this build is installed here; CHECK_MSIX names one."
  elif [ -z "$fast" ]; then
    echo "skip: a link sent to the Store's MSIX, whose chrome.exe hands it only to a browser on the" \
      "engine's folder, which the run keeps for an ilo of the user's."
  else
    via_msix=1
    open_little_link "?msix" "$first"
    via_msix=
    msix=1
    send window "$(grep -c '^browser: window opened ' "$log")"
    send key w cmd
    await "^browser: window closed $little\$" || fail "⌘W didn't close the MSIX's link's Little ilo window"
  fi
fi
send window 1
send click $page_point
driven=$active
again=
if [ "$driven" = 1 ]; then
  if windows; then
    window_states() {
      echo " $(python3 -I check/app-windows.py list "$(cat "/proc/$pid/winpid")" |
        sed -n 's/.*" browser visible\(.*\)$/\1/p' | tr '\n' ' ') "
    }
    send minimize
    case $(window_states) in
    *" minimized "*) ;;
    *) fail "the driver didn't minimize the window:$(window_states)" ;;
    esac
    send_link
    for _ in $(seq 50); do
      states=$(window_states)
      case $states in *" minimized "*) ;; *" foreground "*) break ;; esac
      sleep 0.1
    done
    case $states in
    *" minimized "*) fail "the launch with no link left the window minimized:$states" ;;
    *" foreground "*) again=1 ;;
    *) fail "the launch with no link didn't bring the window to the front:$states" ;;
    esac
  elif [ "$(uname)" = Linux ] && [ "${BROWSER_HEADLESS:-xvfb}" = xvfb ]; then
    xid=$(xdotool getactivewindow) || fail "openbox names no active window"
    mapped() {
      xdotool search --onlyvisible --pid "$pid" 2> /dev/null | grep -qx "$xid"
    }
    timeout 5 xdotool windowminimize --sync "$xid" || fail "openbox didn't minimize the window"
    ! mapped || fail "the minimized window is still mapped"
    send_link
    for _ in $(seq 50); do
      mapped && [ "$(xdotool getactivewindow 2> /dev/null)" = "$xid" ] && break
      sleep 0.1
    done
    mapped || fail "the launch with no link left the window minimized"
    [ "$(xdotool getactivewindow 2> /dev/null)" = "$xid" ] ||
      fail "the launch with no link didn't bring the window to the front"
    again=1
  elif [ "$(uname)" = Darwin ]; then
    out_of_sight() {
      post order
      await "^browser: drive $step done" || fail "the driver didn't finish \"order\""
      grep -q "^browser: drive $step: can't do that" "$log"
    }
    last_order() {
      grep '^browser: order' "$log" | tail -1
    }
    send minimize
    for _ in $(seq 50); do
      out_of_sight && break
      sleep 0.1
    done
    out_of_sight || fail "the driver didn't minimize the window: $(last_order)"
    send_link
    for _ in $(seq 50); do
      out_of_sight || break
      sleep 0.1
    done
    ! out_of_sight || fail "the launch with no link left the window minimized"
    for _ in $(seq 50); do
      send order
      case $(last_order) in "browser: order window 1"*", key window 1") break ;; esac
      sleep 0.1
    done
    case $(last_order) in
    "browser: order window 1"*", key window 1") again=1 ;;
    *) fail "the launch with no link didn't bring the window to the front: $(last_order)" ;;
    esac
  else
    echo "skip: the launch with no link while the window is minimized. It reads the window's" \
      "state from Windows, Xvfb's X server or AppKit."
  fi
  send click $page_point
  send key , cmd
  expect '^browser: settings shown Overview$' "⌘, didn't show Settings"
  settings_drew Overview
  expect '^browser: default browser no$' "Settings didn't read whether the browser is the default"
  ../tools/window-screenshot.sh "$pid" "$out/links-settings.png" || fail "no window to capture"
  rules_drawn() {
    echo "^browser: link rules drawn $1; everything else $2\$"
  }
  front=$(cased "The Space in Front")
  send clickkey $(drawn "toolbar Links")
  expect '^browser: settings tab Links$' "a click on Links didn't show its tab"
  settings_drew Links
  meet="URL contains \"meet.google.com\" → $front"
  expect "$(rules_drawn "$meet" "Little Window")" \
    "the Links tab didn't start with the Meet rule, everything else to Little ilo"
  ../tools/window-screenshot.sh "$pid" "$out/links-rules-meet.png" || fail "no window to capture"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
  open_link "?meet.google.com" "$first" "$window"
  expect "^browser: link rule 0 sends ${site}?meet.google.com to the space in front\$" \
    "the Meet rule didn't send its link to the Space in front"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  click_in_sight "link remove 0"
  expect "$(rules_drawn none "Little Window")" "the trash didn't take the Meet rule, leaving the empty box"
  ../tools/window-screenshot.sh "$pid" "$out/links-rules-empty.png" || fail "no window to capture"
  post clickkey $(drawn "link otherwise")
  expect "^browser: menu shown $front, [^,]*, Little Window (checked)\$" \
    "everything else's pop-up didn't offer the Space in front, the user's Space and Little ilo"
  send choose "$front"
  expect "$(rules_drawn none "$front")" "everything else's pop-up didn't set the Space in front"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
  open_link "?ext" "$first" "$window"
  await "^browser: selected $tab\( in .*\)\{0,1\}\$" || fail "the link's tab isn't shown"
  send menu New Space…
  expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
  second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
  expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard"
  send type work
  send key return
  expect "^browser: create space $second work\$" "return didn't name the second Space"
  send key 1 ctrl
  expect "^browser: space $first\( in .*\)\{0,1\}\$" "⌃1 didn't show the first Space again"
  send key n cmd shift
  expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
  private=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
  new_window_bar
  open_link "?private" "$first" "$window"
  await "^browser: key window $window\$" || fail "the regular window didn't come to the front"
  grep -q "^browser: link from another app .* of window $private\$" "$log" &&
    fail "a link from another app opened in the private window"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  click_in_sight "link add"
  expect '^browser: link rule 0 field has the keyboard$' "+ didn't give the new rule's field the keyboard"
  send type work
  expect "$(rules_drawn 'URL contains "work" → [^,;]*' "$front")" "the rule didn't take the text typed"
  post clickkey $(drawn "link space 0")
  expect "^browser: menu shown $front (checked), [^,]*, work, Little Window\$" \
    "the rule's Space pop-up didn't list the Space in front, the user's Spaces and Little ilo"
  send choose work
  expect "$(rules_drawn 'URL contains "work" → work' "$front")" "the rule's pop-up didn't set its Space"
  open_link "?work" "$second" "$window"
  expect "^browser: link rule 0 sends ${site}?work to space $second\$" "the rule didn't send the link"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  click_in_sight "link add"
  expect '^browser: link rule 1 field has the keyboard$' "+ didn't give the second rule's field the keyboard"
  send insert "${site}index.html"
  post clickkey $(drawn "link condition 1")
  expect '^browser: menu shown URL contains (checked), URL is equal to$' \
    "the rule's condition pop-up didn't offer contains and is equal to"
  send choose "URL is equal to"
  exact="URL is equal to \"${site}index.html\" → [^,;]*"
  expect "$(rules_drawn "URL contains \"work\" → work, $exact" "$front")" "the second rule didn't draw"
  open_link "?index.html" "$second" "$window"
  none_since "^browser: link rule [0-9]" || fail "a link to another path went by the is-equal-to rule"
  open_link "index.html?exact" "$second" "$window"
  expect "^browser: link rule 1 sends ${site}index.html?exact to the space in front\$" \
    "the is-equal-to rule didn't send its page with a query"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  send dragkey $(drawn "link arrow 1") $(drawn "link arrow 0")
  expect "$(rules_drawn "$exact, URL contains \"work\" → work" "$front")" "the drag didn't put the second rule first"
  ../tools/window-screenshot.sh "$pid" "$out/links-rules.png" || fail "no window to capture"
  post clickkey $(drawn "link otherwise")
  expect "^browser: menu shown $front (checked), [^,]*, work, Little Window\$" \
    "everything else's pop-up didn't offer the Space in front, the user's Spaces and Little ilo"
  send choose work
  expect "$(rules_drawn "$exact, URL contains \"work\" → work" work)" "everything else's pop-up didn't set its Space"
  open_link "?else" "$second" "$window"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  click_in_sight "link remove 0"
  expect "$(rules_drawn 'URL contains "work" → work' work)" "the trash didn't take the rule away"
  send key z cmd
  expect "$(rules_drawn "$exact, URL contains \"work\" → work" work)" \
    "⌘Z didn't bring the rule the trash took back to its place"
  ../tools/window-screenshot.sh "$pid" "$out/links-rule-back.png" || fail "no window to capture"
  click_in_sight "link remove 0"
  expect "$(rules_drawn 'URL contains "work" → work' work)" "the trash didn't take the rule away again"
  post clickkey $(drawn "link space 0")
  expect "^browser: menu shown $front, [^,]*, work (checked), Little Window\$" \
    "the rule's Space pop-up didn't offer Little ilo"
  send choose "Little Window"
  expect "$(rules_drawn 'URL contains "work" → Little Window' work)" "the rule's pop-up didn't pick Little ilo"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
  open_little_link "?work-little" "$second"
  expect "^browser: link rule 0 sends ${site}?work-little to little ilo\$" \
    "the rule didn't send its link to Little ilo"
  send menu Settings…
  expect '^browser: settings shown Links$' "Settings… didn't show Settings on its Links tab"
  settings_drew Links
  send key z cmd
  expect '^browser: settings undo had nothing$' "⌘Z didn't reach Settings"
  none_since '^browser: link rules drawn' || fail "⌘Z brought back a rule after Settings closed"
  post clickkey $(drawn "link space 0")
  expect "^browser: menu shown $front, [^,]*, work, Little Window (checked)\$" \
    "the rule's Space pop-up didn't check Little ilo"
  send choose work
  expect "$(rules_drawn 'URL contains "work" → work' work)" "the rule's pop-up didn't set the second Space"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
else
  printf 'otherwise\t1\n' > "$rules_file"
fi
mac=
[ "$(uname)" = Darwin ] && mac=1
pictures=$mac
! windows || pictures=1
if [ -n "$mac" ]; then
  send screen
  corner=$(grep '^browser: screen at ' "$log" | tail -1 | cut -d' ' -f4,5)
  send place $((${corner% *} + 40)) $((${corner#* } + 60)) 900 560
  expect '^browser: drawn at 900x560$' "the window didn't draw at 900 by 560"
elif [ -z "$pictures" ]; then
  echo "skip: the sidebar's picture ⌘Q keeps, shown by the launches after: Linux has no launch picture."
fi
quit_by_key
[ -z "$pictures" ] || grep -q '^browser: launch picture taken$' "$log" ||
  fail "⌘Q didn't keep the sidebar's picture for the next launch"
exited
[ -z "$pictures" ] || ls "$(dirname "$saved")"/launch-picture-*.png > /dev/null 2>&1 ||
  fail "the sidebar's picture ⌘Q took wasn't on disk once the app quit"
capture=
if [ -n "$mac" ]; then
  shorter=$(awk '{ printf "%.0f %.0f %.0f %.0f", $1, $2, $3, $4 - 3 }' "$launch_frame")
  echo "$shorter" > "$launch_frame"
  python3 -I -c '
import json, sys
with open(sys.argv[1]) as file:
    saved = json.load(file)
saved["windows"][0]["bounds"][3] -= 3
with open(sys.argv[1], "w") as file:
    json.dump(saved, file)
' "$saved" || fail "the window kept in $saved has no frame to make shorter"
  capture="$PWD/$out/links-launch-shorter.png"
elif windows; then
  capture=$(cygpath -w "$PWD/$out/links-launch.png")
fi

launch() {
  log=$1
  rm -f "$log"
  if [ -n "$mac" ]; then
    open -a "$app" --env BROWSER_DISPLAY="$BROWSER_DISPLAY" --env BROWSER_CHECK=1 \
      ${capture:+--env "BROWSER_LAUNCH_CAPTURE=$capture"} --stdout "$log" --stderr "$log" ${2:+"$2"}
    capture=
    pid=
    for _ in $(seq 100); do
      pid=$(pgrep -nf "$browser" || true)
      [ -n "$pid" ] && break
      sleep 0.1
    done
  elif windows && [ -n "${2:-}" ]; then
    registered exec "$2" < /dev/null > "$log" 2>&1 &
    pid=$!
  else
    BROWSER_LAUNCH_CAPTURE=$capture "$browser" ${2:+"$2"} > "$log" 2>&1 &
    pid=$!
    capture=
  fi
  [ -n "$pid" ] || fail "open didn't launch the app"
  await '^browser: first frame at ' || fail "the window didn't draw"
}
quit_launched() {
  quit_app
  for _ in $(seq 20); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  kill -0 "$pid" 2>/dev/null && fail "the app didn't quit"
  for _ in $(seq 10); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.5
  done
  pgrep -f "$procs" > /dev/null && fail "Chromium helper processes were left running"
  return 0
}
at() {
  grep -m1 "^browser: $1 at " "$log" | sed 's/.* at \([0-9.]*\) ms$/\1/'
}
pictured() {
  [ -z "$pictures" ] || grep -q '^browser: launch picture shown$' "$log" || {
    kept=$(ls "$(dirname "$saved")" | grep '^launch-picture-' | tr '\n' ' ')
    fail "$1: it opened at $(grep -m1 '^browser: launch window frame ' "$log" | cut -d' ' -f5-), the pictures kept being ${kept:-none}"
  }
}

launch "$out/links-plain.log"
await '^browser: restored in ' || fail "the Spaces didn't come back"
if [ "$driven" = 1 ]; then
  await '^browser: link rules read 1$' || fail "the link rule didn't come back with the launch"
fi
pictured "the launch without a link didn't show the sidebar's picture"
[ -z "$mac" ] || grep -q "^browser: launch window frame $shorter\$" "$log" ||
  fail "the launch opened at $(grep -m1 '^browser: launch window frame ' "$log" | cut -d' ' -f5-), not 3 points shorter at $shorter"
plain="launch window $(at 'launch window') ms, started $(at 'started') ms, first frame $(at 'first frame') ms, UI shown $(at 'UI shown') ms"
quit_launched
! windows || [ -s "$out/links-launch.png" ] || fail "the launch window wasn't captured as it closed"

launch "$out/links-cold.log" "${site}?cold"
await '^browser: restored in ' || fail "the Spaces didn't come back under the link"
pictured "the launch by a link didn't show the sidebar's picture"
await "$(link_line "?cold" "[0-9]*" "[0-9]*")" || fail "the link that launched the browser didn't open"
tab=$(grep "$(link_line "?cold" "[0-9]*" "[0-9]*")" "$log" | sed 's/.*: tab \([0-9]*\) .*/\1/')
await "^browser: loaded $tab ${site}?cold\$" || fail "the link that launched the browser didn't load"
sent=0
opened_once "${site}?cold"
opened=$(grep -n -m1 '^browser: link from another app ' "$log" | cut -d: -f1)
await '^browser: UI shown at ' || fail "the UI didn't come out from under the launch picture"
shown=$(grep -n -m1 '^browser: UI shown at ' "$log" | cut -d: -f1)
[ "$opened" -lt "$shown" ] || fail "the link opened after the UI came out from under the launch picture"
../tools/window-screenshot.sh "$pid" "$out/links-cold.png" || fail "no window to capture"
cold="launch window $(at 'launch window') ms, started $(at 'started') ms, first frame $(at 'first frame') ms, UI shown $(at 'UI shown') ms"
quit_launched
rm -f "$rules_file"

if [ -n "$mac" ]; then
  defaults write "$app_id" UpdateNotes -dict \
    version "$(plutil -extract CFBundleVersion raw "$app/Contents/Info.plist")" url "${site}?notes"
fi
launch "$out/links-little.log" "${site}?little"
if [ -n "$mac" ]; then
  notes_line="^browser: update notes ${site}?notes: tab [1-9][0-9]* in space [1-9][0-9]* of window [0-9]*\$"
  await "$notes_line" ||
    fail "the update's notes didn't open as a tab in the window: $(grep '^browser: \(update notes\|link\)' "$log" | head -2)"
  tab=$(grep "$notes_line" "$log" | sed 's/.*: tab \([0-9]*\) .*/\1/')
  await "^browser: loaded $tab ${site}?notes\$" || fail "the update's notes didn't load in their tab"
  ! grep -q "^browser: link from another app ${site}?notes" "$log" ||
    fail "the update's notes opened as a link from another app"
  ! defaults read "$app_id" UpdateNotes > /dev/null 2>&1 ||
    fail "the update's notes were kept for the next launch too"
else
  echo "skip: an update's notes opening as What's New: off the Mac no updater keeps notes."
fi
await '^browser: restored in ' || fail "the Spaces didn't come back under the link"
await "$(little_line "?little" "[0-9]*")" ||
  fail "the link that launched the browser didn't open in Little ilo: $(grep '^browser: link' "$log" | tail -1)"
tab=$(grep "$(little_line "?little" "[0-9]*")" "$log" | sed 's/.*: tab \([0-9]*\) .*/\1/')
await "^browser: loaded $tab ${site}?little\$" || fail "the link that launched the browser didn't load in Little ilo"
sent=0
opened_once "${site}?little"
grep -q '^browser: link from another app .* of window ' "$log" &&
  fail "the link that launched the browser opened as a tab too"
../tools/window-screenshot.sh "$pid" "$out/links-little-launch.png" all || fail "no window to capture"
quit_launched

toasted=
if windows; then
  printf '%s' '<title>loading</title><script>
const toast = new Notification("ilo check", {tag: "check"});
toast.onshow = () => document.title = "toast shown";
toast.onerror = () => document.title = "toast refused " + Notification.permission;
// As a site does, it shows its tab.
toast.onclick = () => {
  focus();
  document.title = "toast clicked";
};
</script>' > "$out/site/toast.html"
  site_notifies() {
    MSYS2_ARG_CONV_EXCL='*' python3 -I - "$(cygpath -w "$profile_dir/Default/Preferences")" \
      "${site%/},*" "$1" << 'PY' || fail "the profile's notifications for the site couldn't be set"
import json, os, sys
path, pattern, allow = sys.argv[1], sys.argv[2], sys.argv[3] == "allow"
prefs = {}
if os.path.exists(path):
    with open(path, encoding="utf-8") as f:
        prefs = json.load(f)
sites = prefs.setdefault("profile", {}).setdefault("content_settings", {})
sites = sites.setdefault("exceptions", {}).setdefault("notifications", {})
if allow:
    sites[pattern] = {"setting": 1}
else:
    sites.pop(pattern, None)
os.makedirs(os.path.dirname(path), exist_ok=True)
with open(path, "w", encoding="utf-8") as f:
    json.dump(prefs, f)
PY
  }
  site_notifies allow
  launch "$out/links-toast.log" "${site}toast.html"
  await "$(little_line "toast.html" "[0-9]*")" ||
    fail "the notifying page didn't open in Little ilo: $(grep '^browser: link' "$log" | tail -1)"
  tab=$(grep "$(little_line "toast.html" "[0-9]*")" "$log" | sed 's/.*: tab \([0-9]*\) .*/\1/')
  await "^browser: title $tab toast shown\$" ||
    fail "the page's notification didn't show: $(grep "^browser: title $tab " "$log" | tail -1)"
  click_toast() {
    set -- "--notification-launch-id=0|1|Default|$(cat branding/name)|0|$site|n#${site%/}#check"
    [ -n "$fast" ] || set -- "--user-data-dir=$(cygpath -w "$profile_dir")" "$@"
    MSYS2_ARG_CONV_EXCL='*' "$app/chrome.exe" "$@" < /dev/null >> "$out/links-sent.log" 2>&1 || true
  }
  click_toast
  await "^browser: title $tab toast clicked\$" || fail "the notification's click didn't reach the page"
  quit_launched
  site_notifies take-back
  toasted=1
fi
if [ -n "$fast" ]; then
  rm -rf "$made"
  trap cleanup EXIT
  profile_dir=$check_profile_dir
  BROWSER_PROFILE_DIR=$(native_path "$profile_dir")
  saved=$check_saved
  launch_frame=$check_launch_frame
fi

raced=
if [ "$(uname)" = Linux ] && [ -z "${BROWSER_FLATPAK:-}" ]; then
  dir="$out/links-race"
  rm -rf "$dir"
  mkdir -p "$dir/Default"
  count_off "$dir"
  BROWSER_PROFILE_DIR="$dir" "$browser" > "$out/links-race-a.log" 2>&1 &
  a=$!
  BROWSER_PROFILE_DIR="$dir" "$browser" > "$out/links-race-b.log" 2>&1 &
  b=$!
  handed=
  for _ in $(seq 300); do
    if ! kill -0 "$a" 2>/dev/null; then handed=$a stays=$b gone_log=a stays_log=b; break; fi
    if ! kill -0 "$b" 2>/dev/null; then handed=$b stays=$a gone_log=b stays_log=a; break; fi
    sleep 0.1
  done
  if [ -z "$handed" ]; then
    kill -INT "$a" "$b" 2> /dev/null || true
    fail "of two launches at once, neither handed over in 30 s"
  fi
  status=0
  wait "$handed" || status=$?
  gone_log="$out/links-race-$gone_log.log"
  log="$out/links-race-$stays_log.log"
  pid=$stays
  await '^browser: window opened [0-9]' ||
    fail "of two launches at once, the one that stayed opened no window"
  quit_app
  for _ in $(seq 300); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  ! kill -0 "$pid" 2>/dev/null || fail "of two launches at once, the one that stayed didn't quit"
  for _ in $(seq 300); do
    pgrep -f -- "$dir" > /dev/null || break
    sleep 0.1
  done
  ! pgrep -f -- "$dir" > /dev/null || fail "a process of the two launches' profile outlived both"
  [ "$status" = 0 ] || fail "of two launches at once, the one that handed over exited $status"
  ! grep -q '^browser: launch window at ' "$gone_log" ||
    fail "of two launches at once, the one that handed over heard launching too"
  grep -q '^browser: launch window at ' "$log" ||
    fail "of two launches at once, the one that stayed showed no launch window"
  reports=$(find "$dir/Crashpad" -name '*.dmp' 2> /dev/null | wc -l | tr -d ' ')
  [ "$reports" = 0 ] || fail "two launches at once left $reports crash reports"
  raced=1
else
  echo "skip: two launches at once on a new profile: #2488's early thread is Linux's, and a" \
    "Flatpak's two launches are one sandbox's."
fi

if [ "$driven" = 1 ]; then
  [ -z "$again" ] ||
    echo "ok: a launch with no link while the window is minimized brings it back and to the front."
  echo "ok: links from another app open once, in Little ilo by default, the same link again bringing its window back, and sent to the Space in front as new tabs in the front window's Space and load there, and in the regular window, brought to the front, over a private one; Settings says the browser isn't the default. Settings › Links starts with the Meet rule, which sends a Meet link to the Space in front and which the trash takes; its rules send a link whose URL holds a rule's text, or is its page whatever the query, to the rule's Space or Little ilo, the first that matches winning, a drag reorders them, everything else goes to the Space picked, the trash takes a rule away and ⌘Z brings it back until Settings closes, and the rules come back with the launch. Windows: $out/links-little.png, $out/links-settings.png, $out/links-rules-meet.png, $out/links-rules-empty.png, $out/links-rules.png, $out/links-rule-back.png"
else
  echo "ok: a link from another app opens once, in Little ilo by default, and loads there."
  echo "skip: the launch with no link while the window is minimized, the private window, Settings and the link rules. Browser wasn't the active app, so the page ignored the click."
fi
[ -z "$msix" ] || echo "ok: a link sent to the Store's MSIX, which Windows activates for it, opens" \
  "once, in Little ilo, and loads there, the package's chrome.exe handing it over and ending."
echo "ok: a link that launches the browser opens once, over the Spaces it brings back, before the UI comes out from under the launch picture, and loads, and both launches show the sidebar's picture; with no rules, it opens in Little ilo. Windows: $out/links-cold.png $out/links-little-launch.png${mac:+, the launch window 3 points shorter than its picture: $out/links-launch-shorter.png}$(! windows || echo ", the launch window: $out/links-launch.png")"
[ -z "$toasted" ] || echo "ok: a click on a site's notification, which notification_helper.exe hands" \
  "chrome.exe as a launch with the toast's id, reaches the page, in the browser running."
[ -z "$raced" ] || echo "ok: of two launches at once on a new profile, the one that handed over" \
  "showed no launch window, exited 0 and left no crash report."
[ -z "$mac" ] || echo "ok: an update's notes open as a tab in the window at its first launch, with links from other apps going to Little ilo, and only then."
echo "  Launch without a link: $plain; with one: $cold"
