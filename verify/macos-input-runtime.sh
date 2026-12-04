#!/usr/bin/env bash
# Observe AppKit and Launch Services in a scratch copy of the dedicated QA app.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo 'Usage: bash verify/macos-input-runtime.sh QA_APP_BUNDLE' >&2
  exit 2
fi
identifier=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$1/Contents/Info.plist")
if [[ $identifier != com.traylink.rust-input-qa ]]; then
  echo 'Build with the com.traylink.rust-input-qa identifier for this test' >&2
  exit 2
fi
python3 - "$1/Contents/Info.plist" <<'PYTHON'
import plistlib, sys

with open(sys.argv[1], "rb") as file:
    info = plistlib.load(file)
schemes = {scheme for item in info.get("CFBundleURLTypes", []) for scheme in item["CFBundleURLSchemes"]}
if not {"tlink", "expomenubar", "tlink-debug"} <= schemes:
    sys.exit("FAIL the bundle is missing a native URL scheme")
viewers = {
    ext
    for item in info.get("CFBundleDocumentTypes", [])
    if item["CFBundleTypeRole"] == "Viewer" and item["LSHandlerRank"] == "Alternate"
    for ext in item.get("CFBundleTypeExtensions", [])
}
gzip_types = {
    content_type
    for item in info.get("CFBundleDocumentTypes", [])
    if "gz" in item.get("CFBundleTypeExtensions", [])
    for content_type in item.get("LSItemContentTypes", [])
}
if viewers != {"apk", "ipa", "gz"} or "org.gnu.gnu-zip-archive" not in gzip_types:
    sys.exit("FAIL the bundle is missing an alternate native document association")
PYTHON

mkdir -p .100x
scratch=$(mktemp -d "$PWD/.100x/macos-input-test.XXXXXX")
pid=
cleanup() {
  if [[ -n $pid ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  if [[ -n ${cold_pid:-} ]]; then
    kill "$cold_pid" 2>/dev/null || true
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
app="$scratch/Tray Link Input QA.app"
ditto "$1" "$app"
mkdir "$scratch/profile"
artifact="$scratch/Olá Preview.APK"
touch "$artifact"
xcrun clang -dynamiclib -fobjc-arc -framework AppKit -framework Foundation \
  verify/macos-input-observer.m -o "$scratch/observer.dylib"
codesign --force --sign - "$app/Contents/MacOS/tlink"
codesign --force --sign - "$app"

start() {
  log=$1
  env DYLD_INSERT_LIBRARIES="$scratch/observer.dylib" \
    TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile" TRAY_LINK_QA_AUTO_CLOSE=1 \
    TRAY_LINK_QA_DROP_FILE="${2:-}" TRAY_LINK_QA_CLICK="${3:-0}" \
    "$app/Contents/MacOS/tray-link-desktop" --autostart >"$log" 2>&1 &
  pid=$!
}

wait_for() {
  local line=$1 count=${2:-1} observed attempt
  for ((attempt=0; attempt<45; attempt++)); do
    observed=$(grep -cFx "$line" "$log" || true)
    if ((observed >= count)); then return; fi
    if [[ -n $pid ]] && ! kill -0 "$pid" 2>/dev/null; then break; fi
    sleep 0.2
  done
  echo "FAIL waiting for $count occurrence(s) of $line" >&2
  cat "$log" >&2
  return 1
}

start "$scratch/events.log"
wait_for APP_READY
if ! grep -q '^DROP_VIEW_READY' "$log"; then
  echo 'FAIL the status item lacks a registered file-drop view' >&2
  cat "$log" >&2
  exit 1
fi
open -a "$app"
wait_for POPOVER_CLOSED
echo 'PASS Launch Services reopened the hidden popover'
open -a "$app" "$artifact"
wait_for "OPEN_FILE $artifact"
wait_for POPOVER_CLOSED 2
echo 'PASS Launch Services delivered the selected local file to the native callback'
open -a "$app" 'expomenubar://exp.host/qa?project=menu'
wait_for POPOVER_CLOSED 3
echo 'PASS the legacy macOS URL scheme opened the popover'
open -a "$app" 'tlink-debug://exp.host/qa?project=electron'
wait_for POPOVER_CLOSED 4
echo 'PASS the legacy macOS Electron URL scheme opened the popover'
kill "$pid"
wait "$pid" 2>/dev/null || true

start "$scratch/drag.log" "$artifact"
wait_for 'DRAG_SUPPORTED 1 1 1'
wait_for 'DRAG_MIXED_REJECTED 1 1 1'
wait_for "OPEN_FILE $artifact"
if [[ $(grep -c '^OPEN_FILE ' "$log") -ne 1 ]]; then
  echo 'FAIL the rejected drop delivered a file' >&2
  exit 1
fi
echo 'PASS the registered AppKit drop view accepts supported files and rejects mixed batches'
kill "$pid"
wait "$pid" 2>/dev/null || true

start "$scratch/click.log" "" 1
wait_for TRAY_MOUSE_DOWN
wait_for TRAY_MOUSE_UP
echo 'PASS clicks on the drop view reach the existing tray responder'
kill "$pid"
wait "$pid" 2>/dev/null || true
pid=

log="$scratch/cold.log"
open -n -a "$app" --stderr "$log" \
  --env "DYLD_INSERT_LIBRARIES=$scratch/observer.dylib" \
  --env "TRAY_LINK_PREVIEW_CONFIG_DIR=$scratch/profile" --env TRAY_LINK_QA_AUTO_CLOSE=1 \
  "$artifact" --args --autostart
cold_pid=$(ps -Ao pid=,command= | awk -v binary="$app/Contents/MacOS/tray-link-desktop" '
  { pid=$1; sub(/^[[:space:]]*[0-9]+[[:space:]]+/, "") }
  !found && ($0 == binary || index($0, binary " ") == 1) { print pid; found=1 }
')
wait_for "OPEN_FILE $artifact"
wait_for POPOVER_CLOSED
echo 'PASS a file delivered during a cold launch opens the native popover'
