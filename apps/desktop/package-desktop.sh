#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 || $# -gt 3 ]]; then
  echo 'Usage: bash apps/desktop/package-desktop.sh OUTPUT_DIRECTORY [TARGET [WINDOWS_RELEASE_ASSET_BASE_URL]]' >&2
  exit 2
fi

target=${2:-$(rustc --print host-tuple)}
asset_base=${3:-}
if [[ -n "$asset_base" ]]; then
  if [[ $target != *-pc-windows-* || -z "${TAURI_UPDATER_PUBLIC_KEY:-}" || -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
    echo 'A signed Windows release requires a Windows target and both Tauri updater keys' >&2
    exit 1
  fi
fi
case "$target" in
  x86_64-unknown-linux-gnu)
    deb_arch=amd64
    rpm_arch=x86_64
    ;;
  aarch64-unknown-linux-gnu)
    deb_arch=arm64
    rpm_arch=aarch64
    ;;
  x86_64-pc-windows-msvc|x86_64-pc-windows-gnu)
    ;;
  *)
    echo "Unsupported desktop packaging target: $target" >&2
    exit 2
    ;;
esac

mkdir -p "$1"
output=$(cd "$1" && pwd)
cd "$(dirname "$0")"
version=$(node -p 'require("../../package.json").version')
target_dir=$(cd src-tauri && cargo metadata --no-deps --format-version 1 | node -p 'JSON.parse(require("node:fs").readFileSync(0, "utf8")).target_directory')
bundle="$target_dir/$target/release/bundle"
config=(--config src-tauri/tauri.installed.conf.json
  --config '{"mainBinaryName":"tray-link","bundle":{"category":"Utility","publisher":"thejoaov","homepage":"https://github.com/thejoaov/tray-link"}}')
if [[ -n "$asset_base" ]]; then
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  node -e '
    const pubkey = process.env.TAURI_UPDATER_PUBLIC_KEY.trim()
    if (!pubkey) throw new Error("The updater public key is empty")
    console.log(JSON.stringify({ plugins: { updater: { pubkey } } }))
  ' > "$scratch/updater.json"
  config+=(--config src-tauri/tauri.windows-release.conf.json --config "$scratch/updater.json")
fi

node build-cli.mjs "$target" --installed-profile
case "$target" in
  *-linux-gnu)
    config+=(--config src-tauri/tauri.linux-release.conf.json
      --config src-tauri/binaries/installed/tlink-linux.conf.json)
    formats=deb,rpm
    ;;
  *)
    formats=nsis
    dotnet publish native/windows/TrayLink.Fluent.csproj -c Release -r win-x64 -p:Platform=x64 \
      -o src-tauri/binaries/windows-ui
    config+=(--config '{"bundle":{"resources":{"binaries/windows-ui/":"windows-ui/"}}}')
    ;;
esac

CARGO_TARGET_DIR="$target_dir" npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build \
  --target "$target" --bundles "$formats" "${config[@]}" -- --locked

case "$target" in
  *-linux-gnu)
    cp "$bundle/deb/tray-link_${version}_${deb_arch}.deb" "$output/"
    cp "$bundle/rpm/tray-link-${version}-1.${rpm_arch}.rpm" "$output/"
    ;;
  *)
    installer="$bundle/nsis/Tray Link_${version}_x64-setup.exe"
    if [[ -n "$asset_base" ]]; then
      published="Tray.Link-${version}.Setup.exe"
      cp "$installer" "$scratch/$published"
      cp "$installer.sig" "$scratch/$published.sig"
      node build-updater-manifest.mjs "$version" "$scratch/$published" "$asset_base" > "$scratch/latest-windows.json"
      cp "$scratch/latest-windows.json" "$output/"
    fi
    cp "$installer" "$output/Tray Link-${version} Setup.exe"
    ;;
esac
