use boltdl_core::{
    default_data_dir, extract_clipboard_download_text, format_bytes, format_eta, format_speed, tr,
    BtPhase, DownloadTask, Language, MediaPhase, TaskStatus,
};
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/embedded_extension.rs"));

pub const EXTENSION_RELEASE_ZIP_URL: &str =
    "https://github.com/huhichao/BoltDL/releases/latest/download/BoltDL-extension-chrome.zip";
pub const CHROME_EXTENSIONS_URL: &str = "chrome://extensions";

pub fn has_embedded_extension() -> bool {
    !EMBEDDED_EXTENSION_FILES.is_empty()
}

/// Persistent, isolated folder where BoltDL unpacks its bundled browser extension.
/// Kept under `extensions/BoltDL-Extension` so revealing it in Finder/Explorer shows ONLY the
/// extension folder (never mixed with `state.json` or `dht.json`).
pub fn extension_install_dir() -> PathBuf {
    default_data_dir()
        .join("extensions")
        .join("BoltDL-Extension")
}

/// Exports the bundled Chrome/Edge MV3 extension into `extension_install_dir()` (offline, zero network).
pub fn export_embedded_extension() -> Result<PathBuf, String> {
    export_embedded_extension_to(&extension_install_dir())
}

pub fn export_embedded_extension_to(dest: &Path) -> Result<PathBuf, String> {
    if EMBEDDED_EXTENSION_FILES.is_empty() {
        return Err("Embedded browser extension is not available in this build".to_string());
    }
    std::fs::create_dir_all(dest).map_err(|e| format!("Failed to create folder: {e}"))?;

    // Clean hashed asset/chunk subdirs from older builds while preserving the root folder inode.
    for stale_sub in ["chunks", "assets", "content-scripts"] {
        let p = dest.join(stale_sub);
        if p.is_dir() {
            let _ = std::fs::remove_dir_all(&p);
        }
    }

    for (rel_path, bytes) in EMBEDDED_EXTENSION_FILES {
        let target = dest.join(rel_path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create subfolder: {e}"))?;
        }
        std::fs::write(&target, bytes)
            .map_err(|e| format!("Failed to write {rel_path}: {e}"))?;
    }

    Ok(dest.to_path_buf())
}

#[cfg(target_os = "windows")]
fn read_win_reg_string(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value_name: Option<&str>,
) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};

    let subkey_w: Vec<u16> = OsStr::new(subkey)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let val_w: Option<Vec<u16>> = value_name.map(|v| {
        OsStr::new(v)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    });
    let val_ptr = val_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));

    let mut byte_len: u32 = 0;
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            val_ptr,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut byte_len),
        )
    };
    if status.is_err() || byte_len < 2 {
        return None;
    }

    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            val_ptr,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut byte_len),
        )
    };
    if status.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// Directly launches an installed Chromium-based browser (Chrome / Edge / Brave / Arc / Chromium)
