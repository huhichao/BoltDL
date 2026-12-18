<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/boltdl-horizontal-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/boltdl-horizontal-color.svg">
    <img alt="BoltDL — 极速轻量原生下载器 & CLI" src="assets/logo/boltdl-horizontal-color.svg" height="64">
  </picture>
</p>

<p align="left">
  <a href="./README.md">English</a> · <strong>简体中文</strong>
  &nbsp;|&nbsp;
  <a href="https://github.com/huhichao/BoltDL">GitHub</a> · <a href="https://gitee.com/chaocloud/BoltDL/">Gitee（国内镜像）</a>
</p>

<p align="left">
  <a href="https://github.com/huhichao/BoltDL/releases/latest"><img src="https://img.shields.io/github/v/release/huhichao/BoltDL?label=Release&color=0F6FFF" alt="Latest Release"></a>
  <a href="https://github.com/huhichao/BoltDL/stargazers"><img src="https://img.shields.io/github/stars/huhichao/BoltDL?label=Stars&color=F59E0B" alt="GitHub Stars"></a>
  <a href="https://github.com/huhichao/BoltDL/actions"><img src="https://img.shields.io/github/actions/workflow/status/huhichao/BoltDL/ci.yml?branch=main&label=CI" alt="CI Status"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-222222" alt="macOS and Windows">
  <img src="https://img.shields.io/badge/安装包-1.75%20MB%20(Win)-0F6FFF" alt="1.75 MB Windows 安装包">
  <img src="https://img.shields.io/badge/Startup-~5%20ms-2EA043" alt="5 ms Startup">
  <img src="https://img.shields.io/badge/RAM-4.1%20MB%20(Win)-0F6FFF" alt="4.1 MB RAM">
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-MIT-2EA043.svg" alt="MIT License"></a>
</p>

**BoltDL** is a fast, ultra-lightweight native download manager & CLI for **macOS and Windows** (1.75 MB Windows installer, ~5 ms startup, 4.1 MB RAM, free & open source).

**BoltDL** 是一款**极速、超轻量、纯原生**的跨平台下载器（支持 **macOS & Windows**，Windows 安装包仅 **1.75 MB**，**~5 ms** 秒开，仅占 **4.1 MB** 内存，干净无广告，免费开源）。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/macos-dark-zh.png">
    <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/macos-light-zh.png">
    <img alt="BoltDL 桌面端截图" src="assets/screenshots/macos-dark-zh.png" width="840">
  </picture>
</p>

---

## 为什么选 BoltDL？

- **超小体积，干净无广告**：Windows 安装包仅 **1.75 MB**、macOS 仅 **2.29 MB**，几秒下完即装即用，彻底告别动辄上百 MB 的臃肿客户端。
- **一点就开，几乎不占内存**：Windows 桌面端约 **5 ms** 秒开、仅占 **4.1 MB** 内存；后台空闲 **0% CPU**，常驻菜单栏或系统托盘也不会拖慢电脑。
- **原生颜值，顺手好用**：macOS 原生毛玻璃界面与顶部菜单栏实时网速，Windows 清晰字体与系统托盘常驻，支持深浅色主题自动跟随系统，内置简体中文 / English 双语。
- **日常下载一网打尽**：
  - **多线程跑满宽带**：支持断点续传、下载中随时打开文件夹、链接过期右键换链续传，并针对 **HuggingFace** 大模型下载做了专项优化。
  - **网页视频与媒体流一键下载**：配合浏览器插件自动识别网页视频与音频流，带上当前登录状态一键满速下载并自动合并音视频。
  - **磁力、种子与专链直接下**：原生支持磁力链（`magnet:?`）、`.torrent` 种子文件、种子直链及迅雷/旋风/快车专链，平时零后台占用、下完自动停止做种。
  - **浏览器无缝接管**：装好插件后点击网页下载自动接管，还支持批量抓取页面资源、在弹窗里直接打开已完成的文件。

| 实测对比 | **BoltDL** | 常见下载器 |
| :--- | :--- | :--- |
| **安装包体积** | **1.75 MB**（Windows）· **2.29 MB**（macOS） | 80 – 150+ MB |
| **启动速度** | **~5 ms**（Windows）· **~0.3 – 0.6 s**（macOS） | 1.5 – 4+ s |
| **空闲内存** | **4.1 MB**（Windows）· **~32 MB**（macOS） | 150 – 400+ MB |

> 注：macOS 上约 32 MB 内存主要来自系统原生界面与 Retina 屏幕显存开销，下载引擎本身仅占 2–3 MB。

