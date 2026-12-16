use crate::media::{
    cleanup_stale_temp_cookies, probe_media as run_media_probe, run_media_download,
    MediaDownloadParams, MediaEvent, MediaProbeResult,
};
use crate::model::{
    now_unix_secs, AppConfig, BtPhase, CoreError, CoreResult, DownloadRequest, DownloadTask,
    EngineEvent, EngineSnapshot, EphemeralCookie, MediaPhase, SegmentProgress, TaskId, TaskKind,
    TaskStatus, ThemeMode,
};
use crate::probe::{
    apply_custom_headers, is_huggingface_auth_host, is_huggingface_host, is_local_torrent_file,
    open_initial_stream_with_options, parse_curl_command, parse_download_inputs,
    resolve_download_input, sanitize_filename, should_use_media_engine, status_error,
    validate_http_url, ResolvedInput,
};
use crate::scheduler::{DynamicScheduler, SegmentHandle};
use crate::storage::{
    check_disk_space, compute_sha256, deduplicate_path_with_reserved, default_data_dir,
    part_path_for, PositionalFile,
};
use crate::store::{PartResumeMeta, PersistedState, StateStore};
use crate::tools::{
    detect_media_tools, ensure_media_tools, MediaToolsInstallState, MediaToolsStatus,
    ToolInstallProgress,
};
use crate::torrent::{
    detach_torrent, inspect_local_torrent_file, inspect_torrent_bytes, resolve_magnet_metadata,
    resolve_torrent_paths, start_torrent_from_bytes, BtRuntime,
};
use reqwest::header::{IF_RANGE, RANGE};
use reqwest::{Client, Proxy, Response, StatusCode};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Notify};

const USER_AGENT: &str = "BoltDL/0.2 (Fast Native Rust Downloader)";
const WRITE_BUFFER_BYTES: usize = 512 * 1024; // 512 KiB per-buffer ping-pong double buffering
const MAX_SEGMENT_RETRIES: usize = 8;
const CHUNK_IDLE_TIMEOUT: Duration = Duration::from_secs(25);
const STALL_CHECK_WINDOW: Duration = Duration::from_secs(8);
const STALL_MIN_BPS: f64 = 4096.0; // < 4 KiB/s unthrottled for 8s triggers fresh reconnect

