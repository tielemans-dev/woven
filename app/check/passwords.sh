# check.sh runs this at 270.

serve
log="$out/passwords.log"
cdp_log="$out/passwords-cdp.log"
step=0
passwords_profile="$PWD/$out/passwords-profile"
scratch=$(mktemp -d)
start_with_cdp "${site}login.html" "$passwords_profile" /login.html
await_load
await '^browser: title [0-9]* login$' || fail "the login page didn't draw"
tab=$(today)
eye() {
  for _ in $(seq 100); do
    asked=$(grep -c '^cdp: reveal ' "$cdp_log" || true)
    echo "reveal pass" >&5
    for _ in $(seq 20); do
      [ "$(grep -c '^cdp: reveal ' "$cdp_log" || true)" -gt "$asked" ] && break
      sleep 0.05
    done
    [ "$(grep '^cdp: reveal ' "$cdp_log" | tail -1)" = "cdp: reveal $1" ] && return 0
  done
  fail "$2: cdp.py said $(grep '^cdp: ' "$cdp_log" | tail -1)"
}
send click 600 60
if [ "$active" != 1 ]; then
  quit
  exec 5>&-
  echo "skip: passwords. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
log_in() {
  expect "^browser: title $tab user [0-9]*\$" "the click didn't put the caret in the username field"
  send key a cmd
  send type check@example.test
  send key tab
  expect "^browser: title $tab pass [0-9]*\$" "Tab didn't move the caret to the password field"
  send key a cmd
  send type "$1"
  send key return
}
offered() {
  expect "^browser: offer $tab $1 check@example.test " "the login brought no offer to $1"
  expect '^browser: offer shown$' "the offer to $1 wasn't shown"
  expect "^browser: offer $tab takes input\$" "the offer to $1 never took input"
  offer_place
}
offer_place() {
  send layout
  child=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: layout child' |
    grep ' 320x180$' | head -1 | sed 's/^browser: layout child //')
  [ -n "$child" ] || fail "the offer's card isn't over the browser window"
  ox=${child%%,*}
  oy=${child#*,}
  oy=${oy%% *}
}
in_offer() {
  [ "$key" = GPUIPanel ] && [ "$focus" = GPUIView ] ||
    fail "$1: the keyboard is in $key, on $focus"
}
offer_field() {
  echo "$((ox + 56)) $((oy + 70))"
}
offer_never() {
  echo "$((ox + 24)) $((oy + 150))"
}
check_offer() {
  read -r content height page_x page_y page_w page_h << EOF
$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' | sed -n \
    's/^browser: layout content \([0-9]*\)x\([0-9]*\),.*, WebContentsViewCocoa \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4 \5 \6/p')
EOF
  [ -n "$page_h" ] || fail "$1: the layout named no page"
  [ "$child" = "$((page_x + page_w - 8 - 320)),$((height - page_y - page_h + 8)) 320x180" ] ||
    fail "$1: the offer is at $child in a window $content wide, its page at $page_x,$page_y ${page_w}x$page_h"
}

log_in hunter2.check
offered save
check_offer "after the login"
../tools/window-screenshot.sh "$pid" "$out/password-offer.png" || fail "no window to capture"
send resize 1000 700
send layout
child=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: layout child' |
  grep ' 320x180$' | head -1 | sed 's/^browser: layout child //')
check_offer "after a resize"

send key t cmd
bar_shown "⌘T didn't open the command bar"
send type "${site#http://}welcome.html"
send key return
expect '^browser: offer hidden$' "showing another tab didn't hide the offer"
expect "^browser: offer $tab gone\$" "showing another tab didn't close Chrome's offer"
switch "$(($(pinned | wc -w) + 2)) cmd" "$tab"
back=$step
send key l cmd
bar_shown "⌘L didn't open the command bar"
send key escape
bar_hidden "escape didn't close the command bar"
sed -n "/^browser: drive $back: /,\$p" "$log" | grep -q '^browser: offer shown$' &&
  fail "showing the tab again brought its closed offer back"
