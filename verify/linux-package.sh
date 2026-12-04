#!/usr/bin/env bash
# Check the Debian layout and execute the private CLI against a disposable profile.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 || (${2:-} != '' && ${2:-} != --installed) ]]; then
  echo "Usage: bash verify/linux-package.sh DEB_PACKAGE [--installed]" >&2
  exit 2
fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
dpkg-deb -x "$1" "$scratch/package"
root="$scratch/package"
manifest=$(find "$root/usr/share/applications" -maxdepth 1 -name '*.desktop' -print -quit)
cli=$(find "$root/usr/lib" -path '*/cli/tlink' -type f -print -quit)

binary=tray-link-desktop
if [[ ${2:-} == --installed ]]; then
  binary=tray-link
  if [[ $(dpkg-deb -f "$1" Package) != tray-link || ${manifest##*/} != tray-link.desktop || ! -x "$root/usr/bin/$binary" ]]; then
    echo 'FAIL the Debian release changed the package, desktop entry or executable path' >&2
    exit 1
  fi
  grep -Fx 'Name=Tray Link' "$manifest"
  grep -Eq '^MimeType=(.*;)?x-scheme-handler/tray-link(;|$)' "$manifest"
fi

test -n "$manifest"
test -n "$cli"
test -x "$root/usr/bin/$binary"
test -x "$cli"
if [[ -e "$root/usr/bin/tlink" || -L "$root/usr/bin/tlink" ]]; then
  echo "FAIL Debian put the optional tlink command on the system PATH" >&2
  exit 1
fi
grep -Eq '^MimeType=(.*;)?x-scheme-handler/tlink(;|$)' "$manifest"
grep -Eq "^Exec=$binary %[uU]$" "$manifest"
if [[ ${2:-} == --installed ]]; then
  unset TRAY_LINK_PREVIEW_CONFIG_DIR TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR
  export XDG_CONFIG_HOME="$scratch/config"
  profile="$XDG_CONFIG_HOME/TrayLink"
else
  export TRAY_LINK_PREVIEW_CONFIG_DIR="$scratch/profile"
  profile=$TRAY_LINK_PREVIEW_CONFIG_DIR
fi
mkdir -p "$profile" "$scratch/Demo"
"$cli" add "$scratch/Demo" --name "Packaged CLI"
"$cli" list | grep -F "Packaged CLI"
test -f "$profile/config.json"
if [[ ${2:-} == --installed ]]; then
  legacy_cli="${cli%/cli/tlink}/resources/app/.vite/build/cli/index.js"
  if [[ ! -f $legacy_cli ]]; then
    echo 'FAIL the Debian release removed the entry point used by existing tlink wrappers' >&2
    exit 1
  fi
  node "$legacy_cli" list | grep -F 'Packaged CLI'
fi
echo 'PASS Debian advertises the tlink protocol and keeps the executable private until CLI installation'
