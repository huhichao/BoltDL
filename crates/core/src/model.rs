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
            } | Self::DiskFull { .. }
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
pub struct DownloadTask {
    pub id: TaskId,
    #[serde(default)]
    pub kind: TaskKind,
    pub url: String,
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

    pub fn progress_ratio(&self) -> f64 {
        match self.total_size {
            Some(total) if total > 0 => {
                (self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0)
            }
            _ => {
                if matches!(self.status, TaskStatus::Completed) {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }

    pub fn extension_badge(&self) -> String {
        if self.is_torrent() {
            return "BT".to_string();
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
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    pub url: String,
    pub save_dir: Option<PathBuf>,
    pub filename: Option<String>,
    pub connections: Option<usize>,
    pub headers: Vec<(String, String)>,
}

impl DownloadRequest {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            save_dir: None,
            filename: None,
            connections: None,
            headers: Vec::new(),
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
