use boltdl_core::{
    default_downloads_dir, format_bytes, format_eta, format_speed, tr, upsert_header, BtPhase,
    DownloadManager, DownloadRequest, EngineEvent, Language, MediaMode, MediaPhase, TaskId,
};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::time::Instant;

fn print_usage(lang: Language) {
    match lang {
        Language::ZhCn => {
            println!("BoltDL v{} — 极速轻量纯 Rust 命令行下载器", env!("CARGO_PKG_VERSION"));
            println!();
            println!("用法:");
            println!("  boltdl-cli <URL | magnet:? | thunder:// | file.torrent ...> [选项]");
            println!();
            println!("选项:");
            println!("  -d, -o, --output-dir <目录>    保存目录（默认: ~/Downloads）");
            println!("  -n, --name <文件名>            自定义保存文件名");
            println!("  -c, --connections <1-32>       并发分片连接数（默认: 16）");
            println!("  -H, --header <Key: Val>        自定义请求头（可重复指定）");
            println!("  -e, --referer <URL>            设置 Referer 防盗链头");
            println!("  -b, --cookie <Cookie>          设置 Cookie 鉴权头");
            println!("  -A, --user-agent <UA>          自定义 User-Agent");
            println!("  -x, --proxy <URL>              自定义 HTTP/SOCKS5 代理");
            println!("      --limit-rate <速率>        限速（如 500K, 10M，默认不限速）");
            println!("      --sha256 [期望哈希]        完成后计算（并可选校验）SHA-256");
            println!("      --media                    强制使用视频/流媒体内核（yt-dlp + ffmpeg）");
            println!("  -f, --format <规格>            视频画质（best / 1080p / 720p / audio / yt-dlp 表达式）");
            println!("      --list-formats             探测视频可用清晰度并退出");
            println!("      --cookies <文件>           只读 Netscape cookies.txt（绝不保存）");
            println!("      --hf-token <令牌>          HuggingFace Access Token（hf_...）");
            println!("      --allow-html               允许下载 text/html 网页响应");
            println!("      --install-tools            按需安装媒体组件（yt-dlp / ffmpeg / deno）");
            println!("      --update-tools             更新托管的媒体组件到最新版");
            println!("  -q, --quiet                    静默模式（适合脚本调用）");
            println!("      --lang <zh|en>             界面语言");
            println!("  -V, --version                  显示版本号");
            println!("  -h, --help                     显示帮助信息");
        }
        Language::EnUs => {
            println!(
                "BoltDL v{} — Ultra-Fast Pure-Rust CLI Downloader",
                env!("CARGO_PKG_VERSION")
            );
            println!();
            println!("Usage:");
            println!("  boltdl-cli <URL | magnet:? | thunder:// | file.torrent ...> [OPTIONS]");
            println!();
            println!("Options:");
            println!("  -d, -o, --output-dir <DIR>     Save directory (default: ~/Downloads)");
            println!("  -n, --name <FILENAME>          Custom output filename");
            println!("  -c, --connections <1-32>       Parallel segments (default: 16)");
            println!("  -H, --header <Key: Val>        Custom HTTP header (repeatable)");
            println!("  -e, --referer <URL>            Set Referer header");
            println!("  -b, --cookie <COOKIE>          Set Cookie header");
            println!("  -A, --user-agent <UA>          Custom User-Agent");
            println!("  -x, --proxy <URL>              Custom HTTP/SOCKS5 proxy");
            println!("      --limit-rate <RATE>        Speed limit (e.g. 500K, 10M)");
            println!("      --sha256 [EXPECTED_HEX]    Compute (and optionally verify) SHA-256");
            println!("      --media                    Force media engine (yt-dlp + ffmpeg)");
            println!("  -f, --format <SPEC>            Video quality (best / 1080p / 720p / audio / expr)");
            println!("      --list-formats             Probe available video formats and exit");
            println!("      --cookies <FILE>           Read-only Netscape cookies.txt (never stored)");
            println!("      --hf-token <TOKEN>         HuggingFace Access Token (hf_...)");
            println!("      --allow-html               Allow downloading text/html responses");
            println!("      --install-tools            Install on-demand media tools (yt-dlp/ffmpeg/deno)");
            println!("      --update-tools             Update managed media tools to latest");
            println!("  -q, --quiet                    Quiet mode for scripts");
            println!("      --lang <zh|en>             Output language");
            println!("  -V, --version                  Print version");
            println!("  -h, --help                     Print help");
        }
    }
}

