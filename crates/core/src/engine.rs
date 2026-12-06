use crate::memory::reclaim_process_memory;
use crate::model::{
    now_unix_secs, AppConfig, CoreError, CoreResult, DownloadRequest, DownloadTask, EngineEvent,
    EngineSnapshot, SegmentProgress, TaskId, TaskStatus, ThemeMode,
};
use crate::probe::{probe_url, sanitize_filename};
use crate::scheduler::DynamicScheduler;
use crate::storage::{compute_sha256, deduplicate_path, default_data_dir, PositionalFile};
use crate::store::{PersistedState, StateStore};
use reqwest::header::{IF_RANGE, RANGE};
use reqwest::{Client, Proxy, StatusCode};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Notify};
use url::Url;

const USER_AGENT: &str = "BoltDL/0.1 (Fast Native Rust Downloader)";
const WRITE_BUFFER_BYTES: usize = 256 * 1024; // 256 KiB per worker
const WRITE_BUFFER_POOL_MAX: usize = 16;
const MAX_SEGMENT_RETRIES: usize = 5;
const IDLE_DRAIN_DELAY: Duration = Duration::from_secs(10);
const IO_THREAD_STACK_BYTES: usize = 512 * 1024;
const BLOCKING_DISK_STACK_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Pause,
    Cancel,
}

struct TaskControl {
    stop_flag: AtomicBool,
    stop_reason: Mutex<Option<StopReason>>,
    notify: Notify,
    bytes_counter: AtomicU64,
    scheduler: Mutex<Option<Arc<DynamicScheduler>>>,
}

impl TaskControl {
    fn new(initial_bytes: u64) -> Self {
        Self {
            stop_flag: AtomicBool::new(false),
            stop_reason: Mutex::new(None),
            notify: Notify::new(),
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

    fn reason(&self) -> Option<StopReason> {
        *self.stop_reason.lock().unwrap()
    }
}

struct RateLimiter {
    limit_bps: AtomicU64,
    state: Mutex<(Instant, f64)>,
}

impl RateLimiter {
    fn new(limit_bps: u64) -> Self {
        Self {
            limit_bps: AtomicU64::new(limit_bps),
            state: Mutex::new((Instant::now(), limit_bps as f64)),
        }
    }

    fn set_limit(&self, bps: u64) {
        self.limit_bps.store(bps, Ordering::Release);
        let mut st = self.state.lock().unwrap();
        *st = (Instant::now(), (bps / 4) as f64);
    }

    async fn acquire(&self, bytes: usize, ctrl: &TaskControl) {
        let limit = self.limit_bps.load(Ordering::Acquire);
        if limit == 0 || bytes == 0 {
            return;
        }
        let wait = {
            let mut st = self.state.lock().unwrap();
            let now = Instant::now();
            let elapsed = now.duration_since(st.0).as_secs_f64();
            st.0 = now;
            let cap = (limit as f64 * 0.5).max(bytes as f64);
            st.1 = (st.1 + elapsed * limit as f64).min(cap);
            st.1 -= bytes as f64;
            if st.1 < 0.0 {
                Duration::from_secs_f64((-st.1) / limit as f64)
            } else {
                Duration::ZERO
            }
        };
        if !wait.is_zero() {
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = ctrl.notify.notified() => {}
            }
        }
    }
}

struct WriteBufferPool {
    buffers: Mutex<Vec<Vec<u8>>>,
}

impl WriteBufferPool {
    fn new() -> Self {
        Self {
            buffers: Mutex::new(Vec::new()),
        }
    }

    fn take(&self) -> Vec<u8> {
        if let Some(mut buf) = self.buffers.lock().unwrap().pop() {
            buf.clear();
            buf
        } else {
            Vec::with_capacity(WRITE_BUFFER_BYTES)
        }
    }

    fn recycle(&self, mut buf: Vec<u8>) {
        // Only pool reasonably-sized chunk buffers to avoid retaining oversized allocations.
        if buf.capacity() < WRITE_BUFFER_BYTES || buf.capacity() > WRITE_BUFFER_BYTES * 2 {
            return;
        }
        buf.clear();
        let mut pool = self.buffers.lock().unwrap();
        if pool.len() < WRITE_BUFFER_POOL_MAX {
            pool.push(buf);
        }
    }

