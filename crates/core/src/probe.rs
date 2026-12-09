use crate::model::{CoreError, CoreResult, DownloadRequest, MediaMode};
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use std::path::{Path, PathBuf};
use url::Url;

#[derive(Debug, Clone)]
pub struct ProbeResult {
    pub final_url: String,
    pub filename: String,
    pub total_size: Option<u64>,
    pub supports_range: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// Result of zero-extra-RTT stream opening: probes metadata AND returns the live byte-0 response!
pub struct InitialStream {
    pub probe: ProbeResult,
    /// Open HTTP response positioned at byte 0 (`None` when the remote file is 0 bytes).
    pub response: Option<Response>,
}

pub fn apply_custom_headers(
    mut req: RequestBuilder,
    headers: &[(String, String)],
) -> RequestBuilder {
    for (k, v) in headers {
        if !is_safe_custom_header(k) {
            continue;
        }
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.trim().as_bytes()),
            HeaderValue::from_str(v.trim()),
        ) {
            req = req.header(name, val);
        }
    }
    req
}

/// Excludes framing / compression / range headers that would conflict with raw binary Range slicing.
pub fn is_safe_custom_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    !lower.is_empty()
        && !lower.starts_with(':')
        && !matches!(
            lower.as_str(),
            "host"
                | "range"
                | "if-range"
                | "accept-encoding"
                | "content-length"
                | "transfer-encoding"
                | "connection"
                | "keep-alive"
                | "te"
                | "upgrade"
        )
}

/// Opens an initial download stream starting at byte 0 (`Range: bytes=0-`) in a single RTT.
/// - `206 Partial Content` -> `supports_range = true`, live stream ready for Worker 0!
/// - `200 OK` -> `supports_range = false`, live stream ready for single-stream without re-requesting!
/// - `416` with `*/0` -> valid 0-byte empty file!
/// - `416` / `400` / `501` -> seamless fallback to plain `GET` without `Range`.
pub async fn open_initial_stream(
    client_h1: &Client,
    client_auto: &Client,
    raw_url: &str,
    headers: &[(String, String)],
) -> CoreResult<InitialStream> {
    open_initial_stream_with_options(client_h1, client_auto, raw_url, headers, false).await
}

/// Opens an initial download stream starting at byte 0 (`Range: bytes=0-`) in a single RTT.
/// Rejects unexpected `text/html` / `application/xhtml+xml` responses unless `allow_html` is true
/// or the requested URL / filename explicitly targets an HTML document.
pub async fn open_initial_stream_with_options(
    client_h1: &Client,
    client_auto: &Client,
    raw_url: &str,
    headers: &[(String, String)],
    allow_html: bool,
) -> CoreResult<InitialStream> {
    let parsed = validate_http_url(raw_url)?;

    let req = apply_custom_headers(client_h1.get(parsed.as_str()), headers)
        .header(RANGE, "bytes=0-");
    let resp = req.send().await?;
    let status = resp.status();

    if status == StatusCode::PARTIAL_CONTENT {
        let final_url = resp.url().to_string();
        let hdrs = resp.headers();
        let filename = extract_filename(hdrs, resp.url());
        if !allow_html {
            check_unexpected_html(hdrs, &parsed, resp.url(), &filename)?;
        }
        let etag = header_str(hdrs, ETAG);
        let last_modified = header_str(hdrs, LAST_MODIFIED);
        let total_size = hdrs
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| resp.content_length());

        return Ok(InitialStream {
            probe: ProbeResult {
                final_url,
                filename,
                total_size,
                supports_range: total_size.is_some(),
                etag,
                last_modified,
            },
            response: Some(resp),
        });
    }

    if status == StatusCode::OK {
        let final_url = resp.url().to_string();
        let hdrs = resp.headers();
        let filename = extract_filename(hdrs, resp.url());
        if !allow_html {
            check_unexpected_html(hdrs, &parsed, resp.url(), &filename)?;
        }
        let etag = header_str(hdrs, ETAG);
        let last_modified = header_str(hdrs, LAST_MODIFIED);
        let total_size = resp.content_length();
        return Ok(InitialStream {
            probe: ProbeResult {
                final_url,
                filename,
                total_size,
                supports_range: false,
                etag,
                last_modified,
            },
            response: Some(resp),
        });
    }

    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        let hdrs = resp.headers();
        let cr_total = hdrs
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total);
        if cr_total == Some(0) {
            let final_url = resp.url().to_string();
            let filename = extract_filename(hdrs, resp.url());
            let etag = header_str(hdrs, ETAG);
            let last_modified = header_str(hdrs, LAST_MODIFIED);
            return Ok(InitialStream {
                probe: ProbeResult {
                    final_url,
                    filename,
                    total_size: Some(0),
                    supports_range: false,
                    etag,
                    last_modified,
                },
                response: None,
            });
        }
    }

    if matches!(
        status,
        StatusCode::RANGE_NOT_SATISFIABLE
            | StatusCode::BAD_REQUEST
            | StatusCode::NOT_IMPLEMENTED
    ) {
        drop(resp);
        let plain_resp = apply_custom_headers(client_auto.get(parsed.as_str()), headers)
            .send()
            .await?;
        let plain_status = plain_resp.status();
        if !plain_status.is_success() {
            return Err(status_error(&plain_resp));
        }
        let final_url = plain_resp.url().to_string();
        let hdrs = plain_resp.headers();
        let filename = extract_filename(hdrs, plain_resp.url());
        if !allow_html {
            check_unexpected_html(hdrs, &parsed, plain_resp.url(), &filename)?;
        }
        let etag = header_str(hdrs, ETAG);
        let last_modified = header_str(hdrs, LAST_MODIFIED);
        let total_size = plain_resp.content_length();
        return Ok(InitialStream {
            probe: ProbeResult {
                final_url,
                filename,
                total_size,
                supports_range: false,
                etag,
                last_modified,
            },
            response: Some(plain_resp),
        });
    }

    Err(status_error(&resp))
}

