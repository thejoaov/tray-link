#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 2 || $# -gt 3 ]]; then
  echo 'Usage: bash scripts/prepare-release-assets.sh BUILD_ARTIFACTS OUTPUT_DIRECTORY [MACOS_RUST_ARTIFACTS]' >&2
  exit 2
fi

build=$1
output=$2
rust=${3:-}
zip=Tray-Link-macOS-universal.zip
archive=Tray-Link-macOS-universal.app.tar.gz

if [[ -n "$rust" ]]; then
  for name in "$zip" "$archive" latest.json; do
    if [[ ! -s "$rust/$name" ]]; then
      echo "Rust macOS release is missing $name" >&2
      exit 1
    fi
  done
fi

mkdir -p "$output"
if [[ -d "$build" ]]; then
  while IFS= read -r -d '' file; do
    if [[ -n "$rust" && ${file##*/} == "$zip" ]]; then
      continue
    fi
    cp "$file" "$output/"
  done < <(find "$build" -type f \( \
    -name '*.deb' -o -name '*.rpm' -o -name '*.exe' -o -name '*.nupkg' -o \
    -name '*.zip' -o -name '*.app' -o -name '*.pkg' \
  \) -print0)
fi

if [[ -n "$rust" ]]; then
  cp "$rust/$zip" "$rust/$archive" "$rust/latest.json" "$output/"
fi

if [[ -z "$(find "$output" -maxdepth 1 -type f -print -quit)" ]]; then
  echo 'No distributable assets found' >&2
  exit 1
fi

find "$output" -maxdepth 1 -type f -print
