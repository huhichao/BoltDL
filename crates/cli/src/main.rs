use boltdl_core::{
    default_downloads_dir, format_bytes, format_eta, format_speed, tr, DownloadManager,
    DownloadRequest, EngineEvent, Language,
};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

fn print_usage(lang: Language) {
    match lang {
        Language::ZhCn => {
            println!("BoltDL 极速命令行下载器");
            println!("用法: boltdl-cli <URL> [-o 目录] [-n 文件名] [-c 并发数(1-32)] [--lang zh|en]");
        }
        Language::EnUs => {
            println!("BoltDL Ultra-Fast Native Rust Downloader CLI");
            println!("Usage: boltdl-cli <URL> [-o dir] [-n filename] [-c threads(1-32)] [--lang zh|en]");
        }
    }
}

fn main() {
    let start_ts = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut url: Option<String> = None;
    let mut save_dir: Option<PathBuf> = None;
    let mut filename: Option<String> = None;
    let mut connections: Option<usize> = None;
    let mut lang = Language::detect_system();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print_usage(lang);
                return;
            }
            "-o" | "--output-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    save_dir = Some(PathBuf::from(v));
                }
            }
            "-n" | "--name" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    filename = Some(v.clone());
                }
            }
            "-c" | "--connections" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse::<usize>().ok()) {
                    connections = Some(v.clamp(1, 32));
                }
            }
            "--lang" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    lang = if v.to_ascii_lowercase().starts_with("en") {
                        Language::EnUs
                    } else {
                        Language::ZhCn
                    };
                }
            }
            other if !other.starts_with('-') && url.is_none() => {
                url = Some(other.to_string());
            }
            _ => {}
        }
        i += 1;
    }

    let Some(url) = url else {
        print_usage(lang);
        std::process::exit(1);
    };

    let s = tr(lang);
    let mgr = match DownloadManager::new() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Init error: {e}");
            std::process::exit(1);
        }
    };

    let init_ms = start_ts.elapsed().as_secs_f64() * 1000.0;
    let target_dir = save_dir.unwrap_or_else(default_downloads_dir);

    let mut rx = mgr.subscribe();
    let id = match mgr.add_download(DownloadRequest {
        url: url.clone(),
        save_dir: Some(target_dir),
        filename,
        connections,
    }) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("{}: {e}", s.msg_invalid_url);
            std::process::exit(1);
        }
    };

    println!(
        "⚡ {} (init {:.2} ms) -> {}",
        s.app_name, init_ms, url
    );

    let dl_start = Instant::now();
    mgr.runtime_handle().block_on(async {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::SnapshotUpdated) => {
                    if let Some(task) = mgr.get_task(id) {
                        let pct = task.progress_ratio() * 100.0;
                        let total_str = task
                            .total_size
                            .map(format_bytes)
                            .unwrap_or_else(|| s.unit_unknown_size.to_string());
                        print!(
                            "\r  {:.1}% | {} / {} | {} | {} {} | {} {}   ",
                            pct,
                            format_bytes(task.downloaded_bytes),
                            total_str,
                            format_speed(task.speed_bps),
                            s.unit_eta_prefix,
                            format_eta(task.eta_secs, lang),
                            task.active_workers.max(1),
                            s.unit_threads,
                        );
                        let _ = io::stdout().flush();
                    }
                }
                Ok(EngineEvent::TaskCompleted { id: done_id, filename }) if done_id == id => {
                    let elapsed = dl_start.elapsed().as_secs_f64().max(0.001);
                    if let Some(task) = mgr.get_task(id) {
                        let avg = (task.downloaded_bytes as f64 / elapsed) as u64;
                        println!(
                            "\n✓ {} {} ({}, {:.2}s, avg {}) -> {}",
                            s.msg_done_notify,
                            filename,
                            format_bytes(task.downloaded_bytes),
                            elapsed,
                            format_speed(avg),
                            task.final_path.display()
                        );
                    }
                    break;
                }
                Ok(EngineEvent::TaskFailed { id: fid, error }) if fid == id => {
                    eprintln!("\n✗ {}: {error}", s.status_failed);
                    std::process::exit(1);
                }
                _ => {}
            }
        }
    });
}
