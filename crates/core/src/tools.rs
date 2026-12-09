use crate::model::{CoreError, CoreResult, SegmentProgress};
use crate::scheduler::DynamicScheduler;
use crate::storage::{compute_sha256, PositionalFile};
use flate2::read::GzDecoder;
use reqwest::header::{CONTENT_LENGTH, CONTENT_RANGE, RANGE};
use reqwest::{Client, Proxy, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::task::JoinSet;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const TOOL_PARALLEL_CONNS: usize = 12;
const TOOL_MIN_PARALLEL_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB
const TOOL_MIN_SPLIT_BYTES: u64 = 512 * 1024; // 512 KiB
const TOOL_PROBE_BYTES: u64 = 256 * 1024; // 256 KiB throughput race window
const TOOL_PROBE_TIMEOUT: Duration = Duration::from_secs(6);
const TOOL_STALL_WINDOW: Duration = Duration::from_secs(6);
const TOOL_STALL_MIN_BPS: f64 = 16.0 * 1024.0;
const TOOL_MAX_WORKER_RETRIES: usize = 5;
const TOOL_PAGE_ALIGN: u64 = 4096;

const FFMPEG_STATIC_VERSION: &str = "b6.1.1";

/// Built-in GitHub release mirrors raced alongside direct GitHub when no custom proxy is set.
/// Every binary downloaded via a mirror is still SHA-256 verified against the official digest.
const BUILTIN_GITHUB_MIRRORS: &[&str] = &[
    "https://cdn.gh-proxy.org/",
    "https://ghfast.top/",
    "https://gh-proxy.com/",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    SystemPath,
    Managed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedTool {
    pub path: PathBuf,
    pub source: ToolSource,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaToolsStatus {
    pub yt_dlp: Option<ResolvedTool>,
    pub ffmpeg: Option<ResolvedTool>,
    pub deno: Option<ResolvedTool>,
}

impl MediaToolsStatus {
    /// Video & HLS/DASH downloads require at least `yt-dlp` and `ffmpeg`.
    /// `deno` is optional (improves JS challenge reliability for `yt-dlp`).
    pub fn is_ready(&self) -> bool {
        self.yt_dlp.is_some() && self.ffmpeg.is_some()
    }

    pub fn ffmpeg_dir(&self) -> Option<PathBuf> {
        self.ffmpeg
            .as_ref()
            .and_then(|t| t.path.parent().map(Path::to_path_buf))
    }
}

#[derive(Debug, Clone)]
pub struct ToolInstallProgress {
    pub component: &'static str,
    pub message: String,
    pub percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
}

#[derive(Debug, Clone, Default)]
pub struct MediaToolsInstallState {
    pub installing: bool,
    pub percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub message: String,
    pub last_error: Option<String>,
}

pub fn managed_tools_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tools")
}

#[cfg(windows)]
fn exe_name(base: &str) -> String {
    format!("{base}.exe")
}

#[cfg(not(windows))]
fn exe_name(base: &str) -> String {
    base.to_string()
}

/// Detects `yt-dlp`, `ffmpeg`, and `deno` in system PATH (plus Homebrew paths on macOS)
/// and BoltDL's managed `<data_dir>/tools/` directory.
pub fn detect_media_tools(data_dir: &Path, prefer_system: bool) -> MediaToolsStatus {
    let managed = managed_tools_dir(data_dir);
    MediaToolsStatus {
        yt_dlp: resolve_one("yt-dlp", &managed, prefer_system),
        ffmpeg: resolve_one("ffmpeg", &managed, prefer_system),
        deno: resolve_one("deno", &managed, prefer_system),
    }
}

fn resolve_one(base: &str, managed_dir: &Path, prefer_system: bool) -> Option<ResolvedTool> {
    let managed_path = managed_dir.join(exe_name(base));
    let find_managed = || {
        if is_executable_file(&managed_path) {
            Some(ResolvedTool {
                path: managed_path.clone(),
                source: ToolSource::Managed,
            })
        } else {
            None
        }
    };
    let find_system = || {
        find_in_system_path(&exe_name(base)).map(|path| ResolvedTool {
            path,
            source: ToolSource::SystemPath,
        })
    };

    if prefer_system {
        find_system().or_else(find_managed)
    } else {
        find_managed().or_else(find_system)
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() == 0 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_in_system_path(binary_name: &str) -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(binary_name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    // GUI apps launched from Finder on macOS often do not inherit shell PATH (e.g. Homebrew).
    #[cfg(target_os = "macos")]
    {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let candidate = Path::new(dir).join(binary_name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[derive(Clone)]
struct ToolClients {
    /// Dedicated HTTP/1.1 client so parallel Range workers open independent TCP sockets
    /// instead of multiplexing over a single HTTP/2 connection on high-RTT links.
    h1: Client,
    /// Auto-negotiated HTTP/2 + HTTP/1.1 client for tiny checksums/manifests & single-stream fallback.
    auto: Client,
}

impl ToolClients {
    fn build(proxy_url: Option<&str>) -> CoreResult<Self> {
        let build_one = |h1_only: bool| -> CoreResult<Client> {
            let mut b = Client::builder()
                .user_agent(format!("BoltDL/{}", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(12))
                .read_timeout(Duration::from_secs(20))
                .pool_max_idle_per_host(16)
                .tcp_nodelay(true);
            if h1_only {
                b = b.http1_only();
            }
            if let Some(raw) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
                let proxy = Proxy::all(raw)
                    .map_err(|e| CoreError::InvalidUrl(format!("Invalid proxy: {e}")))?;
                b = b.proxy(proxy);
            }
            Ok(b.build()?)
        };
        Ok(Self {
            h1: build_one(true)?,
            auto: build_one(false)?,
        })
    }
}

fn has_proxy(proxy_url: Option<&str>) -> bool {
    proxy_url.map(str::trim).is_some_and(|s| !s.is_empty())
}

fn apply_github_mirror(url: &str, mirror_prefix: Option<&str>) -> String {
    let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) else {
        return url.to_string();
    };
    if !url.starts_with("https://github.com/") {
        return url.to_string();
    }
    let normalized = if prefix.ends_with('/') {
        prefix.to_string()
    } else {
        format!("{prefix}/")
    };
    format!("{normalized}{url}")
}

fn push_unique(out: &mut Vec<String>, url: String) {
    if !url.is_empty() && !out.iter().any(|existing| existing == &url) {
        out.push(url);
    }
}

/// Builds a prioritized list of candidate URLs for a GitHub release asset.
/// When a custom proxy is configured, prefers direct GitHub (plus any explicit user mirror).
/// Otherwise races direct GitHub alongside reliable built-in mirrors so downloads are fast globally.
fn build_github_candidates(
    raw_url: &str,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        push_unique(&mut urls, apply_github_mirror(raw_url, Some(prefix)));
    }
    push_unique(&mut urls, raw_url.to_string());
    if !has_proxy(proxy_url) {
        for &m in BUILTIN_GITHUB_MIRRORS {
            push_unique(&mut urls, apply_github_mirror(raw_url, Some(m)));
        }
    }
    urls
}

/// Parses a standard `sha256sum` / `SHA2-256SUMS` manifest (or single-hash file) and extracts
/// the 64-hex SHA-256 digest matching `target_filename`.
pub fn parse_sha256_manifest(text: &str, target_filename: &str) -> Option<String> {
    let target_lower = target_filename.trim().to_ascii_lowercase();
    let mut single_hash: Option<String> = None;
    let mut non_empty_lines = 0usize;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        non_empty_lines += 1;
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        if !is_sha256_hex(hash) {
            continue;
        }
        if let Some(name_raw) = parts.next() {
            let name = name_raw
                .trim_start_matches('*')
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(name_raw)
                .to_ascii_lowercase();
            if name == target_lower {
                return Some(hash.to_ascii_lowercase());
            }
        } else {
            single_hash = Some(hash.to_ascii_lowercase());
        }
    }

    if non_empty_lines == 1 {
        return single_hash;
    }
    None
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Parses total size from `Content-Range: bytes start-end/total`.
pub fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total_str) = header_val.trim().rsplit_once('/')?;
    if total_str == "*" {
        return None;
    }
    total_str.trim().parse::<u64>().ok().filter(|&n| n > 0)
}

#[derive(Default)]
struct ComponentSlot {
    downloaded: u64,
    total: u64,
    done: bool,
}

struct ProgressState {
    slots: [ComponentSlot; 2], // 0: yt-dlp, 1: ffmpeg
    last_emit: Instant,
    last_sample_at: Instant,
    last_sample_bytes: u64,
    speed_bps: u64,
    active_label: &'static str,
}

struct AggregateProgress {
    state: Mutex<ProgressState>,
    callback: Mutex<Box<dyn FnMut(ToolInstallProgress) + Send>>,
}

impl AggregateProgress {
    fn new(on_progress: impl FnMut(ToolInstallProgress) + Send + 'static) -> Arc<Self> {
        let now = Instant::now();
        Arc::new(Self {
            state: Mutex::new(ProgressState {
                slots: [ComponentSlot::default(), ComponentSlot::default()],
                last_emit: now.checked_sub(Duration::from_secs(1)).unwrap_or(now),
                last_sample_at: now,
                last_sample_bytes: 0,
                speed_bps: 0,
                active_label: "tools",
            }),
            callback: Mutex::new(Box::new(on_progress)),
        })
    }

    fn set_slot_estimate(&self, slot: usize, label: &'static str, est_total: u64) {
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.slots.get_mut(slot) {
            if s.total == 0 {
                s.total = est_total;
            }
        }
        st.active_label = label;
    }

    fn set_slot_total(&self, slot: usize, label: &'static str, total: u64) {
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.slots.get_mut(slot) {
            s.total = total;
            s.downloaded = 0;
        }
        st.active_label = label;
        drop(st);
        self.emit(false);
    }

    fn reset_slot_downloaded(&self, slot: usize) {
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.slots.get_mut(slot) {
            s.downloaded = 0;
        }
        drop(st);
        self.emit(false);
    }

    fn add_slot_bytes(&self, slot: usize, delta: u64) {
        if delta == 0 {
            return;
        }
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.slots.get_mut(slot) {
            s.downloaded = s.downloaded.saturating_add(delta);
            if s.total > 0 && s.downloaded > s.total {
                s.downloaded = s.total;
            }
        }
        drop(st);
        self.emit(false);
    }

    fn mark_slot_done(&self, slot: usize) {
        let mut st = self.state.lock().unwrap();
        if let Some(s) = st.slots.get_mut(slot) {
            s.done = true;
            if s.total > 0 {
                s.downloaded = s.total;
            }
        }
        drop(st);
        self.emit(true);
    }

    fn emit(&self, force: bool) {
        let progress = {
            let mut st = self.state.lock().unwrap();
            let now = Instant::now();
            if !force && now.duration_since(st.last_emit) < Duration::from_millis(120) {
                return;
            }
            st.last_emit = now;

            let downloaded: u64 = st.slots.iter().map(|s| s.downloaded).sum();
            let total: u64 = st.slots.iter().map(|s| s.total).sum();

            let dt = now.duration_since(st.last_sample_at).as_secs_f64();
            if dt >= 0.25 {
                let diff = downloaded.saturating_sub(st.last_sample_bytes);
                let inst = (diff as f64 / dt) as u64;
                st.speed_bps = if st.speed_bps == 0 {
                    inst
                } else {
                    ((st.speed_bps as f64 * 0.45) + (inst as f64 * 0.55)) as u64
                };
                st.last_sample_at = now;
                st.last_sample_bytes = downloaded;
            }

            let percent = if total > 0 {
                ((downloaded as f64 / total as f64) * 98.0).round() as u8
            } else {
                5
            }
            .clamp(1, 99);

            ToolInstallProgress {
                component: st.active_label,
                message: format!("Installing {}...", st.active_label),
                percent,
                downloaded_bytes: downloaded,
                total_bytes: total,
                speed_bps: st.speed_bps,
            }
        };

        if let Ok(mut cb) = self.callback.lock() {
            cb(progress);
        }
    }
}

#[derive(Clone)]
struct ProgressHook {
    agg: Arc<AggregateProgress>,
    slot: usize,
    label: &'static str,
}

impl ProgressHook {
    fn set_total(&self, total: u64) {
        self.agg.set_slot_total(self.slot, self.label, total);
    }

    fn reset(&self) {
        self.agg.reset_slot_downloaded(self.slot);
    }

    fn add(&self, delta: u64) {
        self.agg.add_slot_bytes(self.slot, delta);
    }
}

struct ProbeResult {
    candidate_index: usize,
    final_url: String,
    total_size: Option<u64>,
    supports_range: bool,
    initial_bytes: Vec<u8>,
}

async fn probe_single_candidate(
    client: Client,
    idx: usize,
    url: String,
) -> CoreResult<ProbeResult> {
    let range_hdr = format!("bytes=0-{}", TOOL_PROBE_BYTES - 1);
    let fut = async {
        let mut resp = client.get(&url).header(RANGE, range_hdr).send().await?;
        let status = resp.status();
        if status != StatusCode::PARTIAL_CONTENT && !status.is_success() {
            return Err(CoreError::HttpStatus {
                status: status.as_u16(),
                url: resp.url().to_string(),
                retry_after_secs: None,
            });
        }
        let final_url = resp.url().to_string();
        let (supports_range, total_size) = if status == StatusCode::PARTIAL_CONTENT {
            let total = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_content_range_total);
            (total.is_some(), total)
        } else {
            let total = resp
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&n| n > 0);
            (false, total)
        };

        // Read up to TOOL_PROBE_BYTES to measure genuine transfer throughput (not just TTFB).
        let cap = if supports_range {
            TOOL_PROBE_BYTES as usize
        } else {
            total_size
                .map(|t| t.min(TOOL_PROBE_BYTES) as usize)
                .unwrap_or(TOOL_PROBE_BYTES as usize)
        };
        let mut initial_bytes = Vec::with_capacity(cap);
        while initial_bytes.len() < cap {
            match resp.chunk().await? {
                Some(chunk) => {
                    let take = chunk.len().min(cap - initial_bytes.len());
                    initial_bytes.extend_from_slice(&chunk[..take]);
                    if !supports_range && initial_bytes.len() >= cap {
                        // Server ignored Range and started sending the full body; we know it's fast.
                        break;
                    }
                }
                None => break,
            }
        }
        if initial_bytes.is_empty() {
            return Err(CoreError::Protocol(format!("Empty probe response from {url}")));
        }

        Ok(ProbeResult {
            candidate_index: idx,
            final_url,
            total_size,
            supports_range,
            initial_bytes,
        })
    };

    tokio::time::timeout(TOOL_PROBE_TIMEOUT, fut)
        .await
        .map_err(|_| CoreError::Protocol(format!("Probe timed out for {url}")))?
}

/// Races a 256 KiB real-data probe across all candidate URLs simultaneously.
/// The first candidate to complete transferring 256 KiB wins immediately and cancels the rest.
async fn race_fastest_candidate(
    clients: &ToolClients,
    candidates: &[String],
) -> CoreResult<ProbeResult> {
    if candidates.is_empty() {
        return Err(CoreError::Protocol("No download candidates provided".to_string()));
    }
    if candidates.len() == 1 {
        return probe_single_candidate(clients.h1.clone(), 0, candidates[0].clone()).await;
    }

    let mut set = JoinSet::new();
    for (idx, url) in candidates.iter().enumerate() {
        let client = clients.h1.clone();
        let u = url.clone();
        set.spawn(async move { probe_single_candidate(client, idx, u).await });
    }

    let mut last_err: Option<CoreError> = None;
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(Ok(probe)) => {
                set.abort_all();
                return Ok(probe);
            }
            Ok(Err(e)) => last_err = Some(e),
            Err(e) => last_err = Some(CoreError::Protocol(format!("Probe task failed: {e}"))),
        }
    }

    Err(last_err.unwrap_or_else(|| CoreError::Protocol("All download mirrors failed".to_string())))
}

