use crate::engine::DownloadManager;
use crate::model::{
    DownloadRequest, DownloadTask, EngineEvent, EphemeralCookie, MediaMode, TaskId, TaskKind,
    TaskStatus, DEFAULT_BROWSER_BRIDGE_PORT,
};
use crate::probe::{sanitize_filename, upsert_header};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// Number of sequential loopback ports tried starting from the preferred port (`port..port+5`).
pub const BRIDGE_PORT_SCAN_COUNT: u16 = 5;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BATCH_ITEMS: usize = 200;

/// Platform-specific desktop callbacks invoked by the local HTTP bridge.
#[derive(Clone, Default)]
pub struct BridgeHooks {
    pub show_window: Option<Arc<dyn Fn() + Send + Sync>>,
    pub reveal_path: Option<Arc<dyn Fn(PathBuf) + Send + Sync>>,
    pub open_path: Option<Arc<dyn Fn(PathBuf) + Send + Sync>>,
}

/// Lifecycle handle for the loopback HTTP bridge.
/// Automatically tracks `EngineEvent::ConfigUpdated` to start, stop, or rebind dynamically.
#[derive(Clone)]
pub struct BridgeHandle {
    active_port: Arc<AtomicU16>,
    shutdown_tx: Arc<watch::Sender<bool>>,
}

impl BridgeHandle {
    /// Starts the background bridge supervisor on the manager's tokio runtime.
    pub fn start(manager: DownloadManager, hooks: BridgeHooks) -> Self {
        let active_port = Arc::new(AtomicU16::new(0));
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let shutdown_tx = Arc::new(shutdown_tx);

        let port_ref = active_port.clone();
        let rt = manager.runtime_handle();
        rt.spawn(run_bridge_supervisor(manager, hooks, port_ref, shutdown_rx));

        Self {
            active_port,
            shutdown_tx,
        }
    }

    /// Returns the currently bound loopback port, or `None` if disabled / not bound.
    pub fn active_port(&self) -> Option<u16> {
        let p = self.active_port.load(Ordering::Acquire);
        if p == 0 {
            None
        } else {
            Some(p)
        }
    }

    /// Gracefully stops the local HTTP bridge.
    pub fn stop(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn run_bridge_supervisor(
    manager: DownloadManager,
    hooks: BridgeHooks,
    active_port: Arc<AtomicU16>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut events_rx = manager.subscribe();

    loop {
        if *shutdown_rx.borrow() {
            active_port.store(0, Ordering::Release);
            return;
        }

        let cfg = manager.config();
        let enabled = cfg.browser_bridge_enabled;
        let preferred_port = normalize_port(cfg.browser_bridge_port);

        if !enabled {
            active_port.store(0, Ordering::Release);
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            return;
                        }
                    }
                    ev = events_rx.recv() => {
                        match ev {
                            Ok(EngineEvent::ConfigUpdated) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                let next = manager.config();
                                if next.browser_bridge_enabled {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                            _ => {}
                        }
                    }
                }
            }
            continue;
        }

        let bound = bind_loopback_port(preferred_port).await;
        let Some((listener, bound_port)) = bound else {
            active_port.store(0, Ordering::Release);
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        return;
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            }
            continue;
        };

        active_port.store(bound_port, Ordering::Release);

        let state = Arc::new(BridgeState {
            manager: manager.clone(),
            hooks: hooks.clone(),
            bound_port,
        });

        // Serve until shutdown or relevant config change (enabled toggle or port change).
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        active_port.store(0, Ordering::Release);
                        return;
                    }
                }
                ev = events_rx.recv() => {
                    match ev {
                        Ok(EngineEvent::ConfigUpdated) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                            let next = manager.config();
                            if !next.browser_bridge_enabled || normalize_port(next.browser_bridge_port) != preferred_port {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                            active_port.store(0, Ordering::Release);
                            return;
                        }
                        _ => {}
                    }
                }
                accepted = listener.accept() => {
                    if let Ok((stream, _peer)) = accepted {
                        let st = state.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(stream, st).await;
                        });
                    }
                }
            }
        }
        active_port.store(0, Ordering::Release);
    }
}

