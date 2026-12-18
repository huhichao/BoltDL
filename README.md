<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL — Fast Native Rust Download Manager & CLI" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

<p align="left">
  <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a>
  &nbsp;|&nbsp;
  <a href="https://github.com/huhichao/BoltDL">GitHub</a> · <a href="https://gitee.com/chaocloud/BoltDL/">Gitee (China Mirror)</a>
</p>

<p align="left">
  <a href="https://github.com/huhichao/BoltDL/releases/latest"><img src="https://img.shields.io/github/v/release/huhichao/BoltDL?label=Release&color=0F6FFF" alt="Latest Release"></a>
  <a href="https://github.com/huhichao/BoltDL/stargazers"><img src="https://img.shields.io/github/stars/huhichao/BoltDL?label=Stars&color=F59E0B" alt="GitHub Stars"></a>
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/Installer-1.75%20MB%20(Win)-0F6FFF" alt="1.75 MB Windows Installer">
  <img src="https://img.shields.io/badge/Startup-~5%20ms-2EA043" alt="5 ms Startup">
  <img src="https://img.shields.io/badge/RAM-4.1%20MB%20(Win)-0F6FFF" alt="4.1 MB RAM">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** is a fast, ultra-lightweight native download manager & CLI for **macOS and Windows** (1.75 MB Windows installer, ~5 ms startup, 4.1 MB RAM, ad-free & open source).

**BoltDL** 是一款**极速、超轻量、纯原生**的跨平台下载器（macOS & Windows，Windows 安装包仅 **1.75 MB**、**~5 ms** 秒开、仅占 **4.1 MB** 内存，免费开源）。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/macos-dark-en.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/macos-light-en.png">
    <img alt="BoltDL Desktop Screenshot" src="assets/screenshots/macos-dark-en.png" width="840">
  </picture>
</p>

---

## Why BoltDL?

- **Tiny & Ad-Free**: Just **1.75 MB** on Windows and **2.29 MB** on macOS — downloads in seconds and stays clean without bloatware.
- **Instant Launch, Featherweight Memory**: Opens in **~5 ms** using just **4.1 MB** RAM on Windows, with **0% idle CPU** while sitting quietly in your menu bar or system tray.
- **True Native Feel**: Translucent vibrancy sidebar and live menu bar speed on macOS, crisp native UI and tray on Windows, automatic light/dark theme, and built-in **English / 简体中文**.
- **Handles Everyday Downloads Effortlessly**:
  - **Full-Speed Multi-Connection HTTP**: Reliable pause/resume, open folder mid-download, right-click to refresh expired links without losing progress, plus optimized **HuggingFace** large-model downloads.
  - **One-Click Web Video & Media Streams**: Pair with the browser extension to detect videos and audio streams on the current page, download with your active login session, and merge tracks automatically.
  - **Built-in BitTorrent & Special Links**: Download `magnet:?` links, `.torrent` files/URLs, and `thunder://` / `qqdl://` / `flashget://` links directly — zero background overhead when idle, and auto-stops seeding on completion.
  - **Seamless Browser Integration**: Automatically catches browser downloads with your session intact, batch-collects page links, and lets you open completed files right from the popup.

| Measured | **BoltDL** | Typical Downloaders |
| :--- | :--- | :--- |
| **Installer Size** | **1.75 MB** (Windows) · **2.29 MB** (macOS) | 80 – 150+ MB |
| **Startup Time** | **~5 ms** (Windows) · **~0.3 – 0.6 s** (macOS) | 1.5 – 4+ s |
| **Idle Memory** | **4.1 MB** (Windows) · **~32 MB** (macOS) | 150 – 400+ MB |

> On macOS, ~32 MB idle memory comes mostly from macOS native window & Retina graphics buffers; the download engine itself uses only ~2–3 MB.

---

## Screenshots (Dark & Light Themes)

