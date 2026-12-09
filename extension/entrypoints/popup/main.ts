import { browser } from 'wxt/browser';
import { formatBytes, formatEta, formatSpeed, isChineseUi, t } from '../../lib/format';
import {
  classifyGrabbedUrl,
  isHostExcluded,
  isSupportedDownloadUrl,
} from '../../lib/interceptor';
import { findMatchingAudioTrack, pickBestSniffedMedia } from '../../lib/media';
import type {
  BridgeTaskSummary,
  GrabbedResource,
  PopupStatusResponse,
  ResourceCategory,
  RuntimeMessage,
} from '../../lib/types';

const zh = isChineseUi();

const elStatusPill = document.getElementById('status-pill') as HTMLSpanElement;
const elStatusLabel = document.getElementById('status-label') as HTMLSpanElement;
const elTotalSpeed = document.getElementById('total-speed') as HTMLSpanElement;
const btnOpenApp = document.getElementById('btn-open-app') as HTMLButtonElement;
const btnOpenOptions = document.getElementById('btn-open-options') as HTMLButtonElement;

const elMainView = document.getElementById('main-view') as HTMLElement;
const elGrabberView = document.getElementById('grabber-view') as HTMLElement;

const elToggleIntercept = document.getElementById('toggle-intercept') as HTMLInputElement;
const elSiteRow = document.getElementById('site-row') as HTMLDivElement;
const elSiteHost = document.getElementById('site-host') as HTMLSpanElement;
const btnToggleSite = document.getElementById('btn-toggle-site') as HTMLButtonElement;

const elQuickUrl = document.getElementById('quick-url') as HTMLInputElement;
const btnSendUrl = document.getElementById('btn-send-url') as HTMLButtonElement;
const btnDownloadVideo = document.getElementById('btn-download-video') as HTMLButtonElement;
const lblDownloadVideo = document.getElementById('lbl-download-video') as HTMLSpanElement;
const btnGrabPage = document.getElementById('btn-grab-page') as HTMLButtonElement;
const elMediaBanner = document.getElementById('media-banner') as HTMLDivElement;
const elMediaBannerText = document.getElementById('lbl-media-banner') as HTMLSpanElement;
const btnOpenMedia = document.getElementById('btn-open-media') as HTMLButtonElement;
const btnLaunchApp = document.getElementById('btn-launch-app') as HTMLButtonElement;
const elFeedback = document.getElementById('feedback-banner') as HTMLDivElement;

const elTaskCounter = document.getElementById('task-counter') as HTMLSpanElement;
const elOfflineCard = document.getElementById('offline-card') as HTMLDivElement;
const elEmptyTasks = document.getElementById('empty-tasks') as HTMLDivElement;
const elTaskList = document.getElementById('task-list') as HTMLUListElement;

// Grabber elements
const btnGrabberBack = document.getElementById('btn-grabber-back') as HTMLButtonElement;
const btnGrabberSelectAll = document.getElementById('btn-grabber-select-all') as HTMLButtonElement;
const elGrabberCats = document.getElementById('grabber-cats') as HTMLDivElement;
const elGrabberEmpty = document.getElementById('grabber-empty') as HTMLDivElement;
const elGrabberList = document.getElementById('grabber-list') as HTMLUListElement;
const btnGrabberDownload = document.getElementById('btn-grabber-download') as HTMLButtonElement;

let currentStatus: PopupStatusResponse | null = null;
let grabbedAll: GrabbedResource[] = [];
let grabbedPageUrl = '';
let selectedUrls = new Set<string>();
let activeCategory: ResourceCategory | 'all' = 'all';
let pollTimer: number | null = null;

function applyStaticLabels(): void {
  (document.getElementById('lbl-auto-intercept') as HTMLElement).textContent = t('toggleAutoIntercept');
  elQuickUrl.placeholder = t('quickUrlPlaceholder');
  btnSendUrl.textContent = t('btnSend');
  lblDownloadVideo.textContent = zh
    ? '下载当前视频（实时带登录态）'
    : 'Download Video (Live Session)';
  (document.getElementById('lbl-grab-page') as HTMLElement).textContent = t('btnGrabPage');
  btnOpenApp.title = t('btnOpenApp');
  btnOpenOptions.title = t('btnSettings');
  (document.getElementById('lbl-recent-tasks') as HTMLElement).textContent = t('sectionRecentTasks');
  (document.getElementById('lbl-offline-hint') as HTMLElement).textContent = t('offlineHint');
  btnLaunchApp.textContent = t('btnLaunchApp');
  btnOpenMedia.textContent = t('sniffedOpen');
  (document.getElementById('lbl-empty-tasks') as HTMLElement).textContent = t('emptyTasks');
  (document.getElementById('lbl-grabber-title') as HTMLElement).textContent = t('grabberTitle');
  btnGrabberBack.textContent = `← ${t('grabberBack')}`;
  btnGrabberSelectAll.textContent = t('grabberSelectAll');
  (document.getElementById('lbl-grabber-empty') as HTMLElement).textContent = t('grabberEmpty');
}