fn normalize_port(port: u16) -> u16 {
    if port < 1024 {
        DEFAULT_BROWSER_BRIDGE_PORT
    } else {
        port
    }
}

async fn bind_loopback_port(preferred: u16) -> Option<(TcpListener, u16)> {
    for offset in 0..BRIDGE_PORT_SCAN_COUNT {
        let Some(port) = preferred.checked_add(offset) else {
            break;
        };
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return Some((listener, port));
        }
    }
    None
}

struct BridgeState {
    manager: DownloadManager,
    hooks: BridgeHooks,
    bound_port: u16,
}

struct HttpRequest {
    method: String,
    path: String,
    query: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct HttpResponse {
    status: u16,
    reason: &'static str,
    body: Vec<u8>,
    content_type: &'static str,
}

impl HttpResponse {
    fn json<T: Serialize>(status: u16, reason: &'static str, value: &T) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self {
            status,
            reason,
            body,
            content_type: "application/json; charset=utf-8",
        }
    }

    fn error(status: u16, reason: &'static str, message: impl Into<String>) -> Self {
        Self::json(
            status,
            reason,
            &ErrorResp {
                ok: false,
                error: message.into(),
            },
        )
    }

    fn no_content() -> Self {
        Self {
            status: 204,
            reason: "No Content",
            body: Vec::new(),
            content_type: "text/plain",
        }
    }
}

#[derive(Serialize)]
struct ErrorResp {
    ok: bool,
    error: String,
}

#[derive(Serialize)]
struct HealthResp {
    ok: bool,
    app: &'static str,
    version: &'static str,
    port: u16,
    active_count: usize,
    completed_count: usize,
    total_speed_bps: u64,
    language: &'static str,
    theme: &'static str,
    auth_required: bool,
    media_tools_ready: bool,
}

#[derive(Serialize)]
struct TaskSummary {
    id: TaskId,
    kind: &'static str,
    filename: String,
    url: String,
    status: &'static str,
    phase: Option<&'static str>,
    status_detail: Option<String>,
    indeterminate: bool,
    error: Option<String>,
    total_size: Option<u64>,
    downloaded_bytes: u64,
    speed_bps: u64,
    eta_secs: Option<u64>,
    progress: f64,
    created_at: u64,
}

impl TaskSummary {
    fn from_task(t: &DownloadTask) -> Self {
        let (status, error) = match &t.status {
            TaskStatus::Queued => ("queued", None),
            TaskStatus::Probing => ("probing", None),
            TaskStatus::Downloading => ("downloading", None),
            TaskStatus::Paused => ("paused", None),
            TaskStatus::Completed => ("completed", None),
            TaskStatus::Failed(msg) => ("failed", Some(msg.clone())),
            TaskStatus::Canceled => ("canceled", None),
        };
        let kind = match t.kind {
            TaskKind::Http => "http",
            TaskKind::Torrent => "torrent",
            TaskKind::Media => "media",
        };
        let phase = if t.is_media() {
            match t.media_phase {
                crate::model::MediaPhase::InstallingTools => Some("installing_tools"),
                crate::model::MediaPhase::Probing => Some("probing"),
                crate::model::MediaPhase::Downloading => Some("downloading"),
                crate::model::MediaPhase::Merging => Some("merging"),
                crate::model::MediaPhase::None => None,
            }
        } else if t.is_torrent() {
            match t.bt_phase {
                crate::model::BtPhase::ResolvingMetadata => Some("resolving_meta"),
                crate::model::BtPhase::CheckingFiles => Some("checking_files"),
                _ => None,
            }
        } else {
            None
        };
        Self {
            id: t.id,
            kind,
            filename: t.filename.clone(),
            url: t.url.clone(),
            status,
            phase,
            status_detail: t.status_detail.clone(),
            indeterminate: t.is_indeterminate_progress(),
            error,
            total_size: t.total_size,
            downloaded_bytes: t.downloaded_bytes,
            speed_bps: t.speed_bps,
            eta_secs: t.eta_secs,
            progress: t.progress_ratio(),
            created_at: t.created_at,
        }
    }
}