---

## 界面预览（深色 / 浅色原生主题）

| 深色模式 | 浅色模式 |
| :---: | :---: |
| <img src="assets/screenshots/macos-dark-zh.png" alt="BoltDL 深色模式" width="440"> | <img src="assets/screenshots/macos-light-zh.png" alt="BoltDL 浅色模式" width="440"> |

---

## 快速安装

官方双仓地址：**[GitHub（国际源）](https://github.com/huhichao/BoltDL)** · **[Gitee（国内高速镜像）](https://gitee.com/chaocloud/BoltDL/)**

### 桌面版（小白推荐）

前往 **[GitHub Releases 最新版本页](https://github.com/huhichao/BoltDL/releases/latest)** 或 **[Gitee Releases 国内镜像页](https://gitee.com/chaocloud/BoltDL/releases)** 直接下载：

| 系统平台 | 下载文件 | 安装方式 |
| :--- | :--- | :--- |
| **macOS（Apple Silicon / M 系列芯片）** | `BoltDL-macos-arm64.dmg` | 双击打开 `.dmg`，按指引将 `BoltDL` 拖进 **Applications（应用程序）** |
| **macOS（Intel 芯片）** | `BoltDL-macos-x64.dmg` | 双击打开 `.dmg`，按指引将 `BoltDL` 拖进 **Applications（应用程序）** |
| **Windows 10 / 11 安装版（小白推荐）** | `BoltDL-windows-x64-setup.exe` | **1.75 MB** 轻量安装向导，免管理员权限、**可自选安装目录**，自动创建快捷方式与卸载入口 |
| **Windows 10 / 11 绿色便携版** | `BoltDL-windows-x64.exe` | 单文件免安装，双击即可使用 |

也支持**一行命令自动安装**（支持 GitHub 与 Gitee 国内加速双源）：

**macOS**（自动识别芯片、装入「应用程序」并自动清除首次安全拦截）：

```bash
# GitHub 国际源
curl -fsSL https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.sh | bash

# Gitee 国内镜像加速
curl -fsSL https://gitee.com/chaocloud/BoltDL/raw/main/scripts/install.sh | BOLTDL_MIRROR=gitee bash
```

**Windows（PowerShell）**（自动下载 `BoltDL.exe` 并创建桌面与开始菜单快捷方式）：

```powershell
# GitHub 国际源
irm https://raw.githubusercontent.com/huhichao/BoltDL/main/scripts/install.ps1 | iex

# Gitee 国内镜像加速
$env:BOLTDL_MIRROR='gitee'; irm https://gitee.com/chaocloud/BoltDL/raw/main/scripts/install.ps1 | iex
```

> **首次打开系统安全提示说明（免费开源未签名软件常见）**
> - **macOS**：若通过 `.dmg` 手动拖入后首次打开提示「无法验证开发者」或「已损坏」，在终端运行一行 `xattr -cr /Applications/BoltDL.app` 即可（用上方一行命令安装已自动处理）。
> - **Windows**：若 SmartScreen 弹出拦截提示，点击 **「更多信息」→「仍要运行」** 即可。

---

### 浏览器扩展（Chrome / Edge / Brave / Arc / Firefox）

桌面端已**离线内置** Chrome / Edge 扩展，打开客户端「⚙ 设置 → 安装扩展」即可按两步引导装好；也可以从 Release 下载独立扩展包：

| 浏览器 | Release 扩展包 | 安装方式 |
| :--- | :--- | :--- |
| **Chrome / Edge / Brave / Arc** | `BoltDL-extension-chrome.zip` | 推荐在桌面端「设置」内一键引导安装；或解压后在 `chrome://extensions/` 开启开发者模式加载 |
| **Firefox** | `BoltDL-extension-firefox.zip` | 打开 `about:debugging#/runtime/this-firefox` → 「临时载入附加组件」 |

- **装完即连，零配置**：自动连接本机桌面端，不用手动填密钥或端口。
- **离线不丢文件，一键打开**：客户端未启动时自动交给浏览器原生下载，也可在弹窗内一键唤醒客户端，已完成的文件还能在弹窗里直接点开。
- **网页视频嗅探 & 临时放行**：自动识别当前网页的视频/音频流并一键下载，支持批量抓取页面链接；按住 **`Alt`**（macOS 为 **`Option`**）点击链接可单次改用浏览器自带下载。

---

### 命令行版（`boltdl-cli` · ~8 ms 瞬启）

喜欢终端或脚本批量下载的用户，可以直接在 **[GitHub Releases](https://github.com/huhichao/BoltDL/releases/latest)** 或 **[Gitee Releases](https://gitee.com/chaocloud/BoltDL/releases)** 下载独立的 `boltdl-cli`：

| 系统平台 | 下载文件 |
| :--- | :--- |
| **macOS（Apple Silicon）** | `boltdl-cli-macos-arm64.tar.gz` |
| **macOS（Intel）** | `boltdl-cli-macos-x64.tar.gz` |
| **Windows（64 位）** | `boltdl-cli-windows-x64.exe`（也已包含在 `BoltDL-windows-x64.zip` 中） |

```bash
# 16 线程高速下载并指定保存目录
boltdl-cli https://example.com/large-file.zip -c 16 -d ~/Downloads

# 携带 Referer / Cookie 请求头并自动校验 SHA-256
boltdl-cli https://example.com/private.tar.gz -e https://example.com -b "sid=xxx" --sha256

# 下载磁力链、本地 .torrent 种子或迅雷 thunder:// 链接
boltdl-cli "magnet:?xt=urn:btih:..." -d ~/Downloads
boltdl-cli ./ubuntu.torrent -d ~/Downloads
boltdl-cli "thunder://QUFodHRwczovL2V4YW1wbGUuY29tL2ZpbGUuemlwWlo="

# 解析并下载网页视频 / 媒体流（按需自动托管 yt-dlp / ffmpeg）
boltdl-cli "https://example.com/video" --media -f 1080p -d ~/Downloads
```

---

## 日常使用与快捷键

新建下载时，每行粘贴一个链接。窗口会显示有效、重复和无效的数量。同一批次中的相同输入只添加一次。提交后，未添加的内容留在输入框内，方便修改后重试。展开「高级选项」可调整分片数、请求头和单任务文件名。

桌面版每次启动时会向 GitHub 和 Gitee 查询最新稳定版，也可在「关于与更新」中手动检查。优先选择版本较新的源，同版本时优先使用响应较快的源。确认后，安装包会下载到默认下载目录。下载失败时会尝试同版本的另一来源。若两个来源提供的 SHA-256 不一致，更新将停止。校验通过后会定位到文件，请手动安装。

- **明暗主题切换**：点左下角主题按钮或按 `⌘T` / `Ctrl+T` 一键切换，也可在设置里选择「跟随系统」。
- **复制即下**：复制普通链接、磁力/种子链接、多行批量链接，或浏览器「复制为 cURL」命令，在窗口按 `⌘V` / `Ctrl+V` 即可直接开始下载；本地 `.torrent` 种子直接拖进窗口就能下。
- **右键实用操作**：右键任务可**换新链接续传**（解决网盘/签名链接过期）、查看报错详情或连同本地文件一起删除；双击已完成任务可直接打开文件。

| 功能 | macOS | Windows |
| :--- | :--- | :--- |
| 搜索文件名 | `⌘F` | `Ctrl+F` |
| 新建下载 | `⌘N` | `Ctrl+N` |
| 粘贴剪贴板链接 | `⌘V` / `⇧⌘V` | `Ctrl+V` |
| 切换明暗主题 | `⌘T` | `Ctrl+T` |
| 切换语言（中 / EN） | `⌘L` | `Ctrl+L` |
| 偏好设置 | `⌘,` | 侧边栏 `⚙ 设置` |
| 隐藏到菜单栏 / 托盘 | `⌘W` | 关闭按钮 |

---

## 底层机制与技术架构（开发者向）

如果你关心 BoltDL 为什么能做到 ~2 MB 又跑满带宽：

- **100% 纯 Rust 原生栈，零重型框架**
  - **macOS**：基于 `objc2-app-kit` 直调原生 AppKit（`NSVisualEffectView` 毛玻璃、Retina 自绘分片进度条、`NSStatusItem` 菜单栏），无 Electron、无 WebView、无 Qt。
  - **Windows**：基于 `windows-rs` 直调原生 Win32 + 双缓冲 ClearType 绘制 + DWM 原生深浅标题栏 + 系统托盘，配合 NSIS 3 固实 LZMA 打包将安装程序压至 1.75 MB。
  - **零 C 依赖**：状态持久化使用原子写入 JSON（不捆绑 SQLite C 库），TLS 直接复用系统原生 `Security.framework` / `SChannel`。
- **单 RTT 首流复用 + IDM 式动态二分窃取调度（`boltdl-core`）**
  - 首包直接发起 `Range: bytes=0-` 探测并把存活响应流无缝移交首个分片线程，省去额外 `HEAD` 握手延迟，同时并发拉起多条 HTTP/1.1 连接跑满带宽。
  - 空闲线程自动二分切分最慢分片（收尾阶段自适应下探至 128 KiB + 慢连接自动重连 + `429/503` 动态降并发），彻底消除 99% 长尾卡顿。
- **双水位防坏块续传 + 双缓冲无锁定位写盘（告别 99% 合并卡顿）**
  - 严格分离网络 `claimed` 与磁盘 `flushed` 双游标，配合 512 KiB Ping-Pong 双缓冲流水线定位落盘（macOS `pwrite` + 连续空间预留 / Windows `seek_write` + NTFS 稀疏文件），断网、强杀或 `Ctrl+C` 绝不产生全零坏块。
  - 下载前自动预检磁盘剩余空间，完成瞬间原子 `rename` 零合并等待。

### 从源码构建

需要安装 [Rust](https://rustup.rs/)（Edition 2024，最新 stable）：

```bash
# GitHub
git clone https://github.com/huhichao/BoltDL.git
# 或 Gitee（国内镜像）
# git clone https://gitee.com/chaocloud/BoltDL.git
cd BoltDL

cargo test --workspace                 # 运行全部测试
./scripts/install-macos-app.sh         # macOS：一键编译并安装到 /Applications/BoltDL.app
cargo build --release                  # 编译桌面端与 CLI Release 版本
```

```text
BoltDL/
├── crates/
│   ├── core/       # boltdl-core: 纯 Rust 异步下载引擎、动态分片调度、定位写入、本地扩展 Bridge、i18n
│   ├── cli/        # boltdl-cli:  独立 ~8 ms 命令行下载器
│   └── desktop/    # boltdl:      macOS (AppKit) & Windows (Win32) 原生桌面端
├── extension/      # 跨浏览器 Manifest V3 扩展（Chrome / Edge / Firefox，WXT + TypeScript）
├── scripts/        # 一键安装脚本与 macOS .app / .dmg 打包脚本
└── .github/workflows/  # CI 与多平台自动打包发布工作流
```

---

## 免责声明

BoltDL 是一款通用型开源文件下载与传输工具，仅供合法的个人日常使用、技术学习与研究交流。凡下载、安装或使用本软件（包括桌面端、命令行工具及配套浏览器扩展），即视为您已阅读并同意以下条款：

- **技术中立与合法合规**：BoltDL 仅作为本地传输工具运行，**不存储、不索引、不代理、不分发任何第三方资源**，亦不用于绕过 DRM 版权保护、付费墙或访问控制。使用者须严格遵守所在国家/地区的法律法规、知识产权法规及目标网站的服务条款（ToS），仅下载您拥有合法权限、获得授权或依法可获取的内容。
- **行为与责任自负**：使用者应对其自行输入的链接、种子/磁力、流媒体地址及下载/传输的一切内容承担全部法律责任。因违规使用、侵权下载或高频请求引发的版权纠纷、账号受限/封禁、IP 限流或其他后果，均与本项目及作者无关。
- **无第三方关联与外部组件说明**：本项目为独立开源软件，与文档中提及的任何第三方网站、视频平台或协议方无隶属、合作或背书关系。按需调用的外部开源组件（如 `yt-dlp`、`ffmpeg`、`deno`）均为独立的第三方项目，受其各自开源协议与条款约束。
- **纯本地处理与免费防骗提示**：所有下载任务、浏览器 Cookie、请求头及访问令牌均仅在您本机处理，不会上传至任何开发者服务器。BoltDL 通过官方 [GitHub](https://github.com/huhichao/BoltDL) 与 [Gitee](https://gitee.com/chaocloud/BoltDL/) 仓库**完全免费开源发布**，请警惕任何二次打包、植入广告或付费倒卖行为。
- **按“原样”提供（AS IS）**：依据 [MIT License](./LICENSE)，本软件按“原样”提供，不附带任何明示或暗示的担保。在任何情况下，作者及贡献者均不对因使用或无法使用本软件导致的任何直接或间接损失、数据丢失或服务中断承担法律责任。

---

## 作者

- **[@huhichao](https://github.com/huhichao)**

## 开源协议

本项目基于 **[MIT License](./LICENSE)** 开源，欢迎提 Issue 与 PR！

> ⭐ 如果觉得 **BoltDL** 好用，欢迎点右上角 **Star** 收藏支持，方便以后快速找回与跟进更新！