/// Downloads `[initial_bytes.len() .. total_size)` in parallel across up to `TOOL_PARALLEL_CONNS`
/// independent HTTP/1.1 TCP connections using BoltDL's `DynamicScheduler` work-stealing engine.
async fn download_parallel_range(
    client: &Client,
    url: &str,
    tmp_path: &Path,
    total_size: u64,
    initial_bytes: &[u8],
    progress: Option<&ProgressHook>,
) -> CoreResult<()> {
    let pos_file = PositionalFile::open_or_create(tmp_path, Some(total_size), true)?;
    let init_len = initial_bytes.len() as u64;
    if init_len > 0 {
        pos_file.write_all_at(0, initial_bytes)?;
        if let Some(p) = progress {
            p.add(init_len);
        }
    }
    if init_len >= total_size {
        return Ok(());
    }

    let remaining = total_size - init_len;
    let max_by_size = (remaining / TOOL_MIN_SPLIT_BYTES).max(1) as usize;
    let worker_count = TOOL_PARALLEL_CONNS.min(max_by_size).max(1);
    let chunk_size = remaining / worker_count as u64;

    let mut initial_segments = Vec::with_capacity(worker_count);
    let mut offset = init_len;
    for id in 0..worker_count {
        let end = if id + 1 == worker_count {
            total_size
        } else {
            let raw = offset + chunk_size;
            let aligned = (raw / TOOL_PAGE_ALIGN) * TOOL_PAGE_ALIGN;
            if aligned > offset && aligned < total_size {
                aligned
            } else {
                raw
            }
        };
        initial_segments.push(SegmentProgress {
            id,
            start: offset,
            end,
            downloaded: 0,
            active: false,
        });
        offset = end;
    }

    let scheduler = Arc::new(DynamicScheduler::from_saved(
        &initial_segments,
        TOOL_MIN_SPLIT_BYTES,
    ));
    let abort_flag = Arc::new(AtomicBool::new(false));
    let first_err: Arc<Mutex<Option<CoreError>>> = Arc::new(Mutex::new(None));
    let total_retries = Arc::new(AtomicU64::new(0));
    let max_global_retries = (worker_count * TOOL_MAX_WORKER_RETRIES) as u64;

    let mut set = JoinSet::new();
    for _ in 0..worker_count {
        let cli = client.clone();
        let target_url = url.to_string();
        let file = pos_file.clone();
        let sched = scheduler.clone();
        let abort = abort_flag.clone();
        let err_slot = first_err.clone();
        let retries = total_retries.clone();
        let hook = progress.cloned();

        set.spawn(async move {
            loop {
                if abort.load(Ordering::Acquire) {
                    return;
                }
                let Some(seg) = sched.acquire_work() else {
                    if sched.is_all_done() {
                        return;
                    }
                    tokio::select! {
                        _ = sched.notify.notified() => continue,
                        _ = tokio::time::sleep(Duration::from_millis(200)) => continue,
                    }
                };

                let (start, end) = seg.current_range();
                if start >= end {
                    sched.release_work(&seg, false);
                    continue;
                }

                let range_val = format!("bytes={}-{}", start, end - 1);
                let send_res = cli.get(&target_url).header(RANGE, range_val).send().await;
                let mut resp = match send_res {
                    Ok(r) if r.status() == StatusCode::PARTIAL_CONTENT => r,
                    Ok(r) => {
                        let code = r.status().as_u16();
                        sched.release_work(&seg, true);
                        let n = retries.fetch_add(1, Ordering::AcqRel) + 1;
                        if n > max_global_retries || code == 404 || code == 410 {
                            let mut g = err_slot.lock().unwrap();
                            if g.is_none() {
                                *g = Some(CoreError::HttpStatus {
                                    status: code,
                                    url: target_url.clone(),
                                    retry_after_secs: None,
                                });
                            }
                            abort.store(true, Ordering::Release);
                            sched.notify.notify_waiters();
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                    Err(e) => {
                        sched.release_work(&seg, true);
                        let n = retries.fetch_add(1, Ordering::AcqRel) + 1;
                        if n > max_global_retries {
                            let mut g = err_slot.lock().unwrap();
                            if g.is_none() {
                                *g = Some(CoreError::Http(e));
                            }
                            abort.store(true, Ordering::Release);
                            sched.notify.notify_waiters();
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        continue;
                    }
                };

                let mut window_start = Instant::now();
                let mut window_bytes = 0u64;
                let mut worker_failed = false;

                loop {
                    if abort.load(Ordering::Acquire) {
                        sched.release_work(&seg, true);
                        return;
                    }
                    let (cur, cur_end) = seg.current_range();
                    if cur >= cur_end {
                        break;
                    }

                    let next_chunk =
                        tokio::time::timeout(Duration::from_secs(12), resp.chunk()).await;
                    match next_chunk {
                        Ok(Ok(Some(chunk))) => {
                            if chunk.is_empty() {
                                continue;
                            }
                            let Some((write_off, take)) = seg.claim(chunk.len()) else {
                                break;
                            };
                            if let Err(io_err) = file.write_all_at(write_off, &chunk[..take]) {
                                let _ = seg.discard_unflushed();
                                sched.release_work(&seg, true);
                                let mut g = err_slot.lock().unwrap();
                                if g.is_none() {
                                    *g = Some(CoreError::Io(io_err));
                                }
                                abort.store(true, Ordering::Release);
                                sched.notify.notify_waiters();
                                return;
                            }
                            seg.commit_flushed(take as u64);
                            window_bytes += take as u64;
                            if let Some(ref h) = hook {
                                h.add(take as u64);
                            }

                            // Reconnect stalled TCP connections so fresh sockets or peers take over.
                            let elapsed = window_start.elapsed();
                            if elapsed >= TOOL_STALL_WINDOW {
                                let bps = window_bytes as f64 / elapsed.as_secs_f64();
                                if bps < TOOL_STALL_MIN_BPS {
                                    worker_failed = true;
                                    break;
                                }
                                window_start = Instant::now();
                                window_bytes = 0;
                            }
                        }
                        Ok(Ok(None)) => break,
                        Ok(Err(_)) | Err(_) => {
                            worker_failed = true;
                            break;
                        }
                    }
                }

                let (flushed, cur_end) = seg.flushed_range();
                let incomplete = flushed < cur_end;
                sched.release_work(&seg, incomplete);

                if worker_failed && incomplete {
                    let n = retries.fetch_add(1, Ordering::AcqRel) + 1;
                    if n > max_global_retries {
                        let mut g = err_slot.lock().unwrap();
                        if g.is_none() {
                            *g = Some(CoreError::Protocol(format!(
                                "Parallel download stalled/failed for {target_url}"
                            )));
                        }
                        abort.store(true, Ordering::Release);
                        sched.notify.notify_waiters();
                        return;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        });
    }

    while set.join_next().await.is_some() {}

    if let Some(err) = first_err.lock().unwrap().take() {
        return Err(err);
    }
    if !scheduler.is_all_done() {
        return Err(CoreError::Protocol(format!(
            "Incomplete parallel download for {url}"
        )));
    }
    Ok(())
}

async fn download_single_stream(
    client: &Client,
    url: &str,
    tmp_path: &Path,
    expected_sha256: Option<&str>,
    progress: Option<&ProgressHook>,
) -> CoreResult<()> {
    let mut resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(CoreError::HttpStatus {
            status: resp.status().as_u16(),
            url: resp.url().to_string(),
            retry_after_secs: None,
        });
    }
    if let (Some(p), Some(len)) = (progress, resp.content_length()) {
        p.set_total(len);
    }

    let mut file = File::create(tmp_path)?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = resp.chunk().await? {
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        if let Some(p) = progress {
            p.add(chunk.len() as u64);
        }
    }
    file.flush()?;
    drop(file);

    if let Some(expected) = expected_sha256 {
        let digest = hasher.finalize();
        let mut actual_hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut actual_hex, "{b:02x}");
        }
        if !actual_hex.eq_ignore_ascii_case(expected.trim()) {
            return Err(CoreError::Protocol(format!(
                "SHA-256 mismatch for {url}: expected {expected}, got {actual_hex}"
            )));
        }
    }
    Ok(())
}

async fn verify_file_sha256(path: PathBuf, expected: &str, url: &str) -> CoreResult<()> {
    let expected_owned = expected.trim().to_string();
    let url_owned = url.to_string();
    tokio::task::spawn_blocking(move || {
        let actual = compute_sha256(&path)?;
        if !actual.eq_ignore_ascii_case(&expected_owned) {
            return Err(CoreError::Protocol(format!(
                "SHA-256 mismatch for {url_owned}: expected {expected_owned}, got {actual}"
            )));
        }
        Ok(())
    })
    .await
    .map_err(|e| CoreError::Protocol(format!("SHA-256 task failed: {e}")))?
}

/// Downloads a tool artifact from the fastest working candidate URL using parallel HTTP/1.1
/// Range connections (when supported) and verifies SHA-256 integrity before committing `dest`.
async fn download_from_candidates_verified(
    clients: &ToolClients,
    candidates: &[String],
    dest: &Path,
    expected_sha256: Option<&str>,
    progress: Option<&ProgressHook>,
) -> CoreResult<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("boltdl-dl.tmp");
    let _ = fs::remove_file(&tmp);

    // Phase 1: Race a 256 KiB throughput probe across all candidates to pick the fastest source.
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    let mut winner_probe: Option<ProbeResult> = None;
    if let Ok(probe) = race_fastest_candidate(clients, candidates).await {
        order.retain(|&i| i != probe.candidate_index);
        order.insert(0, probe.candidate_index);
        winner_probe = Some(probe);
    }

    let mut last_err: Option<CoreError> = None;

    for (attempt_idx, &cand_idx) in order.iter().enumerate() {
        let cand_url = &candidates[cand_idx];
        let _ = fs::remove_file(&tmp);
        if let Some(p) = progress {
            p.reset();
        }

        let probe_opt = if attempt_idx == 0 {
            winner_probe.take()
        } else {
            probe_single_candidate(clients.h1.clone(), cand_idx, cand_url.clone())
                .await
                .ok()
        };

        let attempt_res: CoreResult<()> = async {
            if let Some(probe) = probe_opt {
                if let Some(total) = probe.total_size {
                    if let Some(p) = progress {
                        p.set_total(total);
                    }
                    if probe.supports_range && total >= TOOL_MIN_PARALLEL_BYTES {
                        download_parallel_range(
                            &clients.h1,
                            &probe.final_url,
                            &tmp,
                            total,
                            &probe.initial_bytes,
                            progress,
                        )
                        .await?;
                        if let Some(expected) = expected_sha256 {
                            verify_file_sha256(tmp.clone(), expected, &probe.final_url).await?;
                        }
                        return Ok(());
                    }
                }
                download_single_stream(
                    &clients.auto,
                    &probe.final_url,
                    &tmp,
                    expected_sha256,
                    progress,
                )
                .await
            } else {
                download_single_stream(&clients.auto, cand_url, &tmp, expected_sha256, progress)
                    .await
            }
        }
        .await;

        match attempt_res {
            Ok(()) => {
                let _ = fs::remove_file(dest);
                fs::rename(&tmp, dest)?;
                return Ok(());
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                last_err = Some(e);
            }
        }
    }

    Err(last_err.unwrap_or_else(|| {
        CoreError::Protocol("Failed to download component from all sources".to_string())
    }))
}

async fn fetch_optional_checksum_from_urls(
    client: &Client,
    urls: &[String],
    target_filename: &str,
) -> Option<String> {
    for url in urls {
        let req = tokio::time::timeout(Duration::from_secs(5), client.get(url).send()).await;
        let Ok(Ok(resp)) = req else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(Ok(text)) = tokio::time::timeout(Duration::from_secs(5), resp.text()).await else {
            continue;
        };
        if let Some(sum) = parse_sha256_manifest(&text, target_filename) {
            return Some(sum);
        }
    }
    None
}

#[cfg(unix)]
fn mark_executable(path: &Path) -> CoreResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn mark_executable(_path: &Path) -> CoreResult<()> {
    Ok(())
}

async fn extract_zip_to_dir(zip_path: &Path, out_dir: &Path) -> CoreResult<()> {
    fs::create_dir_all(out_dir)?;

    #[cfg(windows)]
    let status = {
        let mut cmd = Command::new("tar.exe");
        cmd.arg("-xf").arg(zip_path).arg("-C").arg(out_dir);
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.status().await?
    };

    #[cfg(not(windows))]
    let status = {
        let mut cmd = Command::new("unzip");
        cmd.arg("-o").arg("-q").arg(zip_path).arg("-d").arg(out_dir);
        cmd.status().await?
    };

    if !status.success() {
        return Err(CoreError::Protocol(format!(
            "Failed to extract archive {} (exit {:?})",
            zip_path.display(),
            status.code()
        )));
    }
    Ok(())
}

async fn decompress_gzip_file(gz_path: PathBuf, out_path: PathBuf) -> CoreResult<()> {
    tokio::task::spawn_blocking(move || -> CoreResult<()> {
        let src = File::open(&gz_path)?;
        let mut decoder = GzDecoder::new(BufReader::with_capacity(256 * 1024, src));
        let dst = File::create(&out_path)?;
        let mut writer = BufWriter::with_capacity(256 * 1024, dst);
        io::copy(&mut decoder, &mut writer)?;
        writer.flush()?;
        Ok(())
    })
    .await
    .map_err(|e| CoreError::Protocol(format!("Gzip decompression task failed: {e}")))?
}

fn find_file_recursive(root: &Path, filename: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(filename))
            {
                return Some(path);
            }
        } else if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, filename) {
                return Some(found);
            }
        }
    }
    None
}