#[derive(Serialize)]
struct TasksResp {
    ok: bool,
    active_count: usize,
    completed_count: usize,
    total_speed_bps: u64,
    tasks: Vec<TaskSummary>,
}

#[derive(Deserialize)]
struct DownloadItemInput {
    url: String,
    #[serde(default)]
    audio_url: Option<String>,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    referrer: Option<String>,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    connections: Option<usize>,
    #[serde(default)]
    media_mode: MediaMode,
    #[serde(default)]
    format_selector: Option<String>,
    #[serde(default)]
    cookies: Vec<EphemeralCookie>,
}

#[derive(Deserialize)]
struct CreateDownloadsReq {
    #[serde(default)]
    items: Vec<DownloadItemInput>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    audio_url: Option<String>,
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    referrer: Option<String>,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    connections: Option<usize>,
    #[serde(default)]
    media_mode: MediaMode,
    #[serde(default)]
    format_selector: Option<String>,
    #[serde(default)]
    cookies: Vec<EphemeralCookie>,
    #[serde(default)]
    open_window: bool,
}

#[derive(Serialize)]
struct CreateDownloadsResp {
    ok: bool,
    task_ids: Vec<TaskId>,
    errors: Vec<String>,
}

#[derive(Serialize)]
struct OkResp {
    ok: bool,
}

