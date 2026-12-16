# Tray Link desktop

Tray Link uses Rust with Tauri for its tray lifecycle and shared project, preference, and library operations. The project list keeps its existing appearance with AppKit material on macOS and Desktop Acrylic on Windows. On those platforms Settings and secondary surfaces use SwiftUI and WinUI 3 respectively. Linux renders its interface in WebKitGTK. On all three platforms, a sidebar groups Settings by section.

## Run locally

Use Rust 1.99.1 and the [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/). The SwiftUI interface needs Xcode to build and runs on macOS 13 or later. Building the Windows interface also requires the .NET 10 SDK on Windows.

Run from the repository root.

```sh
cargo run --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

On Windows, first publish the Fluent host and point the debug build to its executable. Run these commands in PowerShell from the repository root.

```powershell
dotnet publish apps/desktop/native/windows/TrayLink.Fluent.csproj -c Release -r win-x64 -p:Platform=x64 -o apps/desktop/src-tauri/binaries/windows-ui
$env:TRAY_LINK_FLUENT_UI = (Resolve-Path apps/desktop/src-tauri/binaries/windows-ui/TrayLink.Fluent.exe).Path
cargo run --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

The preview uses its own config directory. On first use, the desktop app and CLI initialize it from the previous app's shared `TrayLink/config.json` when that file exists. They preserve projects, preferences and other stored values. Existing Rust profiles take precedence. The older vs-tray import remains available through Settings and `tlink migrate`.

Set `TRAY_LINK_PREVIEW_CONFIG_DIR` to an absolute scratch directory to isolate a test from the previous installation. Set `TRAY_LINK_PREVIEW_UPGRADE_SOURCE_DIR` to an absolute directory containing a fixture `config.json` to exercise first-run adoption. Use disposable project paths.

To build a local macOS app bundle, run from `apps/desktop`.

```sh
npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build --debug --bundles app --config '{"bundle":{"active":true}}'
```

To include the Rust `tlink` executable in the macOS bundle, run these commands from `apps/desktop`.

```sh
node build-cli.mjs
npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build --debug --bundles app --config src-tauri/tauri.cli.conf.json
```

Pass the same target triple to `node build-cli.mjs` and `tauri build --target` when building for a different architecture. Use `universal-apple-darwin` for one macOS bundle containing both Apple Silicon and Intel executables. The universal build needs both `aarch64-apple-darwin` and `x86_64-apple-darwin` Rust targets and uses `lipo` from Xcode. Run `bash verify/macos-universal-bundle.sh "BUNDLE.app"` from the repository root to check both architectures in the desktop and CLI executables.

The macOS package uses the existing native macOS app icon. Run `bash verify/macos-bundle-icon.sh "BUNDLE.app"` from the repository root with ImageMagick to compare the bundled icon with that artwork.

macOS opens the popover when Finder reopens the running app or delivers a supported file or URL. The status item accepts APK, IPA, APP and GZ drags, and the package advertises APK, IPA and GZ as alternate document associations. To check Launch Services and the registered AppKit drag destination, build with the CLI bundle config and the additional config `{"productName":"Tray Link Input QA","identifier":"com.traylink.rust-input-qa"}`, then run `bash verify/macos-input-runtime.sh "Tray Link Input QA.app"` from the repository root. The check uses a temporary profile and a scratch copy of the QA bundle.

## macOS distribution

The macOS distribution profile keeps the `dev.expo.traylink` bundle identifier and opens the existing `TrayLink/config.json` directly from the desktop and CLI. The native installer and Homebrew can keep using `Contents/Resources/tlink-arm64` and `Contents/Resources/tlink-x64`. The former Electron wrapper can keep using `Contents/Resources/app/.vite/build/cli/index.js`. These paths delegate to the bundled universal command.

Build and verify the universal ZIP from the repository root.

```sh
bash apps/desktop/package-macos.sh artifacts
```

Run `bash verify/macos-installed-bundle.sh "BUNDLE.app"` from the repository root to test the original bundle identity, both CLI paths and invocation through an external symlink. Use `TRAY_LINK_PREVIEW_CONFIG_DIR` for scratch data when testing the distribution bundle.

The **Build (Manual)** workflow option `build-macos` uploads this bundle as `Tray-Link-macOS-universal.zip` under the `macos-rust-distribution-candidate` artifact.

For a signed updater package, pass the HTTPS release asset directory as the second argument to `package-macos.sh`. Set `TAURI_UPDATER_PUBLIC_KEY`, `TAURI_SIGNING_PRIVATE_KEY` and the optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the build environment. The output contains the universal ZIP, `Tray-Link-macOS-universal.app.tar.gz` and `latest.json`, with the same version and archive for both architectures. Local builds use ad hoc signing by default. Set `APPLE_SIGNING_IDENTITY` to sign the bundle with a certificate in your macOS keychain. The updater archive uses a separate signing key.

