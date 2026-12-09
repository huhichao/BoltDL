use crate::model::{CoreError, CoreResult};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct PositionalFile {
    file: Arc<File>,
}

impl PositionalFile {
    pub fn open_or_create(
        path: &Path,
        total_size: Option<u64>,
        truncate_existing: bool,
    ) -> CoreResult<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut opts = OpenOptions::new();
        opts.create(true).read(true).write(true);

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4)
            // Allows atomic rename/unlink without ERROR_SHARING_VIOLATION.
            opts.share_mode(0x0000_0007);
        }

        let file = opts.open(path)?;

        if truncate_existing && total_size.is_none() {
            file.set_len(0)?;
        }

        if let Some(size) = total_size {
            let cur_len = file.metadata()?.len();
            if truncate_existing || cur_len != size {
                #[cfg(windows)]
                if size > 0 {
                    mark_windows_sparse(&file);
                }
                #[cfg(target_os = "macos")]
                if size > cur_len {
                    hint_macos_preallocate(&file, size);
                }
                file.set_len(size)?;
            }
        }

        Ok(Self {
            file: Arc::new(file),
        })
    }

    pub fn set_len(&self, size: u64) -> io::Result<()> {
        self.file.set_len(size)
    }

    /// Lock-free positioned write on macOS/Unix (`pwrite`) and Windows (`seek_write`).
    pub fn write_all_at(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.file.write_all_at(data, offset)
        }

        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let mut written = 0usize;
            while written < data.len() {
                let n = self
                    .file
                    .seek_write(&data[written..], offset + written as u64)?;
                if n == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "failed to write whole buffer via seek_write",
                    ));
                }
                written += n;
            }
            Ok(())
        }
    }

    pub fn sync_data(&self) -> io::Result<()> {
        self.file.sync_data()
    }
}

#[cfg(target_os = "macos")]
fn hint_macos_preallocate(file: &File, size: u64) {
    use std::os::unix::io::AsRawFd;
    let fd = file.as_raw_fd();
    let mut store = libc::fstore_t {
        fst_flags: libc::F_ALLOCATECONTIG,
        fst_posmode: libc::F_PEOFPOSMODE,
        fst_offset: 0,
        fst_length: size as libc::off_t,
        fst_bytesalloc: 0,
    };
    unsafe {
        if libc::fcntl(fd, libc::F_PREALLOCATE, &mut store) == -1 {
            store.fst_flags = libc::F_ALLOCATEALL;
            let _ = libc::fcntl(fd, libc::F_PREALLOCATE, &mut store);
        }
    }
}

#[cfg(windows)]
fn mark_windows_sparse(file: &File) {
    use std::os::windows::io::AsRawHandle;
    const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            hDevice: *mut std::ffi::c_void,
            dwIoControlCode: u32,
            lpInBuffer: *const std::ffi::c_void,
            nInBufferSize: u32,
            lpOutBuffer: *mut std::ffi::c_void,
            nOutBufferSize: u32,
            lpBytesReturned: *mut u32,
            lpOverlapped: *mut std::ffi::c_void,
        ) -> i32;
    }
    let mut returned = 0u32;
    unsafe {
        let _ = DeviceIoControl(
            file.as_raw_handle() as *mut std::ffi::c_void,
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        );
    }
}

/// Checks if the target filesystem has enough free bytes before preallocating a large download.
pub fn check_disk_space(dir: &Path, required_bytes: u64) -> CoreResult<()> {
    if required_bytes == 0 {
        return Ok(());
    }
    if let Some(avail) = available_disk_space(dir) {
        if avail > 0 && required_bytes > avail {
            return Err(CoreError::DiskFull {
                available: avail,
                required: required_bytes,
            });
        }
    }
    Ok(())
}

