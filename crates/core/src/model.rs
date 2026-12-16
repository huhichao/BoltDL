use crate::i18n::Language;
use crate::storage::{default_downloads_dir, format_bytes_raw};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub type TaskId = u64;

#[derive(Debug)]
pub enum CoreError {
    InvalidUrl(String),
    Io(std::io::Error),
    Http(reqwest::Error),
    HttpStatus {
        status: u16,
        url: String,
        retry_after_secs: Option<u64>,
    },
    HtmlResponse {
        url: String,
        content_type: String,
    },
    DiskFull {
        available: u64,
        required: u64,
    },
    Protocol(String),
    NotFound(TaskId),
    State(String),
}

impl CoreError {
    /// Fatal client errors where blind multi-retry only wastes time (except 408/429).
    pub fn is_fatal_http(&self) -> bool {
        matches!(
            self,
            Self::HttpStatus {
                status: 400 | 401 | 403 | 404 | 405 | 407 | 410 | 451,
                ..
            } | Self::HtmlResponse { .. }
                | Self::DiskFull { .. }
                | Self::InvalidUrl(_)
        )
    }

    /// Server rate-limiting or temporary overload where concurrency should step down.
    pub fn is_rate_limited(&self) -> bool {
        matches!(
            self,
            Self::HttpStatus {
                status: 429 | 503,
                ..
            }
        )
    }

    pub fn retry_after_secs(&self) -> Option<u64> {
        match self {
            Self::HttpStatus {
                retry_after_secs, ..
            } => *retry_after_secs,
            _ => None,
        }
    }

    pub fn display_localized(&self, lang: Language) -> String {
        if matches!(lang, Language::EnUs) {
            return self.to_string();
        }
        match self {
            Self::InvalidUrl(msg) => format!("链接无效：{msg}"),
            Self::Io(err) => format!("磁盘读写失败：{err}"),
            Self::Http(err) => {
                if err.is_timeout() {
                    "网络连接超时，请检查网络或代理设置后重试".to_string()
                } else if err.is_connect() {
                    "无法连接到服务器，请检查网络或代理设置".to_string()
                } else {
                    format!("网络请求失败：{err}")
                }
            }
            Self::HttpStatus { status, url, .. } => match *status {
                401 | 403 => format!("服务器拒绝访问（HTTP {status}），可能需要登录态或链接已失效"),
                404 => "文件不存在或链接已失效（HTTP 404）".to_string(),
                429 => "请求过于频繁被限流（HTTP 429），请稍后重试".to_string(),
                _ => format!("服务器返回错误 HTTP {status}（{url}）"),
            },
            Self::HtmlResponse { content_type, .. } => format!(
                "服务器返回了网页（{content_type}）而非文件（可能是防盗链、需要登录或链接已过期）"
            ),
            Self::DiskFull {
                available,
                required,
            } => format!(
                "磁盘空间不足：需要 {}，当前仅剩 {}",
                format_bytes_raw(*required),
                format_bytes_raw(*available)
            ),
            Self::Protocol(msg) => {
                if msg.chars().any(|c| !c.is_ascii()) {
                    msg.clone()
                } else {
                    format!("协议错误：{msg}")
                }
            }
            Self::NotFound(id) => format!("任务 #{id} 不存在"),
            Self::State(msg) => format!("状态异常：{msg}"),
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl(msg) => write!(f, "Invalid URL: {msg}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Http(err) => write!(f, "HTTP error: {err}"),
            Self::HttpStatus { status, url, .. } => {
                write!(f, "HTTP {status} ({url})")
            }
            Self::HtmlResponse { content_type, .. } => {
                write!(
                    f,
                    "Server returned a webpage ({content_type}) instead of a file (likely hotlink protection, login required, or expired link)"
                )
            }
            Self::DiskFull {
                available,
                required,
            } => write!(
                f,
                "Insufficient disk space: need {}, available {}",
                format_bytes_raw(*required),
                format_bytes_raw(*available)
            ),
            Self::Protocol(msg) => write!(f, "Protocol error: {msg}"),
            Self::NotFound(id) => write!(f, "Task #{id} not found"),
            Self::State(msg) => write!(f, "State error: {msg}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<reqwest::Error> for CoreError {
    fn from(err: reqwest::Error) -> Self {
        Self::Http(err)
    }
}

pub type CoreResult<T> = Result<T, CoreError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "message", rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    Probing,
    Downloading,
    Paused,
    Completed,
    Failed(String),
    Canceled,
}

impl TaskStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Queued | Self::Probing | Self::Downloading)
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Canceled)
    }
}

/// Half-open byte range `[start, end)` with disk-flushed offset `downloaded` relative to `start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentProgress {
    pub id: usize,
    pub start: u64,
    pub end: u64,
    pub downloaded: u64,
    pub active: bool,
}

