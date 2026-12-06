<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

极速、极简、零重型框架的纯 Rust 跨平台原生下载器（macOS & Windows），内置中英双语切换。

An ultra-fast, minimalist, 100% pure-Rust native download manager for **macOS & Windows** with zero WebView / zero GUI framework bloat and instant **Chinese / English** bilingual switching.

---

## 核心特性 / Highlights

- **毫秒级瞬开 & 极致轻量 / Millisecond Startup & Ultra-Low Footprint**
  - 无 Electron、无 WebView、无第三方 GUI 框架。
  - **macOS**：纯 Rust `objc2-app-kit` 直调原生 AppKit（原生毛玻璃侧边栏 `NSVisualEffectView` + Retina 自绘分片卡片 + 菜单栏实时网速 `NSStatusItem`）。
  - **Windows**：纯 Rust `windows-rs` 直调原生 Win32 + 双缓冲 ClearType 绘制 + 深浅色系统自适应（DWM Dark Mode）+ 系统托盘常驻。
  - **零 C 依赖状态存储**：原子写入持久化（无捆绑 SQLite C 库），原生系统 TLS（macOS `Security.framework` / Windows `SChannel`）。
- **跑满宽带的高速核心 / High-Speed Dynamic-Segment Engine (`boltdl-core`)**
  - **IDM 式动态二分窃取算法**：空闲线程自动切分最慢活跃分片的剩余区间，彻底消除长尾拖尾。
  - **多连接 HTTP/1.1 并发 + HTTP/2 探测**：避免单连接拥塞控制瓶颈，同时对小文件与不支持 `Range` 的服务端无缝降级单流。
  - **预分配零合并 + 无锁定位写入**：macOS `write_at` / Windows `seek_write` + 512 KiB 写缓冲，下载完成原子 `rename`，告别 99% 合并卡顿。
  - **自动识别系统代理 & 断点续传**：支持 `Content-Disposition` (RFC 5987 UTF-8) 文件名解析、同名智能重命名、全局限速与 SHA-256 校验。
- **中英双语 / Bilingual (简体中文 / English)**
  - 自动检测系统语言，点击侧边栏 `中 / EN` 按钮或按 `⌘L` / `Ctrl+L` 实时切换。

---

## 目录结构 / Workspace Layout

```text
rust-downloader/
├── crates/
│   ├── core/      # boltdl-core: 纯 Rust 异步下载引擎（动态分片、无锁写入、i18n、持久化）
│   ├── cli/       # boltdl-cli:  极简命令行下载器 & 性能压测工具
│   └── desktop/   # boltdl:      macOS (AppKit) & Windows (Win32) 原生桌面端
└── .github/workflows/ci.yml
```

---

## 快速构建与运行 / Build & Run

```bash
# 运行核心引擎测试（含动态分片、非 Range 回退、暂停续传、SHA-256 完整性校验）
cargo test -p boltdl-core

# 编译 Release 版本
cargo build --release

# 启动桌面端（macOS / Windows）
./target/release/boltdl

# 或使用命令行极速下载
./target/release/boltdl-cli https://example.com/file.zip -c 16
```

## 快捷键 / Shortcuts

| 功能 / Action | macOS | Windows |
| :--- | :--- | :--- |
| 新建下载 / New Download | `⌘N` | `Ctrl+N` |
| 粘贴剪贴板链接并下载 / Quick Paste URL | `⌘V` / `⇧⌘V` | `Ctrl+V` |
| 切换中英双语 / Toggle Language | `⌘L` | `Ctrl+L` |
| 偏好设置 / Preferences | `⌘,` | 侧边栏 `⚙` |
| 隐藏到托盘 / Hide to Tray | `⌘W` | 关闭按钮 |
