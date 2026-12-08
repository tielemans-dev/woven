# check.sh runs this at 450.

if [ -z "${ILO_SERVER:-}" ]; then
  echo "skip: sync-devices. It needs ILO_SERVER, an ilo-server built from its repo, to sign in to."
  return 0
fi
if sway_xwayland; then
  echo "skip: sync-devices. It runs on Linux under Xvfb and Wayland, on Windows and on the Mac so far, where the run reaches the clipboard and each copy's windows."
  return 0
fi
[ -f ../core/sync_spaces.cc ] || fail "sync-devices reads how long A's core lets changes settle from"\
" ../core/sync_spaces.cc, which this tree doesn't have beside app/: run it from a whole checkout"
settle=$(grep -E '^constexpr base::TimeDelta kSettle = base::(Seconds|Milliseconds)\([0-9]+\);$' \
  ../core/sync_spaces.cc || true)
case $settle in
*Milliseconds*) settle_ms=$(echo "$settle" | tr -dc 0-9) ;;
*Seconds*) settle_ms=$(($(echo "$settle" | tr -dc 0-9) * 1000)) ;;
*) fail "core/sync_spaces.cc's kSettle, how long A's core lets changes settle, isn't one this reads:"\
" $(grep -n kSettle ../core/sync_spaces.cc | head -3 || true)" ;;
esac
rm -f "$saved" "$launch_frame" "$profile_dir/Account"
. check/ilo-server.sh

moved_notes() {
  grep -o '"[a-z]*_store_migrated_to_os_crypt_async":[a-z]*' "$1/Default/Preferences" 2>/dev/null |
    tr -d '"' | sort | tr '\n' ' ' || true
}
both="account_store_migrated_to_os_crypt_async:true profile_store_migrated_to_os_crypt_async:true "
moved() { [ "$(moved_notes "$1")" = "$both" ]; }
spaces() {
  grep '^browser: spaces ' "$log" | tail -1 | awk '{ print NF - 2 }'
}
await_spaces() {
  for _ in $(seq 300); do
    [ "$(spaces)" = "$1" ] && return 0
    kill -0 "$pid" 2>/dev/null || gone
    sleep 0.1
  done
  fail "$2: $(spaces) Spaces"
}
new_space() {
  local asked
  had=$(spaces)
  forward
  send menu New Space…
  asked=$step
  expect '^browser: command new-space via ui$' "New Space in the menu didn't run new-space on $on"
  await_spaces $((had + 1)) "New Space didn't make a Space on $on"
  expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard on $on"
  send type "$1"
  sed -n "/^browser: drive $asked: /,/^browser: drive $step: /p" "$log" |
    grep -q '^browser: field Space name has the keyboard$' ||
    fail "the name for New Space went in before its field had the keyboard on $on"
  send key return
}
hint=x-kde-passwordManagerHint
! windows || hint=ExcludeClipboardContentFromMonitorProcessing
[ "$(uname)" != Darwin ] || hint=org.nspasteboard.ConcealedType
others=

for logins in "$profile_dir/Default/Login Data" "$profile_dir/Default/Login Data For Account"; do
  [ ! -e "$logins" ] || python3 -I -c '
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("delete from logins")
db.commit()
' "$logins" || fail "the check's profile kept its logins"
done
start a "$profile_dir" 5
if [ "$(uname)" = Darwin ]; then
  post yield $$
  await "^browser: drive $step done" || fail "the driver didn't finish \"yield $$\""
  logged "^browser: yield to $$ refused: " || fail "the driver refused a yield to the check's \
shell, $$, without saying why: $(since | grep "^browser: drive $step: \|^browser: yield " | tr '\n' ' ')"
fi
open_sign_in
sign_in first
await '^browser: account FirstDevice None$' ||
  fail "signing in didn't make A the account's first device"
settings_keyboard
at=$(drawn "sync copy") || fail "Settings › Sync & Import didn't draw Copy with the words"
send clickkey $at
copied_at=$(date +%s)
words=
for _ in $(seq 30); do
  clipboard
  words=$clipped
  [ "$(echo "$words" | wc -w | tr -d " ")" = 24 ] && break
  sleep 0.1
