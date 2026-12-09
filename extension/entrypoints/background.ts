import { browser, type Browser } from 'wxt/browser';
import {
  checkPortHealth,
  discoverBridge,
  fetchTasks,
  requestShowDesktopWindow,
  sendDownloads,
  sendTaskAction,
} from '../lib/api';
import { t } from '../lib/format';
import {
  extractFilenameBasename,
  extractHostname,
  extractLinksFromSelection,
  isHostExcluded,
  isSupportedDownloadUrl,
  pickIncognitoCookieStoreId,
  resolveDownloadFileSize,
  shouldInterceptDownload,
} from '../lib/interceptor';
import {
  cleanPageTitle,
  detectSniffedMedia,
  findMatchingAudioTrack,
  isStreamOrVideoUrl,
  normalizeVideoPageUrl,
  pickBestSniffedMedia,
} from '../lib/media';
import {
  clearTabMedia,
  getSettings,
  getTabMedia,
  isAltBypassActive,
  recordTabMedia,
  saveSettings,
  setAltBypassWindow,
} from '../lib/storage';
import type {
  DownloadItemPayload,
  EphemeralCookiePayload,
  PendingWakeupInfo,
  PopupStatusResponse,
  RuntimeMessage,
} from '../lib/types';

interface RequestMeta {
  method: string;
  headers: Array<[string, string]>;
  ts: number;
}

const REQUEST_CACHE_MAX = 80;
const REQUEST_CACHE_TTL_MS = 30_000;
const CTX_LINK = 'boltdl-download-link';
const CTX_MEDIA = 'boltdl-download-media';
const CTX_SELECTION = 'boltdl-download-selection';

// Ephemeral short-TTL cache strictly for bridging webRequest headers -> downloads event within seconds.
// Durable settings and state are always stored in browser.storage.local / browser.storage.session.
const recentRequests = new Map<string, RequestMeta>();

interface PendingWakeupEntry {
  info: PendingWakeupInfo;
  windowId: number | null;
  resolve: (action: 'boltdl' | 'browser') => void;
  timer: ReturnType<typeof setTimeout>;
}

const pendingWakeups = new Map<string, PendingWakeupEntry>();

function resolvePendingWakeup(reqId: string, action: 'boltdl' | 'browser'): void {
  const entry = pendingWakeups.get(reqId);
  if (!entry) return;
  pendingWakeups.delete(reqId);
  clearTimeout(entry.timer);
  entry.resolve(action);
}

async function promptUserToLaunchBolt(info: PendingWakeupInfo): Promise<'boltdl' | 'browser'> {
  return await new Promise<'boltdl' | 'browser'>((resolve) => {
    const timer = setTimeout(() => {
      resolvePendingWakeup(info.reqId, 'browser');
    }, 60_000);

    const entry: PendingWakeupEntry = {
      info,
      windowId: null,
      resolve,
      timer,
    };
    pendingWakeups.set(info.reqId, entry);

    void (async () => {
      try {
        const width = 420;
        const height = 264;
        let left: number | undefined;
        let top: number | undefined;
        try {
          const parent = await browser.windows.getLastFocused();
          if (
            typeof parent.left === 'number' &&
            typeof parent.top === 'number' &&
            typeof parent.width === 'number' &&
            typeof parent.height === 'number'
          ) {
            left = Math.round(parent.left + (parent.width - width) / 2);
            top = Math.round(parent.top + (parent.height - height) / 2);
          }
        } catch {
          // Fallback to browser default window placement
        }

        const win = await browser.windows.create({
          url: browser.runtime.getURL(`/wakeup.html?reqId=${encodeURIComponent(info.reqId)}`),
          type: 'popup',
          width,
          height,
          ...(typeof left === 'number' ? { left } : {}),
          ...(typeof top === 'number' ? { top } : {}),
          focused: true,
        });
        entry.windowId = win?.id ?? null;
      } catch {
        resolvePendingWakeup(info.reqId, 'browser');
      }
    })();
  });
}

