# check.sh runs this at 305, only when named.

nvda_version=2026.3.1
nvda_sha256=6f80a5b0ca720a7d0d314b5be212f37388bbe81a1107ac3298c1821a1cd3f052
if ! windows; then
  echo "skip all: NVDA reads Windows only; access reads VoiceOver's and Orca's trees"
  return 0
fi
nvda_dir=${NVDA_DIR:-}
if [ -z "$nvda_dir" ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ]; then
  nvda_dir="$RUNNER_TEMP/nvda"
  if [ ! -x "$nvda_dir/nvda.exe" ]; then
    launcher="$RUNNER_TEMP/nvda_$nvda_version.exe"
    curl -fsSL --retry 3 -o "$launcher" \
      "https://github.com/nvaccess/nvda/releases/download/release-$nvda_version/nvda_$nvda_version.exe" ||
      fail "NVDA $nvda_version didn't download"
    echo "$nvda_sha256  $launcher" | sha256sum -c --quiet - || fail "NVDA's launcher isn't the one pinned"
    powershell -NoProfile -Command "Start-Process -Wait -FilePath '$(cygpath -w "$launcher")' \
      -ArgumentList '--create-portable-silent','--portable-path=$(cygpath -w "$nvda_dir")'" ||
      fail "NVDA's launcher didn't make a portable copy"
    [ -x "$nvda_dir/nvda.exe" ] || fail "NVDA's portable copy has no nvda.exe"
  fi
fi
if [ -z "$nvda_dir" ]; then
  echo "skip all: no NVDA: on a desk, NVDA_DIR names a portable copy; the hosted runner fetches one"
  return 0
fi

nvda_config="$out/nvda-config"
mkdir -p "$nvda_config"
cat > "$nvda_config/nvda.ini" << 'INI'
[general]
	showWelcomeDialogAtStartup = False
	askToExit = False
[update]
	autoCheck = False
	askedAllowUsageStats = True
	allowUsageStats = False
[speech]
	synth = silence
INI
nvda_log="$out/screen-reader-nvda.log"
rm -f "$nvda_log"
"$nvda_dir/nvda.exe" -m --disable-addons -l 12 -c "$(cygpath -aw "$nvda_config")" \
  -f "$(cygpath -aw "$nvda_log")" &
for _ in $(seq 300); do
  grep -q 'NVDA initialized' "$nvda_log" 2> /dev/null && break
  sleep 0.1
done
grep -q 'NVDA initialized' "$nvda_log" 2> /dev/null ||
  fail "NVDA didn't start: $(tail -5 "$nvda_log" "$(cygpath -u "${TEMP:-/tmp}")/nvda.log" 2> /dev/null)"
nvda_on=1
nvda_quit() {
  [ -n "$nvda_on" ] || return 0
  nvda_on=
  "$nvda_dir/nvda.exe" -q > /dev/null 2>&1 || true
}
events="$out/screen-reader-events.txt"
recorder=
bridge_pid=
screen_reader_undo() {
  [ -z "$recorder" ] || kill "$recorder" 2> /dev/null || true
  recorder=
  [ -z "$bridge_pid" ] || kill "$bridge_pid" 2> /dev/null || true
  bridge_pid=
  nvda_quit
}
run_undo=screen_reader_undo

speech="$out/screen-reader-speech.txt"
focus_file="$out/screen-reader-focus.txt"
: > "$speech"
: > "$focus_file"
focused() {
  echo "== $1" >> "$focus_file"
  python3 -I - "$(cat "/proc/$pid/winpid")" >> "$focus_file" 2>&1 << 'PYTHON' || true
import ctypes
import ctypes.wintypes as w
import sys

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
pid = int(sys.argv[1])
user32 = ctypes.windll.user32


def window(hwnd):
    if not hwnd:
        return "none"
    name = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(hwnd, name, 256)
    owner = w.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    title = ctypes.create_unicode_buffer(256)
    user32.GetWindowTextW(hwnd, title, 256)
    mine = "ilo's" if owner.value == pid else f"process {owner.value}'s"
    return f'{name.value} "{title.value}" ({mine})'


class GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", w.DWORD), ("flags", w.DWORD), ("hwndActive", w.HWND),
                ("hwndFocus", w.HWND), ("hwndCapture", w.HWND), ("hwndMenuOwner", w.HWND),
                ("hwndMoveSize", w.HWND), ("hwndCaret", w.HWND), ("rcCaret", w.RECT)]