| Dark Mode | Light Mode |
| :---: | :---: |
| <img src="assets/screenshots/macos-dark-en.png" alt="BoltDL Dark Mode" width="440"> | <img src="assets/screenshots/macos-light-en.png" alt="BoltDL Light Mode" width="440"> |

---

## Quick Install

Official mirrors: **[GitHub](https://github.com/huhichao/BoltDL)** · **[Gitee (China Mirror)](https://gitee.com/chaocloud/BoltDL/)**

### Desktop App (Recommended)

Download directly from **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)** or **[Gitee Releases (China Mirror)](https://gitee.com/chaocloud/BoltDL/releases)**:

| Platform | File | How to Install |
| :--- | :--- | :--- |
| **macOS (Apple Silicon, M-series)** | `BoltDL-macos-arm64.dmg` | Double-click `.dmg`, follow the visual guide to drag `BoltDL` into **Applications** |
| **macOS (Intel)** | `BoltDL-macos-x64.dmg` | Double-click `.dmg`, follow the visual guide to drag `BoltDL` into **Applications** |
| **Windows 10 / 11 Installer (Recommended)** | `BoltDL-windows-x64-setup.exe` | Lightweight **1.75 MB** setup wizard — custom install folder, no admin required, Desktop & Start Menu shortcuts |
| **Windows 10 / 11 Portable** | `BoltDL-windows-x64.exe` | Portable single file — **double-click to run** |

Or install in **one command**:

**macOS** (auto-detects your Mac chip, installs to `/Applications`, and clears the first-launch warning):

```bash
# GitHub (Global)
curl -fsSL https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.sh | bash

# Gitee (China Mirror)
curl -fsSL https://gitee.com/chaocloud/BoltDL/raw/main/scripts/install.sh | BOLTDL_MIRROR=gitee bash
```

**Windows (PowerShell)** (downloads `BoltDL.exe` and creates Desktop & Start Menu shortcuts):

```powershell
# GitHub (Global)
irm https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.ps1 | iex

# Gitee (China Mirror)
$env:BOLTDL_MIRROR='gitee'; irm https://gitee.com/chaocloud/BoltDL/raw/main/scripts/install.ps1 | iex
```

> **First-Launch Tip (Unsigned Open-Source App)**
> - **macOS**: If you installed manually via `.dmg` and macOS warns "unidentified developer" or "damaged", run `xattr -cr /Applications/BoltDL.app` once in Terminal (the one-line installer above does this automatically).
> - **Windows**: If SmartScreen pops up, click **More info → Run anyway**.

---

### Browser Extension (Chrome / Edge / Brave / Arc / Firefox)

The Chrome / Edge extension is **bundled offline inside the Desktop app** — open **Settings → Install Extension** for a two-step guided setup, or download the standalone package from Releases:

| Browser | Release Package | How to Install |
| :--- | :--- | :--- |
| **Chrome / Edge / Brave / Arc** | `BoltDL-extension-chrome.zip` | Recommended: use the built-in guide in Desktop **Settings**; or unzip and load via `chrome://extensions/` (Developer mode) |
| **Firefox** | `BoltDL-extension-firefox.zip` | Open `about:debugging#/runtime/this-firefox` → **Load Temporary Add-on** |

- **Zero-config connection**: Automatically pairs with your local BoltDL desktop app — no tokens or manual setup.
- **Safe offline fallback & quick open**: If BoltDL isn't running, downloads fall back smoothly to your browser; you can also launch BoltDL or open completed files right from the popup.
- **Media sniffer & one-click bypass**: Detects videos and audio streams on the current page for one-click download and batch-grabs page links; hold **`Alt`** (`Option` on macOS) while clicking a link to download in the browser instead.

---

### Command-Line Tool (`boltdl-cli` · ~8 ms Startup)

Prefer the terminal or scripting? Download `boltdl-cli` from **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)** or **[Gitee Releases](https://gitee.com/chaocloud/BoltDL/releases)**:

| Platform | File |
| :--- | :--- |
| **macOS (Apple Silicon)** | `boltdl-cli-macos-arm64.tar.gz` |
| **macOS (Intel)** | `boltdl-cli-macos-x64.tar.gz` |
| **Windows (64-bit)** | `boltdl-cli-windows-x64.exe` (also bundled in `BoltDL-windows-x64.zip`) |

```bash
# Download with 16 parallel connections to a target folder
boltdl-cli https://example.com/large-file.zip -c 16 -d ~/Downloads

# Pass Referer / Cookie headers and verify SHA-256
boltdl-cli https://example.com/private.tar.gz -e https://example.com -b "sid=xxx" --sha256

# Download a magnet link, local .torrent file, or thunder:// link
boltdl-cli "magnet:?xt=urn:btih:..." -d ~/Downloads
boltdl-cli ./ubuntu.torrent -d ~/Downloads
boltdl-cli "thunder://QUFodHRwczovL2V4YW1wbGUuY29tL2ZpbGUuemlwWlo="

# Parse & download web video / media streams (auto-manages yt-dlp / ffmpeg on demand)
boltdl-cli "https://example.com/video" --media -f 1080p -d ~/Downloads
```

---

## Shortcuts & Everyday Controls

Paste one link per line in New Download. The dialog counts valid, duplicate and invalid entries. It adds identical inputs once per batch and keeps unsuccessful entries for correction. Expand Advanced options to edit segments, headers and the filename for a single download.

On startup, the desktop app checks GitHub and Gitee for stable releases. You can also check manually from About. The newest version takes priority, with the faster response breaking ties. After confirmation, BoltDL downloads the installer to your default download folder and retries the other mirror if it has the same release. Conflicting SHA-256 checksums stop the update. BoltDL reveals the verified file for manual installation.

- **Light / Dark Theme**: Click the theme button at the bottom-left or press `⌘T` / `Ctrl+T` to switch, or set **System** in Settings.
- **Paste to Download**: Copy any direct URL, magnet/torrent link, multi-line batch links, or browser "Copy as cURL" command and press `⌘V` / `Ctrl+V` — or drag `.torrent` files straight onto the window.
- **Handy Right-Click Actions**: Right-click any task to **refresh an expired link without losing progress**, view error details, or delete the task with its local file; double-click completed tasks to open directly.

| Action | macOS | Windows |
| :--- | :--- | :--- |
| Search filenames | `⌘F` | `Ctrl+F` |
| New Download | `⌘N` | `Ctrl+N` |
| Paste Clipboard URL(s) | `⌘V` / `⇧⌘V` | `Ctrl+V` |
| Switch Light / Dark Theme | `⌘T` | `Ctrl+T` |
| Switch Language (EN / 中文) | `⌘L` | `Ctrl+L` |
| Preferences | `⌘,` | Sidebar `⚙ Settings` |
| Hide to Menu Bar / Tray | `⌘W` | Close button |

---

## Under the Hood (Technical Architecture)

For developers interested in how BoltDL stays ~2 MB and fast:

- **100% Pure Rust, Zero Heavy Frameworks**:
  - **macOS**: Direct `objc2-app-kit` calls (`NSVisualEffectView`, custom Retina CoreGraphics/AppKit views, `NSStatusItem`) — no Electron, no Tauri/WebView, no Qt.
  - **Windows**: Direct `windows-rs` Win32 API with double-buffered ClearType GDI rendering, DWM dark/light titlebar, native tray icon, and an NSIS 3 solid-LZMA installer (1.75 MB).
  - **Zero C Dependencies**: Atomic JSON state persistence (no bundled SQLite) and native OS TLS (`Security.framework` / `SChannel`).
- **Single-RTT Stream Handoff + Dynamic Work-Stealing (`boltdl-core`)**:
  - Opens `Range: bytes=0-` on the very first request and hands the live byte-0 stream straight to Worker 0 while launching parallel HTTP/1.1 Range workers — zero wasted `HEAD` RTTs.
  - Idle workers dynamically split the slowest active segment in half (stepping down to 128 KiB in the tail phase, reconnecting stalled stragglers, and stepping down concurrency on `429/503`).
- **Dual-Watermark Crash Safety & Double-Buffered Positional Writes**:
  - Tracks separate network `claimed` vs disk-confirmed `flushed` offsets with 512 KiB ping-pong double buffering (`pwrite` on macOS / `seek_write` + `FSCTL_SET_SPARSE` on Windows) — network drops or `Ctrl+C` never leave zero-filled holes.
  - Prechecks free disk space upfront and finishes with an instant atomic `rename`.

### Build from Source

Requires [Rust](https://rustup.rs/) (Edition 2024, latest stable):

```bash
# GitHub
git clone https://github.com/huhichao/BoltDL.git
# Or Gitee (China Mirror)
# git clone https://gitee.com/chaocloud/BoltDL.git
cd BoltDL

cargo test --workspace                 # Run all tests
./scripts/install-macos-app.sh         # macOS: build & install /Applications/BoltDL.app
cargo build --release                  # Build desktop & CLI release binaries
```

```text
BoltDL/
├── crates/
│   ├── core/       # boltdl-core: async download engine, dynamic scheduler, positional I/O, local HTTP bridge, i18n
│   ├── cli/        # boltdl-cli:  standalone ~8 ms CLI downloader
│   └── desktop/    # boltdl:      native macOS (AppKit) & Windows (Win32) UI
├── extension/      # Cross-browser Manifest V3 extension (Chrome / Edge / Firefox, WXT + TypeScript)
├── scripts/        # One-line installers & macOS .app / .dmg packagers
└── .github/workflows/  # Automated CI & multi-platform GitHub Releases
```

---

## Disclaimer

BoltDL is a general-purpose, open-source download manager and transfer utility provided for legitimate personal, technical, and educational use. By downloading, installing, or using BoltDL (including the desktop app, CLI, and companion browser extension), you agree to the following:

- **Neutral Tool & Lawful Use**: BoltDL does not host, index, proxy, cache, or distribute any third-party content, nor is it intended to bypass DRM, paywalls, or access controls. You must comply with applicable laws, copyright regulations, and the Terms of Service of any website or platform you access, and only download content you own, are authorized to use, or that is legally permissible.
- **User Responsibility**: You are solely responsible for the URLs, torrents, media streams, and files you download or share, as well as any resulting legal liability, copyright claims, IP rate-limiting, or account restrictions.
- **No Third-Party Affiliation**: BoltDL is an independent project and is not affiliated with, endorsed by, or sponsored by any third-party website, media platform, or protocol provider. Optional external tools (such as `yt-dlp`, `ffmpeg`, and `deno`) are independent third-party projects governed by their own licenses and terms.
- **Local Processing & Free Distribution**: All download tasks, browser cookies, request headers, and tokens are processed locally on your device. BoltDL is **100% free and open source** via our official [GitHub](https://github.com/huhichao/BoltDL) and [Gitee](https://gitee.com/chaocloud/BoltDL/) repositories — please beware of unauthorized repackaged builds or paid resellers.
- **Provided "As Is"**: In accordance with the [MIT License](./LICENSE), this software is provided **"AS IS"**, without warranty of any kind. The author and contributors shall not be liable for any direct or indirect damages, data loss, or service interruptions arising from the use or inability to use this software.

---

## Author

- **[@huhichao](https://github.com/huhichao)**

## License

Released under the **[MIT License](./LICENSE)**. Issues, feedback, and pull requests are welcome!

> ⭐ If **BoltDL** saves you time, consider giving it a **Star** at the top-right — it helps others discover the project and makes future updates easy to follow.
