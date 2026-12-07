use crate::model::{CoreError, CoreResult, DownloadRequest};
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH,
    CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use std::path::PathBuf;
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
    let parsed = validate_http_url(raw_url)?;

    let req = apply_custom_headers(client_h1.get(parsed.as_str()), headers)
        .header(RANGE, "bytes=0-");
    let resp = req.send().await?;
    let status = resp.status();

    if status == StatusCode::PARTIAL_CONTENT {
        let final_url = resp.url().to_string();
        let hdrs = resp.headers();
        let filename = extract_filename(hdrs, resp.url());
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

pub fn extract_filename(headers: &HeaderMap, final_url: &Url) -> String {
    if let Some(cd) = headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        if let Some(name) = parse_content_disposition_filename(cd) {
            let clean = sanitize_filename(&name);
            if !clean.is_empty() && clean != "download.bin" {
                return clean;
            }
        }
    }

    if let Some(mut segments) = final_url.path_segments() {
        if let Some(last) = segments.next_back().filter(|s| !s.is_empty()) {
            let decoded = percent_decode(last);
            let clean = sanitize_filename(&decoded);
            if !clean.is_empty() {
                return clean;
            }
        }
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
                }
            }
        })
        .collect()
}

/// Extracts clipboard/dragged content if it contains either `curl ...` or `http(s)://...` links.
pub fn extract_clipboard_download_text(raw: &str) -> Option<String> {
    if parse_curl_command(raw).is_some() {
        return Some(raw.trim().to_string());
    }
    let valid: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| {
            l.starts_with("http://")
                || l.starts_with("https://")
                || parse_curl_command(l).is_some()
        })
        .collect();
    if valid.is_empty() {
        None
    } else {
        Some(valid.join("\n"))
    }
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
}
