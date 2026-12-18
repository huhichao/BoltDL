//! Check both official mirrors. Never execute an installer or trust an asset URL from JSON.
use crate::platform::{localized, reveal_in_folder};
use boltdl_core::{DownloadManager, Language, tools::parse_sha256_manifest, tr};
use reqwest::Client;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SUMS: &str = "SHA256SUMS.txt";
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const ASSET: &str = if cfg!(windows) {
    "BoltDL-windows-x64-setup.exe"
} else if cfg!(target_arch = "aarch64") {
    "BoltDL-macos-arm64.dmg"
} else {
    "BoltDL-macos-x64.dmg"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Github,
    Gitee,
}
use Source::*;

impl Source {
    fn name(self) -> &'static str {
        match self {
            Github => "GitHub",
            Gitee => "Gitee",
        }
    }
    fn api(self) -> &'static str {
        match self {
            Github => "https://api.github.com/repos/huhichao/BoltDL/releases/latest",
            Gitee => "https://gitee.com/api/v5/repos/chaocloud/BoltDL/releases/latest",
        }
    }
    fn url(self, tag: &str, name: &str) -> String {
        let repo = match self {
            Github => "https://github.com/huhichao/BoltDL",
            Gitee => "https://gitee.com/chaocloud/BoltDL",
        };
        format!("{repo}/releases/download/{tag}/{name}")
    }
}

fn version(tag: &str) -> Option<[u64; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

fn client(proxy: Option<String>) -> Option<Client> {
    let mut builder = Client::builder()
        .https_only(true)
        .user_agent(concat!("BoltDL/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(15));
    if let Some(url) = proxy {
        builder = builder.proxy(reqwest::Proxy::all(url).ok()?);
    }
    builder.build().ok()
}

async fn small(client: &Client, url: &str) -> Option<Vec<u8>> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(9))
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::OK {
        return None;
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if out.len() + chunk.len() > 1024 * 1024 {
            return None;
        }
        out.extend_from_slice(&chunk);
    }
    Some(out)
}

#[derive(Debug)]
struct Release {
    tag: String,
    number: [u64; 3],
    source: Source,
    latency: Duration,
}

fn parse_release(bytes: &[u8], source: Source, latency: Duration) -> Option<Release> {
    let json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    if json["draft"] == true || json["prerelease"] == true {
        return None;
    }
    let tag = json["tag_name"].as_str()?;
    let number = version(tag)?;
    let assets = json["assets"].as_array()?;
    for file in [ASSET, SUMS] {
        if !assets.iter().any(|a| a["name"] == file) {
            return None;
        }
    }
    Some(Release {
        tag: tag.to_owned(),
        number,
        source,
        latency,
    })
}

async fn latest(client: &Client, source: Source) -> Option<Release> {
    let start = Instant::now();
    let data = small(client, source.api()).await?;
    parse_release(&data, source, start.elapsed())
}

#[derive(Debug)]
struct Offer {
    tag: String,
    sources: Vec<Source>,
}

fn choose(a: Option<Release>, b: Option<Release>, current: [u64; 3]) -> Result<Option<Offer>, ()> {
    let mut releases: Vec<_> = [a, b].into_iter().flatten().collect();
    releases.sort_by_key(|r| (std::cmp::Reverse(r.number), r.latency));
    let best = releases.first().ok_or(())?;
    if best.number <= current {
        return Ok(None);
    }
    let sources = releases
        .iter()
        .filter(|r| r.tag == best.tag)
        .map(|r| r.source)
        .collect();
    Ok(Some(Offer {
        tag: best.tag.clone(),
        sources,
    }))
}

async fn checksum(client: &Client, source: Source, tag: &str) -> Option<String> {
    let data = small(client, &source.url(tag, SUMS)).await?;
    parse_sha256_manifest(std::str::from_utf8(&data).ok()?, ASSET)
}

fn publish(file: tempfile::NamedTempFile, expected: &str, destination: &Path) -> Option<PathBuf> {
    file.as_file().sync_all().ok()?;
    if boltdl_core::compute_sha256(file.path()).ok()? != expected {
        return None;
    }
    file.persist_noclobber(destination).ok()?;
    Some(destination.to_owned())
}

async fn fetch(client: &Client, url: &str, expected: &str, dest: &Path) -> Option<PathBuf> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(300))
        .send()
        .await
        .ok()?;
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|n| n > MAX_BYTES)
    {
        return None;
    }
    let mut file = tempfile::Builder::new()
        .prefix(".boltdl-")
        .suffix(".part")
        .tempfile_in(dest.parent()?)
        .ok()?;
    let mut len = 0;
    while let Some(chunk) = response.chunk().await.ok()? {
        len += chunk.len() as u64;
        if len > MAX_BYTES {
            return None;
        }
        file.write_all(&chunk).ok()?;
    }
    if len == 0 {
        return None;
    }
    let dest = dest.to_owned();
    let expected = expected.to_owned();
    tokio::task::spawn_blocking(move || publish(file, &expected, &dest))
        .await
        .ok()?
}

