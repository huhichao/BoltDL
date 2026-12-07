# Changelog

All notable changes to **BoltDL** are documented in this file.

## [Unreleased]

---

## [v0.2.0] - 2026-12-07

### English

#### Added
- **BitTorrent P2P & Special Links**: Native `magnet:?` and `.torrent` P2P downloads (DHT + PEX + uTP + UPnP + public trackers, lazily initialized with zero idle overhead and auto-stop seeding on completion), plus automatic decoding of `thunder://`, `qqdl://`, and `flashget://` links.
- **One-Step `.torrent` URL Auto-Download**: Downloading an `http(s)://.../*.torrent` link automatically validates the torrent and transitions the task into a live P2P content download without extra clicks.
- **Crash-Safe Resume & Single-RTT Stream Handoff**: Dual-watermark (`claimed` vs `flushed`) crash-safe resume with double-buffered positional writes (`pwrite` / `seek_write` + sparse files), `Range: bytes=0-` first-request stream handoff (zero wasted `HEAD` RTT), and upfront free disk-space checks.
- **Browser cURL Paste & URL Refresh**: Paste DevTools "Copy as cURL" snippets directly to auto-extract `Cookie`, `Referer`, `Authorization`, and other headers; right-click active/failed tasks to refresh expired signed URLs while preserving downloaded segments.

#### Improved & Fixed
- **Windows Native UI Overhaul**: Introduced an SDF anti-aliased 32-bit DIB rendering engine (`canvas.rs`), replaced standalone Win32 popup dialogs with an in-window embedded Settings view and dimmed in-window overlay modals (Add Download, Refresh URL, confirmations), embedded a Common Controls v6 + PerMonitorV2 DPI manifest and full `.ico` branding, and added dark/light theming with `Tab`/`Enter`/`Esc` keyboard navigation.
- **macOS Menu Bar, System Tray & Close Behavior**: Replaced the `"⚡"` emoji in `NSStatusBarButton` with the official BoltDL optical-cut vector template icon (`16×18` pt, auto-adapting to light/dark menu bars and Retina displays) alongside live speed display, added a Windows tray icon, and introduced configurable close-button behavior (minimize to tray vs quit directly with active-task confirmation).
- **Cleaner Context Menu**: Removed the desktop right-click SHA-256 copy menu item to keep everyday actions focused (`boltdl-cli --sha256` remains available).

---

### 简体中文

#### 新增
- **BitTorrent P2P 与专链支持**：原生支持 `magnet:?` 磁力链与 `.torrent` 种子下载（支持 DHT + PEX + uTP + UPnP + 公共 Tracker，平时零启动/零内存开销，下载完成后自动停止做种），并自动解码 `thunder://`、`qqdl://`、`flashget://` 专链。
- **`.torrent` 直链一步自动下载**：粘贴 `http(s)://.../*.torrent` 链接下载完种子后，自动校验并原地转为 P2P 任务开始下载真实内容，无需二次操作。
- **防坏块断点续传与单 RTT 首流复用**：引入 `claimed`/`flushed` 双水位续传与双缓冲定位落盘，首包直接发起 `Range: bytes=0-` 复用响应流，并在下载前自动预检磁盘剩余空间。
- **粘贴浏览器 `curl` 与过期直链续传**：直接粘贴 DevTools「复制为 cURL」自动提取全部鉴权请求头；右键可刷新过期签名直链并保留已下载进度继续传输。

#### 优化与修复
- **Windows 原生界面全面升级**：新增基于 SDF 抗锯齿的 32 位 DIB 渲染画布，将独立弹窗升级为窗口内嵌设置页与半透明遮罩浮层卡片（新建下载、刷新链接、确认提示），内置 ComCtl32 v6 / PerMonitorV2 高分屏清单与完整 `.ico` 品牌图标，支持深浅色主题与 `Tab`/`Enter`/`Esc` 键盘快捷键导航。
- **macOS 菜单栏、系统托盘与关闭行为**：将 macOS 顶部菜单栏 `"⚡"` 字符替换为官方小尺寸光学切分模板图标（自动适配深浅色与 Retina 屏）并显示实时网速，新增 Windows 系统托盘与关闭窗口行为设置（最小化到托盘或直接退出并提示活跃任务）。
- **精简右键菜单**：移除桌面端右键 SHA-256 哈希复制项（保留命令行 `boltdl-cli --sha256`）。

**Full Changelog**: https://github.com/huhichao/BoltDL/compare/v0.1.0...v0.2.0

---

## [v0.1.0] - 2026-12-06

### English

#### Highlights
- **100% Pure-Rust Native Downloader**: Ultra-lightweight (~1.5 MB) desktop app for macOS (AppKit vibrancy UI) and Windows (Win32 ClearType UI), plus standalone `boltdl-cli` (~5–8 ms startup).
- **High-Speed Multi-Connection Engine**: Dynamic work-stealing segment scheduler with adaptive tail splitting, pause/resume/cancel, proxy & speed limit settings, and live reveal in Finder / Explorer.
- **Themes, Bilingual UI & Branding**: System / Light / Dark themes, 简体中文 & English UI, official BoltDL Velocity Bolt vector logo, and one-line installers (`install.sh` / `install.ps1`).

---

### 简体中文

#### 首个公开版本亮点
- **纯 Rust 原生跨平台下载器**：仅 ~1.5 MB 的 macOS（AppKit 毛玻璃）与 Windows（Win32 ClearType）原生桌面端，以及毫秒级瞬启的独立命令行工具 `boltdl-cli`。
- **高速多线程引擎**：IDM 式动态二分窃取分片调度、支持暂停/续传/取消、代理与限速配置，以及下载过程中随时打开所在目录。
- **双主题、双语与一键安装**：支持跟随系统/浅色/深色主题、中英双语切换、Velocity Bolt 品牌图标及一键安装脚本。

**Full Changelog**: https://github.com/huhichao/BoltDL/commits/v0.1.0
