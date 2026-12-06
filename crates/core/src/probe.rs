use crate::model::{CoreError, CoreResult};
use reqwest::header::{ACCEPT_RANGES, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE};
use reqwest::Client;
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

pub async fn probe_url(client: &Client, raw_url: &str) -> CoreResult<ProbeResult> {
    let parsed = Url::parse(raw_url.trim())
        .map_err(|e| CoreError::InvalidUrl(format!("{e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(CoreError::InvalidUrl(
            "Only http:// and https:// URLs are supported".to_string(),
        ));
    }

    // Attempt 1: lightweight HEAD request.
    let head_attempt = client.head(parsed.as_str()).send().await;
    if let Ok(resp) = head_attempt {
        if resp.status().is_success() {
            let final_url = resp.url().to_string();
            let headers = resp.headers();
            let total_size = headers
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            let accepts_bytes = headers
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("bytes"))
                .unwrap_or(false);
            let etag = headers
                .get(ETAG)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let last_modified = headers
                .get(LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let filename = extract_filename(headers, resp.url());

            // If HEAD gave us total_size AND explicit Accept-Ranges: bytes, we're done in 1 RTT!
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

            // Otherwise do a 1-byte Range probe to definitively verify Range support & size.
            if let Ok(ranged) = probe_via_range_get(client, &final_url).await {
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

    // Attempt 2: GET with Range: bytes=0-0 (works on servers that block HEAD).
    probe_via_range_get(client, parsed.as_str()).await
}

async fn probe_via_range_get(client: &Client, url_str: &str) -> CoreResult<ProbeResult> {
    let resp = client
        .get(url_str)
        .header(RANGE, "bytes=0-0")
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        return Err(CoreError::Protocol(format!(
            "HTTP {} while probing {}",
            status.as_u16(),
            url_str
        )));
    }

    let final_url = resp.url().to_string();
    let headers = resp.headers();
    let filename = extract_filename(headers, resp.url());
    let etag = headers
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let last_modified = headers
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let total_size = headers
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| {
                headers
                    .get(CONTENT_LENGTH)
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

    // Server ignored Range header and responded with 200 OK.
    let total_size = headers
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

pub fn extract_filename(headers: &reqwest::header::HeaderMap, final_url: &Url) -> String {
    if let Some(cd) = headers.get(CONTENT_DISPOSITION).and_then(|v| v.to_str().ok()) {
        if let Some(name) = parse_content_disposition_filename(cd) {
            let clean = sanitize_filename(&name);
            if !clean.is_empty() {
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
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_content_range() {
        assert_eq!(parse_content_range_total("bytes 0-0/1048576"), Some(1048576));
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
}