impl SegmentProgress {
    pub fn len(&self) -> u64 {
        self.end.saturating_sub(self.start)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_done(&self) -> bool {
        self.start.saturating_add(self.downloaded) >= self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[default]
    Http,
    Torrent,
    Media,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaMode {
    #[default]
    Auto,
    ForceHttp,
    ForceMedia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaPhase {
    #[default]
    None,
    InstallingTools,
    Probing,
    Downloading,
    Merging,
}

/// Ephemeral cookie item passed transiently from the browser extension for a single media task.
/// Strictly in-memory: never serialized to `state.json` or persisted to disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EphemeralCookie {
    pub domain: String,
    #[serde(default)]
    pub host_only: bool,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    #[serde(default, deserialize_with = "deserialize_opt_u64_lenient")]
    pub expiration_date: Option<u64>,
    pub name: String,
    pub value: String,
}

fn deserialize_opt_u64_lenient<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match val {
        Some(serde_json::Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f > 0.0).map(|f| f as u64)),
        _ => None,
    })
}

fn default_cookie_path() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BtPhase {
    #[default]
    None,
    ResolvingMetadata,
    CheckingFiles,
    Downloading,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentSelection {
    pub indices: Vec<usize>,
    /// Relative paths absent before the download. Never remove a shared directory recursively.
    pub owned: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: TaskId,
    #[serde(default)]
    pub kind: TaskKind,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_url: Option<String>,
    pub final_url: Option<String>,
    pub filename: String,
    #[serde(default)]
    pub custom_filename: bool,
    #[serde(default)]
    pub is_directory: bool,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub save_dir: PathBuf,
    pub final_path: PathBuf,
    pub part_path: PathBuf,
    pub total_size: Option<u64>,
    pub downloaded_bytes: u64,
    pub supports_range: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torrent_files: Option<TorrentSelection>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub connections: usize,
    pub active_workers: usize,
    #[serde(skip)]
    pub peers_connected: usize,
    #[serde(skip)]
    pub peers_seen: usize,
    #[serde(skip)]
    pub bt_phase: BtPhase,
    #[serde(skip)]
    pub media_phase: MediaPhase,
    #[serde(default)]
    pub media_format: Option<String>,
    #[serde(default)]
    pub allow_html: bool,
    #[serde(skip)]
    pub media_progress_pct: Option<f64>,
    #[serde(skip)]
    pub status_detail: Option<String>,
    pub status: TaskStatus,
    pub segments: Vec<SegmentProgress>,
    #[serde(skip)]
    pub speed_bps: u64,
    #[serde(skip)]
    pub eta_secs: Option<u64>,
    pub created_at: u64,
    pub completed_at: Option<u64>,
    pub sha256: Option<String>,
}

impl DownloadTask {
    pub fn is_torrent(&self) -> bool {
        matches!(self.kind, TaskKind::Torrent)
    }

    pub fn is_media(&self) -> bool {
        matches!(self.kind, TaskKind::Media)
    }

    pub fn progress_ratio(&self) -> f64 {
        if matches!(self.status, TaskStatus::Completed) {
            return 1.0;
        }
        if let Some(pct) = self.media_progress_pct {
            return (pct / 100.0).clamp(0.0, 1.0);
        }
        match self.total_size {
            Some(total) if total > 0 => {
                (self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    /// Returns `true` when the task is actively working (probing, installing, extracting,
    /// or downloading an unknown-size stream) and does not yet have a measurable non-zero ratio.
    pub fn is_indeterminate_progress(&self) -> bool {
        if matches!(self.status, TaskStatus::Probing) {
            return self.progress_ratio() <= 0.0;
        }
        if matches!(self.status, TaskStatus::Downloading) {
            if self.is_media() && matches!(self.media_phase, MediaPhase::Merging) {
                return true;
            }
            let has_pct = self.media_progress_pct.is_some_and(|p| p > 0.0);
            let has_size = self.total_size.is_some_and(|t| t > 0);
            return !has_pct && !has_size;
        }
        false
    }

    pub fn extension_badge(&self) -> String {
        if self.is_torrent() {
            return "BT".to_string();
        }
        if self.is_media() {
            let lower = self.url.to_ascii_lowercase();
            if lower.contains(".m3u8") {
                return "HLS".to_string();
            }
            if lower.contains(".mpd") {
                return "DASH".to_string();
            }
            return "VIDEO".to_string();
        }
        self.filename
            .rsplit('.')
            .next()
            .filter(|ext| !ext.is_empty() && ext.len() <= 5 && *ext != self.filename)
            .map(|ext| ext.to_ascii_uppercase())
            .unwrap_or_else(|| "FILE".to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    /// Switches to the opposite explicit theme based on the current effective appearance,
    /// so every click on a quick light/dark toggle gives immediate visual feedback.
    pub fn toggle_from_effective_dark(is_effective_dark: bool) -> Self {
        if is_effective_dark {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub default_dir: PathBuf,
    pub default_connections: usize,
    pub max_concurrent_tasks: usize,
    /// Global speed limit in bytes/sec (0 = unlimited).
    pub speed_limit_bps: u64,
    pub proxy_url: Option<String>,
    pub language: Language,
    #[serde(default)]
    pub theme: ThemeMode,
    pub minimize_to_tray: bool,
    /// Minimum remaining bytes required to split an active segment in half.
    #[serde(default = "default_min_split_bytes")]
    pub min_split_bytes: u64,
    /// Enable the local 127.0.0.1 HTTP bridge for the BoltDL browser extension.
    #[serde(default = "default_browser_bridge_enabled")]
    pub browser_bridge_enabled: bool,
    /// Preferred loopback port for the browser extension bridge (auto-scans +0..+4 on conflict).
    #[serde(default = "default_browser_bridge_port")]
    pub browser_bridge_port: u16,
    /// Optional API token for strict local bridge authentication (None = zero-config extension Origin check).
    #[serde(default)]
    pub browser_bridge_token: Option<String>,
    /// Whether the user has opened the browser extension install guide at least once.
    #[serde(default)]
    pub ext_guide_seen: bool,
    /// Optional HuggingFace Access Token (`hf_...`) for higher rate limits & gated repos.
    #[serde(default)]
    pub hf_token: Option<String>,
    /// Max parallel connections for anonymous HuggingFace downloads (0 = unlimited).
    #[serde(default = "default_hf_anon_max_connections")]
    pub hf_anon_max_connections: usize,
    /// Prefer system PATH `yt-dlp` / `ffmpeg` / `deno` before downloading managed copies.
    #[serde(default = "default_prefer_system_media_tools")]
    pub prefer_system_media_tools: bool,
    /// Ask for video quality before downloading video-site links (when false, downloads best).
    #[serde(default = "default_ask_video_quality")]
    pub ask_video_quality: bool,
    /// Optional GitHub mirror prefix for on-demand media tools (e.g. `https://ghproxy.net/`).
    #[serde(default)]
    pub media_tools_mirror_url: Option<String>,
    /// Last unix timestamp (secs) when yt-dlp auto-update was checked.
    #[serde(default)]
    pub media_tools_last_check: u64,
}

fn default_min_split_bytes() -> u64 {
    1024 * 1024 // 1 MiB
}

fn default_browser_bridge_enabled() -> bool {
    true
}

pub const DEFAULT_BROWSER_BRIDGE_PORT: u16 = 16789;

fn default_browser_bridge_port() -> u16 {
    DEFAULT_BROWSER_BRIDGE_PORT
}

fn default_hf_anon_max_connections() -> usize {
    4
}

fn default_prefer_system_media_tools() -> bool {
    true
}

fn default_ask_video_quality() -> bool {
    true
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_dir: default_downloads_dir(),
            default_connections: 16,
            max_concurrent_tasks: 3,
            speed_limit_bps: 0,
            proxy_url: None,
            language: Language::detect_system(),
            theme: ThemeMode::System,
            minimize_to_tray: true,
            min_split_bytes: default_min_split_bytes(),
            browser_bridge_enabled: default_browser_bridge_enabled(),
            browser_bridge_port: default_browser_bridge_port(),
            browser_bridge_token: None,
            ext_guide_seen: false,
            hf_token: None,
            hf_anon_max_connections: default_hf_anon_max_connections(),
            prefer_system_media_tools: default_prefer_system_media_tools(),
            ask_video_quality: default_ask_video_quality(),
            media_tools_mirror_url: None,
            media_tools_last_check: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DownloadRequest {
    pub url: String,
    pub audio_url: Option<String>,
    pub save_dir: Option<PathBuf>,
    pub filename: Option<String>,
    pub connections: Option<usize>,
    pub headers: Vec<(String, String)>,
    pub media_mode: MediaMode,
    pub format_selector: Option<String>,
    pub allow_html: bool,
    pub ephemeral_cookies: Vec<EphemeralCookie>,
    pub cookies_file: Option<PathBuf>,
    pub info_json_path: Option<PathBuf>,
}

impl DownloadRequest {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            audio_url: None,
            save_dir: None,
            filename: None,
            connections: None,
            headers: Vec::new(),
            media_mode: MediaMode::Auto,
            format_selector: None,
            allow_html: false,
            ephemeral_cookies: Vec::new(),
            cookies_file: None,
            info_json_path: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EngineSnapshot {
    pub tasks: Vec<DownloadTask>,
    pub total_speed_bps: u64,
    pub active_count: usize,
    pub completed_count: usize,
    pub config: AppConfig,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    SnapshotUpdated,
    TaskCompleted { id: TaskId, filename: String },
    TaskFailed { id: TaskId, error: String },
    ConfigUpdated,
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_mode_toggle_and_backward_compat_deser() {
        assert_eq!(ThemeMode::toggle_from_effective_dark(false), ThemeMode::Dark);
        assert_eq!(ThemeMode::toggle_from_effective_dark(true), ThemeMode::Light);

        // Older state.json without `theme` should default cleanly to ThemeMode::System.
        let legacy_json = r#"{
            "default_dir": "/tmp",
            "default_connections": 16,
            "max_concurrent_tasks": 3,
            "speed_limit_bps": 0,
            "proxy_url": null,
            "language": "zh-cn",
            "minimize_to_tray": true
        }"#;
        let cfg: AppConfig = serde_json::from_str(legacy_json).expect("deserialize legacy config");
        assert_eq!(cfg.theme, ThemeMode::System);
    }
}