    fn drain(&self) {
        let mut pool = self.buffers.lock().unwrap();
        pool.clear();
        pool.shrink_to_fit();
    }
}

struct OwnedRuntime {
    shutdown: Arc<Notify>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for OwnedRuntime {
    fn drop(&mut self) {
        self.shutdown.notify_one();
        if let Some(handle) = self.thread.take() {
            // Avoid deadlocking if somehow dropped from inside the runtime thread itself.
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

struct HttpClients {
    /// Dedicated HTTP/1.1 client for multi-segment parallel TCP Range downloads.
    h1: Client,
    /// HTTP/2 + HTTP/1.1 client for probing and single-stream downloads.
    auto: Client,
}

impl HttpClients {
    fn build(proxy_url: Option<&str>) -> CoreResult<Self> {
        let build_one = |h1_only: bool| -> CoreResult<Client> {
            let mut b = Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(30))
                .pool_idle_timeout(IDLE_DRAIN_DELAY)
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

struct ManagerInner {
    store: StateStore,
    state: Mutex<PersistedState>,
    controls: Mutex<HashMap<TaskId, Arc<TaskControl>>>,
    /// Lazily constructed on first download and dropped on 10s idle drain to release
    /// native TLS session buffers (macOS Security.framework / Windows SChannel).
    clients: Mutex<Option<Arc<HttpClients>>>,
    buffer_pool: Arc<WriteBufferPool>,
    limiter: Arc<RateLimiter>,
    events: broadcast::Sender<EngineEvent>,
    wake_ticker: Arc<Notify>,
    rt_handle: tokio::runtime::Handle,
    _owned_rt: Option<OwnedRuntime>,
}

impl ManagerInner {
    fn is_idle(&self) -> bool {
        if !self.controls.lock().unwrap().is_empty() {
            return false;
        }
        let st = self.state.lock().unwrap();
        !st.tasks.iter().any(|t| t.status.is_active())
    }

    fn get_or_init_clients(&self) -> CoreResult<Arc<HttpClients>> {
        if let Some(existing) = self.clients.lock().unwrap().as_ref() {
            return Ok(existing.clone());
        }
        let proxy_url = self.state.lock().unwrap().config.proxy_url.clone();
        let built = Arc::new(
            HttpClients::build(proxy_url.as_deref()).or_else(|_| HttpClients::build(None))?,
        );
        let mut guard = self.clients.lock().unwrap();
        if let Some(existing) = guard.as_ref() {
            return Ok(existing.clone());
        }
        *guard = Some(built.clone());
        Ok(built)
    }

    /// Drains idle HTTP connection/TLS pools, write buffers, and dynamic collection slack,
    /// then asks the OS allocator/kernel to reclaim unused physical pages.
    fn drain_idle_resources(&self) -> bool {
        if !self.is_idle() {
            return false;
        }

        // 1. Drop HTTP clients so idle hyper sockets & native TLS session buffers are freed.
        let dropped_clients = self.clients.lock().unwrap().take();
        drop(dropped_clients);

        // 2. Release all pooled 256 KiB chunk write buffers.
        self.buffer_pool.drain();

        // 3. Shrink dynamic collections.
        {
            let mut ctrls = self.controls.lock().unwrap();
            if ctrls.is_empty() {
                ctrls.shrink_to_fit();
            }
        }
        {
            let mut st = self.state.lock().unwrap();
            for task in &mut st.tasks {
                task.segments.shrink_to_fit();
            }
            st.tasks.shrink_to_fit();
        }

        // 4. Return freed heap pages back to the OS.
        reclaim_process_memory();
        true
    }
}

#[derive(Clone)]
pub struct DownloadManager {
    inner: Arc<ManagerInner>,
}

impl DownloadManager {
    /// Creates a manager backed by a lightweight single-threaded Tokio reactor (`current_thread`)
    /// plus a bounded, 256 KiB-stack blocking disk I/O pool for minimal idle RAM overhead.
    pub fn new() -> CoreResult<Self> {
        Self::with_data_dir(default_data_dir())
    }

    pub fn with_data_dir(data_dir: PathBuf) -> CoreResult<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel::<CoreResult<tokio::runtime::Handle>>(1);
        let shutdown = Arc::new(Notify::new());
        let shutdown_bg = shutdown.clone();

        let thread = std::thread::Builder::new()
            .name("boltdl-io".to_string())
            .stack_size(IO_THREAD_STACK_BYTES)
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .max_blocking_threads(4)
                    .thread_keep_alive(IDLE_DRAIN_DELAY)
                    .thread_stack_size(BLOCKING_DISK_STACK_BYTES)
                    .thread_name("boltdl-disk")
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = tx.send(Err(CoreError::Io(e)));
                        return;
                    }
                };
                let _ = tx.send(Ok(rt.handle().clone()));
                rt.block_on(async move {
                    shutdown_bg.notified().await;
                });
            })
            .map_err(CoreError::Io)?;

        let handle = rx
            .recv()
            .map_err(|e| CoreError::State(format!("Failed to initialize Tokio runtime: {e}")))??;
        let owned = OwnedRuntime {
            shutdown,
            thread: Some(thread),
        };
        Self::init_internal(data_dir, handle, Some(owned))
    }

    /// Creates a manager attached to an existing Tokio runtime (useful in async CLI/tests).
    pub fn with_runtime(data_dir: PathBuf, rt_handle: tokio::runtime::Handle) -> CoreResult<Self> {
        Self::init_internal(data_dir, rt_handle, None)
    }

    fn init_internal(
        data_dir: PathBuf,
        rt_handle: tokio::runtime::Handle,
        owned_rt: Option<OwnedRuntime>,
    ) -> CoreResult<Self> {
        let store = StateStore::new(&data_dir);
        let persisted = store.load();
        let limiter = Arc::new(RateLimiter::new(persisted.config.speed_limit_bps));
        let (events, _) = broadcast::channel(128);

        let inner = Arc::new(ManagerInner {
            store,
            state: Mutex::new(persisted),
            controls: Mutex::new(HashMap::new()),
            clients: Mutex::new(None),
            buffer_pool: Arc::new(WriteBufferPool::new()),
            limiter,
            events,
            wake_ticker: Arc::new(Notify::new()),
            rt_handle: rt_handle.clone(),
            _owned_rt: owned_rt,
        });

        let mgr = Self { inner };
        mgr.spawn_telemetry_loop();
        Ok(mgr)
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
            if let Some(raw) = new_cfg
                .proxy_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                // Validate proxy URL upfront without eagerly building idle HTTP clients.
                Proxy::all(raw)
                    .map_err(|e| CoreError::InvalidUrl(format!("Invalid proxy: {e}")))?;
            }
            let has_active = !self.inner.controls.lock().unwrap().is_empty();
            if has_active {
                let new_clients = Arc::new(HttpClients::build(new_cfg.proxy_url.as_deref())?);
                *self.inner.clients.lock().unwrap() = Some(new_clients);
            } else {
                *self.inner.clients.lock().unwrap() = None;
            }
        }

