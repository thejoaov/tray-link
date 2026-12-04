#!/usr/bin/env bash
set -euo pipefail

generator=${1:-apps/desktop/build-updater-manifest.mjs}
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
archive="$scratch/Tray Link.app.tar.gz"
touch "$archive"
printf 'test signature\n' > "$archive.sig"

base=https://example.test/releases/2.3.0
node "$generator" 2.3.0 "$archive" "$base" > "$scratch/latest.json"
node --input-type=module - "$scratch/latest.json" <<'NODE'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'

const manifest = JSON.parse(readFileSync(process.argv[2], 'utf8'))
const entry = {
  url: 'https://example.test/releases/2.3.0/Tray%20Link.app.tar.gz',
  signature: 'test signature',
}
assert.deepEqual(manifest, {
  version: '2.3.0',
  platforms: { 'darwin-aarch64': entry, 'darwin-x86_64': entry },
})
NODE

if node "$generator" 2.3.0 "$archive" "${base/https:/http:}" > /dev/null 2>&1; then
  echo "FAIL updater manifest accepted an insecure release asset URL" >&2
  exit 1
fi
printf '\n' > "$archive.sig"
if node "$generator" 2.3.0 "$archive" "$base" > /dev/null 2>&1; then
  echo "FAIL updater manifest accepted an empty signature" >&2
  exit 1
fi
echo "PASS updater manifest references the signed universal archive on both macOS architectures"