fn parse_rate_bps(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    let (num_str, mult) = if let Some(n) = lower.strip_suffix("kb").or_else(|| lower.strip_suffix('k')) {
        (n.trim(), 1024u64)
    } else if let Some(n) = lower.strip_suffix("mb").or_else(|| lower.strip_suffix('m')) {
        (n.trim(), 1024u64 * 1024)
    } else if let Some(n) = lower.strip_suffix("gb").or_else(|| lower.strip_suffix('g')) {
        (n.trim(), 1024u64 * 1024 * 1024)
    } else if let Some(n) = lower.strip_suffix('b') {
        (n.trim(), 1u64)
    } else {
        // Bare number defaults to KB/s for consistency with Settings UI.
        (lower.as_str(), 1024u64)
    };
    let val: f64 = num_str.parse().ok()?;
    if val < 0.0 || !val.is_finite() {
        return None;
    }
    Some((val * mult as f64) as u64)
}

fn require_arg<'a>(args: &'a [String], idx: &mut usize, flag: &str, lang: Language) -> &'a str {
    *idx += 1;
    match args.get(*idx) {
        Some(v) => v.as_str(),
        None => {
            match lang {
                Language::ZhCn => eprintln!("错误: 参数 {flag} 缺少取值"),
                Language::EnUs => eprintln!("Error: missing value for {flag}"),
            }
            std::process::exit(2);
        }
    }
}

