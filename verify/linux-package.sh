#!/usr/bin/env bash
# Check the Debian layout and execute the private CLI against a disposable profile.
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "Usage: bash verify/linux-package.sh DEB_PACKAGE" >&2
  exit 2
fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
dpkg-deb -x "$1" "$scratch/package"
root="$scratch/package"
manifest=$(find "$root/usr/share/applications" -maxdepth 1 -name '*.desktop' -print -quit)
cli=$(find "$root/usr/lib" -path '*/cli/tlink' -type f -print -quit)

test -n "$manifest"
test -n "$cli"
test -x "$root/usr/bin/tray-link-desktop"
test -x "$cli"
if [[ -e "$root/usr/bin/tlink" || -L "$root/usr/bin/tlink" ]]; then
  echo "FAIL Debian put the optional tlink command on the system PATH" >&2
  exit 1
fi
grep -Eq '^MimeType=(.*;)?x-scheme-handler/tlink(;|$)' "$manifest"
grep -Eq '^Exec=tray-link-desktop %[uU]$' "$manifest"
mkdir -p "$scratch/profile" "$scratch/Demo"
TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile" "$cli" add "$scratch/Demo" --name "Packaged CLI"
TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile" "$cli" list | grep -F "Packaged CLI"
echo 'PASS Debian advertises the tlink protocol and keeps the executable private until CLI installation'
