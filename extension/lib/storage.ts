import { DEFAULT_SETTINGS, type ExtensionSettings } from './types';

const SETTINGS_KEY = 'boltdl_settings_v1';
const ACTIVE_PORT_KEY = 'boltdl_active_port';

export async function getSettings(): Promise<ExtensionSettings> {
  const stored = await chrome.storage.local.get(SETTINGS_KEY);
  const raw = stored[SETTINGS_KEY] as Partial<ExtensionSettings> | undefined;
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
  await chrome.storage.local.set({ [SETTINGS_KEY]: next });
  return next;
}

export async function getCachedPort(): Promise<number | null> {
  const area = chrome.storage.session ?? chrome.storage.local;
  const res = await area.get(ACTIVE_PORT_KEY);
  const port = res[ACTIVE_PORT_KEY];
  return typeof port === 'number' && port >= 1024 ? port : null;
}

export async function setCachedPort(port: number | null): Promise<void> {
  const area = chrome.storage.session ?? chrome.storage.local;
  if (port === null) {
    await area.remove(ACTIVE_PORT_KEY);
  } else {
    await area.set({ [ACTIVE_PORT_KEY]: port });
  }
}
