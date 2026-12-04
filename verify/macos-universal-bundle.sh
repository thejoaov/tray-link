#!/usr/bin/env bash
# Check both executables in an assembled universal macOS bundle.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo 'Usage: bash verify/macos-universal-bundle.sh APP_BUNDLE' >&2
  exit 2
fi

for binary in tray-link-desktop tlink; do
  architectures=" $(lipo -archs "$1/Contents/MacOS/$binary") "
  if [[ "$architectures" != *" arm64 "* || "$architectures" != *" x86_64 "* ]]; then
    echo "FAIL $binary is missing a macOS architecture:$architectures" >&2
    exit 1
  fi
done

scheme=$(/usr/libexec/PlistBuddy -c 'Print CFBundleURLTypes:0:CFBundleURLSchemes:0' "$1/Contents/Info.plist")
test "$scheme" = tlink
echo 'PASS desktop and tlink contain Intel and Apple Silicon slices, and the bundle declares the tlink scheme'
