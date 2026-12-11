<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/render/starlight-3d-dark-1024.png" />
  <source media="(prefers-color-scheme: light)" srcset="brand/render/starlight-3d-512.png" />
  <img src="brand/render/starlight-3d-512.png" alt="Starlight" width="140" height="140" />
</picture>

# Starlight

**"The grid as a sky"** · Native bento-grid desktop browser for Windows 10 and Windows 11.

</div>

---

Starlight replaces the traditional tab strip with a living bento grid where real web pages (`WebView2`) and sandboxed widgets share the same canvas. Built with **Rust**, **DirectComposition**, and **React + TypeScript**.

## Key Features

- **Native 60 fps composition (`DirectComposition` + `WebView2`)**: hardware-clipped rounded web cards, full-window focus mode (`Esc` to return), and single-commit frame updates over a Windows 11 **Mica** backdrop.
- **Smart bento grid & workspaces**: responsive breakpoints (`12 / 8 / 6 / 4` columns), overlap-free compaction, card groups, constellation edit mode, undo/redo (`Ctrl+Z`), physics-driven **SpaceDock** switcher, and `Ctrl+1…9` workspace shortcuts.
- **True InPrivate isolation & built-in adblocker**: private spaces run in isolated `WebView2` InPrivate profiles (no history, persistent cache, or SQLite widget storage) wiped on close, paired with a native ad and tracker blocker.
- **9 built-in widgets + open SDK (`.slw`)**: *Downloads*, *Bookmarks*, *Calendar*, *RSS*, *Music*, *System Monitor*, *Clipboard*, *Search*, and *Weather*. Widgets run inside isolated iframes over `MessageChannel` backed by a Rust permission broker, with project scaffolding via `create-starlight-widget`.
- **Safe browser migration**: read-only bookmark and history import from Google Chrome, Microsoft Edge, and Mozilla Firefox without touching passwords, cookies, or payment data.
- **Full accessibility**: keyboard-driven grid move/resize mode, AA contrast, labelled regions, and UI Automation (UIA) support for Windows Narrator and NVDA.
- **Signed updater & user-level installer**: per-user installation under `%LOCALAPPDATA%\Programs\Starlight` with SHA-256 + Ed25519 signature verification and automatic startup rollback.

---

## Repository Structure

| Path | Description |
| :--- | :--- |
| `crates/sl-shell` | Main browser executable (`starlight.exe`), Win32 windowing, IPC bridge, and extension/import/widget hosts. |
| `crates/sl-engine` | 3-layer DirectComposition engine, WebView2 composition host, and UIA provider. |
| `crates/sl-core` | Local SQLite persistence (spaces, cards, history, bookmarks, downloads, permissions, profiles, export/import). |
| `crates/sl-ipc` | Typed IPC protocol between UI layers and the native host (including generated TypeScript bindings). |
| `crates/sl-adblock` | Native network blocker and cosmetic filter engine with cached list updates. |
| `crates/sl-widgets` | `.slw` package validator, Ed25519 verification, permission broker, and pinned HTTPS fetcher. |
| `crates/sl-import` | Safe browser profile detection and import for Chrome, Edge, and Firefox. |
| `crates/sl-update` | Update library and launcher stub (`starlight-launcher` / `Starlight.exe`). |
| `ui/` | Base shell (`base.html`) and transparent overlay (`overlay.html`) in React 19 + Vite + strict TypeScript. |
| `packages/` | `widget-sdk`, `create-starlight-widget` CLI, `widgets-examples`, and the 9 `widgets-builtin` packages. |
| `installer/` | `build.ps1`, NSIS installer (`starlight.nsi`), MSIX manifest template, and dev public key. |
| `mobile/android/` | Starlight for Android (Kotlin + Jetpack Compose + WebView): mobile bento grid, tab bar, widgets, private spaces and desktop-compatible backups. See its README. |
| `brand/` | Visual identity, `.ico` icons, MSIX assets, and vector/3D renders. |

