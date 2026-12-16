use crate::model::{CoreError, CoreResult};
use crate::probe::sanitize_filename;
use librqbit::api::TorrentIdOrHash;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ConnectionOptions, DhtSessionConfig,
    ListenerMode, ListenerOptions, ManagedTorrent, Session, SessionOptions,
};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;

/// Curated open public trackers automatically appended to non-private torrents/magnets
/// to accelerate peer discovery alongside DHT + PEX + LSD.
/// (`librqbit` automatically ignores extra trackers and DHT when a torrent has `private=1`.)
const DEFAULT_PUBLIC_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://explodie.org:6969/announce",
    "udp://tracker.tiny-vps.com:6969/announce",
    "udp://p4p.arenabg.com:1337/announce",
    "udp://tracker.dler.org:6969/announce",
    "http://tracker.opentrackr.org:1337/announce",
    "https://tracker.tamersunion.org:443/announce",
    "https://tracker.gbitt.info:443/announce",
];

const IDLE_SHUTDOWN_GRACE: Duration = Duration::from_secs(15);

#[derive(Debug, Clone)]
pub struct LocalTorrentSummary {
    pub display_name: String,
    pub total_size: u64,
    pub is_directory: bool,
    pub single_file_rel: Option<PathBuf>,
    pub info_hash: String,
    pub files: Vec<(PathBuf, u64)>,
}

/// Synchronously inspects a local `.torrent` file so the UI can show its real name, size,
/// and output target immediately upon adding the task (before the BT session even starts).
pub fn inspect_local_torrent_file(path: &Path) -> CoreResult<LocalTorrentSummary> {
    let bytes = std::fs::read(path)?;
    inspect_torrent_bytes(&bytes)
}

pub fn inspect_torrent_bytes(bytes: &[u8]) -> CoreResult<LocalTorrentSummary> {
    let parsed = librqbit::torrent_from_bytes(bytes)
        .map_err(|e| CoreError::InvalidUrl(format!("Invalid .torrent file: {e}")))?;
    let info = parsed
        .info
        .data
        .validate()
        .map_err(|e| CoreError::InvalidUrl(format!("Invalid .torrent metadata: {e}")))?;

    let mut files = Vec::new();
    let mut total_size = 0u64;
    let mut first_rel: Option<PathBuf> = None;
    for fd in info.iter_file_details() {
        files.push((fd.filename.to_pathbuf(), fd.len));
        total_size = total_size.saturating_add(fd.len);
        if first_rel.is_none() {
            first_rel = Some(fd.filename.to_pathbuf());
        }
    }

    let is_directory = files.len() > 1;
    let raw_name = info
        .name()
        .map(|n| n.into_owned())
        .or_else(|| {
            first_rel
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| parsed.info_hash.as_string());

    Ok(LocalTorrentSummary {
        display_name: sanitize_filename(&raw_name),
        total_size,
        is_directory,
        single_file_rel: if is_directory { None } else { first_rel },
        info_hash: parsed.info_hash.as_string(),
        files,
    })
}

/// Computes the clean on-disk target (`output_folder`, `final_path`, `display_name`, `is_directory`)
/// for a resolved torrent:
/// - Single-file torrents write directly into `save_dir` and point `final_path` at the file.
/// - Multi-file torrents write into `save_dir/<torrent_name>/` so files never scatter into Downloads.
pub fn resolve_torrent_paths(
    save_dir: &Path,
    display_name: &str,
    is_directory: bool,
    single_file_rel: Option<&Path>,
) -> (PathBuf, PathBuf) {
    if is_directory {
        let dir_name = sanitize_filename(display_name);
        let folder = save_dir.join(dir_name);
        (folder.clone(), folder)
    } else {
        let final_path = match single_file_rel {
            Some(rel) if !rel.as_os_str().is_empty() => save_dir.join(rel),
            _ => save_dir.join(sanitize_filename(display_name)),
        };
        (save_dir.to_path_buf(), final_path)
    }
}

pub fn bytes_per_sec_to_limit(bps: u64) -> Option<NonZeroU32> {
    if bps == 0 {
        None
    } else {
        let clamped = bps.min(u32::MAX as u64) as u32;
        NonZeroU32::new(clamped)
    }
}

fn filter_socks_proxy(proxy_url: Option<&str>) -> Option<String> {
    let raw = proxy_url?.trim();
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("socks5://") || lower.starts_with("socks5h://") {
        Some(raw.to_string())
    } else {
        None
    }
}

fn default_tracker_set() -> HashSet<url::Url> {
    DEFAULT_PUBLIC_TRACKERS
        .iter()
        .filter_map(|s| url::Url::parse(s).ok())
        .collect()
}

struct ActiveBtSession {
    session: Arc<Session>,
    socks_proxy: Option<String>,
}

/// Lazy, zero-idle-overhead BitTorrent runtime manager.
/// - Never creates sockets, DHT state, or background tasks until a torrent/magnet actually runs.
/// - Automatically stops and releases the `librqbit::Session` after all BT tasks finish/pause.
pub struct BtRuntime {
    data_dir: Option<PathBuf>,
    slot: AsyncMutex<Option<ActiveBtSession>>,
    active_tasks: AtomicUsize,
    idle_seq: AtomicU64,
    rt_handle: tokio::runtime::Handle,
}

pub struct BtSessionLease {
    _activity: BtActivity,
    pub session: Arc<Session>,
}

// Account for canceled futures as well as successful session leases.
struct BtActivity(Arc<BtRuntime>);

impl Drop for BtActivity {
    fn drop(&mut self) {
        let prev = self.0.active_tasks.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            self.0.schedule_idle_reaper();
        }
    }
}