async function sendMsg<T>(msg: RuntimeMessage): Promise<T> {
  return (await browser.runtime.sendMessage(msg)) as T;
}

function showFeedback(text: string, isError = false): void {
  elFeedback.textContent = text;
  elFeedback.classList.toggle('error', isError);
  elFeedback.classList.remove('hidden');
  window.setTimeout(() => {
    elFeedback.classList.add('hidden');
  }, 2600);
}

function formatTaskStatusText(task: BridgeTaskSummary): string {
  switch (task.status) {
    case 'downloading': {
      if (task.phase === 'merging') {
        return zh ? '合并音视频' : 'Merging';
      }
      if (task.kind === 'media' && task.speed_bps === 0 && task.downloaded_bytes === 0) {
        return zh ? '解析地址中' : 'Extracting';
      }
      const speed = formatSpeed(task.speed_bps);
      const eta = formatEta(task.eta_secs, zh);
      return eta !== '--' ? `${speed} · ${eta}` : speed;
    }
    case 'queued':
      return zh ? '等待中' : 'Queued';
    case 'probing':
      if (task.phase === 'installing_tools') {
        return task.speed_bps > 0
          ? formatSpeed(task.speed_bps)
          : zh
            ? '安装组件中'
            : 'Installing tools';
      }
      if (task.phase === 'probing') {
        return zh ? '解析地址中' : 'Extracting';
      }
      return zh ? '解析中' : 'Probing';
    case 'paused':
      return zh ? '已暂停' : 'Paused';
    case 'completed':
      return zh ? '已完成' : 'Completed';
    case 'failed':
      return zh ? '失败' : 'Failed';
    case 'canceled':
      return zh ? '已取消' : 'Canceled';
  }
}

function renderTasks(tasks: BridgeTaskSummary[]): void {
  elTaskList.replaceChildren();
  const visible = tasks.slice(0, 6);
  for (const task of visible) {
    const li = document.createElement('li');
    li.className = 'task-item';

    const top = document.createElement('div');
    top.className = 'task-top';

    const name = document.createElement('span');
    name.className = 'task-name';
    name.textContent = task.filename;
    if (task.status === 'completed') {
      name.classList.add('openable');
      name.title = zh ? `点击打开 ${task.filename}` : `Click to open ${task.filename}`;
      name.addEventListener('click', () => {
        void handleTaskAction(task.id, 'open');
      });
    } else {
      name.title = task.filename;
    }

    const actions = document.createElement('div');
    actions.className = 'task-actions';

    if (task.status === 'downloading' || task.status === 'queued' || task.status === 'probing') {
      const pauseBtn = document.createElement('button');
      pauseBtn.type = 'button';
      pauseBtn.className = 'mini-btn';
      pauseBtn.textContent = zh ? '暂停' : 'Pause';
      pauseBtn.addEventListener('click', () => {
        void handleTaskAction(task.id, 'pause');
      });
      actions.appendChild(pauseBtn);
    } else if (task.status === 'paused' || task.status === 'failed') {
      const resumeBtn = document.createElement('button');
      resumeBtn.type = 'button';
      resumeBtn.className = 'mini-btn';
      resumeBtn.textContent = zh ? '继续' : 'Resume';
      resumeBtn.addEventListener('click', () => {
        void handleTaskAction(task.id, 'resume');
      });
      actions.appendChild(resumeBtn);
    } else if (task.status === 'completed') {
      const openBtn = document.createElement('button');
      openBtn.type = 'button';
      openBtn.className = 'mini-btn';
      openBtn.textContent = zh ? '打开' : 'Open';
      openBtn.addEventListener('click', () => {
        void handleTaskAction(task.id, 'open');
      });
      actions.appendChild(openBtn);
    }

    const revealBtn = document.createElement('button');
    revealBtn.type = 'button';
    revealBtn.className = 'mini-btn';
    revealBtn.textContent = zh ? '目录' : 'Folder';
    revealBtn.addEventListener('click', () => {
      void handleTaskAction(task.id, 'reveal');
    });
    actions.appendChild(revealBtn);

    top.append(name, actions);

    const track = document.createElement('div');
    track.className = 'progress-track';
    const fill = document.createElement('div');
    const pct = Math.max(0, Math.min(100, Math.round(task.progress * 100)));
    const isIndeterminate = Boolean(task.indeterminate);
    fill.className =
      'progress-fill' +
      (task.status === 'completed'
        ? ' done'
        : task.status === 'failed'
          ? ' failed'
          : isIndeterminate
            ? ' active indeterminate'
            : task.status === 'downloading' || task.status === 'probing'
              ? ' active'
              : '');
    if (!isIndeterminate) {
      fill.style.width = `${task.status === 'completed' ? 100 : pct}%`;
    }
    track.appendChild(fill);

    const meta = document.createElement('div');
    meta.className = 'task-meta';
    const left = document.createElement('span');
    const downloaded = formatBytes(task.downloaded_bytes);
    const total = task.total_size ? formatBytes(task.total_size) : '--';
    if (task.status === 'completed') {
      left.textContent = total;
    } else if (task.status_detail && task.downloaded_bytes === 0 && !task.total_size) {
      left.textContent = task.status_detail;
    } else if (!task.total_size && task.downloaded_bytes > 0) {
      left.textContent = task.status_detail ? `${downloaded} · ${task.status_detail}` : downloaded;
    } else if (task.status_detail) {
      left.textContent = `${downloaded} / ${total} · ${task.status_detail}`;
    } else {
      left.textContent = `${downloaded} / ${total}`;
    }
    const right = document.createElement('span');
    right.textContent = formatTaskStatusText(task);
    meta.append(left, right);

    li.append(top, track, meta);
    elTaskList.appendChild(li);
  }
}