done
[ "$(echo "$words" | wc -w | tr -d " ")" = 24 ] || fail "Copy didn't put 24 words on the clipboard"
clipboard formats
echo "$clipped" | grep -qx "$hint" ||
  fail "the copied words aren't marked for clipboard managers to skip: $(echo "$clipped" | tr '\n' ' ')"
at=$(drawn "sync done") || fail "Settings › Sync & Import didn't draw Done with the words"
send clickkey $at
await 'browser: sync service active$' || fail "A's sync didn't become active"
new_space "from A"
python3 -I - "$db" << 'PY' || fail "the server's store took no plain bookmark"
import sqlite3, sys, time

def varint(n):
    out = b""
    while True:
        out += bytes([(n & 0x7F) | (0x80 if n > 0x7F else 0)])
        n >>= 7
        if not n:
            return out

def field(number, value):
    if isinstance(value, int):
        return varint(number << 3) + varint(value)
    value = value.encode() if isinstance(value, str) else value
    return varint(number << 3 | 2) + varint(len(value)) + value

BOOKMARKS = 32904
db = sqlite3.connect(sys.argv[1], timeout=30)
# The server makes its folders as A first asks for bookmarks.
for _ in range(300):
    folder = db.execute(
        "SELECT account_id, id FROM sync_entities WHERE server_tag = 'bookmark_bar'").fetchone()
    if folder:
        break
    time.sleep(0.1)
account, parent = folder
db.execute("UPDATE sync_stores SET version = version + 1 WHERE account_id = ?", (account,))
version = db.execute(
    "SELECT version FROM sync_stores WHERE account_id = ?", (account,)).fetchone()[0]
guid = "6f1c2a4e-0b7d-4c55-9a3e-2d8f1e7b9c01"
bookmark = (field(1, "https://plain.example.test/") + field(3, "Plain") + field(10, guid) +
            field(11, "Plain") + field(14, "0bc5d13f-2cba-5d74-951f-3f233fe6c908") + field(15, 1))
now = int(time.time() * 1000)
entity = (field(1, "plain-bookmark") + field(2, parent) + field(4, version) + field(5, now) +
          field(6, now) + field(7, "Plain") + field(21, field(BOOKMARKS, bookmark)))
db.execute("INSERT INTO sync_entities (account_id, id, data_type, version, parent_id, deleted, "
           "client_tag_hash, server_tag, entity) VALUES (?, ?, ?, ?, ?, 0, NULL, NULL, ?)",
           (account, "plain-bookmark", BOOKMARKS, version, parent, entity))
db.commit()
PY

guarded=
! engine_has ../core/sync_guard.cc ../engine/patches/ours/chromium-sync-hooks.patch || guarded=1
[ -n "$guarded" ] || echo "skip: sync-devices' plain bookmark. The engine was built before sync's guard."
start b "$PWD/$out/sync-devices-b" 6
! windows || forward
open_sign_in
sign_in
await '^browser: account NeedsSecret None$' || fail "B, signed in, didn't need the account's secret"
await '^browser: account Pairing None$' || fail "B didn't ask the account's devices to add it"
../tools/window-screenshot.sh "$pid" "$out/sync-devices-b-pairing.png" || fail "no window to capture"
device a
forward
await '^browser: pairing asked$' || fail "A didn't take B's request with its window active"
await '^browser: dialog shown Add the device that asked at ' || fail "A didn't ask whether to add B"
await '^browser: dialog confirm at ' || fail "A's question didn't say where Add is"
../tools/window-screenshot.sh "$pid" "$out/sync-devices-a-asked.png" || fail "no window to capture"
add=$(sed -n 's/^browser: dialog confirm at //p' "$log" | tail -1)
await '^browser: dialog takes input$' || fail "A's question never took input"
send click $add
expect '^browser: dialog confirmed$' "a click on Add didn't add B"
device b
await '^browser: account On None$' || fail "B, added by A, didn't turn sync on"
await 'browser: sync service active$' || fail "B's sync didn't become active"
[ -z "$guarded" ] || await "browser: sync dropped an update of Bookmarks that isn't ciphertext$" ||
  fail "B didn't drop the server's plain bookmark"