impl BtRuntime {
    pub fn new(data_dir: Option<PathBuf>, rt_handle: tokio::runtime::Handle) -> Arc<Self> {
        Arc::new(Self {
            data_dir,
            slot: AsyncMutex::new(None),
            active_tasks: AtomicUsize::new(0),
            idle_seq: AtomicU64::new(0),
            rt_handle,
        })
    }

    pub async fn acquire_session(
        self: &Arc<Self>,
        default_output_dir: PathBuf,
        proxy_url: Option<&str>,
        speed_limit_bps: u64,
    ) -> CoreResult<BtSessionLease> {
        let desired_socks = filter_socks_proxy(proxy_url);

        // Cancel any pending idle teardown before inspecting the slot.
        self.idle_seq.fetch_add(1, Ordering::AcqRel);
        self.active_tasks.fetch_add(1, Ordering::AcqRel);

        let activity = BtActivity(self.clone());
        let session = self
            .get_or_create_inner(default_output_dir, desired_socks, speed_limit_bps)
            .await?;
        Ok(BtSessionLease {
            _activity: activity,
            session,
        })
    }

    async fn get_or_create_inner(
        &self,
        default_output_dir: PathBuf,
        desired_socks: Option<String>,
        speed_limit_bps: u64,
    ) -> CoreResult<Arc<Session>> {
        let mut guard = self.slot.lock().await;

        if let Some(active) = guard.as_ref() {
            // If proxy changed and we're the only active BT task, rebuild cleanly.
            if active.socks_proxy != desired_socks
                && self.active_tasks.load(Ordering::Acquire) <= 1
            {
                if let Some(old) = guard.take() {
                    let _ = tokio::time::timeout(Duration::from_secs(2), old.session.stop()).await;
                }
            } else {
                active
                    .session
                    .ratelimits
                    .set_download_bps(bytes_per_sec_to_limit(speed_limit_bps));
                return Ok(active.session.clone());
            }
        }

        let _ = std::fs::create_dir_all(&default_output_dir);
        let session = self
            .build_session(default_output_dir, desired_socks.clone(), speed_limit_bps)
            .await?;

        *guard = Some(ActiveBtSession {
            session: session.clone(),
            socks_proxy: desired_socks,
        });
        Ok(session)
    }