        self.inner.limiter.set_limit(new_cfg.speed_limit_bps);

        {
            let mut st = self.inner.state.lock().unwrap();
            st.config = new_cfg;
            let _ = self.inner.store.save(&st);
        }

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

    /// Fast, zero-allocation summary `(active_count, total_speed_bps)` for background status/tray updates.
    pub fn active_summary(&self) -> (usize, u64) {
        let st = self.inner.state.lock().unwrap();
        let mut active_count = 0usize;
        let mut total_speed_bps = 0u64;
        for t in &st.tasks {
            if t.status.is_active() {
                active_count += 1;
                total_speed_bps = total_speed_bps.saturating_add(t.speed_bps);
            }
        }
        (active_count, total_speed_bps)
    }

    /// Immediately drains idle HTTP/TLS pools, chunk write buffers, and collection slack
    /// if no download task is currently active. Returns `true` if resources were drained.
    pub fn drain_idle_now(&self) -> bool {
        self.inner.drain_idle_resources()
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

    pub fn add_download(&self, req: DownloadRequest) -> CoreResult<TaskId> {
        let trimmed = req.url.trim();
        let parsed = Url::parse(trimmed).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(CoreError::InvalidUrl(
                "Only http:// and https:// URLs are supported".to_string(),
            ));
        }

        let id = {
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
            let connections = req
                .connections
                .unwrap_or(st.config.default_connections)
                .clamp(1, 32);

            let (final_path, part_path) = deduplicate_path(&save_dir, &initial_name);
            let final_name = final_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or(initial_name);

            let task = DownloadTask {
                id,
                url: trimmed.to_string(),
                final_url: None,
                filename: final_name,
                custom_filename: has_custom_name,
                save_dir,
                final_path,
                part_path,
                total_size: None,
                downloaded_bytes: 0,
                supports_range: false,
                etag: None,
                last_modified: None,
                connections,
                active_workers: 0,
                status: TaskStatus::Queued,
                segments: Vec::new(),
                speed_bps: 0,
                eta_secs: None,
                created_at: now_unix_secs(),
                completed_at: None,
                sha256: None,
            };
            st.tasks.insert(0, task);
            let _ = self.inner.store.save(&st);
            id
        };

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
        let urls: Vec<&str> = raw_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let is_single = urls.len() == 1;
        urls.into_iter()
            .map(|u| {
                self.add_download(DownloadRequest {
                    url: u.to_string(),
                    save_dir: save_dir.clone(),
                    filename: if is_single {
                        filename_if_single.clone()
                    } else {
                        None
                    },
                    connections,
                })
            })
            .collect()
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
                let _ = self.inner.store.save(&st);
            }
        }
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
                let _ = self.inner.store.save(&st);
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn cancel(&self, id: TaskId) -> CoreResult<()> {
        if let Some(ctrl) = self.inner.controls.lock().unwrap().get(&id).cloned() {
            ctrl.request_stop(StopReason::Cancel);
        }
        let part_to_remove = {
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
            task.downloaded_bytes = 0;
            task.segments.clear();
            let part = task.part_path.clone();
            let _ = self.inner.store.save(&st);
            part
        };
        let _ = fs::remove_file(part_to_remove);
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        self.pump_queue();
        Ok(())
    }