grep -q "^browser: key $tab offer\$" "$log" || fail "the offer gave its tab no key"
key_at() { grep '^browser: key drawn at ' "$log" | tail -1 | cut -d' ' -f5-6; }
click_key() {
  if [ "$(grep '^browser: sidebar tools ' "$log" | tail -1)" != "browser: sidebar tools shown" ]; then
    send move $(key_at)
    expect '^browser: sidebar tools shown$' "the pointer on the key didn't bring the sidebar's tools out"
  fi
  send click $(key_at)
}
[ -n "$(key_at)" ] || fail "the key wasn't drawn"
../tools/window-screenshot.sh "$pid" "$out/password-key.png" || fail "no window to capture"
click_key
expect "^browser: key $tab clicked\$" "a click on the key didn't reach it"
offered save
skip_on_sway_xwayland "the offer's keys and the steps after them"
send click $(offer_field)
send key escape
expect "^browser: offer $tab answered NotNow check@example.test\$" \
  "escape didn't decline the offer the key brought back"
expect '^browser: offer hidden$' "declining didn't hide the offer the key brought back"
go_from_bar "${site#http://}login.html"
expect "^browser: title $tab login\$" "the login page didn't load again"

send click 600 60
log_in hunter2.check
offered save
send click $(offer_field)
in_offer "after a click in the offer"
send key a cmd
send ime on
send type nihongo
[ "$marked" = 0,7 ] || fail "the offer's field didn't take the composition: marked $marked"
send key space
[ "$marked" = 0,3 ] || fail "the offer's field didn't take the conversion: marked $marked"
committed=$((step + 1))
send key return
[ "$marked" = none ] || fail "return didn't commit the composition: marked $marked"
send ime off
../tools/window-screenshot.sh "$pid" "$out/password-offer-ime.png" || fail "no window to capture"
send key a cmd
send type check@example.test
send key return
expect "^browser: offer $tab answered Accept check@example.test\$" "return didn't save"
[ "$(since "$committed" | grep -c "^browser: offer $tab answered")" = 1 ] ||
  fail "return committing the composition answered"
expect '^browser: offer hidden$' "saving didn't hide the offer"
expect "^browser: offer $tab gone\$" "saving didn't close Chrome's offer"

go_from_bar "${site#http://}login.html"
expect "^browser: title $tab filled\$" "the login page didn't fill the saved password in"
await "^browser: key $tab saved\$" || fail "the saved login gave the page no key"
click_key
expect "^browser: key $tab clicked\$" "a click on the saved login's key didn't reach it"
expect '^browser: command site-controls via key$' \
  "the saved login's key didn't open the Site Controls"
expect '^browser: site controls settled$' "the Site Controls the key opened didn't settle"
send key escape
expect '^browser: site controls hidden$' "escape didn't close the Site Controls the key opened"
send key t cmd
bar_shown "⌘T didn't open the command bar"
send type "${site#http://}login.html"
send key return
expect '^browser: selected [0-9]*\( in .*\)\{0,1\}$' "the login page typed after ⌘T showed no new tab"
fresh=$(since | sed -n 's/^browser: selected \([0-9]*\).*/\1/p' | tail -1)
[ "$fresh" != "$tab" ] || fail "the login page typed after ⌘T showed tab $tab, not a new tab"
await "^browser: title $fresh filled\$" ||
  fail "the login page in a new tab from ⌘T didn't fill the saved password in"
await "^browser: key $fresh saved\$" ||
  fail "the login page in a new tab from ⌘T had no key for the saved login, as tab $tab's had: $(grep "^browser: key $fresh " "$log" | tail -3 | tr '\n' ' ')"
send key w cmd
expect '^browser: selected [0-9]*\( in .*\)\{0,1\}$' "⌘W on the new tab at the login page showed no other tab"
[ "$(since | sed -n 's/^browser: selected \([0-9]*\).*/\1/p' | tail -1)" = "$tab" ] ||
  switch "$(($(pinned | wc -w) + 2)) cmd" "$tab"
