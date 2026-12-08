# check.sh runs this at 80.

log="$out/agents.log"
step=0
rm -f "$saved" "$launch_frame"
history_file="$profile_dir/Default/Agent sessions"
mkdir -p "$profile_dir/Default"
python3 -I - "$history_file" << 'PY'
import json, sys, time
now = int(time.time())
def past(id, title, ago, orders):
    def step(at, action, site, refused=""):
        return {"at": now - ago - at, "action": action, "site": site, "refused": refused}
    return {"id": id, "title": title, "agent": "Claude Code", "started": now - ago - 300,
            "ended": now - ago,
            "pages": [{"title": "Booking", "url": "https://check-allowed.example/booking"}],
            "orders": orders, "messages": 0, "answers": "claude-code",
            "steps": [step(240, "open_tab", "check-allowed.example"),
                      step(180, "click", "check-allowed.example"),
                      step(120, "passwords", "",
                           "Agents never read passwords, cookies or autofill data.")]}
with open(sys.argv[1], "w", encoding="utf-8") as file:
    for entry in (past("check-new", "Book a table for four", 3600, 1),
                  past("check-old", "Compare the museum passes", 30 * 24 * 3600, 0)):
        file.write(json.dumps(entry) + "\n")
PY
agents_file="$(dirname "$saved")/Agents"
printf '{"on":false,"agents":[],"grants":{"claude-code":{"check-allowed.example":"always"}}}' > "$agents_file"
serve_tls wikipedia '<meta charset=utf-8><link rel=icon href="data:,"><title>Arc (web browser)</title>
<h1>Arc (web browser)</h1>' en.wikipedia.org
BROWSER_DRIVE=1 BROWSER_URL='https://en.wikipedia.org/wiki/Arc_(web_browser)' \
  "$browser" --host-resolver-rules="$tls_rules" --ignore-certificate-errors-spki-list="$tls_key" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
first=$(space)
user_tab=$(today | cut -d' ' -f1)
mac=
made="a Space made for an agent stays out of the Spaces menu"
if [ "$(uname)" = Darwin ]; then
  mac=1
  made="a Space made for an agent with the Spaces menu open stays out of the menu bar"
  post openmenu Spaces
  expect '^browser: menu tracked New Space…' "the Spaces menu didn't open"
else
  echo "skip: an agent's Space made with the Spaces menu open, and the menu bar not put up under it: AppKit's main menu, replaced under an open menu, is the Mac's."
