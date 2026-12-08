#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo 'Usage: bash apps/desktop/package-macos.sh OUTPUT_DIRECTORY [RELEASE_ASSET_BASE_URL]' >&2
  exit 2
fi

asset_base=${2:-}
if [[ -n "$asset_base" && ( -z "${TAURI_UPDATER_PUBLIC_KEY:-}" || -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ) ]]; then
  echo 'Set both TAURI_UPDATER_PUBLIC_KEY and TAURI_SIGNING_PRIVATE_KEY for a release build' >&2
  exit 1
fi
mkdir -p "$1"
output=$(cd "$1" && pwd)
cd "$(dirname "$0")"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
config=(--config src-tauri/tauri.installed.conf.json)
if [[ -n "$asset_base" ]]; then
  node -e '
    const pubkey = process.env.TAURI_UPDATER_PUBLIC_KEY.trim()
    if (!pubkey) throw new Error("The updater public key is empty")
    console.log(JSON.stringify({ plugins: { updater: { pubkey } } }))
  ' > "$scratch/updater.json"
  config+=(--config src-tauri/tauri.release.conf.json --config "$scratch/updater.json")
fi

node build-cli.mjs universal-apple-darwin --installed-profile
target_dir=$(cd src-tauri && cargo metadata --no-deps --format-version 1 | node -p 'JSON.parse(require("node:fs").readFileSync(0, "utf8")).target_directory')
CARGO_TARGET_DIR="$target_dir" APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}" \
  npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build \
  --target universal-apple-darwin --bundles app "${config[@]}" -- --locked

bundle="$target_dir/universal-apple-darwin/release/bundle/macos/Tray Link.app"
codesign --verify --deep --strict "$bundle"
version=$(node -p 'require("../../package.json").version')
test "$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$bundle/Contents/Info.plist")" = "$version"
(cd ../.. && bash verify/macos-installed-bundle.sh "$bundle")

zip=Tray-Link-macOS-universal.zip
ditto -c -k --sequesterRsrc --keepParent "$bundle" "$scratch/$zip"

if [[ -n "$asset_base" ]]; then
  archive=Tray-Link-macOS-universal.app.tar.gz
  cp "$bundle.tar.gz" "$scratch/$archive"
  cp "$bundle.tar.gz.sig" "$scratch/$archive.sig"
  node build-updater-manifest.mjs "$version" "$scratch/$archive" "$asset_base" > "$scratch/latest.json"
  host_target=$(rustc -vV | awk '/^host: / { print $2 }')
  CARGO_TARGET_DIR="$target_dir" cargo run --locked --release --target "$host_target" \
    --manifest-path src-tauri/Cargo.toml --features installed-profile --example verify_updater \
    -- "$scratch/latest.json" "$scratch/$archive" "$version"
  cp "$scratch/$archive" "$scratch/latest.json" "$output/"
fi
cp "$scratch/$zip" "$output/"
