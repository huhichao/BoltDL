use crate::i18n::Language;
use crate::model::{CoreError, CoreResult, EphemeralCookie};
use crate::probe::sanitize_filename;
use crate::tools::MediaToolsStatus;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::BufReader;
use tokio::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static TEMP_COOKIE_SEQ: AtomicU64 = AtomicU64::new(1);
static PROBE_CACHE_SEQ: AtomicU64 = AtomicU64::new(1);

const TEMP_COOKIE_PREFIX: &str = "boltdl-ephemeral-ck-";

/// RAII guard for a strictly ephemeral Netscape cookie file used ONLY during a single
/// `yt-dlp` subprocess invocation. Overwrites with zeros and deletes the file on `Drop`.
pub struct TempCookieGuard {
    path: PathBuf,
}

impl TempCookieGuard {
    pub fn create(cookies: &[EphemeralCookie]) -> CoreResult<Self> {
        let dir = std::env::temp_dir();
        let seq = TEMP_COOKIE_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = dir.join(format!("{TEMP_COOKIE_PREFIX}{pid}-{seq}.txt"));
        let content = format_netscape_cookies(cookies);

        let mut opts = OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&path)?;
        file.write_all(content.as_bytes())?;
        file.flush()?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempCookieGuard {
    fn drop(&mut self) {
        if let Ok(meta) = fs::metadata(&self.path) {
            let len = meta.len().min(512 * 1024) as usize;
            if len > 0 {
                if let Ok(mut f) = OpenOptions::new().write(true).open(&self.path) {
                    let _ = f.write_all(&vec![0u8; len]);
                    let _ = f.flush();
                }
            }
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Removes any orphaned ephemeral cookie temp files left behind by an abrupt process crash.
pub fn cleanup_stale_temp_cookies() {
    let dir = std::env::temp_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|n| n.strip_prefix(TEMP_COOKIE_PREFIX))
            .and_then(|n| n.strip_suffix(".txt"))
            .and_then(|n| n.split_once('-'))
            .and_then(|(pid, seq)| {
                seq.parse::<u64>()
                    .ok()
                    .and_then(|_| pid.parse::<u32>().ok())
            })
        else {
            continue;
        };
        // A second CLI/desktop process may still be using its cookie file.
        if pid != std::process::id() && owner_exited(pid) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(unix)]
fn owner_exited(pid: u32) -> bool {
    pid > 0
        && pid <= i32::MAX as u32
        && unsafe { libc::kill(pid as i32, 0) } == -1
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(windows)]
fn owner_exited(pid: u32) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }
    unsafe {
        let handle = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if handle.is_null() {
            return std::io::Error::last_os_error().raw_os_error() == Some(87); // ERROR_INVALID_PARAMETER
        }
        CloseHandle(handle);
        false
    }
}

/// Serializes ephemeral browser cookies into Netscape HTTP Cookie File format for `yt-dlp --cookies`.
pub fn format_netscape_cookies(cookies: &[EphemeralCookie]) -> String {
    let mut out = String::from("# Netscape HTTP Cookie File\n# Ephemeral BoltDL session\n");
    for c in cookies {
        let raw_domain = c.domain.trim();
        let name = c.name.trim();
        if raw_domain.is_empty() || name.is_empty() {
            continue;
        }
        // Strip control characters to prevent line injection.
        let clean = |s: &str| s.replace(['\r', '\n', '\t'], "");
        let domain_body = clean(raw_domain);
        let include_subdomains = if c.host_only { "FALSE" } else { "TRUE" };
        let domain = if c.http_only {
            format!("#HttpOnly_{domain_body}")
        } else {
            domain_body
        };
        let path = {
            let p = clean(&c.path);
            if p.is_empty() { "/".to_string() } else { p }
        };
        let secure = if c.secure { "TRUE" } else { "FALSE" };
        let expiry = c
            .expiration_date
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string());
        let name_clean = clean(name);
        let val_clean = clean(&c.value);
        out.push_str(&format!(
            "{domain}\t{include_subdomains}\t{path}\t{secure}\t{expiry}\t{name_clean}\t{val_clean}\n"
        ));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityPreset {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub selector: String,
    pub estimated_bytes: Option<u64>,
    pub is_audio_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaProbeResult {
    pub title: String,
    pub uploader: Option<String>,
    pub duration_secs: Option<u64>,
    pub webpage_url: String,
    pub is_live: bool,
    pub presets: Vec<QualityPreset>,
    pub info_json_path: Option<PathBuf>,
}

/// Converts a friendly preset choice (`"best"`, `"1080p"`, `"720p"`, `"audio"`) or raw
/// `yt-dlp` format selector expression into a `-f` argument.
pub fn build_format_selector(choice: &str) -> String {
    let trimmed = choice.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("best") {
        return "bestvideo+bestaudio/best".to_string();
    }
    if trimmed.eq_ignore_ascii_case("audio") {
        return "bestaudio/best".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(h_str) = lower.strip_suffix('p') {
        if let Ok(h) = h_str.parse::<u32>() {
            if h >= 144 && h <= 8640 {
                return format!("bestvideo[height<={h}]+bestaudio/best[height<={h}]/best");
            }
        }
    }
    trimmed.to_string()
}

/// Losslessly muxes a standalone video track and standalone audio track into a single
/// container using `ffmpeg -c copy` (no re-encoding, typically completes in < 1 second).
pub async fn mux_video_and_audio(
    tools: &MediaToolsStatus,
    video_path: &Path,
    audio_path: &Path,
    output_path: &Path,
) -> CoreResult<()> {
    let ffmpeg = tools
        .ffmpeg
        .as_ref()
        .ok_or_else(|| CoreError::Protocol("ffmpeg is not installed".to_string()))?;

    let mut cmd = Command::new(&ffmpeg.path);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.arg("-y")
        .arg("-loglevel")
        .arg("error")
        .arg("-i")
        .arg(video_path)
        .arg("-i")
        .arg(audio_path)
        .arg("-c")
        .arg("copy")
        .arg("-map")
        .arg("0:v:0")
        .arg("-map")
        .arg("1:a:0")
        .arg("-shortest")
        .arg(output_path);

    let out = cmd.output().await?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(CoreError::Protocol(format!(
            "ffmpeg mux failed: {}",
            stderr.trim()
        )))
    }
}

/// Normalizes a media URL before passing it to `yt-dlp`.
pub fn normalize_media_url(raw: &str) -> String {
    raw.trim().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaErrorKind {
    BotCheck,
    ReloadRequired,
    LoginRequired,
    DrmProtected,
    Other,
}

pub fn classify_media_error(stderr: &str, _url: &str) -> MediaErrorKind {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("drm")
        || lower.contains("widevine")
        || lower.contains("fairplay")
        || lower.contains("protected by")
    {
        return MediaErrorKind::DrmProtected;
    }
    if lower.contains("not a bot")
        || lower.contains("sign in to confirm")
        || lower.contains("cookies for the authentication")
        || lower.contains("--cookies-from-browser or --cookies")
    {
        return MediaErrorKind::BotCheck;
    }
    if lower.contains("page needs to be reloaded")
        || lower.contains("playability status: unplayable")
    {
        return MediaErrorKind::ReloadRequired;
    }
    if lower.contains("fresh cookies")
        || lower.contains("cookies are needed")
        || lower.contains("login required")
        || lower.contains("sign in")
        || lower.contains("private video")
    {
        return MediaErrorKind::LoginRequired;
    }
    MediaErrorKind::Other
}

pub fn format_friendly_media_error(stderr: &str, url: &str, lang: Language) -> String {
    let kind = classify_media_error(stderr, url);
    let summary = extract_ytdlp_error_line(stderr);
    match (kind, lang) {
        (MediaErrorKind::BotCheck, Language::ZhCn) => format!(
            "目标站点拦截了当前网络（触发人机验证）。请在浏览器打开视频后使用 BoltDL 扩展实时带登录态下载，或切换代理节点并更新媒体组件。（{summary}）"
        ),
        (MediaErrorKind::BotCheck, Language::EnUs) => format!(
            "The site requested bot verification for this IP. Open the video in your browser and download via the BoltDL extension (live session cookies), or switch proxy node & update media tools. ({summary})"
        ),
        (MediaErrorKind::ReloadRequired, Language::ZhCn) => format!(
            "目标站点拒绝了本次解析（通常是 yt-dlp 版本过旧）。请在设置中更新媒体组件或切换代理节点后重试。（{summary}）"
        ),
        (MediaErrorKind::ReloadRequired, Language::EnUs) => format!(
            "The site rejected this extraction (usually outdated yt-dlp). Update media tools in Settings or switch proxy node and retry. ({summary})"
        ),
        (MediaErrorKind::LoginRequired, Language::ZhCn) => format!(
            "该视频需要有效登录态，或页面接口受防爬/签名限制。请在浏览器播放后通过 BoltDL 扩展一键下载或「抓取当前页资源」选择嗅探到的视频流。（{summary}）"
        ),
        (MediaErrorKind::LoginRequired, Language::EnUs) => format!(
            "This video requires valid session cookies or the page API is restricted. Play it in your browser and download via the BoltDL extension's live stream capture. ({summary})"
        ),
        (MediaErrorKind::DrmProtected, Language::ZhCn) => {
            "该视频受 DRM 加密保护，不支持下载。".to_string()
        }
        (MediaErrorKind::DrmProtected, Language::EnUs) => {
            "This stream is DRM-protected and cannot be downloaded.".to_string()
        }
        (MediaErrorKind::Other, Language::ZhCn) => format!("媒体解析/下载失败：{summary}"),
        (MediaErrorKind::Other, Language::EnUs) => format!("Media download failed: {summary}"),
    }
}

fn extract_ytdlp_error_line(stderr: &str) -> String {
    for line in stderr.lines().rev() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("ERROR:") {
            return rest.trim().chars().take(220).collect();
        }
    }
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim().chars().take(220).collect())
        .unwrap_or_else(|| "unknown error".to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub struct YtdlpProgress {
    pub percent: Option<f64>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<u64>,
    pub eta_secs: Option<u64>,
    pub filename: Option<String>,
    pub finished: bool,
}

const PROG_TEMPLATE_PREFIX: &str = "BOLTDL_PROG:";
const POST_TEMPLATE_PREFIX: &str = "BOLTDL_POST:";
const FINAL_PATH_PREFIX: &str = "BOLTDL_FINAL:";

/// Parses JSON-encoded final output filepath emitted by `--print "after_move:BOLTDL_FINAL:%(filepath)j"`.
pub fn parse_ytdlp_final_path(line: &str) -> Option<PathBuf> {
    let raw = line.trim().strip_prefix(FINAL_PATH_PREFIX)?;
    let path_str: String = serde_json::from_str(raw).ok()?;
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(PathBuf::from(trimmed))
}

/// Synthesizes ephemeral Netscape cookies from an HTTP `Cookie` request header when
/// in-memory `ephemeral_cookies` are unavailable (e.g. retrying a persisted task after restart).
pub fn synthesize_cookies_from_headers(
    url: &str,
    headers: &[(String, String)],
) -> Vec<EphemeralCookie> {
    let cookie_val = headers
        .iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("cookie"))
        .map(|(_, v)| v.trim())
        .filter(|s| !s.is_empty());
    let Some(raw_cookie) = cookie_val else {
        return Vec::new();
    };

    let domain = if let Ok(parsed) = reqwest::Url::parse(url) {
        match parsed.host_str() {
            Some(host) if !host.is_empty() => {
                let parts: Vec<&str> = host.trim_start_matches('.').split('.').collect();
                if parts.len() >= 2 {
                    format!(".{}.{}", parts[parts.len() - 2], parts[parts.len() - 1])
                } else {
                    format!(".{}", host.trim_start_matches('.'))
                }
            }
            _ => return Vec::new(),
        }
    } else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for pair in raw_cookie.split(';') {
        let trimmed = pair.trim();
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() {
            continue;
        }
        let secure = name.starts_with("__Secure-") || name.starts_with("__Host-");
        out.push(EphemeralCookie {
            domain: domain.clone(),
            host_only: false,
            path: "/".to_string(),
            secure,
            http_only: false,
            expiration_date: None,
            name: name.to_string(),
            value: value.to_string(),
        });
    }
    out
}

/// Parses structured JSON output emitted by `--progress-template "download:BOLTDL_PROG:%(progress)j"`.
pub fn parse_ytdlp_progress_template(line: &str) -> Option<YtdlpProgress> {
    let raw = line.trim().strip_prefix(PROG_TEMPLATE_PREFIX)?;
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let status = v.get("status").and_then(|x| x.as_str()).unwrap_or("");
    let finished = status.eq_ignore_ascii_case("finished");

    let as_u64 = |key: &str| -> Option<u64> {
        v.get(key).and_then(|x| {
            x.as_u64()
                .or_else(|| x.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f.round() as u64))
        })
    };

    let downloaded_bytes = as_u64("downloaded_bytes");
    let total_bytes = as_u64("total_bytes").or_else(|| as_u64("total_bytes_estimate")).filter(|&t| t > 0);
    let speed_bps = as_u64("speed");
    let eta_secs = as_u64("eta");
    let filename = v
        .get("filename")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let percent = if finished {
        Some(100.0)
    } else if let Some(p) = v.get("_percent").and_then(|x| x.as_f64()).filter(|p| p.is_finite()) {
        Some(p.clamp(0.0, 100.0))
    } else if let (Some(dl), Some(tot)) = (downloaded_bytes, total_bytes) {
        Some(((dl as f64 / tot as f64) * 100.0).clamp(0.0, 100.0))
    } else {
        None
    };

    Some(YtdlpProgress {
        percent,
        downloaded_bytes,
        total_bytes,
        speed_bps,
        eta_secs,
        filename,
        finished,
    })
}

/// Parses structured postprocessor output emitted by `--progress-template "postprocess:BOLTDL_POST:%(progress)j"`.
pub fn parse_ytdlp_postprocess_template(line: &str) -> Option<(String, String)> {
    let raw = line.trim().strip_prefix(POST_TEMPLATE_PREFIX)?;
    let v: serde_json::Value = serde_json::from_str(raw).ok()?;
    let status = v.get("status").and_then(|x| x.as_str())?.trim().to_string();
    let pp = v
        .get("postprocessor")
        .and_then(|x| x.as_str())
        .unwrap_or("Postprocessor")
        .trim()
        .to_string();
    Some((status, pp))
}

/// Parses a `yt-dlp --newline` progress line, including unknown-total lines without `%`, e.g.:
/// `[download]  42.3% of ~ 125.40MiB at   12.34MiB/s ETA 00:08`
/// `[download] 100% of 54.21MiB in 00:00:05 at 10.8MiB/s`
/// `[download]   12.40MiB at    1.50MiB/s (00:08)`
pub fn parse_ytdlp_progress_line(line: &str) -> Option<YtdlpProgress> {
    let rest = line.trim().strip_prefix("[download]")?.trim();
    if let Some(pct_idx) = rest.find('%') {
        let pct_str = rest[..pct_idx].trim();
        let percent: f64 = pct_str.parse().ok()?;
        if !percent.is_finite() {
            return None;
        }
        let clamped = percent.clamp(0.0, 100.0);
        let after_pct = rest[pct_idx + 1..].trim();
        let total_bytes = after_pct
            .strip_prefix("of")
            .map(|s| s.trim().trim_start_matches('~').trim())
            .and_then(|s| s.split_whitespace().next())
            .and_then(parse_human_size_bytes)
            .filter(|&t| t > 0);

        let speed_bps = after_pct
            .find(" at ")
            .map(|i| after_pct[i + 4..].trim())
            .and_then(|s| s.split_whitespace().next())
            .and_then(|tok| tok.strip_suffix("/s"))
            .and_then(parse_human_size_bytes);

        let downloaded_bytes = total_bytes.map(|t| ((t as f64) * (clamped / 100.0)).round() as u64);

        return Some(YtdlpProgress {
            percent: Some(clamped),
            downloaded_bytes,
            total_bytes,
            speed_bps,
            eta_secs: None,
            filename: None,
            finished: clamped >= 100.0 && rest.contains(" in "),
        });
    }

    // Fallback for unknown-size stream lines: `[download]   12.40MiB at  1.50MiB/s`
    let first_tok = rest.split_whitespace().next()?;
    let downloaded_bytes = parse_human_size_bytes(first_tok)?;
    let speed_bps = rest
        .find(" at ")
        .map(|i| rest[i + 4..].trim())
        .and_then(|s| s.split_whitespace().next())
        .and_then(|tok| tok.strip_suffix("/s"))
        .and_then(parse_human_size_bytes);

    Some(YtdlpProgress {
        percent: None,
        downloaded_bytes: Some(downloaded_bytes),
        total_bytes: None,
        speed_bps,
        eta_secs: None,
        filename: None,
        finished: false,
    })
}

/// Parses `ffmpeg -stats` stderr progress lines (e.g. `frame=  120 ... size=   4096KiB time=00:00:08.00 bitrate=4194.3kbits/s speed=2.50x`).
pub fn parse_ffmpeg_progress_line(line: &str) -> Option<YtdlpProgress> {
    let trimmed = line.trim();
    if !trimmed.contains("time=") || !trimmed.contains("size=") {
        return None;
    }
    let extract_kv = |key: &str| -> Option<&str> {
        let idx = trimmed.find(key)?;
        let after = trimmed[idx + key.len()..].trim_start();
        after.split_whitespace().next()
    };

    let size_tok = extract_kv("size=")?;
    let downloaded_bytes = parse_human_size_bytes(size_tok)?;

    let bitrate_bps: Option<f64> = extract_kv("bitrate=").and_then(|tok| {
        let low = tok.to_ascii_lowercase();
        if let Some(num) = low.strip_suffix("kbits/s") {
            num.parse::<f64>().ok().map(|v| v * 1000.0 / 8.0)
        } else if let Some(num) = low.strip_suffix("mbits/s") {
            num.parse::<f64>().ok().map(|v| v * 1_000_000.0 / 8.0)
        } else if let Some(num) = low.strip_suffix("bits/s") {
            num.parse::<f64>().ok().map(|v| v / 8.0)
        } else {
            None
        }
    });
    let speed_mult: f64 = extract_kv("speed=")
        .and_then(|tok| tok.trim_end_matches('x').parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(1.0);
    let speed_bps = bitrate_bps
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|b| (b * speed_mult).round() as u64);

    Some(YtdlpProgress {
        percent: None,
        downloaded_bytes: Some(downloaded_bytes),
        total_bytes: None,
        speed_bps,
        eta_secs: None,
        filename: None,
        finished: false,
    })
}

/// Extracts a human-readable stage message from `yt-dlp` informational stdout lines.
pub fn parse_ytdlp_stage_line(line: &str, lang: Language) -> Option<(String, Option<usize>)> {
    let t = line.trim();
    let zh = matches!(lang, Language::ZhCn);
    if t.starts_with("[info]") && t.contains("Downloading ") && t.contains("format(s)") {
        let count_num = t
            .split("Downloading ")
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .and_then(|n| n.parse::<usize>().ok());
        // yt-dlp prints `Downloading 1 format(s): 721+251` for merged video+audio pairs;
        // count `+`-separated format IDs so StreamTracker knows there are 2 streams upfront.
        let plus_count = t
            .split("format(s):")
            .nth(1)
            .map(|rest| {
                rest.split(',')
                    .map(|item| item.split('+').filter(|s| !s.trim().is_empty()).count())
                    .sum::<usize>()
            })
            .filter(|&n| n > 0);
        let count = match (count_num, plus_count) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
        let msg = match count {
            Some(n) if n > 1 => {
                if zh {
                    format!("已解析到 {n} 条音视频流，准备下载…")
                } else {
                    format!("Resolved {n} streams, preparing download...")
                }
            }
            _ => {
                if zh {
                    "已获取下载地址，准备传输…".to_string()
                } else {
                    "Stream resolved, starting transfer...".to_string()
                }
            }
        };
        return Some((msg, count));
    }
    if t.starts_with('[') && !t.starts_with("[download]") && !t.starts_with("[hlsnative]") && !t.starts_with("[dashsegments]") {
        let msg = if t.contains("Extracting URL") {
            if zh { "正在解析目标链接…" } else { "Extracting media URL..." }
        } else if t.contains("Downloading webpage") {
            if zh { "正在获取视频页面信息…" } else { "Fetching video webpage..." }
        } else if t.contains("player API JSON") || t.contains("client config") || t.contains("Downloading JSON") {
            if zh { "正在解析视频流地址…" } else { "Resolving stream manifest..." }
        } else if t.contains("Downloading player") || t.contains("Solving") {
            if zh { "正在处理播放签名校验…" } else { "Solving player signature..." }
        } else {
            return None;
        };
        return Some((msg.to_string(), None));
    }
    if t.starts_with("[hlsnative]") || t.starts_with("[dashsegments]") {
        let msg = if t.contains("Total fragments:") {
            if let Some(frags) = t.split("Total fragments:").nth(1).map(str::trim) {
                if zh {
                    format!("已加载分片清单（共 {frags} 个分片）…")
                } else {
                    format!("Loaded manifest ({frags} fragments)...")
                }
            } else if zh {
                "正在准备媒体分片…".to_string()
            } else {
                "Preparing media fragments...".to_string()
            }
        } else if zh {
            "正在获取媒体分片清单…".to_string()
        } else {
            "Loading media manifest...".to_string()
        };
        return Some((msg, None));
    }
    if t.starts_with('[') && t.contains("Extracting URL") {
        let msg = if zh {
            "正在解析网页与视频地址…".to_string()
        } else {
            "Extracting video info...".to_string()
        };
        return Some((msg, None));
    }
    None
}

fn parse_human_size_bytes(raw: &str) -> Option<u64> {
    let s = raw.trim().trim_start_matches('~');
    if s.is_empty() {
        return None;
    }
    let split = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let num: f64 = s[..split].parse().ok()?;
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let unit = s[split..].trim().to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "" | "b" => 1.0,
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}

/// Extracts output path from `yt-dlp` status lines (`Destination:`, `[Merger]`, etc.).
/// Ignores lines containing U+FFFD replacement characters (e.g. non-UTF-8 GBK console output
/// on Windows), because exact Unicode paths are delivered via `BOLTDL_FINAL:` JSON.
pub fn parse_ytdlp_destination(line: &str) -> Option<PathBuf> {
    let t = line.trim();
    if t.contains('\u{FFFD}') {
        return None;
    }
    if let Some(rest) = t.strip_prefix("[Merger] Merging formats into \"") {
        let p = rest.strip_suffix('"').unwrap_or(rest).trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Some(idx) = t.find("Destination:") {
        let p = t[idx + "Destination:".len()..].trim();
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    if let Some(rest) = t.strip_prefix("[download] ") {
        if let Some(p) = rest.strip_suffix(" has already been downloaded") {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
    }
    None
}

fn configure_base_ytdlp_cmd(
    tools: &MediaToolsStatus,
    work_dir: &Path,
    proxy_url: Option<&str>,
    headers: &[(String, String)],
    cookie_path: Option<&Path>,
    extractor_args: Option<&str>,
    force_ipv4: bool,
    strip_cookie_and_ua: bool,
) -> CoreResult<Command> {
    let ytdlp = tools
        .yt_dlp
        .as_ref()
        .ok_or_else(|| CoreError::Protocol("yt-dlp is not installed".to_string()))?;

    let effective_work_dir = if fs::create_dir_all(work_dir).is_ok() {
        work_dir.to_path_buf()
    } else {
        std::env::temp_dir()
    };

    let mut cmd = Command::new(&ytdlp.path);
    // Explicitly pin working directory to a writable folder so yt-dlp / Python tempfile
    // never attempts to create temp files inside C:\Windows\System32 when launched via
    // Windows shortcut or boltdl:// protocol handler.
    cmd.current_dir(&effective_work_dir)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUNBUFFERED", "1");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.arg("--no-warnings")
        .arg("--no-playlist")
        .arg("--no-check-certificates")
        .arg("--socket-timeout")
        .arg("20");

    if let Some(dir) = tools.ffmpeg_dir() {
        cmd.arg("--ffmpeg-location").arg(dir);
    }
    if let Some(deno) = tools.deno.as_ref() {
        cmd.arg("--js-runtimes")
            .arg(format!("deno:{}", deno.path.display()));
    }
    if let Some(proxy) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("--proxy").arg(proxy);
    }
    if let Some(ck) = cookie_path {
        cmd.arg("--cookies").arg(ck);
    }
    if let Some(ex) = extractor_args {
        cmd.arg("--extractor-args").arg(ex);
    }
    if force_ipv4 {
        cmd.arg("--force-ipv4");
    }
    for (k, v) in headers {
        let kl = k.trim().to_ascii_lowercase();
        if kl.is_empty() || kl == "range" || kl == "host" || kl == "content-length" {
            continue;
        }
        if strip_cookie_and_ua && (kl == "cookie" || kl == "user-agent") {
            continue;
        }
        cmd.arg("--add-header")
            .arg(format!("{}: {}", k.trim(), v.trim()));
    }
    Ok(cmd)
}

#[derive(Debug, Clone)]
struct RetryProfile {
    extractor_args: Option<&'static str>,
    force_ipv4: bool,
    use_cookies: bool,
}

fn build_retry_profiles(has_cookies: bool) -> Vec<RetryProfile> {
    let mut profiles = vec![
        RetryProfile {
            extractor_args: None,
            force_ipv4: false,
            use_cookies: has_cookies,
        },
        RetryProfile {
            extractor_args: None,
            force_ipv4: true,
            use_cookies: has_cookies,
        },
    ];
    if has_cookies {
        profiles.push(RetryProfile {
            extractor_args: None,
            force_ipv4: true,
            use_cookies: false,
        });
    }
    profiles
}

/// Probes video metadata & available resolutions via `yt-dlp -J` and caches `.info.json`
/// so the subsequent download can pass `--load-info-json` without re-extracting.
pub async fn probe_media(
    tools: &MediaToolsStatus,
    data_dir: &Path,
    url: &str,
    headers: &[(String, String)],
    ephemeral_cookies: &[EphemeralCookie],
    cookies_file: Option<&Path>,
    proxy_url: Option<&str>,
    lang: Language,
) -> CoreResult<MediaProbeResult> {
    let normalized_url = normalize_media_url(url);
    let url = normalized_url.as_str();
    let cache_dir = data_dir.join("cache");
    let synthesized_cookies = if ephemeral_cookies.is_empty() && cookies_file.is_none() {
        synthesize_cookies_from_headers(url, headers)
    } else {
        Vec::new()
    };
    let effective_ephemeral = if !ephemeral_cookies.is_empty() {
        ephemeral_cookies
    } else {
        &synthesized_cookies
    };
    let _guard = if !effective_ephemeral.is_empty() {
        Some(TempCookieGuard::create(effective_ephemeral)?)
    } else {
        None
    };
    let effective_cookie = _guard
        .as_ref()
        .map(TempCookieGuard::path)
        .or(cookies_file);

    let profiles = build_retry_profiles(effective_cookie.is_some());
    let mut last_stderr = String::new();
    let mut authed_stderr: Option<String> = None;

    for (_idx, prof) in profiles.iter().enumerate() {
        let ck = if prof.use_cookies {
            effective_cookie
        } else {
            None
        };
        let strip_hdrs = effective_cookie.is_some();
        let mut cmd = configure_base_ytdlp_cmd(
            tools,
            &cache_dir,
            proxy_url,
            headers,
            ck,
            prof.extractor_args,
            prof.force_ipv4,
            strip_hdrs,
        )?;
        cmd.arg("-J").arg("--").arg(url);
        let out = cmd.output().await?;
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let parsed = parse_probe_json(&stdout, url)?;
            // Persist temporary `.info.json` for `--load-info-json` reuse.
            let info_json_path = if fs::create_dir_all(&cache_dir).is_ok() {
                let seq = PROBE_CACHE_SEQ.fetch_add(1, Ordering::Relaxed);
                let p = cache_dir.join(format!("probe-{}-{seq}.info.json", std::process::id()));
                if fs::write(&p, out.stdout).is_ok() {
                    Some(p)
                } else {
                    None
                }
            } else {
                None
            };
            return Ok(MediaProbeResult {
                info_json_path,
                ..parsed
            });
        }

        let cur_stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let kind = classify_media_error(&cur_stderr, url);
        if prof.use_cookies && !cur_stderr.trim().is_empty() {
            authed_stderr = Some(cur_stderr.clone());
        }
        // Do not let a cookie-less fallback's bot-check error mask a more specific
        // error from an earlier authenticated attempt.
        if !prof.use_cookies
            && matches!(kind, MediaErrorKind::BotCheck | MediaErrorKind::LoginRequired)
        {
            if let Some(prev) = authed_stderr.as_ref() {
                last_stderr = prev.clone();
            } else {
                last_stderr = cur_stderr;
            }
        } else {
            last_stderr = cur_stderr;
        }
        if matches!(kind, MediaErrorKind::DrmProtected) {
            break;
        }
    }

    Err(CoreError::Protocol(format_friendly_media_error(
        &last_stderr,
        url,
        lang,
    )))
}

pub fn parse_probe_json(raw_json: &str, fallback_url: &str) -> CoreResult<MediaProbeResult> {
    let v: serde_json::Value = serde_json::from_str(raw_json)
        .map_err(|e| CoreError::Protocol(format!("Failed to parse yt-dlp JSON: {e}")))?;

    let title = v
        .get("title")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("video")
        .to_string();
    let uploader = v
        .get("uploader")
        .or_else(|| v.get("channel"))
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let duration_secs = v.get("duration").and_then(|x| x.as_f64()).map(|d| d.max(0.0) as u64);
    let webpage_url = v
        .get("webpage_url")
        .and_then(|x| x.as_str())
        .unwrap_or(fallback_url)
        .to_string();
    let is_live = v.get("is_live").and_then(|x| x.as_bool()).unwrap_or(false);

    let dur_f = duration_secs.unwrap_or(0) as f64;
    let estimate_size = |f: &serde_json::Value| -> u64 {
        if let Some(sz) = f.get("filesize").and_then(|x| x.as_u64()) {
            if sz > 0 {
                return sz;
            }
        }
        if let Some(sz) = f.get("filesize_approx").and_then(|x| x.as_u64()) {
            if sz > 0 {
                return sz;
            }
        }
        if let Some(tbr) = f.get("tbr").and_then(|x| x.as_f64()) {
            if tbr > 0.0 && dur_f > 0.0 {
                return (tbr * 1000.0 / 8.0 * dur_f) as u64;
            }
        }
        0
    };

    let mut best_audio_bytes: u64 = 0;
    let mut best_audio_detail = String::new();
    let mut by_height: BTreeMap<u32, (u64, String)> = BTreeMap::new();

    if let Some(formats) = v.get("formats").and_then(|x| x.as_array()) {
        for f in formats {
            let vcodec = f.get("vcodec").and_then(|x| x.as_str()).unwrap_or("none");
            let acodec = f.get("acodec").and_then(|x| x.as_str()).unwrap_or("none");
            let has_video = vcodec != "none";
            let has_audio = acodec != "none";
            let est = estimate_size(f);

            if has_audio && !has_video && est >= best_audio_bytes {
                best_audio_bytes = est;
                let ext = f.get("ext").and_then(|x| x.as_str()).unwrap_or("m4a");
                best_audio_detail = format!("{ext} · {acodec}");
            }
            if has_video {
                if let Some(h) = f.get("height").and_then(|x| x.as_u64()).map(|h| h as u32) {
                    if h >= 144 {
                        let ext = f.get("ext").and_then(|x| x.as_str()).unwrap_or("mp4");
                        let fps = f
                            .get("fps")
                            .and_then(|x| x.as_f64())
                            .map(|n| format!(" · {}fps", n.round() as u32))
                            .unwrap_or_default();
                        let detail = format!("{ext} · {vcodec}{fps}");
                        let entry = by_height.entry(h).or_insert((0, detail.clone()));
                        if est > entry.0 {
                            *entry = (est, detail);
                        }
                    }
                }
            }
        }
    }

    let mut presets = vec![QualityPreset {
        id: "best".to_string(),
        label: "Best Quality (Auto Merge)".to_string(),
        detail: "bestvideo+bestaudio".to_string(),
        selector: build_format_selector("best"),
        estimated_bytes: None,
        is_audio_only: false,
    }];

    for (h, (vid_est, detail)) in by_height.into_iter().rev() {
        let combined = vid_est.saturating_add(best_audio_bytes);
        presets.push(QualityPreset {
            id: format!("{h}p"),
            label: format!("{h}p"),
            detail,
            selector: build_format_selector(&format!("{h}p")),
            estimated_bytes: (combined > 0).then_some(combined),
            is_audio_only: false,
        });
    }

    if best_audio_bytes > 0 || !best_audio_detail.is_empty() {
        presets.push(QualityPreset {
            id: "audio".to_string(),
            label: "Audio Only".to_string(),
            detail: if best_audio_detail.is_empty() {
                "m4a".to_string()
            } else {
                best_audio_detail
            },
            selector: build_format_selector("audio"),
            estimated_bytes: (best_audio_bytes > 0).then_some(best_audio_bytes),
            is_audio_only: true,
        });
    }

    Ok(MediaProbeResult {
        title,
        uploader,
        duration_secs,
        webpage_url,
        is_live,
        presets,
        info_json_path: None,
    })
}

pub struct MediaDownloadParams<'a> {
    pub url: &'a str,
    pub save_dir: &'a Path,
    pub custom_filename: Option<&'a str>,
    pub format_selector: Option<&'a str>,
    pub concurrent_fragments: usize,
    pub speed_limit_bps: u64,
    pub proxy_url: Option<&'a str>,
    pub headers: &'a [(String, String)],
    pub ephemeral_cookies: &'a [EphemeralCookie],
    pub cookies_file: Option<&'a Path>,
    pub info_json_path: Option<&'a Path>,
    pub lang: Language,
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    Stage {
        is_merging: bool,
        detail: String,
    },
    Progress {
        percent: Option<f64>,
        downloaded_bytes: Option<u64>,
        total_bytes: Option<u64>,
        speed_bps: Option<u64>,
        eta_secs: Option<u64>,
        stream_detail: Option<String>,
    },
    Destination(PathBuf),
}

enum PipeLine {
    Stdout(String),
    Stderr(String),
}

/// Spawns a dedicated reader task that drains raw bytes from a child pipe until EOF,
/// splitting on `\r` or `\n` and decoding lossily as UTF-8 so non-UTF-8 console output
/// (e.g. GBK/CP936 Chinese filenames from Windows PyInstaller `yt-dlp.exe`) NEVER
/// aborts reading or deadlocks the child's stdout/stderr pipe buffer.
fn spawn_pipe_reader<R>(
    stream: R,
    is_stderr: bool,
    tx: tokio::sync::mpsc::Sender<PipeLine>,
) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut reader = BufReader::new(stream);
        let mut chunk = [0u8; 4096];
        let mut line_buf: Vec<u8> = Vec::with_capacity(512);
        const MAX_LINE_BYTES: usize = 64 * 1024;

        loop {
            match reader.read(&mut chunk).await {
                Ok(0) => break,
                Ok(n) => {
                    for &b in &chunk[..n] {
                        if b == b'\n' || b == b'\r' {
                            if !line_buf.is_empty() {
                                let line = String::from_utf8_lossy(&line_buf).into_owned();
                                line_buf.clear();
                                let msg = if is_stderr {
                                    PipeLine::Stderr(line)
                                } else {
                                    PipeLine::Stdout(line)
                                };
                                if tx.send(msg).await.is_err() {
                                    return;
                                }
                            }
                        } else if line_buf.len() < MAX_LINE_BYTES {
                            line_buf.push(b);
                        }
                    }
                }
                Err(_) => break,
            }
        }
        if !line_buf.is_empty() {
            let line = String::from_utf8_lossy(&line_buf).into_owned();
            let msg = if is_stderr {
                PipeLine::Stderr(line)
            } else {
                PipeLine::Stdout(line)
            };
            let _ = tx.send(msg).await;
        }
    })
}