await_spaces 2 "B, synced, doesn't have A's two Spaces"
new_space "from B"
device a
await_spaces 3 "A doesn't have the Space B made"

start c "$PWD/$out/sync-devices-c" 7
! windows || forward
open_sign_in
sign_in
await '^browser: account NeedsSecret None$' || fail "C, signed in, didn't need the account's secret"
await '^browser: account Pairing None$' || fail "C, needing the secret, didn't offer to pair"
settings_keyboard
at=$(drawn_after "sync use-words" '^browser: account Pairing None$') ||
  fail "C's Settings › Sync & Import didn't offer the words"
send clickkey $at
send type $words
send key return
await '^browser: account On None$' || fail "C didn't turn sync on with the recovery words"
await 'browser: sync service active$' || fail "C's sync didn't become active"
for _ in $(seq 300); do
  [ ! -s "$PWD/$out/sync-devices-c/Default/Preferences" ] || break
  sleep 0.1
done
c_moved=$(moved_notes "$PWD/$out/sync-devices-c")
[ -z "$guarded" ] || await "browser: sync dropped an update of Bookmarks that isn't ciphertext$" ||
  fail "C didn't drop the server's plain bookmark"
await_spaces 3 "C, recovered, doesn't have the account's three Spaces"
[ "$(stored "SELECT count(*) FROM devices")" = 3 ] ||
  fail "the server doesn't know the account's three devices: $(stored "SELECT group_concat(name, '|') FROM devices")"

serve
now_ms() {
  case $(date +%N) in
  *N) perl -MTime::HiRes=time -e 'printf "%d\n", time() * 1000' ;;
  *) echo $(($(date +%s%N) / 1000000)) ;;
  esac
}
now_of_day_ms() {
  case $(date +%N) in
  *N) perl -MTime::HiRes=time -e '$t = time; @l = localtime($t);
      printf "%d\n", (($l[2] * 60 + $l[1]) * 60 + $l[0]) * 1000 + int(($t - int($t)) * 1000)' ;;
  *) date '+%H %M %S %N' | awk '{ printf "%d\n", (($1 * 60 + $2) * 60 + $3) * 1000 + int($4 / 1000000) }' ;;
  esac
}
stamp_ms() {
  echo "$1" | sed -n 's|^\[[^]/]*/\([0-9][0-9]\)\([0-9][0-9]\)\([0-9][0-9]\)\.\([0-9][0-9][0-9]\).*|\1 \2 \3 \4|p' |
    awk '{ printf "%d\n", (($1 * 60 + $2) * 60 + $3) * 1000 + $4 }'
}
b_gets() {
  local b_line a_line
  for _ in $(seq 100); do
    if [ "$(grep -c "$1" "$b_log")" -gt "$2" ]; then
      b_line=$(grep "$1" "$b_log" | sed -n "$(($2 + 1))p")
      a_line=$(sed -n "$(($3 + 1)),\$p" "$a_log" | grep 'browser: sync spaces sent ' | head -1)
      [ -n "$a_line" ] || fail "$5: A's core logged no send after the change, whose time is taken from it"
      [ -n "$(stamp_ms "$a_line")" ] && [ -n "$(stamp_ms "$b_line")" ] ||
        fail "$5: a core line has no time of day to read: A's \"$a_line\", B's \"$b_line\""
      sent_after=$(($(stamp_ms "$a_line") - $4))
      [ "$sent_after" -ge -43200000 ] || sent_after=$((sent_after + 86400000))
      [ "$sent_after" -le 43200000 ] || sent_after=$((sent_after - 86400000))
      [ "$sent_after" -le $((settle_ms + 500)) ] || fail "$5: A's core sent the change $sent_after ms"\
" after the check saw A's last line for it, past the $settle_ms ms settle and 500 ms: \"$a_line\""
      took=$((($(stamp_ms "$b_line") - $(stamp_ms "$a_line") + settle_ms + 86400000) % 86400000))
      [ "$took" -le 2000 ] || fail "$5 in $took ms from A's change, past 2 s: A sent it $settle_ms ms"\
" after the change, \"$a_line\", and B had it at \"$b_line\""
      took_all="$took_all $took"
      sent_all="$sent_all $sent_after"
      return 0
    fi
    sleep 0.05
  done
  fail "$5 within 5 s"
}
took_all=
sent_all=
synced_line="browser: synced today [0-9]* in space [0-9]* at [0-9]* unloaded ${site}login.html?today"
device a
forward
resting_key t "device A window"
send insert "${site}login.html?today-1"
had=$(grep -c "$synced_line-1\$" "$b_log" || true)
a_had=$(wc -l < "$a_log")
send key return
expect "^browser: loaded [0-9]* ${site}login.html?today-1\$" "A's Today tab didn't load"
seen=$(now_of_day_ms)
a_tab=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}login.html?today-1\$|\1|p" "$log" | tail -1)
b_gets "$synced_line-1\$" "$had" "$a_had" "$seen" "A's new Today tab didn't reach B"
b_line=$(grep -o "$synced_line-1\$" "$b_log" | tail -1)
b_tab=$(echo "$b_line" | cut -d' ' -f4)
b_space=$(echo "$b_line" | cut -d' ' -f7)

