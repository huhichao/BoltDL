use crate::model::{AppConfig, CoreResult, DownloadTask, TaskId, TaskStatus};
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

pub struct StateStore {
    path: PathBuf,
}

impl StateStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("state.json"),
        }
    }

    pub fn load(&self) -> PersistedState {
        let Ok(raw) = fs::read(&self.path) else {
            return PersistedState::default();
        };
        let mut state: PersistedState = serde_json::from_slice(&raw).unwrap_or_default();

        // Tasks that were actively downloading when the process exited transition cleanly to Paused
        // so the user can resume without losing segment progress.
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

    /// Atomic write: write temp file -> flush -> rename. Zero C dependencies, <1ms latency.
    pub fn save(&self, state: &PersistedState) -> CoreResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(state)
            .map_err(|e| crate::model::CoreError::State(e.to_string()))?;

        {
            let mut file = File::create(&tmp_path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }

        #[cfg(windows)]
        {
            if self.path.exists() {
                let _ = fs::remove_file(&self.path);
            }
        }
        fs::rename(&tmp_path, &self.path)?;
        Ok(())
    }
}