/// Checks whether the HTTP `Host` header targets loopback (`127.0.0.1`, `localhost`, or `[::1]`).
/// Blocks DNS rebinding attacks where `http://evil.com:<port>` resolves to `127.0.0.1` and sends
/// same-origin requests whose `Host` header is `evil.com:<port>`.
pub fn is_allowed_host(host: Option<&str>) -> bool {
    let Some(raw) = host.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("[::1]") {
        return rest.is_empty()
            || rest
                .strip_prefix(':')
                .map(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .unwrap_or(false);
    }
    let hostname = match lower.split_once(':') {
        Some((h, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            h
        }
        None => lower.as_str(),
    };
    matches!(hostname, "127.0.0.1" | "localhost")
}

/// Checks whether a browser `Origin` header is allowed to access the local bridge.
/// - `None` (local tools / tests without browser Origin): allowed.
/// - Browser extension origins (`chrome-extension://`, `moz-extension://`, `safari-web-extension://`, `extension://`): allowed.
/// - Ordinary web pages (`http://`, `https://`, `null`, `file://`, etc.): rejected to prevent localhost CSRF.
pub fn is_allowed_origin(origin: Option<&str>) -> bool {
    let Some(raw) = origin.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = raw.to_ascii_lowercase();
    lower.starts_with("chrome-extension://")
        || lower.starts_with("moz-extension://")
        || lower.starts_with("safari-web-extension://")
        || lower.starts_with("extension://")
}

/// Validates that a URL submitted by the browser extension uses an allowed download scheme.
/// Explicitly rejects `file://`, local filesystem paths, `blob:`, `data:`, `javascript:`, etc.
pub fn is_allowed_bridge_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.len() > 16 * 1024 {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("magnet:?")
        || lower.starts_with("thunder://")
        || lower.starts_with("qqdl://")
        || lower.starts_with("flashget://")
}

async fn handle_connection(mut stream: TcpStream, state: Arc<BridgeState>) -> std::io::Result<()> {
    let req = match tokio::time::timeout(CLIENT_IO_TIMEOUT, read_http_request(&mut stream)).await {
        Ok(Ok(Some(r))) => r,
        Ok(Ok(None)) => return Ok(()),
        Ok(Err(resp)) => {
            write_http_response(&mut stream, &resp, None).await?;
            return Ok(());
        }
        Err(_) => return Ok(()),
    };

    let origin = req.headers.get("origin").map(|s| s.as_str());
    let resp = dispatch_request(&req, &state);
    let cors_origin = origin.filter(|o| is_allowed_origin(Some(o)));
    write_http_response(&mut stream, &resp, cors_origin).await
}

async fn read_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, HttpResponse> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];

    let header_end = loop {
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|_| HttpResponse::error(400, "Bad Request", "Failed to read request"))?;
        if n == 0 {
            return if buf.is_empty() {
                Ok(None)
            } else {
                Err(HttpResponse::error(400, "Bad Request", "Truncated HTTP request"))
            };
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(HttpResponse::error(
                431,
                "Request Header Fields Too Large",
                "Headers exceed 64 KiB limit",
            ));
        }
    };

    let header_bytes = &buf[..header_end];
    let header_str = std::str::from_utf8(header_bytes)
        .map_err(|_| HttpResponse::error(400, "Bad Request", "Invalid UTF-8 in HTTP headers"))?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpResponse::error(400, "Bad Request", "Empty request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "Bad Request", "Missing HTTP method"))?
        .to_ascii_uppercase();
    let raw_target = parts
        .next()
        .ok_or_else(|| HttpResponse::error(400, "Bad Request", "Missing request target"))?;
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_target.to_string(), String::new()),
    };

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_BODY_BYTES {
        return Err(HttpResponse::error(
            413,
            "Payload Too Large",
            "Request body exceeds 1 MiB limit",
        ));
    }

    let body_start = header_end + 4;
    let mut body = Vec::with_capacity(content_len);
    if buf.len() > body_start {
        let take = (buf.len() - body_start).min(content_len);
        body.extend_from_slice(&buf[body_start..body_start + take]);
    }
    while body.len() < content_len {
        let need = (content_len - body.len()).min(tmp.len());
        let n = stream
            .read(&mut tmp[..need])
            .await
            .map_err(|_| HttpResponse::error(400, "Bad Request", "Failed to read request body"))?;
        if n == 0 {
            return Err(HttpResponse::error(
                400,
                "Bad Request",
                "Unexpected EOF while reading body",
            ));
        }
        body.extend_from_slice(&tmp[..n]);
    }

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    }))
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http_response(
    stream: &mut TcpStream,
    resp: &HttpResponse,
    cors_origin: Option<&str>,
) -> std::io::Result<()> {
    let mut out = String::with_capacity(256);
    out.push_str(&format!("HTTP/1.1 {} {}\r\n", resp.status, resp.reason));
    out.push_str(&format!("Content-Type: {}\r\n", resp.content_type));
    out.push_str(&format!("Content-Length: {}\r\n", resp.body.len()));
    out.push_str("Connection: close\r\n");
    out.push_str("Cache-Control: no-store\r\n");
    if let Some(origin) = cors_origin {
        out.push_str(&format!("Access-Control-Allow-Origin: {origin}\r\n"));
        out.push_str("Vary: Origin\r\n");
        out.push_str("Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n");
        out.push_str(
            "Access-Control-Allow-Headers: Content-Type, X-BoltDL-Client, X-BoltDL-Token\r\n",
        );
        out.push_str("Access-Control-Allow-Private-Network: true\r\n");
        out.push_str("Access-Control-Max-Age: 86400\r\n");
    }
    out.push_str("\r\n");

    stream.write_all(out.as_bytes()).await?;
    if !resp.body.is_empty() {
        stream.write_all(&resp.body).await?;
    }
    stream.flush().await
}