foreground = user32.GetForegroundWindow()
info = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
user32.GetGUIThreadInfo(user32.GetWindowThreadProcessId(foreground, None), ctypes.byref(info))
print("foreground window:", window(foreground))
print("focus window:", window(info.hwndFocus))
try:
    import comtypes.client
    uia = comtypes.client.GetModule("UIAutomationCore.dll")
    automation = comtypes.client.CreateObject(uia.CUIAutomation, interface=uia.IUIAutomation)
    element = automation.GetFocusedElement()
    types = {getattr(uia, n): n[4:-13] for n in dir(uia)
             if n.startswith("UIA_") and n.endswith("ControlTypeId")}
    print(f"UI Automation focus: {types.get(element.CurrentControlType, element.CurrentControlType)}"
          f' "{element.CurrentName}", framework {element.CurrentFrameworkId},'
          f" class {element.CurrentClassName}, process {element.CurrentProcessId}")
except Exception as error:
    print("UI Automation focus: none,", error)
try:
    import comtypes.automation
    import comtypes.client
    oleacc = ctypes.oledll.oleacc
    acc = comtypes.client.GetModule("oleacc.dll")
    pointer = ctypes.POINTER(acc.IAccessible)()
    # OBJID_CLIENT, -4.
    oleacc.AccessibleObjectFromWindow(info.hwndFocus or foreground, -4,
                                      ctypes.byref(acc.IAccessible._iid_), ctypes.byref(pointer))
    child = comtypes.automation.VARIANT(0)
    print(f'MSAA focus window\'s client: "{pointer.accName(child)}", role {pointer.accRole(child)},'
          f" {pointer.accChildCount} children")
except Exception as error:
    print("MSAA focus window's client: none,", error)
try:
    pages = []
    if window(info.hwndFocus).startswith('Chrome_RenderWidgetHostHWND '):
        pages.append(info.hwndFocus)
    Each = ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)

    def each(hwnd, _):
        if window(hwnd).startswith('Chrome_RenderWidgetHostHWND ') and user32.IsWindowVisible(hwnd):
            pages.append(hwnd)
        return True

    # The page's window under the focus window, or with none there, the shown one in the window.
    for parent in (info.hwndFocus, foreground):
        if parent and not pages:
            user32.EnumChildWindows(parent, Each(each), 0)
    if not pages:
        raise LookupError("no page window at the focus window")
    pointer = ctypes.POINTER(acc.IAccessible)()
    oleacc.AccessibleObjectFromWindow(pages[0], -4, ctypes.byref(acc.IAccessible._iid_),
                                      ctypes.byref(pointer))
    focus = pointer.accFocus
    if isinstance(focus, int):
        name, role = pointer.accName(focus), pointer.accRole(focus)
    else:
        focus = focus.QueryInterface(acc.IAccessible)
        name, role = focus.accName(0), focus.accRole(0)
    print(f'MSAA page focus: "{name}", role {role}')
except Exception as error:
    print("MSAA page focus: none,", error)
