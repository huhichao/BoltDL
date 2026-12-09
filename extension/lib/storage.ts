import { browser } from 'wxt/browser';
import { DEFAULT_SETTINGS, type ExtensionSettings, type SniffedMediaItem } from './types';

const SETTINGS_KEY = 'boltdl_settings_v1';
const ACTIVE_PORT_KEY = 'boltdl_active_port';
const ALT_BYPASS_UNTIL_KEY = 'boltdl_alt_bypass_until';
const MEDIA_PREFIX = 'boltdl_media_tab_';
const MAX_MEDIA_PER_TAB = 60;

function sessionArea() {
  return browser.storage.session ?? browser.storage.local;
}

export async function getSettings(): Promise<ExtensionSettings> {
  const stored = await browser.storage.local.get(SETTINGS_KEY);
  const raw = stored?.[SETTINGS_KEY] as Partial<ExtensionSettings> | undefined;
  return {
    ...DEFAULT_SETTINGS,
    ...(raw ?? {}),
    excludedDomains: Array.isArray(raw?.excludedDomains)
      ? raw.excludedDomains
      : DEFAULT_SETTINGS.excludedDomains,
    excludedExtensions: Array.isArray(raw?.excludedExtensions)
      ? raw.excludedExtensions
      : DEFAULT_SETTINGS.excludedExtensions,
  };
}

export async function saveSettings(
  patch: Partial<ExtensionSettings>,
): Promise<ExtensionSettings> {
  const current = await getSettings();
  const next: ExtensionSettings = {
    ...current,
    ...patch,
  };
  await browser.storage.local.set({ [SETTINGS_KEY]: next });
  return next;
}

export async function getCachedPort(): Promise<number | null> {
  const res = await sessionArea().get(ACTIVE_PORT_KEY);
  const port = res?.[ACTIVE_PORT_KEY];
  return typeof port === 'number' && port >= 1024 ? port : null;
}

export async function setCachedPort(port: number | null): Promise<void> {
  if (port === null) {
    await sessionArea().remove(ACTIVE_PORT_KEY);
  } else {
    await sessionArea().set({ [ACTIVE_PORT_KEY]: port });
  }
}

export async function setAltBypassWindow(durationMs: number): Promise<void> {
  const clamped = Math.max(1000, Math.min(durationMs, 15_000));
  await sessionArea().set({ [ALT_BYPASS_UNTIL_KEY]: Date.now() + clamped });
}

export async function isAltBypassActive(): Promise<boolean> {
  const res = await sessionArea().get(ALT_BYPASS_UNTIL_KEY);
  const until = res?.[ALT_BYPASS_UNTIL_KEY];
  return typeof until === 'number' && Date.now() < until;
}

export async function recordTabMedia(item: SniffedMediaItem): Promise<void> {
  const key = `${MEDIA_PREFIX}${item.tabId}`;
  const res = await sessionArea().get(key);
  const list = Array.isArray(res?.[key]) ? (res[key] as SniffedMediaItem[]) : [];
  const existing = list.find((x) => x.url === item.url);
  const now = item.lastSeenAt ?? item.capturedAt ?? Date.now();
  const merged: SniffedMediaItem = existing
    ? {
        ...existing,
        ...item,
        capturedAt: existing.capturedAt,
        lastSeenAt: now,
        hitCount: (existing.hitCount ?? 1) + 1,
        sizeBytes:
          Math.max(existing.sizeBytes ?? 0, item.sizeBytes ?? 0) > 0
            ? Math.max(existing.sizeBytes ?? 0, item.sizeBytes ?? 0)
            : null,
      }
    : {
        ...item,
        lastSeenAt: now,
        hitCount: item.hitCount ?? 1,
      };
  const filtered = list.filter((x) => x.url !== item.url);
  filtered.unshift(merged);
  if (filtered.length > MAX_MEDIA_PER_TAB) {
    filtered.length = MAX_MEDIA_PER_TAB;
  }
  await sessionArea().set({ [key]: filtered });
}

export async function getTabMedia(tabId: number): Promise<SniffedMediaItem[]> {
  if (tabId < 0) return [];
  const key = `${MEDIA_PREFIX}${tabId}`;
  const res = await sessionArea().get(key);
  return Array.isArray(res?.[key]) ? (res[key] as SniffedMediaItem[]) : [];
}

export async function clearTabMedia(tabId: number): Promise<void> {
  if (tabId < 0) return;
  await sessionArea().remove(`${MEDIA_PREFIX}${tabId}`);
}