fn dispatch_request(req: &HttpRequest, state: &BridgeState) -> HttpResponse {
    let host = req.headers.get("host").map(|s| s.as_str());
    if !is_allowed_host(host) {
        return HttpResponse::error(403, "Forbidden", "Host not allowed");
    }

    let origin = req.headers.get("origin").map(|s| s.as_str());
    if !is_allowed_origin(origin) {
        return HttpResponse::error(403, "Forbidden", "Origin not allowed");
    }

    if req.method == "OPTIONS" {
        return HttpResponse::no_content();
    }

    // Optional strict token authentication (disabled by default for zero-config UX).
    let cfg = state.manager.config();
    let expected_token = cfg
        .browser_bridge_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let provided_token = req
        .headers
        .get("x-boltdl-token")
        .map(|s| s.trim())
        .unwrap_or("");
    let auth_ok = expected_token.map(|t| t == provided_token).unwrap_or(true);

    // Health endpoint always answers basic handshake info (hides task details if auth fails).
    if req.method == "GET" && req.path == "/api/v1/health" {
        let snap = state.manager.snapshot();
        let theme = match snap.config.theme {
            crate::model::ThemeMode::System => "system",
            crate::model::ThemeMode::Light => "light",
            crate::model::ThemeMode::Dark => "dark",
        };
        return HttpResponse::json(
            200,
            "OK",
            &HealthResp {
                ok: true,
                app: "BoltDL",
                version: env!("CARGO_PKG_VERSION"),
                port: state.bound_port,
                active_count: if auth_ok { snap.active_count } else { 0 },
                completed_count: if auth_ok { snap.completed_count } else { 0 },
                total_speed_bps: if auth_ok { snap.total_speed_bps } else { 0 },
                language: snap.config.language.code(),
                theme,
                auth_required: !auth_ok,
                media_tools_ready: if auth_ok {
                    state.manager.media_tools_status().is_ready()
                } else {
                    false
                },
            },
        );
    }

    if !auth_ok {
        return HttpResponse::error(401, "Unauthorized", "Invalid or missing X-BoltDL-Token");
    }

    // All state-mutating POST requests require X-BoltDL-Client (triggers CORS preflight in browsers).
    if req.method == "POST" {
        let has_client_hdr = req
            .headers
            .get("x-boltdl-client")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);
        if !has_client_hdr {
            return HttpResponse::error(
                403,
                "Forbidden",
                "Missing required X-BoltDL-Client header",
            );
        }
        if !req.body.is_empty() {
            let is_json = req
                .headers
                .get("content-type")
                .map(|ct| ct.to_ascii_lowercase().contains("application/json"))
                .unwrap_or(false);
            if !is_json {
                return HttpResponse::error(
                    415,
                    "Unsupported Media Type",
                    "Content-Type must be application/json",
                );
            }
        }
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v1/tasks") => handle_get_tasks(req, state),
        ("POST", "/api/v1/downloads") => handle_create_downloads(req, state),
        ("POST", "/api/v1/window/show") => {
            if let Some(cb) = &state.hooks.show_window {
                cb();
            }
            HttpResponse::json(200, "OK", &OkResp { ok: true })
        }
        ("POST", path) if path.starts_with("/api/v1/tasks/") => handle_task_action(path, state),
        _ => HttpResponse::error(404, "Not Found", "Unknown endpoint"),
    }
}

fn handle_get_tasks(req: &HttpRequest, state: &BridgeState) -> HttpResponse {
    let limit = parse_query_usize(&req.query, "limit")
        .unwrap_or(20)
        .clamp(1, 100);
    let snap = state.manager.snapshot();
    let mut tasks = snap.tasks;
    tasks.sort_by(|a, b| {
        b.status
            .is_active()
            .cmp(&a.status.is_active())
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| b.id.cmp(&a.id))
    });
    tasks.truncate(limit);

    let summaries = tasks.iter().map(TaskSummary::from_task).collect();
    HttpResponse::json(
        200,
        "OK",
        &TasksResp {
            ok: true,
            active_count: snap.active_count,
            completed_count: snap.completed_count,
            total_speed_bps: snap.total_speed_bps,
            tasks: summaries,
        },
    )
}