    async fn build_session(
        &self,
        default_output_dir: PathBuf,
        socks_proxy: Option<String>,
        speed_limit_bps: u64,
    ) -> CoreResult<Arc<Session>> {
        let make_opts = |with_listener: bool| {
            let dht_persistence = self.data_dir.as_ref().map(|dir| {
                let _ = std::fs::create_dir_all(dir);
                DhtPersistenceConfig {
                    dump_interval: Some(Duration::from_secs(30)),
                    config_filename: Some(dir.join("dht.json")),
                }
            });

            let listen = if with_listener && socks_proxy.is_none() {
                Some(ListenerOptions {
                    mode: ListenerMode::TcpAndUtp,
                    enable_upnp_port_forwarding: true,
                    ..Default::default()
                })
            } else {
                None
            };

            let connect = socks_proxy.as_ref().map(|p| ConnectionOptions {
                proxy_url: Some(p.clone()),
                enable_tcp: true,
                peer_opts: None,
            });

            SessionOptions {
                dht: Some(DhtSessionConfig {
                    bootstrap_addrs: None,
                    port: None,
                    persistence: dht_persistence,
                }),
                listen,
                connect,
                persistence: None,
                fastresume: false,
                disable_trackers: false,
                disable_local_service_discovery: socks_proxy.is_some(),
                trackers: default_tracker_set(),
                ratelimits: LimitsConfig {
                    download_bps: bytes_per_sec_to_limit(speed_limit_bps),
                    upload_bps: None,
                },
                peer_limit: Some(128),
                client_name_and_version: Some(format!("BoltDL/{}", env!("CARGO_PKG_VERSION"))),
                ..Default::default()
            }
        };

        // Prefer full TCP+uTP+UPnP listener for best P2P connectivity; fall back to outbound-only
        // if the OS/firewall prevents binding listening sockets.
        match Session::new_with_opts(default_output_dir.clone(), make_opts(true)).await {
            Ok(s) => Ok(s),
            Err(_) => Session::new_with_opts(default_output_dir, make_opts(false))
                .await
                .map_err(|e| CoreError::Protocol(format!("Failed to start BitTorrent engine: {e}"))),
        }
    }

    pub fn set_speed_limit(&self, speed_limit_bps: u64) {
        if let Ok(guard) = self.slot.try_lock() {
            if let Some(active) = guard.as_ref() {
                active
                    .session
                    .ratelimits
                    .set_download_bps(bytes_per_sec_to_limit(speed_limit_bps));
            }
        }
    }

    fn schedule_idle_reaper(self: &Arc<Self>) {
        let seq = self.idle_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let rt = self.clone();
        self.rt_handle.spawn(async move {
            tokio::time::sleep(IDLE_SHUTDOWN_GRACE).await;
            if rt.idle_seq.load(Ordering::Acquire) != seq
                || rt.active_tasks.load(Ordering::Acquire) > 0
            {
                return;
            }
            let to_stop = {
                let mut guard = rt.slot.lock().await;
                if rt.idle_seq.load(Ordering::Acquire) != seq
                    || rt.active_tasks.load(Ordering::Acquire) > 0
                {
                    return;
                }
                guard.take()
            };
            if let Some(active) = to_stop {
                let _ = tokio::time::timeout(Duration::from_secs(2), active.session.stop()).await;
            }
        });
    }

    pub async fn shutdown_now(&self) {
        self.idle_seq.fetch_add(1, Ordering::AcqRel);
        let to_stop = {
            let mut guard = self.slot.lock().await;
            guard.take()
        };
        if let Some(active) = to_stop {
            let _ = tokio::time::timeout(Duration::from_millis(1200), active.session.stop()).await;
        }
    }

    #[cfg(test)]
    pub fn has_active_session(&self) -> bool {
        self.slot
            .try_lock()
            .map(|g| g.is_some())
            .unwrap_or(true)
    }
}