count_children() {
  send layout
  listed=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: layout child' || true)
  children=$(printf '%s' "$listed" | grep -c . || true)
}
dropdown_shown() {
  local looked_from=${SECONDS:-$(date +%s)}
  while :; do
    count_children
    printf '%s\n' "$listed" | grep . | grep -qvxF -e "$before" && return
    [ $((${SECONDS:-$(date +%s)} - looked_from)) -lt 30 ] || break
  done
  seen="the child windows before the click: ${before:-none}; at the last look: ${listed:-none}"
  fail "$1 in 30 s; $seen"
}
dropdown_gone() {
  send key escape
  for _ in $(seq 30); do
    count_children
    [ "$children" = "$shown" ] && return
  done
  fail "$1"
}
send click 600 60
send key tab
send key a cmd
send key backspace
expect "^browser: title $tab cleared\$" "clearing the password didn't undo the fill"
count_children
before=$listed
send click 600 60
dropdown_shown "a click in the username field showed no dropdown of logins under it"
send key down
expect "^browser: title $tab filled\$" "down didn't preview the saved login"
../tools/window-screenshot.sh "$pid" "$out/password-fill.png" || fail "no window to capture"
# Chrome ignores a suggestion accepted in the first 500 ms its dropdown is drawn
# (kIgnoreEarlyClicksOnSuggestionsDuration), and nothing marks when that ends.
sleep 0.6
send key return
expect "^browser: title $tab chosen\$" "Chrome's dropdown didn't fill the saved login in"
send click 600 60
send key tab
eye hidden "the eye showed for the password filled in"
send key a cmd
send key backspace
send type hunter3.check
eye shown "the eye didn't show once a password was typed"
../tools/window-screenshot.sh "$pid" "$out/password-reveal.png" || fail "no window to capture"
send click 600 60
eye hidden "the eye stayed once the password field lost focus"
send key return
offered update
../tools/window-screenshot.sh "$pid" "$out/password-update.png" || fail "no window to capture"
send click $(offer_field)
in_offer "after a click in the update offer"
send key escape
expect "^browser: offer $tab answered NotNow check@example.test\$" "escape didn't decline"
expect '^browser: offer hidden$' "declining didn't hide the offer"

go_from_bar "localhost:$port/login.html"
expect "^browser: title $tab login\$" "the login page didn't load on localhost"
send click 600 60
log_in hunter2.check
offered save
send click $(offer_never)
expect "^browser: offer $tab answered Never check@example.test\$" "Never didn't answer"
expect '^browser: offer hidden$' "Never didn't hide the offer"

last_controls() { grep '^browser: site controls http' "$log" | tail -1; }
controls="^browser: site controls http://localhost:$port: "
bar_command site-controls "Site Controls" "site controls"
expect "${controls}.*; passwords never localhost:$port\$" \
  "the Site Controls didn't list localhost as set to Never: $(last_controls)"
expect '^browser: site controls settled$' "the Site Controls didn't open"
../tools/window-screenshot.sh "$pid" "$out/site-controls-never.png" || fail "no window to capture"
click_placed post "line Passwords"
expect "^browser: menu shown $(cased 'Offer to Save Passwords, All Passwords…')\$" \
  "the Passwords line didn't offer to take localhost off Never"
send choose "$(cased 'Offer to Save Passwords')"
expect "^browser: site controls allow saving localhost:$port\$" "Offer to Save Passwords didn't run"
expect "^browser: remove login [0-9]* never localhost:$port\$" \
  "Offer to Save Passwords didn't take localhost off Never"
expect "${controls}[^;]*; [^;]*\$" \
  "the Site Controls kept the Passwords row once localhost was off Never: $(last_controls)"
send key escape
expect '^browser: site controls hidden$' "escape didn't close the Site Controls"

go_from_bar "${site#http://}login.html"
expect "^browser: title $tab filled\$" "the login page didn't fill the saved password in again"
controls="^browser: site controls http://127.0.0.1:$port: "
bar_command site-controls "Site Controls" "site controls"
expect "${controls}.*; passwords 127.0.0.1:$port check@example.test\$" \
  "the Site Controls didn't list the saved login: $(last_controls)"
expect '^browser: site controls settled$' "the Site Controls didn't open on the first site"
../tools/window-screenshot.sh "$pid" "$out/site-controls-passwords.png" ||
  fail "no window to capture"
