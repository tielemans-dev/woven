# check.sh runs this at 370.

passkeys_check() {
  serve
  printf '%s' '<title>loading</title>
<script>
const bytes = n => crypto.getRandomValues(new Uint8Array(n));
let passkey;
const run = async key => {
  try {
    if (key == "r") {
      document.title = "registering";
      passkey = (await navigator.credentials.create({ publicKey: {
        rp: { id: "localhost", name: "Check" },
        user: { id: new Uint8Array(16), name: "ada@check.test", displayName: "Ada" },
        challenge: bytes(32),
        pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        authenticatorSelection: { residentKey: "required", userVerification: "preferred" },
      } })).rawId;
      document.title = "registered";
    } else if (key == "s") {
      document.title = "signing in";
      await navigator.credentials.get({ publicKey: {
        rpId: "localhost", challenge: bytes(32), userVerification: "preferred",
        allowCredentials: [{ type: "public-key", id: passkey }],
      } });
      document.title = "signed in";
    }
  } catch (error) {
    document.title = "failed " + error.name;
  }
};
onkeydown = e => e.metaKey || e.ctrlKey || e.altKey || run(e.key);
if (location.search == "?platform") {
  PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable()
    .then(available => document.title = "platform " + available);
} else {
  requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
}
</script>' > "$out/site/passkey.html"
  page="http://localhost:$port/passkey.html"
  log="$out/passkeys.log"
  cdp_log="$out/passkeys-cdp.log"
  step=0
  scratch=$(mktemp -d)
  mkdir "$scratch/profile"
  start_with_cdp "$page" "$scratch/profile" /passkey.html
  echo authenticator >&5
  await_load
  tab=$(today | cut -d' ' -f1)
  await "^browser: title $tab ready\$" || fail "the passkey page didn't draw"
  for _ in $(seq 100); do
    grep -q '^cdp: authenticator ready$' "$cdp_log" && break
    kill -0 "$helper" 2>/dev/null || fail "cdp.py stopped: $(tail -3 "$cdp_log")"
    sleep 0.1
  done
  grep -q '^cdp: authenticator ready$' "$cdp_log" ||
    fail "DevTools gave the page no virtual authenticator: $(tail -3 "$cdp_log")"
  send click $page_point
  send layout
  children=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: layout child' || true)
  if [ "$active" != 1 ]; then
    quit
    exec 5>&-
    echo "skip: passkeys. Browser wasn't the active app, so the page didn't get its keys."
  else
    ceremony() {
      for _ in $(seq 100); do
        none_since "^browser: title $tab $1\$" || { grep -q "^cdp: $2\$" "$cdp_log" && return 0; }
        sleep 0.1
      done
      ../tools/window-screenshot.sh "$pid" "$out/passkeys-stuck.png" all || true
      title=$(grep "^browser: title $tab " "$log" | tail -1 | cut -d' ' -f4-)
      fail "$3, its title $title, the keyboard in $sent_key on $sent_focus as the key went:" \
        "$out/passkeys-stuck.png"
    }
    page_has_keyboard() {
      for _ in $(seq 100); do
        send layout
        now=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: layout child' ||
          true)
        [ "$now" -le "$children" ] && [ "$key" = BrowserCoreNSWindow ] &&
          [ "$focus" = RenderWidgetHostViewCocoa ] && return 0
        sleep 0.1
      done
      ../tools/window-screenshot.sh "$pid" "$out/passkeys-stuck.png" all || true
      fail "after $1, Chrome's dialog didn't give the page back the keyboard: $now child windows" \
        "where there were $children, the keyboard in $key on $focus: $out/passkeys-stuck.png"
    }
    page_key() {
      send key "$1"
      sent_key=$key
      sent_focus=$focus
    }
    page_key r
    ceremony registered "credential added" "the page didn't register a passkey"
    page_has_keyboard registering
    page_key s
    ceremony "signed in" "credential asserted" "the page didn't sign in with its passkey"
    page_has_keyboard "signing in"
    echo "presence 0" >&5
    for _ in $(seq 100); do
      grep -q '^cdp: presence 0$' "$cdp_log" && break
      sleep 0.1
    done
    grep -q '^cdp: presence 0$' "$cdp_log" || fail "cdp.py didn't stop the key's touches"
    send key s
    expect "^browser: title $tab signing in\$" "\"s\" didn't start signing in again"
    if [ "$(uname)" != Linux ]; then
      for _ in $(seq 100); do
        send layout
        [ "$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: layout child')" \
          -gt "$children" ] && break
        sleep 0.1
      done
      lines=$(sed -n "/^browser: drive $step: /,\$p" "$log")
      dialog=$(echo "$lines" | grep '^browser: layout child' | sed -n "$((children + 1))p" |
        sed 's/^browser: layout child //')
      ../tools/window-screenshot.sh "$pid" "$out/passkeys-dialog.png" all ||
        fail "no window to capture"
      [ -n "$dialog" ] ||
        fail "signing in, Chrome's passkey dialog wasn't a child window: $out/passkeys-dialog.png"
      view=$(echo "$lines" | grep -m1 '^browser: layout content' |
        sed -n 's/.*, WebContentsViewCocoa \([0-9-]*\),[0-9-]* \([0-9]*\)x.*/\1 \2/p')
      [ -n "$view" ] || fail "the layout had no page view under Chrome's passkey dialog"
      x=${dialog%%,*}
      width=${dialog#* }
      width=${width%%x*}
      offset=$(((2 * x + width) - (2 * ${view% *} + ${view#* })))
      [ "$offset" -ge -2 ] && [ "$offset" -le 2 ] ||
        fail "Chrome's passkey dialog at $dialog isn't centred across the page at $view (#611)"
    else
      ../tools/window-screenshot.sh "$pid" "$out/passkeys-dialog.png" ||
        fail "no window to capture"
      dialog= view=
      if windows; then
        echo "skip: passkeys' dialog placement. Only the Mac's run measures it so far."
      else
        echo "skip: passkeys' dialog placement. On Linux Chrome draws the dialog in its own window," \
          "where the X server can't find it."
      fi
    fi
    if [ "$(uname)" = Darwin ] && [ -n "$dialog" ]; then
      send state
      if [ "$key" != NativeWidgetMacNSWindow ]; then
        dialog_y=${dialog#*,}
        send click $((x + width / 2)) $((${dialog_y%% *} + 8))
        [ "$key" = NativeWidgetMacNSWindow ] ||
          fail "a click on Chrome's passkey dialog at $dialog didn't give it the keyboard: $key, $focus"
      fi
      from=$step
      for press in first second; do
        send key t cmd
        bar_shown "the $press ⌘T over Chrome's passkey dialog didn't open the command bar"
        send key escape
        bar_hidden "escape didn't close the command bar the $press ⌘T over Chrome's passkey dialog opened"
        send state
        [ "$key" = NativeWidgetMacNSWindow ] ||
          fail "the command bar closing over Chrome's passkey dialog gave the keyboard to $key, on" \
            "$focus, not back to the dialog"
      done
      none_since "^browser: title $tab failed " "$from" ||
        fail "the keys over Chrome's passkey dialog reached the page, failing its request"
    elif [ "$(uname)" != Darwin ]; then
      echo "skip: ⌘T and escape over Chrome's passkey dialog: a click on the dialog's edge gives it the keyboard first, and only the Mac's run finds where the dialog is."
    fi
    send key escape
    if [ -z "$dialog" ]; then
      from=$step
      for _ in $(seq 100); do
        sed -n "/^browser: drive $from: /,\$p" "$log" | grep -q "^browser: title $tab failed " && break
        sleep 0.1
        send key escape
      done
    fi
    expect "^browser: title $tab failed NotAllowedError\$" \
      "escape didn't close Chrome's passkey dialog and fail the page's request"
    said=
    if [ "$(uname)" = Darwin ]; then
      app=${browser%/Contents/MacOS/*}
      group=$(codesign -d --entitlements - --xml "$app" 2>/dev/null |
        grep -o '<string>[^<]*\.webauthn</string>' | head -1 | sed 's/<[^>]*>//g' || true)
      send key t cmd
      bar_shown "⌘T didn't open the command bar"
      send type "localhost:$port/passkey.html?platform"
      send key return
      bar_hidden "going to the passkey page's ?platform didn't close the command bar"
      await "^browser: title [0-9]* platform \(true\|false\)\$" ||
        fail "the page didn't hear whether the Mac has an authenticator of its own"
      platform=$(grep '^browser: title [0-9]* platform ' "$log" | tail -1 | cut -d' ' -f5)
      unavailable='Touch ID authenticator unavailable because keychain-access-group entitlement is missing or incorrect. Expected value: '
      expected=$(grep -o "$unavailable.*" "$log" | tail -1 | sed "s/^$unavailable//" | tr -d '\r')
      if [ -z "$group" ]; then
        case $expected in
          .?*.webauthn) ;;
          *) fail "with no keychain group for passkeys in its signature, the Touch ID authenticator" \
            "didn't say it wanted the engine's own, with no team, but \"${expected:-nothing}\"" ;;
        esac
        [ "$platform" = false ] ||
          fail "with no keychain group for passkeys, the page heard the Mac has an authenticator"
      else
        [ -z "$expected" ] ||
          fail "signed with $group, the Touch ID authenticator still wanted $expected"
      fi
      send key w cmd
      used="the engine's own, $expected"
      [ -z "$group" ] || used=$group
      said="; asked on its own, the Mac's authenticator answered $platform, its keychain group $used"
    fi
    quit
    exec 5>&-
    echo "ok: a local page registered a passkey on a virtual security key and signed in with it," \
      "and untouched, the key left Chrome's dialog up${dialog:+, a child window at $dialog centred}" \
      "${view:+across the page at $view,} which escape closed$said. Window: $out/passkeys-dialog.png"
  fi
  kill "$helper" 2>/dev/null || true
  helper=
  rm -rf "$scratch"
  scratch=
}
passkeys_check
