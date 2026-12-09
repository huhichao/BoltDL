pub mod bridge;
pub mod engine;
pub mod i18n;
pub mod media;
pub mod model;
pub mod probe;
pub mod scheduler;
pub mod storage;
pub mod store;
pub mod tools;
pub mod torrent;

pub use bridge::{BridgeHandle, BridgeHooks, BRIDGE_PORT_SCAN_COUNT};
pub use engine::{CloseDecision, DownloadManager};
pub use i18n::{
    format_bytes, format_eta, format_speed, theme_button_label, tr, Language, Strings,
};
pub use media::{build_format_selector, MediaProbeResult, QualityPreset};
pub use model::{
    AppConfig, BtPhase, CoreError, CoreResult, DownloadRequest, DownloadTask, EngineEvent,
    EngineSnapshot, EphemeralCookie, MediaMode, MediaPhase, SegmentProgress, TaskId, TaskKind,
    TaskStatus, ThemeMode, DEFAULT_BROWSER_BRIDGE_PORT,
};
pub use probe::{
    decode_special_link, extract_clipboard_download_text, is_huggingface_host,
    is_local_torrent_file, is_media_stream_url, parse_curl_command,
    parse_download_inputs, parse_header_lines, resolve_download_input, should_use_media_engine,
    upsert_header, ResolvedInput,
};
pub use storage::{compute_sha256, default_data_dir, default_downloads_dir};
pub use tools::{
    MediaToolsInstallState, MediaToolsStatus, ResolvedTool, ToolInstallProgress, ToolSource,
};
