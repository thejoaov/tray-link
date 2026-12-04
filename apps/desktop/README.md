# Tray Link Rust preview

This preview runs the current desktop renderer in a Rust process using Tauri and the system WebView. The reference applications continue to ship through the existing release workflows.

## Run locally

Use Bun and a Rust toolchain compatible with the checked-in lockfile. The preview was built on Apple Silicon with Rust 1.99.1. On Linux or Windows, install the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/).

Run from the repository root.

```sh
bun install --frozen-lockfile
(cd apps/menu-bar && bun run export:web)
cargo run --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

The preview uses its own config directory. Set `TRAY_LINK_PREVIEW_CONFIG_DIR` to an absolute directory containing a scratch `config.json` to test with an existing project list or preferences. Supply a copy with disposable project paths.

To build a local macOS app bundle, run from `apps/desktop`.

```sh
npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build --debug --bundles app --config '{"bundle":{"active":true}}'
```

## Compare against Electron

`bash verify/tray-position.sh` runs from the repository root with Node.js, npm and Rust 1.97 or newer. It records the Electron geometry cases and runs the Rust Anything gate against the Rust function used by the preview. The temporary bindings are generated under `.100x/`.

## Parity status

| Surface | Evidence | Work remaining |
| --- | --- | --- |
| Tray and popover | Rust Anything gate passes for geometry. The macOS bundle opens the project list and Settings in WKWebView. | Check click and focus behavior across screens, scales and platforms. The Linux preview opens via a tray menu item. |
| Interface | The preview reuses the React Native Web renderer and existing assets. | Port the interface to Rust and compare it with Electron on Windows and Linux and with React Native macOS on macOS. |
| Projects and preferences | Rust reads JSON and JSON-encoded legacy values from an isolated configuration. | Import and round-trip actual Electron and native macOS data in fixtures. Verify settings, ordering, recents, tags and favorites through the UI. |
| Desktop integrations | Basic folder and tool launch commands, file pickers and Settings windows have Rust handlers. | Verify launches per platform. Port deep links, launch on login, icons, AI terminal sessions, disk removal and legacy import. |
| CLI and distributions | Existing workflows still provide the reference installers. | Port `tlink`, update and installation paths. Build and validate release artifacts for each desktop. |