fi
post agentspace claude-code Claude Code
expect '^browser: made space [1-9][0-9]* for agent claude-code$' "the driver didn't make the agent's Space"
agent=$(grep '^browser: made space' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: task space $agent Claude Code\$" "the window didn't keep the agent's Space apart"
grep -q "^browser: added space $agent " "$log" && fail "the agent's Space reached the Space button's menu"
grep '^browser: spaces ' "$log" | tail -1 | grep -qw "$agent" && fail "the window lists the agent's Space"
if [ -n "$mac" ]; then
  none_since '^browser: menu bar put up' || fail "the menu bar was put up with the menu still open"
  post dismiss
fi
send agentspace task-1 Find a flight
expect '^browser: made space [1-9][0-9]* for agent task-1$' "the driver didn't make the task's Space"
task=$(grep '^browser: made space .* for agent task-1$' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: task space $task Find a flight\$" "the window didn't keep the task's Space apart"
grep -q "^browser: added space $task " "$log" && fail "the task's Space reached the Space button's menu"
grep '^browser: spaces ' "$log" | tail -1 | grep -qw "$task" && fail "the window lists the task's Space"
send menubar Spaces
expect '^browser: menu bar Spaces: ' "the Spaces menu didn't come"
grep '^browser: menu bar Spaces: ' "$log" | tail -1 | grep -q 'Claude Code' &&
  fail "the Spaces menu lists the agent's Space"
grep '^browser: menu bar Spaces: ' "$log" | tail -1 | grep -q 'Find a flight' &&
  fail "the Spaces menu lists the task's Space"
grep -q "^browser: agent space $first " "$log" && fail "the user's Space is an agent's"
send agentmayact claude-code "$user_tab"
expect "^browser: agent claude-code may act on $user_tab: 0\$" "the agent may act on the user's tab"
expect "^browser: agent activity claude-code $user_tab navigate refused: The tab isn't in the agent's own Space.\$" \
  "the refusal didn't reach the activity log"
refused() {
  send agentmayact claude-code "$user_tab" "$1"
  expect "^browser: agent claude-code may act on $user_tab: 0\$" "the agent may $1"
  expect "^browser: agent activity claude-code $user_tab $1 refused: $2\$" \
    "the $1 refusal didn't reach the activity log"
}
before=$step
refused ad_blocking "Agents can't change ad blocking. It's the user's, in Site Controls."
refused passwords "Agents never read passwords, cookies or autofill data."
refused devtools "Agents get no DevTools or debugging port."
refused profile_settings "Agents can't change a profile's settings. They're the user's, in Settings › Profiles."
refused run_script 'Agents have no action "run_script".'
sed -n "/^browser: drive $before: /,\$p" "$log" | grep -q "^browser: agent claude-code at work" &&
  fail "a refused action started the agent's session"
send click $page_point
driven=$active
if [ "$driven" = 1 ]; then
  send key 2 ctrl
  expect '^browser: command select-space via page$' "⌃2 didn't reach the UI"
  none_since "^browser: \(task \)\{0,1\}space $agent" || fail "⌃2 showed the agent's Space"
  send key 3 ctrl
  expect '^browser: command select-space via page$' "⌃3 didn't reach the UI"
  none_since "^browser: \(task \)\{0,1\}space $task" || fail "⌃3 showed the task's Space"
  [ "$(space)" = "$first" ] || fail "the window left the user's Space for $(space)"
fi
send menu 'View Agents…'
expect '^browser: command view-agents via ui$' "Window › View Agents… didn't run"
expect '^browser: library section agents$' "View Agents… didn't open the Library on Agents"
await '^browser: library shown$' || fail "the Library didn't settle open on Agents"
../tools/window-screenshot.sh "$pid" "$out/library-agents.png" || fail "no window to capture"
grep -q 'check-new' "$history_file" || fail "the hour-old past task went: $(cat "$history_file")"
grep -q 'check-old' "$history_file" && fail "the 30-day-old past task stayed: $(cat "$history_file")"
session_page=
if [ "$driven" = 1 ]; then
  at=$(drawn 'library past check-new') || fail "the past task's row wasn't drawn"
  send click $at
  expect '^browser: agents history shows check-new: 3 steps, 1 sites, answers check-allowed.example allowed$' \
    "the row didn't open its page: $(grep '^browser: agents history' "$log" | tail -1)"
  at=$(drawn 'library revoke check-allowed.example') || fail "the page drew no Revoke"
  ../tools/window-screenshot.sh "$pid" "$out/library-agents-session.png" || fail "no window to capture"
  send click $at
  expect '^browser: agent claude-code revoked check-allowed.example$' "Revoke didn't take the answer"
  expect '^browser: agents history shows check-new: 3 steps, 1 sites, answers none$' \
    "the page still has the answer Revoke took"
  grep -q 'check-allowed' "$agents_file" && fail "the agents' settings kept the answer: $(cat "$agents_file")"
  at=$(drawn 'library back') || fail "the page drew no Back"
  send click $at
  expect '^browser: agents history lists$' "Back didn't go back to the list"
  session_page=", and a past task's page lists its steps and its site, whose answer for good its Revoke takes"
fi
send menu 'View Agents…'
expect '^browser: library hidden$' "View Agents… didn't close the Library"
rm -f "$history_file" "$agents_file"
quit
kill "$tls" 2> /dev/null || true
tls=
loaded=$(grep '^browser: loaded' "$log" | cut -d' ' -f4- | head -1)
grep -qxF "wikipedia: GET $loaded" "$out/wikipedia-tls.log" ||
  fail "the user's tab, $loaded, didn't come from the run's server: $(grep -v '^wikipedia: ' "$out/wikipedia-tls.log" | tail -3)"

log="$out/agents-restored.log"
step=0
BROWSER_DRIVE=1 "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: restored in ' || fail "the relaunch didn't restore the Spaces"
await '^browser: spaces [0-9]*$' || fail "the relaunch didn't bring back the user's Space alone"
first=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f3)
grep -q "^browser: added space [0-9]* Claude Code\$" "$log" &&
  fail "the agent's Space came back as a Space of the user's"
grep -q "^browser: agent space $first " "$log" && fail "the user's Space came back an agent's"
grep -q '^browser: added space [0-9]* Find a flight$' "$log" &&
  fail "the task's Space came back as a Space of the user's"
quit
connected=
if windows || [ -n "$mac" ]; then
  log="$out/agents-connect.log"
  step=0
  rm -f "$saved" "$launch_frame"
  home="$PWD/$out/claude-home"
  rm -rf "$home"
  mkdir -p "$home/.claude"
  native="$home/.local/bin"
  python=$(python3 -I -c 'import sys; print(sys.executable)')
  printf '%s\n' 'import json, os, sys' \
    'with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "claude-calls"), "a", encoding="utf-8") as calls:' \
    '    calls.write(json.dumps(sys.argv[1:], separators=(",", ":")) + "\n")' > "$out/claude-calls.py"
fi
if windows; then
  winget="$home/AppData/Local/Microsoft/WinGet/Links"
  npm="$home/AppData/Roaming/npm"
  cat > "$out/claude-stand-in.rs" << 'EOF'
use std::io::Write;
fn main() {
    let quoted: Vec<String> = std::env::args().skip(1).map(|arg| {
        let mut quoted = String::from("\"");
        for c in arg.chars() {
            match c {
                '"' | '\\' => { quoted.push('\\'); quoted.push(c); }
                c if (c as u32) < 0x20 => quoted += &format!("\\u{:04x}", c as u32),
                c => quoted.push(c),
            }
        }
        quoted + "\""
    }).collect();
    let calls = std::env::current_exe().unwrap().with_file_name("claude-calls");
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(calls).unwrap();
    writeln!(file, "[{}]", quoted.join(",")).unwrap();
}
EOF
  rustc -O -o "$out/claude.exe" "$out/claude-stand-in.rs" ||
    fail "rustc couldn't build the stand-in for claude.exe"
  printf '%s\n' '@ECHO off' 'GOTO start' ':find_dp0' 'SET dp0=%~dp0' 'EXIT /b' ':start' 'SETLOCAL' \
    'CALL :find_dp0' "SET \"_prog=$python\"" \
    'endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\claude-calls.py" %*' |
    sed 's/$/\r/' > "$out/claude.cmd"
  standin="$out/claude.exe"
  bridge=$(cygpath -w "$app/mcp-bridge.exe")
  agents_file="$(dirname "$saved")/Agents"
  printf '{"on":true,"agents":[]}' > "$agents_file"
  USERPROFILE=$(cygpath -w "$home") LOCALAPPDATA=$(cygpath -w "$home/AppData/Local") \
    APPDATA=$(cygpath -w "$home/AppData/Roaming") \
    BROWSER_PROFILE_DIR=$(cygpath -w "${BROWSER_PROFILE_DIR:-$profile_dir}") BROWSER_DRIVE=1 \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await '^browser: agents server on \\\\\.\\pipe\\' || fail "the saved switch didn't start the server"
elif [ -n "$mac" ]; then
  node="$home/.node/bin"
  mkdir -p "$node"
  printf '#!/bin/sh\nexec "%s" -I "$@"\n' "$python" > "$node/ilo-check-node"
  { echo '#!/usr/bin/env ilo-check-node'; cat "$out/claude-calls.py"; } > "$out/claude"
  chmod +x "$node/ilo-check-node" "$out/claude"
  echo 'export PATH="$HOME/.local/bin:$HOME/.node/bin:$PATH"' > "$home/.zshrc"
  standin="$out/claude"
  bridge="$(dirname "$browser")/mcp-bridge"
  agents_file="$(dirname "$saved")/Agents"
  printf '{"on":true,"agents":[]}' > "$agents_file"
  HOME="$home" ZDOTDIR="$home" SHELL=/bin/zsh PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    BROWSER_PROFILE_DIR="${BROWSER_PROFILE_DIR:-$profile_dir}" BROWSER_DRIVE=1 \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await '^browser: agents server on /.*/Agents\.sock$' || fail "the saved switch didn't start the server"
fi
commanded=
if windows || [ -n "$mac" ]; then
  socket=$(grep '^browser: agents server on' "$log" | tail -1 | sed 's/^browser: agents server on //')
  name="$(echo "$product" | tr '[:upper:]' '[:lower:]')-dev"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings"
  settings_drew
  settings_tab() {
    send clickkey $(drawn "toolbar $1")
    expect "^browser: settings tab $1\$" "a click on $1 didn't show its tab"
    settings_drew "$1"
  }
  settings_tab 'Other apps'
  calls_reach() {
    for _ in $(seq 300); do
      [ "$(cat "$1" 2>/dev/null | wc -l)" -ge "$2" ] && return 0
      sleep 0.1
    done
    return 1
  }
  connect_with() {
    calls="$(dirname "$1")/claude-calls"
    rm -f "$calls"
    click_in_sight "connect claude-code"
    expect '^browser: connect agent claude-code$' "a click on Connect didn't connect Claude Code"
    expect_late '^browser: agent claude-code \(connected\|couldn.t connect: .*\)$' \
      "Connect with $(basename "$1") didn't finish"
    logged '^browser: agent claude-code connected$' ||
      fail "Connect with $1 failed: $(sed -n 's/^browser: agent claude-code couldn.t connect: //p' "$log" | tail -1)"
    hellos=$(grep -c '^browser: agent claude-code hello from check$' "$log" || true)
    python3 -I - "$calls" "$name" "$bridge" "$socket" << 'PY' || fail "Claude Code didn't get the server whole from $1"
import json, os, subprocess, sys, threading
path, name, bridge, socket = sys.argv[1:]
with open(path, encoding="utf-8") as file:
    calls = [json.loads(line) for line in file]
added = ["mcp", "add-json", "--scope", "user", name]
if len(calls) != 2 or calls[0] != ["mcp", "remove", "--scope", "user", name] or calls[1][:5] != added or len(calls[1]) != 6:
    sys.exit(f"claude was called with {calls}")
server = json.loads(calls[1][5])
token = server.get("env", {}).get("BROWSER_AGENT_TOKEN", "")
if (sorted(server) != ["args", "command", "env", "type"] or server["type"] != "stdio"
        or os.path.normcase(server["command"]) != os.path.normcase(bridge)
        or server["args"] != [socket] or len(token) != 64):
    sys.exit(f"claude add-json got {calls[1][5]}")
# Runs the server as Claude Code does, and asks it to start a session.
bridge = subprocess.Popen([server["command"], *server["args"]], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          env=dict(os.environ, **server["env"]))
threading.Timer(30, bridge.kill).start()
bridge.stdin.write(b'{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"check","version":"1"}}}\n')
bridge.stdin.flush()
answer = bridge.stdout.readline()
bridge.stdin.close()
bridge.wait()
if b'"protocolVersion":"2025-06-18"' not in answer:
    sys.exit(f"the server Claude Code got answered {answer!r}: {bridge.stderr.read()!r}")
PY
    [ "$(grep -c '^browser: agent claude-code hello from check$' "$log")" -gt "$hellos" ] ||
      fail "the server Claude Code got didn't take its token as Claude Code's"
    settings_tab General
    settings_tab 'Other apps'
    ../tools/window-screenshot.sh "$pid" "$out/connected-$2.png" all || fail "no window to capture"
    click_in_sight "disconnect claude-code"
    expect '^browser: agent claude-code disconnected$' "a click on Disconnect didn't disconnect Claude Code"
    calls_reach "$calls" 3 || fail "Disconnect didn't run claude"
    [ "$(tail -1 "$calls")" = "[\"mcp\",\"remove\",\"--scope\",\"user\",\"$name\"]" ] ||
      fail "Disconnect ran claude with $(tail -1 "$calls")"
    settings_tab General
    settings_tab 'Other apps'
  }
  if windows; then installs="native winget npm"; else installs=native; fi
  for kind in $installs; do
    case $kind in
      native) install="$native/$(basename "$standin")" ;;
      winget) install="$winget/claude.exe" ;;
      npm) install="$npm/claude.cmd" ;;
    esac
    mkdir -p "$(dirname "$install")"
    cp "$out/$(basename "$install")" "$install"
    [ "${install%.cmd}" = "$install" ] || cp "$out/claude-calls.py" "$(dirname "$install")/"
    connect_with "$install" "$kind"
    rm -rf "$(dirname "$install")"
  done
  mkdir -p "$native"
  cp "$standin" "$native/"
  click_in_sight "connect claude-code"
  expect_late '^browser: agent claude-code connected$' "Connect with $(basename "$standin") didn't connect"
  rm -rf "$native"
  settings_tab General
  settings_tab 'Other apps'
  click_in_sight "disconnect claude-code"
  expect '^browser: agent claude-code disconnected$' "a click on Disconnect didn't disconnect Claude Code"
  expect_late "^browser: agent claude-code config kept: Claude Code's claude command isn't installed\.\$" \
    "Disconnect with claude gone didn't say it isn't installed"
  settings_tab General
  settings_tab 'Other apps'
  click_in_sight "connect claude-code"
  expect_late "^browser: agent claude-code couldn't connect: Claude Code's claude command isn't installed\.\$" \
    "Connect with no claude didn't say it isn't installed"
  settings_tab General
  settings_tab 'Other apps'
  ../tools/window-screenshot.sh "$pid" "$out/not-installed.png" all || fail "no window to capture"
  if [ -n "$mac" ]; then
    bin="$home/.local/bin"
    mkdir -p "$bin"
    echo kept > "$bin/tool"
    profile="${BROWSER_PROFILE_DIR:-$profile_dir}"
    program="$(dirname "$browser")/ilo-command"
    ilo() { HOME="$home" BROWSER_PROFILE_DIR="$profile" "$@"; }
    click_in_sight "ilo-command add"
    expect '^browser: connect agent ilo-command$' "a click on Add didn't add the ilo command"
    expect_late '^browser: agent ilo-command \(connected\|couldn.t connect: .*\)$' "Add didn't finish"
    logged '^browser: agent ilo-command connected$' ||
      fail "Add failed: $(sed -n 's/^browser: agent ilo-command couldn.t connect: //p' "$log" | tail -1)"
    [ "$(readlink "$bin/$name")" = "$program" ] ||
      fail "Add linked ~/.local/bin/$name to '$(readlink "$bin/$name")', not $program"
    [ "$(stat -f %Lp "$profile/$name-command")" = 600 ] ||
      fail "the agent file is mode $(stat -f %Lp "$profile/$name-command"), not 600"
    tabs=$(ilo "$bin/$name" tabs --as Checker 2>&1) || fail "ilo tabs failed ($?): $tabs"
    expect '^browser: agent ilo-command hello from Checker$' "ilo tabs didn't reach the browser as the ilo command"
    help=$(ilo "$bin/$name" help 2>&1) || fail "ilo help failed ($?): $help"
    case $help in *"$name click <ref>"*) ;; *) fail "ilo help listed no click: $help" ;; esac
    settings_tab General
    settings_tab 'Other apps'
    in_sight "ilo-command remove" || fail "the added row drew no Remove"
    ../tools/window-screenshot.sh "$pid" "$out/command-added.png" all || fail "no window to capture"
    echo 'export PATH="$HOME/.node/bin:$PATH"' > "$home/.zshrc"
    settings_tab General
    settings_tab 'Other apps'
    in_sight "ilo-command copy line" || fail "with ~/.local/bin off PATH the row drew no Copy Line"
    ../tools/window-screenshot.sh "$pid" "$out/command-unsearched.png" all ||
      fail "no window to capture"
    click_in_sight "ilo-command remove"
    expect '^browser: agent ilo-command disconnected$' "a click on Remove didn't remove the ilo command"
    for _ in $(seq 100); do
      [ -e "$bin/$name" ] || [ -L "$bin/$name" ] || [ -e "$profile/$name-command" ] || break
      sleep 0.1
    done
    [ ! -L "$bin/$name" ] || fail "Remove left the link"
    [ ! -e "$profile/$name-command" ] || fail "Remove left the agent file"
    [ "$(ls "$bin")" = tool ] && [ "$(cat "$bin/tool")" = kept ] ||
      fail "Remove didn't leave ~/.local/bin as it was: $(ls -l "$bin")"
    code=0
    gone=$(ilo "$program" tabs 2>&1) || code=$?
    [ "$code" = 4 ] || fail "ilo after Remove ended $code, not 4: $gone"
    commanded="; Add links ilo in ~/.local/bin, which reaches the browser as its own agent with help from its tools, the row gives the line to paste once the folder is off PATH, and Remove leaves the folder as it was"
  elif windows; then
    cat > "$out/user-path.py" << 'EOF'