navigated="browser: synced today $b_tab in space $b_space at [0-9]* unloaded ${site}login.html?today-2\$"
had=$(grep -c "$navigated" "$b_log" || true)
a_had=$(wc -l < "$a_log")
go_from_bar "${site#http://}login.html?today-2"
expect "^browser: loaded $a_tab ${site}login.html?today-2\$" "A's Today tab didn't go to its next page"
seen=$(now_of_day_ms)
b_gets "$navigated" "$had" "$a_had" "$seen" "A's navigation didn't take B's tab, unloaded, to the same page"

post rightclick $(row 0)
expect "^browser: menu shown .*Move to › from B" "A's Today tab's menu didn't offer to move it to \"from B\""
moved="browser: synced today $b_tab in space [0-9]* at 0 unloaded ${site}login.html?today-2\$"
had=$(grep -c "$moved" "$b_log" || true)
a_had=$(wc -l < "$a_log")
send choose "from B"
seen=$(now_of_day_ms)
b_gets "$moved" "$had" "$a_had" "$seen" "A's move to \"from B\" didn't move B's tab"
grep "browser: synced today $b_tab in space " "$b_log" | tail -1 | grep -q " in space $b_space " &&
  fail "B's tab stayed in Space $b_space when A moved it"
for _ in $(seq 50); do
  grep '^browser: today' "$b_log" | tail -1 | tr ' ' '\n' | grep -qx "$b_tab" && break
  sleep 0.1
done
grep '^browser: today' "$b_log" | tail -1 | tr ' ' '\n' | grep -qx "$b_tab" ||
  fail "B's sidebar doesn't list the tab A moved to the Space B shows: $(grep '^browser: today' "$b_log" | tail -1)"
device b
forward
../tools/window-screenshot.sh "$pid" "$out/sync-devices-b-today.png" || fail "no window to capture"
grep -q "^browser: selected $b_tab\( in .*\)\{0,1\}\$" "$log" && fail "B showed the Today tab A moved to the Space B shows"

device a
forward
for _ in $(seq 50); do
  [ "$(today)" = "$a_tab" ] && break
  sleep 0.1
done
[ "$(today)" = "$a_tab" ] || fail "A's \"from B\" doesn't hold just the tab A moved there: $(today)"
post rightclick $(row 0)
expect "^browser: menu shown .*$(cased 'Archive Tab')" "A's Today tab's menu didn't offer Archive Tab"
archived=$(grep '^browser: archive [0-9]* tabs$' "$b_log" | tail -1 | cut -d' ' -f3)
a_had=$(wc -l < "$a_log")
send choose "$(cased 'Archive Tab')"
seen=$(now_of_day_ms)
b_gets "browser: synced close $b_tab\$" 0 "$a_had" "$seen" "A's archiving its tab didn't close B's"
for _ in $(seq 50); do
  [ "$(grep '^browser: archive [0-9]* tabs$' "$b_log" | tail -1 | cut -d' ' -f3)" -gt "${archived:-0}" ] && break
  sleep 0.1