function renderStatus(status: PopupStatusResponse): void {
  currentStatus = status;

  elStatusPill.classList.remove('online', 'offline', 'warn');
  if (!status.online) {
    elStatusPill.classList.add('offline');
    elStatusLabel.textContent = t('statusOffline');
    elTotalSpeed.classList.add('hidden');
  } else if (status.authRequired) {
    elStatusPill.classList.add('warn');
    elStatusLabel.textContent = t('statusAuthRequired');
    elTotalSpeed.classList.add('hidden');
  } else {
    elStatusPill.classList.add('online');
    elStatusLabel.textContent = t('statusOnline');
    const bps = status.health?.total_speed_bps ?? 0;
    if (bps > 0) {
      elTotalSpeed.textContent = `↓ ${formatSpeed(bps)}`;
      elTotalSpeed.classList.remove('hidden');
    } else {
      elTotalSpeed.classList.add('hidden');
    }
  }

  elToggleIntercept.checked = status.settings.enabled;

  const mediaCount = status.sniffedMedia?.length ?? 0;
  if (status.isCurrentVideoPage || mediaCount > 0) {
    btnDownloadVideo.classList.remove('hidden');
  } else {
    btnDownloadVideo.classList.add('hidden');
  }

  if (mediaCount > 0) {
    elMediaBannerText.textContent = t('sniffedBanner', String(mediaCount));
    elMediaBanner.classList.remove('hidden');
  } else {
    elMediaBanner.classList.add('hidden');
  }

  if (status.currentHost) {
    elSiteRow.classList.remove('hidden');
    elSiteHost.textContent = status.currentHost;
    const excluded = isHostExcluded(status.currentHost, status.settings.excludedDomains);
    btnToggleSite.textContent = excluded ? t('siteResume') : t('sitePause');
    btnToggleSite.classList.toggle('excluded', excluded);
  } else {
    elSiteRow.classList.add('hidden');
  }

  if (!status.online) {
    elOfflineCard.classList.remove('hidden');
    elEmptyTasks.classList.add('hidden');
    elTaskList.classList.add('hidden');
    elTaskCounter.textContent = '';
    return;
  }

  elOfflineCard.classList.add('hidden');
  const activeCount = status.health?.active_count ?? 0;
  elTaskCounter.textContent =
    activeCount > 0 ? (zh ? `${activeCount} 个进行中` : `${activeCount} active`) : '';

  if (status.tasks.length === 0) {
    elEmptyTasks.classList.remove('hidden');
    elTaskList.classList.add('hidden');
  } else {
    elEmptyTasks.classList.add('hidden');
    elTaskList.classList.remove('hidden');
    renderTasks(status.tasks);
  }
}