PYTHON
}
heard=0
judging=
spoken() {
  for _ in $(seq 50); do
    tail -n "+$((heard + 1))" "$nvda_log" | grep -q '^Speaking ' && break
    sleep 0.1
  done
  if [ -n "$judging" ]; then
    tail -n "+$((heard + 1))" "$nvda_log" | grep -q '^Speaking ' ||
      fail "NVDA said nothing after $1: $nvda_log"
  fi
  focused "$1"
  if [ -n "$judging" ] &&
    tail -n 4 "$focus_file" | grep -q '^UI Automation focus: Window "", framework AccessKit'; then
    fail "UI Automation's focus stayed on ilo's unnamed root after $1: $focus_file"
  fi
  heard=$(wc -l < "$nvda_log")
}
on_row() {
  tail -n 4 "$focus_file" | grep -q "^UI Automation focus: [A-Za-z ]* \"$1\", framework AccessKit" ||
    fail "UI Automation's focus isn't on the sidebar's $1 row after $2: $focus_file"
}
page_focus() {
  tail -n 4 "$focus_file" | grep -q "^MSAA page focus: \"$1\", role $2\$" ||
    fail "The page's focus isn't on its $1 after $3: $focus_file"
}
says() {
  for _ in $(seq 50); do
    tail -n "+$(($1 + 1))" "$nvda_log" | grep -q "^Speaking .*$2" && return 0
    sleep 0.1
  done
  fail "$3: $nvda_log"
}
back_said=0
says_maybe() {
  for _ in $(seq 50); do
    if tail -n "+$(($1 + 1))" "$nvda_log" | grep -q "^Speaking .*$2"; then
      back_said=$((back_said + 1))
      return 0
    fi
    sleep 0.1
  done
}
focus_events_start() {
  : > "$events"
  python3 -I -u - "$(cat "/proc/$pid/winpid")" >> "$events" 2>&1 << 'PYTHON' &
import ctypes
import ctypes.wintypes as w
import sys
import time

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
user32 = ctypes.windll.user32
user32.GetAncestor.restype = w.HWND
Proc = ctypes.WINFUNCTYPE(None, w.HANDLE, w.DWORD, w.HWND, w.LONG, w.LONG, w.DWORD, w.DWORD)


def on_event(hook, event, hwnd, object_id, child_id, thread, when):
    name = ctypes.create_unicode_buffer(256)
    user32.GetClassNameW(hwnd, name, 256)
    # GA_ROOT, 2: the window is its own root when it's top-level.
    level = "top" if hwnd and user32.GetAncestor(hwnd, 2) == hwnd else "child"
    print(f"{time.time():.3f} focus {level} {name.value} {hwnd or 0:x} object {object_id}"
          f" child {child_id}", flush=True)


proc = Proc(on_event)
# EVENT_OBJECT_FOCUS out of context, as NVDA hooks it, from ilo's process only.
if not user32.SetWinEventHook(0x8005, 0x8005, 0, proc, int(sys.argv[1]), 0, 0):
    sys.exit("no focus-event hook")
print("recording", flush=True)
message = w.MSG()
while user32.GetMessageW(ctypes.byref(message), 0, 0, 0) > 0:
    user32.DispatchMessageW(ctypes.byref(message))
PYTHON
  recorder=$!
  for _ in $(seq 50); do
    grep -q '^recording$' "$events" && return 0
    sleep 0.1
  done
  fail "the focus-event record didn't start: $events"
}
straight_in() {
  if tail -n "+$(($1 + 1))" "$events" | grep -q ' focus top Chrome_WidgetWin_1 '; then
    fail "ilo's browser window took the focus on the way into the page after $2: $events"
  fi
}
press() {
  heard=$(wc -l < "$nvda_log")
  send key "$@"
  spoken "key $*"
}

log="$out/screen-reader.log"
step=0
rm -f "$saved" "$profile_dir/Account"
serve
printf '%s' '<title>agent</title>' > "$out/site/agent.html"
agent_token=$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')
printf '{"on":true,"agents":[{"client":"mcp-client","token":"%s","name":"%s"}]}' "$agent_token" "$product" \
  > "$profile_dir/Agents"
chmod 600 "$profile_dir/Agents"
mkdir -p "$out/screen-reader-home"
BROWSER_IMPORT_HOME=$(cygpath -aw "$out/screen-reader-home") BROWSER_DRIVE=1 BROWSER_ONBOARDING=light \
  "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: onboarding started$' || fail "the onboarding didn't start"
judging=1
for at in $(onboarding_steps); do
  step_settled "$at" "the onboarding's step $at didn't draw"
  spoken "step $at"
  if [ "$at" = 4 ]; then
    press tab
    press tab
    press tab shift
    press tab shift
    judging=
    press right
    judging=1
  fi
  heard=$(wc -l < "$nvda_log")
  pass_step "$at"