The **Build and Release** workflow requires a release tag matching the root package version. It publishes the notarized universal ZIP at the existing Homebrew URL, a second ZIP filename recognized by the previous macOS Electron updater, and the signed update archive and manifest. Before publication, the job verifies both notarization tickets, the updater signature with the configured public key, and the signed version and manifest URL against the release. PR and manual candidate builds use ad hoc signing.

Configure the GitHub Actions environment `release` for the official build.

| Kind | Name | Value |
| --- | --- | --- |
| Secret | `APPLE_CERTIFICATE` | Developer ID Application certificate and private key exported as a Base64-encoded `.p12` |
| Secret | `APPLE_CERTIFICATE_PASSWORD` | Password of the exported `.p12` |
| Secret | `APPLE_API_KEY_P8` | Contents of the App Store Connect notarization key |
| Variable | `APPLE_SIGNING_IDENTITY` | Exact Developer ID Application identity from `security find-identity -v -p codesigning` |
| Variable | `APPLE_API_ISSUER` | App Store Connect team key Issuer ID |
| Variable | `APPLE_API_KEY` | App Store Connect team key ID |

For stable releases, set `TAURI_UPDATER_PUBLIC_KEY` in the release environment's **Variables** section and the matching `TAURI_SIGNING_PRIVATE_KEY` and optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in its **Secrets** section. Keep a copy of the signing key in the release team's secret store so future updates can be verified by existing installs. The release job requires the signing pair. Local builds without the pair offer the GitHub release page for manual downloads.

## Linux and Windows packages

Run these commands from `apps/desktop`. Building on Linux requires the Tauri system dependencies for the target architecture. The Tauri 2.13.0 bundler also needs the development package for Ayatana AppIndicator, called `libayatana-appindicator3-dev` on Debian.

```sh
node build-cli.mjs
npm exec --yes --package=@tauri-apps/cli@2.13.0 -- tauri build --bundles deb,rpm --config src-tauri/binaries/tlink-linux.conf.json
```

The Linux packages install the bundled CLI into the app resources. Settings can then install the command on the system PATH. Distribution packages also keep the previous Electron CLI entry point so existing `tlink` wrappers can call the bundled Rust command. On Debian, `bash verify/linux-package.sh PACKAGE.deb` from the repository root checks the registered protocol, private executable path and CLI behavior in a temporary profile. Add `--installed` to check the distribution layout and previous CLI entry point.

Build the Windows NSIS package on Windows. The package script builds the Rust CLI and publishes the WinUI host with its runtime and resource files.

```sh
bash apps/desktop/package-desktop.sh artifacts x86_64-pc-windows-msvc
```

Build distribution packages from the repository root with `bash apps/desktop/package-desktop.sh artifacts` on Linux or in Git Bash on Windows. These packages read the existing `TrayLink/config.json`. The Debian and RPM packages use the `tray-link` package name, `/usr/bin/tray-link`, and `tray-link.desktop`. The desktop entry registers both `tlink:` and `tray-link:` and displays **Tray Link**. The Windows NSIS installer keeps the published `Tray Link-VERSION Setup.exe` filename and installs `tray-link.exe` and `tlink.exe`. It uses its own installer records. Upgrading an existing Squirrel installation still needs interactive validation.

The options `build-linux` and `build-windows` in **Build (Manual)** produce the Linux and Windows packages. Pull requests that change the desktop source build the macOS universal bundle, the Linux DEB and RPM packages and the Windows x64 installer.

For a signed Windows release, pass the HTTPS release asset directory as the third argument to `package-desktop.sh` and set the same Tauri updater key variables used by the macOS release. The Windows setup and `latest-windows.json` must both be published. Existing installations without updater support can move to a signed build using the setup once. The Windows app checks on launch, checks every 30 minutes when enabled in Settings, and downloads and verifies the next installer while the current version stays open. **Restart to Update** runs the passive NSIS update and reopens Tray Link.

## Verify behavior against previous versions

`bash verify/tray-position.sh` runs from the repository root with Node.js, npm and Rust 1.97 or newer. It records the Electron geometry cases and runs the Rust Anything gate against the Rust function used by the preview. The temporary bindings are generated under `.100x/`.

`bash verify/project-list.sh` compares the project list's Rust projection with the TypeScript renderer's reference. The cases cover search, natural sorting, tags, grouping, favorites, collapsed sections, recents and older records with missing values. The Rust popover uses the same projection to render its rows and sections.