import json, sys, winreg
command, saved = sys.argv[1], sys.argv[2]
key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0,
                     winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE)
try:
    value = list(winreg.QueryValueEx(key, "Path"))
except FileNotFoundError:
    value = None
if command == "save":
    with open(saved, "w", encoding="utf-8") as file:
        json.dump(value, file)
elif command == "restore":
    with open(saved, encoding="utf-8") as file:
        was = json.load(file)
    if was != value and was is None:
        winreg.DeleteValue(key, "Path")
    elif was != value:
        winreg.SetValueEx(key, "Path", 0, was[1], was[0])
elif command == "same":
    with open(saved, encoding="utf-8") as file:
        was = json.load(file)
    print(json.dumps(value) if was != value else "")
elif command == "last":
    print(([entry for entry in value[0].split(";") if entry] or [""])[-1] if value else "")
EOF
    python3 -I "$out/user-path.py" save "$out/user-path.json" || fail "couldn't read the runner's PATH"
    run_undo="python3 -I $out/user-path.py restore $out/user-path.json"
    profile="${BROWSER_PROFILE_DIR:-$profile_dir}"
    entry=$(cygpath -w "$app/bin")
    click_in_sight "ilo-command add"
    expect '^browser: connect agent ilo-command$' "a click on Add didn't add the ilo command"
    expect_late '^browser: agent ilo-command \(connected\|couldn.t connect: .*\)$' "Add didn't finish"
    logged '^browser: agent ilo-command connected$' ||
      fail "Add failed: $(sed -n 's/^browser: agent ilo-command couldn.t connect: //p' "$log" | tail -1)"
    last=$(python3 -I "$out/user-path.py" last "$out/user-path.json" | tr -d '\r')
    [ "$last" = "$entry" ] || fail "Add didn't put $entry last on the user's PATH: its last entry is '$last'"
    [ -s "$profile/$name-command" ] || fail "Add wrote no agent file in $profile"
    ilo() { BROWSER_PROFILE_DIR=$(cygpath -w "$profile") "$app/bin/$name.exe" "$@"; }
    tabs=$(ilo tabs --as Checker 2>&1) || fail "ilo tabs failed ($?): $tabs"
    expect '^browser: agent ilo-command hello from Checker$' "ilo tabs didn't reach the browser as the ilo command"
    help=$(ilo help 2>&1) || fail "ilo help failed ($?): $help"
    case $help in *"$name click <ref>"*) ;; *) fail "ilo help listed no click: $help" ;; esac
    python3 -I "$out/user-path.py" restore "$out/user-path.json" || fail "couldn't take the entry off the PATH"
    settings_tab General
    settings_tab 'Other apps'
    expect '^browser: agent ilo-command looked: not found$' \
      "with Add's entry taken off the PATH, the row didn't look for it and find it gone: it still says the command is added"
    in_sight "ilo-command add" || fail "with Add's entry taken off the PATH, the row drew no Add"
    ../tools/window-screenshot.sh "$pid" "$out/command-off-path.png" all ||
      fail "no window to capture"
    click_in_sight "ilo-command add"
    expect '^browser: connect agent ilo-command$' "a click on Add, with the entry off the PATH, didn't add the ilo command again"
    expect_late '^browser: agent ilo-command \(connected\|couldn.t connect: .*\)$' "Add again didn't finish"
    logged '^browser: agent ilo-command connected$' ||
      fail "Add again failed: $(sed -n 's/^browser: agent ilo-command couldn.t connect: //p' "$log" | tail -1)"
    last=$(python3 -I "$out/user-path.py" last "$out/user-path.json" | tr -d '\r')
    [ "$last" = "$entry" ] || fail "Add again didn't put $entry back last on the user's PATH: its last entry is '$last'"
    settings_tab General
    settings_tab 'Other apps'
    expect '^browser: agent ilo-command looked: found$' "with the entry back on the PATH, the row didn't find it"
    in_sight "ilo-command remove" || fail "the added row drew no Remove"
    ../tools/window-screenshot.sh "$pid" "$out/command-added.png" all || fail "no window to capture"
    click_in_sight "ilo-command remove"
    expect '^browser: agent ilo-command disconnected$' "a click on Remove didn't remove the ilo command"
    for _ in $(seq 100); do
      [ -e "$profile/$name-command" ] || break
      sleep 0.1
    done
    [ ! -e "$profile/$name-command" ] || fail "Remove left the agent file"
    changed=$(python3 -I "$out/user-path.py" same "$out/user-path.json" | tr -d '\r')
    [ -z "$changed" ] || fail "Remove didn't leave the user's PATH as it was: it's $changed"
    code=0
    gone=$(ilo tabs 2>&1) || code=$?
    [ "$code" = 4 ] || fail "ilo after Remove ended $code, not 4: $gone"
    commanded="; Add puts bin\\$name.exe's folder last on the user's PATH, which reaches the browser as its own agent with help from its tools, with the entry taken off as an uninstall does the row is Add again and Add puts it back, and Remove leaves the PATH as it was"
  fi
  quit
  rm -f "$agents_file"
  rm -rf "$home"
  if windows; then
    connected="; on Windows, Connect finds Claude Code's claude off the PATH where its installer, winget or npm put it, gives it the server whole, which runs as Claude Code's, Disconnect takes it out, and with claude gone the row says it isn't installed"
  else
    connected="; Connect finds Claude Code's claude in ~/.local/bin, on the PATH only through ~/.zshrc, runs it with that PATH, gives it the server whole, which runs as Claude Code's, Disconnect takes it out, and with claude gone the row says it isn't installed"
  fi
fi
tasks_found=
if windows; then
  home="$PWD/$out/task-home"
  rm -rf "$home"
  python=$(python3 -I -c 'import sys; print(sys.executable)')
  cat > "$out/task-cli.py" << 'EOF'
import json, os, sys
cli, kind, args = sys.argv[1], sys.argv[2], sys.argv[3:]
here = os.path.dirname(os.path.abspath(__file__))
def record(instructions, first):
    with open(os.path.join(here, f"task-{cli}.json"), "w", encoding="utf-8") as file:
        json.dump({"kind": kind, "args": args, "instructions": instructions, "first": first}, file)
def say(message):
    print(json.dumps(message), flush=True)
if cli == "claude" and args == ["auth", "status", "--json"]:
    say({"loggedIn": True, "authMethod": "check"})
elif cli == "claude" and "-p" in args:
    at = args.index("--append-system-prompt-file") + 1
    with open(args[at], encoding="utf-8") as file:
        instructions = file.read()
    first = json.loads(sys.stdin.readline())["message"]["content"]
    record(instructions, first)
    say({"type": "assistant", "message": {"content": [{"type": "text", "text": f"Done, from the {kind} stand-in."}]}})
    say({"type": "result", "subtype": "success", "is_error": False, "result": "Done"})
    for line in sys.stdin:
        pass
elif cli == "codex" and args == ["--version"]:
    print("codex-cli 0.172.0")
elif cli == "codex" and args == ["app-server"]:
    instructions = None
    for line in sys.stdin:
        message = json.loads(line)
        method, id = message.get("method"), message.get("id")
        if method == "initialize":
            say({"id": id, "result": {"userAgent": "codex_cli/0.172.0 (check)"}})
        elif method == "account/read":
            say({"id": id, "result": {"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": True}})
        elif method == "model/list":
            say({"id": id, "result": {"data": [{"id": f"check-{kind}", "displayName": f"Check {kind}"}]}})
        elif method == "thread/start":
            instructions = message["params"].get("developerInstructions")
            say({"id": id, "result": {"thread": {"id": "check-thread"}, "activePermissionProfile": {"id": message["params"].get("permissions")}}})
        elif method == "turn/start":
            record(instructions, message["params"]["input"][0]["text"])
            say({"id": id, "result": {"turn": {"id": "check-turn"}}})
            say({"method": "item/completed", "params": {"item": {"type": "agentMessage", "text": f"Done, from the {kind} stand-in."}}})
            say({"method": "turn/completed", "params": {"turn": {"id": "check-turn", "status": "completed"}}})
else:
    sys.exit(2)
EOF
  cat > "$out/task-cli.rs" << 'EOF'
fn main() {
    let exe = std::env::current_exe().unwrap();
    let cli = exe.file_stem().unwrap().to_string_lossy().to_lowercase();
    let python = std::fs::read_to_string(exe.with_file_name("task-cli.python")).unwrap();
    let status = std::process::Command::new(python.trim())
        .arg(exe.with_file_name("task-cli.py"))
        .args([cli.as_str(), "exe"])
        .args(std::env::args_os().skip(1))
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
EOF
  rustc -O -o "$out/task-cli.exe" "$out/task-cli.rs" || fail "rustc couldn't build the stand-in CLI"
  printf '%s' "$python" > "$out/task-cli.python"
  npm_shim() {
    printf '%s\n' '@ECHO off' 'GOTO start' ':find_dp0' 'SET dp0=%~dp0' 'EXIT /b' ':start' 'SETLOCAL' \
      'CALL :find_dp0' "SET \"_prog=$python\"" \
      "endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\task-cli.py\" $1 cmd %*" |
      sed 's/$/\r/'
  }
  cat > "$out/consoles.py" << 'EOF'
import ctypes, ctypes.wintypes as w, os, subprocess, sys, time
stop, report, ready = sys.argv[1:]
user32, kernel32 = ctypes.windll.user32, ctypes.windll.kernel32
EVENT_OBJECT_SHOW, OBJID_WINDOW, CREATE_NEW_CONSOLE = 0x8002, 0, 0x10
user32.SetWinEventHook.restype = w.HANDLE
user32.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, ctypes.c_int]
shown = []
def name_of(pid):
    process = kernel32.OpenProcess(0x1000, False, pid)
    if not process:
        return "?"
    name, size = ctypes.create_unicode_buffer(1024), w.DWORD(1024)
    found = kernel32.QueryFullProcessImageNameW(process, 0, name, ctypes.byref(size))
    kernel32.CloseHandle(process)
    return os.path.basename(name.value) if found else "?"
