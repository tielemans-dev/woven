# check.sh runs this at 300.

if [ "$(uname)" = Linux ]; then
  screen_reader=Orca reader=../tools/atspi-tree.sh
  heading=heading button=button tab_group='page tab list' tab='page tab' shown=selected
  field=entry suggestion='list item' menu_role=menu menu_at=' menu "Menu"'
  submenu_role=menu menu_item='menu item' separator=separator
  dialog=dialog radio_group=panel radio='radio button' picked=checked
elif windows; then
  screen_reader=Narrator reader=../tools/uia-tree.sh
  heading=Text/heading button=Button/button tab_group=Tab/tablist tab=TabItem/tab shown=selected
  field=Edit/textbox suggestion=ListItem/ menu_role=Menu/menu menu_at=' Menu/menu "Menu"'
  submenu_role=Menu/menu menu_item=MenuItem/menuitem separator=Separator/separator
  dialog=Window/dialog radio_group=Group/radiogroup radio=RadioButton/radio picked=selected
else
  screen_reader=VoiceOver reader=../tools/ax-tree.sh
  heading=AXHeading/- button=AXButton/- tab_group=AXTabGroup/- tab=AXRadioButton/AXTabButton
  shown=value=1 field=AXTextField/- suggestion=AXStaticText/
  menu_role='AXMenu/[^ ]*' menu_at=' AXMenu/' submenu_role=AXMenu/- menu_item='AXMenuItem/[^ ]*'
  separator=AXSplitter/
  dialog=AXWindow/AXDialog radio_group=AXRadioGroup/- radio=AXRadioButton/- picked=value=1
fi
session=
a11y=
skipped=
if [ "$(uname)" = Linux ]; then
  started=$(dbus-daemon --session --fork --print-address=1 --print-pid=1 2> /dev/null | tr '\n' ' ')
  session=$(echo "$started" | cut -d' ' -f1)
  buses=$(echo "$started" | cut -d' ' -f2)
  [ -z "$session" ] || a11y=$(DBUS_SESSION_BUS_ADDRESS=$session busctl --user call \
    org.a11y.Bus /org/a11y/bus org.a11y.Bus GetAddress 2> /dev/null | sed -n 's/^s "\(.*\)"$/\1/p')
  registry=
  for each in /usr/libexec/at-spi2-registryd /usr/lib/at-spi2-registryd \
    /usr/lib/at-spi2-core/at-spi2-registryd; do
    [ -x "$each" ] && registry=$each && break
  done
  if [ -z "$a11y" ] || [ -z "$registry" ]; then
    skipped="no AT-SPI bus answers, as dbus-daemon or at-spi2-core isn't installed"
  else
    AT_SPI_BUS_ADDRESS=$a11y "$registry" > "$out/access-registry.log" 2>&1 &
    buses="$buses $!"
    for _ in $(seq 50); do
      busctl --address="$a11y" status org.a11y.atspi.Registry > /dev/null 2>&1 && break
      sleep 0.1
    done
    DBUS_SESSION_BUS_ADDRESS=$session busctl --user set-property org.a11y.Bus /org/a11y/bus \
      org.a11y.Status IsEnabled b true || skipped="AT-SPI's bus didn't turn on"
  fi
fi
read_tree() {
  if windows; then
    "$reader" "$(cat "/proc/$pid/winpid")" "$1"
  else
    AT_SPI_BUS_ADDRESS=$a11y "$reader" "$pid" "$1"
  fi
}

page='data:text/html,<title>Docs</title><p>A page for VoiceOver to find in the sidebar.'
log="$out/access.log"
step=0
rm -f "$saved" "$launch_frame"
if [ -n "$session" ]; then
  DBUS_SESSION_BUS_ADDRESS=$session BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" \
    < "$out/drive" > "$log" 2>&1 &
else
  BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
fi
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* Docs$' || fail "the page didn't draw its title"
a=$(today)
under() {
  awk -v at="$1" 'found && $1 <= depth { exit } found { print }
    !found && index($0, at) { found = 1; depth = $1 }' "$2"
}

tree="$out/access-sidebar.txt"
if [ -n "$skipped" ]; then
  echo "accessibility: skipped, $skipped" > "$tree"
else
  read_tree "$tab_group \"Today\"" > "$tree"