async function refreshStatus(): Promise<void> {
  try {
    const status = await sendMsg<PopupStatusResponse>({ type: 'GET_STATUS' });
    renderStatus(status);
  } catch {
    // Ignore transient wakeup errors
  }
}

async function handleTaskAction(
  id: number,
  action: 'pause' | 'resume' | 'cancel' | 'reveal' | 'open',
): Promise<void> {
  const res = await sendMsg<{ ok: boolean }>({ type: 'TASK_ACTION', id, action });
  if (action === 'open' && !res?.ok) {
    showFeedback(zh ? '文件不存在或已移动' : 'File not found or moved', true);
  }
  await refreshStatus();
}

async function handleQuickSend(): Promise<void> {
  const raw = elQuickUrl.value.trim();
  if (!raw || !isSupportedDownloadUrl(raw)) {
    showFeedback(
      zh ? '请输入有效的 http(s)://、magnet:? 或 thunder:// 链接' : 'Please enter a valid download URL',
      true,
    );
    return;
  }

  btnSendUrl.disabled = true;
  try {
    const res = await sendMsg<{ online: boolean; ok: boolean; errors: string[] }>({
      type: 'ADD_DOWNLOADS',
      items: [{ url: raw }],
    });
    if (res.ok) {
      elQuickUrl.value = '';
      showFeedback(t('notifySentTitle'));
      await refreshStatus();
    } else if (!res.online) {
      showFeedback(t('notifyOfflineBody'), true);
    } else {
      showFeedback(res.errors[0] || 'Failed', true);
    }
  } finally {
    btnSendUrl.disabled = false;
  }
}

// ---------- Page Resource Grabber ----------

function getFilteredResources(): GrabbedResource[] {
  if (activeCategory === 'all') return grabbedAll;
  return grabbedAll.filter((r) => r.category === activeCategory);
}

function renderGrabber(): void {
  const catOrder: Array<{ id: ResourceCategory | 'all'; label: string }> = [
    { id: 'all', label: t('catAll') },
    { id: 'archive', label: t('catArchive') },
    { id: 'installer', label: t('catInstaller') },
    { id: 'video', label: t('catVideo') },
    { id: 'torrent', label: t('catTorrent') },
    { id: 'document', label: t('catDocument') },
    { id: 'image', label: t('catImage') },
  ];

  elGrabberCats.replaceChildren();
  for (const cat of catOrder) {
    const count =
      cat.id === 'all'
        ? grabbedAll.length
        : grabbedAll.filter((r) => r.category === cat.id).length;
    if (cat.id !== 'all' && count === 0) continue;

    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = `cat-pill${activeCategory === cat.id ? ' active' : ''}`;
    btn.textContent = `${cat.label} (${count})`;
    btn.addEventListener('click', () => {
      activeCategory = cat.id;
      renderGrabber();
    });
    elGrabberCats.appendChild(btn);
  }

  const list = getFilteredResources();
  elGrabberList.replaceChildren();
  if (list.length === 0) {
    elGrabberEmpty.classList.remove('hidden');
  } else {
    elGrabberEmpty.classList.add('hidden');
    for (const res of list) {
      const li = document.createElement('li');
      const label = document.createElement('label');
      label.className = 'grabber-row';

      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = selectedUrls.has(res.url);
      cb.addEventListener('change', () => {
        if (cb.checked) selectedUrls.add(res.url);
        else selectedUrls.delete(res.url);
        updateGrabberButton();
      });

      const name = document.createElement('span');
      name.className = 'grabber-name';
      name.textContent = res.filename;
      name.title = res.url;

      const ext = document.createElement('span');
      ext.className = 'grabber-ext';
      ext.textContent = res.audioUrl ? `${res.ext}+A` : res.ext;

      if (res.sizeBytes && res.sizeBytes > 0) {
        const sz = document.createElement('span');
        sz.className = 'grabber-size';
        sz.textContent = formatBytes(res.sizeBytes);
        label.append(cb, name, sz, ext);
      } else {
        label.append(cb, name, ext);
      }
      li.appendChild(label);
      elGrabberList.appendChild(li);
    }
  }
  updateGrabberButton();
}

function updateGrabberButton(): void {
  const count = selectedUrls.size;
  btnGrabberDownload.disabled = count === 0;
  btnGrabberDownload.textContent = t('grabberDownloadSelected', String(count));
}