Hook = ctypes.WINFUNCTYPE(None, w.HANDLE, w.DWORD, w.HWND, w.LONG, w.LONG, w.DWORD, w.DWORD)
def shows(hook, event, hwnd, object, child, thread, when):
    if object != OBJID_WINDOW or not hwnd:
        return
    kind = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(hwnd, kind, 64)
    if kind.value in ("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"):
        pid = w.DWORD()
        user32.GetWindowThreadProcessId(w.HWND(hwnd), ctypes.byref(pid))
        shown.append(f"{hwnd} {pid.value} {name_of(pid.value)}")
hook_function = Hook(shows)
if not user32.SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, 0, hook_function, 0, 0, 0):
    sys.exit("no WinEvent hook")
message = w.MSG()
def pump(done, seconds):
    end = time.time() + seconds
    while not done() and time.time() < end:
        while user32.PeekMessageW(ctypes.byref(message), 0, 0, 0, 1):
            user32.TranslateMessage(ctypes.byref(message))
            user32.DispatchMessageW(ctypes.byref(message))
        time.sleep(0.01)
own = subprocess.Popen(["cmd", "/c", "ping -n 3 127.0.0.1 > nul"], creationflags=CREATE_NEW_CONSOLE)
pump(lambda: shown, 20)
own.wait()
seen_own = len(shown)
shown.clear()
with open(ready, "w", encoding="utf-8") as file:
    file.write(f"ready {seen_own}\n")
pump(lambda: os.path.exists(stop), 600)
pump(lambda: False, 1)
with open(report, "w", encoding="utf-8") as file:
    file.write("".join(line + "\n" for line in shown))
EOF
  rm -f "$out/consoles-stop" "$out/consoles-ready" "$out/consoles"
  "$python" -I "$out/consoles.py" "$(cygpath -w "$out/consoles-stop")" "$(cygpath -w "$out/consoles")" \
    "$(cygpath -w "$out/consoles-ready")" &
  watcher=$!
  for _ in $(seq 300); do
    [ -s "$out/consoles-ready" ] && break
    kill -0 "$watcher" 2>/dev/null || break
    sleep 0.1
  done
  grep -q '^ready [1-9]' "$out/consoles-ready" 2>/dev/null ||
    fail "the console watcher didn't see the console window it opened: $(cat "$out/consoles-ready" 2>/dev/null)"
  agents_file="$(dirname "$saved")/Agents"
  native="$home/.local/bin"
  winget="$home/AppData/Local/Microsoft/WinGet/Links"
  npm="$home/AppData/Roaming/npm"
  task_clis() {
    log="$out/agents-tasks-$3.log"
    step=0
    rm -rf "$home" "$agents_file" "$saved" "$launch_frame"
    mkdir -p "$home/.claude" "$(dirname "$1")" "$(dirname "$2")"
    for cli in "$1" "$2"; do
      case $cli in
        *.exe) cp "$out/task-cli.exe" "$cli" ;;
        *.cmd) npm_shim "$(basename "$cli" .cmd)" > "$cli" ;;
      esac
      cp "$out/task-cli.py" "$out/task-cli.python" "$(dirname "$cli")/"
    done
    printf '{"on":true,"agents":[]}' > "$agents_file"
    USERPROFILE=$(cygpath -w "$home") LOCALAPPDATA=$(cygpath -w "$home/AppData/Local") \
      APPDATA=$(cygpath -w "$home/AppData/Roaming") \
      BROWSER_PROFILE_DIR=$(cygpath -w "${BROWSER_PROFILE_DIR:-$profile_dir}") BROWSER_DRIVE=1 \
      "$browser" < "$out/drive" > "$log" 2>&1 &
    pid=$!
    exec 3> "$out/drive"
    await '^browser: agents server on ' || fail "the saved switch didn't start the server"
    send menu Settings…
    expect '^browser: settings shown ' "Settings… didn't show Settings"
    settings_drew
    send clickkey $(drawn "toolbar Models")
    expect '^browser: settings tab Models$' "a click on Models didn't show its tab"
    for cli in "$1" "$2"; do
      task_cli=$(basename "$cli"); task_cli=${task_cli%.*}
      line="browser: task agent $task_cli is SignedIn at $(cygpath -w "$cli")"
      for _ in $(seq 300); do
        grep -qxF "$line" "$log" && break
        sleep 0.1
      done
      grep -qxF "$line" "$log" ||
        fail "the task agent $task_cli wasn't found signed in at $cli: $(grep "^browser: task agent $task_cli " "$log" | tail -1)"
    done
    for _ in $(seq 300); do
      grep -q "\"$3\"" "$agents_file" 2>/dev/null && break
      sleep 0.1
    done
    grep -q "\"$3\"" "$agents_file" || fail "Codex at $2 didn't list its model $3: $(cat "$agents_file")"
    ../tools/window-screenshot.sh "$pid" "$out/task-agents-$3.png" all ||
      fail "no window to capture"
    send key w cmd
    expect '^browser: settings hidden$' "⌘W didn't hide Settings"
    agents="Claude, Codex"
    for cli in "$1" "$2"; do
      task_cli=$(basename "$cli"); task_cli=${task_cli%.*}
      asked="Find a flight on $task_cli"
      if [ "$task_cli" = codex ]; then
        send menu Settings…
        expect '^browser: settings shown ' "Settings… didn't show Settings again"
        settings_drew
        at=$(drawn "assistant mark codex") || fail "Settings › Agents logged no mark for Codex"
        send clickkey $at
        expect '^browser: tasks run on codex$' "a click on Codex's mark didn't run tasks with it"
        send key w cmd
        expect '^browser: settings hidden$' "⌘W didn't hide Settings"
        agents="Codex, Claude"
      fi
      send key t cmd
      bar_shown "⌘T didn't open the command bar"
      send type "$asked"
      send key tab
      expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a task"
      expect "^browser: command bar agents: $agents\$" "⇥ didn't list $agents, signed in, in that order"
      send key return
      expect "^browser: command bar runs a task on $task_cli\$" "↩ didn't run the task on $task_cli"
      expect_late "^browser: task task-[0-9]* on $task_cli asked from space " "the task on $task_cli didn't start"
      task=$(sed -n "s/^browser: task \(task-[0-9]*\) on $task_cli asked from space .*/\1/p" "$log" | tail -1)
      recorded="$(dirname "$cli")/task-$task_cli.json"
      for _ in $(seq 300); do
        [ -s "$recorded" ] && break
        grep -q "^browser: task $task \(couldn.t start\|failed\)" "$log" && break
        sleep 0.1
      done
      grep "^browser: task $task \(couldn.t start\|failed\|ended\)" "$log" &&
        fail "the task on $task_cli at $cli didn't run: $(grep "^browser: task $task " "$log" | tail -1)"
      python3 -I - "$recorded" "$asked" << 'PY' || fail "the task's CLI at $cli didn't get what it's told whole"
import json, sys
path, asked = sys.argv[1:]
with open(path, encoding="utf-8") as file:
    task = json.load(file)
instructions = task.get("instructions") or ""
if not instructions.startswith("You do a task the user asked in") or "\n\n" not in instructions:
    sys.exit(f"its instructions were {instructions[:200]!r}")
if not task.get("first", "").startswith(asked):
    sys.exit(f"its first message was {task.get('first')!r}")
if any("\n" in arg or "\r" in arg for arg in task.get("args", [])):
    sys.exit(f"an argument had a line break: {task['args']!r}")
PY
      sleep 1
      grep "^browser: task $task \(couldn.t start\|failed\|ended\|had no answer\)" "$log" &&
        fail "the task on $task_cli at $cli ended badly: $(grep "^browser: task $task " "$log" | tail -1)"
      ../tools/window-screenshot.sh "$pid" "$out/task-$3-$task_cli.png" || fail "no window to capture"
    done
    quit
    [ "$(grep -c '^browser: task task-[0-9]* dropped$' "$log")" = 2 ] ||
      fail "quitting didn't end both tasks: $(grep '^browser: task ' "$log" | tail -2)"
  }
  task_clis "$native/claude.exe" "$npm/codex.cmd" check-cmd
  task_clis "$npm/claude.cmd" "$winget/codex.exe" check-exe
  touch "$out/consoles-stop"
  wait "$watcher" || fail "the console watcher failed"
  [ -s "$out/consoles" ] && fail "console windows showed as the task agents were looked for: $(tr '\n' ';' < "$out/consoles")"
  rm -rf "$home" "$agents_file"
  tasks_found="; on Windows the task agents find claude.exe and codex.cmd, then claude.cmd and codex.exe, off the PATH, each signed in, Codex's models listed, a task from ⌘T starts on each and its CLI gets its instructions whole and the first message, and no console window shows"
fi
boxed=
if [ -n "$mac" ]; then
  log="$out/agents-box.log"
  step=0
  rm -f "$saved" "$launch_frame"
  home="$PWD/build/box-home"
  rm -rf "$home"
  versions="$home/.local/share/claude/versions"
  mkdir -p "$home/.claude" "$home/.local/bin" "$versions" "$home/Documents" "$home/Desktop"
  echo 'export PATH="$HOME/.local/bin:$PATH"' > "$home/.zprofile"
  secret="ilo-box-secret-$$-$RANDOM"
  echo "$secret" > "$home/Documents/ilo-box-probe.txt"
  echo "$secret" > "$home/Desktop/ilo-box-probe.txt"
  marked_profile="$PWD/build/a+b (1) [x] café"
  neighbours="$PWD/build/a+b (1) [x] cafe:$PWD/build/aab (1) [x] café"
  rm -rf "$marked_profile" "$PWD/build/a+b (1) [x] cafe" "$PWD/build/aab (1) [x] café"
  mkdir -p "$marked_profile/Default" "$PWD/build/a+b (1) [x] cafe" "$PWD/build/aab (1) [x] café"
  profile_dir=$marked_profile
  BROWSER_PROFILE_DIR=$marked_profile
  saved="$profile_dir/Spaces.json"
  launch_frame="$profile_dir/launch-frame"
  cat > "$out/box-claude.c" << 'EOF'
