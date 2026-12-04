#!/usr/bin/env bash
set -euo pipefail

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
selector=scripts/prepare-release-assets.sh
desktop="$scratch/desktop"
macos="$scratch/macos"
output="$scratch/output"
zip=Tray-Link-macOS-universal.zip
archive=Tray-Link-macOS-universal.app.tar.gz
windows='Tray Link-2.3.1 Setup.exe'
files=(tray-link_2.3.1_amd64.deb tray-link_2.3.1_arm64.deb tray-link-2.3.1-1.x86_64.rpm tray-link-2.3.1-1.aarch64.rpm "$windows")
mkdir -p "$desktop" "$macos"
for name in "${files[@]}"; do printf '%s\n' "$name" > "$desktop/$name"; done
printf 'macOS program\n' > "$macos/$zip"
printf 'macOS update bundle\n' > "$macos/$archive"
printf 'test signature\n' > "$macos/$archive.sig"
node apps/desktop/build-updater-manifest.mjs 2.3.1 "$macos/$archive" \
  https://example.test/releases/download/v2.3.1 > "$macos/latest.json"

bash "$selector" "$desktop" "$output" "$macos"
for name in "${files[@]}"; do cmp "$desktop/$name" "$output/$name"; done
for name in "$zip" "$archive" latest.json; do cmp "$macos/$name" "$output/$name"; done
test ! -e "$output/$archive.sig"

mv "$desktop/$windows" "$scratch/$windows"
if bash "$selector" "$desktop" "$scratch/incomplete" "$macos" > "$scratch/windows.log" 2>&1; then
  echo 'FAIL release accepted a missing Windows installer' >&2
  exit 1
fi
grep -Fq "missing $windows" "$scratch/windows.log"
test ! -e "$scratch/incomplete/$zip"
mv "$scratch/$windows" "$desktop/$windows"

mv "$macos/latest.json" "$macos/incomplete.json"
if bash "$selector" "$desktop" "$scratch/broken" "$macos" > "$scratch/macos.log" 2>&1; then
  echo 'FAIL release accepted an incomplete updater' >&2
  exit 1
fi
test ! -e "$scratch/broken/$zip"
grep -q 'missing latest.json' "$scratch/macos.log"
echo 'PASS every Rust distribution package and the macOS updater assets are required before release staging'
