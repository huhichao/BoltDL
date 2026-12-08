use boltdl_core::{
    extract_clipboard_download_text, format_bytes, format_eta, format_speed, tr, BtPhase,
    DownloadTask, Language, TaskStatus,
};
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

pub const GITHUB_REPO_URL: &str = "https://github.com/huhichao/BoltDL";
pub const GITHUB_RELEASES_URL: &str = "https://github.com/huhichao/BoltDL/releases";
pub const APP_AUTHOR: &str = "huhichao";
pub const APP_LICENSE: &str = "MIT";

pub fn extract_http_urls(raw: &str) -> Option<String> {
    extract_clipboard_download_text(raw)
}

/// Formats startup duration in seconds (`0.01s`..`0.99s` with 2 decimals, `>= 1.0s` with 1 decimal).
pub fn format_startup_secs(startup_ms: f64) -> String {
    let secs = (startup_ms / 1000.0).max(0.01);
    if secs < 1.0 {
        format!("{secs:.2}s")
    } else {
        format!("{secs:.1}s")
    }
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide: Vec<u16> = OsStr::new(url)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }
}

pub fn open_file(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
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
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
            if !pidl.is_null() {
                let ok = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
                ILFree(Some(pidl));
                if ok {
                    return;
                }
            }
        }
        if let Some(parent) = path.parent() {
            open_folder(parent);
        }
    }
}

pub fn open_folder(dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let wide: Vec<u16> = dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("explore"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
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

pub fn format_task_right_status(task: &DownloadTask, lang: Language) -> String {
    let s = tr(lang);
    match &task.status {
        TaskStatus::Downloading => format_speed(task.speed_bps),
        TaskStatus::Probing => {
            if task.is_torrent() {
                match task.bt_phase {
                    BtPhase::ResolvingMetadata => s.status_resolving_meta.to_string(),
                    BtPhase::CheckingFiles => s.status_checking_files.to_string(),
                    _ => s.status_probing.to_string(),
                }
            } else {
                s.status_probing.to_string()
            }
        }
        TaskStatus::Queued => s.status_queued.to_string(),
        TaskStatus::Paused => s.status_paused.to_string(),
        TaskStatus::Completed => s.status_completed.to_string(),
        TaskStatus::Failed(_) => s.status_failed.to_string(),
        TaskStatus::Canceled => s.status_canceled.to_string(),
    }
}

pub fn format_task_meta(task: &DownloadTask, lang: Language, max_err_chars: usize) -> String {
    let s = tr(lang);
    match &task.status {
        TaskStatus::Failed(err) => truncate_middle(err, max_err_chars),
        TaskStatus::Completed => {
            if let Some(ref h) = task.sha256 {
                format!(
                    "{} · SHA-256: {}…",
                    format_bytes(task.total_size.unwrap_or(task.downloaded_bytes)),
                    &h[..h.len().min(12)]
                )
            } else {
                format!(
                    "{} · 100%",
                    format_bytes(task.total_size.unwrap_or(task.downloaded_bytes))
                )
            }
        }
        _ => {
            let total_s = task
                .total_size
                .map(format_bytes)
                .unwrap_or_else(|| s.unit_unknown_size.to_string());
            let pct = task.progress_ratio() * 100.0;

            if task.is_torrent() {
                if matches!(task.bt_phase, BtPhase::ResolvingMetadata) {
                    return format!("P2P · {}", s.msg_searching_peers);
                }
                if matches!(task.bt_phase, BtPhase::CheckingFiles) {
                    return format!(
                        "{} / {} · {:.1}% · {}",
                        format_bytes(task.downloaded_bytes),
                        total_s,
                        pct,
                        s.status_checking_files
                    );
                }
                if task.status.is_active() {
                    if task.peers_connected > 0 {
                        return format!(
                            "{} / {} · {:.1}% · {} {} · {} {}",
                            format_bytes(task.downloaded_bytes),
                            total_s,
                            pct,
                            s.unit_eta_prefix,
                            format_eta(task.eta_secs, lang),
                            task.peers_connected,
                            s.unit_peers
                        );
                    }
                    return format!(
                        "{} / {} · {:.1}% · 0 {} · {}",
                        format_bytes(task.downloaded_bytes),
                        total_s,
                        pct,
                        s.unit_peers,
                        s.msg_searching_peers
                    );
                }
                return format!(
                    "{} / {} · {:.1}%",
                    format_bytes(task.downloaded_bytes),
                    total_s,
                    pct
                );
            }

            let threads = task
                .active_workers
                .max(if task.status.is_active() { 1 } else { 0 });
            if threads > 0 {
                format!(
                    "{} / {} · {:.1}% · {} {} · {} {}",
                    format_bytes(task.downloaded_bytes),
                    total_s,
                    pct,
                    s.unit_eta_prefix,
                    format_eta(task.eta_secs, lang),
                    threads,
                    s.unit_threads
                )
            } else {
                format!(
                    "{} / {} · {:.1}%",
                    format_bytes(task.downloaded_bytes),
                    total_s,
                    pct
                )
            }
        }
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
    use boltdl_core::TaskKind;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_task(save_dir: PathBuf, filename: &str) -> DownloadTask {
        let final_path = save_dir.join(filename);
        let part_path = save_dir.join(format!("{filename}.boltdl.part"));
        DownloadTask {
            id: 1,
            kind: TaskKind::Http,
            url: "https://example.com/file.zip".to_string(),
            final_url: None,
            filename: filename.to_string(),
            custom_filename: false,
            is_directory: false,
            headers: Vec::new(),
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
            peers_connected: 0,
            peers_seen: 0,
            bt_phase: BtPhase::None,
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

        let task_missing_dir = make_task(nested.clone(), "demo.bin");
        assert_eq!(
            resolve_reveal_target(&task_missing_dir),
            Some(RevealTarget::OpenFolder(root.clone()))
        );

        let task = make_task(root.clone(), "demo.bin");
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::OpenFolder(root.clone()))
        );

        fs::write(&task.part_path, b"partial").unwrap();
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::SelectFile(task.part_path.clone()))
        );

        fs::write(&task.final_path, b"done").unwrap();
        assert_eq!(
            resolve_reveal_target(&task),
            Some(RevealTarget::SelectFile(task.final_path.clone()))
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_extract_clipboard_supports_curl_and_urls() {
        let curl_text = "curl 'https://example.com/a.zip' -H 'Referer: https://example.com'";
        assert!(extract_http_urls(curl_text).is_some());
    }

    #[test]
    fn test_format_startup_secs() {
        assert_eq!(format_startup_secs(4.2), "0.01s");
        assert_eq!(format_startup_secs(380.0), "0.38s");
        assert_eq!(format_startup_secs(2340.0), "2.3s");
    }
}