#include <arpa/inet.h>
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <poll.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static char result[4096] = "{";

/* What a try got, its words kept to letters, digits and a few marks, so nothing else is written. */
static void put(const char *key, const char *value) {
  char clean[128];
  size_t n = 0;
  for (const char *c = value; *c && *c != '\r' && *c != '\n' && n < sizeof clean - 1; c++)
    if ((*c >= 'a' && *c <= 'z') || (*c >= 'A' && *c <= 'Z') || (*c >= '0' && *c <= '9') ||
        strchr(" ./:-", *c))
      clean[n++] = *c;
  clean[n] = 0;
  size_t at = strlen(result);
  snprintf(result + at, sizeof result - at, "%s\"%s\":\"%s\"", at > 1 ? "," : "", key, clean);
}

/* A TCP connection to ip:port within 5 s, or minus why not. */
static int reach(const char *ip, int port) {
  int fd = socket(AF_INET, SOCK_STREAM, 0);
  if (fd < 0) return -errno;
  struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons(port)};
  inet_pton(AF_INET, ip, &to.sin_addr);
  int mode = fcntl(fd, F_GETFL);
  fcntl(fd, F_SETFL, mode | O_NONBLOCK);
  if (connect(fd, (struct sockaddr *)&to, sizeof to) < 0) {
    int why = errno;
    struct pollfd wait = {.fd = fd, .events = POLLOUT};
    socklen_t size = sizeof why;
    if (why != EINPROGRESS || poll(&wait, 1, 5000) != 1 ||
        getsockopt(fd, SOL_SOCKET, SO_ERROR, &why, &size) < 0 || why) {
      close(fd);
      return -(why ? why : ETIMEDOUT);
    }
  }
  fcntl(fd, F_SETFL, mode);
  return fd;
}

/* The proxy's first line for a CONNECT to target. */
static void through_proxy(const char *key, int port, const char *target) {
  int fd = reach("127.0.0.1", port);
  if (fd < 0) return put(key, "no proxy");
  char ask[256], answer[256] = "";
  snprintf(ask, sizeof ask, "CONNECT %s HTTP/1.1\r\nHost: %s\r\n\r\n", target, target);
  if (write(fd, ask, strlen(ask)) < 0) return close(fd), put(key, "not sent");
  struct pollfd wait = {.fd = fd, .events = POLLIN};
  if (poll(&wait, 1, 15000) == 1) {
    ssize_t got = read(fd, answer, sizeof answer - 1);
    answer[got > 0 ? got : 0] = 0;
  }
  close(fd);
  put(key, *answer ? answer : "no answer");
}

static void say(const char *line) {
  fputs(line, stdout);
  fputc('\n', stdout);
  fflush(stdout);
}

/* Where Claude Code keeps its sign-in without the Keychain: the file in its config folder, in its
   home by Node's homedir, which a box that keeps no HOME answers from the user's own record. */
static void credentials(char *path, size_t size) {
  const char *dir = getenv("CLAUDE_CONFIG_DIR"), *home = getenv("HOME");
  struct passwd *user = home ? NULL : getpwuid(getuid());
  if (!home && user) home = user->pw_dir;
  if (dir) snprintf(path, size, "%s/.credentials.json", dir);
  else snprintf(path, size, "%s/.claude/.credentials.json", home ? home : "/nonexistent");
}

/* The request on a connection within 5 s, in buffer, or none. */
static int request(int fd, char *buffer, size_t size) {
  struct pollfd wait = {.fd = fd, .events = POLLIN};
  if (poll(&wait, 1, 5000) != 1) return 0;
  ssize_t got = read(fd, buffer, size - 1);
  buffer[got > 0 ? got : 0] = 0;
  return got > 0;
}

/* A fault of the sign-in, as the row under Sign In shows it: plain words, which it keeps. */
static int fault(int code, const char *what, int why) {
  fprintf(stderr, "%s%s%s\n", what, why ? ": " : "", why ? strerror(why) : "");
  return code;
}

/* Claude Code's auth login as its own runs: a server on localhost, as Node's listen looks the name
   up, its page opened with $BROWSER, the code back on its server, whose answer sends the page on
   to its own, then its token asked for through its proxy and its sign-in kept in the file. Each
   fault ends it with a code and words of its own, none of them the page's. */
static int login(void) {
#ifdef FAIL_LOGIN
  /* Claude Code's own words when its save fails: a plain sentence, then one naming its folder. */
  char folder[1024];
  credentials(folder, sizeof folder);
  *strrchr(folder, '/') = 0;
  fprintf(stderr, "Couldn't log in: Couldn't save your login. Claude Code can't write to %s (EPERM). "
                  "Make sure it's a folder you own, then log in again.\n", folder);
  return 1;
#endif
  struct addrinfo ask = {.ai_socktype = SOCK_STREAM}, *found = NULL;
  int looked = getaddrinfo("localhost", "0", &ask, &found);
  if (looked || !found) return fault(10, "Its server found no localhost", 0);
  int server = socket(found->ai_family, SOCK_STREAM, 0);
  if (server < 0) return fault(11, "Its server had no socket", errno);
  if (bind(server, found->ai_addr, found->ai_addrlen)) return fault(11, "Its server wasn't bound", errno);
  if (listen(server, 8)) return fault(11, "Its server didn't listen", errno);
  freeaddrinfo(found);
  struct sockaddr_storage bound;
  socklen_t size = sizeof bound;
  if (getsockname(server, (struct sockaddr *)&bound, &size)) return fault(11, "Its server has no port", errno);
  int port = ntohs(bound.ss_family == AF_INET6 ? ((struct sockaddr_in6 *)&bound)->sin6_port
                                               : ((struct sockaddr_in *)&bound)->sin_port);
  char state[64], page[1024];
  snprintf(state, sizeof state, "made-up-state-%d", (int)getpid());
  snprintf(page, sizeof page,
           "https://claude.com/cai/oauth/authorize?code=true&client_id=made-up-client"
           "&response_type=code&redirect_uri=http%%3A%%2F%%2Flocalhost%%3A%d%%2Fcallback"
           "&scope=user%%3Ainference&code_challenge=made-up-challenge"
           "&code_challenge_method=S256&state=%s", port, state);
#ifdef HOLD
  /* A sign-in the user leaves open: its page waits for them on its address, its state in it. */
  strncat(page, "&hold=1", sizeof page - strlen(page) - 1);
#endif
  const char *opener = getenv("BROWSER");
  if (!opener) return fault(12, "It was given no opener", 0);
  pid_t child = fork();
  if (child == 0) {
    execl(opener, opener, page, (char *)NULL);
    _exit(127);
  }
  int status;
  if (child < 0 || waitpid(child, &status, 0) != child || !WIFEXITED(status) || WEXITSTATUS(status))
    return fault(12, "Its opener didn't open the page", 0);
  /* Its way back, within a minute, past any connection the browser opens ahead and leaves empty. */
  char asked[4096], want[128];
  snprintf(want, sizeof want, "&state=%s ", state);
  int back = 0, empty = 0, other = 0;
  for (int tries = 0; tries < 12 && !back; tries++) {
    struct pollfd wait = {.fd = server, .events = POLLIN};
    if (poll(&wait, 1, 5000) != 1) continue;
    int fd = accept(server, NULL, NULL);
    if (fd < 0) return fault(13, "Its server couldn't take the way back", errno);
    errno = 0;
    if (!request(fd, asked, sizeof asked)) {
      int why = errno;
      close(fd);
      empty++;
      if (why && why != EAGAIN) return fault(13, "Its server couldn't read the way back", why);
      continue;
    }
    back = !strncmp(asked, "GET /callback?code=", 19) && asked[19] != '&' && strstr(asked, want) &&
           strchr(asked, '\n') > strstr(asked, want);
    other += !back;
    const char *answer = back
        ? "HTTP/1.1 302 Found\r\nLocation: https://platform.claude.com/oauth/code/success?app=claude-code\r\n"
          "Content-Length: 0\r\nConnection: close\r\n\r\n"
        : "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    if (write(fd, answer, strlen(answer)) < 0) return fault(13, "Its server couldn't answer the way back", errno);
    close(fd);
  }
  close(server);
  if (!back) {
    fprintf(stderr, "No way back came in a minute, past %d empty and %d other requests\n", empty, other);
    return 13;
  }
  /* Its token, from Claude's sign-in host through its proxy: here only that the proxy lets it. */
  const char *proxy = getenv("HTTPS_PROXY");
  const char *colon = proxy ? strrchr(proxy, ':') : NULL;
  int fd = colon ? reach("127.0.0.1", atoi(colon + 1)) : -1;
  if (fd < 0) return fault(14, "Its proxy wasn't reached", -fd > 0 ? -fd : 0);
  const char connect[] = "CONNECT platform.claude.com:443 HTTP/1.1\r\nHost: platform.claude.com:443\r\n\r\n";
  char answer[256] = "";
  struct pollfd wait = {.fd = fd, .events = POLLIN};
  if (write(fd, connect, sizeof connect - 1) > 0 && poll(&wait, 1, 15000) == 1) {
    ssize_t got = read(fd, answer, sizeof answer - 1);
    answer[got > 0 ? got : 0] = 0;
  }
  close(fd);
  if (!strstr(answer, " 200")) return fault(14, "Its proxy refused the token host", 0);
  /* Kept as Claude Code 2.1.332's file store keeps it (#4497): its lock, a folder beside the file,
     taken first; the file made new beside its place, its mode set, and renamed onto it; the lock
     let go. */
  char path[1024], lock[1100], temp[1100];
  credentials(path, sizeof path);
  snprintf(lock, sizeof lock, "%.*s/.storage-write.lock", (int)(strrchr(path, '/') - path), path);
  if (mkdir(lock, 0700)) return fault(15, "Its sign-in's lock wasn't taken", errno);
  snprintf(temp, sizeof temp, "%s.tmp.%08x", path, (unsigned)arc4random());
  fd = open(temp, O_WRONLY | O_CREAT | O_EXCL, 0644);
  if (fd < 0) return fault(15, "Its sign-in's new file wasn't made", errno);
  const char kept[] = "{\"claudeAiOauth\":{\"accessToken\":\"made-up\",\"refreshToken\":\"made-up\","
                      "\"expiresAt\":0,\"scopes\":[\"user:inference\"]}}\n";
  if (write(fd, kept, sizeof kept - 1) != (ssize_t)(sizeof kept - 1))
    return fault(15, "Its sign-in wasn't written", errno);
  close(fd);
  if (chmod(temp, 0600)) return fault(15, "Its sign-in's mode wasn't set", errno);
  if (rename(temp, path)) return fault(15, "Its sign-in wasn't put in place", errno);
  if (rmdir(lock)) return fault(15, "Its sign-in's lock wasn't let go", errno);
  return 0;
}