done
[ "$(grep '^browser: archive [0-9]* tabs$' "$b_log" | tail -1 | cut -d' ' -f3)" -gt "${archived:-0}" ] ||
  fail "the tab A archived didn't go to B's archive"
grep -q "^browser: loaded $b_tab " "$b_log" && fail "B loaded the Today tab sync brought it"

commits() {
  grep -c 'UPDATE sync_stores SET version = version WHERE' "$server_log" || true
}
kept() {
  grep -c 'UPDATE sync_stores SET version = version + 1' "$server_log" || true
}
sent_lines() {
  grep -c 'browser: sync spaces sent ' "$log" || true
}
busy_commits=$(commits)
busy_kept=$(kept)
busy_sent=$(sent_lines)
busy_started=$(now_ms)
for i in 1 2 3 4 5 6 7 8 9 10; do
  if [ "$i" = 1 ]; then
    resting_key t "device A window"
  else
    send key t cmd
    bar_shown "⌘T didn't open A's command bar for busy tab $i"
  fi
  send insert "${site}login.html?busy-$i"
  send key return
done
expect "^browser: loaded [0-9]* ${site}login.html?busy-10\$" "A's tenth busy tab didn't load"
for i in 1 2 3 4 5 6 7 8 9 10; do
  go_from_bar "${site#http://}login.html?busy-10-$i"
  expect "^browser: loaded [0-9]* ${site}login.html?busy-10-$i\$" "A's busy navigation $i didn't load"
done
for i in 1 2 3 4 5 6 7 8 9 10; do
  send key w cmd
done
for _ in $(seq 50); do
  [ -z "$(today)" ] && break
  sleep 0.1
done
[ -z "$(today)" ] || fail "⌘W ten times left A's \"from B\" with $(today)"
sleep 2
busy_ms=$(($(now_ms) - busy_started))
busy_commits=$(($(commits) - busy_commits))
busy_kept=$(($(kept) - busy_kept))
busy_looks=$(($(sent_lines) - busy_sent))
busy_items=$(grep 'browser: sync spaces sent ' "$log" | tail -n "$busy_looks" |
  awk '{ n += $(NF - 4) + $(NF - 2); b += $NF } END { printf "%d items, %d bytes", n, b }')
grep -q "throttled an account's commit" "$server_log" &&
  fail "the server throttled a commit of the account's: $(grep "throttled an account's commit" "$server_log" | head -1)"

device a
send agentspace claude-code Claude Code
expect '^browser: made space [1-9][0-9]* for agent claude-code$' "A's driver didn't make the agent's Space"
send agentopen claude-code "${site}login.html?agents-own"
expect '^browser: agent claude-code opened [1-9][0-9]*$' "A's agent didn't open a tab in its Space"
agent_tab=$(sed -n 's/^browser: agent claude-code opened \([0-9]*\)$/\1/p' "$log" | tail -1)
await "^browser: loaded $agent_tab ${site}login.html?agents-own\$" || fail "A's agent's tab didn't load"
forward
send key n cmd alt
expect '^browser: little window opened [0-9]* ' "⌥⌘N didn't open a Little ilo window on A"
send key l cmd
bar_shown "⌘L didn't open the command bar in A's Little ilo window"
expect '^browser: command bar opens inside the window$' \
  "⌘L didn't open the command bar inside A's Little ilo window"
expect '^browser: field Search or enter address has the keyboard$' \
  "⌘L's command bar in A's Little ilo window didn't give its field the keyboard"
send insert "${site}login.html?users-own"
send key return
expect "^browser: loaded [0-9]* ${site}login.html?users-own\$" "A's Little ilo tab didn't load"
store_b="$out/sync-devices-b/Default/Sync Data/LevelDB"
synced=
for _ in $(seq 900); do
  grep -rqa 'login.html?users-own' "$store_b" 2>/dev/null && synced=1 && break
  sleep 0.1