/// Estimate remaining seconds without panicking when speed is zero.
fn estimate_eta_secs(total_bytes: u64, downloaded_bytes: u64, speed_bps: u64) -> Option<u64> {
    total_bytes
        .saturating_sub(downloaded_bytes)
        .checked_div(speed_bps)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseDecision {
    Minimize,
    QuitDirectly,
    ConfirmQuit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Pause,
    Cancel,
}

struct TaskControl {
    stop_flag: AtomicBool,
    stop_reason: Mutex<Option<StopReason>>,
    notify: Notify,
    done_notify: Notify,
    finished: AtomicBool,
    bytes_counter: AtomicU64,
    scheduler: Mutex<Option<Arc<DynamicScheduler>>>,
}

impl TaskControl {
    fn new(initial_bytes: u64) -> Self {
        Self {
            stop_flag: AtomicBool::new(false),
            stop_reason: Mutex::new(None),
            notify: Notify::new(),
            done_notify: Notify::new(),
            finished: AtomicBool::new(false),
            bytes_counter: AtomicU64::new(initial_bytes),
            scheduler: Mutex::new(None),
        }
    }

    fn request_stop(&self, reason: StopReason) {
        *self.stop_reason.lock().unwrap() = Some(reason);
        self.stop_flag.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    fn is_stopped(&self) -> bool {
        self.stop_flag.load(Ordering::Acquire)
    }

    async fn stopped(&self) {
        let notified = self.notify.notified();
        if !self.is_stopped() {
            notified.await;
        }
    }

    fn reason(&self) -> Option<StopReason> {
        *self.stop_reason.lock().unwrap()
    }

    fn mark_finished(&self) {
        self.finished.store(true, Ordering::Release);
        self.done_notify.notify_waiters();
    }
}

struct RateLimiter {
    limit_bps: AtomicU64,
    state: Mutex<(Instant, f64)>,
    changed: Notify,
}

impl RateLimiter {
    fn new(limit_bps: u64) -> Self {
        Self {
            limit_bps: AtomicU64::new(limit_bps),
            state: Mutex::new((Instant::now(), limit_bps as f64)),
            changed: Notify::new(),
        }
    }

    fn is_limited(&self) -> bool {
        self.limit_bps.load(Ordering::Acquire) > 0
    }

    fn set_limit(&self, bps: u64) {
        self.limit_bps.store(bps, Ordering::Release);
        {
            let mut st = self.state.lock().unwrap();
            *st = (Instant::now(), (bps / 4) as f64);
        }
        self.changed.notify_waiters();
    }

    async fn acquire(&self, mut remaining_bytes: usize, ctrl: &TaskControl) {
        while remaining_bytes > 0 && !ctrl.is_stopped() {
            let limit = self.limit_bps.load(Ordering::Acquire);
            if limit == 0 {
                return;
            }
            // Acquire in bounded slices so low limits never stall a socket past TCP read_timeout.
            let step_max = ((limit / 2) as usize).clamp(4096, 64 * 1024);
            let chunk = remaining_bytes.min(step_max);
            remaining_bytes -= chunk;

            let wait = {
                let mut st = self.state.lock().unwrap();
                let now = Instant::now();
                let elapsed = now.duration_since(st.0).as_secs_f64();
                st.0 = now;
                let cap = (limit as f64 * 0.5).max(chunk as f64);
                st.1 = (st.1 + elapsed * limit as f64).min(cap);
                st.1 -= chunk as f64;
                if st.1 < 0.0 {
                    Duration::from_secs_f64((-st.1) / limit as f64).min(Duration::from_secs(2))
                } else {
                    Duration::ZERO
                }
            };

            if !wait.is_zero() {
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    _ = self.changed.notified() => {}
                    _ = ctrl.stopped() => return,
                }
            }
        }
    }
}

struct HttpClients {
    /// Dedicated HTTP/1.1 client for multi-segment parallel TCP Range downloads.
    h1: Client,
    /// HTTP/2 + HTTP/1.1 client for single-stream fallback downloads.
    auto: Client,
}

impl HttpClients {
    fn build(proxy_url: Option<&str>) -> CoreResult<Self> {
        let build_one = |h1_only: bool| -> CoreResult<Client> {
            let mut b = Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(30))
                .pool_max_idle_per_host(32)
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

// ---------- Ping-Pong Double-Buffered Disk Writer ----------

struct InFlightWrite {
    len: u64,
    handle: tokio::task::JoinHandle<std::io::Result<Vec<u8>>>,
}

struct DoubleBufferWriter {
    file: PositionalFile,
    fill_buf: Vec<u8>,
    spare_buf: Vec<u8>,
    fill_offset: u64,
    in_flight: Option<InFlightWrite>,
}

impl DoubleBufferWriter {
    fn new(file: PositionalFile) -> Self {
        Self {
            file,
            fill_buf: Vec::with_capacity(WRITE_BUFFER_BYTES),
            spare_buf: Vec::with_capacity(WRITE_BUFFER_BYTES),
            fill_offset: 0,
            in_flight: None,
        }
    }

    async fn push(
        &mut self,
        offset: u64,
        data: &[u8],
        mut on_flushed: impl FnMut(u64),
    ) -> CoreResult<()> {
        if data.is_empty() {
            return Ok(());
        }
        if !self.fill_buf.is_empty() && self.fill_offset + self.fill_buf.len() as u64 != offset {
            self.flush_current(&mut on_flushed).await?;
        }
        if self.fill_buf.is_empty() {
            self.fill_offset = offset;
        }
        self.fill_buf.extend_from_slice(data);
        if self.fill_buf.len() >= WRITE_BUFFER_BYTES {
            self.flush_current(&mut on_flushed).await?;
        }
        Ok(())
    }

    async fn flush_current(&mut self, on_flushed: &mut impl FnMut(u64)) -> CoreResult<()> {
        if self.fill_buf.is_empty() {
            return Ok(());
        }
        if let Some(prev) = self.in_flight.take() {
            let mut recycled = prev
                .handle
                .await
                .map_err(|e| CoreError::State(e.to_string()))??;
            on_flushed(prev.len);
            recycled.clear();
            self.spare_buf = recycled;
        }

        let mut next_fill = std::mem::take(&mut self.spare_buf);
        if next_fill.capacity() < WRITE_BUFFER_BYTES {
            next_fill.reserve(WRITE_BUFFER_BYTES - next_fill.capacity());
        }
        let to_write = std::mem::replace(&mut self.fill_buf, next_fill);
        let len = to_write.len() as u64;
        let off = self.fill_offset;
        let f = self.file.clone();

        let handle = tokio::task::spawn_blocking(move || {
            f.write_all_at(off, &to_write)?;
            Ok(to_write)
        });
        self.in_flight = Some(InFlightWrite { len, handle });
        Ok(())
    }

    async fn finish(&mut self, mut on_flushed: impl FnMut(u64)) -> CoreResult<()> {
        self.flush_current(&mut on_flushed).await?;
        if let Some(prev) = self.in_flight.take() {
            let mut recycled = prev
                .handle
                .await
                .map_err(|e| CoreError::State(e.to_string()))??;
            on_flushed(prev.len);
            recycled.clear();
            self.spare_buf = recycled;
        }
        Ok(())
    }

    /// Discards unwritten buffer immediately on Cancel while awaiting any already-spawned write
    /// so every `Arc<File>` handle is closed before deleting `.boltdl.part`.
    async fn abort_and_release(&mut self) {
        self.fill_buf.clear();
        if let Some(prev) = self.in_flight.take() {
            let _ = prev.handle.await;
        }
    }
}

/// Ephemeral runtime-only context for `TaskKind::Media` tasks.
/// Strictly in-memory: never serialized to `state.json` and cleared when the task finishes/cancels.
#[derive(Default, Clone)]
struct EphemeralMediaCtx {
    cookies: Vec<EphemeralCookie>,
    cookies_file: Option<PathBuf>,
    info_json_path: Option<PathBuf>,
}

struct ManagerInner {
    store: StateStore,
    state: Mutex<PersistedState>,
    controls: Mutex<HashMap<TaskId, Arc<TaskControl>>>,
    ephemeral_media: Mutex<HashMap<TaskId, EphemeralMediaCtx>>,
    clients: Mutex<Option<Arc<HttpClients>>>,
    picker: Mutex<Option<std::collections::VecDeque<TorrentPicker>>>,
    limiter: Arc<RateLimiter>,
    bt: Arc<BtRuntime>,
    events: broadcast::Sender<EngineEvent>,
    wake_ticker: Notify,
    save_notify: Notify,
    dirty_seq: AtomicU64,
    media_install_state: Mutex<MediaToolsInstallState>,
    media_install_lock: tokio::sync::Mutex<()>,
    rt_handle: tokio::runtime::Handle,
    _owned_rt: Option<tokio::runtime::Runtime>,
}

#[derive(Clone)]
pub struct DownloadManager {
    inner: Arc<ManagerInner>,
}

pub struct TorrentPicker {
    pub name: String,
    pub files: Vec<(PathBuf, u64)>,
    pub initial: Option<Vec<usize>>,
    pub reply: tokio::sync::oneshot::Sender<Vec<usize>>,
}

impl DownloadManager {
    /// Desktop opts in before accepting tasks. Headless clients can still run unattended.
    pub fn enable_torrent_picker(&self) {
        self.inner
            .picker
            .lock()
            .unwrap()
            .get_or_insert_with(Default::default);
    }

    pub fn next_torrent_picker(&self) -> Option<TorrentPicker> {
        let mut guard = self.inner.picker.lock().unwrap();
        let queue = guard.as_mut()?;
        while let Some(request) = queue.pop_front() {
            if !request.reply.is_closed() {
                return Some(request);
            }
        }
        None
    }

    /// Creates a persistent manager for the desktop app backed by an adaptive Tokio runtime.
    pub fn new() -> CoreResult<Self> {
        Self::with_data_dir(default_data_dir())
    }

    /// Creates an isolated ephemeral manager for `boltdl-cli` (never touches Desktop `state.json`,
    /// while persisting per-file `.boltdl.part.meta` sidecars for seamless `Ctrl+C` resume).
    pub fn new_ephemeral() -> CoreResult<Self> {
        let rt = Self::build_default_runtime()?;
        let handle = rt.handle().clone();
        Self::init_internal(StateStore::ephemeral(), handle, Some(rt))
    }

    pub fn with_data_dir(data_dir: PathBuf) -> CoreResult<Self> {
        let rt = Self::build_default_runtime()?;
        let handle = rt.handle().clone();
        Self::init_internal(StateStore::new(&data_dir), handle, Some(rt))
    }

    /// Creates a manager attached to an existing Tokio runtime (useful in async CLI/tests).
    pub fn with_runtime(data_dir: PathBuf, rt_handle: tokio::runtime::Handle) -> CoreResult<Self> {
        Self::init_internal(StateStore::new(&data_dir), rt_handle, None)
    }

    pub fn with_ephemeral_runtime(rt_handle: tokio::runtime::Handle) -> CoreResult<Self> {
        Self::init_internal(StateStore::ephemeral(), rt_handle, None)
    }

    fn build_default_runtime() -> CoreResult<tokio::runtime::Runtime> {
        // Keep 2 lean I/O threads to preserve ~4.1 MB RAM & ~5 ms cold startup;
        // blocking disk writes scale lazily on demand via `spawn_blocking`.
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(32)
            .thread_name("boltdl-io")
            .enable_all()
            .build()
            .map_err(CoreError::Io)
    }

    fn init_internal(
        store: StateStore,
        rt_handle: tokio::runtime::Handle,
        owned_rt: Option<tokio::runtime::Runtime>,
    ) -> CoreResult<Self> {
        let persisted = store.load();
        rt_handle.spawn_blocking(cleanup_stale_temp_cookies);
        let limiter = Arc::new(RateLimiter::new(persisted.config.speed_limit_bps));
        let bt = BtRuntime::new(store.data_dir(), rt_handle.clone());
        let (events, _) = broadcast::channel(256);

        let inner = Arc::new(ManagerInner {
            store,
            state: Mutex::new(persisted),
            controls: Mutex::new(HashMap::new()),
            ephemeral_media: Mutex::new(HashMap::new()),
            clients: Mutex::new(None),
            picker: Mutex::new(None),
            limiter,
            bt,
            events,
            wake_ticker: Notify::new(),
            save_notify: Notify::new(),
            dirty_seq: AtomicU64::new(0),
            media_install_state: Mutex::new(MediaToolsInstallState::default()),
            media_install_lock: tokio::sync::Mutex::new(()),
            rt_handle,
            _owned_rt: owned_rt,
        });

        let mgr = Self { inner };
        mgr.spawn_persistence_worker();
        mgr.spawn_telemetry_loop();
        Ok(mgr)
    }

    /// Marks state dirty so the background persistence worker writes `state.json` off-lock.
    fn schedule_persist(&self) {
        if self.inner.store.is_persistent() {
            self.inner.dirty_seq.fetch_add(1, Ordering::Release);
            self.inner.save_notify.notify_one();
        }
    }

    fn spawn_persistence_worker(&self) {
        if !self.inner.store.is_persistent() {
            return;
        }
        let inner = self.inner.clone();
        let rt = inner.rt_handle.clone();
        rt.spawn(async move {
            let mut saved_seq = 0u64;
            loop {
                let cur = inner.dirty_seq.load(Ordering::Acquire);
                if cur == saved_seq {
                    inner.save_notify.notified().await;
                    // Coalesce burst mutations within a 25ms window into a single atomic disk write.
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    continue;
                }
                saved_seq = inner.dirty_seq.load(Ordering::Acquire);
                let snapshot_clone = inner.state.lock().unwrap().clone();
                let store = inner.store.clone();
                let _ = tokio::task::spawn_blocking(move || store.save(&snapshot_clone)).await;
            }
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.inner.rt_handle.clone()
    }

    pub fn config(&self) -> AppConfig {
        self.inner.state.lock().unwrap().config.clone()
    }

    pub fn update_config(&self, mut new_cfg: AppConfig) -> CoreResult<()> {
        new_cfg.default_connections = new_cfg.default_connections.clamp(1, 32);
        new_cfg.max_concurrent_tasks = new_cfg.max_concurrent_tasks.clamp(1, 16);
        new_cfg.min_split_bytes = new_cfg.min_split_bytes.max(64 * 1024);

        let proxy_changed = {
            let st = self.inner.state.lock().unwrap();
            st.config.proxy_url != new_cfg.proxy_url
        };

        if proxy_changed {
            let new_clients = Arc::new(HttpClients::build(new_cfg.proxy_url.as_deref())?);
            *self.inner.clients.lock().unwrap() = Some(new_clients);
        }

        self.inner.limiter.set_limit(new_cfg.speed_limit_bps);
        self.inner.bt.set_speed_limit(new_cfg.speed_limit_bps);

        {
            let mut st = self.inner.state.lock().unwrap();
            st.config = new_cfg;
        }
        self.schedule_persist();

        let _ = self.inner.events.send(EngineEvent::ConfigUpdated);
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn toggle_language(&self) -> crate::i18n::Language {
        let mut cfg = self.config();
        cfg.language = cfg.language.toggle();
        let lang = cfg.language;
        let _ = self.update_config(cfg);
        lang
    }

    pub fn set_theme(&self, theme: ThemeMode) -> ThemeMode {
        let mut cfg = self.config();
        cfg.theme = theme;
        let _ = self.update_config(cfg);
        theme
    }

    pub fn toggle_theme(&self, is_effective_dark: bool) -> ThemeMode {
        self.set_theme(ThemeMode::toggle_from_effective_dark(is_effective_dark))
    }

    pub fn mark_ext_guide_seen(&self) {
        let mut cfg = self.config();
        if !cfg.ext_guide_seen {
            cfg.ext_guide_seen = true;
            let _ = self.update_config(cfg);
        }
    }

    pub fn tools_data_dir(&self) -> PathBuf {
        self.inner
            .store
            .data_dir()
            .unwrap_or_else(default_data_dir)
    }

    /// Reports current readiness of optional external media tools (`yt-dlp`, `ffmpeg`, `deno`).
    pub fn media_tools_status(&self) -> MediaToolsStatus {
        let prefer = self.inner.state.lock().unwrap().config.prefer_system_media_tools;
        detect_media_tools(&self.tools_data_dir(), prefer)
    }

    /// Reports live installation progress / last error of media tools for Settings & CLI UI.
    pub fn media_tools_install_state(&self) -> MediaToolsInstallState {
        self.inner.media_install_state.lock().unwrap().clone()
    }

    async fn ensure_media_tools_serialized<F>(
        &self,
        force_update: bool,
        task_id: Option<TaskId>,
        extra_cb: Option<F>,
    ) -> CoreResult<MediaToolsStatus>
    where
        F: FnMut(&ToolInstallProgress) + Send + 'static,
    {
        let _guard = self.inner.media_install_lock.lock().await;
        let (prefer, proxy, mirror) = {
            let st = self.inner.state.lock().unwrap();
            (
                st.config.prefer_system_media_tools,
                st.config.proxy_url.clone(),
                st.config.media_tools_mirror_url.clone(),
            )
        };
        let data_dir = self.tools_data_dir();

        if !force_update {
            let current = detect_media_tools(&data_dir, prefer);
            if current.is_ready() {
                return Ok(current);
            }
        }

        {
            let mut ist = self.inner.media_install_state.lock().unwrap();
            *ist = MediaToolsInstallState {
                installing: true,
                percent: 1,
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bps: 0,
                message: "Installing media tools...".to_string(),
                last_error: None,
            };
        }
        let _ = self.inner.events.send(EngineEvent::ConfigUpdated);

        let inner = self.inner.clone();
        let mut user_cb = extra_cb;
        let res = ensure_media_tools(
            &data_dir,
            prefer,
            proxy.as_deref(),
            mirror.as_deref(),
            force_update,
            move |p| {
                {
                    let mut ist = inner.media_install_state.lock().unwrap();
                    ist.installing = p.percent < 100;
                    ist.percent = p.percent;
                    ist.downloaded_bytes = p.downloaded_bytes;
                    ist.total_bytes = p.total_bytes;
                    ist.speed_bps = p.speed_bps;
                    ist.message = p.message.clone();
                }
                if let Some(tid) = task_id {
                    let mut st = inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == tid) {
                        t.downloaded_bytes = p.downloaded_bytes;
                        t.total_size = (p.total_bytes > 0).then_some(p.total_bytes);
                        t.speed_bps = p.speed_bps;
                        t.media_progress_pct = Some(p.percent as f64);
                        t.status_detail = (!p.message.trim().is_empty()).then(|| p.message.clone());
                    }
                    drop(st);
                    let _ = inner.events.send(EngineEvent::SnapshotUpdated);
                }
                let _ = inner.events.send(EngineEvent::ConfigUpdated);
                if let Some(ref mut cb) = user_cb {
                    cb(&p);
                }
            },
        )
        .await;

        match res {
            Ok(status) => {
                {
                    let mut ist = self.inner.media_install_state.lock().unwrap();
                    ist.installing = false;
                    ist.percent = 100;
                    ist.speed_bps = 0;
                    ist.last_error = None;
                }
                {
                    let mut st = self.inner.state.lock().unwrap();
                    st.config.media_tools_last_check = now_unix_secs();
                }
                self.schedule_persist();
                let _ = self.inner.events.send(EngineEvent::ConfigUpdated);
                Ok(status)
            }
            Err(err) => {
                {
                    let mut ist = self.inner.media_install_state.lock().unwrap();
                    ist.installing = false;
                    ist.speed_bps = 0;
                    ist.last_error = Some(err.to_string());
                }
                let _ = self.inner.events.send(EngineEvent::ConfigUpdated);
                Err(err)
            }
        }
    }

    pub async fn install_media_tools_async(&self, force_update: bool) -> CoreResult<MediaToolsStatus> {
        self.ensure_media_tools_serialized::<fn(&ToolInstallProgress)>(force_update, None, None)
            .await
    }

    pub fn install_media_tools(&self, force_update: bool) -> CoreResult<MediaToolsStatus> {
        self.inner
            .rt_handle
            .block_on(self.install_media_tools_async(force_update))
    }

    pub fn install_media_tools_with_progress(
        &self,
        force_update: bool,
        on_progress: impl FnMut(&ToolInstallProgress) + Send + 'static,
    ) -> CoreResult<MediaToolsStatus> {
        self.inner.rt_handle.block_on(
            self.ensure_media_tools_serialized(force_update, None, Some(on_progress)),
        )
    }

    pub async fn probe_media_async(
        &self,
        url: &str,
        headers: &[(String, String)],
        ephemeral_cookies: &[EphemeralCookie],
        cookies_file: Option<&std::path::Path>,
    ) -> CoreResult<MediaProbeResult> {
        let (prefer, proxy, lang) = {
            let st = self.inner.state.lock().unwrap();
            (
                st.config.prefer_system_media_tools,
                st.config.proxy_url.clone(),
                st.config.language,
            )
        };
        let data_dir = self.tools_data_dir();
        let mut tools = detect_media_tools(&data_dir, prefer);
        if !tools.is_ready() {
            tools = self
                .ensure_media_tools_serialized::<fn(&ToolInstallProgress)>(false, None, None)
                .await?;
        }
        run_media_probe(
            &tools,
            &data_dir,
            url,
            headers,
            ephemeral_cookies,
            cookies_file,
            proxy.as_deref(),
            lang,
        )
        .await
    }

    pub fn probe_media(
        &self,
        url: &str,
        headers: &[(String, String)],
        ephemeral_cookies: &[EphemeralCookie],
        cookies_file: Option<&std::path::Path>,
    ) -> CoreResult<MediaProbeResult> {
        self.inner.rt_handle.block_on(self.probe_media_async(
            url,
            headers,
            ephemeral_cookies,
            cookies_file,
        ))
    }

    pub fn has_active_tasks(&self) -> bool {
        self.inner
            .state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .any(|t| t.status.is_active())
    }

    /// Evaluates what closing the main window should do given `AppConfig::minimize_to_tray`
    /// and whether any download task is currently active.
    pub fn close_decision(&self) -> CloseDecision {
        let st = self.inner.state.lock().unwrap();
        if st.config.minimize_to_tray {
            CloseDecision::Minimize
        } else if st.tasks.iter().any(|t| t.status.is_active()) {
            CloseDecision::ConfirmQuit
        } else {
            CloseDecision::QuitDirectly
        }
    }

    pub fn snapshot(&self) -> EngineSnapshot {
        let st = self.inner.state.lock().unwrap();
        let mut total_speed_bps = 0u64;
        let mut active_count = 0usize;
        let mut completed_count = 0usize;
        for t in &st.tasks {
            if t.status.is_active() {
                active_count += 1;
                total_speed_bps = total_speed_bps.saturating_add(t.speed_bps);
            } else if matches!(t.status, TaskStatus::Completed) {
                completed_count += 1;
            }
        }
        EngineSnapshot {
            tasks: st.tasks.clone(),
            total_speed_bps,
            active_count,
            completed_count,
            config: st.config.clone(),
        }
    }

    pub fn get_task(&self, id: TaskId) -> Option<DownloadTask> {
        self.inner
            .state
            .lock()
            .unwrap()
            .tasks
            .iter()
            .find(|t| t.id == id)
            .cloned()
    }

    pub fn add_download(&self, mut req: DownloadRequest) -> CoreResult<TaskId> {
        // Transparently unpack if caller passed a `curl ...` command string in `req.url`.
        if let Some(parsed_curl) = parse_curl_command(&req.url) {
            req.url = parsed_curl.url;
            if req.filename.is_none() {
                req.filename = parsed_curl.filename;
            }
            let mut merged = parsed_curl.headers;
            for (k, v) in req.headers {
                crate::probe::upsert_header(&mut merged, k, v);
            }
            req.headers = merged;
        }

        let resolved = resolve_download_input(&req.url)?;

        let id = match resolved {
            ResolvedInput::Http(parsed) => {
                let trimmed = parsed.to_string();
                let use_media = should_use_media_engine(&parsed, req.media_mode);

                if use_media {
                    let mut st = self.inner.state.lock().unwrap();
                    let id = st.next_id;
                    st.next_id += 1;

                    let save_dir = req.save_dir.unwrap_or_else(|| st.config.default_dir.clone());
                    let has_custom_name = req
                        .filename
                        .as_deref()
                        .map(str::trim)
                        .is_some_and(|s| !s.is_empty());
                    let initial_name = req
                        .filename
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(sanitize_filename)
                        .unwrap_or_else(|| {
                            parsed
                                .host_str()
                                .map(|h| format!("{h}.mp4"))
                                .unwrap_or_else(|| "video.mp4".to_string())
                        });
                    let connections = req.connections.unwrap_or(8).clamp(1, 16);
                    let final_path = save_dir.join(&initial_name);
                    let part_path = save_dir.join(format!(".boltdl-media-{id}.part"));

                    let task = DownloadTask {
                        id,
                        kind: TaskKind::Media,
                        url: trimmed,
                        audio_url: None,
                        final_url: None,
                        filename: initial_name,
                        custom_filename: has_custom_name,
                        is_directory: false,
                        headers: req.headers,
                        save_dir,
                        final_path,
                        part_path,
                        total_size: None,
                        downloaded_bytes: 0,
                        supports_range: true,
                        torrent_files: None,
                        etag: None,
                        last_modified: None,
                        connections,
                        active_workers: 0,
                        peers_connected: 0,
                        peers_seen: 0,
                        bt_phase: BtPhase::None,
                        media_phase: MediaPhase::None,
                        media_format: req.format_selector,
                        allow_html: req.allow_html,
                        media_progress_pct: None,
                        status_detail: None,
                        status: TaskStatus::Queued,
                        segments: Vec::new(),
                        speed_bps: 0,
                        eta_secs: None,
                        created_at: now_unix_secs(),
                        completed_at: None,
                        sha256: None,
                    };
                    st.tasks.insert(0, task);
                    drop(st);

                    if !req.ephemeral_cookies.is_empty()
                        || req.cookies_file.is_some()
                        || req.info_json_path.is_some()
                    {
                        self.inner.ephemeral_media.lock().unwrap().insert(
                            id,
                            EphemeralMediaCtx {
                                cookies: req.ephemeral_cookies,
                                cookies_file: req.cookies_file,
                                info_json_path: req.info_json_path,
                            },
                        );
                    }
                    id
                } else {
                    let mut st = self.inner.state.lock().unwrap();
                    let id = st.next_id;
                    st.next_id += 1;

                    let save_dir = req.save_dir.unwrap_or_else(|| st.config.default_dir.clone());
                    let has_custom_name = req
                        .filename
                        .as_deref()
                        .map(str::trim)
                        .is_some_and(|s| !s.is_empty());
                    let initial_name = req
                        .filename
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(sanitize_filename)
                        .unwrap_or_else(|| {
                            parsed
                                .path_segments()
                                .and_then(|mut s| s.next_back())
                                .filter(|s| !s.is_empty())
                                .map(|s| sanitize_filename(&crate::probe::percent_decode(s)))
                                .unwrap_or_else(|| "download.bin".to_string())
                        });

                    // HuggingFace optimization: inject configured HF token on first-party HF hosts,
                    // or cap anonymous concurrency to avoid 403/429 rate-limiting.
                    let mut headers = req.headers;
                    let host = parsed.host_str().unwrap_or("");
                    let has_auth_hdr = headers
                        .iter()
                        .any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
                    let hf_token = st
                        .config
                        .hf_token
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let mut connections = req
                        .connections
                        .unwrap_or(st.config.default_connections)
                        .clamp(1, 32);

                    if is_huggingface_host(host) && !has_auth_hdr {
                        if let Some(tok) = hf_token {
                            if is_huggingface_auth_host(host) {
                                crate::probe::upsert_header(
                                    &mut headers,
                                    "Authorization".to_string(),
                                    format!("Bearer {tok}"),
                                );
                            }
                        } else if req.connections.is_none()
                            && st.config.hf_anon_max_connections > 0
                        {
                            connections = connections.min(st.config.hf_anon_max_connections);
                        }
                    }

                    let reserved = collect_reserved_paths(&st.tasks, None);

                    // In ephemeral CLI mode, check if an interrupted `.boltdl.part` + `.meta` for this URL
                    // already exists on disk so re-running the same CLI command seamlessly resumes!
                    let direct_final = save_dir.join(&initial_name);
                    let direct_part = part_path_for(&direct_final);
                    let resumed_sidecar = if !self.inner.store.is_persistent()
                        && !reserved.contains(&direct_part)
                        && direct_part.exists()
                    {
                        PartResumeMeta::load(&direct_part).filter(|m| {
                            m.url == trimmed
                                || m.final_url.as_deref() == Some(trimmed.as_str())
                                || has_custom_name
                        })
                    } else {
                        None
                    };

                    let task = if let Some(meta) = resumed_sidecar {
                        let downloaded: u64 = meta.segments.iter().map(|s| s.downloaded).sum();
                        let mut merged_headers = meta.headers;
                        for (k, v) in headers {
                            crate::probe::upsert_header(&mut merged_headers, k, v);
                        }
                        DownloadTask {
                            id,
                            kind: TaskKind::Http,
                            url: trimmed,
                            audio_url: req.audio_url,
                            final_url: meta.final_url,
                            filename: initial_name,
                            custom_filename: has_custom_name,
                            is_directory: false,
                            headers: merged_headers,
                            save_dir,
                            final_path: direct_final,
                            part_path: direct_part,
                            total_size: meta.total_size,
                            downloaded_bytes: downloaded,
                            supports_range: meta.supports_range,
                            torrent_files: None,
                            etag: meta.etag,
                            last_modified: meta.last_modified,
                            connections,
                            active_workers: 0,
                            peers_connected: 0,
                            peers_seen: 0,
                            bt_phase: BtPhase::None,
                            media_phase: MediaPhase::None,
                            media_format: None,
                            allow_html: req.allow_html,
                            media_progress_pct: None,
                            status_detail: None,
                            status: TaskStatus::Queued,
                            segments: meta.segments,
                            speed_bps: 0,
                            eta_secs: None,
                            created_at: now_unix_secs(),
                            completed_at: None,
                            sha256: None,
                        }
                    } else {
                        let (final_path, part_path) =
                            deduplicate_path_with_reserved(&save_dir, &initial_name, &reserved);
                        let final_name = final_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or(initial_name);

                        DownloadTask {
                            id,
                            kind: TaskKind::Http,
                            url: trimmed,
                            audio_url: req.audio_url,
                            final_url: None,
                            filename: final_name,
                            custom_filename: has_custom_name,
                            is_directory: false,
                            headers,
                            save_dir,
                            final_path,
                            part_path,
                            total_size: None,
                            downloaded_bytes: 0,
                            supports_range: false,
                            torrent_files: None,
                            etag: None,
                            last_modified: None,
                            connections,
                            active_workers: 0,
                            peers_connected: 0,
                            peers_seen: 0,
                            bt_phase: BtPhase::None,
                            media_phase: MediaPhase::None,
                            media_format: None,
                            allow_html: req.allow_html,
                            media_progress_pct: None,
                            status_detail: None,
                            status: TaskStatus::Queued,
                            segments: Vec::new(),
                            speed_bps: 0,
                            eta_secs: None,
                            created_at: now_unix_secs(),
                            completed_at: None,
                            sha256: None,
                        }
                    };

                    st.tasks.insert(0, task);
                    id
                }
            }
            ResolvedInput::Magnet {
                uri,
                display_name,
                info_hash,
            } => {
                let mut st = self.inner.state.lock().unwrap();
                let id = st.next_id;
                st.next_id += 1;

                let save_dir = req.save_dir.unwrap_or_else(|| st.config.default_dir.clone());
                let has_custom_name = req
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty());
                let short_hash = &info_hash[..info_hash.len().min(8)];
                let initial_name = req
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(sanitize_filename)
                    .or(display_name)
                    .unwrap_or_else(|| format!("magnet-{short_hash}"));

                let final_path = save_dir.join(&initial_name);
                let part_path = save_dir.join(format!(
                    ".boltdl-bt-{}",
                    &info_hash[..info_hash.len().min(12)]
                ));

                let task = DownloadTask {
                    id,
                    kind: TaskKind::Torrent,
                    url: uri,
                    audio_url: None,
                    final_url: None,
                    filename: initial_name,
                    custom_filename: has_custom_name,
                    is_directory: false,
                    headers: Vec::new(),
                    save_dir,
                    final_path,
                    part_path,
                    total_size: None,
                    downloaded_bytes: 0,
                    supports_range: true,
                    torrent_files: None,
                    etag: Some(info_hash),
                    last_modified: None,
                    connections: 1,
                    active_workers: 0,
                    peers_connected: 0,
                    peers_seen: 0,
                    bt_phase: BtPhase::None,
                    media_phase: MediaPhase::None,
                    media_format: None,
                    allow_html: false,
                    media_progress_pct: None,
                    status_detail: None,
                    status: TaskStatus::Queued,
                    segments: Vec::new(),
                    speed_bps: 0,
                    eta_secs: None,
                    created_at: now_unix_secs(),
                    completed_at: None,
                    sha256: None,
                };
                st.tasks.insert(0, task);
                id
            }
            ResolvedInput::TorrentFile { path, display_name } => {
                let abs_path = fs::canonicalize(&path).unwrap_or(path);
                let summary = inspect_local_torrent_file(&abs_path)?;

                let mut st = self.inner.state.lock().unwrap();
                let id = st.next_id;
                st.next_id += 1;

                let save_dir = req.save_dir.unwrap_or_else(|| st.config.default_dir.clone());
                let has_custom_name = req
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty());
                let effective_name = req
                    .filename
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(sanitize_filename)
                    .unwrap_or_else(|| {
                        if summary.display_name.is_empty() {
                            display_name
                        } else {
                            summary.display_name.clone()
                        }
                    });
                let (_output_folder, final_path) = resolve_torrent_paths(
                    &save_dir,
                    &effective_name,
                    summary.is_directory,
                    summary.single_file_rel.as_deref(),
                );
                let part_path = save_dir.join(format!(
                    ".boltdl-bt-{}",
                    &summary.info_hash[..summary.info_hash.len().min(12)]
                ));

                let task = DownloadTask {
                    id,
                    kind: TaskKind::Torrent,
                    url: abs_path.to_string_lossy().into_owned(),
                    audio_url: None,
                    final_url: None,
                    filename: effective_name,
                    custom_filename: has_custom_name,
                    is_directory: summary.is_directory,
                    headers: Vec::new(),
                    save_dir,
                    final_path,
                    part_path,
                    total_size: Some(summary.total_size),
                    downloaded_bytes: 0,
                    supports_range: true,
                    torrent_files: None,
                    etag: Some(summary.info_hash),
                    last_modified: None,
                    connections: 1,
                    active_workers: 0,
                    peers_connected: 0,
                    peers_seen: 0,
                    bt_phase: BtPhase::None,
                    media_phase: MediaPhase::None,
                    media_format: None,
                    allow_html: false,
                    media_progress_pct: None,
                    status_detail: None,
                    status: TaskStatus::Queued,
                    segments: Vec::new(),
                    speed_bps: 0,
                    eta_secs: None,
                    created_at: now_unix_secs(),
                    completed_at: None,
                    sha256: None,
                };
                st.tasks.insert(0, task);
                id
            }
        };

        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(id)
    }

    pub fn add_batch_urls(
        &self,
        raw_text: &str,
        save_dir: Option<PathBuf>,
        filename_if_single: Option<String>,
        connections: Option<usize>,
    ) -> Vec<CoreResult<TaskId>> {
        self.add_batch_with_headers(raw_text, &[], save_dir, filename_if_single, connections)
    }

    pub fn add_batch_with_headers(
        &self,
        raw_text: &str,
        extra_headers: &[(String, String)],
        save_dir: Option<PathBuf>,
        filename_if_single: Option<String>,
        connections: Option<usize>,
    ) -> Vec<CoreResult<TaskId>> {
        let requests = parse_download_inputs(
            raw_text,
            extra_headers,
            save_dir,
            filename_if_single,
            connections,
        );
        requests
            .into_iter()
            .map(|req| self.add_download(req))
            .collect()
    }

    /// Updates a paused/failed task's URL (and optional cURL headers) so expired signed links
    /// can seamlessly resume without losing already downloaded `.boltdl.part` segments!
    pub fn update_task_url(&self, id: TaskId, raw_input: &str) -> CoreResult<()> {
        let (new_url, curl_headers) = if let Some(c) = parse_curl_command(raw_input) {
            (c.url, c.headers)
        } else {
            let trimmed = raw_input.trim();
            let decoded = match crate::probe::decode_special_link(trimmed) {
                Ok(Some(u)) => u,
                Ok(None) => trimmed.to_string(),
                Err(e) => return Err(CoreError::InvalidUrl(e)),
            };
            (decoded, Vec::new())
        };
        validate_http_url(&new_url)?;

        if let Some(ctrl) = self.inner.controls.lock().unwrap().get(&id).cloned() {
            ctrl.request_stop(StopReason::Pause);
        }

        let should_resume = {
            let mut st = self.inner.state.lock().unwrap();
            let task = st
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            task.url = new_url.clone();
            task.final_url = Some(new_url);
            for (k, v) in curl_headers {
                crate::probe::upsert_header(&mut task.headers, k, v);
            }
            let auto_resume = !matches!(task.status, TaskStatus::Completed | TaskStatus::Canceled);
            if auto_resume {
                task.status = TaskStatus::Queued;
            }
            auto_resume
        };

        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        if should_resume {
            self.pump_queue();
        }
        Ok(())
    }

    pub fn pause(&self, id: TaskId) -> CoreResult<()> {
        if let Some(ctrl) = self.inner.controls.lock().unwrap().get(&id).cloned() {
            ctrl.request_stop(StopReason::Pause);
        }
        {
            let mut st = self.inner.state.lock().unwrap();
            let task = st
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            if task.status.is_active() {
                task.status = TaskStatus::Paused;
                task.speed_bps = 0;
                task.eta_secs = None;
                task.active_workers = 0;
                task.peers_connected = 0;
                task.peers_seen = 0;
                task.bt_phase = BtPhase::None;
                task.media_phase = MediaPhase::None;
                task.status_detail = None;
            }
        }
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn resume(&self, id: TaskId) -> CoreResult<()> {
        {
            let mut st = self.inner.state.lock().unwrap();
            let task = st
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            if matches!(
                task.status,
                TaskStatus::Paused | TaskStatus::Failed(_) | TaskStatus::Canceled
            ) {
                task.status = TaskStatus::Queued;
            }
        }
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn cancel(&self, id: TaskId) -> CoreResult<()> {
        let was_running = if let Some(ctrl) = self.inner.controls.lock().unwrap().get(&id).cloned()
        {
            ctrl.request_stop(StopReason::Cancel);
            true
        } else {
            false
        };

        let (part_to_remove, bt_partial_to_remove) = {
            let mut st = self.inner.state.lock().unwrap();
            let task = st
                .tasks
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            task.status = TaskStatus::Canceled;
            task.speed_bps = 0;
            task.eta_secs = None;
            task.active_workers = 0;
            task.peers_connected = 0;
            task.peers_seen = 0;
            task.bt_phase = BtPhase::None;
            task.media_phase = MediaPhase::None;
            task.media_progress_pct = None;
            task.status_detail = None;
            task.downloaded_bytes = 0;
            task.segments.clear();
            let bt_cleanup = if task.is_torrent()
                && task.final_path != task.save_dir
                && task.final_path.starts_with(&task.save_dir)
            {
                Some((
                    task.final_path.clone(),
                    task.torrent_files.clone(),
                    task.is_directory,
                ))
            } else {
                None
            };
            (task.part_path.clone(), bt_cleanup)
        };
        self.inner.ephemeral_media.lock().unwrap().remove(&id);
        self.schedule_persist();

        PartResumeMeta::remove(&part_to_remove);
        if !was_running {
            let _ = fs::remove_file(&part_to_remove);
            if let Some((path, files, is_directory)) = bt_partial_to_remove {
                if let Some(files) = files {
                    remove_selected_files(&path, &files);
                } else if !is_directory {
                    let _ = fs::remove_file(path);
                }
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn remove(&self, id: TaskId, delete_file: bool) -> CoreResult<()> {
        let keep_torrent = !delete_file && self.get_task(id).is_some_and(|t| t.is_torrent());
        let was_running = if let Some(ctrl) = self.inner.controls.lock().unwrap().get(&id).cloned()
        {
            ctrl.request_stop(if keep_torrent {
                StopReason::Pause
            } else {
                StopReason::Cancel
            });
            true
        } else {
            false
        };

        let removed = {
            let mut st = self.inner.state.lock().unwrap();
            let pos = st
                .tasks
                .iter()
                .position(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            st.tasks.remove(pos)
        };
        self.inner.ephemeral_media.lock().unwrap().remove(&id);
        self.schedule_persist();

        PartResumeMeta::remove(&removed.part_path);
        if !matches!(removed.status, TaskStatus::Completed) {
            if !was_running {
                let _ = fs::remove_file(&removed.part_path);
                if removed.is_torrent()
                    && delete_file
                    && removed.final_path != removed.save_dir
                    && removed.final_path.starts_with(&removed.save_dir)
                {
                    if let Some(files) = &removed.torrent_files {
                        remove_selected_files(&removed.final_path, files);
                    } else if !removed.is_directory {
                        let _ = fs::remove_file(&removed.final_path);
                    }
                }
            }
        } else if delete_file && removed.final_path != removed.save_dir {
            if let Some(files) = &removed.torrent_files {
                remove_selected_files(&removed.final_path, files);
            } else {
                remove_file_or_dir(&removed.final_path);
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn pause_all(&self) {
        let active_ids: Vec<TaskId> = {
            let st = self.inner.state.lock().unwrap();
            st.tasks
                .iter()
                .filter(|t| t.status.is_active())
                .map(|t| t.id)
                .collect()
        };
        for id in active_ids {
            let _ = self.pause(id);
        }
    }

    pub fn resume_all(&self) {
        let paused_ids: Vec<TaskId> = {
            let st = self.inner.state.lock().unwrap();
            st.tasks
                .iter()
                .filter(|t| matches!(t.status, TaskStatus::Paused | TaskStatus::Failed(_)))
                .map(|t| t.id)
                .collect()
        };
        for id in paused_ids {
            let _ = self.resume(id);
        }
    }

    pub fn clear_completed(&self) {
        {
            let mut st = self.inner.state.lock().unwrap();
            st.tasks
                .retain(|t| !matches!(t.status, TaskStatus::Completed | TaskStatus::Canceled));
        }
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
    }

    pub fn verify_sha256(&self, id: TaskId) -> CoreResult<String> {
        let path = self.task_final_path(id)?;
        let hash = compute_sha256(&path)?;
        self.record_sha256(id, &hash);
        Ok(hash)
    }

    /// Off-main-thread SHA-256 verification so multi-GB files never freeze Desktop UI.
    pub async fn verify_sha256_async(&self, id: TaskId) -> CoreResult<String> {
        let path = self.task_final_path(id)?;
        let hash = tokio::task::spawn_blocking(move || compute_sha256(&path))
            .await
            .map_err(|e| CoreError::State(e.to_string()))??;
        self.record_sha256(id, &hash);
        Ok(hash)
    }

    fn task_final_path(&self, id: TaskId) -> CoreResult<PathBuf> {
        let st = self.inner.state.lock().unwrap();
        let t = st
            .tasks
            .iter()
            .find(|t| t.id == id)
            .ok_or(CoreError::NotFound(id))?;
        Ok(t.final_path.clone())
    }

    fn record_sha256(&self, id: TaskId, hash: &str) {
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                t.sha256 = Some(hash.to_string());
            }
        }
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
    }

    /// Gracefully stops active workers, awaits disk buffer flushes, and saves final state.
    pub async fn shutdown_async(&self) {
        let ctrls: Vec<Arc<TaskControl>> = self
            .inner
            .controls
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();

        for c in &ctrls {
            c.request_stop(StopReason::Pause);
        }

        let wait_all = async {
            for c in &ctrls {
                let done = c.done_notify.notified();
                if !c.finished.load(Ordering::Acquire) {
                    done.await;
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_millis(1500), wait_all).await;
        self.inner.bt.shutdown_now().await;

        let snapshot_to_save = {
            let mut st = self.inner.state.lock().unwrap();
            for t in &mut st.tasks {
                if t.status.is_active() {
                    t.status = TaskStatus::Paused;
                    t.speed_bps = 0;
                    t.eta_secs = None;
                    t.active_workers = 0;
                }
                if !self.inner.store.is_persistent()
                    && matches!(t.status, TaskStatus::Paused)
                    && !t.segments.is_empty()
                {
                    let _ = PartResumeMeta::from_task(t).save(&t.part_path);
                }
            }
            st.clone()
        };
        let _ = self.inner.store.save(&snapshot_to_save);
    }

    pub fn shutdown(&self) {
        if tokio::runtime::Handle::try_current().is_err() {
            let handle = self.inner.rt_handle.clone();
            handle.block_on(self.shutdown_async());
        } else {
            tokio::task::block_in_place(|| {
                let ctrls: Vec<Arc<TaskControl>> = self
                    .inner
                    .controls
                    .lock()
                    .unwrap()
                    .values()
                    .cloned()
                    .collect();
                for c in &ctrls {
                    c.request_stop(StopReason::Pause);
                }
                let deadline = Instant::now() + Duration::from_millis(1200);
                while Instant::now() < deadline
                    && ctrls.iter().any(|c| !c.finished.load(Ordering::Acquire))
                {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let snapshot_to_save = {
                    let mut st = self.inner.state.lock().unwrap();
                    for t in &mut st.tasks {
                        if t.status.is_active() {
                            t.status = TaskStatus::Paused;
                            t.speed_bps = 0;
                            t.eta_secs = None;
                            t.active_workers = 0;
                        }
                    }
                    st.clone()
                };
                let _ = self.inner.store.save(&snapshot_to_save);
            });
        }
    }

    fn pump_queue(&self) {
        let to_start: Vec<TaskId> = {
            let running_ctrls: HashSet<TaskId> = self
                .inner
                .controls
                .lock()
                .unwrap()
                .keys()
                .copied()
                .collect();
            let mut st = self.inner.state.lock().unwrap();
            let max_concurrent = st.config.max_concurrent_tasks.max(1);
            let running = st
                .tasks
                .iter()
                .filter(|t| matches!(t.status, TaskStatus::Probing | TaskStatus::Downloading))
                .count();
            let available = max_concurrent.saturating_sub(running);
            if available == 0 {
                return;
            }
            let mut ids = Vec::new();
            // Start oldest queued tasks first (tasks are stored newest-first).
            // Skip any task whose previous control handle is still flushing/stopping (`running_ctrls`);
            // its cleanup block will call `pump_queue()` as soon as the handle exits!
            for t in st.tasks.iter_mut().rev() {
                if ids.len() >= available {
                    break;
                }
                if matches!(t.status, TaskStatus::Queued) && !running_ctrls.contains(&t.id) {
                    t.status = TaskStatus::Probing;
                    ids.push(t.id);
                }
            }
            ids
        };

        for id in to_start {
            self.spawn_task(id);
        }
        if !self.inner.controls.lock().unwrap().is_empty() {
            self.inner.wake_ticker.notify_one();
        }
    }

    fn spawn_task(&self, id: TaskId) {
        let mgr = self.clone();
        let initial_bytes = self
            .get_task(id)
            .map(|t| t.downloaded_bytes)
            .unwrap_or(0);
        let ctrl = Arc::new(TaskControl::new(initial_bytes));
        self.inner.controls.lock().unwrap().insert(id, ctrl.clone());
        self.inner.wake_ticker.notify_one();

        self.inner.rt_handle.spawn(async move {
            let outcome = mgr.run_task(id, ctrl.clone()).await;
            {
                let mut ctrls = mgr.inner.controls.lock().unwrap();
                if ctrls.get(&id).is_some_and(|c| Arc::ptr_eq(c, &ctrl)) {
                    ctrls.remove(&id);
                }
            }
            ctrl.mark_finished();

            if let Err(err) = outcome {
                if !ctrl.is_stopped() {
                    let lang = mgr.inner.state.lock().unwrap().config.language;
                    let msg = err.display_localized(lang);
                    {
                        let mut st = mgr.inner.state.lock().unwrap();
                        if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                            if !matches!(t.status, TaskStatus::Paused | TaskStatus::Canceled) {
                                t.status = TaskStatus::Failed(msg.clone());
                                t.speed_bps = 0;
                                t.eta_secs = None;
                                t.active_workers = 0;
                                t.peers_connected = 0;
                                t.peers_seen = 0;
                                t.bt_phase = BtPhase::None;
                                t.media_phase = MediaPhase::None;
                                t.status_detail = None;
                            }
                        }
                    }
                    mgr.schedule_persist();
                    let _ = mgr
                        .inner
                        .events
                        .send(EngineEvent::TaskFailed { id, error: msg });
                }
            }

            let _ = mgr.inner.events.send(EngineEvent::SnapshotUpdated);
            mgr.pump_queue();
        });
    }

    async fn run_torrent_task(
        &self,
        id: TaskId,
        task: DownloadTask,
        ctrl: Arc<TaskControl>,
    ) -> CoreResult<()> {
        let (proxy_url, speed_limit_bps) = {
            let st = self.inner.state.lock().unwrap();
            (st.config.proxy_url.clone(), st.config.speed_limit_bps)
        };

        let is_magnet = task.url.trim().to_ascii_lowercase().starts_with("magnet:");
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                t.status = TaskStatus::Probing;
                t.bt_phase = if is_magnet {
                    BtPhase::ResolvingMetadata
                } else {
                    BtPhase::CheckingFiles
                };
                t.speed_bps = 0;
                t.eta_secs = None;
                t.peers_connected = 0;
                t.peers_seen = 0;
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        let lease = tokio::select! {
            res = self.inner.bt.acquire_session(task.save_dir.clone(), proxy_url.as_deref(), speed_limit_bps) => res?,
            _ = ctrl.stopped() => return Ok(()),
        };
        if ctrl.is_stopped() {
            return Ok(());
        }

        let (torrent_bytes, initial_peers, initial_files) = if is_magnet {
            let list = tokio::select! {
                res = tokio::time::timeout(Duration::from_secs(120),
                    resolve_magnet_metadata(&lease.session, &task.url)) => res.map_err(|_| {
                        CoreError::Protocol(match self.config().language {
                            crate::Language::ZhCn => "磁力链接获取元数据超时（120 秒），请重试或打开 .torrent 文件",
                            crate::Language::EnUs => "Magnet metadata timed out after 120s. Retry or open a .torrent file.",
                        }.into())
                    })??,
                _ = ctrl.stopped() => return Ok(()),
            };
            if ctrl.is_stopped() {
                return Ok(());
            }
            (
                list.torrent_bytes.to_vec(),
                Some(list.seen_peers),
                list.only_files,
            )
        } else {
            let bytes = tokio::fs::read(&task.url).await.map_err(|e| {
                CoreError::Io(std::io::Error::new(
                    e.kind(),
                    format!("Failed to read .torrent file '{}': {e}", task.url),
                ))
            })?;
            (bytes, None, None)
        };

        let mut summary = inspect_torrent_bytes(&torrent_bytes)?;
        let previous = task
            .torrent_files
            .filter(|_| task.etag.as_ref() == Some(&summary.info_hash));
        let mut only_files = previous.as_ref().map(|files| files.indices.clone());
        if only_files.is_none() && summary.is_directory {
            let pending = {
                let mut picker = self.inner.picker.lock().unwrap();
                picker.as_mut().map(|queue| {
                    let (reply, rx) = tokio::sync::oneshot::channel();
                    queue.push_back(TorrentPicker {
                        name: summary.display_name.clone(),
                        files: summary.files.clone(),
                        initial: initial_files.clone(),
                        reply,
                    });
                    rx
                })
            };
            if let Some(rx) = pending {
                let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
                let selection = tokio::select! {
                    result = rx => result.unwrap_or_default(),
                    _ = ctrl.stopped() => return Ok(()),
                };
                if ctrl.is_stopped() {
                    return Ok(());
                }
                if selection.is_empty() {
                    self.pause(id)?;
                    return Ok(());
                }
                only_files = Some(selection);
            } else {
                only_files = initial_files;
            }
        }
        if let Some(indices) = &mut only_files {
            indices.sort_unstable();
            indices.dedup();
            if indices.is_empty() || indices.last().is_some_and(|&i| i >= summary.files.len()) {
                return Err(CoreError::State("Invalid torrent file selection".into()));
            }
            summary.total_size = indices
                .iter()
                .fold(0u64, |n, &i| n.saturating_add(summary.files[i].1));
        }
        if ctrl.is_stopped() {
            return Ok(());
        }
        let required_bytes = summary.total_size.saturating_sub(task.downloaded_bytes);
        check_disk_space(&task.save_dir, required_bytes)?;

        let effective_name = if task.custom_filename && !task.filename.trim().is_empty() {
            task.filename.clone()
        } else {
            summary.display_name.clone()
        };
        let (output_folder, final_path) = resolve_torrent_paths(
            &task.save_dir,
            &effective_name,
            summary.is_directory,
            summary.single_file_rel.as_deref(),
        );
        fs::create_dir_all(&output_folder)?;
        let selection = previous.or_else(|| {
            only_files.as_ref().map(|indices| {
                let owned = indices
                    .iter()
                    .map(|&i| &summary.files[i].0)
                    .filter(|path| matches!(output_folder.join(path).try_exists(), Ok(false)))
                    .cloned()
                    .collect();
                crate::model::TorrentSelection {
                    indices: indices.clone(),
                    owned,
                }
            })
        });

        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                t.filename = effective_name.clone();
                t.total_size = Some(summary.total_size);
                t.is_directory = summary.is_directory;
                t.final_path = final_path.clone();
                t.etag = Some(summary.info_hash.clone());
                t.bt_phase = BtPhase::CheckingFiles;
            }
        }
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        let (torrent_id, handle) = tokio::select! {
            res = start_torrent_from_bytes(&lease.session, torrent_bytes, &output_folder, initial_peers, only_files) => res?,
            _ = ctrl.stopped() => return Ok(()),
        };

        if let Some(t) = self
            .inner
            .state
            .lock()
            .unwrap()
            .tasks
            .iter_mut()
            .find(|t| t.id == id)
        {
            t.torrent_files = selection.clone();
        }
        self.schedule_persist();
        let detach = || async {
            let delete = ctrl.reason() == Some(StopReason::Cancel);
            // librqbit's delete(true) removes even unselected files.
            detach_torrent(&lease.session, torrent_id, delete && selection.is_none()).await;
            if delete {
                if let Some(files) = &selection {
                    remove_selected_files(&final_path, files);
                }
            }
        };
        if ctrl.is_stopped() {
            detach().await;
            return Ok(());
        }

        let mut last_persist = Instant::now();
        loop {
            let stats = handle.stats();
            // The library counts pieces overlapping unselected files in the torrent total.
            let total = summary.total_size;
            let progress = match &selection {
                Some(files) if !stats.file_progress.is_empty() => files
                    .indices
                    .iter()
                    .filter_map(|&i| stats.file_progress.get(i))
                    .copied()
                    .fold(0u64, u64::saturating_add),
                _ => stats.progress_bytes,
            }
            .min(total);

            match stats.state {
                librqbit::TorrentStatsState::Error => {
                    detach_torrent(&lease.session, torrent_id, false).await;
                    let msg = stats
                        .error
                        .unwrap_or_else(|| "BitTorrent download failed".to_string());
                    return Err(CoreError::Protocol(msg));
                }
                librqbit::TorrentStatsState::Initializing { .. } => {
                    let mut st = self.inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                        t.status = TaskStatus::Probing;
                        t.bt_phase = BtPhase::CheckingFiles;
                        t.downloaded_bytes = progress;
                        t.total_size = Some(total);
                        t.speed_bps = 0;
                        t.eta_secs = None;
                    }
                }
                librqbit::TorrentStatsState::Live => {
                    let (speed_bps, peers_connected, peers_seen) = if let Some(ref live) = stats.live
                    {
                        (
                            live.download_speed.as_bytes(),
                            live.snapshot.peer_stats.live as usize,
                            live.snapshot.peer_stats.seen as usize,
                        )
                    } else {
                        (0, 0, 0)
                    };
                    let eta_secs = if speed_bps > 0 && total > progress {
                        Some((total - progress) / speed_bps)
                    } else {
                        None
                    };

                    if stats.finished {
                        // Immediately stop seeding on completion so zero background upload or
                        // PCDN bandwidth is consumed once the user has their files.
                        detach_torrent(&lease.session, torrent_id, false).await;
                        {
                            let mut st = self.inner.state.lock().unwrap();
                            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                                t.status = TaskStatus::Completed;
                                t.downloaded_bytes = total;
                                t.total_size = Some(total);
                                t.speed_bps = 0;
                                t.eta_secs = None;
                                t.active_workers = 0;
                                t.peers_connected = 0;
                                t.peers_seen = 0;
                                t.bt_phase = BtPhase::None;
                                t.completed_at = Some(now_unix_secs());
                            }
                        }
                        self.schedule_persist();
                        let _ = self.inner.events.send(EngineEvent::TaskCompleted {
                            id,
                            filename: effective_name,
                        });
                        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
                        return Ok(());
                    }

                    let mut st = self.inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                        t.status = TaskStatus::Downloading;
                        t.bt_phase = BtPhase::Downloading;
                        t.downloaded_bytes = progress;
                        t.total_size = Some(total);
                        t.speed_bps = speed_bps;
                        t.eta_secs = eta_secs;
                        t.peers_connected = peers_connected;
                        t.peers_seen = peers_seen;
                        t.active_workers = peers_connected;
                    }
                }
                librqbit::TorrentStatsState::Paused => {
                    if stats.finished {
                        detach_torrent(&lease.session, torrent_id, false).await;
                        {
                            let mut st = self.inner.state.lock().unwrap();
                            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                                t.status = TaskStatus::Completed;
                                t.downloaded_bytes = total;
                                t.total_size = Some(total);
                                t.speed_bps = 0;
                                t.eta_secs = None;
                                t.active_workers = 0;
                                t.peers_connected = 0;
                                t.peers_seen = 0;
                                t.bt_phase = BtPhase::None;
                                t.completed_at = Some(now_unix_secs());
                            }
                        }
                        self.schedule_persist();
                        let _ = self.inner.events.send(EngineEvent::TaskCompleted {
                            id,
                            filename: effective_name,
                        });
                        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
                        return Ok(());
                    }
                }
            }

            if last_persist.elapsed() >= Duration::from_secs(2) {
                self.schedule_persist();
                last_persist = Instant::now();
            }
            let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

            tokio::select! {
                _ = ctrl.stopped() => {
                    detach().await;
                    {
                        let mut st = self.inner.state.lock().unwrap();
                        if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                            t.speed_bps = 0;
                            t.eta_secs = None;
                            t.active_workers = 0;
                            t.peers_connected = 0;
                            t.peers_seen = 0;
                            t.bt_phase = BtPhase::None;
                        }
                    }
                    self.schedule_persist();
                    return Ok(());
                }
                _ = tokio::time::sleep(Duration::from_millis(200)) => {}
            }
        }
    }

    async fn run_media_task(
        &self,
        id: TaskId,
        task: DownloadTask,
        ctrl: Arc<TaskControl>,
    ) -> CoreResult<()> {
        let (prefer_system, proxy_url, mirror_url, speed_limit_bps, lang, last_check) = {
            let st = self.inner.state.lock().unwrap();
            (
                st.config.prefer_system_media_tools,
                st.config.proxy_url.clone(),
                st.config.media_tools_mirror_url.clone(),
                st.config.speed_limit_bps,
                st.config.language,
                st.config.media_tools_last_check,
            )
        };
        let data_dir = self.tools_data_dir();

        let mut tools = detect_media_tools(&data_dir, prefer_system);
        if !tools.is_ready() {
            {
                let mut st = self.inner.state.lock().unwrap();
                if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                    t.status = TaskStatus::Probing;
                    t.media_phase = MediaPhase::InstallingTools;
                    t.downloaded_bytes = 0;
                    t.total_size = None;
                    t.speed_bps = 0;
                    t.media_progress_pct = Some(0.0);
                }
            }
            let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

            tools = tokio::select! {
                res = self.ensure_media_tools_serialized::<fn(&ToolInstallProgress)>(false, Some(id), None) => res?,
                _ = ctrl.stopped() => return Ok(()),
            };
        } else {
            // Best-effort 24h background update check for managed yt-dlp (zero idle cost).
            let now = now_unix_secs();
            let is_managed_ytdlp = tools
                .yt_dlp
                .as_ref()
                .is_some_and(|t| t.source == crate::tools::ToolSource::Managed);
            if is_managed_ytdlp && now.saturating_sub(last_check) >= 86_400 {
                {
                    let mut st = self.inner.state.lock().unwrap();
                    st.config.media_tools_last_check = now;
                }
                self.schedule_persist();
                let dd = data_dir.clone();
                let px = proxy_url.clone();
                let mr = mirror_url.clone();
                self.inner.rt_handle.spawn(async move {
                    let _ = crate::tools::install_yt_dlp(&dd, px.as_deref(), mr.as_deref()).await;
                });
            }
        }

        if ctrl.is_stopped() {
            return Ok(());
        }

        let ephem = self
            .inner
            .ephemeral_media
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .unwrap_or_default();

        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                t.status = TaskStatus::Probing;
                t.media_phase = MediaPhase::Probing;
                t.downloaded_bytes = 0;
                t.total_size = None;
                t.speed_bps = 0;
                t.media_progress_pct = None;
                t.status_detail = Some(crate::i18n::tr(lang).msg_extracting_media.to_string());
                t.active_workers = 1;
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        let params = MediaDownloadParams {
            url: &task.url,
            save_dir: &task.save_dir,
            custom_filename: task.custom_filename.then_some(task.filename.as_str()),
            format_selector: task.media_format.as_deref(),
            concurrent_fragments: task.connections.clamp(1, 16),
            speed_limit_bps,
            proxy_url: proxy_url.as_deref(),
            headers: &task.headers,
            ephemeral_cookies: &ephem.cookies,
            cookies_file: ephem.cookies_file.as_deref(),
            info_json_path: ephem.info_json_path.as_deref(),
            lang,
        };

        let mgr = self.clone();
        let ctrl_ref = ctrl.clone();
        let last_emit = std::sync::Mutex::new(
            std::time::Instant::now() - std::time::Duration::from_secs(1),
        );
        let dest_opt = run_media_download(
            &tools,
            params,
            &ctrl.notify,
            || ctrl_ref.is_stopped(),
            |ev| {
                let mut force_emit = true;
                {
                    let mut st = mgr.inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                        if ctrl_ref.is_stopped() {
                            return;
                        }
                        match ev {
                            MediaEvent::Stage { is_merging, detail } => {
                                if is_merging {
                                    t.status = TaskStatus::Downloading;
                                    t.media_phase = MediaPhase::Merging;
                                    t.speed_bps = 0;
                                    t.eta_secs = None;
                                    t.status_detail = Some(detail);
                                } else {
                                    if t.downloaded_bytes == 0 && t.media_progress_pct.is_none() {
                                        t.status = TaskStatus::Probing;
                                        t.media_phase = MediaPhase::Probing;
                                    }
                                    t.status_detail = Some(detail);
                                }
                            }
                            MediaEvent::Progress {
                                percent,
                                downloaded_bytes,
                                total_bytes,
                                speed_bps,
                                eta_secs,
                                stream_detail,
                            } => {
                                t.status = TaskStatus::Downloading;
                                t.media_phase = MediaPhase::Downloading;
                                if let Some(pct) = percent {
                                    t.media_progress_pct = Some(pct);
                                    if pct < 99.9 {
                                        force_emit = false;
                                    }
                                } else {
                                    force_emit = false;
                                }
                                if let Some(tot) = total_bytes.filter(|&v| v > 0) {
                                    t.total_size = Some(tot);
                                }
                                if let Some(dl) = downloaded_bytes {
                                    t.downloaded_bytes = dl;
                                } else if let (Some(tot), Some(pct)) =
                                    (t.total_size, t.media_progress_pct)
                                {
                                    t.downloaded_bytes =
                                        ((tot as f64) * (pct / 100.0)).round() as u64;
                                }
                                t.speed_bps = speed_bps.unwrap_or_default();
                                t.eta_secs = eta_secs.or_else(|| {
                                    estimate_eta_secs(t.total_size?, t.downloaded_bytes, speed_bps?)
                                });
                                t.status_detail = stream_detail;
                            }
                            MediaEvent::Destination(path) => {
                                if let Some(fname) =
                                    path.file_name().map(|n| n.to_string_lossy().into_owned())
                                {
                                    if !fname.contains(".f") || !t.final_path.exists() {
                                        t.filename = fname;
                                        t.final_path = path;
                                    }
                                }
                            }
                        }
                    }
                }
                let should_emit = if force_emit {
                    true
                } else if let Ok(mut ts) = last_emit.lock() {
                    let now = std::time::Instant::now();
                    if now.duration_since(*ts) >= std::time::Duration::from_millis(80) {
                        *ts = now;
                        true
                    } else {
                        false
                    }
                } else {
                    true
                };
                if should_emit {
                    let _ = mgr.inner.events.send(EngineEvent::SnapshotUpdated);
                }
            },
        )
        .await?;

        if ctrl.is_stopped() {
            if ctrl.reason() == Some(StopReason::Cancel) {
                self.inner.ephemeral_media.lock().unwrap().remove(&id);
            }
            return Ok(());
        }

        // Completed: immediately purge ephemeral in-memory cookies for this task!
        self.inner.ephemeral_media.lock().unwrap().remove(&id);

        let completed_name = {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                if let Some(dest) = dest_opt {
                    if let Some(fname) =
                        dest.file_name().map(|n| n.to_string_lossy().into_owned())
                    {
                        t.filename = fname;
                    }
                    t.final_path = dest;
                }
                if let Ok(meta) = fs::metadata(&t.final_path) {
                    t.total_size = Some(meta.len());
                    t.downloaded_bytes = meta.len();
                }
                t.status = TaskStatus::Completed;
                t.media_phase = MediaPhase::None;
                t.media_progress_pct = Some(100.0);
                t.status_detail = None;
                t.speed_bps = 0;
                t.eta_secs = None;
                t.active_workers = 0;
                t.completed_at = Some(now_unix_secs());
                t.filename.clone()
            } else {
                task.filename.clone()
            }
        };

        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::TaskCompleted {
            id,
            filename: completed_name,
        });
        Ok(())
    }

    async fn run_task(&self, id: TaskId, ctrl: Arc<TaskControl>) -> CoreResult<()> {
        let (task, min_split_bytes) = {
            let st = self.inner.state.lock().unwrap();
            let t = st
                .tasks
                .iter()
                .find(|t| t.id == id)
                .cloned()
                .ok_or(CoreError::NotFound(id))?;
            (t, st.config.min_split_bytes)
        };

        if task.is_torrent() {
            return self.run_torrent_task(id, task, ctrl).await;
        }
        if task.is_media() {
            return self.run_media_task(id, task, ctrl).await;
        }

        // Defer TLS and system proxy initialization until the first HTTP job.
        let clients = {
            let proxy = self.config().proxy_url;
            let mut cached = self.inner.clients.lock().unwrap();
            if let Some(clients) = cached.as_ref() {
                clients.clone()
            } else {
                let clients = Arc::new(
                    HttpClients::build(proxy.as_deref()).or_else(|_| HttpClients::build(None))?,
                );
                *cached = Some(clients.clone());
                clients
            }
        };

        // Check if we can seamlessly resume existing multi-segment state without an extra probe RTT.
        let can_resume_segments = task.supports_range
            && task.total_size.is_some()
            && !task.segments.is_empty()
            && task.part_path.exists();

        let (
            final_url,
            total_size,
            supports_range,
            etag,
            last_modified,
            part_path,
            final_path,
            saved_segments,
            initial_resp,
        ) = if can_resume_segments {
            if let Some(total) = task.total_size {
                let remaining = total.saturating_sub(task.downloaded_bytes);
                check_disk_space(&task.save_dir, remaining)?;
            }
            (
                task.final_url.clone().unwrap_or_else(|| task.url.clone()),
                task.total_size,
                true,
                task.etag.clone(),
                task.last_modified.clone(),
                task.part_path.clone(),
                task.final_path.clone(),
                Some(task.segments.clone()),
                None,
            )
        } else {
            // Single-RTT stream open: discovers metadata AND yields live byte-0 response stream!
            let init = tokio::select! {
                res = open_initial_stream_with_options(
                    &clients.h1,
                    &clients.auto,
                    &task.url,
                    &task.headers,
                    task.allow_html,
                ) => res?,
                _ = ctrl.stopped() => return Ok(()),
            };

            if ctrl.is_stopped() {
                if ctrl.reason() == Some(StopReason::Cancel) {
                    let _ = fs::remove_file(&task.part_path);
                    PartResumeMeta::remove(&task.part_path);
                }
                return Ok(());
            }

            let probe = init.probe;
            if let Some(total) = probe.total_size {
                check_disk_space(&task.save_dir, total)?;
            }

            let (new_final_path, new_part_path, new_filename) = {
                let mut st = self.inner.state.lock().unwrap();
                let reserved = collect_reserved_paths(&st.tasks, Some(id));
                let existing_dir = task.save_dir.clone();
                let target_name = if task.custom_filename || probe.filename.is_empty() {
                    task.filename.clone()
                } else {
                    probe.filename.clone()
                };
                let (fp, pp) = if target_name == task.filename
                    && !task.final_path.exists()
                    && !reserved.contains(&task.final_path)
                    && !reserved.contains(&task.part_path)
                {
                    (task.final_path.clone(), task.part_path.clone())
                } else {
                    if task.part_path.exists() && !reserved.contains(&task.part_path) {
                        let _ = fs::remove_file(&task.part_path);
                    }
                    deduplicate_path_with_reserved(&existing_dir, &target_name, &reserved)
                };
                let fname = fp
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or(target_name);

                if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                    t.final_url = Some(probe.final_url.clone());
                    t.total_size = probe.total_size;
                    t.supports_range = probe.supports_range;
                    t.etag = probe.etag.clone();
                    t.last_modified = probe.last_modified.clone();
                    t.filename = fname.clone();
                    t.final_path = fp.clone();
                    t.part_path = pp.clone();
                    t.downloaded_bytes = 0;
                    t.segments.clear();
                }
                (fp, pp, fname)
            };
            let _ = new_filename;
            self.schedule_persist();
            ctrl.bytes_counter.store(0, Ordering::Release);
            let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

            (
                probe.final_url,
                probe.total_size,
                probe.supports_range,
                probe.etag,
                probe.last_modified,
                new_part_path,
                new_final_path,
                None,
                init.response,
            )
        };

        // Transition status to Downloading.
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                if ctrl.is_stopped() {
                    if ctrl.reason() == Some(StopReason::Cancel) {
                        let _ = fs::remove_file(&part_path);
                        PartResumeMeta::remove(&part_path);
                    }
                    return Ok(());
                }
                t.status = TaskStatus::Downloading;
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        if total_size == Some(0) {
            drop(initial_resp);
            let _ = PositionalFile::open_or_create(&part_path, Some(0), true)?;
        } else {
            let use_multi = supports_range
                && total_size.map(|s| s >= min_split_bytes).unwrap_or(false)
                && task.connections > 1;

            if use_multi {
                let total = total_size.unwrap();
                let file = PositionalFile::open_or_create(&part_path, Some(total), false)?;
                let scheduler = Arc::new(match saved_segments {
                    Some(ref segs) => DynamicScheduler::from_saved(segs, min_split_bytes),
                    None => DynamicScheduler::new(total, task.connections, min_split_bytes),
                });
                ctrl.bytes_counter
                    .store(scheduler.downloaded_bytes(), Ordering::Release);
                *ctrl.scheduler.lock().unwrap() = Some(scheduler.clone());

                // Hand off the already-open byte-0 stream straight to Worker 0 (zero extra RTT!).
                let mut seed_worker0: Option<(Arc<SegmentHandle>, Response)> = None;
                if let Some(resp0) = initial_resp {
                    if let Some(seg0) = scheduler.acquire_work() {
                        if seg0.current_range().0 == 0 {
                            seed_worker0 = Some((seg0, resp0));
                        } else {
                            scheduler.release_work(&seg0, true);
                        }
                    }
                }

                let worker_count = task.connections.clamp(1, 32);
                let alive_workers = Arc::new(AtomicUsize::new(worker_count));
                let fallback_single = Arc::new(AtomicBool::new(false));
                let fatal_abort = Arc::new(AtomicBool::new(false));
                let if_range = etag.or(last_modified);
                let headers = task.headers.clone();

                let mut join_set = tokio::task::JoinSet::new();
                for idx in 0..worker_count {
                    let seed = if idx == 0 { seed_worker0.take() } else { None };
                    let client = clients.h1.clone();
                    let url = final_url.clone();
                    let if_range = if_range.clone();
                    let hdrs = headers.clone();
                    let sched = scheduler.clone();
                    let file = file.clone();
                    let ctrl = ctrl.clone();
                    let limiter = self.inner.limiter.clone();
                    let fallback = fallback_single.clone();
                    let fatal = fatal_abort.clone();
                    let alive = alive_workers.clone();

                    join_set.spawn(async move {
                        run_segment_worker(
                            client, url, if_range, hdrs, seed, sched, file, ctrl, limiter,
                            fallback, fatal, alive,
                        )
                        .await
                    });
                }
                // Drop run_task's own `PositionalFile` handle only after syncing or before unlink!
                let mut first_err: Option<CoreError> = None;
                while let Some(res) = join_set.join_next().await {
                    match res {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => {
                            if first_err.is_none() {
                                first_err = Some(e);
                            }
                        }
                        Err(join_err) => {
                            if first_err.is_none() {
                                first_err = Some(CoreError::State(join_err.to_string()));
                            }
                        }
                    }
                }

                // Persist confirmed disk-flushed segment state.
                let final_segs = scheduler.snapshot();
                let final_downloaded = scheduler.downloaded_bytes();
                {
                    let mut st = self.inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                        if ctrl.reason() != Some(StopReason::Cancel) {
                            t.segments = final_segs;
                            t.downloaded_bytes = final_downloaded;
                        }
                        t.active_workers = 0;
                        if !self.inner.store.is_persistent()
                            && !scheduler.is_all_done()
                            && ctrl.reason() != Some(StopReason::Cancel)
                        {
                            let _ = PartResumeMeta::from_task(t).save(&part_path);
                        }
                    }
                }
                self.schedule_persist();

                if ctrl.is_stopped() {
                    drop(file);
                    if ctrl.reason() == Some(StopReason::Cancel) {
                        PartResumeMeta::remove(&part_path);
                        let _ = fs::remove_file(&part_path);
                    }
                    return Ok(());
                }

                if fallback_single.load(Ordering::Acquire) {
                    drop(file);
                    ctrl.bytes_counter.store(0, Ordering::Release);
                    *ctrl.scheduler.lock().unwrap() = None;
                    {
                        let mut st = self.inner.state.lock().unwrap();
                        if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                            t.supports_range = false;
                            t.segments.clear();
                            t.downloaded_bytes = 0;
                        }
                    }
                    self.run_single_stream(
                        id,
                        &clients.auto,
                        &final_url,
                        &task.headers,
                        None,
                        &part_path,
                        &ctrl,
                    )
                    .await?;
                    if ctrl.is_stopped() {
                        if ctrl.reason() == Some(StopReason::Cancel) {
                            PartResumeMeta::remove(&part_path);
                            let _ = fs::remove_file(&part_path);
                        }
                        return Ok(());
                    }
                } else if !scheduler.is_all_done() {
                    drop(file);
                    return Err(first_err.unwrap_or_else(|| {
                        CoreError::Protocol("Download stopped before all segments completed".into())
                    }));
                } else {
                    tokio::task::spawn_blocking(move || file.sync_data())
                        .await
                        .map_err(|e| CoreError::State(e.to_string()))??;
                }
            } else {
                // Single-stream path: consumes already-open `initial_resp` without a 2nd GET!
                self.run_single_stream(
                    id,
                    &clients.auto,
                    &final_url,
                    &task.headers,
                    initial_resp,
                    &part_path,
                    &ctrl,
                )
                .await?;
                if ctrl.is_stopped() {
                    if ctrl.reason() == Some(StopReason::Cancel) {
                        PartResumeMeta::remove(&part_path);
                        let _ = fs::remove_file(&part_path);
                    }
                    return Ok(());
                }
            }
        }

        // Atomic zero-copy completion: rename `.part` -> final path & clean up `.meta`!
        PartResumeMeta::remove(&part_path);
        #[cfg(windows)]
        {
            if final_path.exists() {
                let _ = fs::remove_file(&final_path);
            }
        }
        fs::rename(&part_path, &final_path)?;

        // Automatically promote downloaded `.torrent` files (<= 32 MiB) into live P2P downloads
        // so pasting a `https://.../*.torrent` URL fetches the actual content in one step.
        let actual_len = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0);
        if actual_len <= 32 * 1024 * 1024 && is_local_torrent_file(&final_path) {
            if let Ok(summary) = inspect_local_torrent_file(&final_path) {
                let abs_torrent =
                    fs::canonicalize(&final_path).unwrap_or_else(|_| final_path.clone());
                let promoted_task = {
                    let mut st = self.inner.state.lock().unwrap();
                    let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) else {
                        return Ok(());
                    };
                    let custom_keep = t.custom_filename
                        && !t.filename.trim().is_empty()
                        && !t.filename.trim().to_ascii_lowercase().ends_with(".torrent");
                    let effective_name = if custom_keep {
                        t.filename.clone()
                    } else {
                        t.custom_filename = false;
                        if summary.display_name.is_empty() {
                            t.filename.clone()
                        } else {
                            summary.display_name.clone()
                        }
                    };
                    let (_output_folder, bt_final_path) = resolve_torrent_paths(
                        &t.save_dir,
                        &effective_name,
                        summary.is_directory,
                        summary.single_file_rel.as_deref(),
                    );
                    let bt_part_path = t.save_dir.join(format!(
                        ".boltdl-bt-{}",
                        &summary.info_hash[..summary.info_hash.len().min(12)]
                    ));
                    t.kind = TaskKind::Torrent;
                    t.url = abs_torrent.to_string_lossy().into_owned();
                    t.final_url = None;
                    t.filename = effective_name;
                    t.is_directory = summary.is_directory;
                    t.headers.clear();
                    t.final_path = bt_final_path;
                    t.part_path = bt_part_path;
                    t.total_size = Some(summary.total_size);
                    t.downloaded_bytes = 0;
                    t.supports_range = true;
                    t.etag = Some(summary.info_hash);
                    t.last_modified = None;
                    t.connections = 1;
                    t.active_workers = 0;
                    t.peers_connected = 0;
                    t.peers_seen = 0;
                    t.bt_phase = BtPhase::CheckingFiles;
                    t.status = TaskStatus::Probing;
                    t.segments.clear();
                    t.speed_bps = 0;
                    t.eta_secs = None;
                    t.completed_at = None;
                    t.clone()
                };
                ctrl.bytes_counter.store(0, Ordering::Release);
                *ctrl.scheduler.lock().unwrap() = None;
                self.schedule_persist();
                let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
                return self.run_torrent_task(id, promoted_task, ctrl).await;
            }
        }

        // Optional paired audio-track fetch + lossless `ffmpeg -c copy` mux for separated streams.
        if let Some(audio_url) = task.audio_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let (lang, prefer_system) = {
                let st = self.inner.state.lock().unwrap();
                (st.config.language, st.config.prefer_system_media_tools)
            };
            {
                let mut st = self.inner.state.lock().unwrap();
                if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                    t.media_phase = MediaPhase::Merging;
                    t.status_detail = Some(match lang {
                        crate::i18n::Language::ZhCn => "正在下载音频轨并无损合并...".to_string(),
                        crate::i18n::Language::EnUs => "Downloading audio track & muxing...".to_string(),
                    });
                }
            }
            let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

            let parent_dir = final_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| task.save_dir.clone());
            let ext = final_path
                .extension()
                .and_then(|e| e.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("mp4");
            let audio_tmp = parent_dir.join(format!(".boltdl-audio-{id}.tmp"));
            let merged_tmp = parent_dir.join(format!(".boltdl-mux-{id}.{ext}"));

            let tools = detect_media_tools(&self.tools_data_dir(), prefer_system);
            if tools.ffmpeg.is_some() {
                if self
                    .download_companion_track(&clients.auto, audio_url, &task.headers, &audio_tmp)
                    .await
                    .is_ok()
                {
                    if crate::media::mux_video_and_audio(&tools, &final_path, &audio_tmp, &merged_tmp)
                        .await
                        .is_ok()
                        && fs::metadata(&merged_tmp).map(|m| m.len() > 0).unwrap_or(false)
                    {
                        let _ = fs::remove_file(&final_path);
                        let _ = fs::rename(&merged_tmp, &final_path);
                    }
                }
            }
            let _ = fs::remove_file(&audio_tmp);
            let _ = fs::remove_file(&merged_tmp);

            {
                let mut st = self.inner.state.lock().unwrap();
                if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                    t.media_phase = MediaPhase::None;
                    t.status_detail = None;
                }
            }
        }

        let done_filename = {
            let mut st = self.inner.state.lock().unwrap();
            let mut name = String::new();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                let actual_len = fs::metadata(&final_path)
                    .map(|m| m.len())
                    .unwrap_or(t.downloaded_bytes);
                t.total_size = Some(actual_len);
                t.downloaded_bytes = actual_len;
                t.media_progress_pct = None;
                t.status = TaskStatus::Completed;
                t.speed_bps = 0;
                t.eta_secs = Some(0);
                t.active_workers = 0;
                t.completed_at = Some(now_unix_secs());
                name = t.filename.clone();
            }
            name
        };
        self.schedule_persist();
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        let _ = self.inner.events.send(EngineEvent::TaskCompleted {
            id,
            filename: done_filename,
        });
        Ok(())
    }

    async fn download_companion_track(
        &self,
        client: &Client,
        url: &str,
        headers: &[(String, String)],
        dest: &std::path::Path,
    ) -> CoreResult<()> {
        use tokio::io::AsyncWriteExt;
        let mut req = client.get(url);
        for (k, v) in headers {
            if k.eq_ignore_ascii_case("range") || k.eq_ignore_ascii_case("host") {
                continue;
            }
            req = req.header(k.as_str(), v.as_str());
        }
        let mut resp = req.send().await?;
        if !resp.status().is_success() {
            return Err(CoreError::Protocol(format!(
                "Audio companion track HTTP {}",
                resp.status()
            )));
        }
        let mut file = tokio::fs::File::create(dest).await?;
        while let Some(chunk) = resp.chunk().await? {
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_single_stream(
        &self,
        id: TaskId,
        client: &Client,
        url: &str,
        headers: &[(String, String)],
        initial_resp: Option<Response>,
        part_path: &PathBuf,
        ctrl: &Arc<TaskControl>,
    ) -> CoreResult<()> {
        let mut resp = match initial_resp {
            Some(r) => r,
            None => {
                let r = tokio::select! {
                    res = apply_custom_headers(client.get(url), headers).send() => res?,
                    _ = ctrl.stopped() => return Ok(()),
                };
                if !r.status().is_success() {
                    return Err(status_error(&r));
                }
                r
            }
        };

        let content_len = resp.content_length();
        if let Some(total) = content_len {
            if let Some(parent) = part_path.parent() {
                check_disk_space(parent, total)?;
            }
        }

        // Always truncate existing `.part` on single-stream start so fallback from a larger old file
        // never leaves stale trailing bytes!
        let file = PositionalFile::open_or_create(part_path, content_len, true)?;

        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                if content_len.is_some() {
                    t.total_size = content_len;
                }
                t.active_workers = 1;
            }
        }

        let mut writer = DoubleBufferWriter::new(file.clone());
        let mut offset = 0u64;

        loop {
            if ctrl.is_stopped() {
                break;
            }
            let chunk_res = tokio::select! {
                c = tokio::time::timeout(CHUNK_IDLE_TIMEOUT, resp.chunk()) => {
                    match c {
                        Ok(inner) => inner.map_err(CoreError::Http),
                        Err(_) => Err(CoreError::Protocol("Single-stream read timed out".into())),
                    }
                }
                _ = ctrl.stopped() => break,
            };
            let chunk_opt = match chunk_res {
                Ok(opt) => opt,
                Err(err) => {
                    let _ = writer.finish(|_| {}).await;
                    return Err(err);
                }
            };
            let Some(chunk) = chunk_opt else {
                break;
            };
            if chunk.is_empty() {
                continue;
            }

            self.inner.limiter.acquire(chunk.len(), ctrl).await;
            if ctrl.reason() == Some(StopReason::Cancel) {
                break;
            }

            writer.push(offset, &chunk, |_| {}).await?;
            offset += chunk.len() as u64;
            ctrl.bytes_counter.store(offset, Ordering::Release);
        }

        if ctrl.reason() == Some(StopReason::Cancel) {
            writer.abort_and_release().await;
            drop(writer);
            drop(file);
            return Ok(());
        }

        writer.finish(|_| {}).await?;
        drop(writer);

        if !ctrl.is_stopped() {
            if let Some(expected) = content_len {
                if offset != expected {
                    return Err(CoreError::Protocol(format!(
                        "Stream ended prematurely at {offset}/{expected} bytes"
                    )));
                }
            }
            file.set_len(offset)?;
        }

        tokio::task::spawn_blocking(move || file.sync_data())
            .await
            .map_err(|e| CoreError::State(e.to_string()))??;

        let mut st = self.inner.state.lock().unwrap();
        if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
            t.downloaded_bytes = offset;
            if let Some(total) = t.total_size {
                t.segments = vec![SegmentProgress {
                    id: 0,
                    start: 0,
                    end: total,
                    downloaded: offset.min(total),
                    active: false,
                }];
            }
        }
        Ok(())
    }

    fn spawn_telemetry_loop(&self) {
        let mgr = self.clone();
        let inner = self.inner.clone();
        let rt = inner.rt_handle.clone();
        rt.spawn(async move {
            let mut last_bytes: HashMap<TaskId, u64> = HashMap::new();
            let mut ema_speed: HashMap<TaskId, f64> = HashMap::new();
            let mut last_tick = Instant::now();
            let mut last_save = Instant::now();

            loop {
                let active_controls: Vec<(TaskId, Arc<TaskControl>)> = {
                    let ctrls = inner.controls.lock().unwrap();
                    ctrls.iter().map(|(&id, c)| (id, c.clone())).collect()
                };

                if active_controls.is_empty() {
                    last_bytes.clear();
                    ema_speed.clear();
                    // Sleep with zero CPU usage until a download starts!
                    inner.wake_ticker.notified().await;
                    last_tick = Instant::now();
                    last_save = Instant::now();
                    continue;
                }

                tokio::time::sleep(Duration::from_millis(150)).await;
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().max(0.05);
                last_tick = now;

                let should_persist = now.duration_since(last_save) >= Duration::from_secs(1);
                if should_persist {
                    last_save = now;
                }

                let mut sidecars_to_save: Vec<(PathBuf, PartResumeMeta)> = Vec::new();
                {
                    let mut st = inner.state.lock().unwrap();
                    for (id, ctrl) in &active_controls {
                        let cur_bytes = ctrl.bytes_counter.load(Ordering::Acquire);
                        let prev = last_bytes.insert(*id, cur_bytes).unwrap_or(cur_bytes);
                        let inst_speed = cur_bytes.saturating_sub(prev) as f64 / dt;
                        let smooth = ema_speed
                            .entry(*id)
                            .and_modify(|s| *s = *s * 0.65 + inst_speed * 0.35)
                            .or_insert(inst_speed);
                        let speed_bps = (*smooth).max(0.0) as u64;

                        let seg_snap = ctrl
                            .scheduler
                            .lock()
                            .unwrap()
                            .as_ref()
                            .map(|s| (s.snapshot(), s.active_worker_count()));

                        if let Some(t) = st.tasks.iter_mut().find(|t| t.id == *id) {
                            if t.is_torrent() || t.is_media() {
                                continue;
                            }
                            t.downloaded_bytes = match t.total_size {
                                Some(total) => cur_bytes.min(total),
                                None => cur_bytes,
                            };
                            t.speed_bps = speed_bps;
                            t.eta_secs = t
                                .total_size
                                .and_then(|total| estimate_eta_secs(total, t.downloaded_bytes, speed_bps));
                            if let Some((segs, active_w)) = seg_snap {
                                t.segments = segs;
                                t.active_workers = active_w;
                            }
                            if should_persist
                                && !inner.store.is_persistent()
                                && !t.segments.is_empty()
                            {
                                sidecars_to_save.push((t.part_path.clone(), PartResumeMeta::from_task(t)));
                            }
                        }
                    }
                }

                if should_persist {
                    mgr.schedule_persist();
                    if !sidecars_to_save.is_empty() {
                        tokio::task::spawn_blocking(move || {
                            for (part_path, meta) in sidecars_to_save {
                                let _ = meta.save(&part_path);
                            }
                        });
                    }
                }

                let _ = inner.events.send(EngineEvent::SnapshotUpdated);
            }
        });
    }
}