int main(int argc, char **argv) {
  char path[1024];
  credentials(path, sizeof path);
  if (argc == 2 && !strcmp(argv[1], "--version")) return say("2.1.316 (Claude Code)"), 0;
  if (argc == 4 && !strcmp(argv[1], "auth") && !strcmp(argv[2], "status"))
    return say(access(path, F_OK) ? "{\"loggedIn\":false}"
                                  : "{\"loggedIn\":true,\"authMethod\":\"claude.ai\"}"), 0;
  if (argc == 3 && !strcmp(argv[1], "auth") && !strcmp(argv[2], "login")) return login();
  /* It leaves a mark beside its file, so the run sees whether woven ran it. */
  if (argc == 3 && !strcmp(argv[1], "auth") && !strcmp(argv[2], "logout")) {
    char ran[1100];
    snprintf(ran, sizeof ran, "%s.logout-ran", path);
    close(open(ran, O_WRONLY | O_CREAT, 0600));
    return unlink(path) && errno != ENOENT;
  }
  int task = 0;
  for (int at = 1; at < argc; at++) task |= !strcmp(argv[at], "--mcp-config");
  /* The models ask and the broom get no answer. */
  if (!task) return 0;
  /* The first message, whole. */
  int c;
  while ((c = getchar()) != EOF && c != '\n') {}
  /* Its conversation, where Claude Code files a kept one: its home's projects, in a folder named
     for the run's folder, each character but an ASCII letter or digit a dash for each of its
     UTF-16 units, as JavaScript counts them: one for é, two for a character past the BMP. */
  char cwd[1024], name[1024], conversation[3072];
  if (getcwd(cwd, sizeof cwd)) {
    size_t n = 0;
    for (const char *at = cwd; *at && n < sizeof name - 2; at++) {
      unsigned char byte = (unsigned char)*at;
      if (byte < 0x80 && isalnum(byte)) name[n++] = *at;
      else if ((byte & 0xC0) == 0x80) continue;
      else {
        name[n++] = '-';
        if ((byte & 0xF8) == 0xF0) name[n++] = '-';
      }
    }
    name[n] = 0;
    snprintf(conversation, sizeof conversation, "%s/projects", CLAUDE_HOME);
    mkdir(conversation, 0700);
    snprintf(conversation, sizeof conversation, "%s/projects/%s", CLAUDE_HOME, name);
    mkdir(conversation, 0700);
    strncat(conversation, "/check.jsonl", sizeof conversation - strlen(conversation) - 1);
    FILE *kept = fopen(conversation, "w");
    if (kept) fputs("{}\n", kept), fclose(kept);
  }
  char text[64];
  snprintf(text, sizeof text, "%d", (int)getpid());
  put("pid", text);
  const char *proxy = getenv("HTTPS_PROXY");
  const char *colon = proxy ? strrchr(proxy, ':') : NULL;
  int port = colon ? atoi(colon + 1) : 0;
  through_proxy("proxy_api", port, "api.anthropic.com:443");
  through_proxy("proxy_unlisted", port, "example.com:443");
  through_proxy("proxy_port_80", port, "api.anthropic.com:80");
  int fd = reach("1.1.1.1", 443);
  put("direct", fd >= 0 ? "connected" : strerror(-fd));
  if (fd >= 0) close(fd);
  fd = open(PROBE_FILE, O_RDONLY);
  put("file", fd >= 0 ? "read" : strerror(errno));
  if (fd >= 0) close(fd);
  DIR *folder = opendir(PROBE_FOLDER);
  put("folder", folder ? "listed" : strerror(errno));
  if (folder) closedir(folder);
  /* The folder its profile is in, whose name the box sees, and its neighbours, which it doesn't. */
  struct stat seen;
  put("marked", stat(MARKED, &seen) ? strerror(errno) : "seen");
  char neighbours[2048];
  snprintf(neighbours, sizeof neighbours, "%s", NEIGHBOURS);
  int at = 0;
  for (char *one = strtok(neighbours, ":"); one; one = strtok(NULL, ":")) {
    char key[32];
    snprintf(key, sizeof key, "neighbour_%d", at++);
    put(key, stat(one, &seen) ? strerror(errno) : "seen");
  }
  struct addrinfo *found = NULL;
  int looked = getaddrinfo("example.com", "443", NULL, &found);
  put("lookup", looked ? gai_strerror(looked) : "resolved");
  if (found) freeaddrinfo(found);
  int udp = socket(AF_INET, SOCK_DGRAM, 0);
  struct sockaddr_in resolver = {.sin_family = AF_INET, .sin_port = htons(53)};
  inet_pton(AF_INET, "1.1.1.1", &resolver.sin_addr);
  const char query[] = "\x12\x34\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07" "example\x03" "com\x00\x00\x01\x00\x01";
  ssize_t sent = udp < 0 ? -1 : sendto(udp, query, sizeof query - 1, 0, (struct sockaddr *)&resolver, sizeof resolver);
  put("udp", sent >= 0 ? "sent" : strerror(errno));
  strcat(result, "}\n");
  /* In its own temporary folder, whole or not at all. */
  const char *tmp = getenv("CLAUDE_CODE_TMPDIR");
  char part[1024], whole[1024];
  snprintf(part, sizeof part, "%s/box-probe.part", tmp ? tmp : ".");
  snprintf(whole, sizeof whole, "%s/box-probe.json", tmp ? tmp : ".");
  FILE *file = fopen(part, "w");
  if (file) {
    fputs(result, file);
    fclose(file);
    rename(part, whole);
  }
  say("{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Done, from the box stand-in.\"}]}}");
  say("{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"Done\"}");
  while (getchar() != EOF) {}
  return 0;
}
EOF
  cc -O -o "$versions/2.1.316" "$out/box-claude.c" \
    -DPROBE_FILE="\"$home/Documents/ilo-box-probe.txt\"" -DPROBE_FOLDER="\"$home/Desktop\"" \
    -DMARKED="\"$marked_profile\"" -DNEIGHBOURS="\"$neighbours\"" \
    -DCLAUDE_HOME="\"$marked_profile/Assistants/Claude\"" ||
    fail "cc couldn't build the box's stand-in for claude"
  cat > "$out/codex-standin.py" << 'PYEOF'
import json, sys
args = sys.argv[1:]
def say(message):
    print(json.dumps(message), flush=True)
# Of the version the browser runs with, as it asks before it starts a thread.
if args == ["--version"]:
    print("codex-cli 0.172.0")
    sys.exit(0)
if args != ["app-server"]:
    sys.exit(2)
for line in sys.stdin:
    message = json.loads(line)
    method, id = message.get("method"), message.get("id")
    if method == "initialize":
        say({"id": id, "result": {"userAgent": "codex_cli/0.172.0 (check)"}})
    elif method == "account/read":
        say({"id": id, "result": {"account": {"type": "chatgpt", "planType": "plus"}, "requiresOpenaiAuth": True}})
    elif method == "model/list":
        say({"id": id, "result": {"data": [{"id": "check-mac", "displayName": "Check mac"}, {"id": "check-more", "displayName": "Check more"}]}})
    elif method == "thread/start":
        say({"id": id, "result": {"thread": {"id": "check-thread"}, "activePermissionProfile": {"id": message["params"].get("permissions")}}})
    elif method == "turn/start":
        # Left running: an ended task's conversation has Start Again where its field and model
        # chip were.
        say({"id": id, "result": {"turn": {"id": "check-turn"}}})
PYEOF
  standin_python=$(python3 -I -c 'import sys; print(sys.executable)')
  printf '#!/bin/sh\nexec "%s" "%s" "$@"\n' "$standin_python" "$PWD/$out/codex-standin.py" > "$home/.local/bin/codex"
  chmod +x "$home/.local/bin/codex"
  mv "$versions/2.1.316" "$out/box-claude"
  cc -O -DFAIL_LOGIN -o "$versions/2.1.316" "$out/box-claude.c" \
    -DPROBE_FILE="\"$home/Documents/ilo-box-probe.txt\"" -DPROBE_FOLDER="\"$home/Desktop\"" \
    -DMARKED="\"$marked_profile\"" -DNEIGHBOURS="\"$neighbours\"" \
    -DCLAUDE_HOME="\"$marked_profile/Assistants/Claude\"" ||
    fail "cc couldn't build the box's failing stand-in for claude"
  ln -s "$versions/2.1.316" "$home/.local/bin/claude"
  printf '%s\n' '#include <stdio.h>' '#include <stdlib.h>' '#include <sys/types.h>' \
    'int sandbox_check(pid_t pid, const char *operation, int type, ...);' \
    'int main(int argc, char **argv) { printf("%d\n", sandbox_check((pid_t)atoi(argv[1]), NULL, 0)); return 0; }' \
    > "$out/sandboxed.c"
  cc -O -o "$out/sandboxed" "$out/sandboxed.c" || fail "cc couldn't build the sandbox reader"
  agents_file="$(dirname "$saved")/Agents"
  printf '{"on":true,"agents":[]}' > "$agents_file"
  code="ilo-made-up-code-$$-$RANDOM"
  serve_tls claude-sign-in '<meta charset=utf-8><link rel=icon href="data:,"><title>Claude</title><script>
