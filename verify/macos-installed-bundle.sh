#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo 'Usage: bash verify/macos-installed-bundle.sh APP_BUNDLE' >&2
  exit 2
fi
app=$(realpath "$1")
for arch in arm64 x64; do
  if [[ ! -x "$app/Contents/Resources/tlink-$arch" ]]; then
    echo "FAIL missing the existing macOS CLI path tlink-$arch" >&2
    exit 1
  fi
done
bash verify/macos-universal-bundle.sh "$app"
identifier=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Contents/Info.plist")
if [[ $identifier != dev.expo.traylink ]]; then
  echo "FAIL the installed bundle identifier changed to $identifier" >&2
  exit 1
fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/profile" "$scratch/bin" "$scratch/staging"
printf '%s\n' '{"projects":[{"id":"installed","name":"Installed profile fixture","path":"/fixture"}]}' >"$scratch/profile/config.json"
export TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile"
unset TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR
for arch in arm64 x64; do
  "$app/Contents/Resources/tlink-$arch" list | grep -F 'Installed profile fixture' >/dev/null
done
ln -s "$app/Contents/Resources/tlink-x64" "$scratch/staging/native-cli"
ln -s ../staging/native-cli "$scratch/bin/tlink"
PATH="$scratch/bin:$PATH" tlink list | grep -F 'Installed profile fixture' >/dev/null
legacy="$app/Contents/Resources/app/.vite/build/cli/index.js"
if [[ ! -f "$legacy" ]]; then
  echo 'FAIL the existing macOS Electron CLI path is missing' >&2
  exit 1
fi
node "$legacy" list | grep -F 'Installed profile fixture' >/dev/null
echo 'PASS the original app identifier and the native and Electron CLI paths resolve to the bundled universal command'