`bash verify/cli-projects.sh` builds the Rust CLI preview and replays cases recorded from the existing `tlink`. The cases compare output, exit codes and configuration file changes for all six top-level commands. The script extracts a pinned revision from Git history into a scratch directory and builds the reference CLI there. The CLI uses the same default profile as the Rust preview. For an isolated run, set `TRAY_LINK_PREVIEW_CONFIG_DIR` and, when testing migration, `TRAY_LINK_PREVIEW_LEGACY_DIR`.

On Linux, `bash verify/linux-tray-ui.sh apps/desktop/src-tauri/target/debug/tray-link-desktop` starts an isolated Xvfb display with Openbox and the Xfce panel. It exercises the visible tray icon, focus, dismissal and Settings. The check requires Xvfb, Openbox, Xfce Panel, xdotool, xmessage, xwd, ImageMagick and the D-Bus command-line tools. See the [StatusNotifierItem specification](https://specifications.freedesktop.org/status-notifier-item/latest/status-notifier-item.html) for activation semantics.

Run `bash verify/linux-sway-tray.sh APP_BINARY wayland` and repeat with `xwayland` to exercise the same actions in Waybar. The test uses a headless Sway compositor and requires an unprivileged Linux user and Waybar, WayVNC, Foot, Grim, ImageMagick, Python 3, jq, D-Bus and Xwayland for the Xwayland run. Sway controls where the floating popover appears.

On Linux, `python3 verify/project-removal-ui.py apps/desktop/src-tauri/target/debug/tray-link-desktop` exercises the application with WebKitWebDriver and a temporary profile. Build the preview first and run the check in an X11 session with `tauri-driver`, `WebKitWebDriver` and `xdotool` on PATH. It covers favorites, retrying a failed editor launch, recent history, tag editing and cancellation, grouping, search, pointer reordering and four project removal scenarios. It also exercises macOS-style path truncation in WebKit.

Pass `--upgrade-cli apps/cli-rust/target/debug/tlink-preview` to start that test with a previous profile and check that the CLI sees subsequent changes made in the app. Run `python3 verify/preview-upgrade.py CLI_BINARY` to check CLI-first startup, concurrent writes and `tlink migrate --dry-run`. Add `--desktop APP_BINARY` to also check desktop startup in an empty profile.

The same WebDriver check accepts `--installed-cli CLI_BINARY` to test that the app and CLI work directly in the established `TrayLink` directory. Build both binaries with `--features installed-profile` for that check.

## Parity status

| Surface | Evidence | Work remaining |
| --- | --- | --- |
| Tray and popover | Rust Anything gate passes for Electron geometry. On macOS, the project list uses an AppKit `NSPopover` anchored to the status item, with a transparent WKWebView. A striped backdrop shows the native material blurring what lies behind the popover. The desktop host passed an all-targets Cargo check on Linux ARM64 and a cross-check for the Windows x64 GNU target. | Check click and focus behavior across screens, scales and platforms. Xfce on X11 passed icon activation, focus, outside dismissal and Settings from the tray menu. Verify keyboard and pointer activation in other desktop panels and compositors. |
| Interface | Rust renders the popover and custom editor, terminal and AI forms. On macOS, the Rust and reference popovers were captured over the same backdrop with the same project data. The Portuguese interface added a folder through the native picker and opened Settings. The custom forms were checked for field validation, saving each tool, and the native icon picker. On Linux, Settings was compared with the previous renderer and exercised with a temporary profile. | Compare the remaining states against the released macOS, Linux and Windows apps. |
| Projects and preferences | Rust reads JSON and JSON-encoded legacy values from an isolated configuration. Linux WebDriver exercised project grouping, recents, search, pointer reordering, favorites, tag editing, editor launch and the four removal scenarios. | Import and round-trip actual Electron and native macOS data in fixtures. Check remaining project launches and mutations across the supported desktops. |
| Desktop integrations | Folder and tool launch commands, file pickers, legacy import, launch on login, project disk removal, direct deep links, and Expo loopback requests have Rust handlers. On Linux, enabling and disabling launch on login updated the autostart registration. | Verify launches and legacy import per platform. Check registered OS deep links in packaged applications and finish the remaining platform icons. |
| CLI and distributions | Rust Anything replays the CLI fixture cases against the Rust preview. | Check native terminal launches, interactive selection and remaining error cases. Linux verified install, reinstall and removal of the bundled command. Debian validated the bundled CLI and protocol manifest. The Windows NSIS package contains both executables. Validate the installed command on macOS and Windows and test the signed updater against the distribution channel. |
