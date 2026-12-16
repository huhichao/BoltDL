use boltdl_core::{DownloadManager, Language, engine::TorrentPicker};
use std::cell::Cell;

// Modal dialogs run a nested event loop. No UI borrow or engine lock may span it.
pub fn drain(manager: &DownloadManager, mut show: impl FnMut(&TorrentPicker, bool) -> Vec<usize>) {
    thread_local! { static OPEN: Cell<bool> = const { Cell::new(false) }; }
    if OPEN.replace(true) {
        return;
    }
    while let Some(request) = manager.next_torrent_picker() {
        let selected = show(&request, manager.config().language == Language::ZhCn);
        let _ = request.reply.send(selected);
    }
    OPEN.set(false);
}

pub fn label((path, size): &(std::path::PathBuf, u64)) -> String {
    format!(
        "{}    {}",
        boltdl_core::format_bytes(*size),
        path.to_string_lossy()
    )
}
