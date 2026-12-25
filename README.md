<a id="readme-top"></a>

<div align="center">

  <img src="assets/ferox.ico" width="88" alt="Ferox Browser icon" />

  <h1>Ferox Browser</h1>

  <p>
    <strong>Fast, privacy-first Windows 10/11 desktop browser written in Rust on Edge WebView2 — with native <code>adblock-rust</code>, Chrome Web Store extensions, live RAM control, TPM 2.0 password vault, and encrypted sync.</strong>
  </p>

  <p>
    <a href="https://github.com/bbnahihi/ferox-browser/releases/latest">
      <img src="https://img.shields.io/badge/Version-1.3.1-blue?style=flat-square" alt="Version 1.3.1" />
    </a>
    <a href="https://github.com/bbnahihi/ferox-browser/actions/workflows/ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/bbnahihi/ferox-browser/ci.yml?branch=main&style=flat-square&label=Windows%20CI" alt="Windows CI" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/License-MIT-green?style=flat-square" alt="MIT License" />
    </a>
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20(x64)-0078D6?style=flat-square" alt="Platform Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/Rust-Edition%202021-orange?style=flat-square" alt="Rust Edition 2021" />
    <img src="https://img.shields.io/badge/Engine-Edge%20WebView2-0ea5e9?style=flat-square" alt="Edge WebView2" />
  </p>

  <p>
    <a href="https://github.com/bbnahihi/ferox-browser/releases/latest/download/FeroxBrowser-Setup-1.3.1-windows-x64.exe"><strong>Download for Windows</strong></a> ·
    <a href="#visual-showcase">Showcase</a> ·
    <a href="#feature-highlights">Features</a> ·
    <a href="#project-status--limitations">Status</a> ·
    <a href="#installation">Install</a> ·
    <a href="#architecture--internals">Architecture</a> ·
    <a href="https://github.com/bbnahihi/ferox-browser/issues">Report Issue</a>
  </p>

</div>

<p align="center">
  <img src="docs/screenshots/hero-dark.png" alt="Ferox Browser — Dark mode with Aurora backdrop, Workspaces, Tab Folders, Live RAM Monitor, and AdBlock" width="100%" />
</p>

---

## Visual Showcase

<table>
  <tr>
    <td width="33%" align="center">
      <img src="docs/screenshots/newtab-light.png" alt="Ferox Browser Soft Light mode with Ocean wallpaper" />
      <br />
      <sub><strong>Soft Light Mode &amp; Wallpapers</strong> — Ocean backdrop, quick customize drawer, and clean vertical tabs</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/settings-appearance.png" alt="Ferox Browser Appearance settings with 14 accents and wallpapers" />
      <br />
      <sub><strong>Personalization Engine</strong> — Dark/Light themes, 14 solid &amp; gradient accents, and New Tab wallpapers</sub>
    </td>
    <td width="33%" align="center">
      <img src="docs/screenshots/memory-adblock.png" alt="Ferox Browser Live RAM Monitor popup and AdBlock dashboard" />
      <br />
      <sub><strong>Live RAM Control &amp; AdBlock</strong> — Multi-process memory breakdown, 1-click tab sleep, and <code>adblock-rust</code></sub>
    </td>
  </tr>
</table>

---

## Why Ferox Browser?

Ferox pairs a native **Win32 + Rust** host with Windows' built-in **Edge WebView2 (Chromium)** runtime—giving you modern web compatibility without bundling a second Chromium binary, while keeping ad blocking, credentials, sync, and window state under your control.

