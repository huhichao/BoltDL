use boltdl_core::{DownloadTask, TaskStatus};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Active,
    Completed,
}

impl FilterTab {
    pub fn matches(self, task: &DownloadTask) -> bool {
        match self {
            Self::All => true,
            Self::Active => !matches!(task.status, TaskStatus::Completed | TaskStatus::Canceled),
            Self::Completed => matches!(task.status, TaskStatus::Completed),
        }
    }
}

pub fn extract_http_urls(raw: &str) -> Option<String> {
    let valid: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("http://") || l.starts_with("https://"))
        .collect();
    if valid.is_empty() {
        None
    } else {
        Some(valid.join("\n"))
    }
}

pub fn open_file(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn();
    }
}

pub fn reveal_in_folder(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
}

pub fn open_folder(dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevealTarget {
    /// Highlight an existing file (final or in-progress `.part`) in its folder.
    SelectFile(PathBuf),
    /// Open the target directory when no file has been materialized on disk yet.
    OpenFolder(PathBuf),
}

pub fn resolve_reveal_target(task: &DownloadTask) -> Option<RevealTarget> {
    if task.final_path.exists() {
        return Some(RevealTarget::SelectFile(task.final_path.clone()));
    }
    if task.part_path.exists() {
        return Some(RevealTarget::SelectFile(task.part_path.clone()));
    }
    if task.save_dir.exists() {
        return Some(RevealTarget::OpenFolder(task.save_dir.clone()));
    }
    task.save_dir
        .ancestors()
        .find(|p| p.exists())
        .map(|p| RevealTarget::OpenFolder(p.to_path_buf()))
}

pub fn reveal_task_in_folder(task: &DownloadTask) {
    match resolve_reveal_target(task) {
        Some(RevealTarget::SelectFile(path)) => reveal_in_folder(&path),
        Some(RevealTarget::OpenFolder(dir)) => open_folder(&dir),
        None => {}
    }
}

pub fn truncate_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 8 {
        return text.to_string();
    }
    let keep_head = (max_chars - 3) * 2 / 3;
    let keep_tail = max_chars - 3 - keep_head;
    let mut out = String::with_capacity(text.len());
    for &c in &chars[..keep_head] {
        out.push(c);
    }
    out.push_str("...");
    for &c in &chars[chars.len() - keep_tail..] {
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_task(save_dir: PathBuf, filename: &str) -> DownloadTask {
        let final_path = save_dir.join(filename);
        let part_path = save_dir.join(format!("{filename}.boltdl.part"));
        DownloadTask {
            id: 1,
            url: "https://example.com/file.zip".to_string(),
            final_url: None,
            filename: filename.to_string(),
            custom_filename: false,
            save_dir,
            final_path,
            part_path,
            total_size: Some(1024),
            downloaded_bytes: 512,
            supports_range: true,
            etag: None,
            last_modified: None,
            connections: 4,
            active_workers: 4,
            status: TaskStatus::Downloading,
            segments: Vec::new(),
            speed_bps: 0,
            eta_secs: None,
            created_at: 0,
            completed_at: None,
            sha256: None,
        }
    }

    #[test]
    fn test_resolve_reveal_target_prefers_final_then_part_then_dir() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("boltdl_reveal_test_{uniq}"));
        let nested = root.join("nested_not_created_yet");
        fs::create_dir_all(&root).unwrap();

        // 1. Neither file nor nested save_dir exists -> falls back to existing ancestor
        let task_missing_dir = make_task(nested.clone(), "demo.bin");
        assert_eq!(
            resolve_reveal_target(&task_missing_dir),
            Some(RevealTarget::OpenFolder(root.clone()))
        );

        // 2. save_dir exists, no part/final file yet -> opens save_dir
        let task = make_task(root.clone(), "demo.bin");
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::OpenFolder(root.clone()))
        );

        // 3. In-progress .part file exists -> highlights .part file
        fs::write(&task.part_path, b"partial").unwrap();
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::SelectFile(task.part_path.clone()))
        );

        // 4. Final file exists -> highlights final file
        fs::write(&task.final_path, b"done").unwrap();
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::SelectFile(task.final_path.clone()))
        );

        let _ = fs::remove_dir_all(&root);
    }
}