/// Returns `true` when `host` belongs to HuggingFace or its LFS / XetHub CDN endpoints.
pub fn is_huggingface_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "huggingface.co"
        || h.ends_with(".huggingface.co")
        || h == "hf.co"
        || h.ends_with(".hf.co")
        || h.contains("xethub")
        || h.contains("cdn-lfs")
}

/// Returns `true` only for first-party HuggingFace hosts where sending `Authorization: Bearer`
/// is appropriate (third-party signed CDN redirects must not receive the HF token).
pub fn is_huggingface_auth_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == "huggingface.co" || h == "hf.co"
}

/// Returns `true` when the URL points directly to an HLS (`.m3u8`) or DASH (`.mpd`) playlist.
pub fn is_media_stream_url(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    path.ends_with(".m3u8") || path.ends_with(".mpd")
}

/// Decides whether an HTTP(S) URL should be routed to the optional media (`yt-dlp`) engine.
/// Uses purely generic protocol rules (explicit `ForceMedia` or `.m3u8`/`.mpd` playlists)
/// without hardcoding any specific video platform domains.
pub fn should_use_media_engine(url: &Url, mode: MediaMode) -> bool {
    match mode {
        MediaMode::ForceHttp => false,
        MediaMode::ForceMedia => true,
        MediaMode::Auto => is_media_stream_url(url),
    }
}

/// Returns `true` when an HTTP response is an HTML webpage while the user expected a non-HTML file.
pub fn is_unexpected_html_response(
    content_type: Option<&str>,
    original_url: &Url,
    final_url: &Url,
    filename: &str,
) -> bool {
    let Some(raw_ct) = content_type else {
        return false;
    };
    let mime = raw_ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if mime != "text/html" && mime != "application/xhtml+xml" {
        return false;
    }
    let looks_like_html_target = |s: &str| {
        let lower = s.to_ascii_lowercase();
        lower.ends_with(".html") || lower.ends_with(".htm") || lower.ends_with(".xhtml")
    };
    if looks_like_html_target(original_url.path())
        || looks_like_html_target(final_url.path())
        || looks_like_html_target(filename)
    {
        return false;
    }
    true
}

fn check_unexpected_html(
    headers: &HeaderMap,
    original_url: &Url,
    final_url: &Url,
    filename: &str,
) -> CoreResult<()> {
    let ct = header_str(headers, CONTENT_TYPE);
    if is_unexpected_html_response(ct.as_deref(), original_url, final_url, filename) {
        return Err(CoreError::HtmlResponse {
            url: final_url.to_string(),
            content_type: ct.unwrap_or_else(|| "text/html".to_string()),
        });
    }
    Ok(())
}

