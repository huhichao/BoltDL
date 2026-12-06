<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL — Fast Native Rust Download Manager" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

<p align="left">
  <strong>English</strong> · <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="left">
  <a href="https://github.com/huhichao/BoltDL/releases/latest"><img src="https://img.shields.io/github/v/release/huhichao/BoltDL?label=Release&color=0F6FFF" alt="Latest Release"></a>
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/Built%20with-Pure%20Rust-DEA584" alt="Built with Pure Rust">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** is a blazing-fast, ultra-lightweight, **100% pure-Rust native download manager** for **macOS & Windows**.

Built directly on **AppKit** (macOS) and **Win32** (Windows) with **zero Electron, zero WebView, and zero C dependencies** — a clean, open-source alternative to IDM, Motrix, and Free Download Manager.

---

## Performance & Footprint

Measured with release builds (`opt-level = "z"`, thin LTO):

| Metric | **BoltDL (Pure Rust Native)** | Typical Electron / WebView Downloaders |
| :--- | :--- | :--- |
| **Installer / Binary Size** | **~1.4 MB** (`.dmg`) / **~2.0 MB** binary | 80 – 150+ MB |
| **Cold Startup Speed** | **< 60 ms** (macOS) · **< 30 ms** (Windows) | 1,000 – 3,000 ms |
| **Memory Usage (Idle)** | **~32 MB RSS** (macOS Retina UI) · **< 15 MB** (Windows Win32) | 150 – 400+ MB |
| **GUI Stack** | Native `AppKit` & `Win32` (zero browser engine) | Chromium + Node.js |

> Startup latency is measured live on every launch and displayed in the sidebar (`v0.1 · XXms`).

---

## Quick Install

### Option 1: Direct Download (Recommended for Everyone)

Download the latest build from **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)**:

| Platform | File | How to Install |
| :--- | :--- | :--- |
| **macOS (Apple Silicon M1–M4)** | `BoltDL-macos-arm64.dmg` | Open the `.dmg` and drag `BoltDL` into **Applications** |
| **macOS (Intel)** | `BoltDL-macos-x64.dmg` | Open the `.dmg` and drag `BoltDL` into **Applications** |
| **Windows 10 / 11 (64-bit)** | `BoltDL-windows-x64.exe` | Portable single-file app — **double-click to run** |

### Option 2: One-Line Installer

**macOS** (auto-detects Apple Silicon / Intel, installs to `/Applications`, and clears Gatekeeper quarantine):

```bash
curl -fsSL https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.sh | bash
```

**Windows (PowerShell)** (downloads `BoltDL.exe` and creates Desktop & Start Menu shortcuts):

```powershell
irm https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.ps1 | iex
```

> **First-Launch Security Prompt (Unsigned Open-Source Build)**
>
> BoltDL is free open-source software without a paid Apple/Microsoft code-signing certificate:
> - **macOS**: If you installed manually via `.dmg` and macOS says the app is "damaged" or from an "unidentified developer", run `xattr -cr /Applications/BoltDL.app` in Terminal (the one-line installer handles this automatically).
> - **Windows**: If SmartScreen appears, click **More info → Run anyway**.

---

## Highlights

- **Truly Native & Ultra-Light**
  - **macOS**: Direct `objc2-app-kit` bindings with native vibrancy sidebar (`NSVisualEffectView`), crisp Retina segment progress cards, and live speed in the menu bar (`NSStatusItem`).
  - **Windows**: Direct `windows-rs` Win32 GDI double-buffered ClearType rendering, DWM dark/light titlebar support, and system tray integration.
  - **Zero C Dependencies**: Atomic JSON state persistence (no bundled SQLite) and native OS TLS (`Security.framework` / `SChannel`).
- **High-Speed Multi-Threaded Download Engine (`boltdl-core`)**
  - **IDM-Style Dynamic Midpoint Work-Stealing**: Idle workers automatically split the slowest active segment in half, eliminating tail latency and saturating gigabit links.
  - **Parallel HTTP/1.1 Connections + HTTP/2 Probing**: Bypasses single-connection TCP bottlenecks while seamlessly falling back to single-stream mode when servers don't support `Range`.
  - **Pre-Allocated Lock-Free Positional Writes**: Writes directly to target offsets (`pwrite` / `seek_write`) and atomically renames on completion — zero "stuck at 99% merging" stalls.
  - **Everyday Ergonomics**: Pause/resume across restarts, live **Reveal in Finder / Explorer** even while downloading, auto system proxy + custom HTTP/SOCKS5 proxy, RFC 5987 UTF-8 filenames, smart deduplication, global speed limit, and SHA-256 verification.
- **Light / Dark Theme & Bilingual UI**
  - Supports **System / Light / Dark** appearance modes with instant toggle (`⌘T` / `Ctrl+T` or sidebar button).
  - Built-in **English & 简体中文** interface with auto system locale detection (`⌘L` / `Ctrl+L` or Settings).

---

## Keyboard Shortcuts

| Action | macOS | Windows |
| :--- | :--- | :--- |
| New Download | `⌘N` | `Ctrl+N` |
| Quick Paste URL from Clipboard | `⌘V` / `⇧⌘V` | `Ctrl+V` |
| Switch Light / Dark Theme | `⌘T` | `Ctrl+T` |
| Switch Language (EN / 中文) | `⌘L` | `Ctrl+L` |
| Preferences | `⌘,` | Sidebar `⚙ Settings` |
| Hide to Menu Bar / System Tray | `⌘W` | Close button |

---

## Build from Source & CLI

Requires [Rust](https://rustup.rs/) (Edition 2024, latest stable):

```bash
git clone https://github.com/huhichao/BoltDL.git
cd BoltDL

# Run all unit & integration tests
cargo test --workspace

# macOS: compile release & install /Applications/BoltDL.app in one command
./scripts/install-macos-app.sh

# Build release binaries
cargo build --release
./target/release/boltdl

# Or use the standalone multi-threaded CLI downloader
./target/release/boltdl-cli https://example.com/file.zip -c 16
```

---

## Workspace Layout

```text
BoltDL/
├── crates/
│   ├── core/       # boltdl-core: async Rust download engine (dynamic segments, positional I/O, i18n, persistence)
│   ├── cli/        # boltdl-cli:  minimal multi-threaded CLI downloader
│   └── desktop/    # boltdl:      native macOS (AppKit) & Windows (Win32) desktop app
├── scripts/
│   ├── install.sh             # macOS one-line installer
│   ├── install.ps1            # Windows PowerShell one-line installer
│   ├── install-macos-app.sh   # Local source-to-/Applications installer
│   └── package-macos-dmg.sh   # macOS DMG packager
├── assets/logo/               # Brand SVGs & desktop icons (.icns / .ico)
└── .github/workflows/         # CI & automated multi-platform Release workflow
```

---

## Author

- **[@huhichao](https://github.com/huhichao)**

## License

Licensed under the **[MIT License](./LICENSE)**. Contributions, issues, and feature requests are welcome!
