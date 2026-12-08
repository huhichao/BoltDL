import { browser } from 'wxt/browser';

export function t(key: string, substitutions?: string | string[]): string {
  try {
    const msg = browser?.i18n?.getMessage(
      key as Parameters<typeof browser.i18n.getMessage>[0],
      substitutions,
    );
    if (msg) return msg;
  } catch {
    // Fallback for test environments
  }
  return key;
}

export function isChineseUi(): boolean {
  try {
    const lang = browser?.i18n?.getUILanguage?.() || navigator.language || '';
    return lang.toLowerCase().startsWith('zh');
  } catch {
    return false;
  }
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx++;
  }
  const fixed = val >= 100 || idx === 0 ? 0 : val >= 10 ? 1 : 2;
  return `${val.toFixed(fixed)} ${units[idx]}`;
}

export function formatSpeed(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) return '0 B/s';
  return `${formatBytes(bps)}/s`;
}

export function formatEta(secs: number | null, zh: boolean): string {
  if (secs === null || !Number.isFinite(secs) || secs < 0) return '--';
  const s = Math.floor(secs);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rem = s % 60;
  if (zh) {
    if (h > 0) return `${h}时${m}分`;
    if (m > 0) return `${m}分${String(rem).padStart(2, '0')}秒`;
    return `${rem}秒`;
  }
  if (h > 0) return `${h}h ${String(m).padStart(2, '0')}m`;
  if (m > 0) return `${m}m ${String(rem).padStart(2, '0')}s`;
  return `${rem}s`;
}
