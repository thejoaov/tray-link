# Tray Link Rust preview

This preview uses a Rust host with Tauri and the system WebView. The custom-tool forms and project removal dialog render in Rust. The project popover and Settings still use the existing React Native Web renderer. The reference applications continue to ship through the existing release workflows.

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

`bash verify/project-list.sh` compares the project list's Rust projection with the TypeScript renderer's reference. The cases cover search, natural sorting, tags, grouping, favorites, collapsed sections, recents and older records with missing values. The desktop preview uses this projection to determine the rows React Native Web displays.

`bash verify/cli-projects.sh` builds the Rust CLI preview and replays cases recorded from the existing `tlink`. The cases compare output, exit codes and configuration file changes for all six top-level commands. The preview CLI requires `TRAY_LINK_PREVIEW_CONFIG_DIR`; use `TRAY_LINK_PREVIEW_LEGACY_DIR` to point at a directory containing a separate legacy fixture.

On Linux, `python3 verify/project-removal-ui.py apps/desktop/src-tauri/target/debug/tray-link-desktop` exercises the application with WebKitWebDriver and a temporary profile. Build the preview first and run the check in a graphical session with `tauri-driver` and `WebKitWebDriver` on PATH. It covers grouping, recents, search with manual ordering, cancellation, removing a registration, deleting a temporary directory and direct registration removal.

## Parity status

| Surface | Evidence | Work remaining |
| --- | --- | --- |
| Tray and popover | Rust Anything gate passes for Electron geometry. On macOS, the project list uses an AppKit `NSPopover` anchored to the status item, with a transparent WKWebView. A striped backdrop shows the native material blurring what lies behind the popover. The desktop host passed an all-targets Cargo check on Linux ARM64 and a cross-check for the Windows x64 GNU target. | Check click and focus behavior across screens, scales and platforms. The Linux preview opens via a tray menu item. |
| Interface | Rust renders the editor, terminal and AI tool forms with shared translations and styles. On macOS, verified field validation, saving each tool, the native icon picker and the new editor appearing in Settings. Compared the English editor with the preceding renderer and checked the Portuguese AI form. | Port the remaining screens. Compare the full interface against Electron on Windows and Linux and against React Native macOS on macOS. |
| Projects and preferences | Rust reads JSON and JSON-encoded legacy values from an isolated configuration. On macOS, verified confirmation, cancellation with disk deletion selected and removing a registration while preserving every fixture file. On Linux, WebDriver also verified disk deletion of a temporary fixture and direct removal with confirmation disabled. | Import and round-trip actual Electron and native macOS data in fixtures. Verify settings, ordering, recents, tags and favorites through the UI. |
| Desktop integrations | Folder and tool launch commands, file pickers, fixture-based legacy import, project disk removal and Settings windows have Rust handlers. | Verify launches and legacy import per platform. Port deep links, launch on login and remaining platform icons. |
| CLI and distributions | Rust Anything replays the CLI fixture cases against the Rust preview. | Check native terminal launches, interactive selection and remaining error cases. Port the updater and installer paths and validate the resulting artifacts. |