- **Native `adblock-rust` Engine**: Uses Brave's open-source filter engine with 8 auto-updating lists, and checks requests from pages, cross-origin iframes, and shared/service workers. Adds cosmetic CSS and dedicated YouTube ad stripping.
- **Live RAM Monitor & Auto-Sleep Ceiling**: Measures real multi-process Private Working Set (`GetProcessInfos` + `GetProcessMemoryInfo`), shows live MB/GB usage in the toolbar, puts background tabs to sleep in one click, and enforces an optional memory ceiling.
- **Zero-Cloud Privacy & Hardware-Backed Vault**: Saved passwords use `vault:v3:` envelope encryption (`AES-256-GCM` DEK with `origin|username` AAD), wrapped by a non-exportable Windows CNG **TPM 2.0** key + DPAPI + optional real PIN/passphrase vault lock (`PBKDF2-HMAC-SHA256`, 600k rounds); encrypted backups/folder sync use `AES-256-GCM` + `PBKDF2-HMAC-SHA256`, and tracking URLs, DoH, GPC, and WebView2 cloaking work out of the box.
- **Power-User Workspace Flow**: Multi-window SQLite WAL architecture, Workspaces, colored Tab Folders, Split View, Command Palette (`Ctrl+K`), Side Web Panel, Glance link preview, and a frameless Auto-PiP Video Miniplayer.
- **Chrome Web Store Extensions**: Install from a Web Store URL/ID or a local unpacked/`.zip`/`.crx` package. Ferox shows the requested permissions first, verifies Web Store signatures, keeps the original extension ID, and updates Web Store extensions automatically.
- **Recovers From Crashes**: If the WebView2 engine dies, Ferox restarts and reopens your tabs. If a page hangs, you choose whether to wait or stop it.

---

## Project Status & Limitations

Ferox is a young project (first release: December 2026). It suits technical Windows users who want a light, private browser and are comfortable reporting bugs. It is **not yet a drop-in replacement for Chrome, Edge, Brave, or Firefox**. Know this before you switch:

| Area | Current limitation |
| :--- | :--- |
| **Platform** | Windows 10/11 x64 only; no mobile app. |
| **Engine** | Security fixes for Chromium arrive through Microsoft's WebView2 Runtime, not through Ferox. |
| **Ad blocking** | No scriptlet injection, and generic element-hiding rules are only partly applied, so uBlock Origin or Brave will remove more on difficult sites. |
| **Extensions** | WebView2 does not offer every Chrome extension API. Sideloaded packages and unpacked folders do not auto-update. Extensions installed with v1.3.1 or earlier keep their old, path-based ID; to switch, remove the extension and install it again (this resets its data). |
| **Sync** | Through a folder you share yourself (OneDrive, Syncthing, …); no hosted account. |
| **Session restore** | Covers the main window; additional windows are not restored after a normal exit. |
| **Translation** | No built-in page translation. |
| **Installer** | Updates are signed with Ferox's own Ed25519 key, but the installer has no Authenticode certificate, so SmartScreen may warn. |

> [!NOTE]
> This README describes the current source. Ad blocking in iframes and workers, Widevine DRM, crash recovery, the hung-page prompt, signed updates, and extension consent and auto-updates are newer than v1.3.1 and will ship in the next release.

---

## Feature Highlights

