<a id="readme-top"></a>

<div align="center">

  <h1>Ferox Browser</h1>

  <p>
    <strong>Windows desktop web browser written in Rust on Edge WebView2 with native <code>adblock-rust</code> filtering, Manifest V3 extensions, Windows DPAPI password storage, and silent installer auto-updates.</strong>
  </p>

  <p>
    <a href="https://github.com/bbnahihi/ferox-browser/releases/latest">
      <img src="https://img.shields.io/badge/Version-1.2.1-blue?style=flat-square" alt="Version 1.2.1">
    </a>
    <a href="https://github.com/bbnahihi/ferox-browser/actions/workflows/ci.yml">
      <img src="https://github.com/bbnahihi/ferox-browser/actions/workflows/ci.yml/badge.svg" alt="Windows CI">
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/License-MIT-green?style=flat-square" alt="MIT License">
    </a>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20(x64)-0078D6?style=flat-square" alt="Platform Windows 10/11 x64">
    <img src="https://img.shields.io/badge/Rust-Edition%202021-orange?style=flat-square" alt="Rust Edition 2021">
  </p>

  <p>
    <a href="#about-the-project">About</a> ·
    <a href="#quickstart--installation">Quickstart &amp; Installation</a> ·
    <a href="#usage-patterns">Usage Patterns</a> ·
    <a href="#architecture--internals">Architecture</a> ·
    <a href="https://github.com/bbnahihi/ferox-browser/releases/latest">Releases</a> ·
    <a href="https://github.com/bbnahihi/ferox-browser/issues">Report Issue</a>
  </p>

</div>

---

## Table of Contents