async function openGrabber(initialCategory: ResourceCategory | 'all' = 'all'): Promise<void> {
  const dedup = new Map<string, GrabbedResource>();

  // 1. Seed with live network-sniffed media streams captured for the active tab (with real sizes!).
  const sniffedList = currentStatus?.sniffedMedia ?? [];
  const pairedAudioUrls = new Set<string>();
  const videoEntries: GrabbedResource[] = [];
  for (const m of sniffedList) {
    if (m.trackKind === 'audio') continue;
    const pairedAudio =
      m.trackKind === 'video' ? findMatchingAudioTrack(m, sniffedList) : null;
    if (pairedAudio) {
      pairedAudioUrls.add(pairedAudio.url);
    }
    videoEntries.push({
      url: m.url,
      ...(pairedAudio ? { audioUrl: pairedAudio.url } : {}),
      filename: m.filename,
      ext: m.ext,
      category: 'video',
      sizeBytes: m.sizeBytes,
      source: 'network',
      trackKind: m.trackKind,
    });
  }
  for (const v of videoEntries) {
    dedup.set(v.url, v);
  }
  // Keep standalone audio tracks that were NOT already paired with a video stream.
  for (const m of sniffedList) {
    if (m.trackKind === 'audio' && !pairedAudioUrls.has(m.url)) {
      dedup.set(m.url, {
        url: m.url,
        filename: m.filename,
        ext: m.ext,
        category: 'video',
        sizeBytes: m.sizeBytes,
        source: 'network',
        trackKind: m.trackKind,
      });
    }
  }

  // 2. Supplement with DOM-scanned links/media from the active tab when accessible.
  try {
    const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
    if (tab?.id) {
      grabbedPageUrl = tab.url ?? '';
      const injected = await browser.scripting.executeScript({
        target: { tabId: tab.id },
        func: () => {
          const urls = new Set<string>();
          for (const a of document.querySelectorAll('a[href]')) {
            const href = (a as HTMLAnchorElement).href;
            if (href) urls.add(href);
          }
          for (const media of document.querySelectorAll('video[src], audio[src], source[src], img[src]')) {
            const src = (media as HTMLMediaElement | HTMLImageElement).src;
            if (src) urls.add(src);
          }
          return Array.from(urls);
        },
      });
      const rawUrls = (injected?.[0]?.result as string[] | undefined) ?? [];
      for (const raw of rawUrls) {
        const classified = classifyGrabbedUrl(raw);
        if (classified && !dedup.has(classified.url)) {
          dedup.set(classified.url, { ...classified, source: 'dom' });
        }
      }
    }
  } catch {
    if (dedup.size === 0) {
      showFeedback(
        zh ? '当前系统页面不支持抓取资源' : 'Cannot scan resources on this browser page',
        true,
      );
      return;
    }
  }

  grabbedAll = Array.from(dedup.values());
  activeCategory = initialCategory;
  if (initialCategory === 'video') {
    const best = pickBestSniffedMedia(currentStatus?.sniffedMedia ?? []);
    if (best && dedup.has(best.url)) {
      selectedUrls = new Set([best.url]);
    } else {
      selectedUrls = new Set(grabbedAll.filter((r) => r.category === 'video').slice(0, 1).map((r) => r.url));
    }
  } else {
    selectedUrls = new Set(
      grabbedAll.filter((r) => r.category !== 'image').map((r) => r.url),
    );
  }
  elMainView.classList.add('hidden');
  elGrabberView.classList.remove('hidden');
  renderGrabber();
}

async function launchDesktopApp(): Promise<void> {
  if (currentStatus?.online) {
    void sendMsg({ type: 'SHOW_DESKTOP_WINDOW' });
    return;
  }
  btnLaunchApp.disabled = true;
  btnLaunchApp.textContent = zh ? '正在启动...' : 'Launching...';

  // Wake desktop app via registered boltdl:// custom URL scheme
  const link = document.createElement('a');
  link.href = 'boltdl://open';
  link.click();

  const deadline = Date.now() + 4500;
  let connected = false;
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, 300));
    const check = await sendMsg<{ online: boolean }>({ type: 'CHECK_BRIDGE_ONLINE' });
    if (check?.online) {
      connected = true;
      break;
    }
  }

  btnLaunchApp.disabled = false;
  btnLaunchApp.textContent = t('btnLaunchApp');
  await refreshStatus();

  if (!connected) {
    showFeedback(
      zh
        ? '未能启动 BoltDL，请确认已安装桌面端并允许打开 boltdl://，或手动启动。'
        : 'Could not launch BoltDL. Make sure the desktop app is installed, or launch it manually.',
      true,
    );
  }
}

