#!/bin/sh
set -e
export BROWSER_DISPLAY="${BROWSER_DISPLAY:-builtin}"
export BROWSER_ONBOARDING=skip
export BROWSER_SPACE_HEADER=shown
export BROWSER_STACK_TRACES=off
export BROWSER_CHECK=1
cd "$(dirname "$0")" || {
  echo "FAIL: the check couldn't go into $(dirname "$0"), as cd's line above says" >&2
  exit 1
}
runs_of() {
  grep '^# check\.sh runs this at [0-9]*\(, only when named\)\{0,1\}\.$' check/*.sh |
    sed -e 's|^check/\([^:]*\)\.sh:# check\.sh runs this at \([0-9]*\), only when named\.$|named \2 \1|' \
      -e 's|^check/\([^:]*\)\.sh:# check\.sh runs this at \([0-9]*\)\.$|default \2 \1|' |
    grep "^${1:-[a-z]*} " | sort -k1,1 -k2,2n -k3,3 | cut -d' ' -f3 | tr '\n' ' '
}
if [ "${1:-}" = --runs ]; then
  echo $(runs_of "${2:-}")
  exit 0
fi
if [ "$(uname)" = Linux ] && [ -z "${BROWSER_HEADLESS:-}" ]; then
  if [ -n "${BROWSER_XVFB:-}" ]; then
    # shellcheck disable=SC2016
    exec xvfb-run -a -s "-screen 0 1280x800x24" sh -c '
      ready=$(mktemp -u)
      if [ "$BROWSER_XVFB" = kwin ]; then
        # With OpenGL in Mesa'"'"'s software driver, which KWin composites with only when told to,
        # and its blur, which it leaves off there unless its config turns it on. Ready once the blur
        # names its property on the root window (#2134).
        config=$(mktemp -d)
        printf "[Plugins]\nblurEnabled=true\n" > "$config/kwinrc"
        XDG_CONFIG_HOME=$config KWIN_COMPOSE=O2 dbus-run-session -- kwin_x11 > "$ready.log" 2>&1 &
        tries=0
        until xprop -root _KDE_NET_WM_BLUR_BEHIND_REGION 2> /dev/null |
          grep -q "^_KDE_NET_WM_BLUR_BEHIND_REGION("; do
          tries=$((tries + 1))
          if ! kill -0 $! 2> /dev/null || [ "$tries" -gt 600 ]; then
            echo "kwin: no blur; the effects it says on the root window:" >&2
            xprop -root | grep "^_KDE" >&2
            cat "$ready.log" >&2
            exit 1
          fi
          sleep 0.1
        done
      else
        openbox --config-file "$PWD/check/openbox.xml" --startup "touch $ready" &
        while [ ! -e "$ready" ]; do
          kill -0 $! 2> /dev/null || { echo "openbox exited" >&2; exit 1; }
          sleep 0.1
        done
        rm -f "$ready"
      fi
      # The real pointer starts mid-screen, over the app, where the X server tells GPUI it left as
      # the page views of Chromium change under it, mid-drag too. The driver sends a pointer of its
      # own, so the real one waits in the corner the window leaves.
      xdotool mousemove 1279 799
      exec env BROWSER_HEADLESS=xvfb ./check.sh "$@"' sh "$@"
  fi
  [ "${BROWSER_WAYLAND:-}" != mutter ] || exec ../tools/headless-mutter.sh ./check.sh "$@"
  [ -z "${BROWSER_WAYLAND:-}" ] || exec ../tools/headless.sh --run ./check.sh "$@"
  exec ../tools/headless.sh --x11 --run ./check.sh "$@"
fi
runs=$(runs_of default)
named=$(runs_of named)
for run in "$@"; do
  case " $runs $named " in
    *" $run "*) ;;
    *) echo "FAIL: there's no run $run. The runs: $runs $named" >&2; exit 1 ;;
  esac
done
case "$(uname)" in MINGW* | MSYS*) git_bash=git-bash ;; *) git_bash= ;; esac
for file in lib site ilo-server webstore $git_bash ${*:-$runs}; do
  why=$(sh -n "check/$file.sh" 2>&1) || {
    echo "FAIL: check/$file.sh doesn't parse: $why" >&2
    exit 1
  }
done
if [ -z "${CHECK_LEFT:-}" ]; then
  CHECK_LEFT=$(mktemp 2>&1) || {
    echo "FAIL: the check couldn't make its note of the runs left: $CHECK_LEFT" >&2
    exit 1
  }
  export CHECK_LEFT
  trap 'pkill -P $$ 2> /dev/null || true; wait 2> /dev/null || true; rm -f "$CHECK_LEFT"' EXIT
  while :; do
    ./check.sh "$@"
    runs_left=$(cat "$CHECK_LEFT")
    [ -n "$runs_left" ] || break
    # shellcheck disable=SC2086
    set -- $runs_left
    export CHECK_GOES_ON=1
  done
  exit 0
fi
out=build/check
windows() {
  case "$(uname)" in MINGW* | MSYS*) return 0 ;; esac
  return 1
}
app_path() {
  if windows; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}
native_path() {
  if windows; then cygpath -w "$1"; else printf '%s\n' "$1"; fi
}
if windows; then
  . check/git-bash.sh
  app="$PWD/build/Browser"
  browser=windows_browser
  procs="$(cygpath -m "$app/chrome.exe")"
elif [ -n "${BROWSER_FLATPAK:-}" ]; then
  app=/app/ilo
  flatpak_browser() {
    set -- app.woven.browser "$@"
    for name in $(env | sed -n 's/^\(BROWSER_[A-Z0-9_]*\)=.*/\1/p'); do
      eval "set -- \"--env=$name=\${$name}\" \"\$@\""
    done
    dir=${BROWSER_PROFILE_DIR:-$profile_dir}
    count_off "$dir"
    [ -z "${SWAYSOCK:-}" ] || set -- "--filesystem=$SWAYSOCK" "--env=SWAYSOCK=$SWAYSOCK" "$@"
    exec flatpak run --cwd="$PWD" --filesystem="$PWD" --filesystem="$dir:create" \
      --env=BROWSER_PROFILE_DIR="$dir" "$@"
  }
  browser=flatpak_browser
  procs="$app/chrome"
