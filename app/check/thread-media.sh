# check.sh runs this at 847.

[ "$(uname)" = Darwin ] || {
  echo "skip all: thread-media. Its stand-in claude is the Mac's, as perf-threads' is."
  exit 0
}
serve
media_out="$out/thread-media"
rm -rf "$media_out"
mkdir -p "$media_out"
cat > "$out/site/thread-video.html" << 'HTML'
<!doctype html><title>video loading</title>
<video id=v src=clip.mp4 autoplay muted loop playsinline width=320></video>
<button id=b onclick="v.play()">Play</button>
<script>
let n = 0;
v.addEventListener("play", () => document.title = "play " + ++n);
v.addEventListener("pause", () => document.title = "pause " + n);
</script>
HTML

home="$PWD/$media_out/home"
mkdir -p "$home/bin"
printf '%s' "$site/thread-video.html" > "$home/page"
python=$(python3 -I -c 'import sys; print(sys.executable)')
cat > "$home/login-shell" << EOF
#!/bin/sh
printf '%s' '$home/bin:/usr/bin:/bin:/usr/sbin:/sbin'
EOF
cat > "$home/claude.py" << 'PY'
import json, os, re, subprocess, sys, time
args = sys.argv[1:]
home = os.path.dirname(os.path.abspath(__file__))
def say(message):
    print(json.dumps(message), flush=True)
def until(name):
    # The run makes the file once the step before it has shown in the app's log.
    while not os.path.exists(os.path.join(home, name)):
        time.sleep(0.05)
if args[:2] == ["auth", "status"]:
    say({"loggedIn": True, "authMethod": "check"})
elif "-p" in args and "--mcp-config" in args:
    with open(args[args.index("--mcp-config") + 1], encoding="utf-8") as file:
        name, server = next(iter(json.load(file)["mcpServers"].items()))
    sys.stdin.readline()
    bridge = subprocess.Popen([server["command"], *server.get("args", [])],
                              env={**os.environ, **server.get("env", {})},
                              stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    calls = iter(range(1, 1000))
    def call(method, params=None):
        number = next(calls)
        message = {"jsonrpc": "2.0", "id": number, "method": method, "params": params or {}}
        bridge.stdin.write((json.dumps(message) + "\n").encode())
        bridge.stdin.flush()
        for line in bridge.stdout:
            answer = json.loads(line)
            if answer.get("id") == number:
                return answer
    def text(answer):
        return "".join(part.get("text", "") for part in answer["result"]["content"])
    def tool(tool, arguments):
        # Its output names the tool as Claude does, by the server: the app ends a run that calls
        # one by another name.
        say({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": tool,
             "name": "mcp__" + name + "__" + tool, "input": arguments}]}})
        return text(call("tools/call", {"name": tool, "arguments": arguments}))
    call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "check", "version": "1"}})
    bridge.stdin.write(b'{"jsonrpc": "2.0", "method": "notifications/initialized"}\n')
    bridge.stdin.flush()
    with open(os.path.join(home, "page"), encoding="utf-8") as file:
        page = file.read()
    tab = int(re.search(r"tab (\d+)", tool("open_tab", {"url": page})).group(1))
    until("go-click")
    outline = tool("snapshot", {"tab": tab})
    ref = re.search(r'button "Play" \[(e\d+)\]', outline).group(1)
    tool("click", {"ref": ref, "tab": tab})
    until("go-finish")
    tool("finish", {"result": "It plays."})
    say({"type": "result", "subtype": "success", "result": "It plays."})
    bridge.terminate()
PY
printf '#!/bin/sh\nexec "%s" -I "%s" "$@"\n' "$python" "$home/claude.py" > "$home/bin/claude"
chmod +x "$home/login-shell" "$home/bin/claude"
printf '{"threads":true,"other_apps":false,"agents":[],"tasks":{"default":"claude"}}' \
  > "$profile_dir/Agents"

log="$media_out/app.log"
step=0
env HOME="$home" ZDOTDIR="$home" SHELL="$home/login-shell" \
  PATH="$home/bin:/usr/bin:/bin:/usr/sbin:/sbin" BROWSER_PROFILE_DIR="$profile_dir" \
  BROWSER_DRIVE=1 BROWSER_URL="$site/" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: title [0-9]* ' || fail "the first page didn't load"

send key t cmd
bar_shown "⌘T didn't open the command bar"
send type "Play the band's video"
send key tab
expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a thread"
await "^browser: task agent claude is SignedIn at $home/bin/claude\$" ||
  fail "the ask didn't find the stand-in signed in: $(grep '^browser: task agent claude ' "$log")"
expect '^browser: command bar agents: Claude$' "the bar didn't list the stand-in it found"
send key return
expect '^browser: command bar runs a task on claude$' "↩ didn't run the thread on the stand-in"
expect_late '^browser: task task-[0-9]* on claude asked from space ' "the thread didn't start"
thread=$(sed -n 's/^browser: task \(task-[0-9]*\) on claude asked from space .*/\1/p' "$log" |
  tail -1)

expect_late '^browser: title [0-9]* play 1$' "the thread's page never started its video"
tab=$(sed -n 's/^browser: title \([0-9]*\) play 1$/\1/p' "$log" | tail -1)
expect "^browser: tab $tab autoplay paused\$" "the thread's page autoplayed: nothing paused it"
expect "^browser: title $tab pause 1\$" "the thread's page autoplayed and played on"

touch "$home/go-click"
expect "^browser: title $tab play 2\$" "the thread's click on Play didn't play the video"
[ "$(grep -c "^browser: tab $tab autoplay paused\$" "$log")" = 1 ] ||
  fail "the thread's click on Play was paused as autoplay"
grep -q "^browser: title $tab pause 2\$" "$log" &&
  fail "the video the thread played paused before the thread finished"

touch "$home/go-finish"
pauses="^browser: task $thread pauses its media"
none="^browser: no media pause for task $thread"
expect_late "$pauses\|$none" \
  "the thread didn't finish: $(grep "^browser: task card $thread " "$log" | tail -1)"
if grep -q "$none" "$log"; then
  echo "skip: thread-media's pause at the end: not in this build, whose header has no bc_agent_pause_media"
else
  expect "^browser: tab $tab media paused\$" "the core paused nothing of the thread's tab"
  expect "^browser: title $tab pause 2\$" "the thread's video played on after it finished"
  # The window in which the 2-second looping clip would play again, were anything to start it.
  sleep 3
  sed -n "/^browser: title $tab pause 2\$/,\$p" "$log" | grep -q "^browser: title $tab play " &&
    fail "the thread's video played again after it finished"
fi
quit
rm -rf "$profile_dir/Kept tasks" "$profile_dir/Kept threads" "$profile_dir/Agents"
