# check.sh runs this at 820, only when named.

log="$out/shots.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL='data:text/html,<title>start</title>' "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
send place 0 0 1920 1080

loaded_in() {
  for _ in $(seq 300); do
    grep -q "^browser: loaded $1 $2" "$log" && return 0
    kill -0 "$pid" 2> /dev/null || gone
    sleep 0.1
  done
  fail "tab $1 didn't load $2"
}
open_tab() {
  before=$(today)
  if [ -z "$before" ]; then
    resting_key t "empty Space"
  else
    send key t cmd
    bar_shown "⌘T didn't open the command bar"
  fi
  send type "$1"
  send key return
  expect "^browser: today [0-9][0-9]*${before:+ $before}\$" "the tab for $1 didn't open at the top of Today"
  tab=$(today | cut -d' ' -f1)
  loaded_in "$tab" "https://${1%%(*}"
}
pin() {
  send key d cmd
  expect "^browser: pinned\\(.* \\)\\{0,1\\}$tab\\( .*\\)\\{0,1\\}\$" "⌘D didn't pin tab $tab"
}
shot() {
  sleep 2 # the page's entrance motion
  ../tools/window-screenshot.sh "$pid" "$out/shots-$1.png" all || fail "no window to capture"
  size=$(od -An -tu1 -j16 -N8 "$out/shots-$1.png" |
    awk '{ printf "%dx%d", (($1 * 256 + $2) * 256 + $3) * 256 + $4, (($5 * 256 + $6) * 256 + $7) * 256 + $8 }')
  sizes="$sizes shots-$1.png $size"
}

first=$(space)
send menu New Space…
expect '^browser: command new-space via ui$' "New Space in the menu didn't run new-space"
expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard"
send type ilo
send key return
expect "^browser: create space $second ilo\$" "return didn't name the Space ilo"

open_tab wovenbrowser.com
pin
open_tab en.wikipedia.org/wiki/Web_browser
wiki=$tab
pin
open_tab github.com/tielemans-dev/woven
pin
open_tab "en.wikipedia.org/wiki/Chromium_(web_browser)"
open_tab wovenbrowser.com/

sizes=
shot 1-page
send key t cmd
bar_shown "⌘T didn't open the command bar"
send type wiki
expect '^browser: command bar suggestions "wiki"' "the command bar didn't suggest anything for wiki"
shot 2-command-bar
send key escape
bar_hidden "escape didn't close the command bar"
send key 2 cmd
expect "^browser: selected $wiki in " "⌘2 didn't show the pinned Wikipedia tab"
shot 3-pinned
send key , cmd
settings_on_general "⌘, didn't show Settings"
shot 4-settings
send key escape
exec 3>&-
quit
echo "ok: the Store's pictures:$sizes, in $out"