The promotional website lives on its own branch: [`website`](https://github.com/bagpotato/Starlight/tree/website).

---

## Requirements

- **OS**: Windows 10 (22H2 or later) or Windows 11 (x64), or **Linux** (GTK 4.12+ and WebKitGTK 6.0 / 2.42+; see [Linux](#linux)).
- **Rust** stable with MSVC toolchain (Visual Studio Build Tools + Windows 10/11 SDK with `rc.exe`).
- **Node.js** (v20+) and **npm**.
- **WebView2 Runtime** (Evergreen; preinstalled on Windows 11).
- **NSIS 3** *(optional, for building the `.exe` setup)*: `winget install NSIS.NSIS`.

---

## Getting Started

### 1. Install frontend and package dependencies

```powershell
npm --prefix ui install
npm --prefix packages\widget-sdk install
npm --prefix packages\widgets-builtin install
```

### 2. Build the UI, built-in widgets, and native binary

```powershell
# Build built-in widgets and pack .slw bundles into release/
npm --prefix packages\widgets-builtin run pack-all

# Build UI bundle (ui/dist)
npm --prefix ui run build

# Build and run Starlight (from an MSVC x64 developer shell)
cargo run -p sl-shell
```

### 3. Development workflows

- **UI only in any browser (mock backend):**
  ```powershell
  npm --prefix ui run dev
  ```
  Open `http://localhost:5173/base.html`.

- **Native shell attached to Vite dev server:**
  ```powershell
  # Terminal 1
  npm --prefix ui run dev

  # Terminal 2
  $env:STARLIGHT_DEV="1"; cargo run -p sl-shell
  ```

### 4. Promotional website

Maintained on the [`website`](https://github.com/bagpotato/Starlight/tree/website) branch:

```powershell
git switch website
npm install
npm run dev
```

---

## Building the Windows Installer

With `packages\widgets-builtin` packed (`pack-all`), run inside an MSVC-enabled PowerShell session:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

Outputs under `installer\out\`:
- `stage\` containing `Starlight.exe` (launcher) and `app-<version>\`
- `starlight-<version>.zip` (signed update payload)
- `Starlight-<version>-setup.exe` (per-user installer when `makensis` is available)

> **Update signing keys:** the keys under `installer/keys/` are for local development only. For public releases, generate an Ed25519 keypair **offline** (`cargo run -p sl-update --example sign-feed -- keygen <dir>`) and point `STARLIGHT_UPDATE_PUBLIC_KEY` to your production public key at build time.

---

## Linux

Starlight runs on Linux with the same UI, bridge, store and widgets; only the platform layer changes:

| Layer | Windows | Linux |
|---|---|---|
| Web engine (`sl-engine`) | `webview2_composition` (WebView2 + DirectComposition) | `webkitgtk` (WebKitGTK 6 + GTK 4) |
| Shell platform (`sl-shell/src/platform`) | `win32` (window, input routing, jump lists, registry) | `linux` (`gtk::Application`, CSD window, `/proc` metrics) |
| Data folder | `%LOCALAPPDATA%\Starlight` | `$XDG_DATA_HOME/starlight` (`~/.local/share/starlight`) |
| Single instance / `starlight <url>` | named mutex + `WM_COPYDATA` | `gtk::Application` over D-Bus |
| Updates | `sl-update` launcher | the package manager |

Not available on Linux yet: browser extensions, widget geolocation, network-level ad blocking (cosmetic filtering works), Snap Layouts.

**Dependencies** — Debian/Ubuntu: `sudo apt install build-essential pkg-config libgtk-4-dev libwebkitgtk-6.0-dev`; Fedora: `sudo dnf install gtk4-devel webkitgtk6.0-devel`; Arch: `sudo pacman -S gtk4 webkitgtk-6.0`; NixOS: `nix-shell` (uses `shell.nix`).

```bash
npm --prefix ui ci && npm --prefix ui run build
cargo run -p sl-shell                      # STARLIGHT_DEV=1 for the Vite dev server
packaging/linux/install.sh                 # build + install into ~/.local (menu entry and icon included)
```

---

## Testing & Verification

```powershell
# Rust workspace tests & strict clippy lints
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# UI typecheck & tests
npm --prefix ui run typecheck
npm --prefix ui test

# SDK, template CLI, and built-in widgets
npm --prefix packages\widget-sdk test
npm --prefix packages\create-starlight-widget test
npm --prefix packages\widgets-builtin test
```

---

## Credits & Animated Backgrounds

Starlight's built-in **Star-Vids** animated space wallpapers — custom procedural Canvas2D botanical and celestial animations that dynamically adapt the browser's accent and surface colors to match each theme — are inspired by [Type Garden](https://type-garden.vercel.app/).

---

## License

Licensed under the [MIT License](LICENSE.md).
