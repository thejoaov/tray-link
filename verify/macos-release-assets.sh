#!/usr/bin/env bash
set -euo pipefail

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
selector=scripts/prepare-release-assets.sh
asset_base=https://example.test/releases/download/v2.3.1
stage() { bash "$selector" "$@" "$asset_base"; }
desktop="$scratch/desktop"
macos="$scratch/macos"
output="$scratch/output"
zip=Tray-Link-macOS-universal.zip
archive=Tray-Link-macOS-universal.app.tar.gz
windows='Tray Link-2.3.1 Setup.exe'
legacy_zip=Tray.Link-darwin-universal-2.3.1.zip
files=(tray-link_2.3.1_amd64.deb tray-link_2.3.1_arm64.deb tray-link-2.3.1-1.x86_64.rpm tray-link-2.3.1-1.aarch64.rpm "$windows")
mkdir -p "$desktop" "$macos"
for name in "${files[@]}"; do printf '%s\n' "$name" > "$desktop/$name"; done
printf 'macOS program\n' > "$macos/$zip"
printf 'macOS update bundle\n' > "$macos/$archive"
printf 'test signature\n' > "$macos/$archive.sig"
node apps/desktop/build-updater-manifest.mjs 2.3.1 "$macos/$archive" \
  https://example.test/releases/download/v2.3.1 > "$macos/latest.json"
jq -n --arg url "$asset_base/Tray.Link-2.3.1.Setup.exe" \
  '{version:"2.3.1", platforms:{"windows-x86_64":{url:$url,signature:"fixture"}}}' > "$desktop/latest-windows.json"

stage "$desktop" "$output" "$macos" 2.3.1
for name in "${files[@]}"; do
  if [[ $name == "$windows" ]]; then
    cmp "$desktop/$name" "$output/Tray.Link-2.3.1.Setup.exe"
  else
    cmp "$desktop/$name" "$output/$name"
  fi
done
cmp "$desktop/latest-windows.json" "$output/latest-windows.json"
for name in "$zip" "$archive" latest.json; do cmp "$macos/$name" "$output/$name"; done
test ! -e "$output/$archive.sig"
if ! cmp "$macos/$zip" "$output/$legacy_zip"; then
  echo 'FAIL the legacy Electron updater ZIP is missing or differs from the universal bundle' >&2
  exit 1
fi

mv "$desktop/$windows" "$scratch/$windows"
if stage "$desktop" "$scratch/incomplete" "$macos" 2.3.1 > "$scratch/windows.log" 2>&1; then
  echo 'FAIL release accepted a missing Windows installer' >&2
  exit 1
fi
grep -Fq "missing $windows" "$scratch/windows.log"
test ! -e "$scratch/incomplete/$zip"
mv "$scratch/$windows" "$desktop/$windows"

mv "$desktop/latest-windows.json" "$scratch/windows-manifest.json"
if stage "$desktop" "$scratch/windows-missing-feed" "$macos" 2.3.1 > "$scratch/windows-feed.log" 2>&1; then
  echo 'FAIL release accepted a missing signed Windows manifest' >&2
  exit 1
fi
grep -Fq 'missing latest-windows.json' "$scratch/windows-feed.log"
jq '.platforms["windows-x86_64"].url |= sub("v2.3.1"; "v2.3.2")' "$scratch/windows-manifest.json" > "$desktop/latest-windows.json"
if stage "$desktop" "$scratch/wrong-windows-url" "$macos" 2.3.1 > "$scratch/windows-url.log" 2>&1; then
  echo 'FAIL release accepted a Windows manifest pointing at a different tag' >&2
  exit 1
fi
grep -q 'Windows updater manifest must match' "$scratch/windows-url.log"
mv "$scratch/windows-manifest.json" "$desktop/latest-windows.json"

mv "$macos/latest.json" "$macos/incomplete.json"
if stage "$desktop" "$scratch/broken" "$macos" 2.3.1 > "$scratch/macos.log" 2>&1; then
  echo 'FAIL release accepted an incomplete updater' >&2
  exit 1
fi
test ! -e "$scratch/broken/$zip"
grep -q 'missing latest.json' "$scratch/macos.log"
mv "$macos/incomplete.json" "$macos/latest.json"
sed 's/"2.3.1"/"2.3.2"/' "$macos/latest.json" > "$scratch/mismatch.json"
mv "$scratch/mismatch.json" "$macos/latest.json"
if stage "$desktop" "$scratch/mismatch" "$macos" 2.3.1 > "$scratch/mismatch.log" 2>&1; then
  echo 'FAIL release accepted an updater for a different version' >&2
  exit 1