fn remove_selected_files(root: &std::path::Path, files: &crate::model::TorrentSelection) {
    if root.is_symlink() {
        return;
    }
    for relative in &files.owned {
        let mut path = root.to_path_buf();
        if !relative.components().all(|component| {
            let std::path::Component::Normal(part) = component else {
                return false;
            };
            path.push(part);
            !path.is_symlink()
        }) {
            continue;
        }
        let _ = fs::remove_file(&path);
        while path.pop() && path != root && path.starts_with(root) {
            if fs::remove_dir(&path).is_err() {
                break;
            }
        }
    }
    let _ = fs::remove_dir(root);
}

fn remove_file_or_dir(path: &std::path::Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

fn collect_reserved_paths(tasks: &[DownloadTask], exclude_id: Option<TaskId>) -> HashSet<PathBuf> {
    let mut set = HashSet::new();
    for t in tasks {
        if Some(t.id) == exclude_id || matches!(t.status, TaskStatus::Canceled) {
            continue;
        }
        set.insert(t.final_path.clone());
        if !matches!(t.status, TaskStatus::Completed) {
            set.insert(t.part_path.clone());
        }
    }
    set
}

#[allow(clippy::too_many_arguments)]
async fn run_segment_worker(
    client: Client,
    url: String,
    if_range: Option<String>,
    headers: Vec<(String, String)>,
    mut seed: Option<(Arc<SegmentHandle>, Response)>,
    scheduler: Arc<DynamicScheduler>,
    file: PositionalFile,
    ctrl: Arc<TaskControl>,
    limiter: Arc<RateLimiter>,
    fallback_single: Arc<AtomicBool>,
    fatal_abort: Arc<AtomicBool>,
    alive_workers: Arc<AtomicUsize>,
) -> CoreResult<()> {
    let mut retries = 0usize;
    let mut retired = false;

    let res = async {
        while !ctrl.is_stopped()
            && !fallback_single.load(Ordering::Acquire)
            && !fatal_abort.load(Ordering::Acquire)
        {
            if scheduler.is_all_done() {
                break;
            }

            let (seg, preopened_resp) = if let Some((s, r)) = seed.take() {
                (s, Some(r))
            } else if let Some(s) = scheduler.acquire_work() {
                (s, None)
            } else {
                // Standby mode: if other workers are finishing tiny tail chunks, wait to assist if any retry/requeue occurs!
                if alive_workers.load(Ordering::Acquire) <= 1 || scheduler.is_all_done() {
                    break;
                }
                tokio::select! {
                    _ = scheduler.notify.notified() => continue,
                    _ = ctrl.stopped() => break,
                }
            };

            let result = download_one_segment(
                &client,
                &url,
                if_range.as_deref(),
                &headers,
                preopened_resp,
                &seg,
                &file,
                &ctrl,
                &limiter,
                &fallback_single,
                &fatal_abort,
            )
            .await;

            match result {
                Ok(()) => {
                    retries = 0;
                    let lost = scheduler.release_work(&seg, false);
                    if lost > 0 {
                        sub_saturating(&ctrl.bytes_counter, lost);
                    }
                }
                Err(err) => {
                    let stopped = ctrl.is_stopped()
                        || fallback_single.load(Ordering::Acquire)
                        || fatal_abort.load(Ordering::Acquire);
                    let lost = scheduler.release_work(&seg, !stopped);
                    if lost > 0 {
                        sub_saturating(&ctrl.bytes_counter, lost);
                    }
                    if stopped {
                        return Ok(());
                    }

                    // Fatal HTTP errors (401/403/404) fail fast after 1 retry check.
                    if err.is_fatal_http() && retries >= 1 {
                        fatal_abort.store(true, Ordering::Release);
                        scheduler.notify.notify_waiters();
                        return Err(err);
                    }

                    // Adaptive concurrency step-down on HTTP 429 / 503 per-IP rate limiting!
                    if err.is_rate_limited() {
                        let mut stepped_down = false;
                        let mut cur = alive_workers.load(Ordering::Acquire);
                        while cur > 2 {
                            match alive_workers.compare_exchange_weak(
                                cur,
                                cur - 1,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            ) {
                                Ok(_) => {
                                    stepped_down = true;
                                    break;
                                }
                                Err(actual) => cur = actual,
                            }
                        }
                        if stepped_down {
                            retired = true;
                            scheduler.notify.notify_waiters();
                            return Ok(());
                        }
                    }

                    retries += 1;
                    if retries > MAX_SEGMENT_RETRIES {
                        // If other healthy workers are still alive, let them pick up the requeued segment!
                        if alive_workers.load(Ordering::Acquire) > 1 {
                            retired = true;
                            alive_workers.fetch_sub(1, Ordering::AcqRel);
                            scheduler.notify.notify_waiters();
                            return Ok(());
                        }
                        return Err(err);
                    }

                    // Survival backoff across Wi-Fi drops / proxy switches: 0.5s, 1s, 2s, 4s, 8s, 12s, 16s, 20s (~63.5s total)
                    let default_ms = match retries {
                        1 => 500,
                        2 => 1_000,
                        3 => 2_000,
                        4 => 4_000,
                        5 => 8_000,
                        6 => 12_000,
                        7 => 16_000,
                        _ => 20_000,
                    };
                    let backoff = err
                        .retry_after_secs()
                        .map(Duration::from_secs)
                        .unwrap_or_else(|| Duration::from_millis(default_ms));

                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        _ = ctrl.stopped() => return Ok(()),
                    }
                }
            }
        }
        Ok(())
    }
    .await;

    if !retired {
        alive_workers.fetch_sub(1, Ordering::AcqRel);
    }
    scheduler.notify.notify_waiters();
    res
}