function pruneRequestCache(now: number): void {
  for (const [key, entry] of recentRequests) {
    if (now - entry.ts > REQUEST_CACHE_TTL_MS) {
      recentRequests.delete(key);
    }
  }
  while (recentRequests.size > REQUEST_CACHE_MAX) {
    const oldest = recentRequests.keys().next().value;
    if (oldest === undefined) break;
    recentRequests.delete(oldest);
  }
}

function recordRequestMeta(
  url: string,
  method: string,
  rawHeaders?: Browser.webRequest.HttpHeader[],
): void {
  const now = Date.now();
  pruneRequestCache(now);

  const kept: Array<[string, string]> = [];
  if (rawHeaders) {
    for (const h of rawHeaders) {
      const lower = h.name.toLowerCase();
      if (
        (lower === 'referer' || lower === 'authorization' || lower === 'user-agent') &&
        h.value
      ) {
        kept.push([h.name, h.value]);
      }
    }
  }

  recentRequests.set(url, {
    method: method.toUpperCase(),
    headers: kept,
    ts: now,
  });
}

function lookupRequestMeta(url: string, fallbackUrl?: string): RequestMeta | undefined {
  const now = Date.now();
  pruneRequestCache(now);
  return recentRequests.get(url) ?? (fallbackUrl ? recentRequests.get(fallbackUrl) : undefined);
}

async function collectEphemeralCookies(
  url: string,
  incognito = false,
  explicitCookieStoreId?: string,
): Promise<EphemeralCookiePayload[]> {
  try {
    if (!url.startsWith('http://') && !url.startsWith('https://')) {
      return [];
    }
    let storeId = explicitCookieStoreId;
    if (!storeId && incognito && browser.cookies?.getAllCookieStores) {
      const stores = await browser.cookies.getAllCookieStores();
      storeId = pickIncognitoCookieStoreId(stores);
      if (!storeId) return [];
    }
    const cookies = await browser.cookies.getAll(storeId ? { url, storeId } : { url });
    if (!cookies || cookies.length === 0) return [];
    return cookies.map((c) => ({
      domain: c.domain,
      host_only: Boolean(c.hostOnly),
      path: c.path || '/',
      secure: Boolean(c.secure),
      http_only: Boolean(c.httpOnly),
      expiration_date: typeof c.expirationDate === 'number' ? c.expirationDate : null,
      name: c.name,
      value: c.value,
    }));
  } catch {
    return [];
  }
}

async function resolveCookieHeader(
  url: string,
  incognito = false,
  explicitCookieStoreId?: string,
): Promise<string | null> {
  try {
    if (!url.startsWith('http://') && !url.startsWith('https://')) {
      return null;
    }
    let storeId = explicitCookieStoreId;
    if (!storeId && incognito && browser.cookies?.getAllCookieStores) {
      const stores = await browser.cookies.getAllCookieStores();
      storeId = pickIncognitoCookieStoreId(stores);
      if (!storeId) {
        return null;
      }
    }
    const cookies = await browser.cookies.getAll(storeId ? { url, storeId } : { url });
    if (!cookies || cookies.length === 0) return null;
    return cookies.map((c) => `${c.name}=${c.value}`).join('; ');
  } catch {
    return null;
  }
}

async function buildAuthenticatedHeaders(
  url: string,
  referrer?: string,
  cachedMeta?: RequestMeta,
  incognito = false,
  cookieStoreId?: string,
): Promise<Array<[string, string]>> {
  const headers: Array<[string, string]> = [];
  const hasHeader = (name: string) =>
    headers.some(([k]) => k.toLowerCase() === name.toLowerCase());

  if (cachedMeta) {
    for (const [k, v] of cachedMeta.headers) {
      if (!hasHeader(k) && v.trim()) {
        headers.push([k, v]);
      }
    }
  }

  if (referrer && referrer.trim() && !hasHeader('referer')) {
    headers.push(['Referer', referrer.trim()]);
  }

  if (!hasHeader('user-agent') && typeof navigator !== 'undefined' && navigator.userAgent) {
    headers.push(['User-Agent', navigator.userAgent]);
  }

  const cookieVal = await resolveCookieHeader(url, incognito, cookieStoreId);
  if (cookieVal && !hasHeader('cookie')) {
    headers.push(['Cookie', cookieVal]);
  }

  return headers;
}