click_placed post "line Passwords"
expect "^browser: menu shown $(cased 'Remove “check@example.test”…, All Passwords…')\$" \
  "the Passwords line didn't offer to remove the saved login"
send choose "$(cased 'All Passwords…')"
expect '^browser: site controls run passwords$' "All Passwords… didn't run"
expect '^browser: settings tab Passwords$' "All Passwords… didn't show Settings' Passwords tab"
settings_drew Passwords
expect "^browser: passwords [0-9]*: 127.0.0.1:$port check@example.test\$" \
  "Settings didn't list the saved login alone: $(grep '^browser: passwords ' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/settings-passwords.png" || fail "no window to capture"
post clickkey $(drawn "remove login 0")
asks=alert
[ "$(uname)" = Linux ] && asks=dialog
expect "^browser: $asks shown Remove the password for “check@example.test” on 127.0.0.1:$port?\$" \
  "Remove in Settings didn't ask first"
if [ "$asks" = dialog ]; then
  expect '^browser: dialog settled$' "Settings' dialog didn't settle"
  send key escape
  expect '^browser: dialog hidden$' "escape didn't cancel Settings' dialog"
else
  asked=$(wc -l < "$log")
  sleep 2 # the alert held open, its loop running the UI's timers
  send choose Cancel
  ! tail -n "+$((asked + 1))" "$log" | grep -q 'gpui dropped\|panicked\|already borrowed' ||
    fail "the UI's work in the alert's loop found it in an update: $(tail -n "+$((asked + 1))" "$log" |
      grep 'gpui dropped\|panicked\|already borrowed' | head -3 | tr '\n' ';')"
fi
none_since '^browser: remove login' || fail "Cancel removed the login"
click_in_sight "switch save and fill addresses"
expect '^browser: save and fill addresses off$' "a click on Save and fill addresses didn't switch it off"
click_in_sight "switch save and fill addresses"
expect '^browser: save and fill addresses on$' "a second click didn't switch addresses back on"
post clickkey $(drawn "manage passwords")
expect '^browser: manage passwords [0-9]*$' "a click on Manage Passwords… didn't run it"
expect '^browser: settings hidden$' "Manage Passwords… didn't hide Settings"
await '^browser: loaded [0-9]* chrome://password-manager/passwords$' ||
  fail "Manage Passwords… didn't open Chrome's password manager page"
manager=$(grep '^browser: loaded [0-9]* chrome://password-manager/passwords$' "$log" | tail -1 |
  cut -d' ' -f3)
[ "$manager" != "$tab" ] || fail "Manage Passwords… opened Chrome's page in the login's tab"
go_from_bar 'chrome://password-manager/passwords?q=check@example.test'
await "^browser: loaded $manager chrome://password-manager/passwords?q=check\(@\|%40\)example.test\$" ||
  fail "Chrome's password manager page didn't search for the login"
for _ in $(seq 100); do
  asked=$(grep -c '^cdp: shows ' "$cdp_log" || true)
  echo "shows chrome://password-manager/ check@example.test" >&5
  for _ in $(seq 20); do
    [ "$(grep -c '^cdp: shows ' "$cdp_log" || true)" -gt "$asked" ] && break
    sleep 0.05
  done
  [ "$(grep '^cdp: shows ' "$cdp_log" | tail -1)" = "cdp: shows yes" ] && break
done
[ "$(grep '^cdp: shows ' "$cdp_log" | tail -1)" = "cdp: shows yes" ] ||
  fail "Chrome's password manager page didn't list the login: cdp.py said $(tail -1 "$cdp_log")"
../tools/window-screenshot.sh "$pid" "$out/password-manager.png" || fail "no window to capture"
send key w cmd
expect "^browser: tab $manager closed\$" "⌘W didn't close Chrome's password manager page"
expect '^browser: today ' "closing Chrome's password manager page didn't change Today"
welcome=$(today | cut -d' ' -f1)
[ "$welcome" != "$tab" ] || fail "the welcome page's tab isn't above the login's: Today is \"$(today)\""
expect "^browser: selected $welcome\( in .*\)\{0,1\}\$" \
  "closing Chrome's password manager page, searched from the bar, didn't show the top Today tab"
