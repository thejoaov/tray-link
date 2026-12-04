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
legacy_zip=Tray.Link-darwin-universal-2.3.1.zip
files=(tray-link_2.3.1_amd64.deb tray-link_2.3.1_arm64.deb tray-link-2.3.1-1.x86_64.rpm tray-link-2.3.1-1.aarch64.rpm "$windows")
mkdir -p "$desktop" "$macos"
for name in "${files[@]}"; do printf '%s\n' "$name" > "$desktop/$name"; done
printf 'macOS program\n' > "$macos/$zip"
printf 'macOS update bundle\n' > "$macos/$archive"
printf 'test signature\n' > "$macos/$archive.sig"
node apps/desktop/build-updater-manifest.mjs 2.3.1 "$macos/$archive" \
  https://example.test/releases/download/v2.3.1 > "$macos/latest.json"

bash "$selector" "$desktop" "$output" "$macos" 2.3.1
for name in "${files[@]}"; do cmp "$desktop/$name" "$output/$name"; done
for name in "$zip" "$archive" latest.json; do cmp "$macos/$name" "$output/$name"; done
test ! -e "$output/$archive.sig"
if ! cmp "$macos/$zip" "$output/$legacy_zip"; then
  echo 'FAIL the legacy Electron updater ZIP is missing or differs from the universal bundle' >&2
  exit 1
fi

mv "$desktop/$windows" "$scratch/$windows"
if bash "$selector" "$desktop" "$scratch/incomplete" "$macos" 2.3.1 > "$scratch/windows.log" 2>&1; then
  echo 'FAIL release accepted a missing Windows installer' >&2
  exit 1
fi
grep -Fq "missing $windows" "$scratch/windows.log"
test ! -e "$scratch/incomplete/$zip"
mv "$scratch/$windows" "$desktop/$windows"

mv "$macos/latest.json" "$macos/incomplete.json"
if bash "$selector" "$desktop" "$scratch/broken" "$macos" 2.3.1 > "$scratch/macos.log" 2>&1; then
  echo 'FAIL release accepted an incomplete updater' >&2
  exit 1
fi
test ! -e "$scratch/broken/$zip"
grep -q 'missing latest.json' "$scratch/macos.log"
mv "$macos/incomplete.json" "$macos/latest.json"
sed 's/"2.3.1"/"2.3.2"/' "$macos/latest.json" > "$scratch/mismatch.json"
mv "$scratch/mismatch.json" "$macos/latest.json"
if bash "$selector" "$desktop" "$scratch/mismatch" "$macos" 2.3.1 > "$scratch/mismatch.log" 2>&1; then
  echo 'FAIL release accepted an updater for a different version' >&2
  exit 1
fi
grep -q 'manifest must match the desktop release version' "$scratch/mismatch.log"

mkdir "$scratch/unsigned"
cp "$macos/$zip" "$scratch/unsigned/"
bash "$selector" "$desktop" "$scratch/unsigned-output" "$scratch/unsigned" 2.3.1
cmp "$macos/$zip" "$scratch/unsigned-output/$legacy_zip"
test ! -e "$scratch/unsigned-output/latest.json"
test ! -e "$scratch/unsigned-output/$archive"
for keys in public private; do
  public_key=
  private_key=
  case "$keys" in
    public) public_key=fixture ;;
    private) private_key=fixture ;;
  esac
  if TAURI_UPDATER_PUBLIC_KEY="$public_key" TAURI_SIGNING_PRIVATE_KEY="$private_key" \
    bash apps/desktop/package-macos.sh "$scratch/partial-key" https://example.test/release > "$scratch/signing.log" 2>&1; then
    echo "FAIL the macOS packager accepted only the $keys key" >&2
    exit 1
  fi
  grep -q 'Set both TAURI_UPDATER_PUBLIC_KEY and TAURI_SIGNING_PRIVATE_KEY' "$scratch/signing.log"
  test ! -e "$scratch/partial-key"
done
echo 'PASS release staging preserves all installers, both macOS ZIP names and the matching signed updater when configured'