done
expect '^browser: onboarding done$' "the onboarding didn't end after its last step"
spoken "leaving the last step"
judging=
bar_shown "the command bar didn't come up after the onboarding"
spoken "command bar after the onboarding"
heard=$(wc -l < "$nvda_log")
send type exa
spoken "typed exa"
at=$(wc -l < "$nvda_log")
press down
says "$at" ", 2 of [0-9]*'" "NVDA didn't say the suggestion ↓ selected in the command bar"
press escape
judging=1
press tab
on_row "New Tab" tab
judging=
press tab
press tab shift
press down
press down
press up
press t cmd
heard=$(wc -l < "$nvda_log")
send type 'data:text/html,<title>Reading</title><h1>Heading</h1><p>Text<a%20href=%23a>Link</a><button>Button</button>'
spoken "typed a page's address"
press return
expect '^browser: loaded' "the page didn't load"
spoken "the page loaded"
at=$(wc -l < "$nvda_log")
press tab
page_focus Link 30 "Tab in the page ⌃T's ↩ loaded"
said=no
tail -n "+$((at + 1))" "$nvda_log" | grep -q "^Speaking .*'Link', 'link'" && said=yes
echo "note: NVDA said the page's first control after Tab in the page ⌃T's ↩ loaded: $said"
judging=1
press tab shift
on_row Reading "⇧Tab from the first control of the page ⌃T's ↩ loaded"
judging=
press tab
press down
press down
press tab shift
heard=$(wc -l < "$nvda_log")
send click $page_point
spoken "a click on the page"
press tab
press tab
press down
press down
press tab shift
focus_events_start
judging=1
press tab shift
on_row Reading "⇧Tab from the page's first control"
at=$(wc -l < "$nvda_log")
from=$(wc -l < "$events")
press tab
page_focus Link 30 "Tab from the ring"
straight_in "$from" "Tab from the ring"
says "$at" "'Reading', 'document'" "NVDA didn't say the page after Tab from the ring"
says_maybe "$at" "'Link', 'link'"
if tail -n "+$((at + 1))" "$nvda_log" | grep -q "^Speaking .*'Button', 'button'"; then
  fail "NVDA said the button after Tab from the ring onto the link: $nvda_log"
fi
press tab
page_focus Button 43 "Tab from the link"
press tab
on_row Reading "Tab past the page's last control"
at=$(wc -l < "$nvda_log")
from=$(wc -l < "$events")
press tab shift
page_focus Button 43 "⇧Tab from the ring"
straight_in "$from" "⇧Tab from the ring"
says "$at" "'Reading', 'document'" "NVDA didn't say the page after ⇧Tab from the ring"
says_maybe "$at" "'Button', 'button'"
if tail -n "+$((at + 1))" "$nvda_log" | grep -q "^Speaking .*'Link', 'link'"; then
  fail "NVDA said the link after ⇧Tab from the ring onto the button: $nvda_log"
fi
press tab
on_row Reading "Tab from where ⇧Tab from the ring left the keyboard, the page's last control"
press tab shift
page_focus Button 43 "⇧Tab from the ring, going round backwards"
press tab shift
page_focus Link 30 "⇧Tab from the button"
press tab shift
on_row Reading "⇧Tab from the link, round to the ring"
judging=
kill "$recorder" 2> /dev/null || true
recorder=
echo "note: NVDA said the control the page's focus came back onto from the ring $back_said of 2 times (#3396)"
press t cmd
heard=$(wc -l < "$nvda_log")
send type 'data:text/html,<title>Second</title><p>Second</p>'
spoken "typed a second page's address"
press return
expect '^browser: loaded' "the second page didn't load"
spoken "the second page loaded"
heard=$(wc -l < "$nvda_log")
send click $page_point
spoken "a click on the second page"
judging=1
press f6
on_row Second f6
press down
on_row Reading down
press up
on_row Second up
page_has_keys() {
  tail -n 6 "$focus_file" | grep -q '^focus window: Chrome_WidgetWin_1 ' ||
    fail "$1 didn't give the page's window the focus: $focus_file"
  if tail -n 6 "$focus_file" | grep -q '^UI Automation focus: .*framework AccessKit'; then
    fail "UI Automation's focus stayed in the sidebar after $1: $focus_file"
  fi
  says "$2" "'Second', 'document'" "NVDA didn't say the page after $1"
}
judging=
at=$(wc -l < "$nvda_log")
press escape
expect '^browser: sidebar keys left by escape$' "escape from the ring didn't leave it"
page_has_keys "escape from the ring" "$at"
press f6
on_row Second "f6 from the page escape gave the keyboard back to"
at=$(wc -l < "$nvda_log")
press f6
expect '^browser: sidebar keys left by focus-sidebar$' \
  "f6 from the ring didn't leave it for the page, as Chrome's F6 comes back round to the page"
