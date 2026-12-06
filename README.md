<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL — Fast Native Rust Download Manager & CLI" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

<p align="left">
  <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="left">
  <a href="https://github.com/huhichao/BoltDL/releases/latest"><img src="https://img.shields.io/github/v/release/huhichao/BoltDL?label=Release&color=0F6FFF" alt="Latest Release"></a>
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/Size-~1.5%20MB-0F6FFF" alt="1.5 MB">
  <img src="https://img.shields.io/badge/CLI%20Startup-~8%20ms-2EA043" alt="8 ms CLI Startup">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** is a fast, ultra-lightweight, **100% pure-Rust native download manager & CLI** for **macOS and Windows** (~1.5 MB installer, ~8 ms CLI/engine startup, native AppKit & Win32 UI).

**BoltDL** 是一款**纯 Rust 原生实现**的极速轻量跨平台下载器与命令行工具（macOS & Windows，~1.5 MB 安装包、~8 ms 引擎与 CLI 启动、原生系统质感）。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/macos-dark-en.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/macos-light-en.png">
    <img alt="BoltDL Desktop Screenshot" src="assets/screenshots/macos-dark-en.png" width="840">
  </picture>
</p>

---

## Why BoltDL?

- **Tiny ~2 MB Package**: Just **1.45 MB** (`.dmg` on macOS) and **1.63 MB** (`.exe` on Windows) — lightweight, single-file, and instant to download.
- **Millisecond Engine & Instant CLI (`~8 ms`)**: Core engine initializes in **~5–13 ms** and `boltdl-cli` cold-starts in **~8 ms**. Desktop UI is built directly on native macOS AppKit & Windows Win32.
- **True Native Feel**: Translucent vibrancy sidebar, live menu bar speed, and native Light/Dark themes on macOS; crisp native ClearType UI, dark/light titlebar, and system tray on Windows.
- **Built for Everyday Downloading**: Maxes out your bandwidth with multi-connection downloads, pause & resume anytime, **open file location even while downloading**, auto proxy support, speed limit, and built-in **English / 简体中文** UI.

| Metric (Measured) | **BoltDL (Pure Rust Native)** | Typical Web-Wrapped Downloaders |
| :--- | :--- | :--- |
| **Download Size** | **1.45 MB** (macOS `.dmg`) · **1.63 MB** (Windows `.exe`) | 80 – 150+ MB |
| **Engine / CLI Startup** | **~8 ms** (`boltdl-cli` & core engine) | 1,000 – 3,000 ms |
| **Desktop Window Ready** | **~0.3 – 0.6 s** (macOS `.app` native AppKit) | 1.5 – 4+ s |
| **Idle Memory Usage** | **~32 MB** (macOS Retina window) · **< 15 MB** (Windows) | 150 – 400+ MB |

> On macOS, the ~32 MB idle RSS and ~0.3–0.6 s window launch come primarily from macOS's own AppKit & Retina GPU backing store — BoltDL's Rust engine itself uses only **~2–3 MB** of RAM.

---

## Screenshots (Dark & Light Themes)

| Dark Mode | Light Mode |
| :---: | :---: |
| <img src="assets/screenshots/macos-dark-en.png" alt="BoltDL Dark Mode" width="440"> | <img src="assets/screenshots/macos-light-en.png" alt="BoltDL Light Mode" width="440"> |

---

## Quick Install

### Desktop App (Recommended)

Download directly from **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)**:

| Platform | File | How to Install |
| :--- | :--- | :--- |
| **macOS (Apple Silicon M1–M4)** | `BoltDL-macos-arm64.dmg` | Double-click `.dmg`, drag `BoltDL` into **Applications** |
| **macOS (Intel)** | `BoltDL-macos-x64.dmg` | Double-click `.dmg`, drag `BoltDL` into **Applications** |
| **Windows 10 / 11 (64-bit)** | `BoltDL-windows-x64.exe` | Portable single file — **double-click to run** |