elif [ "$(uname)" = Linux ]; then
  app="$PWD/build/Browser"
  browser="$app/chrome"
  procs="$app/chrome"
elif [ -n "${CHECK_APP:-}" ]; then
  if [ -z "${GITHUB_ACTIONS:-}" ]; then
    echo "FAIL: CHECK_APP runs only on CI (GITHUB_ACTIONS): a release would use this Mac's Keychain and settings" >&2
    exit 1
  fi
  app=$CHECK_APP
  executable=$(plutil -extract CFBundleExecutable raw -o - "$app/Contents/Info.plist" 2>&1) || {
    echo "FAIL: CHECK_APP's Info.plist names no executable: $executable" >&2
    exit 1
  }
  browser="$app/Contents/MacOS/$executable"
  procs="$app/Contents"
else
  app="$PWD/build/Browser.app"
  browser="$app/Contents/MacOS/Browser"
  procs="$app/Contents"
fi
if [ -n "${CHECK_GOES_ON:-}" ]; then
  for _ in $(seq 200); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.1
  done
fi
if pgrep -f "$procs" > /dev/null; then
  echo "FAIL: Browser is already running. Quit it first." >&2
  exit 1
fi
[ -n "${CHECK_GOES_ON:-}" ] ||
  said=$(rm -rf "$out" 2>&1) || { echo "FAIL: couldn't empty $out: $said" >&2; exit 1; }