page_has_keys "f6 from the ring" "$at"
press f6
on_row Second "f6 back to the ring"
judging=1
judging=
press f10 shift
press down
press escape
heard=$(wc -l < "$nvda_log")
send click $page_point
spoken "a click on the second page before F10"
../tools/window-screenshot.sh "$pid" "$out/f10-before.png" || fail "no window to capture"
judging=1
at=$(wc -l < "$nvda_log")
press f10
expect '^browser: menu keyed$' "F10 from the page didn't ring the menu control"
expect '^browser: menu ring at ' "the menu control's ring wasn't drawn after F10"
../tools/window-screenshot.sh "$pid" "$out/f10-ring.png" || fail "no window to capture"
tail -n 4 "$focus_file" | grep -q '^UI Automation focus: Button "[^"]* menu", framework AccessKit' ||
  fail "UI Automation's focus isn't on the menu control after F10: $focus_file"
says "$at" " menu', 'button'" "NVDA didn't say the menu control after F10"
judging=
press return
expect '^browser: menu shown Settings' "↩ on the menu control didn't open ilo's menu"
expect '^browser: menu highlights .* at ' "the menu ↩ opened didn't highlight its first item"
press escape
expect '^browser: menu closed$' "escape didn't close ilo's menu"
heard=$(wc -l < "$nvda_log")
send click $page_point
spoken "a click on the second page after ilo's menu"
press f10
expect '^browser: menu keyed$' "F10 from the page didn't ring the menu control again"
at=$(wc -l < "$nvda_log")
press f10
expect '^browser: menu keys left by focus-menu$' "F10 from the menu control didn't leave it"
tail -n 6 "$focus_file" | grep -q '^focus window: Chrome_WidgetWin_1 ' ||
  fail "F10 from the menu control didn't give the page's window the focus: $focus_file"
says "$at" "'Second', 'document'" "NVDA didn't say the page after F10 from the menu control"
judging=1
press l cmd shift
tail -n 4 "$focus_file" | grep -q '^UI Automation focus: [A-Za-z ]* "Search history", framework AccessKit' ||
  fail "UI Automation's focus isn't on the Library's search field after ⇧⌃L: $focus_file"
before=$heard
press down
grep -q '^browser: library row keyed ' "$log" || fail "↓ from History's field rang no row: $log"
says "$before" ', 1 of [0-9]' "NVDA didn't say History's ringed row and where it stands after ↓"
judging=
press f10 shift
at=$step
expect '^browser: library row menu [0-9]* 0$' "⇧F10 from History's field didn't open the ringed row's menu"
expect '^browser: menu shown Open in new tab' "⇧F10 from History's field didn't show its ringed row's menu"
expect '^browser: menu highlights .* at ' "the row's menu from ⇧F10 didn't highlight its first item"
expect '^browser: menu window at ' "the menu's window didn't take the keyboard"
press escape
expect '^browser: menu closed$' "escape didn't close History's row's menu"
tail -n 4 "$focus_file" | grep -q '^UI Automation focus: [A-Za-z ]* "Search history", framework AccessKit' ||
  fail "UI Automation's focus isn't back on the Library's search field after the row's menu: $focus_file"
none_since '^browser: library rows ring ended$' "$at" || fail "the row's menu ended the ring on History's row"
judging=
press up
judging=1
in_library() {
  tail -n 4 "$focus_file" | grep -q "^UI Automation focus: [A-Za-z ]* \"$1\", framework AccessKit" ||
    fail "UI Automation's focus isn't on the Library's $1 after $2: $focus_file"
}
before=$heard
press tab
in_library Downloads tab
says "$before" "'Downloads', 'tab'" "NVDA didn't say the Library's Downloads section after Tab from History's field"
press down
in_library History down
press tab shift
press tab shift
in_library "Search history" "⇧Tab twice"
judging=
press escape
await '^browser: agents server on \\\\\.\\pipe\\.*-agents-[0-9a-f]*$' ||
  fail "the saved switch didn't start the agents' server"
socket=$(grep '^browser: agents server on' "$log" | tail -1 | sed 's/^browser: agents server on //')
rm -f "$out/screen-reader-in" "$out/screen-reader-out"
mkfifo "$out/screen-reader-in" "$out/screen-reader-out"
BROWSER_AGENT_TOKEN=$agent_token windows_bridge "$app/mcp-bridge.exe" "$socket" \
  "$out/screen-reader-in" "$out/screen-reader-out" 2>> "$out/screen-reader-bridge.log" &
