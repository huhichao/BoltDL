# Changelog

All notable changes to **BoltDL** are documented in this file.

## [Unreleased]

---

## [v0.3.2] - 2026-12-16

### 简体中文

- **视频下载**。修复暂停请求可能在两次进度更新之间丢失的问题。下载工具没有提供速度或剩余时间时，清除过期的估算值。macOS 现在会把程序异常写入应用数据目录下的 `crash.log`。
- **磁力链接与种子**。桌面端在获取多文件种子的元数据后显示文件选择窗口，暂停后可恢复已确认的选择。支持磁力链接中的 `x.pe` 节点提示。等待元数据超过 120 秒时会提示重试或使用种子文件。下载仍取决于可用节点。
- **Windows**。将临时文件清理和网络初始化移出启动流程。新增独立托盘图标，改进跨屏缩放、窗口最小尺寸和列表滚动时的工具栏显示。
- **macOS 与 Windows**。更新应用图标、主题按钮和设置按钮，改善深色模式下的对比度。长文件名按实际宽度缩略，保留扩展名与速度显示空间。macOS 使用 SF Symbols，保留原生菜单栏图标。

### English

- **Video downloads**. Pause requests now survive gaps between progress updates. Missing speed and ETA updates clear stale estimates. macOS now writes panic reports to `crash.log` in the app data directory.
- **Magnets and torrents**. Desktop users can choose files after metadata arrives and resume with the same selection. BoltDL uses explicit `x.pe` peer hints and offers a retry after a 120-second metadata timeout. Availability still depends on peers.
- **Windows**. Moved temporary file cleanup and network initialization off the startup path. Added a separate tray icon and improved per-monitor scaling, minimum window dimensions and toolbar visibility while scrolling.
- **Both desktops**. Refreshed app icons, theme and settings controls, dark mode contrast and progress animations. Long filenames now use measured text widths to keep extensions and speed visible. macOS uses SF Symbols and retains its native menu bar icon.