pub fn status_error(resp: &Response) -> CoreError {
    let retry_after_secs = resp
        .headers()
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.min(60));
    CoreError::HttpStatus {
        status: resp.status().as_u16(),
        url: resp.url().to_string(),
        retry_after_secs,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedInput {
    Http(Url),
    Magnet {
        uri: String,
        display_name: Option<String>,
        info_hash: String,
    },
    TorrentFile {
        path: PathBuf,
        display_name: String,
    },
}

/// Decodes proprietary wrapper links (`thunder://`, `qqdl://`, `flashget://`) into their
/// underlying URL (e.g. `http://`, `https://`, `magnet:?...`).
/// Returns `Ok(None)` if `raw` does not use a known wrapper scheme.
pub fn decode_special_link(raw: &str) -> Result<Option<String>, String> {
    let mut current = raw.trim().to_string();
    let mut decoded_any = false;

    for _ in 0..3 {
        let lower = current.to_ascii_lowercase();
        if lower.starts_with("thunder://") {
            let payload = &current["thunder://".len()..];
            let bytes = base64_decode_lenient(payload)
                .ok_or_else(|| "Invalid Base64 in thunder:// link".to_string())?;
            let text = bytes_to_url_string(&bytes);
            let stripped = text
                .trim()
                .strip_prefix("AA")
                .and_then(|s| s.strip_suffix("ZZ"))
                .unwrap_or_else(|| text.trim());
            if stripped.is_empty() {
                return Err("Empty payload in thunder:// link".to_string());
            }
            current = stripped.to_string();
            decoded_any = true;
        } else if lower.starts_with("qqdl://") {
            let payload = &current["qqdl://".len()..];
            let bytes = base64_decode_lenient(payload)
                .ok_or_else(|| "Invalid Base64 in qqdl:// link".to_string())?;
            let text = bytes_to_url_string(&bytes);
            let stripped = text.trim();
            if stripped.is_empty() {
                return Err("Empty payload in qqdl:// link".to_string());
            }
            current = stripped.to_string();
            decoded_any = true;
        } else if lower.starts_with("flashget://") {
            let rest = &current["flashget://".len()..];
            let payload = rest.split('&').next().unwrap_or(rest);
            let bytes = base64_decode_lenient(payload)
                .ok_or_else(|| "Invalid Base64 in flashget:// link".to_string())?;
            let text = bytes_to_url_string(&bytes);
            let stripped = text
                .trim()
                .strip_prefix("[FLASHGET]")
                .and_then(|s| s.strip_suffix("[FLASHGET]"))
                .unwrap_or_else(|| text.trim());
            if stripped.is_empty() {
                return Err("Empty payload in flashget:// link".to_string());
            }
            current = stripped.to_string();
            decoded_any = true;
        } else {
            break;
        }
    }

    if decoded_any {
        Ok(Some(current))
    } else {
        Ok(None)
    }
}

/// Resolves any user download input (`http(s)://`, `magnet:?`, `thunder://`, `qqdl://`,
/// `flashget://`, `file://.../*.torrent`, or a local `.torrent` path) into a normalized target.
pub fn resolve_download_input(raw: &str) -> CoreResult<ResolvedInput> {
    let trimmed = strip_matching_quotes(raw.trim());
    if trimmed.is_empty() {
        return Err(CoreError::InvalidUrl("Empty download input".to_string()));
    }

    let (effective, from_special) = match decode_special_link(trimmed) {
        Ok(Some(decoded)) => (decoded, true),
        Ok(None) => (trimmed.to_string(), false),
        Err(e) => return Err(CoreError::InvalidUrl(e)),
    };

    let eff_trim = strip_matching_quotes(effective.trim());
    let lower = eff_trim.to_ascii_lowercase();

    if lower.starts_with("http://") || lower.starts_with("https://") {
        let parsed = validate_http_url(eff_trim)?;
        return Ok(ResolvedInput::Http(parsed));
    }

    if lower.starts_with("magnet:") {
        let magnet = librqbit::Magnet::parse(eff_trim)
            .map_err(|e| CoreError::InvalidUrl(format!("Invalid magnet link: {e}")))?;
        let id20 = magnet.as_id20().ok_or_else(|| {
            CoreError::InvalidUrl(
                "Magnet link is missing a valid BitTorrent v1 info-hash (xt=urn:btih:...)".to_string(),
            )
        })?;
        let info_hash = id20.as_string();
        let display_name = magnet
            .name
            .as_deref()
            .map(|n| percent_decode(&n.replace('+', " ")))
            .map(|n| sanitize_filename(&n))
            .filter(|n| !n.is_empty() && n != "download.bin");
        return Ok(ResolvedInput::Magnet {
            uri: eff_trim.to_string(),
            display_name,
            info_hash,
        });
    }

    if lower.starts_with("file://") {
        if let Ok(file_url) = Url::parse(eff_trim) {
            if let Ok(path) = file_url.to_file_path() {
                if is_local_torrent_file(&path) {
                    let display_name = torrent_display_name_from_path(&path);
                    return Ok(ResolvedInput::TorrentFile { path, display_name });
                }
            }
        }
    }

    let as_path = Path::new(eff_trim);
    if is_local_torrent_file(as_path) {
        let display_name = torrent_display_name_from_path(as_path);
        return Ok(ResolvedInput::TorrentFile {
            path: as_path.to_path_buf(),
            display_name,
        });
    }

    if let Some((scheme, _)) = eff_trim.split_once("://") {
        if from_special {
            return Err(CoreError::InvalidUrl(format!(
                "Decoded link uses unsupported protocol '{scheme}://' (supported: http/https/magnet)"
            )));
        }
        return Err(CoreError::InvalidUrl(format!(
            "Unsupported protocol '{scheme}://' (supported: http://, https://, magnet:?, thunder://, .torrent)"
        )));
    }

    Err(CoreError::InvalidUrl(
        "Only http://, https://, magnet:?, thunder://, qqdl://, flashget:// links or .torrent files are supported".to_string(),
    ))
}

pub fn is_local_torrent_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
        && path.is_file()
}

fn torrent_display_name_from_path(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_filename)
        .filter(|s| !s.is_empty() && s != "download.bin")
        .unwrap_or_else(|| "torrent".to_string())
}