// ---------- Event Wiring ----------

elToggleIntercept.addEventListener('change', () => {
  void (async () => {
    await sendMsg({ type: 'UPDATE_SETTINGS', patch: { enabled: elToggleIntercept.checked } });
    await refreshStatus();
  })();
});

btnToggleSite.addEventListener('click', () => {
  const host = currentStatus?.currentHost;
  if (!host) return;
  void (async () => {
    await sendMsg({ type: 'TOGGLE_SITE_EXCLUSION', host });
    await refreshStatus();
  })();
});

btnSendUrl.addEventListener('click', () => {
  void handleQuickSend();
});

elQuickUrl.addEventListener('keydown', (e) => {
  if (e.key === 'Enter') {
    void handleQuickSend();
  }
});

btnGrabPage.addEventListener('click', () => {
  void openGrabber('all');
});

btnOpenMedia.addEventListener('click', () => {
  void openGrabber('video');
});

btnDownloadVideo.addEventListener('click', () => {
  void (async () => {
    const sniffedVideos = (currentStatus?.sniffedMedia ?? []).filter(
      (m) => m.trackKind !== 'audio',
    );
    if (sniffedVideos.length >= 2) {
      await openGrabber('video');
      return;
    }

    btnDownloadVideo.disabled = true;
    try {
      const res = await sendMsg<{ online: boolean; ok: boolean; errors?: string[] }>({
        type: 'DOWNLOAD_CURRENT_VIDEO',
      });
      if (res.ok) {
        showFeedback(t('notifySentTitle'));
        await refreshStatus();
      } else if (!res.online) {
        showFeedback(t('notifyOfflineBody'), true);
      } else {
        showFeedback(res.errors?.[0] || 'Failed', true);
      }
    } finally {
      btnDownloadVideo.disabled = false;
    }
  })();
});

btnLaunchApp.addEventListener('click', () => {
  void launchDesktopApp();
});

btnGrabberBack.addEventListener('click', () => {
  elGrabberView.classList.add('hidden');
  elMainView.classList.remove('hidden');
});

btnGrabberSelectAll.addEventListener('click', () => {
  const visible = getFilteredResources();
  const allSelected = visible.every((r) => selectedUrls.has(r.url));
  for (const r of visible) {
    if (allSelected) selectedUrls.delete(r.url);
    else selectedUrls.add(r.url);
  }
  renderGrabber();
});

btnGrabberDownload.addEventListener('click', () => {
  if (selectedUrls.size === 0) return;
  void (async () => {
    btnGrabberDownload.disabled = true;
    const byUrl = new Map(grabbedAll.map((r) => [r.url, r]));
    const items = Array.from(selectedUrls).map((url) => {
      const meta = byUrl.get(url);
      const extLower = (meta?.ext ?? '').toLowerCase();
      const isPlaylist = extLower === 'm3u8' || extLower === 'mpd';
      const media_mode =
        meta?.source === 'network'
          ? ((isPlaylist ? 'force_media' : 'force_http') as 'force_media' | 'force_http')
          : undefined;
      return {
        url,
        ...(meta?.audioUrl ? { audio_url: meta.audioUrl } : {}),
        filename: meta?.filename || undefined,
        referrer: grabbedPageUrl || undefined,
        ...(media_mode ? { media_mode } : {}),
      };
    });
    const res = await sendMsg<{ online: boolean; ok: boolean; count: number }>({
      type: 'ADD_DOWNLOADS',
      items,
    });
    elGrabberView.classList.add('hidden');
    elMainView.classList.remove('hidden');
    if (res.ok) {
      showFeedback(t('notifySentBatch', String(res.count)));
      await refreshStatus();
    } else if (!res.online) {
      showFeedback(t('notifyOfflineBody'), true);
    }
  })();
});

btnOpenApp.addEventListener('click', () => {
  void launchDesktopApp();
});

btnOpenOptions.addEventListener('click', () => {
  void browser.runtime.openOptionsPage();
});

applyStaticLabels();
void refreshStatus();
pollTimer = window.setInterval(() => {
  if (!elMainView.classList.contains('hidden')) {
    void refreshStatus();
  }
}, 1200);

window.addEventListener('unload', () => {
  if (pollTimer !== null) {
    clearInterval(pollTimer);
  }
});
