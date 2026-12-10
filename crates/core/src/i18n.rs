use crate::model::ThemeMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    ZhCn,
    EnUs,
}

impl Default for Language {
    fn default() -> Self {
        Self::detect_system()
    }
}

impl Language {
    pub fn detect_system() -> Self {
        // Fast zero-subprocess locale detection (<0.01ms) for instant startup.
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                let lower = val.to_lowercase();
                if lower.starts_with("zh") {
                    return Self::ZhCn;
                }
                if lower.starts_with("en") {
                    return Self::EnUs;
                }
            }
        }

        Self::ZhCn
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::ZhCn => Self::EnUs,
            Self::EnUs => Self::ZhCn,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::ZhCn => "中 / EN",
            Self::EnUs => "EN / 中",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Strings {
    pub app_name: &'static str,
    pub nav_all: &'static str,
    pub nav_active: &'static str,
    pub nav_completed: &'static str,
    pub btn_new_download: &'static str,
    pub btn_pause_all: &'static str,
    pub btn_resume_all: &'static str,
    pub btn_clear_done: &'static str,
    pub btn_settings: &'static str,
    pub btn_pause: &'static str,
    pub btn_resume: &'static str,
    pub btn_retry: &'static str,
    pub btn_cancel: &'static str,
    pub btn_delete: &'static str,
    pub btn_open: &'static str,
    pub btn_reveal: &'static str,
    pub btn_copy_url: &'static str,
    pub btn_start: &'static str,
    pub btn_close: &'static str,
    pub btn_save: &'static str,
    pub btn_browse: &'static str,
    pub btn_open_torrent: &'static str,
    pub status_queued: &'static str,
    pub status_probing: &'static str,
    pub status_resolving_meta: &'static str,
    pub status_checking_files: &'static str,
    pub status_installing_tools: &'static str,
    pub status_extracting: &'static str,
    pub status_merging: &'static str,
    pub status_downloading: &'static str,
    pub status_paused: &'static str,
    pub status_completed: &'static str,
    pub status_failed: &'static str,
    pub status_canceled: &'static str,
    pub empty_title: &'static str,
    pub empty_subtitle_mac: &'static str,
    pub empty_subtitle_win: &'static str,
    pub modal_new_title: &'static str,
    pub label_url: &'static str,
    pub placeholder_url: &'static str,
    pub label_headers: &'static str,
    pub placeholder_headers: &'static str,
    pub label_save_dir: &'static str,
    pub label_filename: &'static str,
    pub placeholder_filename: &'static str,
    pub label_threads: &'static str,
    pub modal_settings_title: &'static str,
    pub label_max_concurrent: &'static str,
    pub label_speed_limit: &'static str,
    pub label_speed_limit_hint: &'static str,
    pub label_proxy: &'static str,
    pub placeholder_proxy: &'static str,
    pub label_language: &'static str,
    pub label_theme: &'static str,
    pub label_close_action: &'static str,
    pub close_minimize: &'static str,
    pub close_quit: &'static str,
    pub confirm_quit_title: &'static str,
    pub confirm_quit_message: &'static str,
    pub btn_quit_confirm: &'static str,
    pub theme_system: &'static str,
    pub theme_auto_short: &'static str,
    pub theme_light: &'static str,
    pub theme_dark: &'static str,
    pub tray_show: &'static str,
    pub tray_quit: &'static str,
    pub tray_idle: &'static str,
    pub menu_update_url: &'static str,
    pub menu_view_error: &'static str,
    pub menu_delete_record: &'static str,
    pub menu_delete_with_file: &'static str,
    pub confirm_delete_file_title: &'static str,
    pub confirm_delete_file_msg: &'static str,
    pub modal_update_url_title: &'static str,
    pub modal_update_url_prompt: &'static str,
    pub unit_threads: &'static str,
    pub unit_peers: &'static str,
    pub msg_searching_peers: &'static str,
    pub unit_eta_prefix: &'static str,
    pub unit_unknown_size: &'static str,
    pub msg_invalid_url: &'static str,
    pub msg_done_notify: &'static str,
    pub btn_about: &'static str,
    pub btn_about_updates: &'static str,
    pub modal_about_title: &'static str,
    pub about_tagline: &'static str,
    pub about_desc: &'static str,
    pub about_author_label: &'static str,
    pub about_license_label: &'static str,
    pub btn_github: &'static str,
    pub btn_check_updates: &'static str,
    pub label_browser_ext: &'static str,
    pub browser_ext_enable: &'static str,
    pub browser_ext_port_label: &'static str,
    pub btn_install_ext: &'static str,
    pub modal_ext_title: &'static str,
    pub ext_badge_offline_ready: &'static str,
    pub ext_badge_online_fallback: &'static str,
    pub ext_guide_steps: &'static str,
    pub btn_export_open_ext: &'static str,
    pub btn_copy_ext_path: &'static str,
    pub btn_copied_path: &'static str,
    pub btn_download_ext_online: &'static str,
    pub btn_open_ext_page: &'static str,
    pub btn_open_releases: &'static str,
    pub ext_exported_msg: &'static str,
    pub ext_opened_browser_msg: &'static str,
    pub ext_copied_fallback_msg: &'static str,
    pub ext_download_queued_msg: &'static str,
    pub ext_download_failed_msg: &'static str,
    pub label_hf_token: &'static str,
    pub placeholder_hf_token: &'static str,
    pub label_hf_anon_cap: &'static str,
    pub label_media_tools: &'static str,
    pub media_tools_ready: &'static str,
    pub media_tools_missing: &'static str,
    pub btn_install_media_tools: &'static str,
    pub btn_update_media_tools: &'static str,
    pub media_prefer_system: &'static str,
    pub media_ask_quality: &'static str,
    pub menu_open_in_browser: &'static str,
    pub msg_extracting_media: &'static str,
    pub msg_merging_media: &'static str,
    pub add_parse_web_video: &'static str,
}