fn strip_matching_quotes(s: &str) -> &str {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

fn bytes_to_url_string(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            // Preserve legacy non-UTF-8 (e.g. GBK) bytes in thunder:// URLs as percent-encoding.
            let mut out = String::with_capacity(bytes.len() * 2);
            for &b in bytes {
                if b.is_ascii() {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            out
        }
    }
}

fn base64_decode_lenient(input: &str) -> Option<Vec<u8>> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' => vals.push(b - b'A'),
            b'a'..=b'z' => vals.push(b - b'a' + 26),
            b'0'..=b'9' => vals.push(b - b'0' + 52),
            b'+' | b'-' => vals.push(62),
            b'/' | b'_' => vals.push(63),
            b'=' | b' ' | b'\t' | b'\r' | b'\n' => {}
            _ => return None,
        }
    }
    if vals.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(vals.len() * 3 / 4);
    let mut chunks = vals.chunks_exact(4);
    for c in &mut chunks {
        out.push((c[0] << 2) | (c[1] >> 4));
        out.push((c[1] << 4) | (c[2] >> 2));
        out.push((c[2] << 6) | c[3]);
    }
    let rem = chunks.remainder();
    match rem.len() {
        2 => {
            out.push((rem[0] << 2) | (rem[1] >> 4));
        }
        3 => {
            out.push((rem[0] << 2) | (rem[1] >> 4));
            out.push((rem[1] << 4) | (rem[2] >> 2));
        }
        _ => {}
    }
    Some(out)
}

pub fn validate_http_url(raw_url: &str) -> CoreResult<Url> {
    let parsed = Url::parse(raw_url.trim()).map_err(|e| CoreError::InvalidUrl(format!("{e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::InvalidUrl(
            "Only http:// and https:// URLs are supported".to_string(),
        ));
    }
    Ok(parsed)
}

fn header_str(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Lightweight metadata-only probe (kept for callers/tests that do not consume the body stream).
pub async fn probe_url(client: &Client, raw_url: &str) -> CoreResult<ProbeResult> {
    probe_url_with_headers(client, raw_url, &[]).await
}

pub async fn probe_url_with_headers(
    client: &Client,
    raw_url: &str,
    headers: &[(String, String)],
) -> CoreResult<ProbeResult> {
    let parsed = validate_http_url(raw_url)?;

    let head_attempt = apply_custom_headers(client.head(parsed.as_str()), headers)
        .send()
        .await;
    if let Ok(resp) = head_attempt {
        if resp.status().is_success() {
            let final_url = resp.url().to_string();
            let hdrs = resp.headers();
            let total_size = hdrs
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            let accepts_bytes = hdrs
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("bytes"))
                .unwrap_or(false);
            let etag = header_str(hdrs, ETAG);
            let last_modified = header_str(hdrs, LAST_MODIFIED);
            let filename = extract_filename(hdrs, resp.url());

            if total_size.is_some() && accepts_bytes {
                return Ok(ProbeResult {
                    final_url,
                    filename,
                    total_size,
                    supports_range: true,
                    etag,
                    last_modified,
                });
            }

            if let Ok(ranged) = probe_via_range_get(client, &final_url, headers).await {
                return Ok(ranged);
            }

            return Ok(ProbeResult {
                final_url,
                filename,
                total_size,
                supports_range: accepts_bytes && total_size.is_some(),
                etag,
                last_modified,
            });
        }
    }

    probe_via_range_get(client, parsed.as_str(), headers).await
}

async fn probe_via_range_get(
    client: &Client,
    url_str: &str,
    headers: &[(String, String)],
) -> CoreResult<ProbeResult> {
    let resp = apply_custom_headers(client.get(url_str), headers)
        .header(RANGE, "bytes=0-0")
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        return Err(status_error(&resp));
    }

    let final_url = resp.url().to_string();
    let hdrs = resp.headers();
    let filename = extract_filename(hdrs, resp.url());
    let etag = header_str(hdrs, ETAG);
    let last_modified = header_str(hdrs, LAST_MODIFIED);

    if status == StatusCode::PARTIAL_CONTENT {
        let total_size = hdrs
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| {
                hdrs.get(CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.trim().parse::<u64>().ok())
            });
        return Ok(ProbeResult {
            final_url,
            filename,
            total_size,
            supports_range: total_size.is_some(),
            etag,
            last_modified,
        });
    }

    let total_size = hdrs
        .get(CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    Ok(ProbeResult {
        final_url,
        filename,
        total_size,
        supports_range: false,
        etag,
        last_modified,
    })
}

/// Parses `bytes 0-0/12345` or `bytes */12345` -> `Some(12345)`.
pub fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total_part) = header_val.rsplit_once('/')?;
    let trimmed = total_part.trim();
    if trimmed == "*" {
        None
    } else {
        trimmed.parse::<u64>().ok()
    }
}

