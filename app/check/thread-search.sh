# check.sh runs this at 85.

if [ "$(uname)" != Darwin ]; then
  echo "skip: a thread's search by its Space's profile. The stand-in thread runs on the Mac."
  exit 0
fi
log="$out/thread-search.log"
step=0
rm -f "$saved" "$launch_frame"
home="$PWD/$out/thread-search-home"
rm -rf "$home"
mkdir -p "$home/.local/bin"
cat > "$home/.local/bin/claude" << 'PL'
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
if ("@args" eq "auth status --json") {
  say_line({loggedIn => JSON::PP::true, authMethod => "check"});
  exit 0;
}
my ($at) = grep { $args[$_] eq "--mcp-config" } 0 .. $#args;
exit 0 unless defined $at;
open my $file, "<", $args[$at + 1] or die "its config: $!";
my $config = $json->decode(do { local $/; <$file> });
my ($server) = values %{$config->{mcpServers}};
my $first = "";
while (my $line = <STDIN>) {
  my $message = $json->decode($line);
  next unless ($message->{type} // "") eq "user";
  my $content = $message->{message}{content};
  $first = ref $content ? join("", map { $_->{text} // "" } @$content) : $content;
  last;
}
my ($words) = split /\n/, $first;
$words =~ s/^.*Search for //;
(my $slug = $words) =~ tr/ /-/;
%ENV = (%ENV, %{$server->{env} // {}});
my $bridge = open2(my $from, my $to, $server->{command}, @{$server->{args} // []});
$to->autoflush(1);
sub ask {
  my ($id, $method, $params) = @_;
  print $to $json->encode({jsonrpc => "2.0", id => $id, method => $method, params => $params}), "\n";
  while (my $line = <$from>) {
    my $answer = $json->decode($line);
    return $answer if defined $answer->{id} && $answer->{id} == $id;
  }
}
ask(1, "initialize", {protocolVersion => "2025-06-18", capabilities => {}, clientInfo => {name => "check"}});
print $to $json->encode({jsonrpc => "2.0", method => "notifications/initialized"}), "\n";
my $folder = $ENV{CLAUDE_CODE_TMPDIR} // ".";
# What went wrong, on its card, where the run's FAIL line reads it: a stand-in's stderr reaches the
# log only once it ends.
unless (open my $waiting, ">", "$folder/waiting-$slug") {
  say_line({type => "assistant", message => {content => [{type => "text",
    text => "The stand-in couldn't wait in $folder: $!"}]}});
  1 while <STDIN>;
  exit 1;
}
for (1 .. 600) {
  last if -e "$folder/go-$slug";
  select(undef, undef, undef, 0.1);
}
ask(2, "tools/call", {name => "search", arguments => {words => $words}});
say_line({type => "assistant", message => {content => [{type => "text", text => "Done, from the stand-in."}]}});
say_line({type => "result", subtype => "success", is_error => JSON::PP::false, result => "Done"});
1 while <STDIN>;
PL
chmod +x "$home/.local/bin/claude"
echo 'export PATH="$HOME/.local/bin:$PATH"' > "$home/.zshrc"
agents_file="$(dirname "$saved")/Agents"
printf '{"on":true,"agents":[]}' > "$agents_file"
claude_box_signed_in
HOME="$home" ZDOTDIR="$home" SHELL=/bin/zsh PATH=/usr/bin:/bin:/usr/sbin:/sbin BROWSER_DRIVE=1 \
  BROWSER_URL='data:text/html,<title>thread search</title>' "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: core searches by ' || fail "the app didn't say how the core searches"
if grep -q '^browser: core searches by window$' "$log"; then
  exec 3>&-
  quit
  rm -rf "$home" "$agents_file"
  echo "skip: a thread's search by its Space's profile. The linked core has no bc_profile_search_url, which build 14's has, so threads search by the window's Space."
  exit 0
fi
first=$(space)
default=$(sed -n "s/^browser: profiled space $first \([0-9]*\)\$/\1/p" "$log" | tail -1)
send menu New Space…
expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: space $second in " "the window didn't show the new Space"
send type work
send key return
expect "^browser: create space $second work\$" "return didn't name the Space"
expect '^browser: space form gone$' "the form didn't leave after return"
resting_key l "new Space"
send type "new profile"
expect '^browser: command bar commands "new profile": New Profile' "the resting bar didn't find New Profile first"
send key return
expect '^browser: command change-profile via command bar$' "New Profile didn't run from the resting bar"
expect '^browser: dialog shown New Profile$' "the command bar's New Profile didn't ask for its name"
send key return
expect '^browser: create profile [0-9]* Profile 2$' "New Profile didn't make a profile"
work=$(sed -n 's/^browser: create profile \([0-9]*\) .*/\1/p' "$log" | tail -1)
expect "^browser: profiled space $second $work\$" "the second Space didn't go into the new profile"
send menu Settings…
settings_on_general "Settings… didn't show Settings"
post clickkey $(drawn "scope")
expect '^browser: menu shown Default (checked), .*Profile 2' "General's chip didn't list the profiles"
send choose "Profile 2"
expect "^browser: settings scope profile $work\$" "picking Profile 2 from the chip didn't show its settings"
post clickkey $(drawn "search engine $work")
expect '^browser: menu shown .*Microsoft Bing' "the second profile's Search engine didn't show the engines"
send choose Microsoft Bing
expect "^browser: profile $work searches with Microsoft Bing\$" "choosing Bing didn't set the second profile's"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
search() {
  if [ "$2" = "$second" ]; then
    resting_key t "second Space"
  else
    send key t cmd
    bar_shown "⌘T didn't open the command bar"
  fi
  send type "Search for $1"
  send key tab
  expect '^browser: command bar asks an agent$' "⇥ didn't make what was typed a task"
  await "^browser: task agent claude is SignedIn at $home/.local/bin/claude\$" ||
    fail "the stand-in claude wasn't found signed in: $(grep '^browser: task agent claude ' "$log" | tail -1)"
  send key return
  expect '^browser: command bar runs a task on claude$' "↩ didn't run the task on claude"
  expect_late "^browser: task task-[0-9]* on claude asked from space $2\$" "the task from Space $2 didn't start"
  task=$(sed -n "s/^browser: task \(task-[0-9]*\) on claude asked from space $2\$/\1/p" "$log" | tail -1)
  send key "$4" ctrl
  expect "^browser: space $3 in " "⌃$4 didn't show Space $3"
  slug=$(echo "$1" | tr ' ' '-')
  words=$(echo "$1" | tr ' ' '+')
  waiting=
  for _ in $(seq 600); do
    waiting=$(find "$profile_dir" -name "waiting-$slug" 2> /dev/null | head -1)
    [ -n "$waiting" ] && break
    sleep 0.1
  done
  [ -n "$waiting" ] ||
    fail "the thread from Space $2 never waited to search: $(grep "^browser: task card $task " "$log" | tail -1); its temporary folders: $(find "$profile_dir/Tasks" -path '*/.tmp/*' 2> /dev/null | tr '\n' ' ')"
  touch "$(dirname "$waiting")/go-$slug"
  expect_late "^browser: page [0-9]* back [0-9]* forward [0-9]* loading [01] $5$words" \
    "the thread from Space $2 didn't search with its profile's engine: $(grep "^browser: page .*$words" "$log" | tail -1)"
  grep "^browser: page .*q=$words" "$log" | grep -v "loading [01] $5$words" &&
    fail "the thread from Space $2 searched with another engine"
  expect_late "^browser: agent logged $task search *\$" "the thread's search wasn't in the activity log"
}
search "night trains" "$second" "$first" 1 'https://www\.bing\.com/search?q='
search "sleeper trains" "$first" "$second" 2 'https://duckduckgo\.com/?q='
../tools/window-screenshot.sh "$pid" "$out/thread-search.png" || fail "no window to capture"
quit
[ "$(grep -c '^browser: task task-[0-9]* dropped$' "$log")" = 2 ] ||
  fail "quitting didn't end both tasks: $(grep '^browser: task ' "$log" | tail -2)"
rm -rf "$home" "$agents_file"
echo "ok: a thread asked from a Space searches with its profile's engine, Microsoft Bing in the second profile's while the window shows the first's, and DuckDuckGo in the first's while it shows the second's, each in the activity log."