fn sub_saturating(atom: &AtomicU64, delta: u64) {
    let mut cur = atom.load(Ordering::Relaxed);
    while let Err(actual) = atom.compare_exchange_weak(
        cur,
        cur.saturating_sub(delta),
        Ordering::Relaxed,
        Ordering::Relaxed,
    ) {
        cur = actual;
    }
}

#[allow(clippy::too_many_arguments)]
async fn download_one_segment(
    client: &Client,
    url: &str,
    if_range: Option<&str>,
    headers: &[(String, String)],
    preopened_resp: Option<Response>,
    seg: &Arc<SegmentHandle>,
    file: &PositionalFile,
    ctrl: &Arc<TaskControl>,
    limiter: &Arc<RateLimiter>,
    fallback_single: &Arc<AtomicBool>,
    fatal_abort: &Arc<AtomicBool>,
) -> CoreResult<()> {
    let mut resp = match preopened_resp {
        Some(r) => r,
        None => {
            let (start_cur, end_excl) = seg.current_range();
            if start_cur >= end_excl {
                return Ok(());
            }

            let range_header = format!("bytes={}-{}", start_cur, end_excl - 1);
            let mut req = apply_custom_headers(client.get(url), headers).header(RANGE, range_header);
            if let Some(ir) = if_range {
                req = req.header(IF_RANGE, ir);
            }

            let r = tokio::select! {
                res = req.send() => res?,
                _ = ctrl.stopped() => return Ok(()),
            };

            let status = r.status();
            if status == StatusCode::OK {
                // Server rejected Range / If-Range (remote file updated) -> clean fallback to single-stream!
                fallback_single.store(true, Ordering::Release);
                return Ok(());
            }
            if status != StatusCode::PARTIAL_CONTENT {
                return Err(status_error(&r));
            }
            r
        }
    };

    let mut writer = DoubleBufferWriter::new(file.clone());
    let mut window_start = Instant::now();
    let mut window_bytes = 0u64;

    let stream_err: Option<CoreError> = loop {
        if ctrl.is_stopped()
            || fallback_single.load(Ordering::Acquire)
            || fatal_abort.load(Ordering::Acquire)
        {
            break None;
        }

        let chunk_res = tokio::select! {
            c = tokio::time::timeout(CHUNK_IDLE_TIMEOUT, resp.chunk()) => {
                match c {
                    Ok(inner) => inner.map_err(CoreError::Http),
                    Err(_) => Err(CoreError::Protocol("Segment socket idle timeout".into())),
                }
            }
            _ = ctrl.stopped() => break None,
        };

        let chunk_opt = match chunk_res {
            Ok(opt) => opt,
            Err(e) => break Some(e),
        };
        let Some(chunk) = chunk_opt else {
            break None;
        };
        if chunk.is_empty() {
            continue;
        }

        let Some((write_off, take)) = seg.claim(chunk.len()) else {
            // Segment end was dynamically shrunk by work-stealing and reached cleanly!
            break None;
        };

        limiter.acquire(take, ctrl).await;
        if ctrl.reason() == Some(StopReason::Cancel) {
            break None;
        }

        if let Err(write_err) = writer
            .push(write_off, &chunk[..take], |flushed| {
                seg.commit_flushed(flushed);
            })
            .await
        {
            break Some(write_err);
        }

        ctrl.bytes_counter.fetch_add(take as u64, Ordering::Relaxed);
        window_bytes += take as u64;

        // Detect throttled "zombie" CDN connections (< 4 KiB/s unthrottled for 8s) and reconnect fresh!
        let win_elapsed = window_start.elapsed();
        if win_elapsed >= STALL_CHECK_WINDOW {
            let win_bps = window_bytes as f64 / win_elapsed.as_secs_f64();
            window_start = Instant::now();
            window_bytes = 0;
            if !limiter.is_limited() && win_bps < STALL_MIN_BPS {
                break Some(CoreError::Protocol(
                    "Slow straggler connection detected, reconnecting".into(),
                ));
            }
        }

        if take < chunk.len() {
            // Reached the exact dynamically updated boundary!
            break None;
        }
    };

    if ctrl.reason() == Some(StopReason::Cancel) {
        writer.abort_and_release().await;
        return Ok(());
    }

    // Always flush any validly received bytes in RAM to disk even when the socket errored mid-stream!
    let flush_res = writer
        .finish(|flushed| {
            seg.commit_flushed(flushed);
        })
        .await;

    if let Err(io_err) = flush_res {
        return Err(io_err);
    }
    if let Some(err) = stream_err {
        return Err(err);
    }

    // Verify we actually flushed `[start, current_end)` unless stopped/fallback.
    if !ctrl.is_stopped()
        && !fallback_single.load(Ordering::Acquire)
        && !fatal_abort.load(Ordering::Acquire)
    {
        let (flushed, end) = seg.flushed_range();
        if flushed < end {
            return Err(CoreError::Protocol(format!(
                "Segment stream ended prematurely at {flushed}/{end}"
            )));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_range_server(payload: Arc<Vec<u8>>, allow_range: bool) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = payload.clone();
                tokio::spawn(async move {
                    let mut req_buf = vec![0u8; 4096];
                    loop {
                        let Ok(n) = sock.read(&mut req_buf).await else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        let req_str = String::from_utf8_lossy(&req_buf[..n]);
                        let is_head = req_str.starts_with("HEAD ");
                        let range_line = req_str
                            .lines()
                            .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                            .map(|l| l.split_once(':').unwrap().1.trim().to_string());

                        if allow_range {
                            if let Some(rng) = range_line {
                                if let Some(spec) = rng.strip_prefix("bytes=") {
                                    let (s, e) = spec.split_once('-').unwrap();
                                    let start: usize = s.parse().unwrap();
                                    let end: usize = if e.trim().is_empty() {
                                        data.len() - 1
                                    } else {
                                        e.trim().parse::<usize>().unwrap().min(data.len() - 1)
                                    };
                                    let slice = &data[start..=end];
                                    let hdr = format!(
                                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nContent-Disposition: attachment; filename=\"sample.bin\"\r\nConnection: keep-alive\r\n\r\n",
                                        slice.len(),
                                        start,
                                        end,
                                        data.len()
                                    );
                                    let _ = sock.write_all(hdr.as_bytes()).await;
                                    if !is_head {
                                        if start == 0 && slice.len() > 64 * 1024 {
                                            for piece in slice.chunks(32 * 1024) {
                                                if sock.write_all(piece).await.is_err() {
                                                    break;
                                                }
                                                tokio::time::sleep(Duration::from_millis(2)).await;
                                            }
                                        } else {
                                            let _ = sock.write_all(slice).await;
                                        }
                                    }
                                    continue;
                                }
                            }
                        }

                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{}Content-Disposition: attachment; filename=\"sample.bin\"\r\nConnection: keep-alive\r\n\r\n",
                            data.len(),
                            if allow_range {
                                "Accept-Ranges: bytes\r\n"
                            } else {
                                ""
                            }
                        );
                        let _ = sock.write_all(hdr.as_bytes()).await;
                        if !is_head {
                            let _ = sock.write_all(&data).await;
                        }
                    }
                });
            }
        });

        format!("http://127.0.0.1:{}/download/sample.bin", addr.port())
    }

    #[tokio::test]
    async fn test_multi_segment_download_and_sha256_integrity() {
        let size = 4 * 1024 * 1024 + 1337; // ~4 MiB non-aligned size
        let payload: Vec<u8> = (0..size).map(|i| ((i * 31 + 17) % 251) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let url = spawn_mock_range_server(Arc::new(payload), true).await;
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_runtime(tmp_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();
        let mut cfg = mgr.config();
        cfg.default_dir = tmp_dir.clone();
        cfg.min_split_bytes = 256 * 1024;
        mgr.update_config(cfg).unwrap();

        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: None,
                connections: Some(8),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("Download failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("download timed out");

        let actual_hash = mgr.verify_sha256_async(id).await.unwrap();
        assert_eq!(actual_hash, expected_hash);

        let task = mgr.get_task(id).unwrap();
        assert!(task.segments.len() >= 8);
        assert_eq!(task.downloaded_bytes, size as u64);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_non_range_single_stream_fallback_truncates_stale_part() {
        let size = 512 * 1024 + 77;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 13) % 256) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let url = spawn_mock_range_server(Arc::new(payload), false).await;
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_norng_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_runtime(tmp_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();
        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: None,
                connections: Some(8),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(EngineEvent::TaskCompleted { id: done_id, .. }) = rx.recv().await {
                    if done_id == id {
                        break;
                    }
                }
            }
        })
        .await
        .expect("fallback download timed out");

        assert_eq!(mgr.verify_sha256_async(id).await.unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_midstream_disconnect_retry_preserves_exact_sha256() {
        // Simulates TCP disconnect mid-segment (after 100 KiB, while bytes are in RAM buffer!)
        // to prove zero-hole recovery.
        let size = 2 * 1024 * 1024 + 333;
        let payload = Arc::new(
            (0..size)
                .map(|i| ((i * 19 + 5) % 251) as u8)
                .collect::<Vec<u8>>(),
        );
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(payload.as_slice());
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let drop_once = Arc::new(AtomicBool::new(true));
        let srv_data = payload.clone();
        let drop_flag = drop_once.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let data = srv_data.clone();
                let flag = drop_flag.clone();
                tokio::spawn(async move {
                    let mut req_buf = vec![0u8; 4096];
                    let Ok(n) = sock.read(&mut req_buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    let req_str = String::from_utf8_lossy(&req_buf[..n]);
                    let spec = req_str
                        .lines()
                        .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                        .and_then(|l| l.split_once(':'))
                        .and_then(|(_, v)| v.trim().strip_prefix("bytes="))
                        .unwrap_or("0-");
                    let (s, e) = spec.split_once('-').unwrap();
                    let start: usize = s.parse().unwrap();
                    let end: usize = if e.trim().is_empty() {
                        data.len() - 1
                    } else {
                        e.trim().parse::<usize>().unwrap().min(data.len() - 1)
                    };
                    let slice = &data[start..=end];
                    let hdr = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        slice.len(),
                        start,
                        end,
                        data.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    if start > 0 && slice.len() > 120 * 1024 && flag.swap(false, Ordering::AcqRel) {
                        // Abruptly sever TCP after 100 KiB (smaller than 512 KiB buffer)!
                        let _ = sock.write_all(&slice[..100 * 1024]).await;
                        return;
                    }
                    let _ = sock.write_all(slice).await;
                });
            }
        });

        let url = format!("http://127.0.0.1:{}/flaky.bin", addr.port());
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_flaky_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("flaky.bin".into()),
                connections: Some(4),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("Flaky download failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("flaky download timed out");

        assert_eq!(mgr.verify_sha256_async(id).await.unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_pause_and_resume_preserves_exact_sha256() {
        let size = 3 * 1024 * 1024 + 511;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 7 + 3) % 253) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let url = spawn_mock_range_server(Arc::new(payload), true).await;
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_pr_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_runtime(tmp_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();
        let mut cfg = mgr.config();
        cfg.default_dir = tmp_dir.clone();
        cfg.min_split_bytes = 256 * 1024;
        mgr.update_config(cfg).unwrap();

        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("resumable.bin".into()),
                connections: Some(4),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(12)).await;
        let _ = mgr.pause(id);
        tokio::time::sleep(Duration::from_millis(25)).await;
        if let Some(t) = mgr.get_task(id) {
            if !matches!(t.status, TaskStatus::Completed) {
                mgr.resume(id).unwrap();
            }
        }

        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let Some(t) = mgr.get_task(id) {
                    if matches!(t.status, TaskStatus::Completed) {
                        break;
                    }
                }
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("Resume failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("resumed download timed out");

        let task = mgr.get_task(id).unwrap();
        assert_eq!(task.filename, "resumable.bin");
        assert_eq!(mgr.verify_sha256_async(id).await.unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_batch_duplicate_urls_do_not_collide_on_part_path() {
        let tmp_dir =
            std::env::temp_dir().join(format!("boltdl_test_batch_dedup_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut cfg = mgr.config();
        cfg.default_dir = tmp_dir.clone();
        mgr.update_config(cfg).unwrap();

        // Pause immediately via unreachable port or inspect queued paths:
        let results = mgr.add_batch_urls(
            "http://127.0.0.1:9/a/archive.zip\nhttp://127.0.0.1:9/b/archive.zip\nhttp://127.0.0.1:9/c/archive.zip",
            Some(tmp_dir.clone()),
            None,
            Some(1),
        );
        let ids: Vec<TaskId> = results.into_iter().map(|r| r.unwrap()).collect();
        for &id in &ids {
            let _ = mgr.pause(id);
        }

        let names: HashSet<String> = ids
            .iter()
            .map(|&id| mgr.get_task(id).unwrap().filename)
            .collect();
        assert_eq!(names.len(), 3, "each concurrent queued task must get a unique path");

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_close_decision_policy() {
        let uniq = now_unix_secs();
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_close_policy_{uniq}"));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_runtime(tmp_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();

        assert!(!mgr.has_active_tasks());
        assert_eq!(mgr.close_decision(), CloseDecision::Minimize);

        let mut cfg = mgr.config();
        cfg.minimize_to_tray = false;
        mgr.update_config(cfg.clone()).unwrap();
        assert_eq!(mgr.close_decision(), CloseDecision::QuitDirectly);

        let id = mgr
            .add_download(DownloadRequest {
                url: "http://127.0.0.1:9/unreachable.bin".to_string(),
                save_dir: Some(tmp_dir.clone()),
                filename: Some("pending.bin".into()),
                connections: Some(1),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();
        assert!(mgr.has_active_tasks());
        assert_eq!(mgr.close_decision(), CloseDecision::ConfirmQuit);

        mgr.pause(id).unwrap();
        assert!(!mgr.has_active_tasks());
        assert_eq!(mgr.close_decision(), CloseDecision::QuitDirectly);

        cfg.minimize_to_tray = true;
        mgr.update_config(cfg).unwrap();
        assert_eq!(mgr.close_decision(), CloseDecision::Minimize);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_ephemeral_cli_sidecar_resume_and_url_refresh() {
        let size = 3 * 1024 * 1024 + 901;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 23 + 11) % 251) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let url1 = spawn_mock_range_server(Arc::new(payload.clone()), true).await;
        let url2 = spawn_mock_range_server(Arc::new(payload), true).await;
        let tmp_dir =
            std::env::temp_dir().join(format!("boltdl_test_sidecar_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        // Run 1: start download in ephemeral CLI mode, wait until mid-flight, then gracefully shut down!
        {
            let mgr1 =
                DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
            let mut cfg1 = mgr1.config();
            cfg1.min_split_bytes = 256 * 1024;
            mgr1.update_config(cfg1).unwrap();
            let id1 = mgr1
                .add_download(DownloadRequest {
                    url: url1.clone(),
                    save_dir: Some(tmp_dir.clone()),
                    filename: Some("cli_resume.bin".into()),
                    connections: Some(2),
                    headers: Vec::new(),
                    ..Default::default()
                })
                .unwrap();
            for _ in 0..40 {
                if tmp_dir.join("cli_resume.bin.boltdl.part").exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            let _ = id1;
            mgr1.shutdown_async().await;
        }

        // If localhost finished all 3 MiB before shutdown, remove final file only if needed;
        // otherwise verify `.part.meta` sidecar resume + URL refresh!
        if tmp_dir.join("cli_resume.bin").exists() {
            let actual = crate::storage::compute_sha256(&tmp_dir.join("cli_resume.bin")).unwrap();
            assert_eq!(actual, expected_hash);
            let _ = fs::remove_dir_all(&tmp_dir);
            return;
        }

        // Run 2: brand-new ephemeral manager resumes from `.boltdl.part.meta` without duplicating!
        let mgr2 =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut rx = mgr2.subscribe();
        let id2 = mgr2
            .add_download(DownloadRequest {
                url: url1,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("cli_resume.bin".into()),
                connections: Some(4),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        // Also exercise live expired-URL refresh (`update_task_url`) mid-resume!
        let _ = mgr2.update_task_url(id2, &url2);

        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                if let Some(t) = mgr2.get_task(id2) {
                    if matches!(t.status, TaskStatus::Completed) {
                        break;
                    }
                }
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id2 => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id2 => {
                        panic!("Ephemeral sidecar resume failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("sidecar resume timed out");

        let task = mgr2.get_task(id2).unwrap();
        assert_eq!(task.filename, "cli_resume.bin");
        assert_eq!(mgr2.verify_sha256_async(id2).await.unwrap(), expected_hash);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_thunder_link_e2e_download_keeps_bt_lazy() {
        let size = 384 * 1024 + 19;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 29 + 11) % 256) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let http_url = spawn_mock_range_server(Arc::new(payload), true).await;
        let wrapped = format!("AA{http_url}ZZ");
        // Standard Base64 encode for thunder://
        const TBL: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for chunk in wrapped.as_bytes().chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
            let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
            let n = (b0 << 16) | (b1 << 8) | b2;
            b64.push(TBL[((n >> 18) & 0x3F) as usize] as char);
            b64.push(TBL[((n >> 12) & 0x3F) as usize] as char);
            b64.push(if chunk.len() > 1 {
                TBL[((n >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            b64.push(if chunk.len() > 2 {
                TBL[(n & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        let thunder_url = format!("thunder://{b64}");

        let tmp_dir = std::env::temp_dir().join(format!(
            "boltdl_test_thunder_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url: thunder_url,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("thunder_out.bin".into()),
                connections: Some(4),
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("thunder download failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("thunder download timed out");

        assert_eq!(mgr.verify_sha256_async(id).await.unwrap(), expected_hash);
        // Crucial invariant: HTTP / thunder-HTTP downloads must NEVER initialize the BT session!
        assert!(!mgr.inner.bt.has_active_session());

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_p2p_torrent_e2e_download_from_local_seeder() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("boltdl_test_p2p_{uniq}"));
        let seed_dir = root.join("seeder");
        let dl_dir = root.join("downloader");
        fs::create_dir_all(&seed_dir).unwrap();
        fs::create_dir_all(&dl_dir).unwrap();

        let size = 256 * 1024 + 513;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 37 + 3) % 256) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        let src_file = seed_dir.join("p2p_payload.bin");
        fs::write(&src_file, &payload).unwrap();

        // 1. Start a local BitTorrent seeder listening on 127.0.0.1:<random_port>
        let seeder = librqbit::Session::new_with_opts(
            seed_dir.clone(),
            librqbit::SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    mode: librqbit::ListenerMode::TcpOnly,
                    listen_addr: "127.0.0.1:0".parse().unwrap(),
                    enable_upnp_port_forwarding: false,
                    ipv4_only: true,
                    ..Default::default()
                }),
                ipv4_only: true,
                ..Default::default()
            },
        )
        .await
        .expect("seeder session init failed");

        let seeder_port = seeder.listen_addr().expect("seeder listen addr").port();

        // 2. Start a minimal localhost HTTP tracker advertising the local seeder peer
        let tracker_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tracker_port = tracker_listener.local_addr().unwrap().port();
        let tracker_task = tokio::spawn(async move {
            let mut peer_compact = [0u8; 6];
            peer_compact[0..4].copy_from_slice(&[127, 0, 0, 1]);
            peer_compact[4..6].copy_from_slice(&seeder_port.to_be_bytes());
            let mut body = Vec::new();
            body.extend_from_slice(b"d8:intervali30e5:peers6:");
            body.extend_from_slice(&peer_compact);
            body.push(b'e');
            let resp_hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            loop {
                let Ok((mut sock, _)) = tracker_listener.accept().await else {
                    break;
                };
                let hdr = resp_hdr.clone();
                let b = body.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&b).await;
                });
            }
        });

        let tracker_url = format!("http://127.0.0.1:{tracker_port}/announce");
        let (created, _seed_handle) = seeder
            .create_and_serve_torrent(
                &src_file,
                librqbit::CreateTorrentOptions {
                    name: Some("p2p_payload.bin"),
                    trackers: vec![tracker_url],
                    piece_length: Some(16384),
                },
            )
            .await
            .expect("create_and_serve_torrent failed");

        let torrent_path = root.join("p2p_payload.torrent");
        fs::write(&torrent_path, created.as_bytes().unwrap()).unwrap();

        // 3. Download via BoltDL's DownloadManager using the local .torrent file!
        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        assert!(!mgr.inner.bt.has_active_session());

        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url: torrent_path.to_string_lossy().into_owned(),
                save_dir: Some(dl_dir.clone()),
                filename: None,
                connections: None,
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        let initial_task = mgr.get_task(id).unwrap();
        assert!(initial_task.is_torrent());
        assert_eq!(initial_task.extension_badge(), "BT");
        assert_eq!(initial_task.total_size, Some(size as u64));

        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(t) = mgr.get_task(id) {
                    if matches!(t.status, TaskStatus::Completed) {
                        break;
                    }
                }
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("P2P torrent download failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("P2P torrent download timed out");

        let done_task = mgr.get_task(id).unwrap();
        assert_eq!(done_task.status, TaskStatus::Completed);
        assert_eq!(done_task.downloaded_bytes, size as u64);
        assert_eq!(done_task.final_path, dl_dir.join("p2p_payload.bin"));
        assert_eq!(mgr.verify_sha256_async(id).await.unwrap(), expected_hash);

        mgr.shutdown_async().await;
        assert!(!mgr.inner.bt.has_active_session());
        seeder.stop().await;
        tracker_task.abort();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_http_torrent_url_auto_promotes_to_p2p_download() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("boltdl_test_http_torrent_{uniq}"));
        let seed_dir = root.join("seed");
        let dl_dir = root.join("dl");
        fs::create_dir_all(&seed_dir).unwrap();
        fs::create_dir_all(&dl_dir).unwrap();

        let size = 128 * 1024 + 321;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 53 + 11) % 256) as u8).collect();
        let src_file = seed_dir.join("auto_p2p.bin");
        fs::write(&src_file, &payload).unwrap();

        let seeder = librqbit::Session::new_with_opts(
            seed_dir.clone(),
            librqbit::SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    mode: librqbit::ListenerMode::TcpOnly,
                    listen_addr: "127.0.0.1:0".parse().unwrap(),
                    enable_upnp_port_forwarding: false,
                    ipv4_only: true,
                    ..Default::default()
                }),
                ipv4_only: true,
                ..Default::default()
            },
        )
        .await
        .expect("seeder session init failed");
        let seeder_port = seeder.listen_addr().expect("seeder listen addr").port();

        let tracker_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tracker_port = tracker_listener.local_addr().unwrap().port();
        let tracker_task = tokio::spawn(async move {
            let mut peer_compact = [0u8; 6];
            peer_compact[0..4].copy_from_slice(&[127, 0, 0, 1]);
            peer_compact[4..6].copy_from_slice(&seeder_port.to_be_bytes());
            let mut body = Vec::new();
            body.extend_from_slice(b"d8:intervali30e5:peers6:");
            body.extend_from_slice(&peer_compact);
            body.push(b'e');
            let resp_hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            loop {
                let Ok((mut sock, _)) = tracker_listener.accept().await else {
                    break;
                };
                let hdr = resp_hdr.clone();
                let b = body.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = sock.read(&mut buf).await;
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&b).await;
                });
            }
        });

        let tracker_url = format!("http://127.0.0.1:{tracker_port}/announce");
        let (created, _seed_handle) = seeder
            .create_and_serve_torrent(
                &src_file,
                librqbit::CreateTorrentOptions {
                    name: Some("auto_p2p.bin"),
                    trackers: vec![tracker_url],
                    piece_length: Some(16384),
                },
            )
            .await
            .expect("create_and_serve_torrent failed");
        let torrent_bytes = created.as_bytes().unwrap().to_vec();

        // Serve the `.torrent` file over HTTP just like Ubuntu/Debian release mirrors.
        let http_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_port = http_listener.local_addr().unwrap().port();
        let http_bytes = Arc::new(torrent_bytes);
        let http_task = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = http_listener.accept().await else {
                    break;
                };
                let b = http_bytes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = sock.read(&mut buf).await;
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/x-bittorrent\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        b.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&b).await;
                });
            }
        });

        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url: format!("http://127.0.0.1:{http_port}/auto_p2p.bin.torrent"),
                save_dir: Some(dl_dir.clone()),
                filename: None,
                connections: None,
                headers: Vec::new(),
                ..Default::default()
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Some(t) = mgr.get_task(id) {
                    if matches!(t.status, TaskStatus::Completed) {
                        break;
                    }
                }
                match rx.recv().await {
                    Ok(EngineEvent::TaskCompleted { id: done_id, .. }) if done_id == id => break,
                    Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                        panic!("Auto-promoted HTTP .torrent download failed: {error}");
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("Auto-promoted HTTP .torrent download timed out");

        let done_task = mgr.get_task(id).unwrap();
        assert!(done_task.is_torrent());
        assert_eq!(done_task.filename, "auto_p2p.bin");
        assert_eq!(done_task.final_path, dl_dir.join("auto_p2p.bin"));
        assert_eq!(fs::read(&done_task.final_path).unwrap(), payload);

        mgr.shutdown_async().await;
        seeder.stop().await;
        tracker_task.abort();
        http_task.abort();
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_hf_anon_cap_and_token_injection_and_ephemeral_cookies_never_persisted() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let root = std::env::temp_dir().join(format!(
            "boltdl-test-hf-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data_dir = root.join("data");
        let dl_dir = root.join("dl");
        fs::create_dir_all(&dl_dir).unwrap();

        let mgr = DownloadManager::with_runtime(data_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();
        // Set max_concurrent_tasks = 0? No, keep queued/paused by inspecting config behavior:
        // Use invalid local port or pause immediately; better yet test config + task fields before network finishes.
        let mut cfg = mgr.config();
        cfg.default_connections = 16;
        cfg.hf_anon_max_connections = 4;
        cfg.hf_token = None;
        mgr.update_config(cfg).unwrap();

        let id1 = mgr
            .add_download(DownloadRequest {
                url: "https://huggingface.co/org/repo/resolve/main/model.gguf".to_string(),
                save_dir: Some(dl_dir.clone()),
                ..Default::default()
            })
            .unwrap();
        let _ = mgr.pause(id1);
        let t1 = mgr.get_task(id1).unwrap();
        assert_eq!(t1.connections, 4, "anonymous HF download should cap connections to 4");
        assert!(
            !t1.headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("authorization")),
            "no Authorization header without token"
        );

        let mut cfg = mgr.config();
        cfg.hf_token = Some("hf_test_secret_123".to_string());
        mgr.update_config(cfg).unwrap();

        let id2 = mgr
            .add_download(DownloadRequest {
                url: "https://huggingface.co/org/repo/resolve/main/weights.safetensors".to_string(),
                save_dir: Some(dl_dir.clone()),
                ..Default::default()
            })
            .unwrap();
        let _ = mgr.pause(id2);
        let t2 = mgr.get_task(id2).unwrap();
        assert_eq!(t2.connections, 16, "tokenized HF download should lift anonymous cap");
        assert!(
            t2.headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("authorization") && v == "Bearer hf_test_secret_123"
            }),
            "first-party HF host should receive Bearer token"
        );

        // Ephemeral cookies passed for a media task must NEVER appear in state.json!
        let id3 = mgr
            .add_download(DownloadRequest {
                url: "https://video.example.com/watch?v=demo123".to_string(),
                save_dir: Some(dl_dir.clone()),
                media_mode: crate::MediaMode::ForceMedia,
                ephemeral_cookies: vec![EphemeralCookie {
                    domain: ".example.com".to_string(),
                    host_only: false,
                    path: "/".to_string(),
                    secure: true,
                    http_only: true,
                    expiration_date: None,
                    name: "SESSIONID".to_string(),
                    value: "SUPER_SECRET_COOKIE_VALUE".to_string(),
                }],
                ..Default::default()
            })
            .unwrap();
        let _ = mgr.pause(id3);
        let t3 = mgr.get_task(id3).unwrap();
        assert!(t3.is_media());
        assert_eq!(t3.extension_badge(), "VIDEO");

        mgr.shutdown_async().await;
        if let Ok(state_raw) = fs::read_to_string(data_dir.join("state.json")) {
            assert!(
                !state_raw.contains("SUPER_SECRET_COOKIE_VALUE"),
                "ephemeral cookies must never be serialized to state.json"
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn test_html_response_guard_rejects_webpage_unless_allowed() {
        use std::time::{SystemTime, UNIX_EPOCH};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            for _ in 0..4 {
                if let Ok((mut s, _)) = listener.accept().await {
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf).await;
                    let body = b"<!doctype html><html><body>Login Required</body></html>";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(resp.as_bytes()).await;
                    let _ = s.write_all(body).await;
                }
            }
        });

        let root = std::env::temp_dir().join(format!(
            "boltdl-test-html-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let mgr = DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut rx = mgr.subscribe();

        // 1. Default (`allow_html: false`): requesting `.zip` that returns `text/html` must fail cleanly!
        let id_blocked = mgr
            .add_download(DownloadRequest {
                url: format!("http://127.0.0.1:{port}/secret.zip"),
                save_dir: Some(root.clone()),
                ..Default::default()
            })
            .unwrap();
        let fail_msg = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Ok(EngineEvent::TaskFailed { id, error }) = rx.recv().await {
                    if id == id_blocked {
                        return error;
                    }
                }
            }
        })
        .await
        .expect("expected html rejection");
        assert!(fail_msg.contains("text/html"), "unexpected error: {fail_msg}");

        // 2. Explicit `allow_html: true`: completes normally.
        let id_allowed = mgr
            .add_download(DownloadRequest {
                url: format!("http://127.0.0.1:{port}/secret.zip"),
                save_dir: Some(root.clone()),
                allow_html: true,
                ..Default::default()
            })
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Ok(EngineEvent::TaskCompleted { id, .. }) = rx.recv().await {
                    if id == id_allowed {
                        return;
                    }
                }
            }
        })
        .await
        .expect("expected allowed html download to complete");

        mgr.shutdown_async().await;
        server.abort();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_estimate_eta_secs_handles_zero_speed() {
        assert_eq!(estimate_eta_secs(1024, 256, 0), None);
        assert_eq!(estimate_eta_secs(1024, 2048, 0), None);
        assert_eq!(estimate_eta_secs(1024, 256, 128), Some(6));
        assert_eq!(estimate_eta_secs(1024, 2048, 128), Some(0));
    }
    #[tokio::test]
    async fn test_magnet_picker_before_download() {
        let root = std::env::temp_dir().join(format!("boltdl-picker-{}", std::process::id()));
        let seed = root.join("seed");
        let dest = root.join("dest");
        fs::create_dir_all(&seed).unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(seed.join("one.bin"), vec![1u8; 32768]).unwrap();
        fs::write(seed.join("two.bin"), vec![2u8; 65536]).unwrap();
        let seeder = librqbit::Session::new_with_opts(
            seed.clone(),
            librqbit::SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    mode: librqbit::ListenerMode::TcpOnly,
                    listen_addr: "127.0.0.1:0".parse().unwrap(),
                    enable_upnp_port_forwarding: false,
                    ipv4_only: true,
                    ..Default::default()
                }),
                ipv4_only: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let (created, _handle) = seeder
            .create_and_serve_torrent(
                &seed,
                librqbit::CreateTorrentOptions {
                    name: Some("bundle"),
                    trackers: vec![],
                    piece_length: Some(16384),
                },
            )
            .await
            .unwrap();
        let hash = created.meta.info_hash.as_string();
        let addr = seeder.listen_addr().unwrap();
        let mgr =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        mgr.enable_torrent_picker();
        let mut events = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url: format!("magnet:?xt=urn:btih:{hash}&x.pe={addr}"),
                save_dir: Some(dest.clone()),
                ..Default::default()
            })
            .unwrap();
        tokio::time::timeout(Duration::from_secs(20), async {
            let mut prompts = 0;
            loop {
                if let Some(request) = mgr.next_torrent_picker() {
                    assert_eq!(request.files.len(), 2);
                    assert!(!dest.join("bundle").exists());
                    prompts += 1;
                    if prompts == 1 {
                        request.reply.send(vec![]).unwrap();
                    } else {
                        let idx = request
                            .files
                            .iter()
                            .position(|f| f.0.ends_with("one.bin"))
                            .unwrap();
                        request.reply.send(vec![idx]).unwrap();
                    }
                }
                let task = mgr.get_task(id).unwrap();
                match task.status {
                    TaskStatus::Paused => mgr.resume(id).unwrap(),
                    TaskStatus::Completed => {
                        assert_eq!(prompts, 2);
                        assert_eq!(task.torrent_files.unwrap().indices.len(), 1);
                        assert_eq!(task.total_size, Some(32768));
                        assert_eq!(
                            fs::read(task.final_path.join("one.bin")).unwrap(),
                            vec![1u8; 32768]
                        );
                        assert!(
                            fs::metadata(task.final_path.join("two.bin"))
                                .map_or(true, |m| m.len() == 0)
                        );
                        fs::write(task.final_path.join("two.bin"), b"unrelated").unwrap();
                        mgr.remove(id, true).unwrap();
                        assert!(!task.final_path.join("one.bin").exists());
                        assert_eq!(
                            fs::read(task.final_path.join("two.bin")).unwrap(),
                            b"unrelated"
                        );
                        break;
                    }
                    TaskStatus::Failed(e) => panic!("{e}"),
                    _ => {}
                }
                events.recv().await.unwrap();
            }
        })
        .await
        .unwrap();
        seeder.stop().await;
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn test_video_zero_speed_then_pause() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "boltdl-video-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();
        let script = r#"#!/bin/sh