/// Removes a torrent handle from the active `librqbit` session (either keeping files on
/// pause/completion, or deleting partial files on cancel).
pub async fn detach_torrent(session: &Session, torrent_id: usize, delete_files: bool) {
    let _ = session
        .delete(TorrentIdOrHash::Id(torrent_id), delete_files)
        .await;
}

/// Starts a torrent from either resolved bytes or a local `.torrent` file, returning
/// `(torrent_id, handle)`. Each task must own its handle and file selection.
pub async fn start_torrent_from_bytes(
    session: &Arc<Session>,
    torrent_bytes: Vec<u8>,
    output_folder: &Path,
    initial_peers: Option<Vec<std::net::SocketAddr>>,
    only_files: Option<Vec<usize>>,
) -> CoreResult<(usize, Arc<ManagedTorrent>)> {
    let opts = AddTorrentOptions {
        paused: false,
        overwrite: true,
        output_folder: Some(output_folder.to_string_lossy().into_owned()),
        initial_peers,
        only_files,
        ..Default::default()
    };

    let resp = session
        .add_torrent(AddTorrent::from_bytes(torrent_bytes), Some(opts))
        .await
        .map_err(|e| CoreError::Protocol(format!("Failed to start torrent: {e}")))?;

    match resp {
        AddTorrentResponse::Added(id, handle) => Ok((id, handle)),
        AddTorrentResponse::AlreadyManaged(..) => {
            Err(CoreError::State("This torrent is already running".into()))
        }
        AddTorrentResponse::ListOnly(_) => Err(CoreError::State(
            "Unexpected ListOnly response while starting torrent".to_string(),
        )),
    }
}

/// Resolves a `magnet:?` URI's metadata without writing files yet so BoltDL can check disk space,
/// choose the clean single-file vs multi-file output path, and pass discovered peers straight into
/// the download start.
pub async fn resolve_magnet_metadata(
    session: &Arc<Session>,
    magnet_uri: &str,
) -> CoreResult<librqbit::ListOnlyResponse> {
    let opts = AddTorrentOptions {
        list_only: true,
        initial_peers: Some(magnet_peers(magnet_uri)),
        ..Default::default()
    };
    let resp = session
        .add_torrent(AddTorrent::from_url(magnet_uri), Some(opts))
        .await
        .map_err(|e| CoreError::Protocol(format!("Failed to resolve magnet metadata: {e}")))?;

    match resp {
        AddTorrentResponse::ListOnly(list) => Ok(list),
        _ => Err(CoreError::State(
            "Unexpected response while resolving magnet metadata".to_string(),
        )),
    }
}

// BEP 9 explicit peer hints can supply metadata before a tracker or DHT responds.
fn magnet_peers(uri: &str) -> Vec<std::net::SocketAddr> {
    let Some((_, query)) = uri.split_once('?') else {
        return Vec::new();
    };
    url::form_urlencoded::parse(query.as_bytes())
        .filter(|(key, _)| key == "x.pe")
        .filter_map(|(_, value)| value.parse().ok())
        .take(64)
        .collect()
}

#[test]
fn explicit_magnet_peers() {
    let peers = magnet_peers("magnet:?xt=x&x.pe=127.0.0.1%3A1234&x.pe=bad&x.pe=%5B%3A%3A1%5D%3A55");
    assert_eq!(peers.len(), 2);
    assert_eq!(peers[1].port(), 55);
}

#[tokio::test]
async fn canceled_session_acquisition_releases_activity() {
    let bt = BtRuntime::new(None, tokio::runtime::Handle::current());
    let _lock = bt.slot.lock().await;
    let pending = bt.acquire_session(PathBuf::new(), None, 0);
    assert!(
        tokio::time::timeout(Duration::from_millis(10), pending)
            .await
            .is_err()
    );
    assert_eq!(bt.active_tasks.load(Ordering::Acquire), 0);
}
