#!/bin/bash
set -euo pipefail
[ $# -gt 0 ] || { echo "usage: $0 <program> [arguments...]" >&2; exit 2; }
command -v mutter >/dev/null || { echo "Needs mutter." >&2; exit 1; }
if [ -z "${HEADLESS_MUTTER_BUS:-}" ]; then
  exec env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u SWAYSOCK HEADLESS_MUTTER_BUS=1 \
    dbus-run-session -- "$0" "$@"
fi
: "${XDG_RUNTIME_DIR:?XDG_RUNTIME_DIR names a private directory}"
name=wayland-woven-mutter
log=$(mktemp)
mutter_pid=
cleanup() {
  [ -z "$mutter_pid" ] || kill "$mutter_pid" 2>/dev/null || true
  rm -f "$log"
}
trap cleanup EXIT
mutter --headless --wayland --no-x11 --virtual-monitor 1280x800 --wayland-display "$name" >"$log" 2>&1 &
mutter_pid=$!
for _ in $(seq 100); do
  [ -S "$XDG_RUNTIME_DIR/$name" ] && break
  kill -0 "$mutter_pid" 2>/dev/null || break
  sleep 0.1
done
[ -S "$XDG_RUNTIME_DIR/$name" ] || { cat "$log" >&2; echo "The session didn't come up." >&2; exit 1; }
status=0
env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE -u GDK_SCALE WAYLAND_DISPLAY="$name" \
  BROWSER_HEADLESS="$name" BROWSER_MUTTER=1 "$@" || status=$?
exit $status
