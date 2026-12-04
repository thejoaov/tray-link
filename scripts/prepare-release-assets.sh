#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo 'Usage: bash scripts/prepare-release-assets.sh DESKTOP_ARTIFACTS OUTPUT_DIRECTORY MACOS_ARTIFACTS' >&2
  exit 2
fi

desktop=$1
output=$2
macos=$3
macos_files=(Tray-Link-macOS-universal.zip Tray-Link-macOS-universal.app.tar.gz latest.json)
for name in "${macos_files[@]}"; do
  if [[ ! -s "$macos/$name" ]]; then
    echo "macOS release is missing $name" >&2
    exit 1
  fi
done

version=$(jq -er '.version | select(type == "string")' "$macos/latest.json")
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$ ]]; then
  echo 'Invalid desktop version in the updater manifest' >&2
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