| Area | Capabilities |
| :--- | :--- |
| **AdBlock & Threat Shield** | `adblock` (`0.13.7`) engine with 8 auto-updating lists (`EasyList`, `EasyPrivacy`, `Peter Lowe's`, `uBO Quick Fixes`, `EasyList Cookie`, `URLHaus`, `Phishing Army`, `uBO Badware`), offline `assets/default_filters.txt`, custom ABP rules, per-site whitelist, blocked request log (`ferox://adblock`), and YouTube payload/SSAI stripping (`src/scripts/youtube_adblock.js`). Covers cross-origin iframes and shared/service workers. |
| **Live Memory Control** | Toolbar `#btnMemory` pill showing real-time Private Working Set across Rust Shell, WebView2 Host, Renderers, GPU, and Utility processes; Memory Monitor popup with 1-click *Sleep Background Tabs*; configurable MB memory ceiling + idle Tab Sleeping (`src/webview/mod.rs`, `src/app/tabs.rs`). |
| **Tabs, Workspaces & Flow** | Independent multi-window sharing SQLite WAL (`Ctrl+N`), Workspaces (`Ctrl+Alt+Left/Right`), collapsible colored Tab Folders, Side-by-Side Split View (`Ctrl+Shift+S`), Command Palette (`Ctrl+K` / `Ctrl+Shift+P`), Side Panel (`Ctrl+Alt+P`), Glance preview, Reader Mode (`Ctrl+Alt+R`), InPrivate tabs (`Ctrl+Shift+N`), and Omnibox `@g` / `@yt` / `@gh` / `@w` / `@ddg` / `@mdn` / `@r` / `@npm` keyword search. |
| **Privacy & Identity** | DNS-over-HTTPS (`Cloudflare`, `Quad9`, `NextDNS`, `AdGuard`, `Google`, `Mullvad`, custom HTTPS endpoint), HTTPS-Only mode, `Sec-GPC: 1`, Standard/Strict Anti-Fingerprinting, Clean URL copy (`Ctrl+Shift+C`), Browser PIN Lock (`Ctrl+Shift+L`), authentic Edge CDP Client Hints + `window.chrome.webview` cloaking (`src/scripts/webview_cloak.js`), and zero `window.__ferox*` globals. |
| **Password Manager & Sync** | Hardware-backed `vault:v3:` `saved_passwords` table (`AES-256-GCM` DEK + TPM 2.0 CNG + DPAPI + optional PIN/passphrase lock, auto-migrated from `dpapi:v2:`) on `ferox://passwords`, Shadow DOM & 2-step login autofill (`src/scripts/password_bridge.js`), universal CSV/JSON import from 10+ browsers & managers (Zen, Firefox, Chrome, Edge, Brave, Cốc Cốc, Vivaldi, Opera, Bitwarden, 1Password, KeePass), `.feroxpass` AES-256-GCM export, and Encrypted Folder Sync (`ferox-sync-v1.feroxsync`). |
| **Frameless Video Miniplayer** | Sidebar `#zenMediaBar`, floating hover PiP trigger (`Alt+P`), optional Auto-PiP on tab switch (`auto_pip_on_tab_switch`), 8-edge resize + drag anywhere, and background audio keep-playing close mode. |
| **Personalization & Locales** | Dark & Soft Light themes, **14 Solid & Gradient Accents**, **6 Curated New Tab Wallpapers** (`Aurora`, `Midnight`, `Sunset`, `Forest`, `Ocean`, `Ember`) + custom `PNG`/`JPG`/`WebP` image upload, and bilingual **English / Tiếng Việt** UI. |
| **Extensions & Importer** | Extensions via Chrome Web Store URL/ID (CRX3 signature verified, original ID kept, auto-updated on the next start), unpacked folder, `.zip`, or `.crx`; a permission prompt before every install and whenever an update asks for more; automatic Registry & AppData discovery for 10 browsers (`src/importer/`); Netscape HTML bookmark import/export; silent Inno Setup auto-updates verified by an Ed25519 signature over `SHA256SUMS.txt`. |
| **Media & Recovery** | Widevine and PlayReady DRM through WebView2; automatic restart with tab restore after an engine crash; *Wait* / *Stop page* prompt for hung pages. |

---

## Installation

### 1. Windows Installer (Recommended)

