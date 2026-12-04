#!/usr/bin/env bash
# Drive a real Xfce status notifier panel in an isolated X11 session.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "Usage: bash verify/linux-tray-ui.sh APP_BINARY" >&2
  exit 2
fi

app=$(realpath "$1")
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/xfce/xfce4/xfconf/xfce-perchannel-xml" "$scratch/profile"
cat > "$scratch/xfce/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml" <<'PANEL'
<?xml version="1.0" encoding="UTF-8"?>
<channel name="xfce4-panel" version="1.0">
  <property name="configver" type="int" value="2"/>
  <property name="panels" type="array">
    <value type="int" value="1"/>
    <property name="panel-1" type="empty">
      <property name="position" type="string" value="p=6;x=0;y=0"/>
      <property name="length" type="uint" value="100"/>
      <property name="position-locked" type="bool" value="true"/>
      <property name="size" type="uint" value="30"/>
      <property name="plugin-ids" type="array"><value type="int" value="1"/></property>
    </property>
  </property>
  <property name="plugins" type="empty">
    <property name="plugin-1" type="string" value="systray"/>
  </property>
</channel>
PANEL

XDG_CONFIG_HOME="$scratch/xfce" dbus-run-session -- bash -s -- "$app" "$scratch" <<'SESSION'
set -euo pipefail
app=$1
scratch=$2
export TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile"
export WEBKIT_DISABLE_DMABUF_RENDERER=1
pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT

wait_for() {
  local description=$1
  shift
  for ((attempt=0; attempt<50; attempt++)); do
    if "$@"; then return; fi
    sleep 0.2
  done
  echo "FAIL $description" >&2
  if [[ -n "${DISPLAY:-}" ]]; then
    xdotool getactivewindow getwindowname >&2 || true
    if window=$(xdotool search --onlyvisible --name '^Tray Link$' | head -1) && [[ -n "$window" ]]; then
      xprop -id "$window" _NET_WM_USER_TIME _NET_WM_USER_TIME_WINDOW _NET_WM_STATE WM_HINTS >&2 || true
    fi
    cat "$scratch/app.log" >&2 || true
    xwininfo -root -tree >&2 || true
    if [[ -n "${TRAY_LINK_TRAY_SCREENSHOT:-}" ]]; then
      xwd -root -silent | convert xwd:- "$TRAY_LINK_TRAY_SCREENSHOT" || true
    fi
  fi
  return 1
}

Xvfb -displayfd 3 -screen 0 1280x900x24 3>"$scratch/display" >"$scratch/xvfb.log" 2>&1 &
pids+=("$!")
wait_for "Xvfb did not start" test -s "$scratch/display"
export DISPLAY=":$(cat "$scratch/display")"
dbus-update-activation-environment DISPLAY
openbox >"$scratch/openbox.log" 2>&1 &
pids+=("$!")
xfce4-panel >"$scratch/panel.log" 2>&1 &
pids+=("$!")

watcher() {
  gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher \
    --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher "$1" 2>/dev/null
}

wait_for "Xfce did not register its status notifier host" bash -c '
  gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher \
    --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher IsStatusNotifierHostRegistered |
    grep -q true
'
mkdir -p "$scratch/profile/Demo"
python3 - "$scratch/profile" <<'FIXTURE'
import json, sys
from pathlib import Path
profile = Path(sys.argv[1])
(profile / "config.json").write_text(json.dumps({"projects": [
    {"id":"demo","name":"Tray Link Demo","path":str(profile / "Demo"),"position":0}
]}))
FIXTURE
xmessage -geometry 250x150+80+120 -title "Outside Tray Link" "Outside the popover" &
pids+=("$!")
outside_focused() {
  [[ $(xdotool getactivewindow getwindowname 2>/dev/null) == "Outside Tray Link" ]]
}
wait_for "outside test window did not take focus" outside_focused
"$app" >"$scratch/app.log" 2>&1 &
pids+=("$!")
popover() { xdotool search --onlyvisible --name '^Tray Link$' >/dev/null 2>&1; }
hidden() { ! popover; }
focused() {
  [[ $(xdotool getactivewindow getwindowname 2>/dev/null) == "Tray Link" ]]
}
rendered() {
  local window colors
  window=$(xdotool search --onlyvisible --name '^Tray Link$' | head -1) || return 1
  colors=$(xwd -id "$window" -silent 2>/dev/null | convert xwd:- -format '%k' info: 2>/dev/null) || return 1
  [[ "$colors" =~ ^[0-9]+$ ]] && ((colors > 10))
}
item() {
  local reply
  reply=$(watcher RegisteredStatusNotifierItems) && [[ $reply == *"'"* ]]
}
wait_for "Tray Link did not register with the real panel" item
wait_for "initial popover was not displayed" popover
wait_for "initial popover did not take focus" focused
wait_for "the project view did not render inside the initially visible popover" rendered
xdotool mousemove 220 190 click 1
wait_for "clicking outside did not close the initial popover" hidden

xdotool mousemove 15 15 click 1
wait_for "left-clicking the panel icon did not open the popover" popover
wait_for "activation did not focus the popover" focused
xdotool mousemove 15 15 click 1
wait_for "a second tray click did not close the popover" hidden
xdotool mousemove 15 15 click 1
wait_for "a third tray click did not reopen the popover" popover
wait_for "the reopened popover did not take focus" focused
wait_for "the project view did not render after reopening" rendered
if [[ -n "${TRAY_LINK_TRAY_SCREENSHOT:-}" ]]; then
  xwd -root -silent | convert xwd:- "$TRAY_LINK_TRAY_SCREENSHOT"
fi
xdotool mousemove 220 190 click 1
wait_for "clicking outside did not dismiss the reopened popover" hidden
echo "PASS Xfce panel icon opens, closes and reopens the popover, and outside clicks dismiss it"

xdotool mousemove 15 15 click 3
# Select Settings in the status notifier menu displayed below the tray icon.
sleep 0.3
xdotool key Home Down Return
settings() { xdotool search --onlyvisible --name '^Settings$' >/dev/null 2>&1; }
wait_for "the right-click tray menu did not open Settings" settings
echo "PASS Xfce tray context menu opens Settings"
SESSION