fn agreed_checksum(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(x), Some(y)) if x != y => None,
        (left, right) => left.or(right),
    }
}

async fn download(client: &Client, offer: &Offer, dir: &Path) -> Option<(PathBuf, Source)> {
    let first = checksum(client, offer.sources[0], &offer.tag);
    let other = async { checksum(client, *offer.sources.get(1)?, &offer.tag).await };
    let (a, b) = tokio::join!(first, other);
    let expected = agreed_checksum(a, b)?;
    std::fs::create_dir_all(dir).ok()?;
    let (stem, ext) = ASSET.rsplit_once('.')?;
    let dest = (0..1000)
        .map(|n| {
            let suffix = if n == 0 {
                String::new()
            } else {
                format!(" ({n})")
            };
            dir.join(format!("{stem}-{}{suffix}.{ext}", offer.tag))
        })
        .find(|p| !p.exists())?;
    for &source in &offer.sources {
        if let Some(path) = fetch(client, &source.url(&offer.tag, ASSET), &expected, &dest).await {
            return Some((path, source));
        }
    }
    None
}

enum Event {
    Checked(Result<Option<Offer>, ()>),
    Downloaded(Option<(PathBuf, Source)>),
}

#[derive(Default)]
struct State {
    busy: bool,
    downloading: bool,
    manual: bool,
    pending: Option<Event>,
}

