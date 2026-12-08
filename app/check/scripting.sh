# check.sh runs this at 500.

if [ "$(uname)" != Darwin ]; then
  echo "skip: scripting: AppleScript is the Mac's alone."
else
  log="$out/scripting-off.log"
  step=0
  rm -f "$saved" "$launch_frame"
  agents_file="$(dirname "$saved")/Agents"
  rm -f "$agents_file"
  serve
  {
    echo "csrutil: $(csrutil status 2>&1)"
    for db in "$HOME/Library/Application Support/com.apple.TCC/TCC.db" \
      "/Library/Application Support/com.apple.TCC/TCC.db"; do
      echo "$db:"
      sqlite3 -cmd '.timeout 30000' "$db" "select client, indirect_object_identifier, auth_value from access
        where service = 'kTCCServiceAppleEvents'" 2>&1 || true
    done
  } > "$out/scripting-tcc.txt"
  granted=
  if [ "$(sysctl -n kern.hv_vmm_present)" = 1 ] && csrutil status | grep -q disabled; then
    cat > "$out/scripting-grant.py" << 'EOF'
import ctypes, os, sqlite3, sys
db, target, shell = sys.argv[1:]

def responsible_for(pid):
    """The path of the process macOS holds responsible for |pid|, or None where it won't say."""
    try:
        system = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
        get = system.responsibility_get_pid_responsible_for_pid
    except (OSError, AttributeError):
        return None
    get.argtypes, get.restype = [ctypes.c_int], ctypes.c_int
    system.proc_pidpath.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_uint32]
    responsible = get(pid)
    path = ctypes.create_string_buffer(4096)
    if responsible <= 0 or system.proc_pidpath(responsible, path, len(path)) <= 0:
        return None
    return os.fsdecode(path.value)

responsible = responsible_for(int(shell))
# A shell it won't say of: sshd-keygen-wrapper is what macOS's sshd starts each session's shell
# under.
if responsible is None and os.environ.get("SSH_CONNECTION"):
    responsible = "/usr/libexec/sshd-keygen-wrapper"
# An app's own process is a bundle to tccd, not a path, and the pair below is a path's.
if responsible and ".app/Contents/" in responsible:
    responsible = None
print(f"responsible for the shell: {responsible or 'none'}", file=sys.stderr)
# tccd may hold the database, so it waits for its lock (#2966).
tcc = sqlite3.connect(db, timeout=30)
names = [column[1] for column in tcc.execute("pragma table_info(access)")]
rows = tcc.execute("select * from access where service = 'kTCCServiceAppleEvents'"
                   " and indirect_object_identifier = 'com.apple.systemevents'").fetchall()
for row in rows:
    row = dict(zip(names, row))
    row["indirect_object_identifier"] = target
    row["indirect_object_code_identity"] = None
    tcc.execute(f"insert or replace into access ({', '.join(names)})"
                f" values ({', '.join('?' * len(names))})", [row[name] for name in names])
if responsible:
    pair = ("select * from access where service = 'kTCCServiceAppleEvents' and client = ?"
            " and indirect_object_identifier = ?")
    # Any Apple Events row gives the columns this macOS's table has; the pair's own are set.
    base = tcc.execute("select * from access where service = 'kTCCServiceAppleEvents'"
                       " order by client = ? desc limit 1", [responsible]).fetchone()
    if base is None:
        sys.exit(f"TCC holds no kTCCServiceAppleEvents row, client {responsible}, indirect object"
                 f" {responsible}, auth_value 2, and no Apple Events row to make it from")
    # The path as client, allowed by the user (reason 0), with no code requirement, of itself and
    # of the app: a shell detached from sshd is its own responsible process, which no row
    # copied from System Events' above names, and its prompt asks for the app.
    for (obj, obj_type) in ((responsible, 1), (target, 0)):
        row = dict(zip(names, base))
        row.update(client=responsible, client_type=1, indirect_object_identifier=obj,
                   indirect_object_identifier_type=obj_type, auth_value=2, auth_reason=0, flags=0,
                   csreq=None, indirect_object_code_identity=None)
        tcc.execute(f"insert or replace into access ({', '.join(names)})"
                    f" values ({', '.join('?' * len(names))})", [row[name] for name in names])
    tcc.commit()
    for obj in (responsible, target):
        if tcc.execute(pair + " and auth_value = 2", [responsible, obj]).fetchone() is None:
            sys.exit(f"TCC holds no kTCCServiceAppleEvents row, client {responsible}, indirect"
                     f" object {obj}, auth_value 2")
