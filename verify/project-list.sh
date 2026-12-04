#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
crate=.100x/project-list-rs
fixtures=.100x/project-list-cases.jsonl

rust_anything() {
  if command -v rust-anything >/dev/null 2>&1; then
    rust-anything "$@"
  else
    npm exec --yes --package=rust-anything@5.1.1 -- rust-anything "$@"
  fi
}

mkdir -p .100x
node --input-type=module -e \
  'import {projectListCases} from "./verify/project-list-cases.mjs"; for (const input of projectListCases()) console.log(JSON.stringify({fn:"projectListView",args:[input]}))' > "$fixtures"

if [[ ! -f "$crate/rust-anything.json" ]]; then
  rust_anything bridge . apps/menu-bar/src/popover/projectListView.ts \
    --kind napi --out "$crate" --name project-list-rs --end-state scaffold --force
fi
cp verify/project-list-port.rs "$crate/src/port.rs"
if ! grep -Fxq '[dependencies.tray-core]' "$crate/Cargo.toml"; then
  cat >> "$crate/Cargo.toml" <<'TOML'

[dependencies.tray-core]
path = "../../crates/tray-core"
features = ["project-list"]
TOML
fi

cargo fmt --manifest-path "$crate/Cargo.toml"
rust_anything record "$crate" --count 0 --messages --inputs "$fixtures"
rust_anything gate "$crate"
