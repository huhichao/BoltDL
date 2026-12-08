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
  extractHostname,
  extractLinksFromSelection,
  isHostExcluded,
  isSupportedDownloadUrl,
  shouldInterceptDownload,
} from '../lib/interceptor';
import { detectSniffedMedia } from '../lib/media';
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
// Durable settings and state are always stored in chrome.storage.local / chrome.storage.session.
const recentRequests = new Map<string, RequestMeta>();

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
  rawHeaders?: chrome.webRequest.HttpHeader[],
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

async function resolveCookieHeader(url: string, incognito = false): Promise<string | null> {
  try {
    if (!url.startsWith('http://') && !url.startsWith('https://')) {
      return null;
    }
    let storeId: string | undefined;
    if (incognito && chrome.cookies?.getAllCookieStores) {
      const stores = await chrome.cookies.getAllCookieStores();
      // In Chromium, store id "1" is typically the incognito store; otherwise match first non-"0" store.
      const incStore = stores.find((s) => s.id !== '0');
      storeId = incStore?.id;
    }
    const cookies = await chrome.cookies.getAll(storeId ? { url, storeId } : { url });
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

  const cookieVal = await resolveCookieHeader(url, incognito);
  if (cookieVal && !hasHeader('cookie')) {
    headers.push(['Cookie', cookieVal]);
  }

  return headers;
}

async function showNotification(title: string, message: string, force = false): Promise<void> {
  const settings = await getSettings();
  if (!force && !settings.showNotifications) return;
  try {
    const iconUrl = chrome.runtime.getURL('icons/icon-128.png');
    await chrome.notifications.create(`boltdl-${Date.now()}`, {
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
      chrome.action ??
      (chrome as unknown as { browserAction?: typeof chrome.action }).browserAction;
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
    await chrome.contextMenus.removeAll();
    chrome.contextMenus.create({
      id: CTX_LINK,
      title: t('ctxDownloadLink'),
      contexts: ['link'],
    });
    chrome.contextMenus.create({
      id: CTX_MEDIA,
      title: t('ctxDownloadMedia'),
      contexts: ['image', 'video', 'audio'],
    });
    chrome.contextMenus.create({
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
  options: { openWindow?: boolean; notifyOnOffline?: boolean; incognito?: boolean } = {},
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
          );
    enriched.push({
      ...item,
      headers,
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

async function tryInterceptDownloadItem(item: chrome.downloads.DownloadItem): Promise<boolean> {
  // Ignore downloads initiated by extensions themselves to prevent loops
  if (item.byExtensionId) {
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
  const decision = shouldInterceptDownload(
    {
      url: targetUrl,
      filename: item.filename,
      referrer: item.referrer,
      fileSize: item.fileSize >= 0 ? item.fileSize : item.totalBytes,
      mime: item.mime,
      httpMethod: meta?.method,
    },
    settings,
  );

  if (!decision.intercept) {
    return false;
  }

  const headers = await buildAuthenticatedHeaders(
    targetUrl,
    item.referrer,
    meta,
    Boolean(item.incognito),
  );

  const res = await sendDownloads(
    settings.port,
    settings.token,
    [
      {
        url: targetUrl,
        filename: item.filename || undefined,
        referrer: item.referrer || undefined,
        headers,
      },
    ],
    settings.openWindowOnAdd,
  );

  // Critical UX guarantee: ONLY cancel Chrome's download AFTER BoltDL confirms task creation!
  // If BoltDL is offline or rejects the URL, Chrome seamlessly proceeds with the native download.
  if (!res.online || !res.response?.ok || res.response.task_ids.length === 0) {
    return false;
  }

  try {
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id });
  } catch {
    // Download may have already finished or been removed
  }

  await flashBadge('✓', '#0F6FFF');
  const label = item.filename || targetUrl.split(/[?#]/)[0].split('/').pop() || 'file';
  await showNotification(t('notifySentTitle'), t('notifySentSingle', label));
  return true;
}

async function getActiveTabInfo(): Promise<{ tabId: number; host: string | null }> {
  try {
    const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
    return {
      tabId: tab?.id ?? -1,
      host: extractHostname(tab?.url),
    };
  } catch {
    return { tabId: -1, host: null };
  }
}

async function handleGetStatus(): Promise<PopupStatusResponse> {
  const [settings, tabInfo] = await Promise.all([getSettings(), getActiveTabInfo()]);
  const [discovered, sniffedMedia] = await Promise.all([
    discoverBridge(settings.port, settings.token),
    getTabMedia(tabInfo.tabId),
  ]);
  if (!discovered) {
    return {
      online: false,
      authRequired: false,
      health: null,
      tasks: [],
      settings,
      activePort: null,
      currentHost: tabInfo.host,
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
    sniffedMedia,
  };
}

export default defineBackground(() => {
  chrome.runtime.onInstalled.addListener(() => {
    void setupContextMenus();
  });

  chrome.runtime.onStartup.addListener(() => {
    void setupContextMenus();
  });

  // Passive read-only header & HTTP method observer (MV3 compliant, non-blocking).
  chrome.webRequest.onBeforeSendHeaders.addListener(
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
  chrome.webRequest.onResponseStarted.addListener(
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

  chrome.tabs.onRemoved.addListener((tabId) => {
    void clearTabMedia(tabId);
  });

  chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
    if (changeInfo.status === 'loading' && changeInfo.url) {
      void clearTabMedia(tabId);
    }
  });

  // Context menu handler with guaranteed visual/notification feedback.
  chrome.contextMenus.onClicked.addListener((info, tab) => {
    void (async () => {
      const pageRef = info.pageUrl || tab?.url || undefined;
      const incognito = Boolean(tab?.incognito);

      if (info.menuItemId === CTX_LINK && info.linkUrl && isSupportedDownloadUrl(info.linkUrl)) {
        await pushItemsToBolt([{ url: info.linkUrl, referrer: pageRef }], {
          notifyOnOffline: true,
          incognito,
        });
        return;
      }

      if (info.menuItemId === CTX_MEDIA && info.srcUrl && isSupportedDownloadUrl(info.srcUrl)) {
        await pushItemsToBolt([{ url: info.srcUrl, referrer: pageRef }], {
          notifyOnOffline: true,
          incognito,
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
          { notifyOnOffline: true, incognito },
        );
      }
    })();
  });

  // Download interception: Chromium uses onDeterminingFilename (finalUrl + filename already resolved);
  // Firefox falls back to downloads.onCreated.
  if (chrome.downloads.onDeterminingFilename) {
    chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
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
    chrome.downloads.onCreated.addListener((item) => {
      void tryInterceptDownloadItem(item);
    });
  }

  // Message bus for Popup and Options pages.
  chrome.runtime.onMessage.addListener((rawMsg: RuntimeMessage, _sender, sendResponse) => {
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
            const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
            const res = await pushItemsToBolt(rawMsg.items, {
              openWindow: rawMsg.openWindow,
              notifyOnOffline: true,
              incognito: Boolean(tab?.incognito),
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
        }
      } catch (err) {
        sendResponse({ ok: false, error: String(err) });
      }
    })();
    return true;
  });
});
