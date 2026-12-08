#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 5 ]]; then
  echo 'Usage: bash scripts/prepare-release-assets.sh DESKTOP_ARTIFACTS OUTPUT_DIRECTORY MACOS_ARTIFACTS VERSION RELEASE_ASSET_BASE_URL' >&2
  exit 2
fi

desktop=$1
output=$2
macos=$3
version=$4
asset_base=${5%/}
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

if ! jq -e --arg url "$asset_base/$archive" '
  .platforms["darwin-aarch64"] == .platforms["darwin-x86_64"] and
  (.platforms["darwin-aarch64"] |
    (.signature | type == "string" and test("\\S")) and
    (.url == $url and ($url | startswith("https://")))
  )
' "$macos/latest.json" >/dev/null; then
  echo 'The updater manifest must reference the signed universal archive on this release for both macOS architectures' >&2
  exit 1
fi
desktop_files=(
  "tray-link_${version}_amd64.deb"
  "tray-link_${version}_arm64.deb"
  "tray-link-${version}-1.x86_64.rpm"
  "tray-link-${version}-1.aarch64.rpm"
  latest-windows.json
)
windows="Tray Link-${version} Setup.exe"
published_windows="Tray.Link-${version}.Setup.exe"
windows_manifest=latest-windows.json

for name in "${desktop_files[@]}" "$windows"; do
  if [[ ! -s "$desktop/$name" ]]; then
    echo "Desktop release is missing $name" >&2
    exit 1
  fi
done

if [[ $asset_base != https://* ]] || ! jq -e \
    --arg version "$version" --arg url "$asset_base/$published_windows" '
      .version == $version and (.platforms | keys == ["windows-x86_64"]) and
      (.platforms["windows-x86_64"] | .url == $url and (.signature | type == "string" and test("\\S")))
    ' "$desktop/$windows_manifest" > /dev/null; then
  echo 'The Windows updater manifest must match the release version and installer URL' >&2
  exit 1
fi

mkdir -p "$output"
for name in "${desktop_files[@]}"; do cp "$desktop/$name" "$output/"; done
cp "$desktop/$windows" "$output/$published_windows"
for name in "${macos_files[@]}"; do cp "$macos/$name" "$output/"; done
# The previous macOS Electron updater selects a darwin ZIP by filename.
cp "$macos/$zip" "$output/Tray.Link-darwin-universal-$version.zip"