bridge_pid=$!
exec 4> "$out/screen-reader-in" 5< "$out/screen-reader-out"
agent_line() {
  perl -e 'alarm shift; my $line = "";
    while (sysread STDIN, my $byte, 1) { $line .= $byte; last if $byte eq "\n" }
    print $line; exit($line =~ /\n\z/ ? 0 : 1)' 30 <&5
}
printf '%s\n' '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"screen-reader","version":"1"}}}' >&4
agent_line > /dev/null || fail "the browser didn't answer the agent's initialize"
printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}' >&4
agent_page="http://localhost:$port/agent.html"
printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"open_tab\",\"arguments\":{\"url\":\"$agent_page\"}}}" >&4
opened=$(agent_line) || fail "the browser didn't answer the agent's open_tab"
agent_tab=$(printf '%s\n' "$opened" | grep -o 'Opened tab [0-9]*' | head -1 | cut -d' ' -f3)
[ -n "$agent_tab" ] || fail "the agent's open_tab answered: $opened"
await "^browser: loaded $agent_tab $agent_page\$" || fail "the agent's tab didn't load $agent_page"
spoken "the agent's tab"
at=$(wc -l < "$nvda_log")
printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"request\",\"arguments\":{\"tab\":$agent_tab,\"requests\":[{\"method\":\"PUT\",\"path\":\"/api/screen-reader-note\",\"body\":{},\"what\":\"change the note on the agent page\"}]}}}" >&4
expect '^browser: agent mcp-client stopped Request at Work on pages: localhost$' \
  "the agent's change wasn't refused at Work on pages"
stopped=$(agent_line) || fail "the browser didn't answer the agent's refused change"
case "$stopped" in
  *"$product stopped this: "*) ;;
  *) fail "the agent's change at Work on pages answered: $stopped" ;;
esac
expect '^browser: task [^ ]* NeedsYou told$' \
  "ilo didn't tell a screen reader the agent's task needs the user as it refused its change"
says "$at" "Needs you" "NVDA didn't say the agent's task needs the user as ilo refused its change"
spoken "the agent's change refused"
arrival=$(tail -n "+$((at + 1))" "$nvda_log" | grep '^Speaking ' | tr '\n' ' ')
echo "note: NVDA on the agent's change refused: $arrival"
if [ "$(grep -c '^browser: library shown$' "$log" || true)" -gt "$(grep -c '^browser: library hidden$' "$log" || true)" ]; then
  press l cmd shift
  expect '^browser: library hidden$' "the Library's key didn't put the Library away"
fi
heard=$(wc -l < "$nvda_log")
send click $page_point
spoken "a click on the page"
press f6
expect '^browser: sidebar keyed ' "F6 didn't ring a row of the sidebar"
headers=$(grep -c '^browser: strip keyed header$' "$log" || true)
at=$(wc -l < "$nvda_log")
for _ in $(seq 12); do
  press up
  [ "$(grep -c '^browser: strip keyed header$' "$log" || true)" -gt "$headers" ] && break
done
[ "$(grep -c '^browser: strip keyed header$' "$log" || true)" -gt "$headers" ] ||
  fail "↑ from the sidebar's rows never rang the agent's task's header over them: $(grep -e '^browser: sidebar keyed ' -e '^browser: strip keyed ' -e '^browser: task plate ' "$log" | tail -16)"
on_header=$(tail -n "+$((at + 1))" "$nvda_log" | grep '^Speaking ' | tail -1)
echo "note: NVDA on the task's header: $on_header"
press return
expect '^browser: task session-[0-9]* shown$' "↩ on the task's row didn't show its conversation"
expect "^browser: task page $agent_tab watched\$" \
  "↩ on the waiting task's row didn't show the page its refused change was on"
press escape
expect "^browser: task page $agent_tab back\$" \
  "Escape didn't step back from the refused change's page to its conversation"
expect '^browser: ilo line [0-9]* Show Page at ' "the refused change's line drew no Show Page"
at=$(wc -l < "$nvda_log")
press a ctrl shift
chord=$step
expect '^browser: ilo keys on [0-9]* ShowPage$' \
  "Focus Agent Question's key didn't give ilo's line the keyboard on Show Page"
says "$at" "'Show Page'" "NVDA didn't say Show Page when Focus Agent Question's key gave ilo's line the keyboard"
landing=$(tail -n "+$((at + 1))" "$nvda_log" | grep '^Speaking ' | tr '\n' ' ')
echo "note: NVDA on Focus Agent Question's key: $landing"
expect '^browser: ilo keys ready on [0-9]*$' "the app never said a key on ilo's line would press"
press escape
expect '^browser: ilo keys back by escape$' "Escape on ilo's line didn't give the keyboard back"
sed -n "/^browser: drive $chord: /,\$p" "$log" |
  grep -E '^browser: ilo key pressed |^browser: task page [0-9]* watched$|^browser: task [^ ]* access ' &&
  fail "Focus Agent Question's key or Escape pressed a button of ilo's line"