fn atomic_install_binary(src: &Path, dest: &Path) -> CoreResult<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let staged = dest.with_extension("staged");
    let _ = fs::remove_file(&staged);
    fs::copy(src, &staged)?;
    mark_executable(&staged)?;
    #[cfg(windows)]
    {
        if dest.exists() {
            let backup = dest.with_extension("old");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(dest, &backup);
        }
    }
    fs::rename(&staged, dest)?;
    Ok(())
}

fn ytdlp_release_asset() -> (&'static str, &'static str) {
    #[cfg(all(windows, target_arch = "aarch64"))]
    {
        (
            "yt-dlp_arm64.exe",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_arm64.exe",
        )
    }
    #[cfg(all(windows, not(target_arch = "aarch64")))]
    {
        (
            "yt-dlp.exe",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe",
        )
    }
    #[cfg(target_os = "macos")]
    {
        (
            "yt-dlp_macos",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos",
        )
    }
    #[cfg(all(not(windows), not(target_os = "macos"), target_arch = "aarch64"))]
    {
        (
            "yt-dlp_linux_aarch64",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux_aarch64",
        )
    }
    #[cfg(all(not(windows), not(target_os = "macos"), not(target_arch = "aarch64")))]
    {
        (
            "yt-dlp_linux",
            "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux",
        )
    }
}

