import type { ExtensionSettings, GrabbedResource, ResourceCategory } from './types';

export interface DownloadCandidate {
  url: string;
  filename?: string;
  referrer?: string;
  fileSize?: number; // -1 or undefined when unknown
  mime?: string;
  httpMethod?: string;
}

export interface InterceptDecision {
  intercept: boolean;
  reason: string;
}

const ARCHIVE_EXTS = new Set(['zip', 'rar', '7z', 'tar', 'gz', 'tgz', 'bz2', 'xz', 'zst', 'iso']);
const INSTALLER_EXTS = new Set(['dmg', 'pkg', 'exe', 'msi', 'appimage', 'deb', 'rpm', 'apk', 'ipa']);
const VIDEO_EXTS = new Set(['mp4', 'mkv', 'webm', 'mov', 'avi', 'flv', 'ts', 'm4v', 'm3u8', 'mp3', 'flac', 'wav', 'aac', 'm4a']);
const DOCUMENT_EXTS = new Set(['pdf', 'epub', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'csv']);
const IMAGE_EXTS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'svg', 'avif', 'psd']);

export function isSupportedDownloadUrl(raw: string): boolean {
  const s = raw.trim();
  if (!s) return false;
  const lower = s.toLowerCase();
  return (
    lower.startsWith('http://') ||
    lower.startsWith('https://') ||
    lower.startsWith('magnet:?') ||
    lower.startsWith('thunder://') ||
    lower.startsWith('qqdl://') ||
    lower.startsWith('flashget://')
  );
}

export function isInterceptableBrowserUrl(raw: string): boolean {
  const lower = raw.trim().toLowerCase();
  return lower.startsWith('http://') || lower.startsWith('https://');
}

export function extractHostname(rawUrl?: string): string | null {
  if (!rawUrl) return null;
  try {
    const parsed = new URL(rawUrl);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return null;
    }
    return parsed.hostname.toLowerCase();
  } catch {
    return null;
  }
}

export function extractFilenameBasename(raw?: string): string | undefined {
  if (!raw) return undefined;
  const trimmed = raw.trim();
  if (!trimmed) return undefined;
  const base = trimmed.split(/[/\\]/).pop()?.trim();
  return base || undefined;
}

export function resolveDownloadFileSize(fileSize?: number, totalBytes?: number): number {
  if (typeof fileSize === 'number' && fileSize > 0) return fileSize;
  if (typeof totalBytes === 'number' && totalBytes > 0) return totalBytes;
  if (fileSize === 0 && totalBytes === 0) return 0;
  return -1;
}

export function pickIncognitoCookieStoreId(
  stores: ReadonlyArray<{ id: string }>,
): string | undefined {
  const firefoxPrivate = stores.find((s) => s.id === 'firefox-private');
  if (firefoxPrivate) return firefoxPrivate.id;
  const chromiumIncognito = stores.find(
    (s) => s.id !== '0' && s.id !== 'firefox-default' && !s.id.startsWith('firefox-container-'),
  );
  return chromiumIncognito?.id;
}

