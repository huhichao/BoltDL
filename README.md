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
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/Installer-1.75%20MB%20(Win)-0F6FFF" alt="1.75 MB Windows Installer">
  <img src="https://img.shields.io/badge/Startup-~5%20ms-2EA043" alt="5 ms Startup">
  <img src="https://img.shields.io/badge/RAM-4.1%20MB%20(Win)-0F6FFF" alt="4.1 MB RAM">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** is a fast, ultra-lightweight, **100% pure-Rust native download manager & CLI** for **macOS and Windows** (~2 MB installer, ~5 ms startup, ~4.1 MB RAM on Windows, native AppKit & Win32 UI).

**BoltDL** 是一款**纯 Rust 原生实现**的极速轻量跨平台下载器与命令行工具（macOS & Windows，~2 MB 超小安装包、~5 ms 启动、Windows 实测仅 4.1 MB 内存、原生系统质感）。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/macos-dark-en.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/macos-light-en.png">
    <img alt="BoltDL Desktop Screenshot" src="assets/screenshots/macos-dark-en.png" width="840">
  </picture>
</p>

---

## Why BoltDL?

- **Tiny 1.75 MB Windows Installer**: Just **1.75 MB** for the new **NSIS solid-LZMA Windows installer** (`BoltDL-windows-x64-setup.exe`, ~75 KB stub & ~100 KB uninstaller — cut by over 50% from the legacy 3.78 MB Inno Setup build) and **2.29 MB** for macOS (`.dmg`), even with native BitTorrent, offline browser extension, and media stream support built in.
- **Millisecond Startup (`~5 ms`)**: Measured **~5 ms** cold startup and **4.1 MB** RAM on Windows, with equally instant `boltdl-cli` initialization.
- **True Native Feel & 0% Idle CPU**: Translucent vibrancy sidebar, `NSStatusItem` live menu bar speed, and event-driven wakeups (0% idle CPU) on macOS; crisp ClearType UI, dark/light titlebar, and system tray on Windows.
- **HTTP, P2P, Media Streams & HuggingFace All-in-One**: Multi-connection HTTP acceleration with dedicated **HuggingFace optimization & token support**, **native BitTorrent P2P** (`magnet:?`, local `.torrent`, and one-step auto-start on `https://.../*.torrent` links with DHT + PEX + uTP + UPnP and zero idle overhead), **generic web video & media stream downloads** (HLS/DASH/web pages via on-demand `yt-dlp` / `ffmpeg` / `deno`), **automatic `thunder://` / `qqdl://` / `flashget://` decoding**, **paste browser "Copy as cURL" snippets directly**, right-click to refresh expired signed URLs without losing progress, and **English / 简体中文** UI.

| Metric (Measured) | **BoltDL (Pure Rust Native)** | Typical Web-Wrapped Downloaders |
| :--- | :--- | :--- |
| **Installer Size** | **1.75 MB** (Windows NSIS `.exe`) · **2.29 MB** (macOS `.dmg`) | 80 – 150+ MB |
| **Engine / Windows Startup** | **~5 ms** (Windows Desktop) · **~5–8 ms** (`boltdl-cli`) | 1,000 – 3,000 ms |
| **Desktop Window Ready** | **~5 ms** (Windows Win32) · **~0.3 – 0.6 s** (macOS `.app`) | 1.5 – 4+ s |
| **Idle Memory Usage** | **4.1 MB** (Windows measured) · **~32 MB** (macOS Retina window) | 150 – 400+ MB |

> On macOS, the ~32 MB idle RSS and ~0.3–0.6 s window launch come primarily from macOS's own AppKit & Retina GPU backing store — BoltDL's Rust engine itself uses only **~2–3 MB** of RAM.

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
| **Windows 10 / 11 Installer (Recommended)** | `BoltDL-windows-x64-setup.exe` | Ultra-lightweight **NSIS (1.75 MB)** setup wizard — custom install folder, no UAC required, Desktop & Start Menu shortcuts |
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

Install the lightweight (~40 KB) companion browser extension (also bundled offline inside the Desktop app) to seamlessly capture browser downloads with cookies & referer, sniff page media streams, open completed files from the popup, and batch-grab links:

| Browser | Release Package | How to Install |
| :--- | :--- | :--- |
| **Chrome / Edge / Brave / Arc** | `BoltDL-extension-chrome.zip` | Unzip, open `chrome://extensions/`, enable **Developer mode**, click **Load unpacked** |
| **Firefox** | `BoltDL-extension-firefox.zip` | Open `about:debugging#/runtime/this-firefox` → **Load Temporary Add-on** (or build from `extension/`) |

- **Zero-config local bridge**: Connects automatically to `127.0.0.1:16789` (configurable in Desktop **Settings**), no manual token setup required.
- **Zero-loss offline fallback**: If BoltDL isn't running, downloads proceed in your browser normally — or click **Launch BoltDL App** (`boltdl://open`) in the popup.
- **Smart bypass & sniffer**: Automatically skips `POST` exports, `blob:`/`data:`, and small files; hold **`Alt`** (`Option` on macOS) while clicking a link to bypass once; detects active-tab media streams (`.mp4`/`.webm`/`.m3u8`/audio) and lets you batch-grab page links.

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

- **Light / Dark Theme**: Click the theme pill (`☀ Auto / Light / ☾ Dark`) at the bottom-left, press `⌘T` / `Ctrl+T`, or choose **System / Light / Dark** in Settings.
- **Paste `curl`, Batch Links, Magnet, or `.torrent`**: Copy "Copy as cURL" from browser DevTools, `magnet:?`, `thunder://` / `qqdl://` / `flashget://`, or `https://.../*.torrent` links and press `⌘V` / `Ctrl+V` (or drag & drop `.torrent` files onto the window / click **Open .torrent...**) — cookies/headers are extracted automatically and downloaded `.torrent` files immediately start P2P content download.
- **Right-Click Context Menu & Live Reveal**: Right-click any card to **refresh expired signed URLs while keeping progress**, inspect full error details, or delete task & local file; double-click completed cards to open directly.

| Action | macOS | Windows |
| :--- | :--- | :--- |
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
  - **Windows**: Direct `windows-rs` Win32 API with double-buffered ClearType GDI rendering, DWM dark/light titlebar, and native tray icon.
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
