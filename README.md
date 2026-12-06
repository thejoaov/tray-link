<h1 align="center">Tray Link</h1>

<div align="center">
  <img src="assets/icon@3x.png" alt="Tray Link icon" width="90" />

  <p>System tray app to quickly open and manage your local and remote projects.</p>

  <p>
    <a href="https://github.com/thejoaov/tray-link/graphs/contributors">
      <img src="https://img.shields.io/github/contributors/thejoaov/tray-link" alt="Contributors" />
    </a>
    <a href="https://github.com/thejoaov/tray-link/releases">
      <img src="https://img.shields.io/github/v/release/thejoaov/tray-link?include_prereleases&label=latest" alt="Latest release" />
    </a>
  </p>
</div>

## Overview

Tray Link helps you keep your favorite projects one click away from the menu bar/tray.

Documentation: [tray-link-docs.vercel.app](https://tray-link-docs.vercel.app)

With it, you can:

- Open a project folder quickly
- Open projects directly in your preferred editor
- Open projects in your preferred terminal
- Open repositories in GitHub Desktop
- See the current Git branch, local changes, and commits ahead of or behind its upstream
- Open projects over SSH or in WSL using a terminal or VS Code Remote
- Back up projects, tags, favorites, and preferences to JSON, and remap folders when restoring on another machine
- Use the app in Portuguese (Brazil), English, or Spanish

## Repository structure

- `apps/desktop` contains the Rust desktop app and its WebView assets.
- `apps/cli-rust` contains the `tlink` command.
- `crates` contains shared Rust configuration, project and tool logic.
- `apps/docs` contains the documentation site.

## Run locally

Use Rust 1.99.1 and install the platform dependencies in the [Rust desktop guide](apps/desktop/README.md).

```sh
cargo +1.99.1 run --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
cargo +1.99.1 run --locked --manifest-path apps/cli-rust/Cargo.toml -- --help
```

For the documentation site, use Node.js 22 and Bun. Run `bun install --frozen-lockfile`, then `bun run docs:dev`.

## Download

Prebuilt binaries are available in [Releases](https://github.com/thejoaov/tray-link/releases).

### Install with Homebrew (macOS)

```bash
brew tap thejoaov/tap
brew install --cask tray-link
```

The Homebrew cask installs both `Tray Link.app` and the `tlink` CLI.

To update later:

```bash
brew upgrade --cask tray-link
```

### Homebrew maintainers

- Cask file: [`thejoaov/homebrew-tap`](https://github.com/thejoaov/homebrew-tap)
- Release sync workflow: `.github/workflows/homebrew-cask-sync.yml`

## macOS signing

The release workflow signs and notarizes official macOS builds. Candidate builds use ad hoc signing. See the [Rust desktop guide](apps/desktop/README.md) for the release workflow details.

## License and attribution

This project is heavily inspired by the excellent work of [Expo Orbit](https://github.com/expo/orbit).

This project is licensed under the MIT License. See [LICENSE.md](LICENSE.md).