fn infer_media_extension(headers: &HeaderMap, url: &Url) -> Option<&'static str> {
    if let Some(raw_ct) = headers.get(CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        let mime = raw_ct
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let ext = match mime.as_str() {
            "video/mp4" | "video/m4v" => Some("mp4"),
            "video/webm" => Some("webm"),
            "video/quicktime" => Some("mov"),
            "video/x-matroska" => Some("mkv"),
            "video/x-flv" => Some("flv"),
            "audio/mpeg" => Some("mp3"),
            "audio/mp4" | "audio/x-m4a" => Some("m4a"),
            "audio/aac" => Some("aac"),
            "audio/ogg" => Some("ogg"),
            "audio/webm" => Some("webm"),
            "audio/wav" | "audio/x-wav" => Some("wav"),
            "audio/flac" => Some("flac"),
            _ => None,
        };
        if ext.is_some() {
            return ext;
        }
    }

    for (k, v) in url.query_pairs() {
        if k.eq_ignore_ascii_case("mime_type") {
            let norm = v.trim().to_ascii_lowercase().replace('/', "_");
            let ext = match norm.as_str() {
                "video_mp4" | "video_h264" | "video_h265" => Some("mp4"),
                "video_webm" => Some("webm"),
                "video_quicktime" => Some("mov"),
                "video_x-flv" | "video_flv" => Some("flv"),
                "audio_mp4" | "audio_m4a" => Some("m4a"),
                "audio_mpeg" | "audio_mp3" => Some("mp3"),
                "audio_webm" => Some("webm"),
                "audio_ogg" => Some("ogg"),
                _ => None,
            };
            if ext.is_some() {
                return ext;
            }
        }
    }

    None
}

fn has_file_extension(name: &str) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !ext.is_empty() && ext.len() <= 6 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn extract_filename(headers: &HeaderMap, final_url: &Url) -> String {
    let inferred_ext = infer_media_extension(headers, final_url);

    if let Some(cd) = headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        if let Some(name) = parse_content_disposition_filename(cd) {
            let clean = sanitize_filename(&name);
            if !clean.is_empty() && clean != "download.bin" {
                if !has_file_extension(&clean) {
                    if let Some(ext) = inferred_ext {
                        return format!("{clean}.{ext}");
                    }
                }
                return clean;
            }
        }
    }

    if let Some(segments) = final_url.path_segments() {
        if let Some(last) = segments.rev().find(|s| !s.is_empty()) {
            let decoded = percent_decode(last);
            let clean = sanitize_filename(&decoded);
            if !clean.is_empty() && clean != "download.bin" {
                if !has_file_extension(&clean) {
                    if let Some(ext) = inferred_ext {
                        return format!("{clean}.{ext}");
                    }
                }
                return clean;
            }
        }
    }

    if let Some(ext) = inferred_ext {
        return format!("media.{ext}");
    }

    "download.bin".to_string()
}

pub fn parse_content_disposition_filename(cd: &str) -> Option<String> {
    // 1. Prefer RFC 5987 `filename*=UTF-8''...`
    for part in cd.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename*=") {
            let val = part[10..].trim().trim_matches('"');
            if let Some((_, encoded)) = val.split_once("''") {
                let decoded = percent_decode(encoded);
                if !decoded.is_empty() {
                    return Some(decoded);
                }
            }
        }
    }
    // 2. Fallback to `filename="..."`
    for part in cd.split(';').map(str::trim) {
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename=") {
            let val = part[9..].trim().trim_matches('"');
            let decoded = percent_decode(val);
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn sanitize_filename(name: &str) -> String {
    // Strip any directory components to prevent path traversal.
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let mut clean: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while clean.ends_with('.') || clean.ends_with(' ') {
        clean.pop();
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        "download.bin".to_string()
    } else {
        clean
    }
}

// ---------- Custom Header & Browser "Copy as cURL" Parser ----------

/// Parses multi-line `Key: Value` text into normalized HTTP headers.
pub fn parse_header_lines(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let mut s = line.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if let Some(rest) = s.strip_prefix("-H ").or_else(|| s.strip_prefix("--header ")) {
            s = rest.trim().trim_matches(|c| c == '\'' || c == '"');
        }
        if let Some((k, v)) = s.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if is_safe_custom_header(key) && !val.is_empty() {
                upsert_header(&mut out, key.to_string(), val.to_string());
            }
        }
    }
    out
}

pub fn upsert_header(headers: &mut Vec<(String, String)>, key: String, value: String) {
    if !is_safe_custom_header(&key) {
        return;
    }
    if let Some(existing) = headers
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(&key))
    {
        existing.1 = value;
    } else {
        headers.push((key, value));
    }
}

