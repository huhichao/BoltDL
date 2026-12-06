#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "windows")]
mod windows;

use boltdl_core::DownloadManager;
use std::time::Instant;

fn main() {
    let start_instant = Instant::now();
    let manager = match DownloadManager::new() {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Failed to initialize BoltDL engine: {e}");
            std::process::exit(1);
        }
    };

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