fn handle_create_downloads(req: &HttpRequest, state: &BridgeState) -> HttpResponse {
    let payload: CreateDownloadsReq = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(e) => {
            return HttpResponse::error(400, "Bad Request", format!("Invalid JSON payload: {e}"));
        }
    };

    let mut items = payload.items;
    if items.is_empty() {
        if let Some(url) = payload.url {
            items.push(DownloadItemInput {
                url,
                audio_url: payload.audio_url,
                filename: payload.filename,
                referrer: payload.referrer,
                headers: payload.headers,
                connections: payload.connections,
                media_mode: payload.media_mode,
                format_selector: payload.format_selector,
                cookies: payload.cookies,
            });
        }
    }

    if items.is_empty() {
        return HttpResponse::error(400, "Bad Request", "No download URLs provided");
    }
    if items.len() > MAX_BATCH_ITEMS {
        items.truncate(MAX_BATCH_ITEMS);
    }

    let mut task_ids = Vec::with_capacity(items.len());
    let mut errors = Vec::new();

    for item in items {
        let trimmed_url = item.url.trim().to_string();
        if !is_allowed_bridge_url(&trimmed_url) {
            errors.push(format!("Unsupported or invalid URL: {trimmed_url}"));
            continue;
        }

        let mut headers = item.headers;
        if let Some(ref_url) = item.referrer.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let has_referer = headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("referer"));
            if !has_referer {
                upsert_header(&mut headers, "Referer".to_string(), ref_url.to_string());
            }
        }

        let safe_filename = item
            .filename
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|raw| {
                // Keep only the basename before sanitizing so nested relative paths cannot escape save_dir.
                let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
                sanitize_filename(base)
            })
            .filter(|s| !s.is_empty() && s != "download.bin");

        let audio_url = item
            .audio_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && is_allowed_bridge_url(s))
            .map(ToString::to_string);

        let dl_req = DownloadRequest {
            url: trimmed_url,
            audio_url,
            save_dir: None, // Always use BoltDL's configured default_dir for path safety
            filename: safe_filename,
            connections: item.connections.map(|c| c.clamp(1, 32)),
            headers,
            media_mode: item.media_mode,
            format_selector: item.format_selector,
            allow_html: false,
            ephemeral_cookies: item.cookies,
            cookies_file: None,
            info_json_path: None,
        };

        match state.manager.add_download(dl_req) {
            Ok(id) => task_ids.push(id),
            Err(e) => errors.push(e.to_string()),
        }
    }

    if !task_ids.is_empty() && payload.open_window {
        if let Some(cb) = &state.hooks.show_window {
            cb();
        }
    }

    if task_ids.is_empty() {
        return HttpResponse::json(
            400,
            "Bad Request",
            &CreateDownloadsResp {
                ok: false,
                task_ids,
                errors,
            },
        );
    }

    HttpResponse::json(
        200,
        "OK",
        &CreateDownloadsResp {
            ok: true,
            task_ids,
            errors,
        },
    )
}