/// Parses a browser "Copy as cURL (bash / cmd)" snippet into a `DownloadRequest`
/// with URL, cookies, referer, authorization, user-agent, and custom headers intact!
pub fn parse_curl_command(raw: &str) -> Option<DownloadRequest> {
    let normalized = unfold_line_continuations(raw);
    let trimmed = normalized.trim();
    let rest = trimmed
        .strip_prefix("curl.exe")
        .or_else(|| trimmed.strip_prefix("curl"))?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }

    let tokens = shell_split(rest);
    let mut url: Option<String> = None;
    let mut filename: Option<String> = None;
    let mut headers: Vec<(String, String)> = Vec::new();

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        match tok {
            "-H" | "--header" => {
                i += 1;
                if let Some(hv) = tokens.get(i) {
                    if let Some((k, v)) = hv.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        if is_safe_custom_header(key) && !val.is_empty() {
                            upsert_header(&mut headers, key.to_string(), val.to_string());
                        }
                    }
                }
            }
            "-b" | "--cookie" => {
                i += 1;
                if let Some(c) = tokens.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    upsert_header(&mut headers, "Cookie".to_string(), c.to_string());
                }
            }
            "-e" | "--referer" => {
                i += 1;
                if let Some(r) = tokens.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let clean_ref = r.split(";auto").next().unwrap_or(r).trim();
                    if !clean_ref.is_empty() {
                        upsert_header(&mut headers, "Referer".to_string(), clean_ref.to_string());
                    }
                }
            }
            "-A" | "--user-agent" => {
                i += 1;
                if let Some(ua) = tokens.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    upsert_header(&mut headers, "User-Agent".to_string(), ua.to_string());
                }
            }
            "-u" | "--user" => {
                i += 1;
                if let Some(cred) = tokens.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let encoded = base64_encode(cred.as_bytes());
                    upsert_header(
                        &mut headers,
                        "Authorization".to_string(),
                        format!("Basic {encoded}"),
                    );
                }
            }
            "-o" | "--output" => {
                i += 1;
                if let Some(out) = tokens.get(i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    filename = Some(sanitize_filename(out));
                }
            }
            "--url" => {
                i += 1;
                if let Some(u) = tokens.get(i) {
                    if u.starts_with("http://") || u.starts_with("https://") {
                        url = Some(u.clone());
                    }
                }
            }
            // Flags that take a value we ignore so their argument isn't misread as URL:
            "-X" | "--request" | "-d" | "--data" | "--data-raw" | "--data-binary"
            | "--connect-timeout" | "-m" | "--max-time" | "-x" | "--proxy" => {
                i += 1;
            }
            other if !other.starts_with('-') && url.is_none() => {
                if other.starts_with("http://") || other.starts_with("https://") {
                    url = Some(other.to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }

    let url = url?;
    Some(DownloadRequest {
        url,
        save_dir: None,
        filename,
        connections: None,
        headers,
        ..Default::default()
    })
}

/// Converts raw user input (either a multi-line `curl` snippet or one/many URLs) into `DownloadRequest`s.
pub fn parse_download_inputs(
    raw_text: &str,
    extra_headers: &[(String, String)],
    save_dir: Option<PathBuf>,
    filename_if_single: Option<String>,
    connections: Option<usize>,
) -> Vec<DownloadRequest> {
    if let Some(mut req) = parse_curl_command(raw_text) {
        for (k, v) in extra_headers {
            upsert_header(&mut req.headers, k.clone(), v.clone());
        }
        req.save_dir = save_dir;
        if let Some(f) = filename_if_single.filter(|s| !s.trim().is_empty()) {
            req.filename = Some(f);
        }
        req.connections = connections;
        return vec![req];
    }

    let lines: Vec<&str> = raw_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let is_single = lines.len() == 1;

    lines
        .into_iter()
        .map(|line| {
            if let Some(mut req) = parse_curl_command(line) {
                for (k, v) in extra_headers {
                    upsert_header(&mut req.headers, k.clone(), v.clone());
                }
                req.save_dir = save_dir.clone();
                if is_single {
                    if let Some(ref f) = filename_if_single {
                        if !f.trim().is_empty() {
                            req.filename = Some(f.clone());
                        }
                    }
                }
                req.connections = connections;
                req
            } else {
                DownloadRequest {
                    url: line.to_string(),
                    save_dir: save_dir.clone(),
                    filename: if is_single {
                        filename_if_single.clone().filter(|s| !s.trim().is_empty())
                    } else {
                        None
                    },
                    connections,
                    headers: extra_headers.to_vec(),
                    ..Default::default()
                }
            }
        })
        .collect()
}

/// Extracts clipboard/dragged content if it contains `curl ...`, `http(s)://`, `magnet:?`,
/// `thunder://`, `qqdl://`, `flashget://` links, or local `.torrent` file paths.
pub fn extract_clipboard_download_text(raw: &str) -> Option<String> {
    if parse_curl_command(raw).is_some() {
        return Some(raw.trim().to_string());
    }
    let valid: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| is_supported_download_line(l))
        .collect();
    if valid.is_empty() {
        None
    } else {
        Some(valid.join("\n"))
    }
}