async function showNotification(title: string, message: string, force = false): Promise<void> {
  const settings = await getSettings();
  if (!force && !settings.showNotifications) return;
  try {
    const iconUrl = browser.runtime.getURL('/icons/icon-128.png');
    await browser.notifications.create(`boltdl-${Date.now()}`, {
      type: 'basic',
      iconUrl,
      title,
      message,
    });
  } catch {
    // Notifications may be disabled at OS level
  }
}

async function flashBadge(text: string, color: string): Promise<void> {
  try {
    const actionApi =
      browser.action ??
      (browser as unknown as { browserAction?: typeof browser.action }).browserAction;
    if (!actionApi) return;
    await actionApi.setBadgeBackgroundColor({ color });
    await actionApi.setBadgeText({ text });
    setTimeout(() => {
      void actionApi.setBadgeText({ text: '' });
    }, 1800);
  } catch {
    // Ignore if action badge is unavailable
  }
}

async function setupContextMenus(): Promise<void> {
  try {
    await browser.contextMenus.removeAll();
    browser.contextMenus.create({
      id: CTX_LINK,
      title: t('ctxDownloadLink'),
      contexts: ['link'],
    });
    browser.contextMenus.create({
      id: CTX_MEDIA,
      title: t('ctxDownloadMedia'),
      contexts: ['image', 'video', 'audio'],
    });
    browser.contextMenus.create({
      id: CTX_SELECTION,
      title: t('ctxDownloadSelection'),
      contexts: ['selection'],
    });
  } catch {
    // Context menu registration errors are non-fatal
  }
}