/// at its internal Extensions management page (`chrome://extensions`, `edge://extensions`, etc.).
/// Returns `Ok((browser_name, extensions_url))` on success, or `Err(())` if no supported browser binary was found.
pub fn open_browser_extensions_page_with_url() -> Result<(&'static str, &'static str), ()> {
    #[cfg(target_os = "macos")]
    {
        let home_apps = std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join("Applications"));
        let candidates: &[(&str, &str, &str, &str)] = &[
            ("Google Chrome", "Google Chrome.app", "Contents/MacOS/Google Chrome", "chrome://extensions"),
            ("Microsoft Edge", "Microsoft Edge.app", "Contents/MacOS/Microsoft Edge", "edge://extensions"),
            ("Brave Browser", "Brave Browser.app", "Contents/MacOS/Brave Browser", "brave://extensions"),
            ("Arc", "Arc.app", "Contents/MacOS/Arc", "arc://extensions"),
            ("Chromium", "Chromium.app", "Contents/MacOS/Chromium", "chrome://extensions"),
        ];

        for &(name, app_bundle, bin_rel, url) in candidates {
            let mut roots = vec![PathBuf::from("/Applications")];
            if let Some(ref ha) = home_apps {
                roots.push(ha.clone());
            }
            for root in roots {
                let app_path = root.join(app_bundle);
                let bin_path = app_path.join(bin_rel);
                if bin_path.is_file() {
                    if std::process::Command::new(&bin_path)
                        .arg(url)
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .is_ok()
                    {
                        // Ensure the browser comes to the foreground even if already running.
                        let _ = std::process::Command::new("open")
                            .arg("-a")
                            .arg(&app_path)
                            .spawn();
                        return Ok((name, url));
                    }
                }
            }
        }
        Err(())
    }

    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::{w, PCWSTR};
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let roots: Vec<PathBuf> = [
            std::env::var_os("ProgramFiles"),
            std::env::var_os("ProgramFiles(x86)"),
            std::env::var_os("LOCALAPPDATA"),
        ]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .collect();

        // Tuple: (display_name, exe_filename, default_rel_path, extensions_url)
        let mut candidates: Vec<(&str, &str, &str, &str)> = vec![
            ("Google Chrome", "chrome.exe", r"Google\Chrome\Application\chrome.exe", "chrome://extensions"),
            ("Microsoft Edge", "msedge.exe", r"Microsoft\Edge\Application\msedge.exe", "edge://extensions"),
            ("Brave Browser", "brave.exe", r"BraveSoftware\Brave-Browser\Application\brave.exe", "brave://extensions"),
        ];

        // Prioritize the user's current default browser when it is Chromium-based.
        if let Some(prog_id) = read_win_reg_string(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
            Some("ProgId"),
        ) {
            let lower = prog_id.to_ascii_lowercase();
            let preferred_idx = if lower.contains("msedge") {
                Some(1)
            } else if lower.contains("brave") {
                Some(2)
            } else if lower.contains("chrome") {
                Some(0)
            } else {
                None
            };
            if let Some(idx) = preferred_idx {
                let item = candidates.remove(idx);
                candidates.insert(0, item);
            }
        }

        let launch_browser = |exe: &Path, url: &str| -> bool {
            let exe_w: Vec<u16> = exe
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let url_w: Vec<u16> = OsStr::new(url)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let res = unsafe {
                ShellExecuteW(
                    None,
                    w!("open"),
                    PCWSTR(exe_w.as_ptr()),
                    PCWSTR(url_w.as_ptr()),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            (res.0 as isize) > 32
        };

        for &(name, exe_name, rel_bin, url) in &candidates {
            // 1. Check Windows App Paths registry (handles custom install drives like D:\)
            let app_path_key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
            for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
                if let Some(raw) = read_win_reg_string(hive, &app_path_key, None) {
                    let exe = PathBuf::from(raw.trim_matches('"'));
                    if exe.is_file() && launch_browser(&exe, url) {
                        return Ok((name, url));
                    }
                }
            }
            // 2. Check standard Program Files / LocalAppData paths
            for root in &roots {
                let exe = root.join(rel_bin);
                if exe.is_file() && launch_browser(&exe, url) {
                    return Ok((name, url));
                }
            }
        }
        Err(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err(())
    }
}

/// Directly launches an installed Chromium-based browser at its internal Extensions page.
/// Returns `Ok(browser_name)` on success, or `Err(())` if no supported browser binary was found.
#[allow(dead_code)]
pub fn open_browser_extensions_page() -> Result<&'static str, ()> {
    open_browser_extensions_page_with_url().map(|(name, _)| name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Active,
    Completed,
}

impl FilterTab {
    fn accepts(self, status: &TaskStatus) -> bool {
        match self {
            Self::All => true,
            Self::Active => !status.is_terminal(),
            Self::Completed => matches!(status, TaskStatus::Completed),
        }
    }

    pub fn matches(self, task: &DownloadTask, query: &str) -> bool {
        self.accepts(&task.status)
            && (query.is_empty() || task.filename.to_lowercase().contains(query))
    }

