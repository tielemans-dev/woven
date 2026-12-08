# check.sh runs this at 848.

[ "$(uname)" = Darwin ] || {
  echo "skip all: thread-click. Its stand-in claude is the Mac's, as thread-media's is."
  exit 0
}
serve
click_out="$out/thread-click"
rm -rf "$click_out"
mkdir -p "$click_out"
# A cookie banner over the whole page: a click anywhere on it accepts, and the title says so.
cat > "$out/site/thread-banner.html" << 'HTML'
<!doctype html><title>banner</title>
<body style="margin:0">
<button id=b style="position:fixed;inset:0;width:100%;height:100%;font-size:40px"
  onclick="document.title = 'accepted'">Accept cookies</button>
HTML

home="$PWD/$click_out/home"
mkdir -p "$home/bin"
cat > "$home/login-shell" << EOF
#!/bin/sh
printf '%s' '$home/bin:/usr/bin:/bin:/usr/sbin:/sbin'
EOF
cat > "$home/bin/claude" << 'PL'
#!/usr/bin/perl
use strict;
use warnings;
use JSON::PP;
use IPC::Open2;
$| = 1;
my $json = JSON::PP->new->canonical;
sub say_json { print $json->encode($_[0]), "\n" }
sub slurp { open my $file, '<', $_[0] or die "$_[0]: $!"; local $/; <$file> }
my %at = map { ($ARGV[$_] => $_) } 0 .. $#ARGV;
if (@ARGV >= 2 && $ARGV[0] eq 'auth' && $ARGV[1] eq 'status') {
    say_json({loggedIn => JSON::PP::true, authMethod => 'check'});
} elsif (exists $at{'-p'} && exists $at{'--mcp-config'}) {
    my $servers = $json->decode(slurp($ARGV[$at{'--mcp-config'} + 1]))->{mcpServers};
    my ($name) = sort keys %$servers;
    my $server = $servers->{$name};
    my $quick = (<STDIN> // '') =~ /finished/;
    $ENV{$_} = $server->{env}{$_} for keys %{ $server->{env} || {} };
    my $pid = open2(my $out, my $in, $server->{command}, @{ $server->{args} || [] });
    my $number = 0;
    my $call = sub {
        my ($method, $params) = @_;
        $number++;
        print $in $json->encode({jsonrpc => '2.0', id => $number, method => $method, params => $params || {}}), "\n";
        while (my $line = <$out>) {
            my $answer = $json->decode($line);
            return $answer if defined $answer->{id} && $answer->{id} == $number;
        }
    };
    my $tool = sub {
        my ($tool, $arguments) = @_;
        say_json({type => 'assistant', message => {content => [{type => 'tool_use', id => $tool,
            name => "mcp__${name}__$tool", input => $arguments}]}});
        my $answer = $call->('tools/call', {name => $tool, arguments => $arguments});
        join '', map { $_->{text} || '' } @{ $answer->{result}{content} };
    };
    $call->('initialize', {protocolVersion => '2025-06-18', capabilities => {},
        clientInfo => {name => 'check', version => '1'}});
    print $in '{"jsonrpc": "2.0", "method": "notifications/initialized"}', "\n";
    $tool->('open_tab', {url => 'PAGE_URL'});
    # The page's title says when the user's click reached it; a thread told it is finished doesn't wait.
    for (1 .. 1200) {
        last if $quick || $tool->('list_tabs', {}) =~ /accepted/;
        select(undef, undef, undef, 0.1);
    }
    $tool->('finish', {result => 'It is open.'});
    say_json({type => 'result', subtype => 'success', result => 'It is open.'});
    kill 'TERM', $pid;
}
PL
sed -i '' "s|PAGE_URL|$site/thread-banner.html|" "$home/bin/claude"
chmod +x "$home/login-shell" "$home/bin/claude"
printf '{"threads":true,"other_apps":true,"agents":[],"tasks":{"default":"claude","found":{"claude":{"ready":"signed-in","program":"%s","path":"%s","listed":{"models":[["check","Check"]]}}}}}' \
  "$home/bin/claude" "$home/bin:/usr/bin:/bin:/usr/sbin:/sbin" > "$profile_dir/Agents"

log="$click_out/app.log"
step=0
env HOME="$home" ZDOTDIR="$home" SHELL="$home/login-shell" \
  PATH="$home/bin:/usr/bin:/bin:/usr/sbin:/sbin" BROWSER_PROFILE_DIR="$profile_dir" \
  BROWSER_DRIVE=1 BROWSER_URL="$site/" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: title [0-9]* ' || fail "the first page didn't load"

send key t cmd
expect '^browser: ui2 field shown NewTab$' "⌘T didn't open One Field"
send key tab
send type "Accept the cookies"
send key return
expect '^browser: ui2 field asks ' "↩ in Ask didn't send the thread"
expect_late '^browser: task task-[0-9]* on claude asked from space ' "the thread didn't start"
thread=$(sed -n 's/^browser: task \(task-[0-9]*\) on claude asked from space .*/\1/p' "$log" | tail -1)
expect_late '^browser: title [0-9]* banner$' "the thread's page never loaded"
tab=$(sed -n 's/^browser: title \([0-9]*\) banner$/\1/p' "$log" | tail -1)
stage_point="922 475"
step_in() {
  send clickid "woven-agent-$1"
  expect_late "^browser: ui2 thread $1 shown true\$" "the card didn't open the thread"
  [ -z "${3:-}" ] || send clickid woven-thread-tiles
  send clickid "woven-tile-$2"
  expect_late "^browser: ui2 thread $1 Fold(true)\$" "the tile didn't open its page"
}

step_in "$thread" "$tab"
send click $stage_point
expect_late "^browser: title $tab accepted\$" \
  "the first click on the running thread's page never reached its cookie banner"
expect_late "^browser: task $thread pauses its media" "the thread didn't finish once its banner was accepted"
grep -q "^browser: ui2 thread $thread Hold($tab)\$" "$log" ||
  fail "the first click didn't hold the thread's tab for the user"

send key t cmd
expect_late '^browser: ui2 field shown NewTab$' "⌘T didn't open One Field for the second thread"
send key tab
send type "Accept the cookies, finished"
send key return
expect_late '^browser: task task-2 on claude asked from space ' "the second thread didn't start"
thread=task-2
expect_late "^browser: task $thread pauses its media" "the second thread didn't finish"
tab=$(sed -n 's/^browser: title \([0-9]*\) banner$/\1/p' "$log" | tail -1)
[ -n "$tab" ] && ! grep -q "^browser: title $tab accepted\$" "$log" || fail "the finished thread's tab wasn't its own, or was accepted before the click"

step_in "$thread" "$tab" finished
send click $stage_point
expect_late "^browser: title $tab accepted\$" \
  "the first click on the finished thread's page never reached its cookie banner"
quit
rm -rf "$profile_dir/Kept tasks" "$profile_dir/Kept threads" "$profile_dir/Agents"