pub fn available_disk_space(dir: &Path) -> Option<u64> {
    let target = dir
        .ancestors()
        .find(|p| p.exists())
        .unwrap_or_else(|| Path::new("."));

    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c_path = CString::new(target.as_os_str().as_bytes()).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc == 0 {
            let bsize = if stat.f_frsize > 0 {
                stat.f_frsize as u64
            } else {
                stat.f_bsize as u64
            };
            return Some((stat.f_bavail as u64).saturating_mul(bsize));
        }
        None
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                lpDirectoryName: *const u16,
                lpFreeBytesAvailableToCaller: *mut u64,
                lpTotalNumberOfBytes: *mut u64,
                lpTotalNumberOfFreeBytes: *mut u64,
            ) -> i32;
        }
        let wide: Vec<u16> = target
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut total_free)
        };
        if ok != 0 {
            Some(avail)
        } else {
            None
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = target;
        None
    }
}

pub fn format_bytes_raw(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Generates a unique target path (`foo.zip`, `foo (1).zip`, ...) avoiding collisions
/// with existing final files, `.part` files, and in-memory queued/active tasks.
pub fn deduplicate_path(dir: &Path, filename: &str) -> (PathBuf, PathBuf) {
    deduplicate_path_with_reserved(dir, filename, &HashSet::new())
}

pub fn deduplicate_path_with_reserved(
    dir: &Path,
    filename: &str,
    reserved: &HashSet<PathBuf>,
) -> (PathBuf, PathBuf) {
    let is_free = |cand: &Path, part: &Path| -> bool {
        !cand.exists() && !part.exists() && !reserved.contains(cand) && !reserved.contains(part)
    };

    let candidate = dir.join(filename);
    let candidate_part = part_path_for(&candidate);
    if is_free(&candidate, &candidate_part) {
        return (candidate, candidate_part);
    }

    let (stem, ext) = split_stem_ext(filename);
    for idx in 1..10_000 {
        let next_name = if ext.is_empty() {
            format!("{stem} ({idx})")
        } else {
            format!("{stem} ({idx}).{ext}")
        };
        let next = dir.join(next_name);
        let next_part = part_path_for(&next);
        if is_free(&next, &next_part) {
            return (next, next_part);
        }
    }

    let fallback = dir.join(format!("{stem}_{}", crate::model::now_unix_secs()));
    let fallback_part = part_path_for(&fallback);
    (fallback, fallback_part)
}

pub fn part_path_for(final_path: &Path) -> PathBuf {
    let mut s = final_path.as_os_str().to_os_string();
    s.push(".boltdl.part");
    PathBuf::from(s)
}

pub fn meta_path_for(part_path: &Path) -> PathBuf {
    let mut s = part_path.as_os_str().to_os_string();
    s.push(".meta");
    PathBuf::from(s)
}

fn split_stem_ext(filename: &str) -> (&str, &str) {
    // Handle common double extensions like `.tar.gz`, `.tar.xz`, `.tar.zst`.
    for compound in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if filename.len() > compound.len() {
            let cut = filename.len() - compound.len();
            if filename.is_char_boundary(cut) && filename[cut..].eq_ignore_ascii_case(compound) {
                return (&filename[..cut], &filename[cut + 1..]);
            }
        }
    }
    match filename.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, ext),
        _ => (filename, ""),
    }
}

pub fn compute_sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 512 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

pub fn default_downloads_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile).join("Downloads");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("BoltDL");
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("BoltDL");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".boltdl");
    }
    PathBuf::from(".boltdl")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_compound_ext() {
        assert_eq!(split_stem_ext("linux.tar.gz"), ("linux", "tar.gz"));
        assert_eq!(split_stem_ext("app.dmg"), ("app", "dmg"));
        assert_eq!(split_stem_ext("README"), ("README", ""));
    }

    #[test]
    fn test_deduplicate_respects_reserved_set() {
        let tmp = std::env::temp_dir().join("boltdl_reserved_test_nonexistent");
        let mut reserved = HashSet::new();
        reserved.insert(tmp.join("video.mp4"));
        reserved.insert(tmp.join("video (1).mp4.boltdl.part"));

        let (final_p, _) = deduplicate_path_with_reserved(&tmp, "video.mp4", &reserved);
        assert_eq!(final_p, tmp.join("video (2).mp4"));
    }
}
