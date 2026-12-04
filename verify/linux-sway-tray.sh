#!/usr/bin/env bash
# Exercise Waybar on an isolated headless Sway compositor.
set -euo pipefail

if [[ $# -ne 2 || ( $2 != wayland && $2 != xwayland ) ]]; then
  echo "Usage: bash verify/linux-sway-tray.sh APP_BINARY wayland|xwayland" >&2
  exit 2
fi
app=$(realpath "$1")
backend=$2
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/runtime" "$scratch/profile" "$scratch/home"
chmod 700 "$scratch/runtime"
export XDG_RUNTIME_DIR="$scratch/runtime"
export HOME="$scratch/home"
export XDG_SESSION_TYPE=wayland
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_HEADLESS_OUTPUTS=1
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
mkdir "$scratch/profile/Demo"
printf '{"projects":[{"id":"demo","name":"Tray Link Demo","path":"%s","position":0}]}\n' \
  "$scratch/profile/Demo" > "$scratch/profile/config.json"
cat > "$scratch/sway.conf" <<'SWAY'
output HEADLESS-1 mode 1280x900
output * bg #253448 solid_color
default_border none
default_floating_border none
SWAY
if [[ $backend = xwayland ]]; then
  printf 'xwayland force\nexec printenv DISPLAY > "%s/xdisplay"\n' "$scratch" >> "$scratch/sway.conf"
else
  echo "xwayland disable" >> "$scratch/sway.conf"
fi
cat > "$scratch/waybar.json" <<'WAYBAR'
{"layer":"top","position":"top","height":32,"modules-left":["tray"],"tray":{"icon-size":22,"spacing":4}}
WAYBAR
cat > "$scratch/waybar.css" <<'STYLE'
* { min-height: 0; }
window#waybar { background: #181819; color: white; }
#tray { padding: 0 6px; }
STYLE
cat > "$scratch/click.py" <<'PYTHON'
from socket import AF_UNIX, SOCK_STREAM, socket
from struct import pack, unpack
from sys import argv
from time import sleep
with socket(AF_UNIX, SOCK_STREAM) as client:
    client.settimeout(3)
    client.connect(argv[1])
    rfb = client.makefile("rb")
    assert rfb.read(12) == b"RFB 003.008\n"
    client.sendall(b"RFB 003.008\n")
    assert 1 in rfb.read(rfb.read(1)[0])
    client.sendall(b"\x01")
    assert rfb.read(4) == b"\x00" * 4
    client.sendall(b"\x01")
    header = rfb.read(24)
    rfb.read(unpack("!I", header[20:24])[0])
    x, y, mask = map(int, argv[2:])
    for buttons in (0, mask, 0):
        client.sendall(pack("!BBHH", 5, buttons, x, y))
        sleep(0.08)
PYTHON

dbus-run-session -- bash -s -- "$app" "$scratch" "$backend" <<'SESSION'
set -euo pipefail
app=$1
scratch=$2
backend=$3
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT

wait_for() {
  local description=$1
  shift
  for ((try=0; try<55; try++)); do
    if "$@"; then return; fi
    sleep 0.2
  done
  echo "FAIL $description" >&2
  if [[ -n "${SWAYSOCK:-}" ]]; then
    swaymsg -t get_tree | jq -c '.. | objects | select(.app_id? != null) | {name,app_id,focused,visible,rect}' >&2
    if [[ -n "${TRAY_LINK_WAYLAND_SCREENSHOT:-}" ]]; then
      grim "$TRAY_LINK_WAYLAND_SCREENSHOT" || true
    fi
  fi
  cat "$scratch"/{sway,waybar,wayvnc,foot,app}.log >&2 2>/dev/null || true
  return 1
}

sway -c "$scratch/sway.conf" >"$scratch/sway.log" 2>&1 &
pids+=("$!")
compositor() {
  shopt -s nullglob
  local sockets=("$XDG_RUNTIME_DIR"/sway-ipc.*.sock) displays=("$XDG_RUNTIME_DIR"/wayland-*)
  if [[ -S ${sockets[0]:-} && -S ${displays[0]:-} ]]; then
    export SWAYSOCK=${sockets[0]} WAYLAND_DISPLAY=${displays[0]##*/}
  else
    return 1
  fi
}
wait_for "Sway did not start" compositor
if [[ $backend = xwayland ]]; then
  wait_for "Xwayland did not start" test -s "$scratch/xdisplay"
  export DISPLAY
  DISPLAY=$(cat "$scratch/xdisplay")
fi
dbus-update-activation-environment WAYLAND_DISPLAY SWAYSOCK XDG_CURRENT_DESKTOP=sway
swaymsg -t get_outputs | jq -c '.[] | {name,rect,active}'
waybar --config "$scratch/waybar.json" --style "$scratch/waybar.css" >"$scratch/waybar.log" 2>&1 &
pids+=("$!")
foot -a tray-test-outside /bin/sleep 180 >"$scratch/foot.log" 2>&1 &
pids+=("$!")
wayvnc --unix-socket "$scratch/pointer.sock" >"$scratch/wayvnc.log" 2>&1 &
pids+=("$!")
wait_for "WayVNC did not initialize the virtual pointer" test -S "$scratch/pointer.sock"

node() {
  swaymsg -t get_tree | jq -ec --arg id "$1" \
    '.. | objects | select(.app_id? == $id or .name? == $id) | {name,app_id,shell,focused,visible,rect}'
}
outside() { node tray-test-outside | jq -e '.focused' >/dev/null; }
popover() { node 'Tray Link' | jq -e '.visible and .focused' >/dev/null; }
hidden() { ! node 'Tray Link' >/dev/null; }
rendered() {
  local region colors
  region=$(node 'Tray Link' | jq -r '.rect | "\(.x),\(.y) \(.width)x\(.height)"') || return 1
  colors=$(grim -g "$region" - | convert png:- -format '%k' info: 2>/dev/null) || return 1
  [[ "$colors" =~ ^[0-9]+$ ]] && ((colors > 10))
}
has_tray_icon() {
  gdbus call --session --dest org.kde.StatusNotifierWatcher \
    --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get \
    org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems 2>/dev/null | grep -q "'"
}
click() {
  python3 "$scratch/click.py" "$scratch/pointer.sock" "$1" "$2" "${3:-1}"
}
wait_for "the outside app did not take focus" outside
gdk_backend=wayland
if [[ $backend = xwayland ]]; then gdk_backend=x11; fi
GDK_BACKEND="$gdk_backend" "$app" --autostart >"$scratch/app.log" 2>&1 &
pids+=("$!")
wait_for "Waybar did not receive the Tray Link icon" has_tray_icon
wait_for "startup showed a popover with --autostart" hidden
sleep 0.3
click 15 15
wait_for "the Waybar click did not show a focused popover" popover
wait_for "the popover did not render" rendered
node 'Tray Link'
if ! node 'Tray Link' | jq -e '.rect.width == 380' >/dev/null; then
  echo "FAIL Sway tiled the popover instead of preserving its 380px width" >&2
  exit 1
fi
if [[ -n "${TRAY_LINK_WAYLAND_SCREENSHOT:-}" ]]; then
  grim "$TRAY_LINK_WAYLAND_SCREENSHOT"
fi
click 15 15
wait_for "the Waybar click did not close the popover" hidden
sleep 0.45
click 15 15
wait_for "the Waybar click did not reopen a focused popover" popover
click 90 120
wait_for "clicking the outside app did not dismiss the popover" hidden
echo "PASS Waybar toggles a rendered, focused popover and clicking outside dismisses it"
click 15 15 4
sleep 0.45
click 65 70
settings() { node 'Settings' | jq -e '.visible and .focused' >/dev/null; }
wait_for "the Waybar context menu did not open focused Settings" settings
echo "PASS Waybar tray context menu opens Settings"
SESSION