/// Kills a child process and its entire descendant tree.
/// On Windows, PyInstaller onefile `yt-dlp.exe` spawns a real worker child process;
/// `child.kill()` alone only terminates the bootloader parent, leaving an orphan worker
/// that keeps writing to and locking `.part` files.
async fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let mut tk = Command::new("taskkill");
        tk.creation_flags(CREATE_NO_WINDOW)
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = tk.status().await;
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[derive(Default)]
struct StreamTracker {
    expected_streams: usize,
    seen_files: Vec<String>,
    finished_files: Vec<String>,
    completed_bytes: u64,
    last_stream_bytes: u64,
    last_stream_total: Option<u64>,
    max_overall_pct: f64,
}

impl StreamTracker {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn set_expected_streams(&mut self, count: usize) {
        self.expected_streams = count.max(1);
    }

    fn map_progress(&mut self, p: YtdlpProgress, lang: Language) -> MediaEvent {
        let key = p.filename.clone().unwrap_or_default();
        if !key.is_empty() && !self.seen_files.contains(&key) {
            self.seen_files.push(key.clone());
            self.last_stream_bytes = 0;
            self.last_stream_total = None;
        }
        let stream_idx = if !key.is_empty() {
            self.seen_files.iter().position(|f| f == &key).unwrap_or(0) + 1
        } else {
            self.seen_files.len().max(1)
        };
        let total_streams = self.expected_streams.max(self.seen_files.len()).max(1);

        let cur_dl = p.downloaded_bytes.unwrap_or(self.last_stream_bytes);
        self.last_stream_bytes = cur_dl;
        if let Some(t) = p.total_bytes.filter(|&v| v > 0) {
            self.last_stream_total = Some(t);
        }

        let agg_downloaded = self.completed_bytes.saturating_add(cur_dl);
        let agg_total = self
            .last_stream_total
            .map(|t| self.completed_bytes.saturating_add(t));

        let overall_pct = if total_streams > 1 {
            let stream_pct = p
                .percent
                .or_else(|| {
                    self.last_stream_total
                        .map(|t| (cur_dl as f64 / t as f64) * 100.0)
                })
                .unwrap_or(0.0)
                .clamp(0.0, 100.0);
            // Reserve 2% for post-merge so multi-stream downloads smoothly approach 98% monotonically.
            let span = 98.0 / (total_streams as f64);
            let completed_streams = self.finished_files.len().min(total_streams - 1) as f64;
            let base = if p.finished && self.finished_files.contains(&key) {
                (stream_idx as f64) * span
            } else {
                completed_streams * span + (stream_pct / 100.0) * span
            };
            let lo = if self.max_overall_pct.is_finite() {
                self.max_overall_pct.clamp(0.0, 98.0)
            } else {
                0.0
            };
            let clamped = if base.is_finite() {
                base.clamp(lo, 98.0)
            } else {
                lo
            };
            self.max_overall_pct = clamped;
            Some(clamped)
        } else {
            p.percent.map(|v| {
                let lo = if self.max_overall_pct.is_finite() {
                    self.max_overall_pct.clamp(0.0, 100.0)
                } else {
                    0.0
                };
                let c = if v.is_finite() { v.clamp(lo, 100.0) } else { lo };
                self.max_overall_pct = c;
                c
            })
        };

        if p.finished && !key.is_empty() && !self.finished_files.contains(&key) {
            self.finished_files.push(key);
            self.completed_bytes = self
                .completed_bytes
                .saturating_add(self.last_stream_total.unwrap_or(cur_dl));
            self.last_stream_bytes = 0;
            self.last_stream_total = None;
        }

        let stream_detail = if total_streams > 1 {
            let zh = matches!(lang, Language::ZhCn);
            Some(if zh {
                format!("流 {stream_idx}/{total_streams}")
            } else {
                format!("Stream {stream_idx}/{total_streams}")
            })
        } else {
            None
        };

        MediaEvent::Progress {
            percent: overall_pct,
            downloaded_bytes: Some(agg_downloaded),
            total_bytes: agg_total,
            speed_bps: p.speed_bps,
            eta_secs: p.eta_secs,
            stream_detail,
        }
    }
}