export function extractExtension(filename?: string, url?: string): string {
  const tryExtract = (raw: string): string => {
    const cleaned = raw.split(/[?#]/)[0];
    const base = cleaned.split(/[/\\]/).pop() ?? '';
    const dot = base.lastIndexOf('.');
    if (dot <= 0 || dot === base.length - 1) return '';
    const ext = base.slice(dot + 1).toLowerCase();
    return /^[a-z0-9]{1,8}$/.test(ext) ? ext : '';
  };

  if (filename) {
    const fromName = tryExtract(filename);
    if (fromName) return fromName;
  }
  if (url) {
    return tryExtract(url);
  }
  return '';
}

export function isHostExcluded(host: string | null, excludedDomains: string[]): boolean {
  if (!host || excludedDomains.length === 0) return false;
  const normHost = host.toLowerCase();
  for (const rawRule of excludedDomains) {
    const rule = rawRule.trim().toLowerCase().replace(/^\*\./, '').replace(/^\./, '');
    if (!rule) continue;
    if (normHost === rule || normHost.endsWith(`.${rule}`)) {
      return true;
    }
  }
  return false;
}

export function shouldInterceptDownload(
  candidate: DownloadCandidate,
  settings: ExtensionSettings,
): InterceptDecision {
  if (!settings.enabled) {
    return { intercept: false, reason: 'disabled' };
  }

  if (!isInterceptableBrowserUrl(candidate.url)) {
    return { intercept: false, reason: 'non_http_scheme' };
  }

  // Avoid intercepting loopback requests (e.g. BoltDL or local dev exports)
  const urlHost = extractHostname(candidate.url);
  if (urlHost === '127.0.0.1' || urlHost === 'localhost' || urlHost === '[::1]') {
    return { intercept: false, reason: 'loopback' };
  }

  // POST-initiated downloads often depend on one-time form payloads that cannot be replayed via GET.
  if (
    settings.bypassPostRequests &&
    candidate.httpMethod &&
    candidate.httpMethod.toUpperCase() === 'POST'
  ) {
    return { intercept: false, reason: 'post_request' };
  }

  const refHost = extractHostname(candidate.referrer);
  if (
    isHostExcluded(urlHost, settings.excludedDomains) ||
    isHostExcluded(refHost, settings.excludedDomains)
  ) {
    return { intercept: false, reason: 'excluded_domain' };
  }

  const ext = extractExtension(candidate.filename, candidate.url);
  const isTorrent =
    ext === 'torrent' || candidate.mime?.toLowerCase() === 'application/x-bittorrent';

  if (isTorrent && settings.interceptTorrents) {
    return { intercept: true, reason: 'torrent' };
  }

  if (ext && settings.excludedExtensions.some((e) => e.trim().toLowerCase() === ext)) {
    return { intercept: false, reason: 'excluded_extension' };
  }

  if (
    settings.minFileSizeKb > 0 &&
    typeof candidate.fileSize === 'number' &&
    candidate.fileSize >= 0 &&
    candidate.fileSize < settings.minFileSizeKb * 1024
  ) {
    return { intercept: false, reason: 'below_min_size' };
  }

  return { intercept: true, reason: 'matched' };
}

export function extractLinksFromSelection(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  const regex = /\b(?:https?:\/\/|magnet:\?|thunder:\/\/|qqdl:\/\/|flashget:\/\/)[^\s"'<>]+/gi;
  for (const match of text.matchAll(regex)) {
    const cleaned = match[0].replace(/[),.;]+$/, '');
    if (isSupportedDownloadUrl(cleaned) && !seen.has(cleaned)) {
      seen.add(cleaned);
      out.push(cleaned);
    }
  }
  return out;
}

export function classifyGrabbedUrl(rawUrl: string): GrabbedResource | null {
  const url = rawUrl.trim();
  if (!isSupportedDownloadUrl(url)) return null;

  const lower = url.toLowerCase();
  if (lower.startsWith('magnet:?')) {
    const dnMatch = /[?&]dn=([^&]+)/i.exec(url);
    const filename = dnMatch ? safeDecode(dnMatch[1].replace(/\+/g, ' ')) : 'Magnet Link';
    return { url, filename, ext: 'magnet', category: 'torrent' };
  }
  if (
    lower.startsWith('thunder://') ||
    lower.startsWith('qqdl://') ||
    lower.startsWith('flashget://')
  ) {
    return { url, filename: url.slice(0, 48), ext: 'link', category: 'other' };
  }

  const ext = extractExtension(undefined, url);
  let category: ResourceCategory | null = null;
  if (ext === 'torrent') category = 'torrent';
  else if (ARCHIVE_EXTS.has(ext)) category = 'archive';
  else if (INSTALLER_EXTS.has(ext)) category = 'installer';
  else if (VIDEO_EXTS.has(ext)) category = 'video';
  else if (DOCUMENT_EXTS.has(ext)) category = 'document';
  else if (IMAGE_EXTS.has(ext)) category = 'image';

  if (!category) return null;

  const pathPart = url.split(/[?#]/)[0];
  const base = safeDecode(pathPart.split('/').pop() || 'download');
  return {
    url,
    filename: base || 'download',
    ext,
    category,
  };
}

function safeDecode(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}