1. Download **`FeroxBrowser-Setup-1.3.1-windows-x64.exe`** and **`SHA256SUMS.txt`** from [GitHub Releases](https://github.com/bbnahihi/ferox-browser/releases/latest).
2. Verify the SHA-256 checksum in PowerShell:
   ```powershell
   Get-FileHash .\FeroxBrowser-Setup-1.3.1-windows-x64.exe -Algorithm SHA256
   Get-Content .\SHA256SUMS.txt
   ```
3. Run the installer (per-user by default; no administrator rights required). Because the community installer is not yet Authenticode-signed, Windows SmartScreen may prompt on first run—verify `SHA256SUMS.txt` above first.

### 2. Silent PowerShell Install / Update

```powershell
$setup = "$env:TEMP\FeroxBrowser-Setup-1.3.1-windows-x64.exe"
Invoke-WebRequest "https://github.com/bbnahihi/ferox-browser/releases/latest/download/FeroxBrowser-Setup-1.3.1-windows-x64.exe" -OutFile $setup
Get-FileHash $setup -Algorithm SHA256
Start-Process $setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS" -Wait
```

### 3. WinGet Package Manifests

Schema `1.6.0` manifests for `bbnahihi.FeroxBrowser` live under [`packaging/winget/manifests/b/bbnahihi/FeroxBrowser/1.3.1/`](packaging/winget/manifests/b/bbnahihi/FeroxBrowser/1.3.1/) and can be regenerated and validated for any release with:

```powershell
.\scripts\generate_winget_manifests.ps1
winget validate --manifest .\packaging\winget\manifests\b\bbnahihi\FeroxBrowser\1.3.1
```

### 4. Building from Source

**Prerequisites**: Windows 10/11 (`x64`), Microsoft Edge WebView2 Runtime, Rust (`Edition 2021`, `x86_64-pc-windows-msvc`), and optionally Node.js `24+` (QA checks), Windows SDK `rc.exe` (icon embedding), and Inno Setup 6 `iscc` (installer packaging).

```powershell
git clone https://github.com/bbnahihi/ferox-browser.git
cd ferox-browser

node scripts/qa_check.mjs
cargo clippy --all-targets -- -D warnings
cargo test
cargo build && node scripts/smoke_test.mjs   # end-to-end checks on the real engine (needs network)
cargo build --release

# Launch release binary
.\target\release\ferox-browser.exe

# (Optional) Build Windows installer -> target\dist\FeroxBrowser-Setup-1.3.1-windows-x64.exe
iscc installer\ferox-browser.iss
```

---

## Usage & Reference

<details>
  <summary><strong>CLI Invocation &amp; Internal Pages (<code>ferox://</code>)</strong></summary>

```powershell
# Forward URLs or local files (.html, .pdf, .svg, .webp) to the running instance
.\target\release\ferox-browser.exe https://example.com .\sample.html

# Launch an isolated development instance (data-dev directory & dev window class)
.\target\release\ferox-browser.exe --dev

# Open an additional window sharing the same SQLite WAL profile (optionally InPrivate)
.\target\release\ferox-browser.exe --new-window https://example.com
.\target\release\ferox-browser.exe --new-window --private
```

| URL | Purpose |
| :--- | :--- |
| `ferox://newtab` | New Tab page with search, frecency suggestions, shortcuts, and quick backdrop customizer |
| `ferox://adblock` | Filter lists, custom ABP rules, domain whitelist, and blocked request log |
| `ferox://extensions` | MV3 extension installer (Web Store / Unpacked / `.zip` / `.crx`) and toolbar pinning |
| `ferox://history` | Browsing history search, recently closed tabs, and browser import |
| `ferox://bookmarks` | Two-column Bookmark Manager with folders, sorting, bulk actions, and Netscape HTML import/export |
| `ferox://downloads` | Download queue with speed/ETA, pause, resume, cancel, retry, and folder reveal |
| `ferox://passwords` | Hardware-backed credential manager (TPM 2.0 + AES-256-GCM + optional PIN lock), password generator, and `.feroxpass` / CSV tools |
| `ferox://settings` | 8-tab settings workspace with live search, appearance presets, RAM ceiling, DoH, sync, and updates |

To test the bundled sample MV3 extension, open `ferox://extensions`, click **Load Unpacked**, and choose [`sample-extensions/dark-boost`](sample-extensions/dark-boost).

</details>

<details>
  <summary><strong>Keyboard Shortcuts (<code>src/shortcuts.rs</code>)</strong></summary>

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` | New tab / Close tab / Reopen last closed tab |
| `Ctrl+N` / `Ctrl+Shift+N` | New window / Open InPrivate tab |
| `Ctrl+K` / `Ctrl+Shift+P` | Open Command Palette |
| `Ctrl+Shift+S` / `Ctrl+Alt+P` | Toggle Split View / Toggle Side Web Panel |
| `Ctrl+Alt+S` / `Ctrl+Alt+T` | Toggle vertical sidebar / Toggle auto-hide top bar |
| `Ctrl+Alt+Left` / `Ctrl+Alt+Right` | Switch previous / next Workspace |
| `Ctrl+1` .. `Ctrl+9` / `Ctrl+Tab` | Jump to tab 1–9 / Cycle tabs |
| `Ctrl+L` / `Alt+D` / `F6` / `Ctrl+Shift+V` | Focus omnibox / Paste &amp; Go |
| `Alt+P` / `Ctrl+Shift+M` / `Ctrl+M` | Toggle Miniplayer / Media controls / Mute tab |
| `Ctrl+Alt+R` / `Ctrl+Shift+X` / `Ctrl+Shift+C` | Reader Mode / Screenshot / Copy clean URL |
| `Ctrl+D` / `Ctrl+Shift+D` / `Ctrl+Shift+O` / `Ctrl+Shift+B` | Bookmark tab / Bookmark all tabs / Manager / Bookmarks bar |
| `Ctrl+H` / `Ctrl+J` / `Ctrl+F` / `Ctrl+P` | History / Downloads / Find in page / Print |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `F5` / `Ctrl+Shift+R` | Zoom controls / Reload / Hard reload |
| `F11` / `F12` / `Ctrl+Shift+L` | Fullscreen / DevTools / Lock browser |
| `Esc` | Smart Escape (dismiss Glance, popup, find bar, F11, stop load, or pass cleanly to page) |

</details>

<details>
  <summary><strong>Architecture &amp; Internals</strong></summary>

```
+-----------------------------------------------------------------------------+
|                        Win32 Host (src/window/)                             |
|            BrowserWindow + Single-Instance IPC (WM_COPYDATA)                |
+--------------------------------------+--------------------------------------+
                                       |
                                       v
+-----------------------------------------------------------------------------+
|                         BrowserApp (src/app/)                               |
|   Tabs, Workspaces, Split View, Popups, Media Bar, Memory Ceiling, Events   |
+-------+-------------------+----------------------+-------------------+------+
        |                   |                      |                   |
        v                   v                      v                   v
+---------------+   +---------------+   +--------------------+   +------------+
| WebView2 Host |   | AdblockEngine |   | SQLite WAL + TPM   |   | Updater    |
| src/webview/  |   | adblock 0.13  |   | src/storage/       |   | src/       |
| ui/shell.html |   | + YouTube JS  |   | src/vault.rs       |   | updater.rs |
| ui/popup.html |   | + MV3 Ext.    |   | (%LOCALAPPDATA%)   |   | SHA-256 +  |
| Content Tabs  |   | src/extensions|   | src/sync.rs        |   | Inno Setup |
+---------------+   +---------------+   +--------------------+   +------------+
```

```
.
├── assets/                   # Offline default_filters.txt + ferox.ico
├── docs/screenshots/         # UI showcase screenshots used in README
├── installer/                # Inno Setup 6 x64 installer script
├── packaging/winget/         # WinGet schema 1.6.0 manifests
├── sample-extensions/        # Sample Manifest V3 extension (dark-boost)
├── scripts/                  # Static QA, real-engine smoke test, release signing & winget manifest generator
├── src/
│   ├── app/                  # Core controller: tabs, workspaces, panels, popups, media, events
│   ├── importer/             # Browser discovery & SQLite/JSON/HTML codecs
│   ├── scripts/              # Injected JS bridges (AdBlock, YouTube, Media, Password, Glance, Cloak)
│   ├── storage/              # SQLite WAL persistence
│   ├── webview/              # WebView2 environment, memory measurement, MV3 & privacy
│   ├── window/               # Win32 window, DPI layout, overlays, dialogs
│   └── ...                   # adblock_engine, extensions, ipc, security, shortcuts, sync, updater, vault
└── ui/                       # Embedded HTML/CSS/JS bundles served on ferox.app
```

- **Local Data**: `%LOCALAPPDATA%\Ferox\FeroxBrowser\data\ferox.db` (SQLite WAL), `profile\` (WebView2 profile), `adblock\` (filter cache), `wallpapers\` (custom user backdrop). Pass `--dev` for isolated `data-dev\`.
- **Encryption**: Saved passwords use `vault:v3:` envelope encryption — a random 256-bit DEK encrypts each row with `AES-256-GCM` and AAD bound to `ferox-pw-v3|<origin>|<username>`. The DEK is wrapped by a non-exportable Windows CNG TPM 2.0 RSA-2048 OAEP-SHA256 key (`Microsoft Platform Crypto Provider`) + DPAPI (`CRYPTPROTECT_UI_FORBIDDEN`), plus optional `PBKDF2-HMAC-SHA256` (`600,000` rounds) PIN/passphrase wrapping that zeroizes the DEK from RAM when locked (with automatic fallback when TPM is unavailable and seamless migration from legacy `dpapi:v2:` rows). `.feroxpass` backups and `.feroxsync` folder sync use `PBKDF2-HMAC-SHA256` (`600,000` rounds in v2) + `AES-256-GCM` with authenticated header AAD.

</details>

<details>
  <summary><strong>Publishing a Release</strong></summary>

Installed copies refuse any update that is not signed by the key pinned in `src/updater.rs`.

```powershell
cargo build --release
iscc installer\ferox-browser.iss
node scripts/sign_release.mjs   # writes SHA256SUMS.txt and SHA256SUMS.txt.sig into target\dist
```

Upload the installer, `SHA256SUMS.txt`, and `SHA256SUMS.txt.sig` to the same GitHub release. The private key lives outside the repository (`~/.ferox/release-ed25519.pem`, or the path in `FEROX_RELEASE_KEY`). **Back it up offline**: if it is lost, installed copies can never auto-update again.

</details>

<details>
  <summary><strong>Verification, QA &amp; Troubleshooting</strong></summary>

```powershell
# Full verification suite (mirrored in .github/workflows/ci.yml)
node scripts/qa_check.mjs
cargo clippy --all-targets -- -D warnings
cargo test
cargo build && node scripts/smoke_test.mjs   # ad blocking in frames/workers, Widevine, crash recovery
cargo build --release
```

| Symptom | Likely Cause | Fix |
| :--- | :--- | :--- |
| **Browser exits immediately with WebView2 error** | WebView2 Runtime missing or damaged | Install the [Microsoft Edge WebView2 Evergreen Runtime (x64)](https://developer.microsoft.com/microsoft-edge/webview2/) |
| **Build warning: `rc.exe not found`** | Windows SDK `rc.exe` is not on `PATH` | Install Windows 10/11 SDK to embed `ferox.ico`; compilation still succeeds |
| **Auto-update reports a missing or invalid signature** | Release was published without `SHA256SUMS.txt.sig`, or the files changed after signing | Run `node scripts/sign_release.mjs` and upload the installer, `SHA256SUMS.txt`, and `SHA256SUMS.txt.sig` together |
| **Saved passwords don't decrypt on a new PC** | Local vault DEK is bound to this PC's TPM 2.0 / Windows user account | Export `.feroxpass` or enable Encrypted Folder Sync before migrating machines |

</details>

<p align="right">(<a href="#readme-top">↑ Back to Top</a>)</p>