/// Runs `yt-dlp` with generic fallback retries, streaming progress events
/// and gracefully terminating the child process when `stop_notify` fires.
pub async fn run_media_download<F>(
    tools: &MediaToolsStatus,
    params: MediaDownloadParams<'_>,
    stop_notify: &tokio::sync::Notify,
    is_stopped: impl Fn() -> bool,
    mut on_event: F,
) -> CoreResult<Option<PathBuf>>
where
    F: FnMut(MediaEvent),
{
    fs::create_dir_all(params.save_dir)?;
    let normalized_url = normalize_media_url(params.url);
    let target_url = normalized_url.as_str();

    let synthesized_cookies =
        if params.ephemeral_cookies.is_empty() && params.cookies_file.is_none() {
            synthesize_cookies_from_headers(target_url, params.headers)
        } else {
            Vec::new()
        };
    let effective_ephemeral = if !params.ephemeral_cookies.is_empty() {
        params.ephemeral_cookies
    } else {
        &synthesized_cookies
    };
    let _cookie_guard = if !effective_ephemeral.is_empty() {
        Some(TempCookieGuard::create(effective_ephemeral)?)
    } else {
        None
    };
    let effective_cookie = _cookie_guard
        .as_ref()
        .map(TempCookieGuard::path)
        .or(params.cookies_file);

    let selector = build_format_selector(params.format_selector.unwrap_or("best"));
    let is_audio_only = params
        .format_selector
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("audio"));

    let output_template = if let Some(name) = params
        .custom_filename
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let safe = sanitize_filename(name);
        let stem = safe
            .rsplit_once('.')
            .filter(|(_, ext)| !ext.is_empty() && ext.len() <= 5)
            .map(|(s, _)| s)
            .unwrap_or(&safe);
        params.save_dir.join(format!("{stem}.%(ext)s"))
    } else {
        params.save_dir.join("%(title).120B.%(ext)s")
    };

    let profiles = build_retry_profiles(effective_cookie.is_some());
    let mut last_stderr = String::new();
    let mut authed_stderr: Option<String> = None;
    let mut last_dest: Option<PathBuf> = None;
    let total_attempts = profiles.len();
    let mut tracker = StreamTracker::default();
    let zh = matches!(params.lang, Language::ZhCn);

    for (attempt, prof) in profiles.iter().enumerate() {
        if is_stopped() {
            return Ok(last_dest);
        }
        // If a previous authenticated attempt already made real download progress,
        // never drop cookies to run an unauthenticated fallback (which triggers bot check).
        if !prof.use_cookies && effective_cookie.is_some() && tracker.completed_bytes > 0 {
            break;
        }
        tracker.reset();

        let stage_msg = if attempt == 0 {
            if zh {
                "正在解析网页与视频地址…".to_string()
            } else {
                "Extracting video info & stream URLs...".to_string()
            }
        } else {
            let reason = match classify_media_error(&last_stderr, target_url) {
                MediaErrorKind::BotCheck => {
                    if zh { "触发风控校验" } else { "bot check" }
                }
                MediaErrorKind::ReloadRequired => {
                    if zh { "需刷新验证" } else { "reload required" }
                }
                MediaErrorKind::LoginRequired => {
                    if zh { "需要登录态" } else { "login required" }
                }
                MediaErrorKind::DrmProtected => {
                    if zh { "DRM 受限" } else { "DRM" }
                }
                MediaErrorKind::Other => {
                    if zh { "提取失败" } else { "extract failed" }
                }
            };
            if zh {
                format!("{reason}，切换备用策略 ({}/{total_attempts})…", attempt + 1)
            } else {
                format!("{reason}, retrying fallback ({}/{total_attempts})...", attempt + 1)
            }
        };
        on_event(MediaEvent::Stage {
            is_merging: false,
            detail: stage_msg,
        });

        let ck = if prof.use_cookies {
            effective_cookie
        } else {
            None
        };
        let strip_hdrs = effective_cookie.is_some();
        let mut cmd = configure_base_ytdlp_cmd(
            tools,
            params.save_dir,
            params.proxy_url,
            params.headers,
            ck,
            prof.extractor_args,
            prof.force_ipv4,
            strip_hdrs,
        )?;

        cmd.arg("-P")
            .arg(format!("temp:{}", params.save_dir.display()))
            .arg("-f")
            .arg(&selector)
            .arg("--no-simulate")
            .arg("--newline")
            .arg("--progress")
            .arg("--progress-template")
            .arg("download:BOLTDL_PROG:%(progress)j")
            .arg("--progress-template")
            .arg("postprocess:BOLTDL_POST:%(progress)j")
            .arg("--print")
            .arg("after_move:BOLTDL_FINAL:%(filepath)j")
            .arg("--ppa")
            .arg("ffmpeg:-stats")
            .arg("--retries")
            .arg("10")
            .arg("--fragment-retries")
            .arg("10")
            .arg("--retry-sleep")
            .arg("exp=1:15")
            .arg("--concurrent-fragments")
            .arg(params.concurrent_fragments.clamp(1, 16).to_string())
            .arg("-o")
            .arg(&output_template);

        if !is_audio_only {
            cmd.arg("--merge-output-format").arg("mp4");
        }
        if params.speed_limit_bps > 0 {
            cmd.arg("--limit-rate")
                .arg(params.speed_limit_bps.to_string());
        }

        // Reuse cached probe `.info.json` on the first attempt to avoid double extraction.
        let use_info_json = attempt == 0
            && params
                .info_json_path
                .is_some_and(|p| p.is_file());
        if use_info_json {
            cmd.arg("--load-info-json")
                .arg(params.info_json_path.unwrap());
        } else {
            cmd.arg("--").arg(target_url);
        }

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            CoreError::Protocol(format!("Failed to launch yt-dlp: {e}"))
        })?;

        let (pipe_tx, mut pipe_rx) = tokio::sync::mpsc::channel::<PipeLine>(256);
        let out_handle = child
            .stdout
            .take()
            .map(|s| spawn_pipe_reader(s, false, pipe_tx.clone()));
        let err_handle = child
            .stderr
            .take()
            .map(|s| spawn_pipe_reader(s, true, pipe_tx.clone()));
        drop(pipe_tx);

        let mut stderr_buf = String::new();
        let mut attempt_downloaded: u64 = 0;
        // Register once before checking the flag. A stop between output lines or
        // between EOF and child.wait() must not be lost.
        let stopped = async {
            let notified = stop_notify.notified();
            if !is_stopped() {
                notified.await;
            }
        };
        tokio::pin!(stopped);

        loop {
            tokio::select! {
                _ = &mut stopped => {
                    kill_child_tree(&mut child).await;
                    if let Some(h) = out_handle { h.abort(); }
                    if let Some(h) = err_handle { h.abort(); }
                    return Ok(last_dest);
                }
                maybe_line = pipe_rx.recv() => {
                    let Some(item) = maybe_line else {
                        break;
                    };
                    match item {
                        PipeLine::Stdout(line) => {
                            if let Some(final_path) = parse_ytdlp_final_path(&line) {
                                last_dest = Some(final_path.clone());
                                on_event(MediaEvent::Destination(final_path));
                            } else if let Some(p) = parse_ytdlp_progress_template(&line)
                                .or_else(|| parse_ytdlp_progress_line(&line))
                            {
                                if let Some(dl) = p.downloaded_bytes {
                                    attempt_downloaded = attempt_downloaded.max(dl);
                                }
                                on_event(tracker.map_progress(p, params.lang));
                            } else if let Some((status, pp)) = parse_ytdlp_postprocess_template(&line) {
                                if status.eq_ignore_ascii_case("started") {
                                    let detail = if zh {
                                        format!("正在合并/处理 ({pp})…")
                                    } else {
                                        format!("Merging / processing ({pp})...")
                                    };
                                    on_event(MediaEvent::Stage {
                                        is_merging: true,
                                        detail,
                                    });
                                }
                            } else if line.contains("[Merger]") || line.contains("Merging formats into") {
                                on_event(MediaEvent::Stage {
                                    is_merging: true,
                                    detail: if zh {
                                        "正在合并音视频轨道…".to_string()
                                    } else {
                                        "Merging video & audio...".to_string()
                                    },
                                });
                                if let Some(d) = parse_ytdlp_destination(&line) {
                                    last_dest = Some(d.clone());
                                    on_event(MediaEvent::Destination(d));
                                }
                            } else if let Some(d) = parse_ytdlp_destination(&line) {
                                last_dest = Some(d.clone());
                                on_event(MediaEvent::Destination(d));
                            } else if let Some((stage_msg, count)) = parse_ytdlp_stage_line(&line, params.lang) {
                                if let Some(n) = count {
                                    tracker.set_expected_streams(n);
                                }
                                on_event(MediaEvent::Stage {
                                    is_merging: false,
                                    detail: stage_msg,
                                });
                            }
                        }
                        PipeLine::Stderr(line) => {
                            if let Some(p) = parse_ffmpeg_progress_line(&line) {
                                on_event(tracker.map_progress(p, params.lang));
                            } else if stderr_buf.len() < 16 * 1024 {
                                stderr_buf.push_str(&line);
                                stderr_buf.push('\n');
                            }
                        }
                    }
                }
            }
        }

        if let Some(h) = out_handle {
            let _ = h.await;
        }
        if let Some(h) = err_handle {
            let _ = h.await;
        }

        let status = tokio::select! {
            st = child.wait() => st?,
            _ = &mut stopped => {
                kill_child_tree(&mut child).await;
                return Ok(last_dest);
            }
        };

        if status.success() {
            if let Some(info_path) = params.info_json_path {
                let _ = fs::remove_file(info_path);
            }
            return Ok(last_dest);
        }

        if is_stopped() {
            return Ok(last_dest);
        }

        let kind = classify_media_error(&stderr_buf, params.url);
        if prof.use_cookies && !stderr_buf.trim().is_empty() {
            authed_stderr = Some(stderr_buf.clone());
        }
        if !prof.use_cookies
            && matches!(kind, MediaErrorKind::BotCheck | MediaErrorKind::LoginRequired)
        {
            if let Some(prev) = authed_stderr.as_ref() {
                last_stderr = prev.clone();
            } else {
                last_stderr = stderr_buf;
            }
        } else {
            last_stderr = stderr_buf;
        }
        if attempt_downloaded > 0 {
            tracker.completed_bytes = tracker.completed_bytes.max(attempt_downloaded);
        }
        if matches!(kind, MediaErrorKind::DrmProtected) {
            break;
        }
    }

    if let Some(info_path) = params.info_json_path {
        let _ = fs::remove_file(info_path);
    }
    Err(CoreError::Protocol(format_friendly_media_error(
        &last_stderr,
        params.url,
        params.lang,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temp_cookie_guard_creates_and_deletes_on_drop() {
        let cookies = vec![EphemeralCookie {
            domain: ".example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: true,
            http_only: true,
            expiration_date: Some(1893456000),
            name: "SESSIONID".to_string(),
            value: "secret_token_123".to_string(),
        }];
        let path = {
            let guard = TempCookieGuard::create(&cookies).expect("create guard");
            let p = guard.path().to_path_buf();
            assert!(p.exists());
            let body = fs::read_to_string(&p).unwrap();
            assert!(body.contains("#HttpOnly_.example.com\tTRUE\t/\tTRUE\t1893456000\tSESSIONID\tsecret_token_123"));
            p
        };
        assert!(!path.exists(), "ephemeral cookie file must be deleted on drop");
    }

    #[test]
    fn test_parse_ytdlp_progress_and_destination() {
        let line = "[download]  42.3% of ~ 125.40MiB at   12.50MiB/s ETA 00:08";
        let p = parse_ytdlp_progress_line(line).expect("should parse progress");
        assert!((p.percent.unwrap() - 42.3).abs() < 0.01);
        assert!(p.total_bytes.unwrap() > 125 * 1024 * 1024);
        assert!(p.speed_bps.unwrap() > 12 * 1024 * 1024);

        let unknown_line = "[download]   12.50MiB at    2.50MiB/s (00:05)";
        let pu = parse_ytdlp_progress_line(unknown_line).expect("should parse unknown-total line");
        assert!(pu.percent.is_none());
        assert!(pu.downloaded_bytes.unwrap() > 12 * 1024 * 1024);
        assert!(pu.speed_bps.unwrap() > 2 * 1024 * 1024);

        let tpl = r#"BOLTDL_PROG:{"status":"downloading","downloaded_bytes":1048576,"total_bytes_estimate":4194304,"speed":524288.0,"eta":6,"_percent":25.0,"filename":"clip.f137.mp4"}"#;
        let pt = parse_ytdlp_progress_template(tpl).expect("should parse template JSON");
        assert_eq!(pt.downloaded_bytes, Some(1_048_576));
        assert_eq!(pt.total_bytes, Some(4_194_304));
        assert_eq!(pt.speed_bps, Some(524_288));
        assert_eq!(pt.eta_secs, Some(6));
        assert!((pt.percent.unwrap() - 25.0).abs() < 0.01);

        let ff = "frame=  240 fps= 60 q=-1.0 size=    4096KiB time=00:00:08.00 bitrate=4194.3kbits/s speed=2.00x";
        let pf = parse_ffmpeg_progress_line(ff).expect("should parse ffmpeg stderr line");
        assert_eq!(pf.downloaded_bytes, Some(4096 * 1024));
        assert!(pf.speed_bps.unwrap() > 900_000);

        let merge = r#"[Merger] Merging formats into "/tmp/Cool Video.mp4""#;
        assert_eq!(
            parse_ytdlp_destination(merge),
            Some(PathBuf::from("/tmp/Cool Video.mp4"))
        );

        let dest = "[download] Destination: /tmp/demo.f137.mp4";
        assert_eq!(
            parse_ytdlp_destination(dest),
            Some(PathBuf::from("/tmp/demo.f137.mp4"))
        );
    }

    #[test]
    fn test_build_format_selector_and_probe_estimation() {
        assert_eq!(build_format_selector("best"), "bestvideo+bestaudio/best");
        assert_eq!(build_format_selector("audio"), "bestaudio/best");
        assert_eq!(
            build_format_selector("1080p"),
            "bestvideo[height<=1080]+bestaudio/best[height<=1080]/best"
        );
        assert_eq!(build_format_selector("137+140"), "137+140");

        let sample = r#"{
            "title": "Sample Clip",
            "uploader": "Creator",
            "duration": 100,
            "webpage_url": "https://video.example.com/watch?v=abc",
            "formats": [
                {"vcodec": "avc1", "acodec": "none", "height": 1080, "ext": "mp4", "tbr": 4000, "fps": 60},
                {"vcodec": "none", "acodec": "mp4a", "ext": "m4a", "filesize": 2000000}
            ]
        }"#;
        let probe = parse_probe_json(sample, "https://video.example.com/watch?v=abc").unwrap();
        assert_eq!(probe.title, "Sample Clip");
        assert!(probe.presets.iter().any(|p| p.id == "1080p" && p.estimated_bytes.unwrap() > 50_000_000));
        assert!(probe.presets.iter().any(|p| p.id == "audio" && p.estimated_bytes == Some(2_000_000)));
    }

    #[test]
    fn test_classify_media_errors() {
        assert_eq!(
            classify_media_error(
                "ERROR: Sign in to confirm you’re not a bot",
                "https://video.example.com/watch?v=abc"
            ),
            MediaErrorKind::BotCheck
        );
        assert_eq!(
            classify_media_error(
                "ERROR: [generic] The page needs to be reloaded",
                "https://video.example.com/abc"
            ),
            MediaErrorKind::ReloadRequired
        );
        assert_eq!(
            classify_media_error("ERROR: This video is DRM protected", "https://example.com/v"),
            MediaErrorKind::DrmProtected
        );
    }

    #[tokio::test]
    async fn test_pipe_reader_handles_non_utf8_gbk_without_stopping() {
        use tokio::io::AsyncWriteExt;
        let (mut writer, reader) = tokio::io::duplex(4096);
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let handle = spawn_pipe_reader(reader, false, tx);

        // First line contains raw GBK bytes (invalid UTF-8), followed by valid ASCII JSON progress & final path.
        let mut payload = Vec::new();
        payload.extend_from_slice(b"[download] Destination: C:\\Downloads\\\xd3\xc3AI\xc2\xf4\xcd\xe0\xd7\xd3.mp4\r\n");
        payload.extend_from_slice(
            b"BOLTDL_PROG:{\"status\":\"downloading\",\"downloaded_bytes\":1024,\"total_bytes\":2048,\"_percent\":50.0}\n",
        );
        payload.extend_from_slice(
            b"BOLTDL_FINAL:\"C:\\\\Downloads\\\\\\u7528AI\\u5356\\u889c\\u5b50.mp4\"\n",
        );
        writer.write_all(&payload).await.unwrap();
        drop(writer);

        let mut lines = Vec::new();
        while let Some(item) = rx.recv().await {
            if let PipeLine::Stdout(s) = item {
                lines.push(s);
            }
        }
        handle.await.unwrap();

        assert_eq!(lines.len(), 3, "non-UTF-8 line must not abort pipe reading");
        assert!(
            parse_ytdlp_destination(&lines[0]).is_none(),
            "lossy destination with U+FFFD should be ignored"
        );
        let prog = parse_ytdlp_progress_template(&lines[1]).expect("progress line after GBK must parse");
        assert_eq!(prog.downloaded_bytes, Some(1024));
        let final_p = parse_ytdlp_final_path(&lines[2]).expect("BOLTDL_FINAL JSON path must parse");
        assert_eq!(final_p, PathBuf::from(r"C:\Downloads\用AI卖袜子.mp4"));
    }

    #[test]
    fn test_synthesize_cookies_from_headers() {
        let headers = vec![
            ("Referer".to_string(), "https://www.example.com/watch/abc".to_string()),
            (
                "Cookie".to_string(),
                "SID=abc123; __Secure-1PSID=sec456; TOKEN=foo/bar".to_string(),
            ),
        ];
        let cookies = synthesize_cookies_from_headers("https://www.example.com/watch/abc", &headers);
        assert_eq!(cookies.len(), 3);
        assert_eq!(cookies[0].domain, ".example.com");
        assert_eq!(cookies[0].name, "SID");
        assert!(!cookies[0].secure);
        assert_eq!(cookies[1].name, "__Secure-1PSID");
        assert!(cookies[1].secure);
        assert_eq!(cookies[2].value, "foo/bar");
    }

    #[test]
    fn test_stream_tracker_no_panic_when_second_stream_starts_after_100_percent() {
        // Regression test: previously, when stream 1 finished at 100% (with expected_streams == 1)
        // and stream 2 started, `base.clamp(100.0, 98.0)` panicked with min > max and aborted the app.
        let mut tracker = StreamTracker::default();
        let ev1 = tracker.map_progress(
            YtdlpProgress {
                percent: Some(100.0),
                downloaded_bytes: Some(10_000),
                total_bytes: Some(10_000),
                speed_bps: Some(1000),
                eta_secs: Some(0),
                filename: Some("video.f721.mp4".to_string()),
                finished: true,
            },
            Language::ZhCn,
        );
        assert!(matches!(ev1, MediaEvent::Progress { percent: Some(p), .. } if (p - 100.0).abs() < 0.01));

        // Now audio stream arrives, pushing seen_files.len() to 2: must NOT panic!
        let ev2 = tracker.map_progress(
            YtdlpProgress {
                percent: Some(10.0),
                downloaded_bytes: Some(500),
                total_bytes: Some(5_000),
                speed_bps: Some(500),
                eta_secs: Some(9),
                filename: Some("video.f251.webm".to_string()),
                finished: false,
            },
            Language::ZhCn,
        );
        assert!(matches!(ev2, MediaEvent::Progress { percent: Some(p), .. } if p <= 98.0));

        // Also verify `Downloading 1 format(s): 721+251` reports 2 streams upfront.
        let (_, count) = parse_ytdlp_stage_line(
            "[info] lMLRlOpnaQ0: Downloading 1 format(s): 721+251",
            Language::ZhCn,
        )
        .expect("should parse stage line");
        assert_eq!(count, Some(2));
    }

    #[test]
    fn test_normalize_media_url_trims_whitespace() {
        assert_eq!(
            normalize_media_url("  https://www.example.com/video/12345  "),
            "https://www.example.com/video/12345"
        );
    }
}