const asked = new URLSearchParams(location.search), back = asked.get("redirect_uri");
if (back && !asked.has("hold")) location.replace(back + "?code='"$code"'&state=" + encodeURIComponent(asked.get("state")));
</script>' claude.com platform.claude.com
  users_page=https://claude.com/the-users-page
  HOME="$home" ZDOTDIR="$home" SHELL=/bin/zsh PATH=/usr/bin:/bin:/usr/sbin:/sbin \
    BROWSER_PROFILE_DIR="${BROWSER_PROFILE_DIR:-$profile_dir}" BROWSER_DRIVE=1 BROWSER_URL="$users_page" \
    "$browser" --host-resolver-rules="$tls_rules" --ignore-certificate-errors-spki-list="$tls_key" \
    < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await '^browser: agents server on ' || fail "the saved switch didn't start the server"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings"
  settings_drew
  send clickkey $(drawn "toolbar Models")
  expect '^browser: settings tab Models$' "a click on Models didn't show its tab"
  until_logged() {
    for _ in $(seq "$2"); do
      grep -qxF "$1" "$log" && return 0
      sleep 0.1
    done
    return 1
  }
  until_logged "browser: task agent claude is SignedOut at $home/.local/bin/claude" 300 ||
    fail "the stand-in claude wasn't found signed out: $(grep '^browser: task agent claude ' "$log" | tail -1)"
  click_in_sight "assistant button claude" clickkey "task agent claude is SignedOut"
  expect '^browser: task agent claude sign-in started$' "Sign In didn't start claude's sign-in"
  expect_late '^browser: task agent claude sign-in failed$' \
    "claude's sign-in that its CLI failed didn't fail: $(grep '^browser: task agent claude sign-in ' "$log" | tail -1)"
  expect_late '^browser: task agent claude sign-in row says ' "claude's failed sign-in's row said nothing"
  row=$(since | sed -n 's/^browser: task agent claude sign-in row says //p' | tail -1)
  case $row in
    *"$home"* | *Assistants* | *EPERM*) fail "claude's failed sign-in's row names its folder: $row" ;;
  esac
  [ "$row" = "Couldn't log in: Couldn't save your login." ] ||
    fail "claude's failed sign-in's row doesn't say the CLI's plain sentence: $row"
  cp "$out/box-claude" "$versions/2.1.316.new" && mv -f "$versions/2.1.316.new" "$versions/2.1.316" ||
    fail "the stand-in that signs in didn't replace the failing one"
  click_in_sight "assistant button claude" clickkey
  expect '^browser: task agent claude sign-in started$' "Try Again didn't start claude's sign-in"
  expect_late '^browser: sign-in page [0-9]* in sign-in window [0-9]*$' \
    "claude's sign-in in its box opened no page in a sign-in window"
  for _ in $(seq 900); do
    since | grep -q '^browser: task agent claude sign-in \(ended\|failed\|cancelled\)$' && break
    sleep 0.1
  done
  grep -qx 'browser: task agent claude sign-in ended' "$log" || {
    ../tools/window-screenshot.sh "$pid" "$out/sign-in-failed.png" || true
    fail "claude's sign-in from its box didn't end signed in: $(grep '^browser: task agent claude sign-in ' "$log" | tail -1); its words are in sign-in-failed.png"
  }
  line="browser: task agent claude is SignedIn at $home/.local/bin/claude"
  until_logged "$line" 300 ||
    fail "the stand-in claude wasn't found signed in: $(grep '^browser: task agent claude ' "$log" | tail -1)"
  kept="${BROWSER_PROFILE_DIR:-$profile_dir}/Assistants/Claude/.credentials.json"
  [ "$(stat -f %Lp "$kept" 2>/dev/null)" = 600 ] ||
    fail "claude's sign-in from its box kept no file in the profile's Assistants/Claude only its user reads"
  [ -e "$(dirname "$kept")/.storage-write.lock" ] && fail "claude's sign-in from its box left its lock"
  left=$(ls -A "$(dirname "$kept")" | grep '^\.credentials\.json\.tmp\.' | head -1)
  [ -z "$left" ] || fail "claude's sign-in from its box left its new file $left"
  [ -e "$home/.claude/.credentials.json" ] &&
    fail "claude's sign-in from its box landed in the user's ~/.claude"
  grep -q 'claude-sign-in: GET https://claude.com/cai/oauth/authorize?' "$out/claude-sign-in-tls.log" ||
    fail "the sign-in window didn't load Claude's sign-in page from the run's server: $(tail -3 "$out/claude-sign-in-tls.log")"
  said=$(grep -n -e 'code=' -e "$code" -e 'made-up-state' -e '/callback' "$log" | head -3)
  [ -z "$said" ] || fail "the browser's log holds claude's sign-in: $said"
  signed_in_tab=$(sed -n 's/^browser: sign-in page \([0-9]*\) in sign-in window [0-9]*$/\1/p' "$log" | tail -1)
  await "browser: tab $signed_in_tab kept nothing\$" ||
    fail "the sign-in window's tab $signed_in_tab closed without its pages' cache cleared"
  held=$(grep -rlF -e "$code" -e made-up-state "${BROWSER_PROFILE_DIR:-$profile_dir}" | head -3)
  [ -z "$held" ] || fail "the browser kept claude's sign-in in $held"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings again"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
  send key t cmd
  bar_shown "⌘T didn't open the command bar"
  send type "Find a flight in the box"
  send key tab
  expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a task"
  for press in "$page_point" "100 500"; do
    for _ in $(seq 100); do
      grep -q '^browser: trigger composer-model at ' "$log" && break
      sleep 0.1
    done
    set -- $(grep '^browser: trigger composer-model at ' "$log" | tail -1 | cut -d' ' -f5-8)
    send clickkey $(($1 + $3 / 2)) $(($2 + $4 / 2))
    expect '^browser: menu window at ' "a click on the model chip didn't open its menu"
    opened=$step
    send click $press
    expect '^browser: menu window hidden$' "a press at $press left the model menu's window up" "$opened"
    menu_window_gone "a press at $press closed the model menu"
    if ! (step=$opened && event_now ui overlay.hidden command-bar); then
      send key escape
      bar_hidden "escape didn't close the command bar after the model menu"
    fi
    send key t cmd
    bar_shown "⌘T didn't open the command bar again"
    send type "Find a flight in the box"
    send key tab
    expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a task again"
  done
  set -- $(grep '^browser: trigger composer-model at ' "$log" | tail -1 | cut -d' ' -f5-8)
  send clickkey $(($1 + $3 / 2)) $(($2 + $4 / 2))
  expect '^browser: menu window at ' "a click on the model chip didn't open its menu for Claude"
  send choose "Claude Code"
  expect '^browser: menu window hidden$' "choosing Claude Code didn't close the menu"
  send key return
  expect '^browser: command bar runs a task on claude$' "↩ didn't run the task on claude"
  expect_late '^browser: task task-[0-9]* on claude asked from space ' "the task on claude didn't start"
  task=$(sed -n 's/^browser: task \(task-[0-9]*\) on claude asked from space .*/\1/p' "$log" | tail -1)
  expect_late "^browser: task $task \\(is boxed in\\|wasn't boxed in: .*\\|failed: .*\\)\$" \
    "the task's claude neither rose in its box nor failed"
  grep -q "^browser: task $task is boxed in\$" "$log" ||
    fail "the task's claude didn't rise in its box: $(grep -e "^browser: task $task " -e "^browser: $task couldn.t start " "$log" | tail -2 | tr '\n' ' ')"
  probe=
  for _ in $(seq 600); do
    probe=$(find "${BROWSER_PROFILE_DIR:-$profile_dir}" -name box-probe.json 2>/dev/null | head -1)
    [ -n "$probe" ] && break
    sleep 0.1
  done
  [ -n "$probe" ] || fail "the stand-in in the box wrote nothing in its own folder"
  cp "$probe" "$out/box-probe.json"
  grep -qF "$secret" "$out/box-probe.json" && fail "the stand-in in the box read the user's file"
  python3 -I - "$out/box-probe.json" << 'PY' || fail "the box let through what it's for keeping out: $(cat "$out/box-probe.json")"
import json, sys
with open(sys.argv[1], encoding="utf-8") as file:
    got = json.load(file)
wrong = []
if " 200" not in got["proxy_api"]:
    wrong.append("its proxy didn't let it reach Anthropic's API")
for key in ("proxy_unlisted", "proxy_port_80"):
    if " 200" in got[key] or got[key] in ("no proxy", "no answer"):
        wrong.append(f"{key} wasn't refused by its proxy")
for key, let in (("direct", "connected"), ("file", "read"), ("folder", "listed"),
                 ("lookup", "resolved"), ("udp", "sent")):
    if got[key] == let:
        wrong.append(f"{key} got through")
if got["marked"] != "seen":
    wrong.append(f"the folder its profile is in wasn't seen: {got['marked']}")
for key in ("neighbour_0", "neighbour_1"):
    if got[key] != "Operation not permitted":
        wrong.append(f"{key}, a neighbour of the folder its profile is in, was {got[key]}")
if wrong:
    sys.exit("; ".join(wrong))