[Full changelog / 完整变更](https://github.com/huhichao/BoltDL/compare/v0.3.1...v0.3.2)

---

## [v0.3.1] - 2026-12-11

### English

#### Fixed
- **Zero-Speed Media ETA Divide-by-Zero Crash**: Replaced eager `(spd > 0).then_some(rem / spd)` with safe checked division (`estimate_eta_secs`) in media & task progress updates so zero instantaneous speed no longer panics and aborts the app.
- **Windows `ShellExecuteW` Reentrant `RefCell` Panic**: Released the `APP_STATE` `RefCell` borrow before invoking `open_file`, `reveal_task_in_folder`, and `reveal_in_folder` on card button clicks and extension export, preventing reentrant `WM_APP_REFRESH` message dispatch from panicking with `RefCell already borrowed`.

---

### 简体中文

#### 修复
- **修复媒体下载瞬时速度为 0 时的除零闪退**：将媒体与任务 ETA 计算中急切求值的 `(spd > 0).then_some(rem / spd)` 替换为安全整除（`estimate_eta_secs` / `checked_div`），避免下载速度归零时触发除零 Panic 导致程序退出。
- **修复 Windows 下 `ShellExecuteW` 消息重入引起的 `RefCell` 崩溃**：在点击任务卡片“打开/在文件夹中显示”及导出浏览器扩展前先释放 `APP_STATE` 的 `RefCell` 借用，避免 `ShellExecuteW` 同步派发 `WM_APP_REFRESH` 时触发 `RefCell already borrowed` 闪退。

**Full Changelog**: https://github.com/huhichao/BoltDL/compare/v0.3.0...v0.3.1

---

## [v0.3.0] - 2026-12-10

### English

#### Added
- **Generic Web Media & Video Stream Engine**: Added built-in support for web video & media stream downloads (HLS / DASH / web pages) powered by optional on-demand managed tools (`yt-dlp`, `ffmpeg`, `deno`), featuring a **"Parse web video"** checkbox in the macOS & Windows Add Download dialog, live extraction/merging status, and CLI flags (`--media`, `-f/--format`, `--list-formats`, `--cookies`, `--install-tools`, `--update-tools`).
- **HuggingFace Download Optimization**: Added dedicated HuggingFace download handling and Access Token (`hf_...`) support in both Desktop Settings and `boltdl-cli` (`--hf-token`).
- **Ultra-Lightweight NSIS Windows Installer**: Replaced Inno Setup with an NSIS 3 solid-LZMA installer (`BoltDL-windows-x64-setup.exe`, ~75 KB stub, ~100 KB uninstaller, desktop-only), roughly halving the Windows installer download size to ~2 MB while keeping bilingual English / Simplified Chinese UI, custom install folder, Desktop & Start Menu shortcuts, optional auto-start, `boltdl://` protocol registration, and automatic cleanup of legacy Inno Setup uninstaller entries.
- **Open Completed Downloads from Extension Popup**: Added one-click opening of finished downloads directly from the browser extension popup.
- **Gitee Mirror & Automated Release Sync**: Added GitHub + Gitee dual repository/download links, `BOLTDL_MIRROR=gitee` support in one-line installers (`install.sh` / `install.ps1`), and automated Gitee Release publishing in GitHub Actions.

#### Improved & Fixed
- **Firefox Download Interception**: Switched extension calls to `wxt/browser` Promise APIs to fix download interception reliability on Firefox.
- **Local Bridge DNS Rebinding Protection**: Added strict loopback `Host` header validation on the local HTTP bridge.
- **Grouped Release Download Tables**: Automatically prepends platform-grouped Quick Download tables to GitHub & Gitee Release notes.

---

### 简体中文

#### 新增
- **通用网页媒体与视频流下载引擎**：新增通用网页视频与流媒体下载能力（支持 HLS / DASH / 网页视频解析），按需托管外部工具（`yt-dlp` / `ffmpeg` / `deno`），macOS 与 Windows 新建下载弹窗新增「**解析网页视频**」勾选开关并实时展示解析与音视频合并进度，命令行 `boltdl-cli` 同步新增 `--media`、`-f/--format`、`--list-formats`、`--cookies`、`--install-tools`、`--update-tools` 参数。
- **HuggingFace 下载优化**：针对 HuggingFace 模型与大文件下载进行专项优化，桌面端设置与命令行（`--hf-token`）均支持配置 Access Token（`hf_...`）。
- **超轻量 NSIS Windows 安装包**：将 Windows 安装程序（`BoltDL-windows-x64-setup.exe`）由 Inno Setup 升级为 NSIS 3 固实 LZMA 压缩打包（仅桌面端、~75 KB 引导头、~100 KB 卸载器），安装包体积较此前近乎减半（压缩至约 ~2 MB），同时完整保留中英双语界面、自选安装目录、桌面/开始菜单快捷方式、可选开机自启、`boltdl://` 协议注册以及旧版 Inno 卸载残留自动清理。
- **扩展弹窗一键打开已完成文件**：支持在浏览器扩展弹窗中直接点击打开已下载完成的文件。
- **Gitee 双仓镜像与自动发布 Release**：README 与一键安装脚本全面支持 GitHub + Gitee 双源（`BOLTDL_MIRROR=gitee` 国内镜像加速），并在 GitHub Actions 中新增 Gitee Release 自动同步发布能力。

#### 优化与修复
- **修复 Firefox 扩展下载拦截**：迁移至 `wxt/browser` Promise API，修复 Firefox 浏览器下下载接管异常问题。
- **本地桥接安全加固**：新增本地回环 `Host` 请求头校验，防范 DNS Rebinding 攻击。
- **Release 下载引导优化**：自动在 Release 说明顶部生成按平台分组的快速下载表格。

**Full Changelog**: https://github.com/huhichao/BoltDL/compare/v0.2.2...v0.3.0

---

## [v0.2.2] - 2026-12-08

### English

#### Added
- **Cross-Browser MV3 Extension & Local Bridge**: Added a built-in loopback HTTP bridge and MV3 browser extension for Chrome, Edge, Brave, Arc, and Firefox with automatic download interception, page media sniffer, `Alt`-hold bypass, `boltdl://` wake-up protocol, and offline wake-up prompt with browser fallback.
- **Offline Bundled Extension & Interactive Install Guide**: Desktop builds now embed the Chrome/Edge extension offline and provide a two-step guided modal (open browser extensions page with automatic URL copy fallback, export/open isolated extension folder, Copy Path, and a one-time onboarding badge on Settings & Install Extension).
- **Windows Installer & macOS Drag-to-Applications DMG**: Added a lightweight Inno Setup 6 Windows installer (`BoltDL-windows-x64-setup.exe`) with automatic Simplified Chinese / English UI detection, user-selectable install directory, desktop shortcut, optional auto-start, and `boltdl://` protocol registration, plus a polished macOS drag-to-Applications DMG installer.
- **About Modal & Startup Timer**: Added a native About dialog with GitHub & Releases update links on both macOS and Windows, and a subtle top-left startup duration indicator.

#### Improved & Fixed
- **Windows Extension Settings & Native Checkbox**: Added an SDF anti-aliased native checkbox (`draw_checkmark`), compacted the browser extension settings into a single macOS-aligned row with a primary blue Install Extension button, and prioritized the user's default Chromium browser via `ShellExecuteW` when opening the extensions page.

---

### 简体中文

#### 新增
- **跨浏览器 MV3 扩展与本地桥接**：内置 `127.0.0.1` 本地接口与 Chrome / Edge / Brave / Arc / Firefox 浏览器扩展，支持自动拦截接管下载、网页媒体嗅探、按住 `Alt` 临时绕过、`boltdl://` 协议唤醒以及客户端未启动时的唤醒/回退提示。
- **离线内置扩展与两步安装引导**：桌面端直接内嵌离线浏览器扩展，内置清晰的两步引导弹窗（第一步唤起浏览器扩展页并同步复制扩展页地址兜底，第二步导出/打开独立扩展目录或一键复制路径），并在设置入口和安装扩展按钮上新增一次性红点与「推荐」角标。
- **Windows 安装程序与 macOS 拖拽 DMG**：新增轻量级 Inno Setup 6 Windows 安装包（`BoltDL-windows-x64-setup.exe`），支持按系统语言自动切换简中/英文安装界面、自定义安装目录、桌面快捷方式、可选开机自启与 `boltdl://` 协议注册；同时升级 macOS 拖拽安装 DMG。
- **关于弹窗与启动耗时显示**：macOS / Windows 双端新增「关于」弹窗（含 GitHub 与 Releases 更新入口），并在窗口左上角展示启动耗时。

#### 优化与修复
- **Windows 扩展设置与自绘复选框**：新增 SDF 抗锯齿复选框（`draw_checkmark`），将浏览器扩展设置收拢为与 macOS 一致的紧凑单行并将「安装扩展...」升级为蓝色主按钮；修复 Windows 唤起默认浏览器扩展页及状态路径裁切问题。

**Full Changelog**: https://github.com/huhichao/BoltDL/compare/v0.2.0...v0.2.2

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
