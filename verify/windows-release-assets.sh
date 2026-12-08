#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 || ( ${1##*/} != 'Tray Link-'*' Setup.exe' && ${1##*/} != 'Tray.Link-'*'.Setup.exe' ) ]]; then
  echo 'FAIL expected Tray.Link-VERSION.Setup.exe or its staging filename' >&2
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