fi
if grep -q '^accessibility: skipped' "$tree"; then
  exec 3>&-
  quit
  echo "skip: access. Nothing read ilo's tree: $(sed -n 's/^accessibility: skipped, //p' "$tree")."
else
  if [ "$(uname)" = Linux ]; then
    # AT-SPI's focused state: a reader is in ilo's tree only while ilo's window takes the keys,
    # and in the page's, Chromium's, while the page does (#3226).
    focused_lines() {
      for _ in $(seq 50); do
        read_tree "" > "$2"
        [ "$(grep -c ' focused\( \|$\)' "$2")" = "$1" ] && return 0
        sleep 0.1
      done
      return 1
    }
    focused_lines 0 "$out/access-focus-page.txt" ||
      fail "with the page's keyboard, $screen_reader hears a node of ilo's window as focused: $out/access-focus-page.txt"
    send key f6
    expect '^browser: sidebar keyed ' "F6 with the page focused didn't give the sidebar the keyboard"
    keyed="$out/access-focus-sidebar.txt"
    focused_lines 1 "$keyed" ||
      fail "with the sidebar's keyboard, $screen_reader doesn't hear one node of ilo's window as focused: $keyed"
    awk '$1 == 0 { window = $0 } / focused( |$)/ { print window; exit }' "$keyed" | grep -q ' active' ||
      fail "the node $screen_reader hears as focused isn't in the active window: $keyed"
    send click $page_point
    focused_lines 0 "$out/access-focus-back.txt" ||
      fail "a click in the page didn't take $screen_reader's focus out of ilo's window: $out/access-focus-back.txt"
  fi
  grep -q " $heading \"[^\"]*\" id=space-name\$" "$tree" ||
    fail "the Space's name isn't a heading: $tree"
  grep -q " $button \"New Tab\".* id=new-tab\$" "$tree" || fail "New Tab isn't a button: $tree"
  under "$tab_group \"Today\"" "$tree" | grep -q " $tab \"Docs\" $shown id=tab-$a\$" ||
    fail "the tab shown isn't the selected tab Docs in Today: $tree"
  [ "$(grep -n 'id=new-tab$' "$tree" | cut -d: -f1)" -lt \
    "$(grep -n "$tab_group \"Today\"" "$tree" | cut -d: -f1)" ] ||
    fail "New Tab doesn't come before Today: $tree"

  send click $page_point
  if [ "$active" != 1 ]; then
    exec 3>&-
    quit
    echo "skip: access's command bar. Browser wasn't the active app, so ⌘T would go elsewhere. The sidebar's tree: $tree"
  else
    send key t cmd
    bar_shown "⌘T didn't open the command bar"
    send type docs
    expect '^browser: command bar suggestions "docs"' "the command bar didn't suggest for \"docs\""
    bar="$out/access-bar.txt"
    read_tree '"Suggestions"' > "$bar"
    grep -q " $field \"Search or enter address\" value=docs" "$bar" ||
      fail "the command bar's field isn't a text field with what was typed: $bar"
    rows=$(under '"Suggestions"' "$bar")
    [ "$(echo "$rows" | grep -c " $suggestion")" -ge 2 ] ||
      fail "the command bar doesn't list two suggestions: $bar"
    echo "$rows" | grep " $suggestion" | head -1 | grep -q ' selected' ||
      fail "the first suggestion isn't selected: $bar"
    send key down
    expect '^browser: command bar selected ' "↓ didn't select the next suggestion"
    moved="$out/access-bar-down.txt"
    read_tree '"Suggestions"' > "$moved"
    under '"Suggestions"' "$moved" | grep " $suggestion" | sed -n 2p | grep -q ' selected' ||
      fail "↓ didn't move the selected suggestion: $moved"
    send key f10 shift
    expect '^browser: menu shown Cut[^,]*, Copy[^,]*, Paste, ' "⇧F10 didn't open the field's menu"
    expect '^browser: menu highlights \(Cut\|Paste\) at ' \
      "the field's menu from ⇧F10 didn't highlight its first item"
    expect '^browser: menu window at ' "the field's menu didn't take the keyboard"
    send key escape
    expect '^browser: menu closed$' "escape didn't close the field's menu"
    no_event ui overlay.hidden command-bar || fail "escape in the field's menu closed the bar"
    send key escape
    bar_hidden "escape didn't close the command bar"

    post rightclick $(row 0)
    expect "^browser: menu shown $(cased 'Copy Link, ')" "a right-click on the tab didn't show its menu"
    expect '^browser: menu window at ' "the tab's menu didn't open its window"
    size=$(grep '^browser: menu window at' "$log" | tail -1 | cut -d' ' -f6)
    menu="$out/access-menu.txt"
    read_tree '"Duplicate"' > "$menu"
    windows="$out/access-menu-windows.txt"
    if [ "$(uname)" = Linux ] || windows; then
      awk -v at="$menu_at" '$1 == 0 { window = $0 } index($0, at) { print window; exit }' \
        "$menu" > "$windows"
      grep -q ' active' "$windows" || fail "the tab's menu isn't in the active window: $menu"
    else
      ../tools/ax-windows.sh "$pid" > "$windows"
      sed -n '/^window server, front first:/{n;p;}' "$windows" | grep -q " $size\$" ||
        fail "the tab's menu, $size, isn't the app's window in front: $windows"
    fi
    rows=$(under "$menu_at" "$menu")
    grep -q " $menu_role \"Menu\"" "$menu" || fail "the tab's menu isn't a menu: $menu"
    echo "$rows" | grep -q " $menu_item \"Duplicate\"" || fail "Duplicate isn't a menu item: $menu"
    echo "$rows" | grep -q " $separator" || fail "the lines between groups aren't separators: $menu"
    echo "$rows" | grep -q " $menu_item \"Move to\" .*collapsed" ||
      fail "Move to doesn't say it opens a submenu: $menu"
    send key m
    expect '^browser: menu highlights Move to at ' "typing m didn't select Move to"
    send key right
    expect '^browser: menu submenu Move to shown at ' "→ didn't open Move to's submenu"
    submenu="$out/access-menu-submenu.txt"
    read_tree "$submenu_role \"Move to\"" > "$submenu"
    grep -q " $menu_item \"Move to\" .*expanded" "$submenu" ||
      fail "Move to doesn't say its submenu is open: $submenu"
    under " $submenu_role \"Move to\"" "$submenu" | grep -q " $menu_item \"New Space…\"" ||
      fail "Move to's submenu doesn't list New Space…: $submenu"
    send key escape
    send key escape
    expect '^browser: menu closed$' "escape didn't close the tab's menu"

    found="$out/access-find.txt"
    if windows; then
      echo "find bar: not read on Windows, where the find run isn't tried yet" > "$found"
    else
      send click $page_point
      send key f cmd
      send type VoiceOver
      expect '^browser: find bar drew "VoiceOver" 1/1$' "⌘F and typing didn't find VoiceOver on the page"
      read_tree '"Find Next"' > "$found"
      grep -q ' "Matches, 1 of 1"' "$found" || fail "the find bar's count isn't called Matches, 1 of 1: $found"
      for name in Previous Next Close; do
        grep -q " $button \"$name\"" "$found" || fail "the find bar's $name isn't a button: $found"
      done
      send key escape
      expect "^browser: find $a closed\$" "escape didn't close the find bar"
    fi

    settings="$out/access-settings.txt"
    send menu Settings…
    settings_on_general "Settings… didn't show Settings"
    settings_drew General
    read_tree '"Sections"' > "$settings"
    under "$tab_group \"Sections\"" "$settings" | grep -q " $tab \"General\" $shown" ||
      fail "Settings' General isn't the selected tab in its Sections: $settings"
    awk -v list="$tab_group \"Sections\"" -v about=" $tab \"About\"" '
      !found && index($0, list) { found = 1; depth = $1; next }
      found && $1 <= depth { ok = $1 == depth && index($0, about); exit }
      END { exit !ok }' "$settings" ||
      fail "Settings' About isn't a tab after its Sections, at their depth: $settings"
    grep -q " $button \"Chromium settings\"" "$settings" ||
      fail "Settings' Chromium settings isn't a button: $settings"
    links="$out/access-settings-links.txt"
    send clickkey $(drawn "toolbar Links")
    expect '^browser: settings tab Links$' "a click on Links didn't show its tab"
    settings_drew Links
    read_tree '"Add Rule"' > "$links"
    grep -q " $button \"Add Rule\"" "$links" || fail "Links' + isn't the button Add Rule: $links"
    grep -q ' "Everything else opens in"' "$links" ||
      fail "Links' pop-up for everything else isn't called by its row: $links"
    if grep -q '^browser: settings link remove 0 at ' "$log"; then
      grep -q " $button \"Remove Rule 1\"" "$links" ||
        fail "the first rule's trash isn't the button Remove Rule 1: $links"
      grep -q " $field \"Rule 1 Text\"" "$links" ||
        fail "the first rule's field isn't the text field Rule 1 Text: $links"
      for name in "Rule 1 Condition" "Rule 1 Space"; do
        grep -q " \"$name\"" "$links" || fail "the first rule's pop-up isn't called $name: $links"
      done
      rule_read=read
    fi
    sync="$out/access-settings-sync.txt"
    send clickkey $(drawn "toolbar Sync & Import")
    expect '^browser: settings tab Sync & Import$' "a click on Sync & Import didn't show its tab"
    settings_drew 'Sync & Import'
    await '^browser: settings sync \(sign-in\|sign-out\|cancel\) at ' ||
      fail "Sync drew none of Sign In, Sign Out and Cancel"
    if grep -q '^browser: settings sync sign-in at ' "$log"; then
      read_tree '"Sign In"' > "$sync"
      grep -q " $button \"Sign In\"" "$sync" || fail "Sync's Sign In isn't a button: $sync"
      grep -q " $button \"Change Server…\"" "$sync" ||
        fail "Sync's Change… isn't the button Change Server…: $sync"
    else
      read_tree '"Sign Out"' > "$sync"
      grep -q " $button \"Sign Out\"" "$sync" || fail "Sync's Sign Out isn't a button: $sync"
    fi
    import="$out/access-settings-import.txt"
    expect '^browser: import drawn list$' "Settings › Sync & Import didn't draw the import's list"
    read_tree '"Import a Bookmarks File…"' > "$import"
    for name in "Import a Bookmarks File…" "Import a Passwords File…"; do
      grep -q " $button \"$name\"" "$import" || fail "the import's $name isn't a button: $import"
    done
    browsers=$(sed -n 's/^browser: import found //p' "$log" | tail -1)
    old_ifs=$IFS
    IFS=,
    for name in $browsers; do
      name=${name# }
      grep -qF " $button \"Import from ${name}…\"" "$import" ||
        grep -qF " $button \"Import Again from ${name}…\"" "$import" ||
        fail "the import's button for $name doesn't say it imports from $name: $import"
    done
    IFS=$old_ifs
    about="$out/access-settings-about.txt"
    send clickkey $(drawn "toolbar About")
    expect '^browser: settings tab About$' "a click on About didn't show its tab"
    settings_drew About
    read_tree '"About"' > "$about"
    update=$(sed -n 's/^browser: settings update \([a-z]*\) at .*/\1/p' "$log" | tail -1)
    case $update in
    check) said="Check for Updates" ;;
    show) said="Show Update" ;;
    restart) said="Restart to Update" ;;
    *) said= ;;
    esac
    [ -z "$said" ] || read_tree "\"$said" > "$about"
    [ -z "$said" ] || grep -q " $button \"$said\( Again\)\{0,1\}\"" "$about" ||
      fail "About's update button isn't the button $said: $about"
    if grep -q '^browser: settings switch nightly builds at ' "$log"; then
      grep -q ' "Get nightly builds"' "$about" ||
        fail "About's nightly switch isn't called Get nightly builds: $about"
    fi
    echo "settings' sub-views: Links' rule ${rule_read:-not read, the profile has none}," \
      "Sync's $(grep -c ' "Sign In"\| "Sign Out"' "$sync") account button," \
      "the import's files and browsers: ${browsers:-none found}," \
      "About's update button: ${said:-none drawn}, nightly switch:" \
      "$(grep -q ' "Get nightly builds"' "$about" && echo read || echo none drawn)"
    send key w cmd
    expect '^browser: settings hidden$' "⌘W didn't hide Settings"
    exec 3>&-
    quit
    echo "ok: $screen_reader reads the Space's name as a heading, the tab shown as the selected tab Docs in Today after New Tab, ⌘T's bar as a text field with its suggestions in a list whose selection ↓ moves, ⇧F10's field menu on its first item, the tab's menu, in front, as a menu with its items, separators and a submenu → opens, the find bar's named buttons and its Matches, Settings' sections as tabs with Chromium settings a button, and its sub-views' controls by name: Links' Add Rule and pop-ups, Sync's account buttons, the import's files and browsers, and About's update button and nightly switch where drawn. Trees: $tree, $bar, $moved, $menu, $submenu, $windows, $found, $settings, $links, $sync, $import, $about"
  fi
