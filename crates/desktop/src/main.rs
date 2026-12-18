#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_download;
mod updates;
mod platform;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod picker;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod windows;

// Exercise the platform-independent Windows rasterizer on all CI hosts.
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/glyph.rs"]
mod windows_glyph;

use boltdl_core::DownloadManager;
use std::time::Instant;

fn parse_cli_download_arg(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("boltdl://") {
        let orig_rest = &trimmed["boltdl://".len()..];
        if let Some((_, query)) = orig_rest.split_once('?') {
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k.eq_ignore_ascii_case("url") && !v.trim().is_empty() {
                        return Some(boltdl_core::probe::percent_decode(v.trim()));
                    }
                }
            }
        }
        // `boltdl://open` or bare `boltdl://` only wakes/focuses the desktop window.
        let _ = rest;
        return None;
    }
    Some(trimmed.to_string())
}

fn install_crash_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "<unknown>".to_string());
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Box<dyn Any>".to_string()
        };
        let bt = std::backtrace::Backtrace::force_capture();
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let report = format!("[{ts}] PANIC at {loc}: {msg}\n{bt}\n---\n");

        {
            let dir = boltdl_core::default_data_dir();
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
            {
                use std::io::Write;
                let _ = f.write_all(report.as_bytes());
                let _ = f.flush();
            }
        }
        prev(info);
    }));
}

fn main() {
    install_crash_panic_hook();
    let start_instant = Instant::now();
    let initial_urls: Vec<String> = std::env::args()
        .skip(1)
        .filter_map(|a| parse_cli_download_arg(&a))
        .collect();

    #[cfg(target_os = "macos")]
    if macos::activate_existing_instance() {
        return;
    }

    #[cfg(target_os = "windows")]
    let _instance_guard = match windows::acquire_single_instance(&initial_urls) {
        Some(guard) => guard,
        None => return,
    };

    let manager = match DownloadManager::new() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Failed to initialize BoltDL engine: {e}");
            std::process::exit(1);
        }
    };

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    manager.enable_torrent_picker();

    if !initial_urls.is_empty() {
        let _ = manager.add_batch_urls(&initial_urls.join("\n"), None, None, None);
    }

    #[cfg(target_os = "macos")]
    macos::run(manager, start_instant);

    #[cfg(target_os = "windows")]
    windows::run(manager, start_instant);

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (manager, start_instant);
        eprintln!("BoltDL desktop UI supports macOS and Windows. Use boltdl-cli on other platforms.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cli_download_arg_handles_boltdl_scheme() {
        assert_eq!(parse_cli_download_arg("boltdl://open"), None);
        assert_eq!(parse_cli_download_arg("boltdl://"), None);
        assert_eq!(
            parse_cli_download_arg("boltdl://download?url=https%3A%2F%2Fexample.com%2Fa.zip"),
            Some("https://example.com/a.zip".to_string())
        );
        assert_eq!(
            parse_cli_download_arg("https://example.com/file.dmg"),
            Some("https://example.com/file.dmg".to_string())
        );
        assert_eq!(parse_cli_download_arg("--flag"), None);
    }
}