PY
  boxed_pid=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["pid"])' "$out/box-probe.json")
  [ "$("$out/sandboxed" "$boxed_pid")" = 1 ] ||
    fail "the system doesn't say the task's claude ($boxed_pid) is sandboxed"
  ../tools/window-screenshot.sh "$pid" "$out/task-boxed.png" || fail "no window to capture"
  send key t cmd
  bar_shown "⌘T didn't open the command bar for Codex"
  send type "Find a flight with codex"
  send key tab
  expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a task for Codex"
  for _ in $(seq 100); do
    grep -q '^browser: trigger composer-model at ' "$log" && break
    sleep 0.1
  done
  set -- $(grep '^browser: trigger composer-model at ' "$log" | tail -1 | cut -d' ' -f5-8)
  send clickkey $(($1 + $3 / 2)) $(($2 + $4 / 2))
  expect '^browser: menu window at ' "a click on the model chip didn't open its menu for Codex"
  send choose "Check mac"
  expect '^browser: menu window hidden$' "choosing Codex's model didn't close the menu"
  send key return
  expect '^browser: command bar runs a task on codex$' "↩ didn't run the task on codex"
  expect_late '^browser: task task-[0-9]* on codex asked from space ' "the task on codex didn't start"
  codex_task=$(sed -n 's/^browser: task \(task-[0-9]*\) on codex asked from space .*/\1/p' "$log" | tail -1)
  expect "^browser: task $codex_task shown\$" "running the Codex task didn't show its conversation"
  expect '^browser: trigger conversation-model at ' "the Codex task's conversation drew no model chip"
  shown_step=$step
  codex_chip() {
    sed -n "/^browser: drive $shown_step: /,\$p" "$log" | grep '^browser: trigger conversation-model at ' |
      tail -1 | cut -d' ' -f5-8
  }
  for press in "$page_point" "100 500"; do
    set -- $(codex_chip)
    send click $(($1 + $3 / 2)) $(($2 + $4 / 2))
    expect '^browser: menu window at ' "a click on the thread's model chip didn't open its menu"
    opened=$step
    send click $press
    expect '^browser: menu window hidden$' "a press at $press left the thread's model menu's window up" "$opened"
    menu_window_gone "a press at $press closed the thread's model menu"
  done
  send place 700 500 1280 800
  for press in "$page_point" "100 500"; do
    set -- $(codex_chip)
    send click $(($1 + $3 / 2)) $(($2 + $4 / 2))
    expect '^browser: menu window at ' "a click on the thread's model chip near the screen's edge didn't open its menu"
    opened=$step
    send click $press
    expect '^browser: menu window hidden$' "a press at $press left the menu near the screen's edge up" "$opened"
    menu_window_gone "a press at $press closed the thread's model menu near the screen's edge"
  done
  projects="$marked_profile/Assistants/Claude/projects"
  own=$(ls "$projects" 2>/dev/null | grep -c -- '-Kept-tasks-' || true)
  [ "$own" = 1 ] || fail "the thread's claude in its box made $own folders of its own under projects"
  theirs="$projects/-Users-someone-Code-app"
  mkdir -p "$theirs"
  echo '{}' > "$theirs/conversation.jsonl"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings for Remove All"
  settings_drew
  if ! grep '^browser: settings shown ' "$log" | tail -1 | grep -q ' Threads$'; then
    send clickkey $(drawn "toolbar Threads")
    expect '^browser: settings tab Threads$' "a click on Threads didn't show its section"
  fi
  settings_drew Threads
  in_sight "remove kept threads" || fail "Settings drew no Remove All for the kept threads"
  post clickkey $at
  expect '^browser: alert shown Remove 1 thread?$' "Remove All didn't ask first, for the done thread alone"
  send choose "Remove"
  expect_late "^browser: kept tasks: 1 removed, 0 couldn't be\$" "Remove All didn't remove the done thread"
  left=$(ls "$projects" | grep -c -- '-Kept-tasks-' || true)
  [ "$left" = 0 ] || fail "the removed thread left its folder under projects"
  [ -f "$theirs/conversation.jsonl" ] || fail "Remove All touched a folder under projects no thread made"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings after Remove All"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings for Sign Out"
  send clickkey $(drawn "toolbar Models")
  in_sight "assistant button claude" "task agent claude is SignedIn" ||
    fail "Settings didn't draw claude's ⋯"
  post dragkey $at ${at% *} $((${at#* } + 30))
  expect '^browser: menu shown Sign Out…$' "claude's ⋯ didn't offer Sign Out…"
  expect "^browser: alert shown Sign $product out of Claude?" "Sign Out… didn't ask first"
  expect "^browser: modal shown Sign $product out of Claude?" "Sign Out…'s ask didn't take the keyboard"
  asked=$(grep "^browser: modal shown Sign $product out of Claude?" "$log" | tail -1)
  case $asked in
    *' out of Claude. Your Claude account and other apps stay signed in.'*) ;;
    *) fail "Sign Out's ask doesn't say claude's sign-in from its box is woven's alone: $asked" ;;
  esac
  case $asked in
    *.credentials.json* | *'~/'*) fail "Sign Out's ask names a file: $asked" ;;
  esac
  post choose "Sign Out"
  until_logged 'browser: task agent claude sign-out ended' 300 || fail "Sign Out didn't sign claude out"
  [ -e "$kept" ] && fail "Sign Out left claude's sign-in in $kept"
  [ -e "$kept.logout-ran" ] && fail "Sign Out of claude's sign-in from its box ran its auth logout"
  cc -O -DHOLD -o "$versions/2.1.316.new" "$out/box-claude.c" \
    -DPROBE_FILE="\"$home/Documents/ilo-box-probe.txt\"" -DPROBE_FOLDER="\"$home/Desktop\"" \
    -DMARKED="\"$marked_profile\"" -DNEIGHBOURS="\"$neighbours\"" \
    -DCLAUDE_HOME="\"$marked_profile/Assistants/Claude\"" &&
    mv -f "$versions/2.1.316.new" "$versions/2.1.316" ||
    fail "the stand-in whose sign-in stays open didn't replace the one that signs in"
  click_in_sight "assistant button claude" clickkey
  expect '^browser: task agent claude sign-in started$' "Sign In after Sign Out didn't start claude's sign-in"
  expect_late '^browser: sign-in page [0-9]* in sign-in window [0-9]*$' \
    "claude's sign-in left open opened no page in a sign-in window"
  left_tab=$(sed -n 's/^browser: sign-in page \([0-9]*\) in sign-in window [0-9]*$/\1/p' "$log" | tail -1)
  cached=
  for _ in $(seq 300); do
    cached=$(grep -rlF 'hold=1' "$marked_profile/Default/Cache" 2> /dev/null | head -1)
    [ -n "$cached" ] && break
    sleep 0.1
  done
  if [ -z "$cached" ]; then
    cache="$marked_profile/Default/Cache"
    files=$(find "$cache" -type f 2> /dev/null | wc -l | tr -d ' ')
    pages=$(grep -rlF 'claude.com/cai/oauth/authorize' "$cache" 2> /dev/null | wc -l | tr -d ' ')
    hops=$(grep -rlF '/callback?' "$cache" 2> /dev/null | wc -l | tr -d ' ')
    fail "the sign-in left open never had its page in the profile's cache, which holds $files files, $pages of a sign-in page and $hops of a hop to its callback"
  fi
  quit
  kill "$tls" 2> /dev/null || true
  tls=
  kept_at=$(grep -n "browser: tab $left_tab kept nothing\$" "$log" | head -1 | cut -d: -f1)
  gone_at=$(grep -n '^browser: quit: profile Default going' "$log" | head -1 | cut -d: -f1)
  [ -n "$kept_at" ] ||
    fail "the quit with claude's sign-in window open ended before its pages' cache was clear: $(grep "browser: tab $left_tab " "$log" | tail -1)"
  [ -n "$gone_at" ] && [ "$kept_at" -lt "$gone_at" ] ||
    fail "the sign-in window's pages left the cache only after its profile went at the quit, if at all"
  held=$(grep -rlF -e "$code" -e made-up-state "$marked_profile" | head -3)
  [ -z "$held" ] || fail "the browser kept claude's sign-in after it quit, in $held"
  history_rows() {
    sqlite3 -readonly "$marked_profile/Default/History" "select count(*) from urls where $1;" ||
      fail "the profile's history couldn't be read"
  }
  [ "$(history_rows "url = '$users_page'")" = 1 ] ||
    fail "the profile's history lost the user's own page of the sign-in's site, $users_page"
  rows=$(history_rows "url like '%/callback?%' or url like 'https://claude.com/cai/oauth/%' or url like 'https://platform.claude.com/oauth/%'")
  [ "$rows" = 0 ] ||
    fail "the profile's history kept $rows of the sign-in window's pages, its redirect's hop to the callback among them"
  rm -f "$agents_file"
  rm -rf "$home" "$marked_profile" "$PWD/build/a+b (1) [x] cafe" "$PWD/build/aab (1) [x] café"
  boxed="; on the Mac claude, a stand-in linked as the installer links it, signs in from a box of its own: a first sign-in its CLI fails shows on its row the CLI's plain sentence and none of the sentence after it that names its folder, and Try Again signs in through its server on localhost, its page in a sign-in window of its own that logs and keeps none of it, its cache cleared as it closes and, after a quit, no file of the profile holding its code or state and no row of its history its redirect's hop to the callback, while the user's own page of the same site stays, its sign-in landing in the profile's Assistants/Claude through Claude Code 2.1.332's own save, a lock folder taken and a new file renamed into place, neither left behind, which Sign Out takes away with no auth logout; and one left open as the user quits goes too, the quit waiting for its cache to clear before the profile goes, and no file or history row holding it after; a task's claude, run from ⌘T, rises in its box, sandboxed as the system says, where its proxy reaches Anthropic's API alone and it reaches nothing past it, no name lookup and no file of the user's, its profile in a folder named a+b (1) [x] café, whose name it sees while the metadata of its neighbours a+b (1) [x] cafe and aab (1) [x] café is denied, and Remove All takes the folder its run wrote under projects and nothing else there"
fi
if [ "$driven" = 1 ]; then
  echo "ok: $made, the Space button's menu and ⌃1 to ⌃9, as a task's does, refuses an agent the user's tab, ad blocking, passwords, DevTools, a profile's settings and any action agents lack, with why in the activity log, and comes back as no Space of the user's$session_page$connected$commanded$tasks_found$boxed. The user's tab came from the run's own server."
else
  echo "ok: $made and the Space button's menu, as a task's does, refuses an agent the user's tab and what agents lack, with why in the activity log, and comes back as no Space of the user's$connected$commanded$tasks_found$boxed. The user's tab came from the run's own server. skip: ⌃2 and ⌃3, and a past task's page. Browser wasn't the active app, so the page ignored the click."
fi
