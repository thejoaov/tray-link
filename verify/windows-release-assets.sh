#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || ${1##*/} != 'Tray Link-'*' Setup.exe' ]]; then
  echo 'FAIL expected the published Windows setup filename: Tray Link-VERSION Setup.exe' >&2
  exit 1
fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
7z x -y "-o$scratch" "$1" > /dev/null
for binary in tray-link.exe tlink.exe; do
  test -f "$scratch/$binary"
  file -b "$scratch/$binary" | grep -E 'PE32\+ executable.*x86-64'
done
echo 'PASS the Windows distribution installer contains the x64 desktop and CLI'