/// Official `eugeneware/ffmpeg-static` `b6.1.1` gzipped single-binary assets with pinned SHA-256
/// digests (19–30 MB instead of 57–206 MB full multi-tool bundles).
fn ffmpeg_static_asset() -> Option<(&'static str, &'static str)> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some((
            "ffmpeg-darwin-arm64.gz",
            "8923876afa8db5585022d7860ec7e589af192f441c56793971276d450ed3bbfa",
        ))
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some((
            "ffmpeg-darwin-x64.gz",
            "929b375c1182d956c51f7ac25e0b2b0411fb01f6f407aa15c9758efeb4242106",
        ))
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        Some((
            "ffmpeg-win32-x64.gz",
            "8883a3dffbd0a16cf4ef95206ea05283f78908dbfb118f73c83f4951dcc06d77",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some((
            "ffmpeg-linux-x64.gz",
            "bfe8a8fc511530457b528c48d77b5737527b504a3797a9bc4866aeca69c2dffa",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some((
            "ffmpeg-linux-arm64.gz",
            "754a678672298bc68156adff58aa7385a592c2b30b1d0ae8750c45c915c4bac0",
        ))
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(windows, target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        None
    }
}

fn deno_release_asset() -> Option<(&'static str, &'static str)> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        Some((
            "deno-x86_64-pc-windows-msvc.zip",
            "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip",
        ))
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        Some((
            "deno-aarch64-apple-darwin.zip",
            "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-apple-darwin.zip",
        ))
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        Some((
            "deno-x86_64-apple-darwin.zip",
            "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-apple-darwin.zip",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some((
            "deno-x86_64-unknown-linux-gnu.zip",
            "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip",
        ))
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        Some((
            "deno-aarch64-unknown-linux-gnu.zip",
            "https://github.com/denoland/deno/releases/latest/download/deno-aarch64-unknown-linux-gnu.zip",
        ))
    }
    #[cfg(not(any(
        all(windows, target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        None
    }
}

async fn resolve_npmmirror_latest_deno_version(client: &Client) -> Option<String> {
    let resp = tokio::time::timeout(
        Duration::from_secs(4),
        client
            .get("https://registry.npmmirror.com/-/binary/deno/")
            .send(),
    )
    .await
    .ok()?
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = tokio::time::timeout(Duration::from_secs(4), resp.text())
        .await
        .ok()?
        .ok()?;
    let entries: serde_json::Value = serde_json::from_str(&text).ok()?;
    let arr = entries.as_array()?;
    arr.iter()
        .rev()
        .filter_map(|e| e.get("name").and_then(|v| v.as_str()))
        .map(|s| s.trim_end_matches('/'))
        .find(|s| s.starts_with('v') && s.len() >= 4)
        .map(ToString::to_string)
}

async fn install_yt_dlp_inner(
    clients: &ToolClients,
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
    progress: Option<&ProgressHook>,
) -> CoreResult<PathBuf> {
    let (asset_name, raw_url) = ytdlp_release_asset();
    let checksum_raw = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
    // Always try direct GitHub first for the tiny 1.6 KB checksum manifest so integrity
    // is anchored to official GitHub even if a faster CDN mirror delivers the binary.
    let mut sum_urls = vec![checksum_raw.to_string()];
    if let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        push_unique(&mut sum_urls, apply_github_mirror(checksum_raw, Some(prefix)));
    }
    if !has_proxy(proxy_url) {
        for &m in BUILTIN_GITHUB_MIRRORS {
            push_unique(&mut sum_urls, apply_github_mirror(checksum_raw, Some(m)));
        }
    }
    let candidates = build_github_candidates(raw_url, proxy_url, mirror_prefix);

    // Fetch SHA2-256SUMS concurrently with downloading so checksum latency adds 0s to wall time.
    let sum_client = clients.auto.clone();
    let sum_task = tokio::spawn(async move {
        fetch_optional_checksum_from_urls(&sum_client, &sum_urls, asset_name).await
    });

    let tools_dir = managed_tools_dir(data_dir);
    fs::create_dir_all(&tools_dir)?;
    let dl_path = tools_dir.join(format!("{asset_name}.download"));
    download_from_candidates_verified(clients, &candidates, &dl_path, None, progress).await?;

    if let Ok(Some(expected)) = sum_task.await {
        if let Err(err) = verify_file_sha256(dl_path.clone(), &expected, raw_url).await {
            let _ = fs::remove_file(&dl_path);
            return Err(err);
        }
    }

    let dest = tools_dir.join(exe_name("yt-dlp"));
    atomic_install_binary(&dl_path, &dest)?;
    let _ = fs::remove_file(&dl_path);
    Ok(dest)
}

pub async fn install_yt_dlp(
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
) -> CoreResult<PathBuf> {
    let clients = ToolClients::build(proxy_url)?;
    install_yt_dlp_inner(&clients, data_dir, proxy_url, mirror_prefix, None).await
}

async fn install_ffmpeg_inner(
    clients: &ToolClients,
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
    progress: Option<&ProgressHook>,
) -> CoreResult<PathBuf> {
    let tools_dir = managed_tools_dir(data_dir);
    fs::create_dir_all(&tools_dir)?;
    let stage_dir = tools_dir.join(".stage-ffmpeg");
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)?;

    let res: CoreResult<PathBuf> = async {
        // Fast primary path: compact gzipped static binary (19–30 MB) from eugeneware/ffmpeg-static,
        // racing official GitHub Releases and npmmirror CDN with pinned SHA-256 verification.
        if let Some((gz_asset, pinned_sha256)) = ffmpeg_static_asset() {
            let gh_url = format!(
                "https://github.com/eugeneware/ffmpeg-static/releases/download/{FFMPEG_STATIC_VERSION}/{gz_asset}"
            );
            let npmmirror_url = format!(
                "https://registry.npmmirror.com/-/binary/ffmpeg-static/{FFMPEG_STATIC_VERSION}/{gz_asset}"
            );
            let mut candidates = Vec::new();
            if let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
                push_unique(&mut candidates, apply_github_mirror(&gh_url, Some(prefix)));
            }
            push_unique(&mut candidates, gh_url.clone());
            push_unique(&mut candidates, npmmirror_url);
            if !has_proxy(proxy_url) {
                for &m in BUILTIN_GITHUB_MIRRORS {
                    push_unique(&mut candidates, apply_github_mirror(&gh_url, Some(m)));
                }
            }

            let gz_path = stage_dir.join(gz_asset);
            if download_from_candidates_verified(
                clients,
                &candidates,
                &gz_path,
                Some(pinned_sha256),
                progress,
            )
            .await
            .is_ok()
            {
                let bin_name = exe_name("ffmpeg");
                let extracted = stage_dir.join(&bin_name);
                decompress_gzip_file(gz_path, extracted.clone()).await?;
                let dest_ffmpeg = tools_dir.join(&bin_name);
                atomic_install_binary(&extracted, &dest_ffmpeg)?;
                return Ok(dest_ffmpeg);
            }
        }

        // Fallback path if ffmpeg-static is unavailable for this arch or unreachable.
        #[cfg(windows)]
        {
            let asset = "ffmpeg-master-latest-win64-gpl.zip";
            let raw_url = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
            let raw_sum = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256";
            let sum_urls = build_github_candidates(raw_sum, proxy_url, mirror_prefix);
            let expected = fetch_optional_checksum_from_urls(&clients.auto, &sum_urls, asset).await;
            let candidates = build_github_candidates(raw_url, proxy_url, mirror_prefix);

            let zip_path = stage_dir.join(asset);
            download_from_candidates_verified(
                clients,
                &candidates,
                &zip_path,
                expected.as_deref(),
                progress,
            )
            .await?;
            let unpack = stage_dir.join("unpack");
            extract_zip_to_dir(&zip_path, &unpack).await?;

            let ffmpeg_bin = find_file_recursive(&unpack, "ffmpeg.exe").ok_or_else(|| {
                CoreError::Protocol("ffmpeg.exe not found inside archive".to_string())
            })?;
            let dest_ffmpeg = tools_dir.join("ffmpeg.exe");
            atomic_install_binary(&ffmpeg_bin, &dest_ffmpeg)?;
            if let Some(ffprobe_bin) = find_file_recursive(&unpack, "ffprobe.exe") {
                let _ = atomic_install_binary(&ffprobe_bin, &tools_dir.join("ffprobe.exe"));
            }
            Ok(dest_ffmpeg)
        }

        #[cfg(target_os = "macos")]
        {
            #[cfg(target_arch = "aarch64")]
            let arch_slug = "arm64";
            #[cfg(not(target_arch = "aarch64"))]
            let arch_slug = "amd64";

            let release_url = format!(
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/{arch_slug}/release/ffmpeg.zip"
            );
            let snapshot_url = format!(
                "https://ffmpeg.martin-riedl.de/redirect/latest/macos/{arch_slug}/snapshot/ffmpeg.zip"
            );
            let candidates = vec![release_url, snapshot_url];

            let zip_path = stage_dir.join("ffmpeg.zip");
            download_from_candidates_verified(clients, &candidates, &zip_path, None, progress)
                .await?;
            let unpack = stage_dir.join("unpack");
            extract_zip_to_dir(&zip_path, &unpack).await?;

            let ffmpeg_bin = find_file_recursive(&unpack, "ffmpeg").ok_or_else(|| {
                CoreError::Protocol("ffmpeg binary not found inside archive".to_string())
            })?;
            let dest_ffmpeg = tools_dir.join("ffmpeg");
            atomic_install_binary(&ffmpeg_bin, &dest_ffmpeg)?;
            Ok(dest_ffmpeg)
        }

        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            Err(CoreError::Protocol(
                "Please install ffmpeg via your Linux package manager (e.g. apt/pacman/dnf)."
                    .to_string(),
            ))
        }
    }
    .await;

    let _ = fs::remove_dir_all(&stage_dir);
    res
}