    pub fn remove(&self, id: TaskId, delete_file: bool) -> CoreResult<()> {
        if let Some(ctrl) = self.inner.controls.lock().unwrap().remove(&id) {
            ctrl.request_stop(StopReason::Cancel);
        }
        let removed = {
            let mut st = self.inner.state.lock().unwrap();
            let pos = st
                .tasks
                .iter()
                .position(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            let task = st.tasks.remove(pos);
            let _ = self.inner.store.save(&st);
            task
        };
        if !matches!(removed.status, TaskStatus::Completed) {
            let _ = fs::remove_file(&removed.part_path);
        } else if delete_file {
            let _ = fs::remove_file(&removed.final_path);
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
            let _ = self.inner.store.save(&st);
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
    }

    pub fn verify_sha256(&self, id: TaskId) -> CoreResult<String> {
        let path = {
            let st = self.inner.state.lock().unwrap();
            let t = st
                .tasks
                .iter()
                .find(|t| t.id == id)
                .ok_or(CoreError::NotFound(id))?;
            t.final_path.clone()
        };
        let hash = compute_sha256(&path)?;
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                t.sha256 = Some(hash.clone());
                let _ = self.inner.store.save(&st);
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);
        Ok(hash)
    }

    pub fn shutdown(&self) {
        let ctrls: Vec<Arc<TaskControl>> = self
            .inner
            .controls
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        for c in ctrls {
            c.request_stop(StopReason::Pause);
        }
        // Brief pause so workers flush their in-memory buffers before saving final state.
        std::thread::sleep(Duration::from_millis(80));
        let mut st = self.inner.state.lock().unwrap();
        for t in &mut st.tasks {
            if t.status.is_active() {
                t.status = TaskStatus::Paused;
                t.speed_bps = 0;
                t.eta_secs = None;
                t.active_workers = 0;
            }
        }
        let _ = self.inner.store.save(&st);
    }

    fn pump_queue(&self) {
        let to_start: Vec<TaskId> = {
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
            for t in st.tasks.iter_mut().rev() {
                if ids.len() >= available {
                    break;
                }
                if matches!(t.status, TaskStatus::Queued) {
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
            mgr.inner.controls.lock().unwrap().remove(&id);

            match outcome {
                Ok(()) => {}
                Err(err) => {
                    if !ctrl.is_stopped() {
                        let msg = err.to_string();
                        {
                            let mut st = mgr.inner.state.lock().unwrap();
                            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                                if !matches!(t.status, TaskStatus::Paused | TaskStatus::Canceled) {
                                    t.status = TaskStatus::Failed(msg.clone());
                                    t.speed_bps = 0;
                                    t.eta_secs = None;
                                    t.active_workers = 0;
                                }
                            }
                            let _ = mgr.inner.store.save(&st);
                        }
                        let _ = mgr
                            .inner
                            .events
                            .send(EngineEvent::TaskFailed { id, error: msg });
                    }
                }
            }

            let _ = mgr.inner.events.send(EngineEvent::SnapshotUpdated);
            mgr.pump_queue();
        });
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

        let clients = self.inner.get_or_init_clients()?;

        // Check if we can seamlessly resume existing multi-segment state.
        let can_resume_segments = task.supports_range
            && task.total_size.is_some()
            && !task.segments.is_empty()
            && task.part_path.exists();

        let (final_url, total_size, supports_range, etag, last_modified, part_path, final_path, saved_segments) =
            if can_resume_segments {
                (
                    task.final_url.clone().unwrap_or_else(|| task.url.clone()),
                    task.total_size,
                    true,
                    task.etag.clone(),
                    task.last_modified.clone(),
                    task.part_path.clone(),
                    task.final_path.clone(),
                    Some(task.segments.clone()),
                )
            } else {
                // Probe metadata.
                let probe = tokio::select! {
                    res = probe_url(&clients.auto, &task.url) => res?,
                    _ = ctrl.notify.notified() => return Ok(()),
                };

                if ctrl.is_stopped() {
                    return Ok(());
                }

                // Refine filename if server provided a better one via Content-Disposition or redirect.
                let (new_final_path, new_part_path, new_filename) = {
                    let existing_dir = task.save_dir.clone();
                    let target_name = if task.custom_filename || probe.filename.is_empty() {
                        task.filename.clone()
                    } else {
                        probe.filename.clone()
                    };
                    let (fp, pp) = deduplicate_path(&existing_dir, &target_name);
                    let fname = fp
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or(target_name);
                    (fp, pp, fname)
                };

                {
                    let mut st = self.inner.state.lock().unwrap();
                    if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                        t.final_url = Some(probe.final_url.clone());
                        t.total_size = probe.total_size;
                        t.supports_range = probe.supports_range;
                        t.etag = probe.etag.clone();
                        t.last_modified = probe.last_modified.clone();
                        t.filename = new_filename;
                        t.final_path = new_final_path.clone();
                        t.part_path = new_part_path.clone();
                        t.downloaded_bytes = 0;
                        t.segments.clear();
                        let _ = self.inner.store.save(&st);
                    }
                }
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
                )
            };