    pub fn tabs(
        tasks: &[DownloadTask],
        lang: Language,
        query: &str,
    ) -> [(Self, &'static str, usize); 3] {
        let s = tr(lang);
        let mut tabs = [
            (Self::All, s.nav_all, 0),
            (Self::Active, s.nav_active, 0),
            (Self::Completed, s.nav_completed, 0),
        ];
        for task in tasks.iter().filter(|t| Self::All.matches(t, query)) {
            for (tab, _, count) in &mut tabs {
                *count += usize::from(tab.accepts(&task.status));
            }
        }
        tabs
    }
}

pub struct CardLayout {
    pub height: i32,
    pub meta_y: i32,
    pub segments: bool,
    pub progress: bool,
}

pub fn card_layout(task: &DownloadTask) -> CardLayout {
    let segments = task.segments.len() > 1
        && matches!(task.status, TaskStatus::Downloading | TaskStatus::Paused);
    let progress = !matches!(task.status, TaskStatus::Completed);
    let (height, meta_y) = if !progress {
        (70, 36)
    } else if segments {
        (106, 66)
    } else {
        (86, 54)
    };
    CardLayout {
        height,
        meta_y,
        segments,
        progress,
    }
}

// Batch operations always apply to the full queue, even while searching.
pub fn batch_actions(tasks: &[DownloadTask]) -> [bool; 3] {
    [
        tasks.iter().any(|t| t.status.is_active()),
        tasks
            .iter()
            .any(|t| matches!(t.status, TaskStatus::Paused | TaskStatus::Failed(_))),
        tasks.iter().any(|t| t.status.is_terminal()),
    ]
}

pub fn localized(lang: Language, zh: &'static str, en: &'static str) -> &'static str {
    if lang == Language::ZhCn {
        zh
    } else {
        en
    }
}

pub fn search_hint(lang: Language) -> &'static str {
    localized(lang, "搜索文件名", "Search filenames")
}

pub fn empty_text(
    lang: Language,
    filtered: bool,
    subtitle: &'static str,
) -> (&'static str, &'static str) {
    if filtered {
        (
            localized(lang, "没有匹配的任务", "No matching tasks"),
            localized(
                lang,
                "试试其他关键词或任务分类",
                "Try another search or category",
            ),
        )
    } else {
        (tr(lang).empty_title, subtitle)
    }
}

pub struct DownloadSettings<'a> {
    pub dir: &'a str,
    pub threads: &'a str,
    pub concurrent: &'a str,
    pub speed: &'a str,
    pub port: &'a str,
    pub hf_cap: &'a str,
}

