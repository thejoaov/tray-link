#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo 'Usage: bash verify/macos-bundle-icon.sh APP_BUNDLE' >&2
  exit 2
fi

native=apps/menu-bar/macos/TrayLink-macOS/Assets.xcassets/AppIcon.appiconset/icon_512x512@2x.png
icon=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIconFile' "$1/Contents/Info.plist")
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

sips -s format png "$1/Contents/Resources/$icon" --out "$scratch/bundled.png" >/dev/null
if ! magick compare -metric AE "$native" "$scratch/bundled.png" null: 2>"$scratch/comparison"; then
  echo "FAIL the macOS bundle icon differs from the native macOS artwork" >&2
  exit 1
fi
echo "PASS the macOS bundle uses the native macOS artwork"