press escape
expect '^browser: task area [0-9]* closed$' "Escape didn't put the agent's task's conversation away"
exec 4>&-
for _ in $(seq 100); do kill -0 "$bridge_pid" 2> /dev/null || break; sleep 0.1; done
bridge_pid=
exec 5<&-
rm -f "$out/screen-reader-in" "$out/screen-reader-out"
at=$(wc -l < "$nvda_log")
press e ctrl shift
expect '^browser: new board [0-9a-f]\{32\} tab [0-9]*$' "⌃⇧E made no Board"
made=$(grep '^browser: new board ' "$log" | tail -1)
made_id=$(echo "$made" | cut -d' ' -f4)
board=$(echo "$made" | cut -d' ' -f6)
send type "kitchen"
press return
expect "^browser: board $board has the keyboard\$" "↩ on the new Board's name didn't give its page the keyboard"
board_said() {
  said=no
  tail -n "+$(($1 + 1))" "$nvda_log" | grep -q "^Speaking .*$2" && said=yes
  echo "note: NVDA said $3: $said"
}
for _ in $(seq 100); do
  grep "^browser: page $board " "$log" | tail -1 | grep -q ' loading 0 chrome://board/' && break
  sleep 0.1
done
spoken "the new Board's page"
board_said "$at" "'Empty note', 'note'" "New Board's first note, offered, as an empty note"
folder=$(find "$profile_dir" -type d -path "*/Boards/$made_id" | head -1)
[ -n "$folder" ] || fail "New Board made no folder for $made_id in the profile ($profile_dir)"
boards=$(dirname "$folder")
notes=$(printf '6%.0s' $(seq 32))
mkdir -p "$boards/$notes"
printf '%s' '{"version": 1, "camera": {"x": 0, "y": 0, "zoom": 1}, "cards": [
  {"id": "b", "kind": "note", "x": 500, "y": 100, "w": 240, "h": 0, "z": 2, "text": "next note", "fill": "plain", "size": "m"},
  {"id": "a", "kind": "note", "x": 100, "y": 100, "w": 240, "h": 0, "z": 1, "text": "top note", "fill": "plain", "size": "m"}]}' \
  > "$boards/$notes/board.json"
press t cmd
send insert "chrome://board/$notes"
press return
expect "^browser: loaded [0-9]* chrome://board/$notes\$" "the Board holding two notes didn't load"
read_tab=$(grep "^browser: loaded [0-9]* chrome://board/$notes\$" "$log" | tail -1 | cut -d' ' -f3)
for _ in $(seq 100); do
  grep "^browser: page $read_tab " "$log" | tail -1 | grep -q " loading 0 chrome://board/$notes\$" && break
  sleep 0.1
done
reached=no
for _ in $(seq 20); do
  at=$(wc -l < "$nvda_log")
  press tab
  tail -n 1 "$focus_file" | grep -q '^MSAA page focus: "top note"' && reached=yes && break
done
echo "note: Tab reached the Board's first note: $reached"
board_said "$at" "'top note'.*'note'" "the first note Tab reached, by its first line, as a note"
at=$(wc -l < "$nvda_log")
press tab
board_said "$at" "'next note'" "the next note Tab went on to"
at=$(wc -l < "$nvda_log")
press right
board_said "$at" "'Moved right" "→ moving it"
at=$(wc -l < "$nvda_log")
press backspace
board_said "$at" "'Deleted next note" "Delete taking it away"
press , cmd
press tab
press tab
press escape
exec 3>&-
quit
nvda_quit

python3 -I - "$nvda_log" > "$speech" << 'PYTHON'
import sys

sys.stdout.reconfigure(encoding="utf-8", newline="\n")
lines = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
for line in lines:
    if line.startswith("Input: "):
        print("key", line[len("Input: "):])
    elif line.startswith("Speaking "):
        print("  says", line[len("Speaking "):])
PYTHON
cat "$speech"
grep -c '^  says' "$speech" > /dev/null || echo "NVDA said nothing at all"