- [About The Project](#about-the-project)
  - [Key Capabilities](#key-capabilities)
- [Requirements & Prerequisites](#requirements--prerequisites)
  - [Host & OS Compatibility](#host--os-compatibility)
  - [Runtimes & Toolchain Constraints](#runtimes--toolchain-constraints)
  - [External Dependencies & Services](#external-dependencies--services)
- [Quickstart & Installation](#quickstart--installation)
  - [Installer Download (Windows x64)](#installer-download-windows-x64)
  - [Building from Source](#building-from-source)
- [Usage Patterns](#usage-patterns)
  - [CLI Invocation](#cli-invocation)
  - [Internal Pages](#internal-pages)
  - [Trying the Sample MV3 Extension](#trying-the-sample-mv3-extension)
  - [Keyboard Shortcuts](#keyboard-shortcuts)
- [Architecture & Internals](#architecture--internals)
  - [Repository Topology](#repository-topology)
  - [Internal Execution Lifecycle](#internal-execution-lifecycle)
  - [Data Paths & Credential Storage](#data-paths--credential-storage)
- [Verification & Testing](#verification--testing)
- [Troubleshooting / FAQ](#troubleshooting--faq)
- [Versioning & Releases](#versioning--releases)

---

## About The Project

Ferox Browser is a native Win32 desktop shell built in Rust that embeds Microsoft Edge WebView2 (`webview2-com` `0.39.1`) for Chromium rendering while keeping browser chrome, tab state, ad filtering, credential storage, and update delivery in local Rust modules.

Instead of bundling a separate Chromium binary or delegating storage and content filtering exclusively to browser extensions, Ferox intercepts network requests in `WebResourceRequested` via `adblock` (`0.13.7`), persists state in a local SQLite WAL database (`rusqlite` `0.32`), encrypts saved passwords with Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`), and delivers updates through a silent Inno Setup installer verified against `SHA256SUMS.txt`.

```
+-----------------------------------------------------------------------------+
|                        Win32 Host (src/window/)                             |
|            BrowserWindow + Single-Instance IPC (WM_COPYDATA)                |
+--------------------------------------+--------------------------------------+
                                       |
                                       v
+-----------------------------------------------------------------------------+
|                         BrowserApp (src/app/)                               |
|     Tabs, Workspaces, Split View, Popups, Media Bar, Commands & Events      |
+-------+-------------------+----------------------+-------------------+------+
        |                   |                      |                   |
        v                   v                      v                   v
+---------------+   +---------------+   +--------------------+   +------------+
| WebView2 Host |   | AdblockEngine |   | SQLite WAL + DPAPI |   | Updater    |
| src/webview/  |   | adblock 0.13  |   | src/storage/       |   | src/       |
| ui/shell.html |   | + YouTube JS  |   | src/security.rs    |   | updater.rs |
| ui/popup.html |   | + MV3 Ext.    |   | (%LOCALAPPDATA%)   |   | SHA-256 +  |
| Content Tabs  |   | src/extensions|   |                    |   | Inno Setup |
+---------------+   +---------------+   +--------------------+   +------------+
```

### Key Capabilities

- **Chromium Rendering (`webview2-com` `0.39.1`)**: Hosts Edge WebView2 tabs with DevTools (`F12`), HTML5/CSS3/JS support, zoom controls, printing (`Ctrl+P`), and per-site permission and cookie management.
- **Network & Cosmetic AdBlock (`adblock` `0.13.7`)**: Evaluates subresources in `WebResourceRequested`, injects cosmetic CSS rules on page load, ships offline baseline filters in `assets/default_filters.txt`, and refreshes 8 built-in filter lists (`EasyList`, `EasyPrivacy`, `Peter Lowe's Ad & Tracking List`, `uBlock Origin Quick Fixes`, `EasyList Cookie`, `URLHaus Malware Filter`, `Phishing Army Blocklist`, and `uBlock Origin Badware Risks`). Dedicated YouTube handling (`src/scripts/youtube_adblock.js`) strips `adPlacements`, `playerAds`, and `adSlots` payloads and mutes/fast-forwards SSAI streams. Whitelists, custom Adblock Plus rules, and blocked logs live at `ferox://adblock`.
- **Chrome & Edge Extensions (Manifest V3)**: Enables `AreBrowserExtensionsEnabled` on the WebView2 profile, installs unpacked folders, `.zip`/`.crx` archives, or extensions directly from Chrome Web Store detail URLs / 32-character IDs (`src/extensions.rs`, `ferox://extensions`, and `#btnInstallWebstore` in the omnibox), displays pinned extension icons on the toolbar, and opens `chrome-extension://<id>/<default_popup>`. Includes `sample-extensions/dark-boost`.
- **Password Manager v2 (`ferox://passwords`, `src/security.rs`, `src/scripts/password_bridge.js`)**: Encrypts stored passwords per Windows user with DPAPI (`CryptProtectData` / `CryptUnprotectData` using `CRYPTPROTECT_UI_FORBIDDEN`) in SQLite table `saved_passwords`, disables WebView2's built-in prompt, traverses open Shadow DOM roots and 2-step logins (`sessionStorage` fallback), imports `.csv`/`.json` exports from Zen, Firefox, Chrome, Edge, Brave, Cốc Cốc, Vivaldi, Opera, Bitwarden, 1Password, and KeePass (`parse_passwords_universal`), and exports/restores AES-256-GCM encrypted backups (`.feroxpass`, PBKDF2-HMAC-SHA256 `100,000` rounds).
- **Multi-Window, Workspaces, Tab Folders & Split View**: Launches independent browser windows sharing the SQLite WAL database (`Ctrl+N`, `--new-window`, or tab context *Move tab to new window*), groups non-pinned tabs into collapsible colored Tab Folders (`ui/shell_sidebar.js`), organizes vertical tabs into Workspaces (`Ctrl+Alt+Left` / `Ctrl+Alt+Right`), renders two tabs side by side in Split View (`Ctrl+Shift+S`), auto-hides top chrome (`Ctrl+Alt+T`), supports bulk tab QoL (*Close Other Tabs*, *Close Tabs Below*, *Close Duplicate Tabs*, *Reload Tab*, *Copy Markdown Link*, *Bookmark All Open Tabs*, middle-click Home/Bookmarks, double-click empty tab space, and restored Tab Folders on `Ctrl+Shift+T`), Omnibox keyword search (`@g`, `@yt`, `@gh`, `@w`, `@ddg`, `@mdn`, `@r`, `@npm`) plus Paste & Go (`Ctrl+Shift+V`), and includes Command Palette (`Ctrl+K` / `Ctrl+Shift+P`), Side Panel (`Ctrl+Alt+P`), Reader Mode (`Ctrl+Alt+R`), Glance link preview, Clean URL copy (`Ctrl+Shift+C`), InPrivate tabs (`Ctrl+Shift+N`), Browser Lock (`Ctrl+Shift+L`), and inactive Tab Sleeping.
- **Encrypted Folder Sync (`src/sync.rs`)**: Synchronizes bookmarks, passwords, workspaces, web panels, AdBlock rules/whitelists, and portable settings into a shared local or cloud-synced directory (`ferox-sync-v1.feroxsync`, encrypted with AES-256-GCM + PBKDF2-HMAC-SHA256), merging additions and newer password timestamps automatically on startup and primary window close when `sync_auto_enabled` is turned on.
- **Frameless Video Miniplayer, Hover Trigger & Auto-PiP**: Controls playback and volume from `#zenMediaBar` at the bottom of the sidebar (`Ctrl+Shift+M`), pops out videos from a floating hover pill (`hover_miniplayer_btn`) or `Alt+P`, and optionally auto-detaches playing video when switching tabs (`auto_pip_on_tab_switch`), returning smoothly when navigating back. Supports drag-anywhere movement, 8-edge resizing, a one-click **Hide Miniplayer (keep playing)** button that keeps playback running in the background without switching tabs (`miniplayer_pause_on_close`), and hover HUD controls with Trusted Types–compliant pure DOM construction (`src/scripts/media_bridge.js`).
- **Silent Automatic Updates (`src/updater.rs` & `installer/ferox-browser.iss`)**: Checks GitHub Releases 8 seconds after launch and every 6 hours when `auto_update_app` is enabled, downloads the installer, verifies its SHA-256 hash against `SHA256SUMS.txt`, and executes Inno Setup silently (`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS`, adding `/relaunch=1` when applying immediately or omitting it to apply quietly on window exit).
- **Windows Integration & Browser Importer**: Enforces single-instance execution via Win32 mutex and forwards external URLs or local files over `WM_COPYDATA` (`src/os_integration.rs`). Registers under Windows Default Apps and discovers profiles via Registry (`StartMenuInternet`) and AppData (`src/importer/`) for Zen, Firefox, Cốc Cốc, Edge, Brave, Chrome, Comet, Vivaldi, Opera, and Arc, requiring explicit confirmation before reading temporary file copies. Supports Netscape Bookmarks HTML import/export.
- **Local Persistence & Bilingual Interface**: Stores history, bookmarks, downloads, workspaces, sessions, web panels, and credentials in `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\ferox.db` (SQLite WAL mode) with English (default) and Vietnamese translations and Dark/Light themes.

---

## Requirements & Prerequisites

### Host & OS Compatibility

- **Operating System**: Windows 10 or Windows 11 (`x64` / `x64compatible`, per `installer/ferox-browser.iss`).
- **WebView2 Runtime**: Microsoft Edge WebView2 Evergreen Runtime (preinstalled on Windows 11 and most updated Windows 10 installations).

### Runtimes & Toolchain Constraints

Needed only when building Ferox Browser or its Windows installer from source:

| Tool / Component | Constraint / Version | Purpose & Source Reference |
| :--- | :--- | :--- |
| **Rust Toolchain** | Edition `2021`, `x86_64-pc-windows-msvc` | Compiles `ferox-browser.exe` (`Cargo.toml` -> `edition = "2021"`) |
| **Windows 10/11 SDK (`rc.exe`)** | Optional (`x64\rc.exe`) | Compiles `assets/ferox.ico` into `.exe` resource via `build.rs` (skips with a Cargo warning if absent) |
| **Inno Setup 6 (`ISCC.exe`)** | Optional (Packaging only) | Compiles `installer/ferox-browser.iss` into `FeroxBrowser-Setup-1.2.1-windows-x64.exe` |
| **Node.js** | Optional (Syntax checks) | Runs `node --check` against `ui/*.js` and `src/scripts/*.js` |

### External Dependencies & Services

| Dependency | Protocol / Type | Criticality | Offline / Failure Behavior |
| :--- | :--- | :--- | :--- |
| **Microsoft Edge WebView2 Runtime** | Local COM (`webview2-com` `0.39.1`) | Hard | Application exits cleanly if WebView2 environment creation fails |
| **GitHub Releases API** (`api.github.com/repos/bbnahihi/ferox-browser/releases/latest`) | HTTPS REST (`ureq` `2`) | Soft | Update check reports failure without interrupting browsing |
| **AdBlock Filter Hosts** (`easylist.to`, `pgl.yoyo.org`, `ublockorigin.github.io`, `secure.fanboy.co.nz`, `malware-filter.gitlab.io`, `phishing.army`) | HTTPS (`ureq` `2`) | Soft | Uses cached lists on disk and embedded `assets/default_filters.txt` |

---

## Quickstart & Installation

### Installer Download (Windows x64)

Ferox Browser is distributed as an installer-only package at [GitHub Releases](https://github.com/bbnahihi/ferox-browser/releases/latest):

1. Download `FeroxBrowser-Setup-1.2.1-windows-x64.exe` and `SHA256SUMS.txt`.
2. Verify the installer digest in PowerShell before launching:
   ```powershell
   Get-FileHash .\FeroxBrowser-Setup-1.2.1-windows-x64.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```
3. Run `FeroxBrowser-Setup-1.2.1-windows-x64.exe`. The installer defaults to per-user installation (`PrivilegesRequired=lowest`, with an optional prompt for all-user installation), creates Start Menu and optional Desktop shortcuts, registers Windows Default Apps entries, and enables silent background updates. Because the community installer is not signed with a commercial Authenticode certificate, Windows SmartScreen may show a first-run prompt — verify `SHA256SUMS.txt` above before running.

### Building from Source

1. **Clone the repository:**
   ```powershell
   git clone https://github.com/bbnahihi/ferox-browser.git
   cd ferox-browser
   ```

2. **Run tests and build the release binary:**
   ```powershell
   cargo test
   cargo build --release
   .\target\release\ferox-browser.exe
   ```

3. **(Optional) Package the Windows installer with Inno Setup 6:**
   ```powershell
   iscc installer\ferox-browser.iss
   # Output: target\dist\FeroxBrowser-Setup-1.2.1-windows-x64.exe
   ```

---

## Usage Patterns

### CLI Invocation

Parsed by `src/os_integration.rs::parse_cli_args` and `src/main.rs::resolve_data_dir`:

```powershell
# Launch or forward URLs / local files (.html, .pdf, .svg, .webp) to the running instance
.\target\release\ferox-browser.exe https://example.com .\sample.html

# Launch an isolated development instance using the data-dev directory and dev window class
.\target\release\ferox-browser.exe --dev

# Open an additional browser window sharing the same profile and database (optionally starting in Private mode)
.\target\release\ferox-browser.exe --new-window https://example.com
.\target\release\ferox-browser.exe --new-window --private
```

### Internal Pages

Registered in `src/urls.rs::INTERNAL_PAGES` and mapped from `ferox://<slug>` to `https://ferox.app/<slug>.html`:

| URL | Purpose |
| :--- | :--- |
| `ferox://newtab` | New Tab page and search box |
| `ferox://adblock` | Filter lists, custom rules, domain whitelist, and blocked request log |
| `ferox://extensions` | MV3 extension installer (Unpacked / `.zip` / `.crx`) and toolbar pinning |
| `ferox://history` | Browsing history search, deletion, and browser import |
| `ferox://bookmarks` | Two-column Bookmark Manager with folders, live search, sorting, inline editing, bulk delete, open-folder tabs, and Netscape HTML / browser import & export |
| `ferox://downloads` | Download queue with pause, resume, cancel, and folder reveal |
| `ferox://passwords` | DPAPI-encrypted credential manager, password generator, and origin editor |
| `ferox://settings` | Categorized 8-tab settings workspace with instant search, embedded Bookmark Manager, privacy/security, sync, browser importer, updater, and shortcuts reference |

### Trying the Sample MV3 Extension

1. Click the Extensions button on the toolbar or navigate to `ferox://extensions`.
2. Select **Load Unpacked** (`Nạp thư mục Unpacked`) and choose `sample-extensions\dark-boost`.
3. Pin or click the **Dark Boost** toolbar icon to toggle high-contrast dark mode on websites.

### Keyboard Shortcuts

Defined in `src/shortcuts.rs::match_shortcut`:

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+T` | Open a new tab |
| `Ctrl+N` | Open a new browser window |
| `Ctrl+W` | Close current tab |
| `Ctrl+Shift+T` | Reopen last closed tab |
| `Ctrl+Shift+N` | Open InPrivate tab |
| `Ctrl+Shift+L` | Lock browser |
| `Ctrl+K` / `Ctrl+Shift+P` | Open Command Palette |
| `Ctrl+Shift+S` | Toggle Split View |
| `Ctrl+Alt+S` | Toggle vertical sidebar |
| `Ctrl+Alt+T` | Toggle auto-hide top toolbar |
| `Ctrl+Alt+P` | Toggle Side Panel |
| `Ctrl+Alt+R` | Toggle Reader Mode |
| `Ctrl+Shift+X` | Capture screenshot |
| `Ctrl+Shift+M` | Open Media Controls popup |
| `Ctrl+Shift+C` | Copy cleaned URL (strips tracking parameters) |
| `Ctrl+M` | Mute or unmute active tab |
| `Alt+P` | Toggle borderless Video Miniplayer |
| `Ctrl+Alt+Left` / `Ctrl+Alt+Right` | Switch to previous / next Workspace |
| `Ctrl+1` .. `Ctrl+9` | Switch to tab 1–9 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle tabs forward / backward |
| `Ctrl+L` / `Alt+D` / `F6` | Focus omnibox |
| `Ctrl+Shift+V` | Paste & Go (inside omnibox) |
| `Ctrl+F` | Find in page |
| `Ctrl+D` | Toggle bookmark for active tab |
| `Ctrl+Shift+D` | Bookmark all open web tabs in active workspace |
| `Ctrl+Shift+O` | Open `ferox://bookmarks` |
| `Ctrl+Shift+B` | Toggle bookmarks bar |
| `Ctrl+H` / `Ctrl+J` | Open `ferox://history` / `ferox://downloads` |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / Zoom out / Reset zoom |
| `Ctrl+P` | Print page |
| `F5` / `Ctrl+R` | Reload active tab |
| `Ctrl+Shift+R` / `Ctrl+F5` | Hard reload active tab (bypass cache) |
| `F11` | Toggle fullscreen |
| `F12` / `Ctrl+Shift+I` | Open DevTools |
| `Alt+Left` / `Alt+Right` | Navigate back / forward |
| `Esc` | Smart Escape: dismiss Glance / popup / find bar / F11 fullscreen, stop active load, escape omnibox, or pass cleanly through to webpage dialogs and HTML5 fullscreen video |

---

## Architecture & Internals

### Repository Topology

```
.
├── assets/
│   ├── default_filters.txt       # Embedded offline fallback AdBlock filter rules
│   └── ferox.ico                 # Application & installer icon embedded via build.rs
├── installer/
│   └── ferox-browser.iss         # Inno Setup 6 script producing the x64 Windows installer
├── sample-extensions/
│   └── dark-boost/               # Sample Manifest V3 extension
├── src/
│   ├── app/                      # Core controller: tabs, workspaces, panels, popups, events, commands
│   ├── importer/                 # Registry/AppData browser discovery, SQLite/JSON readers, HTML codec
│   ├── scripts/                  # Injected JS bridges (AdBlock, YouTube, Media, Password, Glance, Reader)
│   ├── storage/                  # SQLite WAL persistence (schema, browsing data, saved_passwords)
│   ├── webview/                  # WebView2 environment creation, lifecycle, MV3 & privacy setup
│   ├── window/                   # Win32 window creation, DPI layout, chrome header, overlays, dialogs
│   ├── adblock_engine.rs         # adblock-rust engine compilation, list updater, threat engine
│   ├── extensions.rs             # Unpacked / ZIP / CRX extension extraction and manifest parsing
│   ├── ipc.rs                    # UiCommand enums and BrowserStateSnapshot payloads
│   ├── security.rs               # Windows DPAPI, AES-256-GCM vaults, CSV/JSON import, autofill scripts
│   ├── shortcuts.rs              # Keyboard shortcut mapping
│   ├── sync.rs                   # Encrypted folder/cloud sync engine (ferox-sync-v1.feroxsync)
│   ├── ui_assets.rs              # Extracts embedded ui/ assets to disk for ferox.app hosting
│   ├── updater.rs                # GitHub Releases check, SHA-256 verification, silent installer launch
│   └── main.rs                   # Entry point, single-instance lock, initialization, Win32 message loop
├── ui/                           # Internal HTML/CSS/JS bundles served on ferox.app
├── app.manifest                  # DPI-awareness and Windows compatibility manifest
├── build.rs                      # Embeds app.manifest, VS_VERSION_INFO, and assets/ferox.ico via rc.exe
└── Cargo.toml                    # Package metadata (version 1.2.1) and crate dependencies
```

### Internal Execution Lifecycle

<details>
  <summary><strong>Click to trace startup and event flow from <code>src/main.rs</code></strong></summary>

1. **CLI & Single Instance (`src/os_integration.rs`)**: `parse_cli_args` extracts `--dev`, URLs, and local file paths; `acquire_single_instance` either claims the instance mutex or forwards startup arguments over `WM_COPYDATA` (`COPYDATA_OPEN_URLS`) to an existing window and exits.
2. **Storage & UI Extraction (`src/storage/`, `src/ui_assets.rs`)**: Initializes `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\ferox.db` (or `data-dev` under `--dev`) in SQLite WAL mode, loads `BrowserSettings`, and writes embedded `ui/` assets to disk for the virtual host.
3. **Parallel AdBlock & WebView2 Setup**: `AdblockEngine::from_init_config` compiles filter lists on a background thread while `create_environment` initializes the Edge WebView2 environment and main `BrowserWindow` (`CreateWindowExW`).
4. **Application Loop (`src/app/`)**: Restores tabs/workspaces/extensions/pinned panels, starts `TIMER_AUTO_UPDATE` (8 seconds initial delay, 6-hour interval when `auto_update_app` is enabled), and pumps Win32 messages alongside `mpsc::Receiver<AppEvent>`.
5. **Shutdown**: Saves session state and settings; if `pending_update_installer` was staged by background auto-update, runs `launch_silent_installer` without `/relaunch=1` to upgrade silently after close.

</details>

### Data Paths & Credential Storage

- **SQLite Database**: `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\ferox.db` (tables for settings, bookmarks, history, downloads, workspaces, sessions, web panels, custom rules, filter list preferences, extensions, and `saved_passwords`).
- **WebView2 Profile**: `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\profile\` (isolated to `data-dev\` when `--dev` is passed).
- **AdBlock Cache**: `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\adblock\`.
- **Credential & Sync Protection (`src/security.rs`, `src/sync.rs`)**: Passwords in SQLite are encrypted using `CryptProtectData` with `CRYPTPROTECT_UI_FORBIDDEN` + application entropy (`dpapi:v2:`) and decrypted on demand with origin verification. Cross-device `.feroxpass` backups and `.feroxsync` files use PBKDF2-HMAC-SHA256 (`600,000` iterations in v2) + `AES-256-GCM` with authenticated header AAD (`aes-gcm` `0.10`), while maintaining backward compatibility with v1 vaults.

---

## Verification & Testing

Run the full verification suite locally before tagging or building a release:

```powershell
# 1. Run Rust unit tests
cargo test

# 2. Enforce Clippy lints with warnings treated as errors
cargo clippy --all-targets -- -D warnings

# 3. Validate syntax across all UI and injected scripts (optional, requires Node.js)
Get-ChildItem ui\*.js, src\scripts\*.js | ForEach-Object { node --check $_.FullName }

# 4. Build optimized release executable
cargo build --release
```

---

## Troubleshooting / FAQ

| Symptom | Likely Cause | Fix / Action |
| :--- | :--- | :--- |
| **Browser exits immediately with WebView2 error** | Microsoft Edge WebView2 Runtime is missing or corrupted | Install the Microsoft Edge WebView2 Evergreen Runtime (`x64`) |
| **Build warning: `rc.exe not found ... skipping ferox.ico resource embedding`** | Windows SDK `rc.exe` is not on `PATH` or under `Windows Kits\10\bin\*\x64\` | Install Windows 10/11 SDK to embed the `.exe` icon; compilation still succeeds without it |
| **Auto-update does not download or reports checksum mismatch** | Release lacks `FeroxBrowser-Setup-<version>-windows-x64.exe` or `SHA256SUMS.txt` has a UTF-8 BOM / wrong hash | Ensure `SHA256SUMS.txt` is UTF-8 without BOM and matches `Get-FileHash <installer> -Algorithm SHA256` |
| **Saved passwords fail to appear or decrypt after copying `ferox.db` to another PC/user** | Windows DPAPI binds encryption keys to the local Windows user credentials | Export an encrypted `.feroxpass` backup or enable Encrypted Folder Sync (`ferox-sync-v1.feroxsync`) before switching machines |

---

## Versioning & Releases

- **Current Version**: `1.2.1` (defined in `Cargo.toml`, `app.manifest`, `build.rs`, and `installer/ferox-browser.iss`).
- **Release Format**: Windows x64 installer (`FeroxBrowser-Setup-1.2.1-windows-x64.exe`) paired with `SHA256SUMS.txt` on [GitHub Releases](https://github.com/bbnahihi/ferox-browser/releases).
- **v1.2.1 Highlights**:
  - **Silent Auto-Update Reliability**: Releases the single-instance mutex prior to spawning the silent updater and waits gracefully in Inno Setup before `CloseApplications` runs, preventing silent upgrade aborts from earlier versions.
  - **Video Miniplayer & Fullscreen Polish**: Fixes double-click WebView2 resize bounds, restores minimized Miniplayer windows cleanly, restricts `Alt+P` to media tabs, guards the hover PiP trigger to top-level frames with origin checks, cleans up Shadow DOM / stream listeners on exit, and restores browser chrome after switching tabs out of HTML5 fullscreen.
  - **Autofill, Popup Guard & AdBlock Accuracy**: Makes the Password Manager bridge Trusted-Types CSP compliant (pure DOM/SVG), prevents `Enter` from overwriting unsaved usernames, preserves multi-step login intent across navigations, improves top-frame popup guard and SPA download handling, and fixes cross-host navigation classification and YouTube overlay cleanup.
  - **Privacy, Zoom & UI Reliability**: Isolates `--private` windows from primary sessions and keeps Private Mode downloads/blocked logs off disk, guards sensitive prompts while locked, restores working per-site zoom persistence, fixes Bookmarks Bar overflow and canonical bar folder naming, and preserves unsaved Settings edits across theme/folder picker updates.

<p align="right">(<a href="#readme-top">↑ Back to Top</a>)</p>