pub const ZH_CN: Strings = Strings {
    app_name: "BoltDL",
    nav_all: "全部任务",
    nav_active: "下载中",
    nav_completed: "已完成",
    btn_new_download: "新建下载",
    btn_pause_all: "全部暂停",
    btn_resume_all: "全部继续",
    btn_clear_done: "清空已完成",
    btn_settings: "设置",
    btn_pause: "暂停",
    btn_resume: "继续",
    btn_retry: "重试",
    btn_cancel: "取消",
    btn_delete: "删除",
    btn_open: "打开",
    btn_reveal: "位置",
    btn_copy_url: "复制链接",
    btn_start: "开始下载",
    btn_close: "取消",
    btn_save: "保存",
    btn_browse: "选择...",
    btn_open_torrent: "选择种子...",
    status_queued: "等待中",
    status_probing: "解析中",
    status_resolving_meta: "获取元数据",
    status_checking_files: "校验文件",
    status_installing_tools: "安装组件中",
    status_extracting: "解析地址中",
    status_merging: "合并音视频",
    status_downloading: "下载中",
    status_paused: "已暂停",
    status_completed: "已完成",
    status_failed: "失败",
    status_canceled: "已取消",
    empty_title: "暂无下载任务",
    empty_subtitle_mac: "按 ⌘V 粘贴直链、磁力链、迅雷链或 curl，也可拖入链接或 .torrent",
    empty_subtitle_win: "按 Ctrl+V 粘贴直链、磁力链、迅雷链或 curl，也可拖入 .torrent 文件",
    modal_new_title: "新建下载",
    label_url: "下载链接（支持直链 / 磁力链 / 迅雷链 / .torrent / curl，多行批量）",
    placeholder_url: "https://... 或 magnet:?xt=... 或 thunder://...",
    label_headers: "自定义请求头 / Cookie（可选，每行一个 Key: Value）",
    placeholder_headers: "Referer: https://example.com  或  Cookie: session=...",
    label_save_dir: "保存目录",
    label_filename: "自定义文件名（可选）",
    placeholder_filename: "留空则自动识别",
    label_threads: "并发分片数",
    modal_settings_title: "偏好设置",
    label_max_concurrent: "最大同时下载任务数",
    label_speed_limit: "全局限速 (KB/s，0 为不限速)",
    label_speed_limit_hint: "0 = 不限速",
    label_proxy: "自定义代理（留空自动跟随系统代理）",
    placeholder_proxy: "http://127.0.0.1:7890 或 socks5://...",
    label_language: "界面语言",
    label_theme: "外观主题",
    label_close_action: "关闭主窗口时",
    close_minimize: "隐藏到菜单栏 / 托盘",
    close_quit: "直接退出",
    confirm_quit_title: "确认退出 BoltDL？",
    confirm_quit_message: "当前仍有正在进行的下载任务，退出会安全刷盘并保存分片进度。",
    btn_quit_confirm: "确认退出",
    theme_system: "跟随系统",
    theme_auto_short: "自动",
    theme_light: "浅色",
    theme_dark: "深色",
    tray_show: "显示主窗口",
    tray_quit: "退出 BoltDL",
    tray_idle: "空闲",
    menu_update_url: "刷新下载链接（保留进度续传）...",
    menu_view_error: "查看完整错误信息",
    menu_delete_record: "从列表移除",
    menu_delete_with_file: "彻底删除（含本地文件）",
    confirm_delete_file_title: "确认彻底删除本地文件？",
    confirm_delete_file_msg: "此操作将移除任务并永久删除已下载的本地文件，不可恢复。",
    modal_update_url_title: "刷新下载链接",
    modal_update_url_prompt: "粘贴新的有效直链或 curl 命令（保留当前已下载分片继续传输）：",
    unit_threads: "线程",
    unit_peers: "节点",
    msg_searching_peers: "搜索节点中...",
    unit_eta_prefix: "剩余",
    unit_unknown_size: "未知大小",
    msg_invalid_url: "请输入有效的 http(s)://、magnet:?、thunder:// 链接或 .torrent 文件",
    msg_done_notify: "下载完成",
    btn_about: "关于",
    btn_about_updates: "关于与更新",
    modal_about_title: "关于 BoltDL",
    about_tagline: "纯 Rust 打造的原生极速下载器",
    about_desc: "零 Electron、极低内存占用，支持 HTTP/HTTPS 多线程分片续传与 BitTorrent / 磁力链下载，专注 macOS 与 Windows 原生体验。",
    about_author_label: "作者",
    about_license_label: "开源协议",
    btn_github: "前往 GitHub",
    btn_check_updates: "检查更新",
    label_browser_ext: "浏览器扩展接管（本地接口）",
    browser_ext_enable: "启用扩展接管",
    browser_ext_port_label: "监听端口",
    btn_install_ext: "安装扩展...",
    modal_ext_title: "安装 BoltDL 浏览器扩展",
    ext_badge_offline_ready: "✓ 已内置离线扩展（支持 Chrome / Edge / Brave / Arc）",
    ext_badge_online_fallback: "当前版本未内置扩展，可在线下载安装",
    ext_guide_steps: "① 点「打开浏览器扩展页」，开启右上角「开发者模式」\n\n② 点「打开扩展文件夹」或「复制路径」\n\n③ 拖入文件夹（或点「加载已解压的扩展程序」粘贴路径）即可",
    btn_export_open_ext: "打开扩展文件夹",
    btn_copy_ext_path: "复制路径",
    btn_copied_path: "✓ 已复制",
    btn_download_ext_online: "下载扩展包",
    btn_open_ext_page: "打开浏览器扩展页",
    btn_open_releases: "发布页下载",
    ext_exported_msg: "扩展路径：",
    ext_opened_browser_msg: "已打开扩展页，开启「开发者模式」后拖入文件夹即可。",
    ext_copied_fallback_msg: "已复制 chrome://extensions，请粘贴到浏览器地址栏打开。",
    ext_download_queued_msg: "已加入 BoltDL 下载列表（若网络受限，可点右侧前往 Release 手动下载）",
    ext_download_failed_msg: "启动在线下载失败，请检查网络或前往 Release 页面手动下载。",
    label_hf_token: "HuggingFace Access Token（可选）",
    placeholder_hf_token: "hf_xxxxxxxx（留空则匿名自动限并发）",
    label_hf_anon_cap: "HuggingFace 无令牌线程上限（0 = 不限）",
    label_media_tools: "视频与流媒体组件（yt-dlp / ffmpeg / deno）",
    media_tools_ready: "✓ 已就绪",
    media_tools_missing: "未安装（下载视频/m3u8 时按需自动安装）",
    btn_install_media_tools: "安装组件",
    btn_update_media_tools: "更新组件",
    media_prefer_system: "优先复用系统 PATH 已有组件",
    media_ask_quality: "下载视频前选择清晰度",
    menu_open_in_browser: "在浏览器打开（用插件带登录态下载）",
    msg_extracting_media: "正在解析网页与视频地址…",
    msg_merging_media: "正在合并音视频轨道…",
    add_parse_web_video: "解析网页视频",
};