        // Transition status to Downloading.
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                if ctrl.is_stopped() {
                    return Ok(());
                }
                t.status = TaskStatus::Downloading;
            }
        }
        let _ = self.inner.events.send(EngineEvent::SnapshotUpdated);

        // Decide multi-segment vs single-stream.
        let use_multi = supports_range
            && total_size.map(|s| s >= min_split_bytes).unwrap_or(false)
            && task.connections > 1;

        if use_multi {
            let total = total_size.unwrap();
            let file = PositionalFile::open_or_create(&part_path, Some(total))?;
            let scheduler = Arc::new(match saved_segments {
                Some(ref segs) => DynamicScheduler::from_saved(segs, min_split_bytes),
                None => DynamicScheduler::new(total, task.connections, min_split_bytes),
            });
            ctrl.bytes_counter
                .store(scheduler.downloaded_bytes(), Ordering::Release);
            *ctrl.scheduler.lock().unwrap() = Some(scheduler.clone());

            let worker_count = task.connections.clamp(1, 32);
            let mut join_set = tokio::task::JoinSet::new();
            let fallback_single = Arc::new(AtomicBool::new(false));
            let if_range = etag.or(last_modified);

            for _ in 0..worker_count {
                let client = clients.h1.clone();
                let url = final_url.clone();
                let sched = scheduler.clone();
                let file = file.clone();
                let ctrl = ctrl.clone();
                let limiter = self.inner.limiter.clone();
                let buffer_pool = self.inner.buffer_pool.clone();
                let fallback = fallback_single.clone();
                let if_range = if_range.clone();

                join_set.spawn(async move {
                    run_segment_worker(
                        client,
                        url,
                        if_range,
                        sched,
                        file,
                        ctrl,
                        limiter,
                        buffer_pool,
                        fallback,
                    )
                    .await
                });
            }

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

            // Persist latest segment state before checking stop/error.
            let final_segs = scheduler.snapshot();
            let final_downloaded = scheduler.downloaded_bytes();
            {
                let mut st = self.inner.state.lock().unwrap();
                if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                    t.segments = final_segs;
                    t.downloaded_bytes = final_downloaded;
                    t.active_workers = 0;
                }
                let _ = self.inner.store.save(&st);
            }

            if ctrl.is_stopped() {
                if ctrl.reason() == Some(StopReason::Cancel) {
                    let _ = fs::remove_file(&part_path);
                }
                return Ok(());
            }

            // If server rejected Range mid-flight with 200 OK, cleanly fall back to single-stream!
            if fallback_single.load(Ordering::Acquire) {
                ctrl.bytes_counter.store(0, Ordering::Release);
                *ctrl.scheduler.lock().unwrap() = None;
                self.run_single_stream(id, &clients.auto, &final_url, &part_path, &ctrl)
                    .await?;
            } else if !scheduler.is_all_done() {
                return Err(first_err.unwrap_or_else(|| {
                    CoreError::Protocol("Download stopped before all segments completed".into())
                }));
            } else {
                let file_sync = file.clone();
                tokio::task::spawn_blocking(move || file_sync.sync_data())
                    .await
                    .map_err(|e| CoreError::State(e.to_string()))??;
            }
        } else {
            // Single-stream path (small files or servers without Range support).
            self.run_single_stream(id, &clients.auto, &final_url, &part_path, &ctrl)
                .await?;
            if ctrl.is_stopped() {
                if ctrl.reason() == Some(StopReason::Cancel) {
                    let _ = fs::remove_file(&part_path);
                }
                return Ok(());
            }
        }

        // Atomic zero-copy completion: rename `.part` -> final path!
        #[cfg(windows)]
        {
            if final_path.exists() {
                let _ = fs::remove_file(&final_path);
            }
        }
        fs::rename(&part_path, &final_path)?;

        let done_filename = {
            let mut st = self.inner.state.lock().unwrap();
            let mut name = String::new();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                let actual_len = fs::metadata(&final_path).map(|m| m.len()).unwrap_or(t.downloaded_bytes);
                t.total_size = Some(actual_len);
                t.downloaded_bytes = actual_len;
                t.status = TaskStatus::Completed;
                t.speed_bps = 0;
                t.eta_secs = Some(0);
                t.active_workers = 0;
                t.completed_at = Some(now_unix_secs());
                name = t.filename.clone();
            }
            let _ = self.inner.store.save(&st);
            name
        };

        let _ = self.inner.events.send(EngineEvent::TaskCompleted {
            id,
            filename: done_filename,
        });
        Ok(())
    }

    async fn run_single_stream(
        &self,
        id: TaskId,
        client: &Client,
        url: &str,
        part_path: &PathBuf,
        ctrl: &Arc<TaskControl>,
    ) -> CoreResult<()> {
        let file = PositionalFile::open_or_create(part_path, None)?;
        let mut resp = tokio::select! {
            r = client.get(url).send() => r?,
            _ = ctrl.notify.notified() => return Ok(()),
        };
        if !resp.status().is_success() {
            return Err(CoreError::Protocol(format!(
                "HTTP {} downloading {}",
                resp.status().as_u16(),
                url
            )));
        }

        let content_len = resp.content_length();
        {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(t) = st.tasks.iter_mut().find(|t| t.id == id) {
                if content_len.is_some() {
                    t.total_size = content_len;
                }
                t.active_workers = 1;
            }
        }

        let mut offset = 0u64;
        let buffer_pool = self.inner.buffer_pool.clone();
        let mut buf = buffer_pool.take();
        let mut buf_start = 0u64;

        loop {
            if ctrl.is_stopped() {
                break;
            }
            let chunk_opt = tokio::select! {
                c = resp.chunk() => c?,
                _ = ctrl.notify.notified() => break,
            };
            let Some(chunk) = chunk_opt else {
                break;
            };
            self.inner.limiter.acquire(chunk.len(), ctrl).await;
            if buf.is_empty() {
                buf_start = offset;
            }
            buf.extend_from_slice(&chunk);
            offset += chunk.len() as u64;
            ctrl.bytes_counter.store(offset, Ordering::Release);

            if buf.len() >= WRITE_BUFFER_BYTES {
                let data = std::mem::replace(&mut buf, buffer_pool.take());
                let f = file.clone();
                let pool = buffer_pool.clone();
                let write_off = buf_start;
                tokio::task::spawn_blocking(move || {
                    let res = f.write_all_at(write_off, &data);
                    pool.recycle(data);
                    res
                })
                .await
                .map_err(|e| CoreError::State(e.to_string()))??;
            }
        }

        if !buf.is_empty() {
            let f = file.clone();
            let pool = buffer_pool.clone();
            let write_off = buf_start;
            tokio::task::spawn_blocking(move || {
                let res = f.write_all_at(write_off, &buf);
                pool.recycle(buf);
                res
            })
            .await
            .map_err(|e| CoreError::State(e.to_string()))??;
        } else {
            buffer_pool.recycle(buf);
        }
        let f = file.clone();
        tokio::task::spawn_blocking(move || f.sync_data())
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
        let weak: Weak<ManagerInner> = Arc::downgrade(&self.inner);
        let rt = self.inner.rt_handle.clone();
        rt.spawn(async move {
            let mut last_bytes: HashMap<TaskId, u64> = HashMap::new();
            let mut ema_speed: HashMap<TaskId, f64> = HashMap::new();
            let mut last_tick = Instant::now();
            let mut last_save = Instant::now();
            // Drain startup scratch memory after 10s if launched into idle background,
            // and after every completed/paused download batch.
            let mut needs_idle_drain = true;

            loop {
                let Some(inner) = weak.upgrade() else {
                    break;
                };

                let active_controls: Vec<(TaskId, Arc<TaskControl>)> = {
                    let ctrls = inner.controls.lock().unwrap();
                    ctrls.iter().map(|(&id, c)| (id, c.clone())).collect()
                };

                if active_controls.is_empty() {
                    if !last_bytes.is_empty() {
                        last_bytes.clear();
                        last_bytes.shrink_to_fit();
                    }
                    if !ema_speed.is_empty() {
                        ema_speed.clear();
                        ema_speed.shrink_to_fit();
                    }

                    if needs_idle_drain {
                        // Wait 10 seconds of uninterrupted idleness before draining pools & OS pages.
                        let notified = inner.wake_ticker.clone().notified_owned();
                        drop(inner);
                        tokio::select! {
                            _ = notified => {
                                // New download started before idle window elapsed.
                            }
                            _ = tokio::time::sleep(IDLE_DRAIN_DELAY) => {
                                if let Some(inner) = weak.upgrade() {
                                    if inner.drain_idle_resources() {
                                        needs_idle_drain = false;
                                    }
                                } else {
                                    break;
                                }
                            }
                        }
                    } else {
                        // Sleep with zero CPU usage & zero timers until a download starts.
                        let notified = inner.wake_ticker.clone().notified_owned();
                        drop(inner);
                        notified.await;
                    }
                    last_tick = Instant::now();
                    last_save = Instant::now();
                    continue;
                }

                needs_idle_drain = true;
                drop(inner);
                tokio::time::sleep(Duration::from_millis(150)).await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };

                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().max(0.05);
                last_tick = now;

                let should_persist = now.duration_since(last_save) >= Duration::from_secs(1);
                if should_persist {
                    last_save = now;
                }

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
                            t.downloaded_bytes = cur_bytes;
                            t.speed_bps = speed_bps;
                            t.eta_secs = t.total_size.and_then(|total| {
                                let rem = total.saturating_sub(cur_bytes);
                                if speed_bps > 0 {
                                    Some(rem / speed_bps)
                                } else {
                                    None
                                }
                            });
                            if let Some((segs, active_w)) = seg_snap {
                                t.segments = segs;
                                t.active_workers = active_w;
                            }
                        }
                    }

                    if should_persist {
                        let _ = inner.store.save(&st);
                    }
                }

                let _ = inner.events.send(EngineEvent::SnapshotUpdated);
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_segment_worker(
    client: Client,
    url: String,
    if_range: Option<String>,
    scheduler: Arc<DynamicScheduler>,
    file: PositionalFile,
    ctrl: Arc<TaskControl>,
    limiter: Arc<RateLimiter>,
    buffer_pool: Arc<WriteBufferPool>,
    fallback_single: Arc<AtomicBool>,
) -> CoreResult<()> {
    let mut retries = 0usize;

    while !ctrl.is_stopped() && !fallback_single.load(Ordering::Acquire) {
        let Some(seg) = scheduler.acquire_work() else {
            break;
        };

        let result = download_one_segment(
            &client,
            &url,
            if_range.as_deref(),
            &seg,
            &file,
            &ctrl,
            &limiter,
            &buffer_pool,
            &fallback_single,
        )
        .await;

        match result {
            Ok(()) => {
                retries = 0;
                scheduler.release_work(&seg, false);
            }
            Err(err) => {
                let stopped = ctrl.is_stopped() || fallback_single.load(Ordering::Acquire);
                scheduler.release_work(&seg, !stopped);
                if stopped {
                    return Ok(());
                }
                retries += 1;
                if retries > MAX_SEGMENT_RETRIES {
                    return Err(err);
                }
                let backoff = Duration::from_millis(300 * (1u64 << (retries - 1).min(4)));
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = ctrl.notify.notified() => return Ok(()),
                }
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn download_one_segment(
    client: &Client,
    url: &str,
    if_range: Option<&str>,
    seg: &Arc<crate::scheduler::SegmentHandle>,
    file: &PositionalFile,
    ctrl: &Arc<TaskControl>,
    limiter: &Arc<RateLimiter>,
    buffer_pool: &Arc<WriteBufferPool>,
    fallback_single: &Arc<AtomicBool>,
) -> CoreResult<()> {
    let (start_cur, end_excl) = seg.current_range();
    if start_cur >= end_excl {
        return Ok(());
    }

    let range_header = format!("bytes={}-{}", start_cur, end_excl - 1);
    let mut req = client.get(url).header(RANGE, range_header);
    if let Some(ir) = if_range {
        req = req.header(IF_RANGE, ir);
    }

    let mut resp = tokio::select! {
        r = req.send() => r?,
        _ = ctrl.notify.notified() => return Ok(()),
    };

    let status = resp.status();
    if status == StatusCode::OK {
        // Server ignored Range header; signal clean fallback to single-stream.
        fallback_single.store(true, Ordering::Release);
        return Ok(());
    }
    if status != StatusCode::PARTIAL_CONTENT {
        return Err(CoreError::Protocol(format!(
            "Expected 206 Partial Content, got HTTP {}",
            status.as_u16()
        )));
    }

    let mut buf = buffer_pool.take();
    let mut buf_offset = start_cur;

    loop {
        if ctrl.is_stopped() || fallback_single.load(Ordering::Acquire) {
            break;
        }
        let chunk_opt = tokio::select! {
            c = resp.chunk() => c?,
            _ = ctrl.notify.notified() => break,
        };
        let Some(chunk) = chunk_opt else {
            break;
        };

        if chunk.is_empty() {
            continue;
        }

        let Some((write_off, take)) = seg.claim(chunk.len()) else {
            // Segment end was dynamically shrunk and reached cleanly!
            break;
        };

        limiter.acquire(take, ctrl).await;

        if buf.is_empty() {
            buf_offset = write_off;
        }
        buf.extend_from_slice(&chunk[..take]);
        ctrl.bytes_counter.fetch_add(take as u64, Ordering::Relaxed);

        if buf.len() >= WRITE_BUFFER_BYTES {
            let flush_len = buf.len() as u64;
            let data = std::mem::replace(&mut buf, buffer_pool.take());
            let f = file.clone();
            let pool = buffer_pool.clone();
            let off = buf_offset;
            let write_res = tokio::task::spawn_blocking(move || {
                let res = f.write_all_at(off, &data);
                pool.recycle(data);
                res
            })
            .await
            .map_err(|e| CoreError::State(e.to_string()))?;
            if let Err(io_err) = write_res {
                seg.rollback(flush_len);
                ctrl.bytes_counter.fetch_sub(flush_len, Ordering::Relaxed);
                buffer_pool.recycle(buf);
                return Err(CoreError::Io(io_err));
            }
        }

        if take < chunk.len() {
            // Reached the exact dynamically updated boundary!
            break;
        }
    }

    if !buf.is_empty() {
        let flush_len = buf.len() as u64;
        let f = file.clone();
        let pool = buffer_pool.clone();
        let off = buf_offset;
        let write_res = tokio::task::spawn_blocking(move || {
            let res = f.write_all_at(off, &buf);
            pool.recycle(buf);
            res
        })
        .await
        .map_err(|e| CoreError::State(e.to_string()))?;
        if let Err(io_err) = write_res {
            seg.rollback(flush_len);
            ctrl.bytes_counter.fetch_sub(flush_len, Ordering::Relaxed);
            return Err(CoreError::Io(io_err));
        }
    } else {
        buffer_pool.recycle(buf);
    }

    // Verify we actually finished `[start, current_end)` unless stopped/fallback.
    if !ctrl.is_stopped() && !fallback_single.load(Ordering::Acquire) {
        let (cur, end) = seg.current_range();
        if cur < end {
            return Err(CoreError::Protocol(format!(
                "Segment stream ended prematurely at {cur}/{end}"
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
                                    let end: usize = e.parse::<usize>().unwrap().min(data.len() - 1);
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
                                        // Simulate uneven thread latency on chunk 0 to exercise dynamic stealing!
                                        if start == 0 && slice.len() > 64 * 1024 {
                                            for piece in slice.chunks(32 * 1024) {
                                                let _ = sock.write_all(piece).await;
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
                            if allow_range { "Accept-Ranges: bytes\r\n" } else { "" }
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

        let actual_hash = mgr.verify_sha256(id).unwrap();
        assert_eq!(actual_hash, expected_hash);

        let task = mgr.get_task(id).unwrap();
        assert!(task.segments.len() >= 8);
        assert_eq!(task.downloaded_bytes, size as u64);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_non_range_single_stream_fallback() {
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

        assert_eq!(mgr.verify_sha256(id).unwrap(), expected_hash);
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
            })
            .unwrap();

        // Let chunk 0 start downloading, then pause mid-flight, then resume!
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
        assert_eq!(mgr.verify_sha256(id).unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn test_idle_drain_releases_clients_and_buffers_and_rebuilds_cleanly() {
        let size = 1024 * 1024 + 333;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 19 + 5) % 251) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let url = spawn_mock_range_server(Arc::new(payload), true).await;
        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_drain_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_runtime(tmp_dir.clone(), tokio::runtime::Handle::current())
            .unwrap();
        // Clients start unallocated (lazy init).
        assert!(mgr.inner.clients.lock().unwrap().is_none());

        let mut cfg = mgr.config();
        cfg.default_dir = tmp_dir.clone();
        cfg.min_split_bytes = 128 * 1024;
        mgr.update_config(cfg).unwrap();

        let mut rx = mgr.subscribe();
        let id1 = mgr
            .add_download(DownloadRequest {
                url: url.clone(),
                save_dir: Some(tmp_dir.clone()),
                filename: Some("first.bin".into()),
                connections: Some(4),
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(EngineEvent::TaskCompleted { id: done_id, .. }) = rx.recv().await {
                    if done_id == id1 {
                        break;
                    }
                }
            }
        })
        .await
        .expect("first download timed out");

        assert!(mgr.inner.clients.lock().unwrap().is_some());
        assert_eq!(mgr.active_summary().0, 0);

        // Drain idle resources -> HTTP clients and write buffer pool must be empty.
        assert!(mgr.drain_idle_now());
        assert!(mgr.inner.clients.lock().unwrap().is_none());
        assert!(mgr.inner.buffer_pool.buffers.lock().unwrap().is_empty());

        // Subsequent download transparently recreates clients and completes with intact SHA-256.
        let id2 = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("second.bin".into()),
                connections: Some(4),
            })
            .unwrap();

        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Ok(EngineEvent::TaskCompleted { id: done_id, .. }) = rx.recv().await {
                    if done_id == id2 {
                        break;
                    }
                }
            }
        })
        .await
        .expect("second download timed out");

        assert_eq!(mgr.verify_sha256(id2).unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn test_lean_current_thread_runtime_handles_16_segments() {
        let size = 4 * 1024 * 1024 + 99;
        let payload: Vec<u8> = (0..size).map(|i| ((i * 29 + 11) % 251) as u8).collect();
        let expected_hash = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&payload);
            d.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };

        let tmp_dir = std::env::temp_dir().join(format!("boltdl_test_lean_rt_{}", now_unix_secs()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();

        let mgr = DownloadManager::with_data_dir(tmp_dir.clone()).unwrap();
        let mut cfg = mgr.config();
        cfg.default_dir = tmp_dir.clone();
        cfg.min_split_bytes = 256 * 1024;
        mgr.update_config(cfg).unwrap();

        let url = mgr
            .runtime_handle()
            .block_on(spawn_mock_range_server(Arc::new(payload), true));

        let mut rx = mgr.subscribe();
        let id = mgr
            .add_download(DownloadRequest {
                url,
                save_dir: Some(tmp_dir.clone()),
                filename: Some("lean16.bin".into()),
                connections: Some(16),
            })
            .unwrap();

        // Also exercises CLI-style `runtime_handle().block_on(...)` on the owned current_thread runtime.
        mgr.runtime_handle().block_on(async {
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
            .expect("16-segment download on lean runtime timed out");
        });

        assert_eq!(mgr.verify_sha256(id).unwrap(), expected_hash);
        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