Or install in **one command**:

**macOS** (auto-detects your Mac chip, installs to `/Applications`, and clears the first-launch warning):

```bash
curl -fsSL https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.sh | bash
```

**Windows (PowerShell)** (downloads `BoltDL.exe` and creates Desktop & Start Menu shortcuts):

```powershell
irm https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.ps1 | iex
```

> **First-Launch Tip (Unsigned Open-Source App)**
> - **macOS**: If you installed manually via `.dmg` and macOS warns "unidentified developer" or "damaged", run `xattr -cr /Applications/BoltDL.app` once in Terminal (the one-line installer above does this automatically).
> - **Windows**: If SmartScreen pops up, click **More info → Run anyway**.

---

### Command-Line Tool (`boltdl-cli` · ~8 ms Startup)

Prefer the terminal or scripting? Download `boltdl-cli` from **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)**:

| Platform | File |
| :--- | :--- |
| **macOS (Apple Silicon)** | `boltdl-cli-macos-arm64.tar.gz` |
| **macOS (Intel)** | `boltdl-cli-macos-x64.tar.gz` |
| **Windows (64-bit)** | `boltdl-cli-windows-x64.exe` (also bundled in `BoltDL-windows-x64.zip`) |

```bash
# Download with 16 parallel connections
boltdl-cli https://example.com/large-file.zip -c 16

# Save to a specific directory
boltdl-cli https://example.com/large-file.zip -d ~/Downloads
```

---

## Shortcuts & Everyday Controls

- **Light / Dark Theme**: Click the theme pill (`☀ Auto / Light / ☾ Dark`) at the bottom-left, press `⌘T` / `Ctrl+T`, or choose **System / Light / Dark** in Settings.
- **Open File Location Anytime**: Click **Reveal** right on any card — works both after completion and **while downloading** (highlights the active `.part` file or opens the target folder).
- **Quick Paste & Batch Download**: Copy one or multiple links and press `⌘V` / `Ctrl+V` anywhere in the window.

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
- **IDM-Style Dynamic Midpoint Work-Stealing (`boltdl-core`)**:
  - Splits files across parallel HTTP/1.1 Range connections after probing with HTTP/2/1.1.
  - Whenever a worker finishes its chunk early, it dynamically splits the slowest active segment in half to eliminate long-tail stalls.
  - Seamlessly falls back to single-stream downloads for small files or servers without `Range` support.
- **Zero-Merge Lock-Free Positional Writes**:
  - Pre-allocates the `.boltdl.part` file and writes chunks directly at exact byte offsets (`pwrite` on macOS / `seek_write` on Windows).
  - Completes with an instant atomic `rename` — never freezes at 99% merging temporary chunks.
  - Supports RFC 5987 UTF-8 `Content-Disposition` filenames, smart deduplication, global token-bucket speed limiting, system/custom HTTP & SOCKS5 proxies, and SHA-256 checksums.

### Build from Source

Requires [Rust](https://rustup.rs/) (Edition 2024, latest stable):

```bash
git clone https://github.com/huhichao/BoltDL.git
cd BoltDL

cargo test --workspace                 # Run all tests
./scripts/install-macos-app.sh         # macOS: build & install /Applications/BoltDL.app
cargo build --release                  # Build desktop & CLI release binaries
```

```text
BoltDL/
├── crates/
│   ├── core/       # boltdl-core: async download engine, dynamic scheduler, positional I/O, i18n
│   ├── cli/        # boltdl-cli:  standalone ~8 ms CLI downloader
│   └── desktop/    # boltdl:      native macOS (AppKit) & Windows (Win32) UI
├── scripts/        # One-line installers & macOS .app / .dmg packagers
└── .github/workflows/  # Automated CI & multi-platform GitHub Releases
```

---

## Author

- **[@huhichao](https://github.com/huhichao)**

## License

Released under the **[MIT License](./LICENSE)**. Issues, feedback, and pull requests are welcome!
