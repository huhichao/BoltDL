pub mod engine;
pub mod i18n;
pub mod memory;
pub mod model;
pub mod probe;
pub mod scheduler;
pub mod storage;
pub mod store;

pub use engine::DownloadManager;
pub use i18n::{
    format_bytes, format_eta, format_speed, theme_button_label, tr, Language, Strings,
};
pub use memory::reclaim_process_memory;
pub use model::{
    AppConfig, CoreError, CoreResult, DownloadRequest, DownloadTask, EngineEvent, EngineSnapshot,
    SegmentProgress, TaskId, TaskStatus, ThemeMode,
};
pub use storage::{compute_sha256, default_data_dir, default_downloads_dir};