async function pushItemsToBolt(
  items: DownloadItemPayload[],
  options: {
    openWindow?: boolean;
    notifyOnOffline?: boolean;
    incognito?: boolean;
    cookieStoreId?: string;
  } = {},
): Promise<{ online: boolean; ok: boolean; count: number; errors: string[] }> {
  const settings = await getSettings();
  const enriched: DownloadItemPayload[] = [];
  for (const item of items) {
    const headers =
      item.headers && item.headers.length > 0
        ? item.headers
        : await buildAuthenticatedHeaders(
            item.url,
            item.referrer,
            lookupRequestMeta(item.url),
            options.incognito ?? false,
            options.cookieStoreId,
          );
    const needsMediaCookies =
      item.media_mode === 'force_media' || isStreamOrVideoUrl(item.url);
    const cookies =
      item.cookies && item.cookies.length > 0
        ? item.cookies
        : needsMediaCookies
          ? await collectEphemeralCookies(
              item.referrer || item.url,
              options.incognito ?? false,
              options.cookieStoreId,
            )
          : undefined;
    enriched.push({
      ...item,
      headers,
      ...(cookies && cookies.length > 0 ? { cookies } : {}),
    });
  }

  const res = await sendDownloads(
    settings.port,
    settings.token,
    enriched,
    options.openWindow ?? settings.openWindowOnAdd,
  );

  if (!res.online) {
    if (options.notifyOnOffline) {
      await flashBadge('!', '#D97706');
      await showNotification(t('notifyOfflineTitle'), t('notifyOfflineBody'), true);
    }
    return { online: false, ok: false, count: 0, errors: ['BoltDL offline'] };
  }

  if (res.response?.ok && res.response.task_ids.length > 0) {
    const count = res.response.task_ids.length;
    await flashBadge(count > 1 ? `+${count}` : '✓', '#0F6FFF');
    const firstLabel =
      items[0]?.filename ||
      items[0]?.url.split(/[?#]/)[0].split('/').pop() ||
      items[0]?.url ||
      'file';
    const msg =
      count === 1 ? t('notifySentSingle', firstLabel) : t('notifySentBatch', String(count));
    await showNotification(t('notifySentTitle'), msg);
    return { online: true, ok: true, count, errors: res.response.errors ?? [] };
  }

  return {
    online: true,
    ok: false,
    count: 0,
    errors: res.response?.errors ?? ['Failed to add download'],
  };
}

async function tryInterceptDownloadItem(
  item: Browser.downloads.DownloadItem,
  pauseWhilePrompting = false,
): Promise<boolean> {
  // Ignore downloads initiated by extensions themselves to prevent loops
  if (item.byExtensionId) {
    return false;
  }

  if (item.state === 'complete' || item.state === 'interrupted') {
    return false;
  }

  // Respect temporary Alt/Option-click bypass so user can drop down to browser-native download on demand.
  if (await isAltBypassActive()) {
    return false;
  }

  const targetUrl = item.finalUrl || item.url;
  if (!targetUrl) return false;

  const settings = await getSettings();
  const meta = lookupRequestMeta(targetUrl, item.url);
  const basename = extractFilenameBasename(item.filename);
  const fileSize = resolveDownloadFileSize(item.fileSize, item.totalBytes);
  const decision = shouldInterceptDownload(
    {
      url: targetUrl,
      filename: basename,
      referrer: item.referrer,
      fileSize,
      mime: item.mime,
      httpMethod: meta?.method,
    },
    settings,
  );

  if (!decision.intercept) {
    return false;
  }

  const cookieStoreId = (item as { cookieStoreId?: string }).cookieStoreId;
  const headers = await buildAuthenticatedHeaders(
    targetUrl,
    item.referrer,
    meta,
    Boolean(item.incognito),
    cookieStoreId,
  );

  const payload: DownloadItemPayload = {
    url: targetUrl,
    filename: basename,
    referrer: item.referrer || undefined,
    headers,
  };

  let res = await sendDownloads(
    settings.port,
    settings.token,
    [payload],
    settings.openWindowOnAdd,
  );

  // If BoltDL is offline, optionally prompt user to launch it; declining seamlessly falls back to browser.
  if (!res.online && settings.promptLaunchWhenOffline) {
    if (pauseWhilePrompting) {
      try {
        await browser.downloads.pause(item.id);
      } catch {
        // Ignore if download cannot be paused
      }
    }

    const reqId = `wk-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const displayName = basename || targetUrl.split(/[?#]/)[0].split('/').pop() || targetUrl;
    const choice = await promptUserToLaunchBolt({
      reqId,
      filename: displayName,
      url: targetUrl,
      fileSize: fileSize >= 0 ? fileSize : null,
    });

    if (choice === 'boltdl') {
      res = await sendDownloads(
        settings.port,
        settings.token,
        [payload],
        settings.openWindowOnAdd,
      );
    }

    if (!res.online || !res.response?.ok || res.response.task_ids.length === 0) {
      if (pauseWhilePrompting) {
        try {
          await browser.downloads.resume(item.id);
        } catch {
          // Ignore
        }
      }
      return false;
    }
  }

  // Critical UX guarantee: ONLY cancel browser's download AFTER BoltDL confirms task creation!
  // If BoltDL is offline or rejects the URL, browser seamlessly proceeds with the native download.
  if (!res.online || !res.response?.ok || res.response.task_ids.length === 0) {
    return false;
  }

  try {
    await browser.downloads.cancel(item.id);
  } catch {
    // Download may have already finished or been cancelled
  }
  try {
    await browser.downloads.erase({ id: item.id });
  } catch {
    // Download entry may have already been removed
  }

  await flashBadge('✓', '#0F6FFF');
  const label = basename || targetUrl.split(/[?#]/)[0].split('/').pop() || 'file';
  await showNotification(t('notifySentTitle'), t('notifySentSingle', label));
  return true;
}

interface ActiveDomVideoInfo {
  hasVideo: boolean;
  directUrl: string | null;
  caption: string | null;
}

async function inspectActiveTabVideo(tabId: number): Promise<ActiveDomVideoInfo | null> {
  if (tabId < 0 || !browser.scripting?.executeScript) return null;
  try {
    const injected = await browser.scripting.executeScript({
      target: { tabId },
      func: () => {
        const vw = window.innerWidth || 1280;
        const vh = window.innerHeight || 720;
        const videos = Array.from(document.querySelectorAll('video'));
        let bestVideo: HTMLVideoElement | null = null;
        let bestScore = -1;

        for (const v of videos) {
          const rect = v.getBoundingClientRect();
          const visW = Math.max(0, Math.min(rect.right, vw) - Math.max(rect.left, 0));
          const visH = Math.max(0, Math.min(rect.bottom, vh) - Math.max(rect.top, 0));
          const area = visW * visH;
          if (area <= 0) continue;
          const playingBonus = !v.paused && !v.ended && v.readyState >= 2 ? 10_000_000 : 0;
          const hasSrcBonus = v.currentSrc || v.src ? 100_000 : 0;
          const score = playingBonus + hasSrcBonus + area;
          if (score > bestScore) {
            bestScore = score;
            bestVideo = v;
          }
        }

        let directUrl: string | null = null;
        let caption: string | null = null;

        if (bestVideo) {
          const candSrc =
            bestVideo.currentSrc ||
            bestVideo.src ||
            bestVideo.querySelector('source[src]')?.getAttribute('src') ||
            '';
          if (candSrc.startsWith('http://') || candSrc.startsWith('https://')) {
            directUrl = candSrc;
          }

          // Walk up a few ancestors around the active video to locate a nearby heading/caption.
          let node: HTMLElement | null = bestVideo.parentElement;
          for (let depth = 0; depth < 8 && node; depth += 1) {
            if (!caption) {
              const desc = node.querySelector<HTMLElement>(
                '[data-e2e="video-desc"], [data-e2e="browse-video-desc"], [data-e2e="video-title"], h1, h2',
              );
              const txt = desc?.innerText?.trim();
              if (txt && txt.length >= 2) {
                caption = txt.replace(/\s+/g, ' ').slice(0, 100);
              }
            }
            node = node.parentElement;
          }
          if (!caption) {
            const label =
              bestVideo.getAttribute('title')?.trim() ||
              bestVideo.getAttribute('aria-label')?.trim() ||
              document.querySelector('meta[property="og:title"]')?.getAttribute('content')?.trim() ||
              '';
            if (label.length >= 2) {
              caption = label.replace(/\s+/g, ' ').slice(0, 100);
            }
          }
        }

        return { hasVideo: videos.length > 0, directUrl, caption };
      },
    });
    return (injected?.[0]?.result as ActiveDomVideoInfo | undefined) ?? null;
  } catch {
    return null;
  }
}

async function getActiveTabInfo(): Promise<{
  tabId: number;
  host: string | null;
  url: string | null;
  title: string | null;
  incognito: boolean;
  cookieStoreId?: string;
}> {
  try {
    const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
    return {
      tabId: tab?.id ?? -1,
      host: extractHostname(tab?.url),
      url: tab?.url ?? null,
      title: tab?.title ?? null,
      incognito: Boolean(tab?.incognito),
      cookieStoreId: (tab as { cookieStoreId?: string } | undefined)?.cookieStoreId,
    };
  } catch {
    return { tabId: -1, host: null, url: null, title: null, incognito: false };
  }
}

async function handleGetStatus(): Promise<PopupStatusResponse> {
  const [settings, tabInfo] = await Promise.all([getSettings(), getActiveTabInfo()]);
  const [discovered, sniffedMedia, domInfo] = await Promise.all([
    discoverBridge(settings.port, settings.token),
    getTabMedia(tabInfo.tabId),
    tabInfo.url && isSupportedDownloadUrl(tabInfo.url)
      ? inspectActiveTabVideo(tabInfo.tabId)
      : Promise.resolve(null),
  ]);
  const isCurrentVideoPage = Boolean(domInfo?.hasVideo || sniffedMedia.length > 0);
  if (!discovered) {
    return {
      online: false,
      authRequired: false,
      health: null,
      tasks: [],
      settings,
      activePort: null,
      currentHost: tabInfo.host,
      currentTabUrl: tabInfo.url,
      currentTabTitle: tabInfo.title,
      isCurrentVideoPage,
      sniffedMedia,
    };
  }

  if (discovered.health.auth_required) {
    return {
      online: true,
      authRequired: true,
      health: discovered.health,
      tasks: [],
      settings,
      activePort: discovered.port,
      currentHost: tabInfo.host,
      currentTabUrl: tabInfo.url,
      currentTabTitle: tabInfo.title,
      isCurrentVideoPage,
      sniffedMedia,
    };
  }

  const tasksResp = await fetchTasks(discovered.port, settings.token, 8);
  return {
    online: true,
    authRequired: false,
    health: discovered.health,
    tasks: tasksResp?.tasks ?? [],
    settings,
    activePort: discovered.port,
    currentHost: tabInfo.host,
    currentTabUrl: tabInfo.url,
    currentTabTitle: tabInfo.title,
    isCurrentVideoPage,
    sniffedMedia,
  };
}

export default defineBackground(() => {
  browser.runtime.onInstalled.addListener(() => {
    void setupContextMenus();
  });

  browser.runtime.onStartup.addListener(() => {
    void setupContextMenus();
  });

  // Passive read-only header & HTTP method observer (MV3 compliant, non-blocking).
  browser.webRequest.onBeforeSendHeaders.addListener(
    (details) => {
      if (!details.url.startsWith('http://127.0.0.1:')) {
        recordRequestMeta(details.url, details.method, details.requestHeaders);
      }
      return undefined;
    },
    { urls: ['http://*/*', 'https://*/*'] },
    ['requestHeaders'],
  );

  // Passive read-only media stream sniffer (captures real video/audio/HLS URLs & Content-Length).
  browser.webRequest.onResponseStarted.addListener(
    (details) => {
      const detected = detectSniffedMedia({
        url: details.url,
        tabId: details.tabId,
        statusCode: details.statusCode,
        responseHeaders: details.responseHeaders,
        pageUrl: details.initiator ?? (details as { documentUrl?: string }).documentUrl,
      });
      if (detected) {
        void recordTabMedia(detected);
      }
    },
    { urls: ['http://*/*', 'https://*/*'] },
    ['responseHeaders'],
  );

  browser.tabs.onRemoved.addListener((tabId) => {
    void clearTabMedia(tabId);
  });

  browser.tabs.onUpdated.addListener((tabId, changeInfo) => {
    if (changeInfo.status === 'loading' && changeInfo.url) {
      void clearTabMedia(tabId);
    }
  });

  // Closing the wakeup prompt window counts as declining -> immediately fall back to browser download.
  browser.windows.onRemoved.addListener((windowId) => {
    for (const [reqId, entry] of pendingWakeups) {
      if (entry.windowId === windowId) {
        resolvePendingWakeup(reqId, 'browser');
      }
    }
  });

  // Context menu handler with guaranteed visual/notification feedback.
  browser.contextMenus.onClicked.addListener((info, tab) => {
    void (async () => {
      const pageRef = info.pageUrl || tab?.url || undefined;
      const incognito = Boolean(tab?.incognito);
      const cookieStoreId = (tab as { cookieStoreId?: string } | undefined)?.cookieStoreId;

      if (info.menuItemId === CTX_LINK && info.linkUrl && isSupportedDownloadUrl(info.linkUrl)) {
        await pushItemsToBolt([{ url: info.linkUrl, referrer: pageRef }], {
          notifyOnOffline: true,
          incognito,
          cookieStoreId,
        });
        return;
      }

      if (info.menuItemId === CTX_MEDIA && info.srcUrl && isSupportedDownloadUrl(info.srcUrl)) {
        await pushItemsToBolt([{ url: info.srcUrl, referrer: pageRef }], {
          notifyOnOffline: true,
          incognito,
          cookieStoreId,
        });
        return;
      }

      if (info.menuItemId === CTX_SELECTION && info.selectionText) {
        const links = extractLinksFromSelection(info.selectionText);
        if (links.length === 0) {
          await showNotification(t('extName'), t('notifyInvalidSelection'), true);
          return;
        }
        await pushItemsToBolt(
          links.map((url) => ({ url, referrer: pageRef })),
          { notifyOnOffline: true, incognito, cookieStoreId },
        );
      }
    })();
  });

  // Download interception: Chromium uses onDeterminingFilename (finalUrl + filename already resolved);
  // Firefox falls back to downloads.onCreated.
  if (browser.downloads.onDeterminingFilename) {
    browser.downloads.onDeterminingFilename.addListener((item, suggest) => {
      void (async () => {
        try {
          const intercepted = await tryInterceptDownloadItem(item);
          if (!intercepted) {
            suggest();
          }
        } catch {
          suggest();
        }
      })();
      return true;
    });
  } else {
    browser.downloads.onCreated.addListener((item) => {
      void tryInterceptDownloadItem(item, true);
    });
  }

  // Message bus for Popup and Options pages.
  browser.runtime.onMessage.addListener((rawMsg: RuntimeMessage, _sender, sendResponse) => {
    void (async () => {
      try {
        switch (rawMsg.type) {
          case 'GET_STATUS': {
            sendResponse(await handleGetStatus());
            return;
          }
          case 'UPDATE_SETTINGS': {
            const next = await saveSettings(rawMsg.patch);
            sendResponse({ ok: true, settings: next });
            return;
          }
          case 'TOGGLE_SITE_EXCLUSION': {
            const settings = await getSettings();
            const host = rawMsg.host.trim().toLowerCase();
            if (!host) {
              sendResponse({ ok: false, settings });
              return;
            }
            const excluded = isHostExcluded(host, settings.excludedDomains);
            const nextDomains = excluded
              ? settings.excludedDomains.filter((d) => {
                  const norm = d.trim().toLowerCase().replace(/^\*\./, '').replace(/^\./, '');
                  return !(host === norm || host.endsWith(`.${norm}`));
                })
              : [...settings.excludedDomains, host];
            const next = await saveSettings({ excludedDomains: nextDomains });
            sendResponse({ ok: true, settings: next });
            return;
          }
          case 'ADD_DOWNLOADS': {
            const [tab] = await browser.tabs.query({ active: true, currentWindow: true });
            const cookieStoreId = (tab as { cookieStoreId?: string } | undefined)?.cookieStoreId;
            const res = await pushItemsToBolt(rawMsg.items, {
              openWindow: rawMsg.openWindow,
              notifyOnOffline: true,
              incognito: Boolean(tab?.incognito),
              cookieStoreId,
            });
            sendResponse(res);
            return;
          }
          case 'DOWNLOAD_CURRENT_VIDEO': {
            const tabInfo = await getActiveTabInfo();
            if (!tabInfo.url || !isSupportedDownloadUrl(tabInfo.url)) {
              sendResponse({ online: true, ok: false, count: 0, errors: ['No valid page URL'] });
              return;
            }
            const normalizedUrl = normalizeVideoPageUrl(tabInfo.url);
            const [domInfo, sniffed] = await Promise.all([
              inspectActiveTabVideo(tabInfo.tabId),
              getTabMedia(tabInfo.tabId),
            ]);
            const bestSniffed = pickBestSniffedMedia(sniffed);
            const titleCandidate = domInfo?.caption
              ? cleanPageTitle(domInfo.caption)
              : cleanPageTitle(tabInfo.title);

            let targetItem: DownloadItemPayload | null = null;
            if (domInfo?.directUrl && isSupportedDownloadUrl(domInfo.directUrl)) {
              const lowerPath = domInfo.directUrl.split(/[?#]/)[0].toLowerCase();
              const isPlaylist = lowerPath.endsWith('.m3u8') || lowerPath.endsWith('.mpd');
              const ext = isPlaylist ? (lowerPath.endsWith('.mpd') ? 'mpd' : 'm3u8') : 'mp4';
              const pairedAudio = !isPlaylist
                ? findMatchingAudioTrack(
                    {
                      url: domInfo.directUrl,
                      ext,
                      contentType: 'video/mp4',
                      capturedAt: Date.now(),
                    },
                    sniffed,
                  )
                : null;
              targetItem = {
                url: domInfo.directUrl,
                ...(pairedAudio && isSupportedDownloadUrl(pairedAudio.url)
                  ? { audio_url: pairedAudio.url }
                  : {}),
                filename: titleCandidate ? `${titleCandidate}.${ext}` : undefined,
                referrer: tabInfo.url,
                media_mode: isPlaylist ? 'force_media' : 'force_http',
              };
            } else if (bestSniffed && isSupportedDownloadUrl(bestSniffed.url)) {
              const extLower = bestSniffed.ext.toLowerCase();
              const isPlaylist = extLower === 'm3u8' || extLower === 'mpd';
              const ext = isPlaylist ? extLower : extLower || 'mp4';
              const pairedAudio = !isPlaylist
                ? findMatchingAudioTrack(bestSniffed, sniffed)
                : null;
              targetItem = {
                url: bestSniffed.url,
                ...(pairedAudio && isSupportedDownloadUrl(pairedAudio.url)
                  ? { audio_url: pairedAudio.url }
                  : {}),
                filename: titleCandidate
                  ? `${titleCandidate}.${ext}`
                  : bestSniffed.filename || undefined,
                referrer: tabInfo.url,
                media_mode: isPlaylist ? 'force_media' : 'force_http',
              };
            } else {
              // MSE/segmented player without a standalone direct file URL -> delegate page URL
              // with live ephemeral session cookies to the generic media engine (`yt-dlp`).
              const cleanTitle = cleanPageTitle(tabInfo.title);
              targetItem = {
                url: normalizedUrl,
                filename: cleanTitle ? `${cleanTitle}.mp4` : undefined,
                referrer: tabInfo.url,
                media_mode: 'force_media',
              };
            }

            const res = await pushItemsToBolt([targetItem], {
              notifyOnOffline: true,
              incognito: tabInfo.incognito,
              cookieStoreId: tabInfo.cookieStoreId,
            });
            sendResponse(res);
            return;
          }
          case 'TASK_ACTION': {
            const settings = await getSettings();
            const ok = await sendTaskAction(settings.port, settings.token, rawMsg.id, rawMsg.action);
            sendResponse({ ok });
            return;
          }
          case 'SHOW_DESKTOP_WINDOW': {
            const settings = await getSettings();
            const ok = await requestShowDesktopWindow(settings.port, settings.token);
            sendResponse({ ok });
            return;
          }
          case 'TEST_CONNECTION': {
            const health = await checkPortHealth(rawMsg.port, rawMsg.token, 500);
            if (health) {
              sendResponse({ ok: true, health, port: rawMsg.port });
              return;
            }
            const discovered = await discoverBridge(rawMsg.port, rawMsg.token);
            if (discovered) {
              sendResponse({ ok: true, health: discovered.health, port: discovered.port });
            } else {
              sendResponse({ ok: false, health: null, port: null });
            }
            return;
          }
          case 'SET_ALT_BYPASS': {
            await setAltBypassWindow(rawMsg.durationMs);
            sendResponse({ ok: true });
            return;
          }
          case 'CLEAR_SNIFFED_MEDIA': {
            const tabInfo = await getActiveTabInfo();
            await clearTabMedia(tabInfo.tabId);
            sendResponse({ ok: true });
            return;
          }
          case 'GET_WAKEUP_INFO': {
            const entry = pendingWakeups.get(rawMsg.reqId);
            sendResponse(entry ? entry.info : null);
            return;
          }
          case 'CHECK_BRIDGE_ONLINE': {
            const settings = await getSettings();
            const discovered = await discoverBridge(settings.port, settings.token);
            sendResponse({ online: Boolean(discovered && !discovered.health.auth_required) });
            return;
          }
          case 'WAKEUP_DECISION': {
            resolvePendingWakeup(rawMsg.reqId, rawMsg.action);
            sendResponse({ ok: true });
            return;
          }
        }
        sendResponse({ ok: false, error: 'Unknown message' });
      } catch (err) {
        sendResponse({ ok: false, error: String(err) });
      }
    })();
    return true;
  });
});