fn handle_task_action(path: &str, state: &BridgeState) -> HttpResponse {
    let rest = &path["/api/v1/tasks/".len()..];
    let Some((id_str, action)) = rest.split_once('/') else {
        return HttpResponse::error(404, "Not Found", "Unknown task action");
    };
    let Ok(id) = id_str.parse::<TaskId>() else {
        return HttpResponse::error(400, "Bad Request", "Invalid task id");
    };

    match action {
        "pause" => match state.manager.pause(id) {
            Ok(()) => HttpResponse::json(200, "OK", &OkResp { ok: true }),
            Err(e) => HttpResponse::error(400, "Bad Request", e.to_string()),
        },
        "resume" => match state.manager.resume(id) {
            Ok(()) => HttpResponse::json(200, "OK", &OkResp { ok: true }),
            Err(e) => HttpResponse::error(400, "Bad Request", e.to_string()),
        },
        "cancel" => match state.manager.cancel(id) {
            Ok(()) => HttpResponse::json(200, "OK", &OkResp { ok: true }),
            Err(e) => HttpResponse::error(400, "Bad Request", e.to_string()),
        },
        "reveal" => {
            let Some(task) = state.manager.get_task(id) else {
                return HttpResponse::error(404, "Not Found", "Task not found");
            };
            let target = if task.final_path.exists() {
                task.final_path
            } else if task.part_path.exists() {
                task.part_path
            } else {
                task.save_dir
            };
            if let Some(cb) = &state.hooks.reveal_path {
                cb(target);
            }
            HttpResponse::json(200, "OK", &OkResp { ok: true })
        }
        "open" => {
            let Some(task) = state.manager.get_task(id) else {
                return HttpResponse::error(404, "Not Found", "Task not found");
            };
            if !matches!(task.status, TaskStatus::Completed) {
                return HttpResponse::error(400, "Bad Request", "Task is not completed");
            }
            if !task.final_path.exists() {
                return HttpResponse::error(400, "Bad Request", "Downloaded file does not exist");
            }
            if let Some(cb) = &state.hooks.open_path {
                cb(task.final_path);
            }
            HttpResponse::json(200, "OK", &OkResp { ok: true })
        }
        _ => HttpResponse::error(404, "Not Found", "Unknown task action"),
    }
}

