# check.sh runs this at 20.

page='data:text/html,<title>loading</title>
<textarea id=text autofocus style="font:24px system-ui;width:95%25;height:90vh"></textarea>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
text.oninput = () => document.title = "value " + text.value;
addEventListener("keydown", e => {
  if ((e.metaKey || e.ctrlKey) && e.key == "s") {
    e.preventDefault();
    document.title = "page saw save";
  }
  if (e.key == "Escape") document.title = "page saw escape";
});
</script>'
serve
log="$out/keys.log"
step=0
rm -f "$saved" "$launch_frame" "$(dirname "$saved")/Shortcuts"
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
for _ in $(seq 3000); do
  grep -q '^browser: first frame at ' "$log" && break
  kill -0 "$pid" 2>/dev/null || fail "the app exited"
  sleep 0.005
done
if [ "$(uname)" = Darwin ] && [ -n "${HEADLESS_STAGE_DISPLAY:-}" ]; then
  await_load
  await '^browser: title [0-9]* ready$' || fail "the staged page didn't draw"
  send pagekey on
  send click $page_point
  [ "$active" = 0 ] || fail "the staged window stole desktop focus"
  [ "$focus" = RenderWidgetHostViewCocoa ] || fail "the staged page lost focus to $focus"
  send ime on
  send type nihongo
  expect '^browser: title [0-9]* value nihongo$' "the page didn't compose"
  send key space
  expect '^browser: title [0-9]* value 日本語$' "the page didn't convert"
  send key return
  send type ab
  expect '^browser: title [0-9]* value 日本語ab$' "return didn't commit the composition"
  send key escape
  expect '^browser: title [0-9]* value 日本語$' "escape didn't cancel just the second composition"
  send ime off
  send insert שלום
  expect '^browser: title [0-9]* value 日本語שלום$' "the page didn't receive Hebrew after composing"
  send pagekey off
  send keydown t once cmd
  expect '^browser: ui2 field shown ' "⌘T didn't open One Field from the staged page"
  send keydown t repeat cmd
  send keyup t once cmd
  send key escape
  expect '^browser: ui2 modal hidden$' "escape didn't close One Field"
  [ "$(grep -c '^browser: ui2 field shown ' "$log")" = 1 ] || fail "a repeated ⌘T opened One Field twice"
  [ "$active" = 0 ] || fail "the stage took desktop focus"
  post quit
  exited
  echo "ok: Japanese commit and cancel, Hebrew input and ⌘T repeat on a hidden Mac display."
  exit 0
fi
send key t cmd
if [ "$active" = 1 ]; then
  expect '^browser: ui2 field shown ' "⌘T as the window came on screen didn't open One Field"
  send key escape
  expect '^browser: ui2 modal hidden$' "escape didn't close the One Field ⌘T opened at launch"
  launch_field="ok: ⌘T as the window comes on screen opens One Field, and escape closes it."
else
  launch_field="skip: ⌘T at launch. Browser wasn't the active app."
fi
await_load
await '^browser: title [0-9]* ready$' || fail "the test page didn't draw"
first=$(today | cut -d' ' -f1)

send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "$launch_field"
  echo "skip: keyboard and focus. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
[ "$focus" = RenderWidgetHostViewCocoa ] || fail "a click on the page left focus on $focus"
send type abc
expect '^browser: title [0-9]* value abc$' "typing didn't reach the focused page"

# Editors often claim Save. The sidebar must respond to the first press and leave typing here.
for mode in expanded collapsed; do
  send key s cmd
  expect '^browser: command toggle-sidebar via \(page\|ui\)$' "⌘S didn't toggle the sidebar"
  send state
  expect "\"rail_mode\":\"$mode\"" "⌘S didn't leave the sidebar $mode"
  [ "$focus" = RenderWidgetHostViewCocoa ] || fail "⌘S moved focus from the editor to $focus"
done
! grep -q '^browser: title [0-9]* page saw save$' "$log" || fail "⌘S reached the editor"

send key t cmd
expect '^browser: command new-tab via \(page\|ui\)$' "⌘T with the page focused didn't run New Tab"
field_keyboard "⌘T with the page focused didn't give One Field the keyboard"
send type xyz
send key escape
expect '^browser: ui2 modal hidden$' "escape didn't close One Field"
send state
[ "$focus" = RenderWidgetHostViewCocoa ] ||
  fail "escape from One Field left the keyboard in $key, on $focus, not the page"
send type d
expect '^browser: title [0-9]* value abcd$' \
  "the page didn't take the keyboard back after escape, or One Field's text reached it: $(grep '^browser: title [0-9]* value ' "$log" | tail -1)"
! grep -q '^browser: title [0-9]* page saw escape$' "$log" ||
  fail "escape in One Field reached the page"

if [ "$(uname)" = Darwin ]; then
  # A click in the separate rail panel sends subsequent shortcuts through GPUI.
  send clickid woven-sheet-pin
  send key t cmd
  field_keyboard "⌘T after clicking the sidebar didn't open One Field"
  send state
  expect '"key_window":"modal"' "the sidebar kept the keyboard after ⌘T"
  send key escape
  expect '^browser: ui2 modal hidden$' "One Field stayed open over the sidebar"
  send key s cmd
  send state
  expect '"rail_mode":"collapsed"' "⌘S didn't collapse the sidebar again"

  send run Site Controls
  expect '^browser: ui2 site controls ' "Site Controls didn't open"
  send key escape
  send state
  expect '"key_window":"browser"' "Site Controls kept the keyboard after Escape"
  send type e
  expect '^browser: title [0-9]* value abcde$' "typing didn't resume in the page after Site Controls"

  send clickid woven-space-chip
  await '^browser: menu window at ' || fail "the Space picker didn't appear"
  send state
  expect '"key_window":"menu"' "the Space picker didn't take focus"
  send key t cmd
  field_keyboard "the Space picker swallowed ⌘T"
  expect '^browser: menu window hidden$' "the Space picker stayed open after ⌘T"
  send state
  expect '"key_window":"modal"' "the closing Space picker took the keyboard back"
  send key escape
  expect '^browser: ui2 modal hidden$' "One Field stayed open after Escape"