impl DownloadSettings<'_> {
    pub fn apply(&self, cfg: &mut boltdl_core::AppConfig) -> Result<(), &'static str> {
        let lang = cfg.language;
        if self.dir.trim().is_empty() {
            return Err(localized(
                lang,
                "请选择下载目录。",
                "Choose a download folder.",
            ));
        }
        let threads = self
            .threads
            .trim()
            .parse()
            .ok()
            .filter(|v| (1..=32).contains(v))
            .ok_or(localized(
                lang,
                "分片数应为 1–32。",
                "Segments must be between 1 and 32.",
            ))?;
        let concurrent = self
            .concurrent
            .trim()
            .parse()
            .ok()
            .filter(|v| (1..=16).contains(v))
            .ok_or(localized(
                lang,
                "同时下载任务数应为 1–16。",
                "Concurrent downloads must be between 1 and 16.",
            ))?;
        let speed = self
            .speed
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|v| v.checked_mul(1024))
            .ok_or(localized(
                lang,
                "限速请输入有效的非负整数，0 表示不限速。",
                "Enter a valid whole number for speed, or 0 for unlimited.",
            ))?;
        let port = self
            .port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|v| *v >= 1024)
            .ok_or(localized(
                lang,
                "浏览器扩展端口应为 1024–65535。",
                "Extension port must be between 1024 and 65535.",
            ))?;
        let cap = self
            .hf_cap
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|v| *v <= 32)
            .ok_or(localized(
                lang,
                "Hugging Face 匿名连接上限应为 0–32。",
                "Hugging Face anonymous connections must be between 0 and 32.",
            ))?;
        cfg.default_dir = self.dir.trim().into();
        cfg.default_connections = threads;
        cfg.max_concurrent_tasks = concurrent;
        cfg.speed_limit_bps = speed;
        cfg.browser_bridge_port = port;
        cfg.hf_anon_max_connections = cap;
        Ok(())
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
        TaskStatus::Downloading => {
            if task.is_media() && matches!(task.media_phase, MediaPhase::Merging) {
                s.status_merging.to_string()
            } else if task.is_media() && task.speed_bps == 0 && task.downloaded_bytes == 0 {
                s.status_extracting.to_string()
            } else {
                format_speed(task.speed_bps)
            }
        }
        TaskStatus::Probing => {
            if task.is_torrent() {
                match task.bt_phase {
                    BtPhase::ResolvingMetadata => s.status_resolving_meta.to_string(),
                    BtPhase::CheckingFiles => s.status_checking_files.to_string(),
                    _ => s.status_probing.to_string(),
                }
            } else if task.is_media() {
                match task.media_phase {
                    MediaPhase::InstallingTools => {
                        if task.speed_bps > 0 {
                            format_speed(task.speed_bps)
                        } else if let Some(pct) = task.media_progress_pct.filter(|&p| p > 0.0) {
                            format!("{} · {:.0}%", s.status_installing_tools, pct)
                        } else {
                            s.status_installing_tools.to_string()
                        }
                    }
                    MediaPhase::Merging => s.status_merging.to_string(),
                    MediaPhase::Probing => s.status_extracting.to_string(),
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
                format_bytes(task.total_size.unwrap_or(task.downloaded_bytes))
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

            if task.is_media() {
                let badge = task.extension_badge();
                if matches!(task.media_phase, MediaPhase::InstallingTools) {
                    let detail = task
                        .status_detail
                        .as_deref()
                        .unwrap_or(s.status_installing_tools);
                    if task.total_size.is_some() || pct > 0.0 {
                        return format!(
                            "{badge} · {detail} · {} / {} · {:.1}%",
                            format_bytes(task.downloaded_bytes),
                            total_s,
                            pct,
                        );
                    }
                    return format!("{badge} · {detail}");
                }
                if matches!(task.media_phase, MediaPhase::Merging) {
                    let detail = task.status_detail.as_deref().unwrap_or(s.msg_merging_media);
                    return format!("{badge} · {detail}");
                }
                if matches!(task.media_phase, MediaPhase::Probing) {
                    let detail = task
                        .status_detail
                        .as_deref()
                        .unwrap_or(s.msg_extracting_media);
                    return format!("{badge} · {detail}");
                }
                if task.status.is_active() {
                    let stream_suffix = task
                        .status_detail
                        .as_deref()
                        .map(|d| format!(" · {d}"))
                        .unwrap_or_default();
                    if task.total_size.is_none() && task.downloaded_bytes == 0 {
                        let detail = task
                            .status_detail
                            .as_deref()
                            .unwrap_or(s.msg_extracting_media);
                        return format!("{badge} · {detail}");
                    }
                    if task.total_size.is_none() {
                        return format!(
                            "{badge} · {}{}",
                            format_bytes(task.downloaded_bytes),
                            stream_suffix,
                        );
                    }
                    return format!(
                        "{badge} · {} / {} · {:.1}% · {} {}{}",
                        format_bytes(task.downloaded_bytes),
                        total_s,
                        pct,
                        s.unit_eta_prefix,
                        format_eta(task.eta_secs, lang),
                        stream_suffix,
                    );
                }
                return format!(
                    "{badge} · {} / {} · {:.1}%",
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

/// Preserve the extension when a filename doesn't fit, measuring the actual UI font.
pub fn fit_middle(text: &str, width: f64, measure: impl Fn(&str) -> f64) -> std::borrow::Cow<'_, str> {
    if measure(text) <= width {
        return text.into();
    }
    if measure("…") > width {
        return "".into();
    }
    let chars: Vec<_> = text.chars().collect();
    let mut best = "…".to_owned();
    let (mut lo, mut hi) = (0, chars.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        let tail = (mid / 3).max(mid.min(5));
        let mut candidate: String = chars[..mid - tail].iter().collect();
        candidate.push('…');
        candidate.extend(&chars[chars.len() - tail..]);
        if measure(&candidate) <= width {
            best = candidate;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    best.into()
}

/// Both desktop views share the same indeterminate progress motion.
pub fn progress_sweep(elapsed_ms: u128, width: f64) -> (f64, f64) {
    let phase = (elapsed_ms % 1800) as f64 / 1800.0;
    let eased = 0.5 - 0.5 * (phase * std::f64::consts::TAU).cos();
    let fraction = 0.18 + 0.48 * eased * (1.0 - eased);
    let length = (width * fraction).max(28.0).min(width);
    ((width - length) * eased, length)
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
            audio_url: None,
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
            torrent_files: None,
            etag: None,
            last_modified: None,
            connections: 4,
            active_workers: 4,
            peers_connected: 0,
            peers_seen: 0,
            bt_phase: BtPhase::None,
            media_phase: MediaPhase::None,
            media_format: None,
            allow_html: false,
            media_progress_pct: None,
            status_detail: None,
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
    fn search_and_counts_use_the_same_status_rules() {
        let tasks: Vec<_> = [
            TaskStatus::Downloading,
            TaskStatus::Probing,
            TaskStatus::Queued,
            TaskStatus::Paused,
            TaskStatus::Failed("error".into()),
            TaskStatus::Completed,
            TaskStatus::Canceled,
        ]
        .into_iter()
        .map(|status| {
            let mut task = make_task(PathBuf::new(), "镜像.ISO");
            task.status = status;
            task
        })
        .collect();
        let tabs = FilterTab::tabs(&tasks, Language::ZhCn, "镜像.iso");
        assert_eq!(tabs.map(|(_, _, n)| n), [7, 5, 1]);
        for (tab, _, count) in tabs {
            assert_eq!(
                tasks.iter().filter(|t| tab.matches(t, "iso")).count(),
                count
            );
            assert!(!tasks.iter().any(|t| tab.matches(t, "zip")));
        }
        assert_eq!(batch_actions(&[]), [false; 3]);
        assert_eq!(batch_actions(&tasks), [true; 3]);
        assert_eq!(batch_actions(&tasks[3..5]), [false, true, false]);
        assert!(card_layout(&tasks[5]).height < card_layout(&tasks[0]).height);
        assert!(!card_layout(&tasks[5]).progress);
    }

    #[test]
    fn settings_validate_before_applying_any_edits() {
        let mut cfg = boltdl_core::AppConfig::default();
        let original = cfg.default_dir.clone();
        let valid = DownloadSettings {
            dir: "downloads",
            threads: "32",
            concurrent: "16",
            speed: " 42 ",
            port: "65535",
            hf_cap: "0",
        };
        for invalid in [
            DownloadSettings { dir: "  ", ..valid },
            DownloadSettings {
                threads: "0",
                ..valid
            },
            DownloadSettings {
                concurrent: "17",
                ..valid
            },
            DownloadSettings {
                speed: "18446744073709551615",
                ..valid
            },
            DownloadSettings {
                speed: "-1",
                ..valid
            },
            DownloadSettings {
                port: "1023",
                ..valid
            },
            DownloadSettings {
                port: "65536",
                ..valid
            },
            DownloadSettings {
                hf_cap: "33",
                ..valid
            },
        ] {
            assert!(invalid.apply(&mut cfg).is_err());
            assert_eq!(cfg.default_dir, original);
        }
        valid.apply(&mut cfg).unwrap();
        assert_eq!(cfg.speed_limit_bps, 42 * 1024);
        assert_eq!(cfg.browser_bridge_port, 65535);
        assert_eq!(cfg.hf_anon_max_connections, 0);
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

    #[test]
    fn test_export_embedded_extension_when_bundled() {
        if !has_embedded_extension() {
            return;
        }
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("boltdl_ext_export_test_{uniq}"));
        let exported = export_embedded_extension_to(&dir).expect("export embedded extension");
        assert!(exported.join("manifest.json").is_file());
        assert!(exported.join("background.js").is_file());
        assert!(exported.join("popup.html").is_file());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn measured_names_fit_mixed_scripts_and_keep_extensions() {
        let measure = |s: &str| s.chars().map(|ch| if ch.is_ascii() { 1.0 } else { 2.0 }).sum();
        let text = "超长文件名_视频示例-2026.mp4";
        let short = fit_middle(text, 15., measure);
        assert!(measure(&short) <= 15.);
        assert!(short.contains('…') && short.ends_with(".mp4"));
        assert_eq!(fit_middle(text, 200., measure), text);
        assert_eq!(fit_middle(text, 1., measure), "");
    }

    #[test]
    fn sweep_stays_inside_even_a_narrow_track() {
        for width in [14., 180., 423.5] {
            for ms in 0..1800 {
                let (x, len) = progress_sweep(ms, width);
                assert!(x >= 0. && len > 0. && x + len <= width);
            }
        }
    }
}