pub const EN_US: Strings = Strings {
    app_name: "BoltDL",
    nav_all: "All Tasks",
    nav_active: "Active",
    nav_completed: "Completed",
    btn_new_download: "New Download",
    btn_pause_all: "Pause All",
    btn_resume_all: "Resume All",
    btn_clear_done: "Clear Done",
    btn_settings: "Settings",
    btn_pause: "Pause",
    btn_resume: "Resume",
    btn_retry: "Retry",
    btn_cancel: "Cancel",
    btn_delete: "Delete",
    btn_open: "Open",
    btn_reveal: "Reveal",
    btn_copy_url: "Copy URL",
    btn_start: "Start Download",
    btn_close: "Cancel",
    btn_save: "Save",
    btn_browse: "Browse...",
    btn_open_torrent: "Open .torrent...",
    status_queued: "Queued",
    status_probing: "Probing",
    status_resolving_meta: "Metadata",
    status_checking_files: "Checking",
    status_installing_tools: "Installing tools",
    status_extracting: "Extracting",
    status_merging: "Merging",
    status_downloading: "Downloading",
    status_paused: "Paused",
    status_completed: "Completed",
    status_failed: "Failed",
    status_canceled: "Canceled",
    empty_title: "No Downloads Yet",
    empty_subtitle_mac: "Press ⌘V for HTTP, magnet, thunder:// or curl, or drop .torrent files",
    empty_subtitle_win: "Press Ctrl+V for HTTP, magnet, thunder:// or curl, or drop .torrent files",
    modal_new_title: "New Download",
    label_url: "Download URL (HTTP / magnet / thunder:// / .torrent / curl, batch lines)",
    placeholder_url: "https://... or magnet:?xt=... or thunder://...",
    label_headers: "Custom Headers / Cookie (optional, one Key: Value per line)",
    placeholder_headers: "Referer: https://example.com  or  Cookie: session=...",
    label_save_dir: "Save to",
    label_filename: "Custom filename (optional)",
    placeholder_filename: "Auto-detect if blank",
    label_threads: "Segments",
    modal_settings_title: "Preferences",
    label_max_concurrent: "Max concurrent downloads",
    label_speed_limit: "Global speed limit (KB/s, 0 = unlimited)",
    label_speed_limit_hint: "0 = Unlimited",
    label_proxy: "Custom proxy (blank = system proxy)",
    placeholder_proxy: "http://127.0.0.1:7890 or socks5://...",
    label_language: "Language",
    label_theme: "Appearance",
    label_close_action: "On Window Close",
    close_minimize: "Hide to Menu Bar / Tray",
    close_quit: "Quit directly",
    confirm_quit_title: "Quit BoltDL?",
    confirm_quit_message: "Downloads are in progress. Quitting will flush buffers and save segment progress.",
    btn_quit_confirm: "Quit",
    theme_system: "System",
    theme_auto_short: "Auto",
    theme_light: "Light",
    theme_dark: "Dark",
    tray_show: "Show Window",
    tray_quit: "Quit BoltDL",
    tray_idle: "Idle",
    menu_update_url: "Refresh Download URL (Keep Progress)...",
    menu_view_error: "View Full Error Details",
    menu_delete_record: "Remove from List",
    menu_delete_with_file: "Delete Task & Local File",
    confirm_delete_file_title: "Delete Local File Permanently?",
    confirm_delete_file_msg: "This will remove the task and permanently delete the downloaded file from disk.",
    modal_update_url_title: "Refresh Download URL",
    modal_update_url_prompt: "Paste the new signed URL or curl command (existing segments will be preserved):",
    unit_threads: "threads",
    unit_peers: "peers",
    msg_searching_peers: "Searching peers...",
    unit_eta_prefix: "ETA",
    unit_unknown_size: "Unknown size",
    msg_invalid_url: "Please enter a valid http(s)://, magnet:?, thunder:// link or .torrent file",
    msg_done_notify: "Download Complete",
    btn_about: "About",
    btn_about_updates: "About & Updates",
    modal_about_title: "About BoltDL",
    about_tagline: "Ultra-fast, pure-Rust native download manager",
    about_desc: "Zero Electron and tiny memory footprint. Supports multi-segment HTTP/HTTPS resume and BitTorrent / Magnet downloads natively on macOS & Windows.",
    about_author_label: "Author",
    about_license_label: "License",
    btn_github: "GitHub",
    btn_check_updates: "Check Updates",
    label_browser_ext: "Browser Extension (Local Bridge)",
    browser_ext_enable: "Enable extension",
    browser_ext_port_label: "Port",
    btn_install_ext: "Install Extension...",
    modal_ext_title: "Install BoltDL Browser Extension",
    ext_badge_offline_ready: "✓ Offline extension ready (Chrome / Edge / Brave / Arc)",
    ext_badge_online_fallback: "Extension not bundled — download online to install",
    ext_guide_steps: "1. Click \"Extensions Page\" and turn on Developer Mode\n\n2. Click \"Open Folder\" or \"Copy Path\"\n\n3. Drag the folder onto the page (or Load Unpacked with the path)",
    btn_export_open_ext: "Open Folder",
    btn_copy_ext_path: "Copy Path",
    btn_copied_path: "✓ Copied",
    btn_download_ext_online: "Download Extension",
    btn_open_ext_page: "Extensions Page",
    btn_open_releases: "Release Page",
    ext_exported_msg: "Extension path:",
    ext_opened_browser_msg: "Extensions page opened — turn on Developer Mode and drop the folder.",
    ext_copied_fallback_msg: "Copied chrome://extensions — paste it into your browser address bar.",
    ext_download_queued_msg: "Added to BoltDL downloads (if GitHub is unreachable, open Releases manually).",
    ext_download_failed_msg: "Could not start online download. Check your network or open Releases manually.",
    label_hf_token: "HuggingFace Access Token (optional)",
    placeholder_hf_token: "hf_xxxxxxxx (blank = auto-capped anonymous connections)",
    label_hf_anon_cap: "HuggingFace anonymous connection cap (0 = unlimited)",
    label_media_tools: "Video & Stream Tools (yt-dlp / ffmpeg / deno)",
    media_tools_ready: "✓ Ready",
    media_tools_missing: "Not installed (auto-installed on demand)",
    btn_install_media_tools: "Install Tools",
    btn_update_media_tools: "Update Tools",
    media_prefer_system: "Prefer system PATH binaries",
    media_ask_quality: "Ask video quality before download",
    menu_open_in_browser: "Open in Browser (Download via Extension)",
    msg_extracting_media: "Extracting video info & stream URLs...",
    msg_merging_media: "Merging video & audio...",
    add_parse_web_video: "Parse web video",
};