tcc.commit()
print(len(rows))
EOF
    killall tccd 2> /dev/null || true
    granted=$(python3 -I "$out/scripting-grant.py" \
      "$HOME/Library/Application Support/com.apple.TCC/TCC.db" "$app_id" "$$" \
      2> "$out/scripting-grant.err") ||
      fail "the VM's TCC database couldn't let osascript control the app: $(tail -1 \
        "$out/scripting-grant.err")"
    echo "granted: $granted clients; $(grep '^responsible for the shell: ' "$out/scripting-grant.err")" \
      >> "$out/scripting-tcc.txt"
    killall tccd 2> /dev/null || true
  fi

  rm -f "$out/scripting-asked.txt"
  ask() {
    osascript -e "tell application id \"$app_id\" to $1" > "$out/scripting-answer.txt" 2>&1 &
    asking=$!
    for _ in $(seq 300); do
      kill -0 "$asking" 2>/dev/null || break
      sleep 0.1
    done
    status=0
    if kill -0 "$asking" 2>/dev/null; then
      kill "$asking" 2>/dev/null || true
      wait "$asking" 2>/dev/null || true
      status=timeout
    else
      wait "$asking" || status=$?
    fi
    answer=$(tr '\n' ' ' < "$out/scripting-answer.txt" | sed 's/ *$//')
    echo "osascript $1: status $status: $answer" >> "$out/scripting-asked.txt"
  }
  answered() {
    ask "$1"
    [ "$status" = 0 ] || fail "$2: $answer"
  }

  plist="$app/Contents/Info.plist"
  [ "$(/usr/libexec/PlistBuddy -c 'Print :OSAScriptingDefinition' "$plist" 2>/dev/null)" = woven.sdef ] ||
    fail "the app's Info.plist doesn't declare woven's dictionary"
  [ ! -e "$app/Contents/Resources/scripting.sdef" ] || fail "the app has Chromium's scripting.sdef"
  dictionary="$app/Contents/Resources/woven.sdef"
  xmllint --noout --nonet "$dictionary" 2> "$out/scripting-sdef.txt" ||
    fail "the app's dictionary, $dictionary, isn't XML that parses: $(head -3 "$out/scripting-sdef.txt")"
  ! grep -qE 'xi:include|XInclude' "$dictionary" ||
    fail "the app's dictionary, $dictionary, includes another file, so the check for the terms it mustn't have needs the dictionary with its includes resolved, as sdef gives it"
  cp "$dictionary" "$out/scripting.sdef"
  for term in execute save print 'view source' 'copy selection' 'bookmark'; do
    grep -q "name=\"$term\"" "$out/scripting.sdef" && fail "the app's dictionary has $term"
  done

  BROWSER_URL="$site" "$browser" < /dev/null > "$log" 2>&1 &
  pid=$!
  await_load
  ask "count windows"
  [ "$status" = timeout ] &&
    fail "osascript was held at macOS's Automation prompt: TCC doesn't let it control the app"
  [ "$status" != 0 ] || fail "a script counted the windows with scripts off: $answer"
  echo "$answer" | grep -q -- "-1743" || fail "with scripts off, count windows wasn't refused as not permitted: $answer"
  echo "$answer" | grep -q "Scripts are off" || fail "the refusal didn't say scripts are off: $answer"
  grep -q '^browser: script read .*by osascript.* refused: scripts are off$' "$log" ||
    fail "the refused read wasn't logged under its sender"
  quit

  log="$out/scripting.log"
  step=0
  rm -f "$saved" "$launch_frame"
  printf '{"scripts":true}' > "$agents_file"
  BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  first=$(space)
  page=$(today | cut -d' ' -f1)
  send menu New Space…
  expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
  second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
  expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard"
  send type Home
  send key return
  expect "^browser: create space $second Home\$" "the second Space wasn't named Home"
  send agentspace claude-code Claude Code
  expect '^browser: made space [1-9][0-9]* for agent claude-code$' "the driver didn't make the agent's Space"

  answered "count windows" "a script let in couldn't count the windows"
  [ "$answer" = 1 ] || fail "a script counted $answer windows, not 1"
  answered "get name of every space of window 1" "a script couldn't read the Spaces"
  case "$answer" in
  *Home*) ;;
  *) fail "the Spaces a script read had no Home: $answer" ;;
  esac
  case "$answer" in
  *Claude*) fail "a script read the agent's Space: $answer" ;;
  esac
  answered "count spaces of window 1" "a script couldn't count the Spaces"
  [ "$answer" = 2 ] || fail "a script counted $answer Spaces, not the user's 2"
  answered "get id of active space of window 1" "a script couldn't read the Space shown"
  [ "$answer" = "$second" ] || fail "the Space shown was $answer to a script, not $second"

  answered "focus space 1 of window 1" "focus didn't show the first Space"
  expect "^browser: space $first\\( .*\\)\\{0,1\}\$" "focus didn't show the first Space"
  expect '^browser: script show_space .* by osascript' "focus wasn't logged"
  answered "get URL of tab 1 of window 1" "a script couldn't read a tab's URL"
  case "$answer" in
  "$site"*) ;;
  *) fail "tab 1's URL was $answer to a script, not $site" ;;
  esac
  answered "get title of active tab of window 1" "a script couldn't read the shown tab's title"

  answered "make new tab at end of tabs of window 1 with properties {URL:\"${site}?made\"}" \
    "make didn't open a tab"
  expect "^browser: loaded [0-9]* ${site}?made\$" "the made tab didn't load its page"
  expect "^browser: script new_tab .* by osascript" "make new tab wasn't logged"
  answered "select (tab id $page of window 1)" "select didn't show the first tab"
  expect "^browser: selected $page\\( .*\\)\\{0,1\}\$" "select didn't show the first tab"
  answered "make new tab at end of tabs of space 2 of window 1 with properties {URL:\"${site}?home\"}" \
    "make didn't open a tab in the second Space"
  expect "^browser: space $second\\( .*\\)\\{0,1\}\$" "a tab made in Home didn't show Home"
  expect "^browser: loaded [0-9]* ${site}?home\$" "the tab made in Home didn't load its page"

  ask "make new tab at end of tabs of window 1 with properties {URL:\"javascript:alert(1)\"}"
  [ "$status" != 0 ] || fail "a script opened a javascript: URL"
  grep -q '^browser: script new_tab  by osascript.* refused: only an http or https page$' "$log" ||
    fail "the javascript: URL's refusal wasn't logged"
  ask "execute (tab 1 of window 1) javascript \"1\""
  [ "$status" != 0 ] || fail "a script ran JavaScript in a page"

  send key n cmd shift
  expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
  answered "make new window" "make didn't open a window"
  expect '^browser: window opened [0-9]*$' "make new window didn't open a window"
  answered "count windows" "a script couldn't count the windows"
  [ "$answer" = 2 ] || fail "a script counted $answer windows, not the 2 regular ones"

  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings"
  settings_drew
  if ! grep '^browser: settings shown ' "$log" | tail -1 | grep -q ' Other apps$'; then
    send clickkey $(drawn "toolbar Other apps")
    expect '^browser: settings tab Other apps$' "a click on Other apps didn't show its section"
  fi
  settings_drew 'Other apps'
  drawn "switch scripts" > /dev/null || fail "Settings › Providers drew no switch for scripts"
  ../tools/window-screenshot.sh "$pid" "$out/scripting-settings.png" || fail "no window to capture"
  quit
  rm -f "$agents_file"
  entries=$(grep -c '^browser: script ' "$log")
  echo "ok: the app answers ilo's dictionary alone; off, a script is refused and logged; let in," \
    "it read the windows and the user's Spaces and tabs, none of the agent's Space or the private" \
    "window, focused a Space, selected a tab, made tabs and a window as the UI does, and was" \
    "refused a javascript: page and execute; $entries log entries. TCC: ${granted:-no} clients" \
    "granted. Settings: $out/scripting-settings.png"
fi
