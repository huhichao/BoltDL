<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL — 纯 Rust 原生极速多线程下载器" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

<p align="left">
  <a href="./README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="left">
  <a href="https://github.com/huhichao/BoltDL/releases/latest"><img src="https://img.shields.io/github/v/release/huhichao/BoltDL?label=Release&color=0F6FFF" alt="Latest Release"></a>
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/Built%20with-Pure%20Rust-DEA584" alt="Built with Pure Rust">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** 是一款极速、超轻量、**100% 纯 Rust 编写的跨平台原生多线程下载器**（支持 **macOS & Windows**）。

直接调用系统原生 **AppKit** 与 **Win32** 接口，**无 Electron、无 WebView、无 C 依赖**——更轻量、开源免费的 IDM / Motrix / FDM 替代方案，支持明暗主题切换与中英双语。

---

## 体积、启动速度与内存占用

基于 Release 构建（`opt-level = "z"` + Thin LTO）实测：

| 指标 | **BoltDL（纯 Rust 原生）** | 常见 Electron / WebView 下载器 |
| :--- | :--- | :--- |
| **安装包 / 成品体积** | **~1.4 MB**（`.dmg`） / **~2.0 MB** 单文件 | 80 – 150+ MB |
| **冷启动速度** | **< 60 ms**（macOS）· **< 30 ms**（Windows） | 1,000 – 3,000 ms |
| **空闲内存占用** | **~32 MB RSS**（macOS Retina 界面）· **< 15 MB**（Windows Win32） | 150 – 400+ MB |
| **UI 技术栈** | 原生 `AppKit` & `Win32`（零浏览器内核） | Chromium + Node.js |

> 每次启动的真实耗时都会实时显示在侧边栏标题下方（`v0.1 · XXms`）。

---

## 快速安装

### 方式一：直接下载安装包（小白推荐）

前往 **[GitHub Releases 最新版本页面](https://github.com/huhichao/BoltDL/releases/latest)** 下载对应版本：

| 系统平台 | 下载文件 | 安装方法 |
| :--- | :--- | :--- |
| **macOS（Apple Silicon M1–M4）** | `BoltDL-macos-arm64.dmg` | 双击打开 `.dmg`，将 `BoltDL` 拖进 **Applications（应用程序）** |
| **macOS（Intel 芯片）** | `BoltDL-macos-x64.dmg` | 双击打开 `.dmg`，将 `BoltDL` 拖进 **Applications（应用程序）** |
| **Windows 10 / 11（64 位）** | `BoltDL-windows-x64.exe` | 绿色单文件免安装，**双击直接运行** |

### 方式二：一行命令自动安装

**macOS**（自动识别芯片架构、安装到「应用程序」并自动清除首次隔离提示）：

```bash
curl -fsSL https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.sh | bash
```

**Windows（PowerShell）**（自动下载 `BoltDL.exe` 并创建桌面与开始菜单快捷方式）：

```powershell
irm https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.ps1 | iex
```

> **首次打开系统安全提示说明**
>
> 由于本项目为免费开源软件，暂未购买付费开发者签名证书：
> - **macOS**：若通过 `.dmg` 手动拖入安装后首次打开提示「无法验证开发者」或「已损坏」，在终端运行 `xattr -cr /Applications/BoltDL.app` 即可正常打开（使用上方一键脚本安装会自动处理）。
> - **Windows**：若 SmartScreen 弹出「Windows 已保护你的电脑」，点击 **「更多信息」→「仍要运行」** 即可。

---

## 核心特性

- **真正原生 & 极致轻量**
  - **macOS**：基于 `objc2-app-kit` 直调原生 AppKit，支持毛玻璃侧边栏（`NSVisualEffectView`）、Retina 高清自绘分片进度条、顶部菜单栏实时网速显示（`NSStatusItem`）。
  - **Windows**：基于 `windows-rs` 直调原生 Win32 + 双缓冲 ClearType 渲染 + DWM 深浅标题栏自适应 + 系统托盘常驻。
  - **零 C 依赖**：状态文件采用原子写入持久化（不捆绑 SQLite），TLS 直接复用系统原生 `Security.framework` / `SChannel`。
- **跑满宽带的高速多线程引擎（`boltdl-core`）**
  - **IDM 式动态二分窃取调度**：空闲线程自动切分最慢活跃分片的剩余区间，彻底消除长尾拖尾，轻松跑满千兆宽带。
  - **多连接 HTTP/1.1 并发 + HTTP/2 探测**：绕开单连接拥塞控制瓶颈；遇到小文件或不支持 `Range` 的服务端自动无缝回退单流。
  - **预分配无锁定位写入（零合并卡顿）**：直接按字节偏移写入（`pwrite` / `seek_write`），完成瞬间原子 `rename`，告别 99% 合并卡顿。
  - **日常实用细节**：断网/重启断点续传、**下载过程中随时点击「位置」直达文件或目录**、自动跟随系统代理与自定义 HTTP/SOCKS5 代理、RFC 5987 UTF-8 文件名解析、同名智能重命名、全局限速、SHA-256 校验。
- **明暗主题切换 & 中英双语**
  - 支持 **跟随系统 / 浅色 / 深色** 三种主题模式，点击侧边栏左下角按钮或按 `⌘T` / `Ctrl+T` 实时切换。
  - 自动检测系统语言，可在设置弹窗自由切换简体中文 / English，或按 `⌘L` / `Ctrl+L` 快速切换。

---

## 快捷键

| 功能 | macOS | Windows |
| :--- | :--- | :--- |
| 新建下载 | `⌘N` | `Ctrl+N` |
| 粘贴剪贴板链接并下载 | `⌘V` / `⇧⌘V` | `Ctrl+V` |
| 切换明暗主题 | `⌘T` | `Ctrl+T` |
| 切换中英双语 | `⌘L` | `Ctrl+L` |
| 偏好设置 | `⌘,` | 侧边栏 `⚙ 设置` |
| 隐藏到菜单栏 / 托盘 | `⌘W` | 关闭窗口按钮 |

---

## 从源码构建与命令行使用

需要安装 [Rust](https://rustup.rs/)（Edition 2024，建议使用最新 stable）：

```bash
git clone https://github.com/huhichao/BoltDL.git
cd BoltDL

# 运行全部测试
cargo test --workspace

# macOS：一键编译并安装到 /Applications/BoltDL.app
./scripts/install-macos-app.sh

# 编译 Release 二进制
cargo build --release
./target/release/boltdl

# 或使用极简命令行多线程下载器
./target/release/boltdl-cli https://example.com/file.zip -c 16
```

---

## 项目结构

```text
BoltDL/
├── crates/
│   ├── core/       # boltdl-core: 纯 Rust 异步下载引擎（动态分片、定位写入、i18n、持久化）
│   ├── cli/        # boltdl-cli:  极简命令行多线程下载器
│   └── desktop/    # boltdl:      macOS (AppKit) & Windows (Win32) 原生桌面端
├── scripts/
│   ├── install.sh             # macOS 一键下载安装脚本
│   ├── install.ps1            # Windows PowerShell 一键安装脚本
│   ├── install-macos-app.sh   # 本地源码一键打包安装到 /Applications
│   └── package-macos-dmg.sh   # macOS DMG 打包脚本
├── assets/logo/               # 品牌 Logo SVG 与桌面端图标 (.icns / .ico)
└── .github/workflows/         # CI 与多平台自动打包发布 (Release) 工作流
```

---

## 作者

- **[@huhichao](https://github.com/huhichao)**

## 开源协议

本项目基于 **[MIT License](./LICENSE)** 开源，欢迎 Star、提 Issue 与 PR！
