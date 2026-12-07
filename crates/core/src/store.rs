use crate::model::{AppConfig, CoreResult, DownloadTask, SegmentProgress, TaskId, TaskStatus};
use crate::storage::meta_path_for;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub next_id: TaskId,
    pub config: AppConfig,
    pub tasks: Vec<DownloadTask>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            next_id: 1,
            config: AppConfig::default(),
            tasks: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub struct StateStore {
    path: Option<PathBuf>,
}

impl StateStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: Some(data_dir.join("state.json")),
        }
    }

    /// Ephemeral store for CLI invocations so CLI never collides with Desktop's `state.json`.
    pub fn ephemeral() -> Self {
        Self { path: None }
    }

    pub fn is_persistent(&self) -> bool {
        self.path.is_some()
    }

    pub fn data_dir(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    }

    pub fn load(&self) -> PersistedState {
        let Some(ref path) = self.path else {
            return PersistedState::default();
        };
        let Ok(raw) = fs::read(path) else {
            return PersistedState::default();
        };
        let mut state: PersistedState = serde_json::from_slice(&raw).unwrap_or_default();

        // Tasks that were actively downloading when the process exited transition cleanly to Paused
        // so the user can resume without losing disk-flushed segment progress.
        for task in &mut state.tasks {
            if matches!(
                task.status,
                TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued
            ) {
                task.status = TaskStatus::Paused;
            }
            task.active_workers = 0;
            task.speed_bps = 0;
            task.eta_secs = None;
        }
        state
    }

    /// Atomic compact write: serialize -> write temp file -> sync -> rename.
    pub fn save(&self, state: &PersistedState) -> CoreResult<()> {
        let Some(ref path) = self.path else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(state)
            .map_err(|e| crate::model::CoreError::State(e.to_string()))?;
        atomic_write_file(path, &bytes)
    }
}

/// Per-file sidecar resume metadata (`<file>.boltdl.part.meta`) for standalone CLI resume.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartResumeMeta {
    pub url: String,
    pub final_url: Option<String>,
    pub filename: String,
    pub total_size: Option<u64>,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    pub segments: Vec<SegmentProgress>,
}

impl PartResumeMeta {
    pub fn from_task(task: &DownloadTask) -> Self {
        Self {
            url: task.url.clone(),
            final_url: task.final_url.clone(),
            filename: task.filename.clone(),
            total_size: task.total_size,
            supports_range: task.supports_range,
            etag: task.etag.clone(),
            last_modified: task.last_modified.clone(),
            headers: task.headers.clone(),
            segments: task.segments.clone(),
        }
    }

    pub fn load(part_path: &Path) -> Option<Self> {
        let meta_path = meta_path_for(part_path);
        let raw = fs::read(meta_path).ok()?;
        serde_json::from_slice(&raw).ok()
    }

    pub fn save(&self, part_path: &Path) -> CoreResult<()> {
        let meta_path = meta_path_for(part_path);
        let bytes = serde_json::to_vec(self)
            .map_err(|e| crate::model::CoreError::State(e.to_string()))?;
        atomic_write_file(&meta_path, &bytes)
    }

    pub fn remove(part_path: &Path) {
        let meta_path = meta_path_for(part_path);
        let _ = fs::remove_file(meta_path);
    }
}

fn atomic_write_file(target_path: &Path, bytes: &[u8]) -> CoreResult<()> {
    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp_os = target_path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp_path = PathBuf::from(tmp_os);

    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    #[cfg(windows)]
    {
        if target_path.exists() {
            let _ = fs::remove_file(target_path);
        }
    }
    fs::rename(&tmp_path, target_path)?;
    Ok(())
}