fi

send key l cmd
expect '^browser: command edit-url via \(page\|ui\)$' "⌘L with the page focused didn't run Edit URL"
expect '^browser: ui2 field shown Address$' "⌘L didn't open One Field over the address"
field_keyboard "⌘L didn't give One Field the keyboard"
send type "http://localhost:$port/one.html"
send key return
expect '^browser: ui2 field opens Address$' "return in One Field over the address didn't go"
expect "^browser: loaded $first http://localhost:$port/one.html\$" \
  "⌘L, a URL and return didn't load it in the same tab, replacing the address"
[ "$(today)" = "$first" ] || fail "⌘L opened a tab: Today is \"$(today)\", not \"$first\""

open_from_bar "http://localhost:$port/two.html"
second=$tab
[ "$(today)" = "$second $first" ] || fail "Today is \"$(today)\", not two.html's tab over one.html's"
switch "2 cmd" "$first"
switch "1 cmd" "$second"
send key w cmd
expect '^browser: command close-tab via \(page\|ui\)$' "⌘W didn't run Close Tab"
expect "^browser: today $first\$" "⌘W didn't close two.html's tab: Today is \"$(today)\""
expect "^browser: selected $first" "⌘W didn't show the tab left"
send key t cmd shift
expect '^browser: command reopen-closed-tab via \(page\|ui\)$' "⇧⌘T didn't run Reopen Closed Tab"
expect "^browser: loaded [0-9]* http://localhost:$port/two.html\$" "⇧⌘T didn't bring two.html back"

send key , cmd
expect '^browser: command settings via \(page\|ui\)$' "⌘, didn't run Settings"
expect '^browser: ui2 settings opened$' "⌘, didn't open Settings"
settings_ime="skip: composing in Settings' search. The driver's input method is Linux's here."
if [ "$(uname)" = Linux ]; then
  settings_typing() {
    why=$1
    shift
    send state
    typing=$(since | sed -n 's/^browser: ui2 state .*"settings_typing":\({[^}]*}\).*/\1/p' | tail -1)
    [ -n "$typing" ] || fail "$why, and Settings didn't say what it types into"
    for want in "$@"; do
      case $typing in *"$want"*) ;; *) fail "$why: Settings' search is $typing" ;; esac
    done
  }
  settings_typing "⌘, opened Settings with something typed" '"text":""' '"composing":false'
  for _ in $(seq 50); do
    logged '"key_window":"settings"' && break
    sleep 0.1
    send state
  done
  logged '"key_window":"settings"' || fail "⌘, didn't give Settings the keyboard: $(since | grep '^browser: ui2 state' | tail -1)"
  send ime on
  send type zoom
  settings_typing "composing \"zoom\" didn't reach Settings' search" '"text":"zoom"' '"composing":true'
  send key return
  settings_typing "return didn't commit the composition to Settings' search" '"text":"zoom"' \
    '"composing":false'
  case $typing in *'"results":0'* | *'"results":null'*) fail "Settings found nothing for \"zoom\": $typing" ;; esac
  none_since '^browser: ui2 settings Set' || fail "return while composing changed a setting"
  send type xy
  settings_typing "composing after the commit didn't add to it" '"text":"zoomxy"' '"composing":true'
  send key escape
  settings_typing "escape while composing didn't end only the composition" '"text":"zoom"' \
    '"composing":false'
  none_since '^browser: ui2 settings closed$' || fail "escape while composing closed Settings"
  send ime off
  send key escape
  settings_typing "escape didn't clear Settings' search" '"text":""'
  send key escape
  expect '^browser: ui2 settings closed$' "escape on an empty search didn't close Settings"
  send state
  expect '"settings_typing":null' "Settings still says it types after it closed"
  send key t cmd
  field_keyboard "⌘T after Settings closed didn't give One Field the keyboard"
  send ime on
  send type ab
  [ "$marked" = 0,2 ] || fail "after Settings closed, One Field didn't take the composition: marked $marked"
  send key return
  send ime off
  send key escape
  expect '^browser: ui2 modal hidden$' "escape didn't close One Field after Settings"
  ! grep -q "input method isn't active" "$log" ||
    fail "the driver's input method found no text input: $(grep "input method isn't active" "$log" | head -1)"
  settings_ime="ok: Settings' search composes, commits, cancels and finds settings through the input method, and One Field composes after Settings closes."
fi
exec 3>&-
quit
switches=$(sed -n 's/^browser: selected [0-9]* in \([0-9.]*\) ms$/\1/p' "$log" | paste -sd' ' -)
echo "$launch_field"
echo "ok: the page takes keys after a click; ⌘T opens One Field with the keyboard and escape gives" \
  "it back to the page untouched; ⌘L replaces the address in place; ⌘1 and ⌘2 switch tabs" \
  "(${switches:-no timing} ms); ⌘W closes, ⇧⌘T reopens; ⌘, opens Settings."
echo "$settings_ime"