fi
grep -q 'manifest must match the desktop release version' "$scratch/mismatch.log"

mkdir "$scratch/unsigned"
cp "$macos/$zip" "$scratch/unsigned/"
if stage "$desktop" "$scratch/unsigned-output" "$scratch/unsigned" 2.3.1 > "$scratch/unsigned.log" 2>&1; then
  echo 'FAIL release accepted an unsigned macOS build' >&2
  exit 1
fi
grep -q "missing $archive" "$scratch/unsigned.log"
test ! -e "$scratch/unsigned-output/$legacy_zip"
test ! -e "$scratch/unsigned-output/latest.json"
test ! -e "$scratch/unsigned-output/$archive"

node apps/desktop/build-updater-manifest.mjs 2.3.1 "$macos/$archive" \
  https://example.test/releases/download/v2.3.1 > "$scratch/valid.json"
jq 'del(.platforms["darwin-x86_64"])' "$scratch/valid.json" > "$macos/latest.json"
if stage "$desktop" "$scratch/missing-platform" "$macos" 2.3.1 > "$scratch/platform.log" 2>&1; then
  echo 'FAIL release accepted an updater manifest missing Intel support' >&2
  exit 1
fi
grep -q 'signed universal archive on this release for both macOS architectures' "$scratch/platform.log"
jq '.platforms |= map_values(.url |= sub("v2.3.1"; "v2.3.0"))' "$scratch/valid.json" > "$macos/latest.json"
if stage "$desktop" "$scratch/wrong-release" "$macos" 2.3.1 > "$scratch/wrong-release.log" 2>&1; then
  echo 'FAIL release accepted an updater URL for a different tag' >&2
  exit 1
fi
grep -q 'signed universal archive on this release' "$scratch/wrong-release.log"

for keys in public private; do
  public_key=
  private_key=
  case "$keys" in
    public) public_key=fixture ;;
    private) private_key=fixture ;;
  esac
  if TAURI_UPDATER_PUBLIC_KEY="$public_key" TAURI_SIGNING_PRIVATE_KEY="$private_key" \
    bash apps/desktop/package-macos.sh "$scratch/partial-key" https://example.test/release > "$scratch/signing.log" 2>&1; then
    echo "FAIL the macOS packager accepted only the $keys key" >&2
    exit 1
  fi
  grep -q 'Set both TAURI_UPDATER_PUBLIC_KEY and TAURI_SIGNING_PRIVATE_KEY' "$scratch/signing.log"
  test ! -e "$scratch/partial-key"
done

# Exercise the same manifest check and cask template that run on the release worker.
awk '
  /^[[:space:]]*release=\$\(gh api / { printing = 1 }
  printing { print substr($0, 11) }
  printing && /^[[:space:]]*CASK$/ { exit }
' .github/workflows/homebrew-cask-sync.yml > "$scratch/generate-cask.sh"
test -s "$scratch/generate-cask.sh"
(
  cd "$scratch"
  export CASK_NAME=tray-link RELEASE_TAG=v2.3.1 RELEASE_VERSION=2.3.1 GITHUB_REPOSITORY=fixture/tray-link
  export FIXTURE_ZIP="$macos/$zip"
  gh() { cat "$FIXTURE_RELEASE"; }
  curl() { cat "$FIXTURE_ZIP" > "$4"; }
  export -f gh curl
  export FIXTURE_RELEASE="$scratch/release.json"
  jq -n --arg zip "$zip" --arg archive "$archive" '{
    assets: [{name: $zip, browser_download_url: ("https://example.test/" + $zip)}, {name: $archive}, {name: "latest.json"}]
  }' > "$FIXTURE_RELEASE"
  bash generate-cask.sh
  grep -qx '  auto_updates true' homebrew-tap/Casks/tray-link.rb
  checksum=$(shasum -a 256 "$FIXTURE_ZIP" | awk '{print $1}')
  grep -Fq "sha256 \"$checksum\"" homebrew-tap/Casks/tray-link.rb
  jq 'del(.assets[] | select(.name == "latest.json"))' "$FIXTURE_RELEASE" > incomplete-release.json
  mv incomplete-release.json "$FIXTURE_RELEASE"
  bash generate-cask.sh
  if grep -q auto_updates homebrew-tap/Casks/tray-link.rb; then
    echo 'FAIL cask advertises self-updates without a published updater manifest' >&2
    exit 1
  fi
)
echo 'PASS release staging requires all installers, both macOS ZIP names and the matching signed updater'