pub async fn install_ffmpeg(
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
) -> CoreResult<PathBuf> {
    let clients = ToolClients::build(proxy_url)?;
    install_ffmpeg_inner(&clients, data_dir, proxy_url, mirror_prefix, None).await
}

async fn install_deno_inner(
    clients: &ToolClients,
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
) -> CoreResult<PathBuf> {
    let Some((asset_name, raw_url)) = deno_release_asset() else {
        return Err(CoreError::Protocol(
            "No prebuilt Deno binary for this architecture".to_string(),
        ));
    };

    let npm_ver = resolve_npmmirror_latest_deno_version(&clients.auto).await;
    let mut candidates = Vec::new();
    if let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        push_unique(&mut candidates, apply_github_mirror(raw_url, Some(prefix)));
    }
    if let Some(ref ver) = npm_ver {
        // Match exact version across both npmmirror and GitHub so checksums always align.
        let pinned_gh = format!("https://github.com/denoland/deno/releases/download/{ver}/{asset_name}");
        let npm_url = format!("https://registry.npmmirror.com/-/binary/deno/{ver}/{asset_name}");
        push_unique(&mut candidates, pinned_gh);
        push_unique(&mut candidates, npm_url);
    } else {
        push_unique(&mut candidates, raw_url.to_string());
    }
    if !has_proxy(proxy_url) {
        for &m in BUILTIN_GITHUB_MIRRORS {
            push_unique(&mut candidates, apply_github_mirror(raw_url, Some(m)));
        }
    }

    let sum_raw = match npm_ver.as_deref() {
        Some(ver) => format!(
            "https://github.com/denoland/deno/releases/download/{ver}/{asset_name}.sha256sum"
        ),
        None => format!("{raw_url}.sha256sum"),
    };
    let mut sum_urls = vec![sum_raw.clone()];
    if let Some(prefix) = mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        push_unique(&mut sum_urls, apply_github_mirror(&sum_raw, Some(prefix)));
    }
    if !has_proxy(proxy_url) {
        for &m in BUILTIN_GITHUB_MIRRORS {
            push_unique(&mut sum_urls, apply_github_mirror(&sum_raw, Some(m)));
        }
    }
    let expected = fetch_optional_checksum_from_urls(&clients.auto, &sum_urls, asset_name).await;

    let tools_dir = managed_tools_dir(data_dir);
    fs::create_dir_all(&tools_dir)?;
    let stage_dir = tools_dir.join(".stage-deno");
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)?;

    let res: CoreResult<PathBuf> = async {
        let zip_path = stage_dir.join(asset_name);
        download_from_candidates_verified(
            clients,
            &candidates,
            &zip_path,
            expected.as_deref(),
            None,
        )
        .await?;
        let unpack = stage_dir.join("unpack");
        extract_zip_to_dir(&zip_path, &unpack).await?;

        let bin_name = exe_name("deno");
        let deno_bin = find_file_recursive(&unpack, &bin_name).ok_or_else(|| {
            CoreError::Protocol(format!("{bin_name} not found inside Deno archive"))
        })?;
        let dest = tools_dir.join(&bin_name);
        atomic_install_binary(&deno_bin, &dest)?;
        Ok(dest)
    }
    .await;

    let _ = fs::remove_dir_all(&stage_dir);
    res
}