switch "$(($(pinned | wc -w) + 2)) cmd" "$tab"
if [ "$(uname)" = Darwin ]; then
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings"
  if [ "$(grep '^browser: settings shown ' "$log" | tail -1)" != "browser: settings shown Passwords" ]; then
    settings_drew
    send clickkey $(drawn "toolbar Passwords")
    expect '^browser: settings tab Passwords$' "a click on Passwords didn't show its section"
  fi
  settings_drew Passwords
  post clickkey $(drawn "manage passkeys")
  expect '^browser: manage passkeys [0-9]*$' "a click on Manage Passkeys… didn't run it"
  expect '^browser: settings hidden$' "Manage Passkeys… didn't hide Settings"
  await '^browser: loaded [0-9]* chrome://settings/passkeys$' ||
    fail "Manage Passkeys… didn't open Chrome's list of the passkeys on this Mac"
  passkeys=$(grep '^browser: loaded [0-9]* chrome://settings/passkeys$' "$log" | tail -1 |
    cut -d' ' -f3)
  [ "$passkeys" != "$tab" ] || fail "Manage Passkeys… opened Chrome's list in the login's tab"
  ../tools/window-screenshot.sh "$pid" "$out/passkeys-list.png" || fail "no window to capture"
  send key w cmd
  expect "^browser: tab $passkeys closed\$" "⌘W didn't close Chrome's list of passkeys"
  expect "^browser: selected $tab\( in .*\)\{0,1\}\$" \
    "closing Chrome's list of passkeys didn't show the login's tab it opened over"
  switch "$(($(pinned | wc -w) + 1)) cmd" "$welcome"
  switch "$(($(pinned | wc -w) + 2)) cmd" "$tab"
fi

send click $page_point
bar_command site-controls "Site Controls" "site controls"
expect '^browser: site controls settled$' "the Site Controls didn't open again"
click_placed post "line Passwords"
expect "^browser: menu shown $(cased 'Remove “check@example.test”…, All Passwords…')\$" \
  "the Passwords line didn't offer to remove the saved login again"
send choose 'Remove “check@example.test”…'
expect '^browser: site controls run remove-login$' "Remove didn't run"
expect "^browser: dialog shown Remove the password for “check@example.test” on 127.0.0.1:$port?\$" \
  "Remove didn't ask first"
expect '^browser: dialog settled$' "the dialog asking to remove the login didn't settle"
../tools/window-screenshot.sh "$pid" "$out/password-remove.png" || fail "no window to capture"
send key return
expect "^browser: remove login [0-9]* 127.0.0.1:$port check@example.test\$" \
  "return didn't remove the login"
expect "^browser: passwords [0-9]*: none\$" "Settings didn't hear the login was removed"

generation_offered() {
  go_from_bar "${site#http://}signup.html"
  expect "^browser: title $tab signup\$" "the sign-up page didn't load"
  send click 600 60
  send type "$1"
  send key tab
  send key down
  expect "^browser: title $tab offered\$" "Chrome's popup didn't offer a password to the field"
}
generation_offered own@example.test
../tools/window-screenshot.sh "$pid" "$out/password-generation.png" || fail "no window to capture"
send key up
send key return
expect "^browser: title $tab own\$" "Choose Your Own didn't leave the password field to the user"
generation_offered new@example.test
send key up
send key down
send key return
expect "^browser: title $tab generated\$" "Use Strong Password didn't fill a password in"
await "^browser: passwords [0-9]*: 127.0.0.1:$port new@example.test\$" ||
  fail "Settings didn't hear the save: $(grep '^browser: passwords ' "$log" | tail -1)"
send click 600 60
send key return
expect "^browser: title $tab welcome\$" "the sign-up didn't go through"
none_since "^browser: offer $tab " || fail "the generated password brought an offer to save it"

bar_command site-controls "Site Controls" "site controls"
expect "${controls}.*; passwords 127.0.0.1:$port new@example.test\$" \
  "the Site Controls didn't list the generated login: $(last_controls)"
