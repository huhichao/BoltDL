use crate::model::CoreResult;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct PositionalFile {
    file: Arc<File>,
}

impl PositionalFile {
    pub fn open_or_create(path: &Path, total_size: Option<u64>) -> CoreResult<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(path)?;

        if let Some(size) = total_size {
            if file.metadata()?.len() != size {
                file.set_len(size)?;
            }
        }
        Ok(Self {
            file: Arc::new(file),
        })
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

/// Generates a unique target path (`foo.zip`, `foo (1).zip`, ...) avoiding collisions
/// with both existing final files and in-progress `.part` files.
pub fn deduplicate_path(dir: &Path, filename: &str) -> (PathBuf, PathBuf) {
    let candidate = dir.join(filename);
    let candidate_part = part_path_for(&candidate);
    if !candidate.exists() && !candidate_part.exists() {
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
        if !next.exists() && !next_part.exists() {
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

fn split_stem_ext(filename: &str) -> (&str, &str) {
    // Handle common double extensions like `.tar.gz`, `.tar.xz`, `.tar.zst`.
    for compound in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if filename.len() > compound.len()
            && filename[filename.len() - compound.len()..].eq_ignore_ascii_case(compound)
        {
            let cut = filename.len() - compound.len();
            return (&filename[..cut], &filename[cut + 1..]);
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
    let mut buf = vec![0u8; 256 * 1024];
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
}
