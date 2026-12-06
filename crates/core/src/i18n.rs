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
    pub status_queued: &'static str,
    pub status_probing: &'static str,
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
    pub unit_threads: &'static str,
    pub unit_eta_prefix: &'static str,
    pub unit_unknown_size: &'static str,
    pub msg_invalid_url: &'static str,
    pub msg_done_notify: &'static str,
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
    status_queued: "等待中",
    status_probing: "解析中",
    status_downloading: "下载中",
    status_paused: "已暂停",
    status_completed: "已完成",
    status_failed: "失败",
    status_canceled: "已取消",
    empty_title: "暂无下载任务",
    empty_subtitle_mac: "按 ⌘V 直接粘贴链接，或点击左上角「新建下载」",
    empty_subtitle_win: "按 Ctrl+V 直接粘贴链接，或点击上方「新建下载」",
    modal_new_title: "新建下载",
    label_url: "下载链接（支持多行批量粘贴）",
    placeholder_url: "https://example.com/file.zip",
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
    close_minimize: "最小化到任务栏",
    close_quit: "直接退出",
    confirm_quit_title: "确认退出 BoltDL？",
    confirm_quit_message: "当前仍有正在进行的下载任务，退出会暂停任务并保存进度。",
    btn_quit_confirm: "确认退出",
    theme_system: "跟随系统",
    theme_auto_short: "自动",
    theme_light: "浅色",
    theme_dark: "深色",
    tray_show: "显示主窗口",
    tray_quit: "退出 BoltDL",
    unit_threads: "线程",
    unit_eta_prefix: "剩余",
    unit_unknown_size: "未知大小",
    msg_invalid_url: "请输入有效的 http:// 或 https:// 链接",
    msg_done_notify: "下载完成",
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
    status_queued: "Queued",
    status_probing: "Probing",
    status_downloading: "Downloading",
    status_paused: "Paused",
    status_completed: "Completed",
    status_failed: "Failed",
    status_canceled: "Canceled",
    empty_title: "No Downloads Yet",
    empty_subtitle_mac: "Press ⌘V to paste a link, or click New Download",
    empty_subtitle_win: "Press Ctrl+V to paste a link, or click New Download",
    modal_new_title: "New Download",
    label_url: "Download URL (one per line for batch)",
    placeholder_url: "https://example.com/file.zip",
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
    close_minimize: "Minimize to taskbar",
    close_quit: "Quit directly",
    confirm_quit_title: "Quit BoltDL?",
    confirm_quit_message: "Downloads are currently in progress. Quitting will pause tasks and save progress.",
    btn_quit_confirm: "Quit",
    theme_system: "System",
    theme_auto_short: "Auto",
    theme_light: "Light",
    theme_dark: "Dark",
    tray_show: "Show Window",
    tray_quit: "Quit BoltDL",
    unit_threads: "threads",
    unit_eta_prefix: "ETA",
    unit_unknown_size: "Unknown size",
    msg_invalid_url: "Please enter a valid http:// or https:// URL",
    msg_done_notify: "Download Complete",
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
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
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