expect '^browser: site controls settled$' "the Site Controls didn't open after the sign-up"
click_placed post "line Passwords"
expect "^browser: menu shown $(cased 'Remove “new@example.test”…, All Passwords…')\$" \
  "the Passwords line didn't offer to remove the generated login"
send choose "$(cased 'All Passwords…')"
expect '^browser: site controls run passwords$' "All Passwords… didn't run again"
expect '^browser: settings shown Passwords$' "All Passwords… didn't show Settings' Passwords tab again"
settings_drew Passwords
click_in_sight "switch offer to save passwords"
expect '^browser: offer to save passwords off$' "a click on Offer to save passwords didn't switch it off"
../tools/window-screenshot.sh "$pid" "$out/settings-passwords-off.png" || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"

send click $page_point
go_from_bar "${site#http://}login.html"
expect "^browser: title $tab login\$" "the login page didn't load after the sign-up"
send click 600 60
off=$step
log_in hunter2.off
expect "^browser: title $tab welcome\$" "the login didn't post"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send key escape
bar_hidden "escape didn't close the command bar"
sed -n "/^browser: drive $off: /,\$p" "$log" | grep -q "^browser: offer $tab " &&
  fail "the login brought an offer with Offer to save passwords off"

submit_form() {
  send click 600 60
  send type "$1"
  shift
  for value in "$@"; do
    send key tab
    send type "$value"
  done
  send key return
}
offered_to_save() {
  expect "^browser: offer $tab $1 [0-9]*\$" "the $1 form brought no offer to save it"
  expect '^browser: offer shown$' "the offer to save the $1 wasn't shown"
  expect "^browser: offer $tab takes input\$" "the offer to save the $1 never took input"
  offer_place
  send click $((ox + 160)) $((oy + 24))
  in_offer "after a click on the offer to save the $1"
}
go_from_bar "${site#http://}address.html"
expect "^browser: title $tab address\$" "the address page didn't load"
submit_form 'Ada Lovelace' '1 Check Street' Springfield IL 62701 'United States' ada@example.test
offered_to_save address
../tools/window-screenshot.sh "$pid" "$out/address-offer.png" || fail "no window to capture"
send key return
expect "^browser: offer $tab answered Accept \$" "return didn't save the address"
expect "^browser: offer $tab gone\$" "saving the address left Chrome's offer open"
go_from_bar "${site#http://}address.html"
expect "^browser: title $tab address\$" "the address page didn't load again"
count_children
before=$listed
send click 600 60
dropdown_shown "a click in the address field showed no dropdown of saved addresses"
send key down
expect "^browser: title $tab filled\$" "Chrome's dropdown didn't offer the saved address"
../tools/window-screenshot.sh "$pid" "$out/address-fill.png" || fail "no window to capture"
send key escape
go_from_bar "${site#http://}card.html"
expect "^browser: title $tab card\$" "the card page didn't load"
submit_form 'Ada Lovelace' 4111111111111111 12 2030
offered_to_save card
../tools/window-screenshot.sh "$pid" "$out/card-offer.png" || fail "no window to capture"
send key escape
expect "^browser: offer $tab answered NotNow \$" "escape didn't decline the card"
expect "^browser: offer $tab gone\$" "declining the card left Chrome's offer open"

