import { extractExtension } from './interceptor';
import type { SniffedMediaItem } from './types';

const MEDIA_EXTS = new Set([
  'mp4',
  'webm',
  'm4v',
  'mov',
  'mkv',
  'flv',
  'm3u8',
  'mpd',
  'mp3',
  'm4a',
  'flac',
  'aac',
  'ogg',
  'wav',
  'opus',
]);

const PLAYLIST_EXTS = new Set(['m3u8', 'mpd']);
const SEGMENT_EXTS = new Set(['ts', 'm4s', 'cmfv', 'cmfa']);

const MIN_NON_PLAYLIST_MEDIA_BYTES = 64 * 1024; // Ignore tiny probe/beacons < 64 KB

export interface ResponseSniffInput {
  url: string;
  tabId: number;
  statusCode?: number;
  responseHeaders?: Array<{ name: string; value?: string }>;
  pageUrl?: string;
}

function getHeader(
  headers: Array<{ name: string; value?: string }> | undefined,
  target: string,
): string | null {
  if (!headers) return null;
  const lower = target.toLowerCase();
  for (const h of headers) {
    if (h.name.toLowerCase() === lower && h.value) {
      return h.value.trim();
    }
  }
  return null;
}

function parseContentDispositionFilename(cd: string | null): string | null {
  if (!cd) return null;
  const utf8 = /filename\*\s*=\s*UTF-8''([^;]+)/i.exec(cd);
  if (utf8?.[1]) {
    try {
      return decodeURIComponent(utf8[1].trim().replace(/^["']|["']$/g, ''));
    } catch {
      return utf8[1].trim();
    }
  }
  const plain = /filename\s*=\s*"?([^";]+)"?/i.exec(cd);
  return plain?.[1]?.trim() || null;
}

function safeDecode(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

export function detectSniffedMedia(input: ResponseSniffInput): SniffedMediaItem | null {
  if (input.tabId < 0) return null;
  const url = input.url.trim();
  if (!url.startsWith('http://') && !url.startsWith('https://')) return null;
  if (url.startsWith('http://127.0.0.1:') || url.startsWith('http://localhost:')) return null;
  if (typeof input.statusCode === 'number' && (input.statusCode < 200 || input.statusCode >= 300)) {
    return null;
  }

  const rawCt = getHeader(input.responseHeaders, 'content-type') ?? '';
  const contentType = rawCt.split(';')[0].trim().toLowerCase();
  const cdName = parseContentDispositionFilename(
    getHeader(input.responseHeaders, 'content-disposition'),
  );
  const rawLen = getHeader(input.responseHeaders, 'content-length');
  const parsedLen = rawLen ? Number.parseInt(rawLen, 10) : NaN;
  const sizeBytes = Number.isFinite(parsedLen) && parsedLen > 0 ? parsedLen : null;

  const urlExt = extractExtension(cdName ?? undefined, url);
  // Skip noisy DASH/HLS individual micro-segments (users want the playlist or full file)
  if (SEGMENT_EXTS.has(urlExt) || contentType === 'video/mp2t') {
    return null;
  }

  const isPlaylistCt =
    contentType === 'application/vnd.apple.mpegurl' ||
    contentType === 'application/x-mpegurl' ||
    contentType === 'audio/mpegurl' ||
    contentType === 'application/dash+xml';
  const isMediaCt =
    contentType.startsWith('video/') || contentType.startsWith('audio/') || isPlaylistCt;
  const isPlaylist = PLAYLIST_EXTS.has(urlExt) || isPlaylistCt;
  const isMediaExt = MEDIA_EXTS.has(urlExt);

  if (!isMediaCt && !isMediaExt) {
    return null;
  }

  if (!isPlaylist && sizeBytes !== null && sizeBytes < MIN_NON_PLAYLIST_MEDIA_BYTES) {
    return null;
  }

  let ext = urlExt;
  if (!ext) {
    if (contentType === 'video/mp4') ext = 'mp4';
    else if (contentType === 'video/webm') ext = 'webm';
    else if (contentType === 'audio/mpeg') ext = 'mp3';
    else if (contentType === 'audio/mp4') ext = 'm4a';
    else if (contentType === 'audio/ogg') ext = 'ogg';
    else if (isPlaylistCt) ext = contentType.includes('dash') ? 'mpd' : 'm3u8';
    else ext = contentType.startsWith('audio/') ? 'audio' : 'video';
  }

  const pathBase = safeDecode(url.split(/[?#]/)[0].split('/').pop() || '');
  const filename = cdName || (pathBase && pathBase.includes('.') ? pathBase : `media.${ext}`);

  return {
    url,
    filename,
    contentType: contentType || (isPlaylist ? 'application/vnd.apple.mpegurl' : 'video/mp4'),
    sizeBytes,
    ext,
    tabId: input.tabId,
    pageUrl: input.pageUrl,
    capturedAt: Date.now(),
  };
}