fn parse_query_usize(query: &str, key: &str) -> Option<usize> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return v.parse::<usize>().ok();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn test_origin_policy_allows_extensions_and_blocks_web_origins() {
        assert!(is_allowed_origin(None));
        assert!(is_allowed_origin(Some("chrome-extension://abcdefghijklmnop")));
        assert!(is_allowed_origin(Some("moz-extension://1234-5678")));
        assert!(is_allowed_origin(Some("safari-web-extension://uuid")));
        assert!(!is_allowed_origin(Some("https://evil.example.com")));
        assert!(!is_allowed_origin(Some("http://localhost:3000")));
        assert!(!is_allowed_origin(Some("null")));
        assert!(!is_allowed_origin(Some("file://")));
    }

    #[test]
    fn test_host_policy_blocks_dns_rebinding() {
        assert!(is_allowed_host(Some("127.0.0.1")));
        assert!(is_allowed_host(Some("127.0.0.1:16789")));
        assert!(is_allowed_host(Some("localhost:16789")));
        assert!(is_allowed_host(Some("[::1]:16789")));
        assert!(!is_allowed_host(None));
        assert!(!is_allowed_host(Some("evil.com:16789")));
        assert!(!is_allowed_host(Some("127.0.0.1.evil.com:16789")));
    }

    #[test]
    fn test_allowed_bridge_url_schemes() {
        assert!(is_allowed_bridge_url("https://example.com/file.zip"));
        assert!(is_allowed_bridge_url("http://127.0.0.1:8080/a.bin"));
        assert!(is_allowed_bridge_url("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567"));
        assert!(is_allowed_bridge_url("thunder://QUFodHRwczovL2V4YW1wbGUuY29tL2EuemlwWlo="));
        assert!(!is_allowed_bridge_url("file:///etc/passwd"));
        assert!(!is_allowed_bridge_url("blob:https://example.com/123"));
        assert!(!is_allowed_bridge_url("data:text/plain;base64,aGk="));
        assert!(!is_allowed_bridge_url("javascript:alert(1)"));
        assert!(!is_allowed_bridge_url("/Users/test/a.torrent"));
    }

    async fn send_raw_http(port: u16, raw: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connect bridge");
        s.write_all(raw.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        s.read_to_end(&mut out).await.unwrap();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_bridge_health_cors_and_csrf_protection() {
        let manager =
            DownloadManager::with_ephemeral_runtime(tokio::runtime::Handle::current()).unwrap();
        let mut cfg = manager.config();
        // Pick an ephemeral free port for test isolation
        let probe = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        cfg.browser_bridge_enabled = true;
        cfg.browser_bridge_port = port;
        manager.update_config(cfg).unwrap();

        let shown = Arc::new(AtomicBool::new(false));
        let shown_clone = shown.clone();
        let handle = BridgeHandle::start(
            manager.clone(),
            BridgeHooks {
                show_window: Some(Arc::new(move || {
                    shown_clone.store(true, Ordering::Release);
                })),
                reveal_path: None,
                open_path: None,
            },
        );

        // Wait up to 1s for bridge to bind
        let mut active = None;
        for _ in 0..40 {
            if let Some(p) = handle.active_port() {
                active = Some(p);
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let active_port = active.expect("bridge should bind");
        assert_eq!(active_port, port);

        // 1. Health check from chrome-extension origin succeeds with CORS echo
        let resp = send_raw_http(
            active_port,
            "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: chrome-extension://testext\r\n\r\n",
        )
        .await;
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "resp={resp}");
        assert!(resp.contains("Access-Control-Allow-Origin: chrome-extension://testext"));
        assert!(resp.contains("\"app\":\"BoltDL\""));

        // 2. Malicious web origin is rejected with 403
        let evil = send_raw_http(
            active_port,
            "GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.site\r\n\r\n",
        )
        .await;
        assert!(evil.starts_with("HTTP/1.1 403 Forbidden"), "evil={evil}");

        // 3. POST without X-BoltDL-Client is rejected with 403
        let no_hdr = send_raw_http(
            active_port,
            "POST /api/v1/window/show HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(no_hdr.starts_with("HTTP/1.1 403 Forbidden"), "no_hdr={no_hdr}");
        assert!(!shown.load(Ordering::Acquire));

        // 4. POST with X-BoltDL-Client triggers show_window hook
        let ok_show = send_raw_http(
            active_port,
            "POST /api/v1/window/show HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: chrome-extension://testext\r\nX-BoltDL-Client: browser-extension\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(ok_show.starts_with("HTTP/1.1 200 OK"), "ok_show={ok_show}");
        assert!(shown.load(Ordering::Acquire));

        // 5. Rejects file:// URL in POST /api/v1/downloads
        let bad_body = r#"{"items":[{"url":"file:///etc/passwd"}]}"#;
        let bad_dl = send_raw_http(
            active_port,
            &format!(
                "POST /api/v1/downloads HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: chrome-extension://testext\r\nX-BoltDL-Client: browser-extension\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                bad_body.len(),
                bad_body
            ),
        )
        .await;
        assert!(bad_dl.starts_with("HTTP/1.1 400 Bad Request"), "bad_dl={bad_dl}");

        // 6. POST /api/v1/tasks/{id}/open returns 404 for unknown task and 403 for web origin / DNS rebinding
        let open_web = send_raw_http(
            active_port,
            "POST /api/v1/tasks/999/open HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.site\r\nX-BoltDL-Client: browser-extension\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(open_web.starts_with("HTTP/1.1 403 Forbidden"), "open_web={open_web}");

        let rebind_get = send_raw_http(
            active_port,
            "GET /api/v1/tasks HTTP/1.1\r\nHost: evil.attacker.com:16789\r\n\r\n",
        )
        .await;
        assert!(rebind_get.starts_with("HTTP/1.1 403 Forbidden"), "rebind_get={rebind_get}");

        let rebind_open = send_raw_http(
            active_port,
            "POST /api/v1/tasks/1/open HTTP/1.1\r\nHost: evil.attacker.com:16789\r\nX-BoltDL-Client: browser-extension\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(rebind_open.starts_with("HTTP/1.1 403 Forbidden"), "rebind_open={rebind_open}");

        let open_missing = send_raw_http(
            active_port,
            "POST /api/v1/tasks/999/open HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: moz-extension://testext\r\nX-BoltDL-Client: browser-extension\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(open_missing.starts_with("HTTP/1.1 404 Not Found"), "open_missing={open_missing}");

        handle.stop();
        manager.shutdown();
    }
}