#[derive(Clone)]
pub struct Updater {
    state: Arc<Mutex<State>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Updater {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            state: Arc::default(),
            wake: Arc::new(wake),
        }
    }

    pub fn label(&self, lang: Language) -> &'static str {
        let state = self.state.lock().unwrap();
        if state.downloading {
            localized(lang, "下载校验中…", "Downloading…")
        } else if state.busy {
            localized(lang, "检查中…", "Checking…")
        } else {
            tr(lang).btn_check_updates
        }
    }

    fn post(&self, event: Event) {
        self.state.lock().unwrap().pending = Some(event);
        (self.wake)();
    }

    pub fn check(&self, manager: &DownloadManager, manual: bool) {
        {
            let mut state = self.state.lock().unwrap();
            state.manual |= manual;
            if state.busy {
                return;
            }
            state.busy = true;
        }
        let updater = self.clone();
        let proxy = manager.config().proxy_url;
        manager.runtime_handle().spawn(async move {
            let result = async {
                let client = client(proxy).ok_or(())?;
                let (a, b) = tokio::join!(latest(&client, Github), latest(&client, Gitee));
                choose(a, b, version(env!("CARGO_PKG_VERSION")).ok_or(())?)
            }
            .await;
            updater.post(Event::Checked(result));
        });
    }

    // Native dialogs must be shown on the UI thread and outside state locks.
    pub fn drain(&self, manager: &DownloadManager, dialog: impl Fn(&str, bool) -> bool) -> bool {
        let (event, manual) = {
            let mut state = self.state.lock().unwrap();
            let Some(event) = state.pending.take() else {
                return false;
            };
            (event, state.manual)
        };
        let cfg = manager.config();
        let lang = cfg.language;
        match event {
            Event::Checked(Ok(Some(offer))) => {
                let source = offer.sources[0].name();
                let tag = &offer.tag;
                let message = if lang == Language::ZhCn {
                    format!(
                        "发现新版本 {tag}（{source}）。\n下载 {ASSET} 并校验 SHA-256？完成后需手动安装。"
                    )
                } else {
                    format!(
                        "{tag} is available via {source}.\nDownload {ASSET} and verify SHA-256? Installation is manual."
                    )
                };
                if dialog(&message, true) {
                    self.state.lock().unwrap().downloading = true;
                    let updater = self.clone();
                    manager.runtime_handle().spawn(async move {
                        let result = match client(cfg.proxy_url) {
                            Some(client) => download(&client, &offer, &cfg.default_dir).await,
                            None => None,
                        };
                        updater.post(Event::Downloaded(result));
                    });
                    return true;
                }
            }
            Event::Checked(result) if manual => {
                dialog(
                    if result.is_ok() {
                        localized(lang, "未发现更新版本。", "No newer release found.")
                    } else {
                        localized(
                            lang,
                            "无法获取版本信息，请检查网络或代理后重试。",
                            "Could not check for updates. Check your connection or proxy.",
                        )
                    },
                    false,
                );
            }
            Event::Checked(_) => {}
            Event::Downloaded(Some((path, source))) => {
                let message = if lang == Language::ZhCn {
                    format!(
                        "已从 {} 下载并通过 SHA-256 校验。请手动安装。\n{}",
                        source.name(),
                        path.display()
                    )
                } else {
                    format!(
                        "Downloaded from {} and SHA-256 verified. Install manually.\n{}",
                        source.name(),
                        path.display()
                    )
                };
                dialog(&message, false);
                reveal_in_folder(&path);
            }
            Event::Downloaded(None) => {
                dialog(
                    localized(
                        lang,
                        "更新包下载、保存或校验失败。未保留未验证的安装包，请稍后重试。",
                        "Download, save or verification failed. No unverified installer was kept. Try again later.",
                    ),
                    false,
                );
            }
        }
        *self.state.lock().unwrap() = State::default();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(source: Source, tag: &str, ms: u64) -> Option<Release> {
        let data = serde_json::json!({"tag_name":tag,"assets":[{"name":ASSET},{"name":SUMS}]});
        parse_release(
            &serde_json::to_vec(&data).unwrap(),
            source,
            Duration::from_millis(ms),
        )
    }

    #[test]
    fn newest_complete_stable_release_wins() {
        let current = [0, 3, 2];
        let offer = choose(
            release(Github, "v0.3.10", 250),
            release(Gitee, "v0.3.9", 1),
            current,
        )
        .unwrap()
        .unwrap();
        assert_eq!(offer.sources, [Github]);
        assert_eq!(offer.tag, "v0.3.10");
        assert!(
            choose(
                release(Github, "v0.3.2", 1),
                release(Gitee, "v0.3.1", 2),
                current
            )
            .unwrap()
            .is_none()
        );
        assert!(choose(None, None, current).is_err());
        for tag in ["v0.4.0-beta", "v1.2", "v0.3.9/foo", "v1.00.0"] {
            assert!(release(Gitee, tag, 1).is_none());
        }
        for data in [
            serde_json::json!({"tag_name":"v1.0.0","assets":[{"name":ASSET}]}),
            serde_json::json!({"tag_name":"v1.0.0","prerelease":true,"assets":[{"name":ASSET},{"name":SUMS}]}),
            serde_json::json!({"tag_name":"v1.0.0","draft":true,"assets":[{"name":ASSET},{"name":SUMS}]}),
        ] {
            assert!(parse_release(data.to_string().as_bytes(), Github, Duration::ZERO).is_none());
        }
    }

    #[test]
    fn fastest_matching_source_first_and_unreachable_source_skipped() {
        let fast = || release(Gitee, "v1.0.0", 20);
        let slow = || release(Github, "v1.0.0", 150);
        assert_eq!(
            choose(slow(), fast(), [0; 3]).unwrap().unwrap().sources,
            [Gitee, Github]
        );
        assert_eq!(
            choose(slow(), None, [0; 3]).unwrap().unwrap().sources,
            [Github]
        );
    }

    #[test]
    fn conflicting_manifests_stop_the_download() {
        let hash = Some("abc".to_owned());
        assert_eq!(agreed_checksum(hash.clone(), Some("def".to_owned())), None);
        assert_eq!(agreed_checksum(hash.clone(), hash.clone()), hash);
        assert_eq!(agreed_checksum(None, hash.clone()), hash);
        assert_eq!(agreed_checksum(None, None), None);
    }

    #[tokio::test]
    async fn only_verified_bytes_are_published_without_overwriting() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.bin");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/fixture", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for body in ["bad", "abc", "abc"] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 1024];
                assert!(socket.read(&mut buf).await.unwrap() > 0);
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 3\r\n\r\n{body}"
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            }
        });
        let client = Client::builder().no_proxy().build().unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(fetch(&client, &url, hash, &path).await.is_none());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        assert!(fetch(&client, &url, hash, &path).await.is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        std::fs::write(&path, b"existing").unwrap();
        assert!(fetch(&client, &url, hash, &path).await.is_none());
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        server.await.unwrap();
    }

    #[tokio::test]
    #[ignore = "reads public release metadata and manifests from both repositories"]
    async fn live_mirror_metadata_and_manifests() {
        let client = client(None).unwrap();
        let (a, b) = tokio::join!(latest(&client, Github), latest(&client, Gitee));
        let (a, b) = (a.expect("GitHub release"), b.expect("Gitee release"));
        let (x, y) = tokio::join!(
            checksum(&client, Github, &a.tag),
            checksum(&client, Gitee, &b.tag)
        );
        let (x, y) = (x.expect("GitHub checksum"), y.expect("Gitee checksum"));
        if a.tag == b.tag {
            assert_eq!(x, y);
        }
    }
}