said=$(mkdir -p "$out/downloads" 2>&1) || { echo "FAIL: couldn't make $out: $said" >&2; exit 1; }
check_profile_dir="$PWD/build/check-profile"
saved="$check_profile_dir/Spaces.json"
launch_frame="$check_profile_dir/launch-frame"
. check/lib.sh
trap cleanup EXIT
setup_failed() {
  failed=1
  echo "FAIL: $run didn't start: $1 failed${2:+: $2}" >&2
  exit 1
}
setup_step() {
  setup_what=$1
  shift
  said=$("$@" 2>&1) || setup_failed "$setup_what" "$said"
  [ -z "$said" ] || printf '%s\n' "$said" >&2
}
if [ "$(uname)" = Darwin ] && [ "$(sysctl -n kern.hv_vmm_present)" = 1 ]; then
  said=$(cat "$appearance_note" 2> /dev/null) || said=
  if [ "$said" != true ] && [ "$said" != false ]; then
    said=$(dark_mode_now 2>&1) && { [ "$said" = true ] || [ "$said" = false ]; } || {
      failed=1
      echo "FAIL: the check couldn't read the Mac's appearance: $said" >&2
      exit 1
    }
  fi
  dark_mode=$said
  said=$(switch_appearance true 2>&1) || {
    failed=1
    echo "FAIL: the check couldn't turn the Mac dark: $said" >&2
    exit 1
  }
fi
said=$({ rm -f "$out/drive" && mkfifo "$out/drive"; } 2>&1) || {
  failed=1
  echo "FAIL: the check couldn't make the drivers' pipe: $said" >&2
  exit 1
}
runs_left=
for run in ${*:-$runs}; do
  runs_left="$runs_left$run "
done
for run in ${*:-$runs}; do
  runs_left=${runs_left#* }
  { printf '%s\n' "$runs_left" > "$CHECK_LEFT"; } 2> /dev/null ||
    setup_failed "noting the runs left in $CHECK_LEFT"
  for _ in $(seq 200); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.1
  done
  ! pgrep -f "$procs" > /dev/null || fail "the app from the run before $run is still running"
  setup_step "removing the last run's pipes" \
    find "$out" -maxdepth 1 -type p ! -name drive -exec rm -f {} +
  profile_dir=$check_profile_dir
  setup_step "emptying its profile" rm -rf "$profile_dir"
  setup_step "making its profile" mkdir -p "$profile_dir/Default"
  said=$(native_path "$profile_dir" 2>&1) || setup_failed "naming its profile's path" "$said"
  BROWSER_PROFILE_DIR=$said
  export BROWSER_PROFILE_DIR
  events_stem="$PWD/$out/events-$run"
  drive_events=
  logged_driver=
  said=$(native_path "$events_stem" 2>&1) || setup_failed "naming its events' path" "$said"
  BROWSER_DRIVE_EVENTS=$said
  export BROWSER_DRIVE_EVENTS
  saved="$profile_dir/Spaces.json"
  launch_frame="$profile_dir/launch-frame"
  prefs="$profile_dir/Default/Preferences"
  setup_step "writing its Preferences" python3 -I -c '
import json, sys
prefs = {"devtools": {"preferences": {"currentDockState": "\"right\""}},
         "download": {"default_directory": sys.argv[2]}}
with open(sys.argv[1], "w", encoding="utf-8") as f:
    json.dump(prefs, f)
' "$prefs" "$(native_path "$PWD/$out/downloads")"
  checksh_site_was="${site:-} ${port:-}"
  . "check/$run.sh"
  counted_nowhere
  if [ "${site:-} ${port:-}" != "$checksh_site_was" ] &&
    { [ "$checksh_site_was" != " " ] || [ -z "${server:-}" ]; }; then
    fail "the $run run changed \$site or \$port, which the runs after it read: \"$checksh_site_was\" became \"${site:-} ${port:-}\""
  fi
  if windows && grep -q '^browser: gpui dropped ' "$log"; then
    fail "GPUI dropped updates that came during another: $(grep '^browser: gpui dropped ' "$log" |
      sort | uniq -c | tr -s ' ' | tr '\n' ',')"
  fi
done
rm -rf "$check_profile_dir"
