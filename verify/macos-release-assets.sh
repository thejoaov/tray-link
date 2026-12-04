#!/usr/bin/env bash
set -euo pipefail

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
selector=scripts/prepare-release-assets.sh
legacy="$scratch/legacy"
rust="$scratch/rust"
zip=Tray-Link-macOS-universal.zip
archive=Tray-Link-macOS-universal.app.tar.gz
mkdir -p "$legacy/linux" "$rust"
printf 'legacy macOS app\n' > "$legacy/$zip"
printf 'legacy Linux app\n' > "$legacy/linux/tray-link.deb"
printf 'Linux ARM64 app\n' > "$legacy/linux/tray-link-2.3.1-1.aarch64.rpm"
printf 'Windows app\n' > "$legacy/Tray Link-2.3.1 Setup.exe"
printf 'legacy Electron Mac app\n' > "$legacy/tray-link-darwin.zip"
printf '{}\n' > "$legacy/latest.json"
printf 'Rust macOS app\n' > "$rust/$zip"
printf 'Rust update bundle\n' > "$rust/$archive"
printf 'test signature\n' > "$rust/$archive.sig"
node apps/desktop/build-updater-manifest.mjs 2.3.1 "$rust/$archive" \
  https://example.test/releases/download/v2.3.1 > "$rust/latest.json"

bash "$selector" "$legacy" "$scratch/old-release"
cmp "$legacy/$zip" "$scratch/old-release/$zip"
test ! -e "$scratch/old-release/latest.json"

bash "$selector" "$legacy" "$scratch/rust-release" "$rust"
for name in "$zip" "$archive" latest.json; do
  cmp "$rust/$name" "$scratch/rust-release/$name"
done
cmp "$legacy/linux/tray-link.deb" "$scratch/rust-release/tray-link.deb"
cmp "$legacy/linux/tray-link-2.3.1-1.aarch64.rpm" "$scratch/rust-release/tray-link-2.3.1-1.aarch64.rpm"
cmp "$legacy/Tray Link-2.3.1 Setup.exe" "$scratch/rust-release/Tray Link-2.3.1 Setup.exe"
cmp "$legacy/tray-link-darwin.zip" "$scratch/rust-release/tray-link-darwin.zip"
test ! -e "$scratch/rust-release/$archive.sig"

mv "$rust/latest.json" "$rust/incomplete.json"
if bash "$selector" "$legacy" "$scratch/broken" "$rust" > "$scratch/rejected.log" 2>&1; then
  echo 'FAIL an incomplete Rust update was accepted' >&2
  exit 1
fi
test ! -e "$scratch/broken/$zip"
grep -q 'missing latest.json' "$scratch/rejected.log"
echo 'PASS the Rust release swaps the cask ZIP and requires the matching updater files'