if [ "$(uname)" = Darwin ]; then
  send menubar Edit
  edit='^browser: menu bar Edit: '
  expect "$edit.*, Find › [^,]*, AutoFill › Contact…, AutoFill › Passwords…, AutoFill › Credit Card…" \
    "Edit lacks ilo's AutoFill after Find: $(grep "$edit" "$log" | tail -1)"
  [ "$(grep "$edit" "$log" | tail -1 | grep -o 'AutoFill ›' | wc -l)" -eq 3 ] ||
    fail "Edit has the system's AutoFill too: $(grep "$edit" "$log" | tail -1)"
  go_from_bar "${site#http://}address.html"
  expect "^browser: title $tab address\$" "the address page didn't load for Edit › AutoFill"
  count_children
  shown=$children
  before=$listed
  send click 600 60
  dropdown_shown "a click in the address field showed no dropdown"
  dropdown_gone "escape didn't close the dropdown the click showed"
  send menu "AutoFill › Contact…"
  expect "^browser: autofill $tab dropdown\$" "Edit › AutoFill › Contact… didn't find the focused field"
  dropdown_shown "Edit › AutoFill › Contact… showed no dropdown at the focused field"
  ../tools/window-screenshot.sh "$pid" "$out/autofill-menu.png" || fail "no window to capture"
  send key down
  expect "^browser: title $tab filled\$" "the dropdown Edit › AutoFill showed didn't offer the address"
  dropdown_gone "escape didn't close the dropdown Edit › AutoFill showed"
  send menu "AutoFill › Passwords…"
  expect "^browser: autofill $tab dropdown\$" "Edit › AutoFill › Passwords… didn't find the field"
  dropdown_shown "Edit › AutoFill › Passwords… showed no dropdown at the focused field"
  dropdown_gone "escape didn't close the dropdown of logins"
  send click 600 600
  expect "^browser: title $tab unfocused\$" "a click below the form left a field with the page's focus"
  send menu "AutoFill › Credit Card…"
  expect "^browser: autofill $tab no field\$" "Edit › AutoFill found a field after a click off them"
  expect '^browser: settings [a-z]* Passwords$' \
    "Edit › AutoFill with no field focused didn't show Settings' Passwords tab"
  settings_drew Passwords
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings after Edit › AutoFill"
else
  echo "skip: Edit › AutoFill: the menu bar is the Mac's alone."
fi
saved_autofill() { grep '^browser: autofill [0-9]*: ' "$log" | tail -1 | sed 's/^browser: autofill [0-9]*: //'; }
send key , cmd
expect '^browser: settings shown Passwords$' "⌘, didn't show Settings' Passwords tab again"
settings_drew Passwords
for _ in $(seq 100); do
  [ "$(saved_autofill)" = "1 addresses, 0 cards" ] && break
  sleep 0.1
done
[ "$(saved_autofill)" = "1 addresses, 0 cards" ] ||
  fail "Settings didn't hear of the saved address alone: $(saved_autofill)"
remove_at=$(drawn "remove autofill 0") || fail "Settings didn't list the saved address"
../tools/window-screenshot.sh "$pid" "$out/settings-address.png" || fail "no window to capture"
post clickkey $remove_at
expect "^browser: $asks shown Remove the address for “.*”?\$" "Remove on the address didn't ask first"
if [ "$asks" = dialog ]; then
  expect '^browser: dialog settled$' "Settings' dialog didn't settle"
  send key return
else
  send choose Remove
fi
expect '^browser: remove address [0-9]*$' "Remove in the dialog didn't remove the address"
for _ in $(seq 100); do
  [ "$(saved_autofill)" = "0 addresses, 0 cards" ] && break
  sleep 0.1
done
[ "$(saved_autofill)" = "0 addresses, 0 cards" ] ||
  fail "Settings didn't hear the address was removed: $(saved_autofill)"

send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings after removing the address"
send click $page_point
go_from_bar "${site#http://}card.html"
expect "^browser: title $tab card\$" "the card page didn't load again"
submit_form 'Grace Hopper' 5555555555554444 11 2031
offered_to_save card
send key return
expect "^browser: offer $tab answered Accept \$" "return didn't save the card"
expect "^browser: offer $tab gone\$" "saving the card left Chrome's offer open"
send click $page_point
send key , cmd
expect '^browser: settings shown Passwords$' "⌘, didn't show Settings' Passwords tab with the card"
settings_drew Passwords
for _ in $(seq 100); do
  [ "$(saved_autofill)" = "0 addresses, 1 cards" ] && break
  sleep 0.1
done
[ "$(saved_autofill)" = "0 addresses, 1 cards" ] ||
  fail "Settings didn't hear of the saved card: $(saved_autofill)"