done
[ -n "$synced" ] || fail "A's open tab never reached B's sync store, so an agent's couldn't be told apart"
grep -rqa 'login.html?agents-own' "$store_b" &&
  fail "a tab of A's agent's Space reached B's sync store, as another computer's open tab"
device b
await "^browser: other computers' tabs [1-9]" ||
  fail "B's core never told the app of A's open tab, which B's sync store has"
forward
resting_key t "device B window"
send type login
expect "^browser: command bar lists other computers' tabs: ${site}login.html?users-own on $label" \
  "B's command bar didn't list A's tab for \"login\""
grep "^browser: command bar lists other computers' tabs: " "$log" | grep -q 'agents-own' &&
  fail "B's command bar listed a tab of A's agent's Space"
selected() { grep '^browser: command bar selected ' "$log" | tail -1; }
for _ in 1 2 3; do
  send key down
  selected | grep -q "login.html?users-own\$" && break
done
selected | grep -q "login.html?users-own\$" ||
  fail "↓ never selected A's tab in B's command bar: $(selected)"
send key return
expect "^browser: command bar go ${site}login.html?users-own\$" \
  "↩ on A's tab didn't go to it from B's resting bar"
expect "^browser: loaded [0-9]* ${site}login.html?users-own\$" "↩ on A's tab didn't open its page in B"

device a
forward
resting_key l "device A window"
send insert "${site}login.html"
send key return
expect "^browser: loaded [0-9]* ${site}login.html\$" "A's login page didn't load"
tab=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}login.html\$|\1|p" "$log" | tail -1)
expect "^browser: title $tab login\$" "A's login page didn't paint"
send click 600 60
[ "$active" = 1 ] || fail "A wasn't the active app, so its login page ignored the click"
send key a cmd
send type check@example.test
send key tab
send key a cmd
send type hunter2.sync
send key return
expect "^browser: offer $tab save check@example.test " "A's login brought no offer to save it"
expect "^browser: offer $tab takes input\$" "A's offer to save the login never took input"
send layout
offer_at=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: layout child' |
  grep ' 320x180$' | head -1 | sed 's/^browser: layout child \([0-9]*\),\([0-9]*\) .*/\1 \2/')
