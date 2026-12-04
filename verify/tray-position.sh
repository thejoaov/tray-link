#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
crate=.100x/tray-position-rs

rust_anything() {
  if command -v rust-anything >/dev/null 2>&1; then
    rust-anything "$@"
  else
    npm exec --yes --package=rust-anything@5.1.1 -- rust-anything "$@"
  fi
}

if [[ ! -f "$crate/rust-anything.json" ]]; then
  mkdir -p .100x
  rust_anything bridge . apps/menu-bar/electron/src/trayPosition.ts \
    --kind napi --out "$crate" --name tray-position-rs --end-state scaffold
fi
cp verify/tray-position-port.rs "$crate/src/port.rs"
if ! grep -Fxq '[dependencies.tray-core]' "$crate/Cargo.toml"; then
  cat >> "$crate/Cargo.toml" <<'TOML'

[dependencies.tray-core]
path = "../../crates/tray-core"
TOML
fi

rust_anything record "$crate" --count 0 --messages --inputs verify/tray-position-cases.jsonl
rust_anything gate "$crate"