pub async fn install_deno(
    data_dir: &Path,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
) -> CoreResult<PathBuf> {
    let clients = ToolClients::build(proxy_url)?;
    install_deno_inner(&clients, data_dir, proxy_url, mirror_prefix).await
}

/// Ensures required media tools (`yt-dlp` and `ffmpeg`) are available, plus optional `deno`.
/// Downloads missing components **in parallel** using multi-connection HTTP/1.1 Range transfers
/// and automatic fastest-mirror racing. Optional `deno` never blocks readiness or fails installation.
pub async fn ensure_media_tools(
    data_dir: &Path,
    prefer_system: bool,
    proxy_url: Option<&str>,
    mirror_prefix: Option<&str>,
    force_update: bool,
    on_progress: impl FnMut(ToolInstallProgress) + Send + 'static,
) -> CoreResult<MediaToolsStatus> {
    let status = detect_media_tools(data_dir, prefer_system);
    let need_ytdlp = force_update || status.yt_dlp.is_none();
    let need_ffmpeg = status.ffmpeg.is_none();
    let need_deno = status.deno.is_none();

    if !need_ytdlp && !need_ffmpeg && !need_deno {
        let mut cb = on_progress;
        cb(ToolInstallProgress {
            component: "done",
            message: "Media tools ready".to_string(),
            percent: 100,
            downloaded_bytes: 0,
            total_bytes: 0,
            speed_bps: 0,
        });
        return Ok(status);
    }

    let clients = ToolClients::build(proxy_url)?;
    let agg = AggregateProgress::new(on_progress);

    // Pre-seed approximate totals so the progress percentage rises smoothly without dropping
    // backward when the faster component (ffmpeg) finishes before yt-dlp completes its probe.
    if need_ytdlp {
        #[cfg(windows)]
        let est_ytdlp = 24 * 1024 * 1024;
        #[cfg(not(windows))]
        let est_ytdlp = 38 * 1024 * 1024;
        agg.set_slot_estimate(0, "yt-dlp", est_ytdlp);
    }
    if need_ffmpeg {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let est_ffmpeg = 19 * 1024 * 1024;
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        let est_ffmpeg = 29 * 1024 * 1024;
        agg.set_slot_estimate(1, "ffmpeg", est_ffmpeg);
    }

    // Emit initial installing progress immediately so UI gives instant feedback.
    agg.emit(true);

    // Spawn optional Deno download concurrently so it finishes alongside yt-dlp/ffmpeg
    // without adding any critical-path delay.
    let deno_handle = if need_deno {
        let cli = clients.clone();
        let dd = data_dir.to_path_buf();
        let px = proxy_url.map(ToString::to_string);
        let mr = mirror_prefix.map(ToString::to_string);
        Some(tokio::spawn(async move {
            let _ = install_deno_inner(&cli, &dd, px.as_deref(), mr.as_deref()).await;
        }))
    } else {
        None
    };

    let ytdlp_fut = async {
        if need_ytdlp {
            let hook = ProgressHook {
                agg: agg.clone(),
                slot: 0,
                label: "yt-dlp",
            };
            install_yt_dlp_inner(&clients, data_dir, proxy_url, mirror_prefix, Some(&hook)).await?;
            agg.mark_slot_done(0);
        }
        Ok::<(), CoreError>(())
    };

    let ffmpeg_fut = async {
        if need_ffmpeg {
            let hook = ProgressHook {
                agg: agg.clone(),
                slot: 1,
                label: "ffmpeg",
            };
            install_ffmpeg_inner(&clients, data_dir, proxy_url, mirror_prefix, Some(&hook)).await?;
            agg.mark_slot_done(1);
        }
        Ok::<(), CoreError>(())
    };

    tokio::try_join!(ytdlp_fut, ffmpeg_fut)?;

    // Give optional Deno a brief grace window if it is almost done; otherwise let it finish
    // quietly in the background without blocking readiness.
    if let Some(handle) = deno_handle {
        let _ = tokio::time::timeout(Duration::from_secs(3), handle).await;
    }

    let final_status = detect_media_tools(data_dir, prefer_system);
    if !final_status.is_ready() {
        return Err(CoreError::Protocol(
            "Media tools (yt-dlp / ffmpeg) are not ready after installation.".to_string(),
        ));
    }

    if let Ok(mut cb) = agg.callback.lock() {
        let st = agg.state.lock().unwrap();
        let downloaded: u64 = st.slots.iter().map(|s| s.downloaded).sum();
        let total: u64 = st.slots.iter().map(|s| s.total).sum::<u64>().max(downloaded);
        cb(ToolInstallProgress {
            component: "done",
            message: "Media tools ready".to_string(),
            percent: 100,
            downloaded_bytes: downloaded,
            total_bytes: total,
            speed_bps: 0,
        });
    }
    Ok(final_status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sha256_manifest_formats() {
        let sums = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  yt-dlp.exe
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *yt-dlp_macos
";
        assert_eq!(
            parse_sha256_manifest(sums, "yt-dlp.exe").as_deref(),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            parse_sha256_manifest(sums, "yt-dlp_macos").as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(parse_sha256_manifest(sums, "missing.zip"), None);

        // Single bare hash file
        let bare = "ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789\n";
        assert_eq!(
            parse_sha256_manifest(bare, "ffmpeg.zip").as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
    }

    #[test]
    fn test_apply_github_mirror() {
        assert_eq!(
            apply_github_mirror("https://github.com/yt-dlp/yt-dlp/releases/latest", None),
            "https://github.com/yt-dlp/yt-dlp/releases/latest"
        );
        assert_eq!(
            apply_github_mirror(
                "https://github.com/yt-dlp/yt-dlp/releases/latest",
                Some("https://ghproxy.net")
            ),
            "https://ghproxy.net/https://github.com/yt-dlp/yt-dlp/releases/latest"
        );
        // Non-GitHub URLs are not rewritten.
        assert_eq!(
            apply_github_mirror(
                "https://registry.npmmirror.com/-/binary/ffmpeg-static/b6.1.1/ffmpeg-darwin-arm64.gz",
                Some("https://ghproxy.net")
            ),
            "https://registry.npmmirror.com/-/binary/ffmpeg-static/b6.1.1/ffmpeg-darwin-arm64.gz"
        );
    }

    #[test]
    fn test_parse_content_range_total() {
        assert_eq!(parse_content_range_total("bytes 0-262143/37491008"), Some(37491008));
        assert_eq!(parse_content_range_total("bytes 0-0/28623086"), Some(28623086));
        assert_eq!(parse_content_range_total("bytes 0-100/*"), None);
        assert_eq!(parse_content_range_total("invalid"), None);
    }

    #[test]
    fn test_build_github_candidates_respects_proxy_and_custom_mirror() {
        let raw = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos";
        let no_proxy = build_github_candidates(raw, None, None);
        assert_eq!(no_proxy[0], raw);
        assert!(no_proxy.len() > 1, "should include built-in mirrors when no proxy is set");

        let with_proxy = build_github_candidates(raw, Some("http://127.0.0.1:7890"), None);
        assert_eq!(with_proxy, vec![raw.to_string()]);

        let with_custom = build_github_candidates(raw, None, Some("https://my.mirror"));
        assert_eq!(
            with_custom[0],
            format!("https://my.mirror/{raw}")
        );
        assert_eq!(with_custom[1], raw);
    }
}