echo 'BOLTDL_PROG:{"status":"downloading","total_bytes":1024,"downloaded_bytes":128,"speed":0.1}'
exec sleep 10
"#;
        for name in ["yt-dlp", "ffmpeg"] {
            let path = tools.join(name);
            fs::write(&path, script).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mgr =
            DownloadManager::with_runtime(root.clone(), tokio::runtime::Handle::current()).unwrap();
        let mut config = mgr.config();
        config.prefer_system_media_tools = false;
        config.media_tools_last_check = now_unix_secs();
        mgr.update_config(config).unwrap();
        let mut events = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url: "https://example.org/watch".into(),
                save_dir: Some(root.clone()),
                media_mode: crate::MediaMode::ForceMedia,
                ..Default::default()
            })
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let task = mgr.get_task(id).unwrap();
                if task.downloaded_bytes == 128 {
                    assert_eq!(task.speed_bps, 0);
                    assert_eq!(task.eta_secs, None);
                    mgr.pause(id).unwrap();
                    break;
                }
                events.recv().await.unwrap();
            }
            while mgr.inner.controls.lock().unwrap().contains_key(&id) {
                events.recv().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(matches!(
            mgr.get_task(id).unwrap().status,
            TaskStatus::Paused
        ));
        mgr.shutdown_async().await;
        let _ = fs::remove_dir_all(root);
    }
}
