# check.sh runs this at 846, only when named.

[ "$(uname)" = Darwin ] || {
  echo "skip all: perf-threads. Its stand-in claude and the knots it measures are the Mac's."
  exit 0
}
serve
perf_dir="$out/perf-threads"
rm -rf "$perf_dir"
mkdir -p "$perf_dir"
on_cpu=$(runner_cpu)
perf_page
echo "perf: on $on_cpu"
knot_moving() { echo "^browser: task card $1 knot moving\$"; }
edge_knot_shown() {
  send layout
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child'
}

home="$PWD/$out/threads-home"
rm -rf "$home"
mkdir -p "$home/bin"
cat > "$home/login-shell" << EOF
#!/bin/sh
printf '%s' '$home/bin:/usr/bin:/bin:/usr/sbin:/sbin'
EOF
cat > "$home/bin/claude" << 'PL'
#!/usr/bin/perl
use strict;
use warnings;
use IO::Handle;
use IPC::Open2;
use JSON::PP;
my $json = JSON::PP->new->utf8->canonical;
STDOUT->autoflush(1);
sub say_line { print $json->encode($_[0]), "\n" }
my @args = @ARGV;
if (@args >= 2 && $args[0] eq "auth" && $args[1] eq "status") {
  say_line({loggedIn => JSON::PP::true, authMethod => "check"});
  exit 0;
}
# A kept thread's removal (`purge`) has nothing of the stand-in's to remove, and its model ask
# (-p with no MCP config) answers nothing, so the app keeps its default.
my ($at) = grep { $args[$_] eq "--mcp-config" } 0 .. $#args;
exit 0 unless defined $at && grep { $_ eq "-p" } @args;
# A thread's turn: its first message, then a question to the user through the browser's server,
# as the config names it, which holds the thread waiting until its input closes.
open my $file, "<", $args[$at + 1] or die "its config: $!";
my $config = $json->decode(do { local $/; <$file> });
my ($name) = keys %{$config->{mcpServers}};
my $server = $config->{mcpServers}{$name};
my $message = <STDIN>;
%ENV = (%ENV, %{$server->{env} // {}});
my $bridge = open2(my $from, my $to, $server->{command}, @{$server->{args} // []});
$to->autoflush(1);
sub send_line { print $to $json->encode({jsonrpc => "2.0", %{$_[0]}}), "\n" }
send_line({id => 1, method => "initialize", params => {protocolVersion => "2025-06-18",
  capabilities => {}, clientInfo => {name => "check", version => "1"}}});
while (my $line = <$from>) {
  my $answer = $json->decode($line);
  last if defined $answer->{id} && $answer->{id} == 1;
}
send_line({method => "notifications/initialized"});
# Its output names the tool as Claude does, by the server: the app ends a run that calls one by
# another name.
say_line({type => "assistant", message => {content => [{type => "tool_use", id => "ask-1",
  name => "mcp__${name}__ask", input => {}}]}});
send_line({id => 2, method => "tools/call",
  params => {name => "ask", arguments => {question => "Which seat?"}}});
1 while <STDIN>;
kill "TERM", $bridge;
PL
chmod +x "$home/login-shell" "$home/bin/claude"
printf '{"threads":true,"other_apps":false,"agents":[],"tasks":{"default":"claude"}}' \
  > "$profile_dir/Agents"
claude_box_signed_in
threads_browser() {
  exec env HOME="$home" ZDOTDIR="$home" SHELL="$home/login-shell" \
    PATH="$home/bin:/usr/bin:/bin:/usr/sbin:/sbin" BROWSER_PROFILE_DIR="$profile_dir" "$@"
}
threads_shows() {
  for _ in $(seq "$2"); do
    grep -q "$1" "$log" && return 0
    kill -0 "$pid" 2> /dev/null || gone
    sleep 0.1
  done
  return 1
}
threads_launch() {
  log="$perf_dir/$1.log"
  step=0
  rm -f "$saved" "$launch_frame"
  threads_browser BROWSER_DRIVE=1 BROWSER_URL="$page?$2" "$browser" < "$out/drive" > "$log" \
    2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: title [0-9]* $2 fcp " || fail "$1's first page didn't paint"
  loaded=$(date +%s)
  send click $page_point
}
threads_open() {
  send key t cmd
  bar_shown "⌘T didn't open the command bar for $1"
  send type "$page?$1"
  send key return
  expect_late "^browser: title [0-9]* $1 fcp " "$1 didn't paint in its new tab"
  loaded=$(date +%s)
}
threads_ask() {
  send key t cmd
  bar_shown "⌘T didn't open the command bar for a thread"
  send type "Pick a seat"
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
  expect_late "^browser: task card $thread Waiting " \
    "the thread didn't wait on the user: $(grep "^browser: task card $thread " "$log" | tail -1)"
}
threads_sidebar() {
  send key s cmd
  expect "^browser: sidebar $1\$" "⌘S didn't leave the sidebar $1"
}
threads_quit() {
  quit
  rm -rf "$profile_dir/Kept tasks" "$profile_dir/Kept threads"
}

threads_launch probe probe
threads_ask
knot=
edge=
! threads_shows "$(knot_moving "$thread")" 30 || knot=1
threads_sidebar hidden
! edge_knot_shown || edge=1
threads_sidebar shown
threads_quit
measured=
skipped=
[ -n "$knot" ] || skipped="${skipped}the waiting knot, "
[ -n "$edge" ] || skipped="${skipped}the edge knot, "
[ -n "$knot" ] ||
  echo "skip: the waiting knot: not in this build, which logs no $(knot_moving task-N)"
[ -n "$edge" ] ||
  echo "skip: the edge knot: not in this build, whose window shows no child window for it"

threads_session() {
  threads_launch "session-$1" "s$1-1"
  n=2
  while [ $n -le "$1" ]; do
    threads_open "s$1-$n"
    n=$((n + 1))
  done
  perf_until $((loaded + 30))
  perf_idle "none-$1"
  perf_row "none-cpu-$1" "Idle CPU, $1 tabs, no thread" "$cpu" "the thread rows' baseline"
  perf_row "none-wakeups-$1" "Idle wakeups, $1 tabs, no thread" \
    "$wakeups /s ($wake_kinds over the minute)" "the thread rows' baseline"
  threads_ask
  if [ -n "$knot" ]; then
    perf_until $(($(date +%s) + 10))
    perf_idle "waiting-$1"
    perf_row "waiting-cpu-$1" "Idle CPU, $1 tabs, a thread waiting, its knot moving" "$cpu" \
      "none of its own: beside no thread's"
    perf_row "waiting-wakeups-$1" "Idle wakeups, $1 tabs, a thread waiting, its knot moving" \
      "$wakeups /s ($wake_kinds over the minute)" "none of its own: beside no thread's"
  fi
  if [ -n "$edge" ]; then
    threads_sidebar hidden
    perf_until $(($(date +%s) + 10))
    perf_idle "edge-$1"
    perf_row "edge-cpu-$1" "Idle CPU, $1 tabs, sidebar hidden, a thread waiting at the edge" \
      "$cpu" "none of its own: beside no thread's"
    perf_row "edge-wakeups-$1" \
      "Idle wakeups, $1 tabs, sidebar hidden, a thread waiting at the edge" \
      "$wakeups /s ($wake_kinds over the minute)" "none of its own: beside no thread's"
  fi
  threads_quit
}
if [ -n "$knot$edge" ]; then
  threads_session 1
  threads_session 20
  [ -z "$knot" ] || measured="${measured}the waiting knot at 1 and 20 tabs, "
  [ -z "$edge" ] || measured="${measured}the edge knot at 1 and 20 tabs, "
fi

log="$perf_dir/warm.log"
rm -f "$saved" "$launch_frame"
threads_browser BROWSER_URL="$page?warm" "$browser" < /dev/null > "$log" 2>&1 &
pid=$!
await "^browser: title [0-9]* warm fcp " || fail "the warm launch's page didn't paint"
perf_until $(($(date +%s) + 60))
threads_quit
threads_seed() {
  rm -rf "$profile_dir/Kept tasks" "$profile_dir/Kept threads" "$profile_dir/seed"
  python3 -I ../tools/seed-kept-threads.py "$profile_dir/seed" "$1" > /dev/null ||
    fail "seed-kept-threads.py didn't seed $1 kept threads"
  mv "$profile_dir/seed/Kept tasks" "$profile_dir/seed/Kept threads" "$profile_dir/" ||
    fail "the $1 kept threads didn't move into the profile"
  rmdir "$profile_dir/seed"
}
for count in 10 100 1000; do
  : > "$perf_dir/kept-$count-link"
  : > "$perf_dir/kept-$count-window"
  kept=$count
  [ $kept -le 10 ] || kept=10
  for n in 1 2 3 4 5; do
    threads_seed $count
    id="k$count-$n"
    log="$perf_dir/kept-$id.log"
    rm -f "$saved" "$launch_frame"
    perf_stamp
    launched=$stamp
    threads_browser BROWSER_URL="$page?$id" "$browser" < /dev/null > "$log" 2>&1 &
    pid=$!
    await "^browser: title [0-9]* $id fcp " || fail "launch $id's page didn't paint"
    fcp=$(sed -n "s/^browser: title [0-9]* $id fcp //p" "$log" | tail -1)
    echo $((fcp - launched)) >> "$perf_dir/kept-$count-link"
    sed -n 's/^browser: launch window at \([0-9.]*\) ms$/\1/p' "$log" | head -1 \
      >> "$perf_dir/kept-$count-window"
    await "^browser: $kept tasks of a run before are kept\$" ||
      fail "launch $id didn't bring back $kept of its $count kept threads"
    [ $count -le 10 ] || await "^browser: kept tasks: $((count - 10)) removed, 0 couldn't be\$" ||
      fail "launch $id didn't remove the $((count - 10)) kept threads past 10"
    threads_quit
  done
  perf_row "kept-$count-link" "Launch with $count kept threads, link to page painted" \
    "$(perf_stats '%.0f' < "$perf_dir/kept-$count-link") ms" "none of its own: beside 10's"
  perf_row "kept-$count-window" "Launch with $count kept threads, window on screen" \
    "$(perf_stats '%.1f' < "$perf_dir/kept-$count-window") ms" "none of its own: beside 10's"
done
measured="${measured}launches with 10, 100 and 1,000 kept threads"
rm -rf "$home"
echo "ok: perf-threads measured ${measured}${skipped:+; skipped ${skipped%, }}"