pub fn is_supported_download_line(line: &str) -> bool {
    let trimmed = strip_matching_quotes(line.trim());
    if trimmed.is_empty() {
        return false;
    }
    if parse_curl_command(trimmed).is_some() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("magnet:")
        || lower.starts_with("thunder://")
        || lower.starts_with("qqdl://")
        || lower.starts_with("flashget://")
    {
        return true;
    }
    if lower.starts_with("file://") {
        if let Ok(u) = Url::parse(trimmed) {
            if let Ok(p) = u.to_file_path() {
                return is_local_torrent_file(&p);
            }
        }
    }
    is_local_torrent_file(Path::new(trimmed))
}

fn unfold_line_continuations(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut lines = raw.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed_end = line.trim_end();
        if let Some(stripped) = trimmed_end
            .strip_suffix('\\')
            .or_else(|| trimmed_end.strip_suffix('^'))
        {
            out.push_str(stripped);
            out.push(' ');
        } else {
            out.push_str(line);
            if lines.peek().is_some() {
                out.push(' ');
            }
        }
    }
    out
}

fn shell_split(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '$' if chars.peek() == Some(&'\'') => {
                // ANSI-C quoting $'...' used by Chrome DevTools Copy as cURL (bash)
                chars.next();
                in_token = true;
                while let Some(sc) = chars.next() {
                    if sc == '\'' {
                        break;
                    }
                    if sc == '\\' {
                        if let Some(esc) = chars.next() {
                            match esc {
                                'n' => cur.push('\n'),
                                'r' => cur.push('\r'),
                                't' => cur.push('\t'),
                                _ => cur.push(esc),
                            }
                        }
                    } else {
                        cur.push(sc);
                    }
                }
            }
            '\'' => {
                in_token = true;
                for sc in chars.by_ref() {
                    if sc == '\'' {
                        break;
                    }
                    cur.push(sc);
                }
            }
            '"' => {
                in_token = true;
                while let Some(dc) = chars.next() {
                    if dc == '"' {
                        break;
                    }
                    if dc == '\\' || dc == '^' {
                        if let Some(esc) = chars.next() {
                            cur.push(esc);
                        }
                    } else {
                        cur.push(dc);
                    }
                }
            }
            '\\' => {
                if let Some(esc) = chars.next() {
                    in_token = true;
                    cur.push(esc);
                }
            }
            ch if ch.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            other => {
                in_token = true;
                cur.push(other);
            }
        }
    }
    if in_token {
        tokens.push(cur);
    }
    tokens
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_content_range() {
        assert_eq!(parse_content_range_total("bytes 0-0/1048576"), Some(1048576));
        assert_eq!(parse_content_range_total("bytes */0"), Some(0));
        assert_eq!(parse_content_range_total("bytes */*"), None);
    }

    #[test]
    fn test_content_disposition_utf8() {
        let cd = "attachment; filename=\"fallback.zip\"; filename*=UTF-8''%E6%B5%8B%E8%AF%95%E6%96%87%E4%BB%B6.zip";
        assert_eq!(
            parse_content_disposition_filename(cd).as_deref(),
            Some("测试文件.zip")
        );
    }

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("../../evil:name?.zip"), "evil_name_.zip");
    }

    #[test]
    fn test_parse_browser_curl_command() {
        let raw = r#"curl 'https://cdn.example.com/private/archive.tar.gz?sig=abc' \
          -H 'authority: cdn.example.com' \
          -H 'accept-encoding: gzip, deflate, br' \
          -H 'referer: https://portal.example.com/files' \
          -b 'sid=xyz123; theme=dark' \
          -A 'Mozilla/5.0 TestBrowser' \
          -o 'my-archive.tar.gz' \
          --compressed"#;

        let req = parse_curl_command(raw).expect("should parse curl");
        assert_eq!(req.url, "https://cdn.example.com/private/archive.tar.gz?sig=abc");
        assert_eq!(req.filename.as_deref(), Some("my-archive.tar.gz"));

        // Ensure forbidden accept-encoding was stripped while Referer, Cookie, User-Agent were kept.
        assert!(!req
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("accept-encoding")));
        assert!(req
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("referer") && v == "https://portal.example.com/files"));
        assert!(req
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("cookie") && v == "sid=xyz123; theme=dark"));
        assert!(req
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("user-agent") && v == "Mozilla/5.0 TestBrowser"));
    }

    #[test]
    fn test_decode_thunder_qqdl_flashget_links() {
        let http_orig = "https://example.com/files/archive.zip?token=123";
        let thunder = format!("thunder://{}", base64_encode(format!("AA{http_orig}ZZ").as_bytes()));
        assert_eq!(decode_special_link(&thunder).unwrap().as_deref(), Some(http_orig));
        assert!(matches!(resolve_download_input(&thunder).unwrap(), ResolvedInput::Http(u) if u.as_str() == http_orig));

        let qqdl = format!("qqdl://{}", base64_encode(http_orig.as_bytes()));
        assert_eq!(decode_special_link(&qqdl).unwrap().as_deref(), Some(http_orig));

        let flashget = format!(
            "flashget://{}&12345",
            base64_encode(format!("[FLASHGET]{http_orig}[FLASHGET]").as_bytes())
        );
        assert_eq!(decode_special_link(&flashget).unwrap().as_deref(), Some(http_orig));

        // Thunder wrapping a magnet link resolves directly to ResolvedInput::Magnet!
        let magnet = "magnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862&dn=Ubuntu+ISO";
        let thunder_magnet = format!("thunder://{}", base64_encode(format!("AA{magnet}ZZ").as_bytes()));
        match resolve_download_input(&thunder_magnet).unwrap() {
            ResolvedInput::Magnet { uri, display_name, info_hash } => {
                assert_eq!(uri, magnet);
                assert_eq!(display_name.as_deref(), Some("Ubuntu ISO"));
                assert_eq!(info_hash, "cab507494d02ebb1178b38f2e9d7be299c86b862");
            }
            other => panic!("expected Magnet, got {other:?}"),
        }

        // Unsupported ed2k inside thunder:// gives clear diagnostic
        let ed2k = "ed2k://|file|movie.mkv|12345|abcdef|/";
        let thunder_ed2k = format!("thunder://{}", base64_encode(format!("AA{ed2k}ZZ").as_bytes()));
        let err = resolve_download_input(&thunder_ed2k).unwrap_err().to_string();
        assert!(err.contains("ed2k://"), "unexpected error: {err}");
    }

    #[test]
    fn test_clipboard_extracts_magnet_and_thunder() {
        let clip = "hello\nmagnet:?xt=urn:btih:cab507494d02ebb1178b38f2e9d7be299c86b862\nthunder://QUFodHRwczovL2V4YW1wbGUuY29tL2EuenlwWlo=\nnot a link";
        let extracted = extract_clipboard_download_text(clip).expect("should match");
        assert_eq!(extracted.lines().count(), 2);
    }

    #[test]
    fn test_huggingface_and_media_url_classification() {
        assert!(is_huggingface_host("huggingface.co"));
        assert!(is_huggingface_host("cdn-lfs-us-1.huggingface.co"));
        assert!(is_huggingface_host("cas-bridge.xethub.hf.co"));
        assert!(is_huggingface_auth_host("huggingface.co"));
        assert!(is_huggingface_auth_host("hf.co"));
        assert!(!is_huggingface_auth_host("cdn-lfs.huggingface.co"));
        assert!(!is_huggingface_host("example.com"));

        let m3u8 = Url::parse("https://cdn.example.com/live/master.m3u8?token=abc").unwrap();
        assert!(is_media_stream_url(&m3u8));
        assert!(should_use_media_engine(&m3u8, MediaMode::Auto));
        assert!(!should_use_media_engine(&m3u8, MediaMode::ForceHttp));

        let mpd = Url::parse("https://cdn.example.com/dash/manifest.mpd").unwrap();
        assert!(is_media_stream_url(&mpd));
        assert!(should_use_media_engine(&mpd, MediaMode::Auto));

        let zip = Url::parse("https://huggingface.co/org/repo/resolve/main/model.gguf").unwrap();
        assert!(!should_use_media_engine(&zip, MediaMode::Auto));
        assert!(should_use_media_engine(&zip, MediaMode::ForceMedia));

        let direct_cdn = Url::parse(
            "https://cdn.example.com/video/tos/stream/obj123/?mime_type=video_mp4"
        ).unwrap();
        assert!(!should_use_media_engine(&direct_cdn, MediaMode::Auto));
    }

    #[test]
    fn test_extract_filename_trailing_slash_media_cdn() {
        let headers = HeaderMap::new();
        let cdn_stream = Url::parse(
            "https://cdn.example.com/61132805925b82688780884553de1f3c/6b1928ce/video/tos/cn/tos-cn-ve-15/oM07cvwAT1wI8AvijAMainsPCNsKIYhrjBE8Q/?a=6383&mime_type=video_mp4&qs=0"
        ).unwrap();
        assert_eq!(
            extract_filename(&headers, &cdn_stream),
            "oM07cvwAT1wI8AvijAMainsPCNsKIYhrjBE8Q.mp4"
        );

        let mut ct_headers = HeaderMap::new();
        ct_headers.insert(CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
        let bare = Url::parse("https://cdn.example.com/stream/abc123/").unwrap();
        assert_eq!(extract_filename(&ct_headers, &bare), "abc123.mp4");
    }

    #[test]
    fn test_unexpected_html_detection() {
        let orig = Url::parse("https://example.com/files/archive.zip").unwrap();
        let fin = Url::parse("https://example.com/login").unwrap();
        assert!(is_unexpected_html_response(
            Some("text/html; charset=utf-8"),
            &orig,
            &fin,
            "archive.zip"
        ));
        assert!(!is_unexpected_html_response(
            Some("application/octet-stream"),
            &orig,
            &fin,
            "archive.zip"
        ));
        let html_url = Url::parse("https://example.com/docs/index.html").unwrap();
        assert!(!is_unexpected_html_response(
            Some("text/html"),
            &html_url,
            &html_url,
            "index.html"
        ));
    }
}