pub fn tr(lang: Language) -> &'static Strings {
    match lang {
        Language::ZhCn => &ZH_CN,
        Language::EnUs => &EN_US,
    }
}

pub fn theme_button_label(theme: ThemeMode, is_effective_dark: bool, lang: Language) -> String {
    let s = tr(lang);
    let icon = if is_effective_dark { "☾" } else { "☀" };
    let text = match theme {
        ThemeMode::System => s.theme_auto_short,
        ThemeMode::Light => s.theme_light,
        ThemeMode::Dark => s.theme_dark,
    };
    format!("{icon} {text}")
}

pub fn format_bytes(bytes: u64) -> String {
    crate::storage::format_bytes_raw(bytes)
}

pub fn format_speed(bps: u64) -> String {
    if bps == 0 {
        return "0 B/s".to_string();
    }
    format!("{}/s", format_bytes(bps))
}

pub fn format_eta(secs: Option<u64>, lang: Language) -> String {
    let Some(s) = secs else {
        return "--".to_string();
    };
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    match lang {
        Language::ZhCn => {
            if h > 0 {
                format!("{h}时{m}分")
            } else if m > 0 {
                format!("{m}分{sec:02}秒")
            } else {
                format!("{sec}秒")
            }
        }
        Language::EnUs => {
            if h > 0 {
                format!("{h}h {m:02}m")
            } else if m > 0 {
                format!("{m}m {sec:02}s")
            } else {
                format!("{sec}s")
            }
        }
    }
}