fi
if ! grep -q '^accessibility: skipped' "$tree"; then
  log="$out/access-onboarding.log"
  step=0
  rm -f "$saved" "$profile_dir/Account"
  rm -rf "$out/access-home"
  mkdir -p "$out/access-home"
  home=$out/access-home
  ! windows || home=$(cygpath -w "$home")
  if [ -n "$session" ]; then
    DBUS_SESSION_BUS_ADDRESS=$session BROWSER_IMPORT_HOME="$home" BROWSER_DRIVE=1 \
      BROWSER_ONBOARDING=light "$browser" < "$out/drive" > "$log" 2>&1 &
  else
    BROWSER_IMPORT_HOME="$home" BROWSER_DRIVE=1 BROWSER_ONBOARDING=light "$browser" \
      < "$out/drive" > "$log" 2>&1 &
  fi
  pid=$!
  exec 3> "$out/drive"
  await '^browser: onboarding started$' || fail "the onboarding didn't start"
  first_step=$(onboarding_steps | cut -d' ' -f1)
  step_settled "$first_step" "the onboarding's first step, $first_step, didn't draw"
  case $first_step in
    1) title=$product main=Continue ;;
    2) title="Your assistants" main= ;;
    4) title="Your first Space" main=Next ;;
    *) fail "the onboarding's first step was $first_step, which an empty home can't make" ;;
  esac
  intro="$out/access-first-step.txt"
  read_tree "$dialog \"$title\"" > "$intro"
  grep -q " $dialog \"$title\"" "$intro" ||
    fail "the first step, $first_step, isn't a dialog called by its title, $title: $intro"
  [ -z "$main" ] || grep -q " $button \"$main\"" "$intro" ||
    fail "the first step's $main isn't a button: $intro"
  [ "$first_step" != 1 ] || grep -q " $button \"Not Now\"" "$intro" ||
    fail "the Welcome's Not Now isn't a button: $intro"
  walk_steps 4
  colour="$out/access-colour.txt"
  read_tree "$radio_group \"Palettes\"" > "$colour"
  grep -q " $dialog \"Your first Space\"" "$colour" ||
    fail "Your first Space isn't a dialog called by its title: $colour"
  [ "$(grep -c " $dialog \"" "$colour")" = 1 ] ||
    fail "the step it left is still a dialog: $colour"
  grep -q " $button \"Next\"" "$colour" || fail "Next isn't a button: $colour"
  ! grep -q " $button \"Skip\"" "$colour" || fail "Your first Space has a Skip, which it never shows: $colour"
  palettes=$(under "$radio_group \"Palettes\"" "$colour" | grep " $radio \"[^\"]" || true)
  [ "$(echo "$palettes" | grep -c .)" -ge 2 ] || fail "the palettes aren't radio buttons in Palettes: $colour"
  echo "$palettes" | grep -q " $radio \"Dusk\" $picked" ||
    fail "the drawn palette, Dusk, isn't read as picked: $colour"
  next=$(echo "$palettes" | grep -A1 " $radio \"Dusk\"" | sed -n '2s/^[^"]*"\([^"]*\)".*/\1/p')
  [ -n "$next" ] || fail "no palette after Dusk: $colour"
  send key right
  picked_tree="$out/access-colour-picked.txt"
  read_tree "$radio \"$next\" $picked" > "$picked_tree"
  grep -q " $radio \"$next\" $picked" "$picked_tree" ||
    fail "→ didn't read as picking the palette after Dusk, $next: $picked_tree"
  exec 3>&-
  quit
  echo "ok: $screen_reader reads the onboarding's first step, $first_step, as a dialog called by its title, $title${main:+, with its $main button}, Your first Space as a dialog called by its title with Next and no Skip, and its $(echo "$palettes" | grep -c .) palettes as radio buttons in Palettes, $next picked by →. Trees: $intro, $colour, $picked_tree"
fi
[ -z "${buses:-}" ] || kill $buses 2> /dev/null || true
buses=
