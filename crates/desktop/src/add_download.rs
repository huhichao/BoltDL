//! Shared preview and submission rules for both native download dialogs.
use crate::platform::localized;
use boltdl_core::{
    DownloadRequest, Language, ResolvedInput, parse_curl_command, parse_header_lines,
    resolve_download_input, tr, upsert_header,
};
use std::collections::HashSet;

#[derive(Default)]
pub struct Preview {
    pub valid: usize,
    pub invalid: usize,
    duplicates: usize,
    kind: &'static str,
}

impl Preview {
    pub fn batch(&self) -> bool {
        self.valid + self.invalid > 1
    }

    pub fn button(&self, lang: Language) -> String {
        let label = tr(lang).btn_start;
        if self.batch() {
            format!("{label} ({})", self.valid)
        } else {
            label.to_owned()
        }
    }

    pub fn hint(&self, lang: Language) -> String {
        if self.valid + self.invalid == 0 {
            return localized(
                lang,
                "支持 HTTP(S)、磁力链、迅雷、种子文件和 cURL，每行一个链接",
                "HTTP(S), magnet, Thunder, .torrent or cURL · One per line",
            )
            .into();
        }
        let mut hint = if self.valid == 1 && !self.batch() {
            self.kind.to_owned()
        } else if lang == Language::ZhCn {
            format!("已识别 {} 个链接", self.valid)
        } else {
            format!("Valid links: {}", self.valid)
        };
        if self.duplicates > 0 {
            hint.push_str(&format!(
                " · {} {}",
                localized(lang, "自动去重", "Duplicates skipped:"),
                self.duplicates
            ));
        }
        if self.invalid > 0 {
            hint.push_str(&format!(
                " · {} {}",
                localized(lang, "无效链接", "Invalid:"),
                self.invalid
            ));
        }
        hint
    }
}

#[derive(Default)]
pub struct Batch {
    pub preview: Preview,
    entries: Vec<(String, Option<DownloadRequest>)>,
}

pub struct Rejected {
    pub remaining: String,
    pub message: String,
}

impl Batch {
    pub fn parse(raw: &str, lang: Language) -> Self {
        let mut batch = Self::default();
        let mut seen = HashSet::new();
        let mut lines = raw.lines().map(str::trim).filter(|s| !s.is_empty());
        while let Some(line) = lines.next() {
            let mut source = line.to_string();
            // Keep browser "Copy as cURL" continuations together without letting
            // a command consume unrelated links or share its headers with them.
            if matches!(line.split_whitespace().next(), Some("curl" | "curl.exe")) {
                while source.ends_with(['\\', '^']) {
                    let Some(next) = lines.next() else { break };
                    source.push('\n');
                    source.push_str(next);
                }
            }
            if !seen.insert(source.clone()) {
                batch.preview.duplicates += 1;
                continue;
            }
            let curl = parse_curl_command(&source);
            let is_curl = curl.is_some();
            let req = curl.unwrap_or_else(|| DownloadRequest::new(&source));
            let request = match resolve_download_input(&req.url) {
                Ok(target) => {
                    batch.preview.valid += 1;
                    batch.preview.kind = match target {
                        _ if is_curl => "cURL",
                        _ if source.to_ascii_lowercase().starts_with("thunder://") => {
                            localized(lang, "迅雷链接", "Thunder")
                        }
                        ResolvedInput::Http(_) => localized(lang, "HTTP(S) 链接", "HTTP(S) link"),
                        ResolvedInput::Magnet { .. } => localized(lang, "磁力链接", "Magnet link"),
                        ResolvedInput::TorrentFile { .. } => {
                            localized(lang, "种子文件", "Torrent file")
                        }
                    };
                    Some(req)
                }
                Err(_) => {
                    batch.preview.invalid += 1;
                    None
                }
            };
            batch.entries.push((source, request));
        }
        batch
    }

    pub fn submit(
        self,
        lang: Language,
        dir: &str,
        name: &str,
        threads: &str,
        headers: &str,
        mut enqueue: impl FnMut(DownloadRequest) -> bool,
    ) -> Result<(), Rejected> {
        let connections = threads
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=32).contains(n));
        if connections.is_none() || self.preview.valid == 0 {
            return Err(Rejected {
                remaining: self
                    .entries
                    .into_iter()
                    .map(|e| e.0)
                    .collect::<Vec<_>>()
                    .join("\n"),
                message: if connections.is_none() {
                    localized(
                        lang,
                        "分片数应为 1–32。",
                        "Segments must be between 1 and 32.",
                    )
                } else {
                    tr(lang).msg_invalid_url
                }
                .into(),
            });
        }
        let extra = parse_header_lines(headers);
        let mut failed = vec![];
        let mut added = 0;
        for (source, request) in self.entries {
            if let Some(mut req) = request {
                req.connections = connections;
                req.save_dir = (!dir.trim().is_empty()).then(|| dir.trim().into());
                if !self.preview.batch() && !name.trim().is_empty() {
                    req.filename = Some(name.trim().into());
                }
                for (key, value) in &extra {
                    upsert_header(&mut req.headers, key.clone(), value.clone());
                }
                if enqueue(req) {
                    added += 1;
                    continue;
                }
            }
            failed.push(source);
        }
        if failed.is_empty() {
            return Ok(());
        }
        let count = failed.len();
        Err(Rejected {
            remaining: failed.join("\n"),
            message: if lang == Language::ZhCn {
                format!(
                    "已添加 {added} 个任务，{count} 个未添加。输入框已保留未添加的内容，请检查后重试。"
                )
            } else {
                format!(
                    "Added {added}. Could not add {count}. Only unsuccessful entries remain for review."
                )
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Language::ZhCn as ZH;

    #[test]
    fn mixed_batch_preserves_only_failures_and_deduplicates() {
        let batch = Batch::parse(
            "https://a.test/1\n bad \nhttps://a.test/1\nhttps://a.test/2",
            ZH,
        );
        assert_eq!(
            (
                batch.preview.valid,
                batch.preview.invalid,
                batch.preview.duplicates
            ),
            (2, 1, 1)
        );
        let mut calls = 0;
        let err = batch
            .submit(ZH, "", "ignored", "4", "", |req| {
                calls += 1;
                assert!(req.filename.is_none());
                req.url.ends_with('1')
            })
            .unwrap_err();
        assert_eq!(calls, 2);
        assert_eq!(err.remaining, "bad\nhttps://a.test/2");
    }

    #[test]
    fn curl_headers_are_scoped_to_their_command() {
        let batch = Batch::parse(
            "curl 'https://a.test/' \\\n -H 'Cookie: a=b'\nhttps://b.test/",
            ZH,
        );
        assert_eq!(batch.preview.valid, 2);
        assert!(
            batch
                .submit(ZH, "", "", "4", "", |req| {
                    assert_eq!(req.headers.is_empty(), req.url.contains("b.test"));
                    true
                })
                .is_ok()
        );
    }

    #[test]
    fn invalid_fields_cannot_enqueue() {
        for (raw, threads) in [("", "8"), ("invalid", "8"), ("https://a.test/", "33")] {
            assert!(
                Batch::parse(raw, ZH)
                    .submit(ZH, "", "", threads, "", |_| panic!())
                    .is_err()
            );
        }
    }
}
