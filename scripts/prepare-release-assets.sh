#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo 'Usage: bash scripts/prepare-release-assets.sh DESKTOP_ARTIFACTS OUTPUT_DIRECTORY MACOS_ARTIFACTS VERSION' >&2
  exit 2
fi

desktop=$1
output=$2
macos=$3
version=$4
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]]; then
  echo 'Invalid desktop release version' >&2
  exit 1
fi
zip=Tray-Link-macOS-universal.zip
archive=Tray-Link-macOS-universal.app.tar.gz
macos_files=("$zip" "$archive" latest.json)
for name in "${macos_files[@]}"; do
  if [[ ! -s "$macos/$name" ]]; then
    echo "macOS release is missing $name" >&2
    exit 1
  fi
done

if [[ $(jq -er '.version | select(type == "string")' "$macos/latest.json") != "$version" ]]; then
  echo 'The updater manifest must match the desktop release version' >&2
  exit 1
fi

if ! jq -e --arg archive "$archive" '
  .platforms["darwin-aarch64"] == .platforms["darwin-x86_64"] and
  (.platforms["darwin-aarch64"] |
    (.signature | type == "string" and test("\\S")) and
    (.url | type == "string" and startswith("https://") and endswith("/" + $archive))
  )
' "$macos/latest.json" >/dev/null; then
  echo 'The updater manifest must reference the signed universal archive for both macOS architectures' >&2
  exit 1
fi
desktop_files=(
  "tray-link_${version}_amd64.deb"
  "tray-link_${version}_arm64.deb"
  "tray-link-${version}-1.x86_64.rpm"
  "tray-link-${version}-1.aarch64.rpm"
  "Tray Link-${version} Setup.exe"
)

for name in "${desktop_files[@]}"; do
  if [[ ! -s "$desktop/$name" ]]; then
    echo "Desktop release is missing $name" >&2
    exit 1
  fi
done

mkdir -p "$output"
for name in "${desktop_files[@]}"; do cp "$desktop/$name" "$output/"; done
for name in "${macos_files[@]}"; do cp "$macos/$name" "$output/"; done
# The previous macOS Electron updater selects a darwin ZIP by filename.
cp "$macos/$zip" "$output/Tray.Link-darwin-universal-$version.zip"