fn main() {
    let start_ts = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut urls: Vec<String> = Vec::new();
    let mut save_dir: Option<PathBuf> = None;
    let mut filename: Option<String> = None;
    let mut connections: Option<usize> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut proxy_url: Option<String> = None;
    let mut speed_limit_bps: Option<u64> = None;
    let mut compute_hash = false;
    let mut expected_sha256: Option<String> = None;
    let mut media_mode = MediaMode::Auto;
    let mut format_selector: Option<String> = None;
    let mut list_formats = false;
    let mut cookies_file: Option<PathBuf> = None;
    let mut hf_token: Option<String> = None;
    let mut allow_html = false;
    let mut install_tools = false;
    let mut update_tools = false;
    let mut quiet = false;
    let mut lang = Language::detect_system();

    // Pre-scan `--lang` first so help/errors use requested language.
    for w in args.windows(2) {
        if w[0] == "--lang" {
            lang = if w[1].to_ascii_lowercase().starts_with("en") {
                Language::EnUs
            } else {
                Language::ZhCn
            };
        }
    }

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => {
                print_usage(lang);
                return;
            }
            "-V" | "--version" => {
                println!("boltdl-cli {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-d" | "-o" | "--dir" | "--output-dir" => {
                let v = require_arg(&args, &mut i, arg, lang);
                save_dir = Some(PathBuf::from(v));
            }
            "-n" | "--name" | "--out" => {
                let v = require_arg(&args, &mut i, arg, lang);
                filename = Some(v.to_string());
            }
            "-c" | "--connections" => {
                let v = require_arg(&args, &mut i, arg, lang);
                match v.parse::<usize>() {
                    Ok(n) => connections = Some(n.clamp(1, 32)),
                    Err(_) => {
                        eprintln!("Invalid connections count: {v}");
                        std::process::exit(2);
                    }
                }
            }
            "-H" | "--header" => {
                let v = require_arg(&args, &mut i, arg, lang);
                if let Some((k, val)) = v.split_once(':') {
                    upsert_header(&mut headers, k.trim().to_string(), val.trim().to_string());
                } else {
                    eprintln!("Invalid header format (expected 'Key: Value'): {v}");
                    std::process::exit(2);
                }
            }
            "-e" | "--referer" => {
                let v = require_arg(&args, &mut i, arg, lang);
                upsert_header(&mut headers, "Referer".to_string(), v.to_string());
            }
            "-b" | "--cookie" => {
                let v = require_arg(&args, &mut i, arg, lang);
                upsert_header(&mut headers, "Cookie".to_string(), v.to_string());
            }
            "-A" | "--user-agent" => {
                let v = require_arg(&args, &mut i, arg, lang);
                upsert_header(&mut headers, "User-Agent".to_string(), v.to_string());
            }
            "-x" | "--proxy" => {
                let v = require_arg(&args, &mut i, arg, lang);
                proxy_url = Some(v.to_string());
            }
            "--limit-rate" => {
                let v = require_arg(&args, &mut i, arg, lang);
                match parse_rate_bps(v) {
                    Some(bps) => speed_limit_bps = Some(bps),
                    None => {
                        eprintln!("Invalid --limit-rate value: {v}");
                        std::process::exit(2);
                    }
                }
            }
            "--sha256" => {
                compute_hash = true;
                if let Some(next) = args.get(i + 1) {
                    if next.len() == 64 && next.chars().all(|c| c.is_ascii_hexdigit()) {
                        expected_sha256 = Some(next.to_ascii_lowercase());
                        i += 1;
                    }
                }
            }
            "-q" | "--quiet" => {
                quiet = true;
            }
            "--media" => {
                media_mode = MediaMode::ForceMedia;
            }
            "--no-media" => {
                media_mode = MediaMode::ForceHttp;
            }
            "-f" | "--format" => {
                let v = require_arg(&args, &mut i, arg, lang);
                format_selector = Some(v.to_string());
            }
            "--list-formats" => {
                list_formats = true;
            }
            "--cookies" => {
                let v = require_arg(&args, &mut i, arg, lang);
                cookies_file = Some(PathBuf::from(v));
            }
            "--hf-token" => {
                let v = require_arg(&args, &mut i, arg, lang);
                hf_token = Some(v.to_string());
            }
            "--allow-html" => {
                allow_html = true;
            }
            "--install-tools" => {
                install_tools = true;
            }
            "--update-tools" => {
                update_tools = true;
            }
            "--lang" => {
                let _ = require_arg(&args, &mut i, arg, lang);
            }
            other if other.starts_with('-') => {
                match lang {
                    Language::ZhCn => eprintln!("未知参数: {other}（使用 --help 查看用法）"),
                    Language::EnUs => eprintln!("Unknown option: {other} (see --help)"),
                }
                std::process::exit(2);
            }
            positional => {
                urls.push(positional.to_string());
            }
        }
        i += 1;
    }

    if urls.is_empty() && !install_tools && !update_tools {
        print_usage(lang);
        std::process::exit(1);
    }

    let s = tr(lang);
    // Ephemeral manager: zero contention with Desktop `state.json` + automatic `.part.meta` resume!
    let mgr = match DownloadManager::new_ephemeral() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Init error: {e}");
            std::process::exit(1);
        }
    };

    if proxy_url.is_some() || speed_limit_bps.is_some() || hf_token.is_some() || urls.len() > 1 {
        let mut cfg = mgr.config();
        cfg.language = lang;
        if let Some(p) = proxy_url {
            cfg.proxy_url = Some(p);
        }
        if let Some(bps) = speed_limit_bps {
            cfg.speed_limit_bps = bps;
        }
        if let Some(tok) = hf_token {
            cfg.hf_token = Some(tok);
        }
        if urls.len() > 1 {
            cfg.max_concurrent_tasks = urls.len().clamp(1, 4);
        }
        if let Err(e) = mgr.update_config(cfg) {
            eprintln!("Config error: {e}");
            std::process::exit(1);
        }
    }

    if install_tools || update_tools {
        let is_tty = io::stdout().is_terminal();
        let status_label = s.status_installing_tools;
        let res = if quiet {
            mgr.install_media_tools(update_tools)
        } else {
            mgr.install_media_tools_with_progress(update_tools, move |p| {
                if is_tty {
                    let dl = format_bytes(p.downloaded_bytes);
                    let tot = if p.total_bytes > 0 {
                        format_bytes(p.total_bytes)
                    } else {
                        "...".to_string()
                    };
                    let spd = format_speed(p.speed_bps);
                    print!("\r\x1b[2K{status_label} {:>3}%  {dl}/{tot}  {spd}", p.percent);
                    let _ = io::stdout().flush();
                }
            })
        };
        if !quiet && is_tty {
            println!();
        }
        match res {
            Ok(st) => {
                if !quiet {
                    println!(
                        "{}  yt-dlp={}  ffmpeg={}  deno={}",
                        s.media_tools_ready,
                        st.yt_dlp
                            .as_ref()
                            .map(|t| t.path.display().to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        st.ffmpeg
                            .as_ref()
                            .map(|t| t.path.display().to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        st.deno
                            .as_ref()
                            .map(|t| t.path.display().to_string())
                            .unwrap_or_else(|| "-".to_string()),
                    );
                }
                if urls.is_empty() {
                    return;
                }
            }
            Err(e) => {
                eprintln!("✗ Media tools error: {e}");
                std::process::exit(1);
            }
        }
    }

    if list_formats {
        let Some(target) = urls.first() else {
            eprintln!("Missing URL for --list-formats");
            std::process::exit(2);
        };
        match mgr.probe_media(target, &headers, &[], cookies_file.as_deref()) {
            Ok(info) => {
                println!("Title: {}", info.title);
                if let Some(up) = info.uploader {
                    println!("Uploader: {up}");
                }
                if let Some(dur) = info.duration_secs {
                    println!("Duration: {}s", dur);
                }
                println!("Formats:");
                for p in info.presets {
                    let est = p
                        .estimated_bytes
                        .map(|b| format!("~{}", format_bytes(b)))
                        .unwrap_or_else(|| "-".to_string());
                    println!("  {:<8} {:<26} {:<12} ({})", p.id, p.label, est, p.detail);
                }
                if let Some(cache) = info.info_json_path {
                    let _ = std::fs::remove_file(cache);
                }
                return;
            }
            Err(e) => {
                eprintln!("✗ Probe failed: {e}");
                std::process::exit(1);
            }
        }
    }

    let init_ms = start_ts.elapsed().as_secs_f64() * 1000.0;
    let target_dir = save_dir.unwrap_or_else(default_downloads_dir);
    let is_single = urls.len() == 1;
    let is_tty = io::stdout().is_terminal() && !quiet;

    let mut rx = mgr.subscribe();
    let mut pending_ids: Vec<TaskId> = Vec::with_capacity(urls.len());

    for u in &urls {
        match mgr.add_download(DownloadRequest {
            url: u.clone(),
            audio_url: None,
            save_dir: Some(target_dir.clone()),
            filename: if is_single { filename.clone() } else { None },
            connections,
            headers: headers.clone(),
            media_mode,
            format_selector: format_selector.clone(),
            allow_html,
            ephemeral_cookies: Vec::new(),
            cookies_file: cookies_file.clone(),
            info_json_path: None,
        }) {
            Ok(id) => pending_ids.push(id),
            Err(e) => {
                eprintln!("{}: {e}", s.msg_invalid_url);
                std::process::exit(1);
            }
        }
    }

    if !quiet {
        println!(
            "⚡ {} (init {:.2} ms) -> {} task(s)",
            s.app_name,
            init_ms,
            pending_ids.len()
        );
    }

    let dl_start = Instant::now();
    let mut exit_code = 0i32;

    mgr.runtime_handle().block_on(async {
        let mut remaining = pending_ids.len();
        loop {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    mgr.shutdown_async().await;
                    if !quiet {
                        match lang {
                            Language::ZhCn => eprintln!("\n⏸ 已安全落盘并保存续传进度，重新执行相同命令即可继续下载。"),
                            Language::EnUs => eprintln!("\n⏸ Buffers flushed and resume progress saved. Re-run to continue."),
                        }
                    }
                    std::process::exit(130);
                }
                ev = rx.recv() => {
                    match ev {
                        Ok(EngineEvent::SnapshotUpdated) if is_tty => {
                            if is_single {
                                if let Some(task) = mgr.get_task(pending_ids[0]) {
                                    let pct = task.progress_ratio() * 100.0;
                                    let total_str = task
                                        .total_size
                                        .map(format_bytes)
                                        .unwrap_or_else(|| s.unit_unknown_size.to_string());
                                    if task.is_torrent() {
                                        let tail = match task.bt_phase {
                                            BtPhase::ResolvingMetadata => {
                                                s.msg_searching_peers.to_string()
                                            }
                                            BtPhase::CheckingFiles => {
                                                s.status_checking_files.to_string()
                                            }
                                            _ if task.peers_connected > 0 => {
                                                format!("{} {}", task.peers_connected, s.unit_peers)
                                            }
                                            _ => format!(
                                                "0 {} ({})",
                                                s.unit_peers, s.msg_searching_peers
                                            ),
                                        };
                                        print!(
                                            "\r  [BT] {:.1}% | {} / {} | {} | {} {} | {}   ",
                                            pct,
                                            format_bytes(task.downloaded_bytes),
                                            total_str,
                                            format_speed(task.speed_bps),
                                            s.unit_eta_prefix,
                                            format_eta(task.eta_secs, lang),
                                            tail,
                                        );
                                    } else if task.is_media() {
                                        let phase_label = match task.media_phase {
                                            MediaPhase::InstallingTools => {
                                                s.status_installing_tools
                                            }
                                            MediaPhase::Merging => s.status_merging,
                                            MediaPhase::Probing => s.status_extracting,
                                            _ => s.status_downloading,
                                        };
                                        let tail = task
                                            .status_detail
                                            .as_deref()
                                            .map(|d| format!("{phase_label} ({d})"))
                                            .unwrap_or_else(|| phase_label.to_string());
                                        print!(
                                            "\r  [{}] {:.1}% | {} / {} | {} | {} {} | {}   ",
                                            task.extension_badge(),
                                            pct,
                                            format_bytes(task.downloaded_bytes),
                                            total_str,
                                            format_speed(task.speed_bps),
                                            s.unit_eta_prefix,
                                            format_eta(task.eta_secs, lang),
                                            tail,
                                        );
                                    } else {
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
                                    }
                                    let _ = io::stdout().flush();
                                }
                            } else {
                                let snap = mgr.snapshot();
                                print!(
                                    "\r  [{}/{}] ↓ {}   ",
                                    snap.completed_count,
                                    pending_ids.len(),
                                    format_speed(snap.total_speed_bps),
                                );
                                let _ = io::stdout().flush();
                            }
                        }
                        Ok(EngineEvent::TaskCompleted { id: done_id, filename: done_name })
                            if pending_ids.contains(&done_id) =>
                        {
                            remaining = remaining.saturating_sub(1);
                            let elapsed = dl_start.elapsed().as_secs_f64().max(0.001);
                            if let Some(task) = mgr.get_task(done_id) {
                                if !quiet {
                                    let avg = (task.downloaded_bytes as f64 / elapsed) as u64;
                                    println!(
                                        "{}✓ {} {} ({}, {:.2}s, avg {}) -> {}",
                                        if is_tty { "\n" } else { "" },
                                        s.msg_done_notify,
                                        done_name,
                                        format_bytes(task.downloaded_bytes),
                                        elapsed,
                                        format_speed(avg),
                                        task.final_path.display()
                                    );
                                }
                                if compute_hash && !task.is_directory {
                                    match mgr.verify_sha256_async(done_id).await {
                                        Ok(hash) => {
                                            if !quiet {
                                                println!("  SHA-256: {hash}");
                                            }
                                            if let Some(ref exp) = expected_sha256 {
                                                if &hash != exp {
                                                    eprintln!("✗ SHA-256 mismatch! expected {exp}, got {hash}");
                                                    exit_code = 3;
                                                }
                                            }
                                        }
                                        Err(e) => {
                                            eprintln!("✗ SHA-256 error: {e}");
                                            exit_code = 3;
                                        }
                                    }
                                }
                            }
                            if remaining == 0 {
                                break;
                            }
                        }
                        Ok(EngineEvent::TaskFailed { id: fid, error })
                            if pending_ids.contains(&fid) =>
                        {
                            remaining = remaining.saturating_sub(1);
                            eprintln!(
                                "{}✗ {}: {error}",
                                if is_tty { "\n" } else { "" },
                                s.status_failed
                            );
                            exit_code = 1;
                            if remaining == 0 {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        _ => {}
                    }
                }
            }
        }
    });

    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
