# check.sh runs this at 121, only when named.

# Keydown alone does not prove that the field has a caret. Check the actual
# text around the insertion point after both a miss and a temporary match.
page='data:text/html;charset=utf-8,<title>loading</title>
<p>needle</p>
<textarea id=text autofocus style="font:24px system-ui;width:95%25;height:90vh"></textarea>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
text.oninput = () => document.title = "value " + text.value;
</script>'
log="$out/find-caret.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the editor didn't draw"
first=$(today)
send click $page_point
send type abde
expect '^browser: title [0-9]* value abde$' "couldn't type in the editor"
send key left
send key left

send key f cmd
expect "^browser: ui2 find $first\$" "⌘F didn't open Find from the editor"
send type zqxzx
expect "^browser: find $first open .* of 0 zqxzx\$" "Find didn't report a miss"
send key escape
expect "^browser: find $first closed\$" "Escape didn't close Find"
send type c
expect '^browser: title [0-9]* value abcde$' "Find lost the caret after a miss"

send key f cmd
expect "^browser: ui2 find $first\$" "⌘F didn't reopen Find"
send type needle
expect "^browser: find $first open 1 of 1 needle\$" "Find didn't highlight the partial query"
send type zz
expect "^browser: find $first open .* of 0 needlezz\$" "the full query should have no matches"
send key escape
expect "^browser: find $first closed\$" "Escape didn't close Find after a partial match"
send type x
expect '^browser: title [0-9]* value abcxde$' "Find lost the caret after a temporary match"
exec 3>&-
quit
echo "ok: typing resumes at the same caret after Find misses, including after a partial match."