remove_at=$(drawn "remove autofill 0") || fail "Settings didn't list the saved card"
../tools/window-screenshot.sh "$pid" "$out/settings-autofill.png" || fail "no window to capture"
post clickkey $remove_at
expect "^browser: $asks shown Remove the card “Grace Hopper”?\$" "Remove on the card didn't ask first"
if [ "$asks" = dialog ]; then
  expect '^browser: dialog settled$' "Settings' dialog didn't settle"
  send key return
else
  send choose Remove
fi
expect '^browser: remove card [0-9]*$' "Remove didn't remove the card"
for _ in $(seq 100); do
  [ "$(saved_autofill)" = "0 addresses, 0 cards" ] && break
  sleep 0.1
done
[ "$(saved_autofill)" = "0 addresses, 0 cards" ] ||
  fail "Settings didn't hear the card was removed: $(saved_autofill)"

click_in_sight "switch save and fill addresses"
expect '^browser: save and fill addresses off$' "a click on Save and fill addresses didn't switch it off"
click_in_sight "switch save and fill payment methods"
expect '^browser: save and fill payment methods off$' \
  "a click on Save and fill payment methods didn't switch it off"
../tools/window-screenshot.sh "$pid" "$out/settings-autofill-off.png" || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings after switching autofill off"
send click $page_point
go_from_bar "${site#http://}address.html"
expect "^browser: title $tab address\$" "the address page didn't load with addresses off"
off=$step
submit_form 'Grace Hopper' '2 Check Street' Arlington VA 22201 'United States' grace@example.test
expect "^browser: title $tab welcome\$" "the address didn't post with addresses off"
go_from_bar "${site#http://}card.html"
expect "^browser: title $tab card\$" "the card page didn't load with payment methods off"
submit_form 'Grace Hopper' 5555555555554444 11 2031
expect "^browser: title $tab welcome\$" "the card didn't post with payment methods off"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send key escape
bar_hidden "escape didn't close the command bar"
sed -n "/^browser: drive $off: /,\$p" "$log" | grep -q "^browser: offer $tab " &&
  fail "an address or card brought an offer with Save and fill switched off"
quit
exec 5>&-
rm -rf "$scratch"
echo "ok: a submitted login offers to save its password in a card 18 from the page's top right, through a resize; another tab closes it, and the key after the host brings it back; Japanese input composes in its username field and return commits it without saving; return saves the username as left, and the login page fills the saved password in, with a key that opens the Site Controls, which the login page has in a new tab from ⌘T from its first page too, and Chrome's dropdown fills it in again; the eye shows in the password field once one is typed, never for the one filled in, and goes with the field's focus; a changed password offers to update it, which escape declines; and Never answers on another site, whose Site Controls take it off Never; the first site's Site Controls name its login, All Passwords… lists it in Settings, where Remove asks and Cancel keeps it and Manage Passwords… opens Chrome's password manager page listing it, and the row's Remove asks in the dialog and removes it, which Settings hears; a sign-up form offers Chrome's strong password, which Choose Your Own leaves to the user and Use Strong Password fills in and saves, with no offer; and Settings' Offer to save passwords switched off keeps the next login from bringing an offer, and Save and fill addresses switches off and on; a form's address offers to save it in the card, return saves it and Chrome's dropdown then offers it, and a card's offer declines with escape; on the Mac, Edit › AutoFill has ilo's items alone, after Find, whose Contact… and Passwords… open Chrome's dropdown at the focused field, and Credit Card… with none focused opens Settings › Passwords; Settings lists the address, and then a card return saved, and Remove asks first and removes each; and Save and fill addresses and payment methods switched off keep a new address and the card from bringing an offer. Windows: $out/password-offer.png, $out/password-key.png, $out/password-fill.png, $out/password-reveal.png, $out/password-offer-ime.png, $out/password-update.png, $out/site-controls-never.png, $out/site-controls-passwords.png, $out/settings-passwords.png, $out/password-manager.png, $out/password-remove.png, $out/password-generation.png, $out/settings-passwords-off.png, $out/address-offer.png, $out/address-fill.png, $out/card-offer.png, $out/settings-address.png, $out/settings-autofill.png, $out/settings-autofill-off.png, $out/autofill-menu.png (Mac)"