[ -n "$offer_at" ] || fail "A's offer card isn't over its window"
send click $((${offer_at% *} + 56)) $((${offer_at#* } + 70))
send key return
expect "^browser: offer $tab answered Accept check@example.test\$" "return didn't save A's login"
send menu Settings…
expect '^browser: settings shown ' "Settings… didn't show A's Settings"
settings_keyboard
send clickkey $(drawn "toolbar Passwords")
expect '^browser: settings tab Passwords$' "a click on Passwords didn't show A's tab"
login="127.0.0.1:$port check@example.test"
await "^browser: passwords [0-9]*: $login\$" || fail "A's Settings didn't list the login it saved"
device b
settings_keyboard
send clickkey $(drawn "toolbar Passwords")
expect '^browser: settings tab Passwords$' "a click on Passwords didn't show B's tab"
await "^browser: passwords [0-9]*: $login\$" ||
  fail "B didn't get the login A saved: $(grep '^browser: passwords ' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/sync-devices-b-password.png" || fail "no window to capture"
unchanged=
if engine_has ../engine/patches/ours/chromium-passwords-new-profile-moved.patch; then
  committed() { stored "SELECT group_concat(version) FROM sync_entities WHERE data_type = 45873"; }
  version=$(committed)
  for _ in $(seq 900); do
    ! moved "$PWD/$out/sync-devices-c" || break
    sleep 0.1
  done
  moved "$PWD/$out/sync-devices-c" || fail "C's Preferences didn't note its password stores moved"\
" to OSCryptAsync in 90 s: $(moved_notes "$PWD/$out/sync-devices-c") (at C's start: ${c_moved:-none})"
  [ "$(committed)" = "$version" ] || fail "the server's login went from version $version, A's, to"\
" $(committed) before B removed it, though no device changed it (#3949). C's Preferences noted at"\
" its start: ${c_moved:-none}"
  [ "$c_moved" = "$both" ] || fail "C's new profile didn't note at its start that its password"\
" stores had nothing to move, so they saved their logins again a minute in (#3949): ${c_moved:-none}"
  unchanged=" which no device sent out again unchanged (version $version throughout, C's Preferences"\
" noted at its start: both),"
else
  echo "skip: sync-devices' unchanged logins (#3949). The engine lacks engine/patches/ours/chromium-passwords-new-profile-moved.patch, so a new profile's password stores save their logins again a minute in."
fi
post clickkey $(drawn "remove login 0")
asks=alert
[ "$(uname)" != Linux ] || asks=dialog
expect "^browser: $asks shown Remove the password for “check@example.test” on 127.0.0.1:$port?\$" \
  "Remove on B didn't ask first"
if [ "$asks" = dialog ]; then
  expect '^browser: dialog settled$' "B's dialog asking to remove the login didn't settle"
  send key return
else
  send choose Remove
fi
expect "^browser: remove login [0-9]* $login\$" "return didn't remove the login on B"
send clickkey $(drawn "toolbar Sync & Import")
expect '^browser: settings tab Sync & Import$' "a click on Sync & Import didn't show B's tab again"
device a
for _ in $(seq 300); do
  [ "$(grep '^browser: passwords ' "$log" | tail -1 | sed 's/.*: //')" = none ] && break
  sleep 0.1
done
[ "$(grep '^browser: passwords ' "$log" | tail -1 | sed 's/.*: //')" = none ] ||
  fail "A didn't hear B remove the login: $(grep '^browser: passwords ' "$log" | tail -1)"

while [ $(($(date +%s) - copied_at)) -lt 92 ]; do
  sleep 1
done
clipboard
cleared=$(grep '^browser: secret clear ' "$log" | tail -1)
[ -z "$clipped" ] ||
  fail "the clipboard still held the words 90 s after A copied them${cleared:+ ($cleared)}"

for d in c b; do
  device $d
  settings_keyboard
  at=$(drawn "sync sign-out") || fail "$d's Settings › Sync & Import didn't draw Sign Out"
  send clickkey $at
  await '^browser: account SignedOut None$' || fail "Sign Out didn't sign $d out"
done
for _ in $(seq 50); do
  left=$(stored "SELECT count(*) FROM devices")
  [ "$left" = 1 ] && break
  sleep 0.2
done
[ "$left" = 1 ] || fail "B and C signed out, but the server knows $left devices"
for d in c b; do
  device $d
  exec 3>&-
  quit_app
  wait "$pid" || fail "$d exited with status $?"
done
exec 6>&- 7>&-
others=
device a
exec 5>&- 3>&-
quit
types=$(grep -h 'browser: sync types ' "$a_log" | tail -1 | sed 's/.*browser: sync types //')
[ -n "$types" ] || fail "A's sync never said what it carries"
case ", $types," in *", Passwords,"*) ;; *) fail "A's sync carries no passwords: $types" ;; esac
if engine_has ../engine/patches/ours/chromium-sync-no-incoming-password-sharing.patch; then
  case $types in
  *"Incoming Password Sharing Invitations"*) fail "A's sync takes another user's passwords: $types" ;;
  esac
else
  echo "skip: sync-devices' shared passwords. The engine was built before sync stopped taking them."
fi
rm -f "$profile_dir/Account"
kill "$ilo_server" 2>/dev/null || true
ilo_server=
echo "ok: A added B, C recovered with the copied words, which the clipboard let go of after 90 s," \
  "a Today tab A opened, navigated, moved and archived did the same on B, unloaded, by their cores' clocks in ms from A's change:$took_all, A sending each in ms after its last line for it:$sent_all;" \
  "a busy run of 10 opens, 10 navigations and 10 closes on A in $busy_ms ms looked $busy_looks times," \
  "sent $busy_items, and the account's devices made $busy_commits commits of $busy_kept items, none throttled;" \
  "A's Little ilo tab reached B, whose command bar listed and opened it, and its agent's never did," \
  "a login A saved reached B,$unchanged whose removal reached A," \
  "and B and C signed out, on a local ilo-server as $email. A synced, with no other user's" \
  "invitations: $types." \
  "Logs: $out/sync-devices-*.log"
