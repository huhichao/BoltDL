import { extractExtension } from './interceptor';
import type { MediaTrackKind, SniffedMediaItem } from './types';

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

const MIN_NON_PLAYLIST_MEDIA_BYTES = 64 * 1024; // Ignore tiny video probes/beacons < 64 KB
const MIN_AUDIO_TRACK_BYTES = 8 * 1024; // Ignore tiny UI click sounds (<8 KB) while keeping short-clip audio tracks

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

function inferQueryMediaExt(rawUrl: string): string {
  try {
    const u = new URL(rawUrl);
    const mt = (u.searchParams.get('mime_type') ?? '').trim().toLowerCase().replace('/', '_');
    if (mt === 'video_mp4' || mt === 'video_h264' || mt === 'video_h265') return 'mp4';
    if (mt === 'video_webm') return 'webm';
    if (mt === 'video_quicktime') return 'mov';
    if (mt === 'video_flv' || mt === 'video_x-flv') return 'flv';
    if (mt === 'audio_mp4' || mt === 'audio_m4a') return 'm4a';
    if (mt === 'audio_mpeg' || mt === 'audio_mp3') return 'mp3';
    if (mt === 'audio_webm') return 'webm';
    if (mt === 'audio_ogg') return 'ogg';
  } catch {
    // ignore malformed URL
  }
  return '';
}

function extractLastPathSegment(rawUrl: string): string {
  const segs = rawUrl.split(/[?#]/)[0].split('/').filter(Boolean);
  return safeDecode(segs[segs.length - 1] || '');
}

export function isDirectCdnMediaUrl(rawUrl: string): boolean {
  try {
    const u = new URL(rawUrl);
    const path = u.pathname.toLowerCase();
    if (path.includes('/video/tos/')) return true;
    const mt = (u.searchParams.get('mime_type') ?? '').toLowerCase();
    if (
      mt.startsWith('video_') ||
      mt.startsWith('video/') ||
      mt.startsWith('audio_') ||
      mt.startsWith('audio/')
    ) {
      return true;
    }
    const ext = extractExtension(undefined, rawUrl);
    if (ext && MEDIA_EXTS.has(ext) && !PLAYLIST_EXTS.has(ext)) {
      return true;
    }
    return false;
  } catch {
    return false;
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
  const rawRange = getHeader(input.responseHeaders, 'content-range');
  const rangeTotalMatch = rawRange ? /\/(\d+)\s*$/.exec(rawRange) : null;
  const rangeTotal = rangeTotalMatch ? Number.parseInt(rangeTotalMatch[1], 10) : NaN;
  const rawLen = getHeader(input.responseHeaders, 'content-length');
  const parsedLen = rawLen ? Number.parseInt(rawLen, 10) : NaN;
  const sizeBytes =
    Number.isFinite(rangeTotal) && rangeTotal > 0
      ? rangeTotal
      : Number.isFinite(parsedLen) && parsedLen > 0
        ? parsedLen
        : null;

  const urlExt = extractExtension(cdName ?? undefined, url);
  const queryExt = inferQueryMediaExt(url);
  // Skip noisy DASH/HLS individual micro-segments (users want the playlist or full file)
  if (SEGMENT_EXTS.has(urlExt) || contentType === 'video/mp2t') {
    return null;
  }
  // Skip query-sliced MSE chunk requests (e.g. `?range=0-65535` without a full `Content-Range` total)
  // because they are partial playback fragments rather than standalone downloadable streams.
  try {
    const parsedUrl = new URL(url);
    if (parsedUrl.searchParams.has('range') && !Number.isFinite(rangeTotal)) {
      return null;
    }
  } catch {
    // ignore malformed URL
  }

  const isPlaylistCt =
    contentType === 'application/vnd.apple.mpegurl' ||
    contentType === 'application/x-mpegurl' ||
    contentType === 'audio/mpegurl' ||
    contentType === 'application/dash+xml';
  const isMediaCt =
    contentType.startsWith('video/') || contentType.startsWith('audio/') || isPlaylistCt;
  const isPlaylist = PLAYLIST_EXTS.has(urlExt) || isPlaylistCt;
  const hasSeparatedTrackPath =
    /(?:^|\/)(?:media-audio|media-video|audio-only|video-only|audio_only|video_only|dash[-_]audio|dash[-_]video)[^/]*/i.test(
      url.split(/[?#]/)[0],
    );
  const isMediaExt = MEDIA_EXTS.has(urlExt) || Boolean(queryExt) || hasSeparatedTrackPath;

  if (!isMediaCt && !isMediaExt) {
    return null;
  }

  let ext = urlExt || queryExt;
  if (!ext) {
    if (contentType === 'video/mp4') ext = 'mp4';
    else if (contentType === 'video/webm') ext = 'webm';
    else if (contentType === 'audio/mpeg') ext = 'mp3';
    else if (contentType === 'audio/mp4') ext = 'm4a';
    else if (contentType === 'audio/ogg') ext = 'ogg';
    else if (isPlaylistCt) ext = contentType.includes('dash') ? 'mpd' : 'm3u8';
    else if (hasSeparatedTrackPath) ext = 'mp4';
    else ext = contentType.startsWith('audio/') ? 'audio' : 'video';
  }

  const trackKind = classifyMediaTrack(url, contentType, ext, isPlaylist);
  const minBytes = trackKind === 'audio' ? MIN_AUDIO_TRACK_BYTES : MIN_NON_PLAYLIST_MEDIA_BYTES;
  if (!isPlaylist && sizeBytes !== null && sizeBytes < minBytes) {
    return null;
  }

  const pathBase = extractLastPathSegment(url);
  const filename =
    cdName ||
    (pathBase && pathBase.includes('.')
      ? pathBase
      : pathBase && pathBase.length <= 80 && !pathBase.includes(' ')
        ? `${pathBase}.${ext}`
        : `media.${ext}`);

  const now = Date.now();

  return {
    url,
    filename,
    contentType: contentType || (isPlaylist ? 'application/vnd.apple.mpegurl' : 'video/mp4'),
    sizeBytes,
    ext,
    tabId: input.tabId,
    pageUrl: input.pageUrl,
    capturedAt: now,
    lastSeenAt: now,
    hitCount: 1,
    trackKind,
  };
}

function classifyMediaTrack(
  rawUrl: string,
  contentType: string,
  ext: string,
  isPlaylist: boolean,
): MediaTrackKind {
  if (isPlaylist) return 'playlist';
  const lowerExt = ext.toLowerCase();
  if (AUDIO_ONLY_EXTS.has(lowerExt) || contentType.startsWith('audio/')) {
    return 'audio';
  }
  try {
    const u = new URL(rawUrl);
    const path = u.pathname.toLowerCase();
    const mt = (u.searchParams.get('mime_type') ?? '').toLowerCase();
    if (
      mt.startsWith('audio_') ||
      mt.startsWith('audio/') ||
      /(?:^|\/)(?:media-audio|audio-only|audio_only|dash[-_]audio)[^/]*/.test(path)
    ) {
      return 'audio';
    }
    if (/(?:^|\/)(?:media-video|video-only|video_only|dash[-_]video)[^/]*/.test(path)) {
      return 'video';
    }
  } catch {
    // ignore malformed URL
  }
  return 'muxed';
}

/**
 * Cleans notification count prefixes and invalid filename characters from browser tab titles
 * so downloaded media filenames stay clean (e.g. `(12) Clip Title` -> `Clip Title`).
 */
export function cleanPageTitle(raw: string | null | undefined): string {
  if (!raw) return '';
  let n = String(raw).trim();
  n = n.replace(/^\(\d+\+?\)\s*/, '');
  n = n.replace(/[\\/:*?"<>|\r\n\t]+/g, ' ').replace(/\s{2,}/g, ' ').trim();
  return n.slice(0, 140) || String(raw).trim();
}

export function normalizeVideoPageUrl(rawUrl: string): string {
  return rawUrl.trim();
}

const AUDIO_ONLY_EXTS = new Set(['mp3', 'm4a', 'flac', 'aac', 'ogg', 'wav', 'opus', 'audio']);

function isAudioTrack(item: SniffedMediaItem): boolean {
  if (item.trackKind === 'audio') return true;
  if (item.trackKind === 'video' || item.trackKind === 'muxed' || item.trackKind === 'playlist') {
    return false;
  }
  return AUDIO_ONLY_EXTS.has(item.ext.toLowerCase()) || item.contentType.startsWith('audio/');
}

function registrableDomain(hostname: string): string {
  const parts = hostname.toLowerCase().split('.').filter(Boolean);
  return parts.length >= 2 ? parts.slice(-2).join('.') : hostname.toLowerCase();
}

function urlPathSegments(rawUrl: string): { host: string; segs: string[] } | null {
  try {
    const u = new URL(rawUrl);
    return {
      host: u.hostname.toLowerCase(),
      segs: u.pathname.split('/').filter(Boolean),
    };
  } catch {
    return null;
  }
}

/**
 * Finds the best matching standalone audio track for a separated video-only stream
 * (e.g. DASH `media-video-*` + `media-audio-*` pairs) using generic URL path similarity
 * and capture-time proximity — with zero site-specific hardcoding.
 */
export function findMatchingAudioTrack(
  video: Pick<SniffedMediaItem, 'url' | 'trackKind' | 'capturedAt' | 'ext' | 'contentType'>,
  items: SniffedMediaItem[],
): SniffedMediaItem | null {
  if (!video || !items || items.length === 0) return null;
  const effectiveKind =
    video.trackKind ?? classifyMediaTrack(video.url, video.contentType ?? '', video.ext ?? '', false);
  if (effectiveKind !== 'video') return null;

  const vInfo = urlPathSegments(video.url);
  const vDom = vInfo ? registrableDomain(vInfo.host) : '';
  const vTs = video.capturedAt ?? Date.now();

  let best: SniffedMediaItem | null = null;
  let bestScore = -1;

  for (const cand of items) {
    if (cand.url === video.url || !isAudioTrack(cand)) continue;
    const aInfo = urlPathSegments(cand.url);
    if (vInfo && aInfo && registrableDomain(aInfo.host) !== vDom) continue;

    let sharedPositional = 0;
    if (vInfo && aInfo) {
      const len = Math.min(vInfo.segs.length, aInfo.segs.length);
      for (let i = 0; i < len; i += 1) {
        if (vInfo.segs[i] === aInfo.segs[i]) {
          sharedPositional += 1;
        }
      }
    }

    const dt = Math.abs((cand.capturedAt ?? 0) - vTs);
    if (dt > 30_000 && sharedPositional === 0) continue;

    const timeBonus = dt <= 1_500 ? 30 : dt <= 5_000 ? 15 : dt <= 15_000 ? 5 : 0;
    const sameHostBonus = vInfo && aInfo && vInfo.host === aInfo.host ? 10 : 0;
    const score = sharedPositional * 100 + timeBonus + sameHostBonus;
    if (score > bestScore) {
      bestScore = score;
      best = cand;
    }
  }

  return best;
}

/**
 * Picks the best sniffed media stream for the current tab:
 * 1. Filters out audio-only tracks (they are paired via `findMatchingAudioTrack`).
 * 2. Prefers actively playing streams (multiple range/chunk hits) over single-hit prefetched
 *    streams from feed preloading.
 * 3. Within a single-hit preload burst, prefers the earliest-requested stream (the active
 *    item is fetched before upcoming prefetched items).
 */
export function pickBestSniffedMedia(items: SniffedMediaItem[]): SniffedMediaItem | null {
  if (!items || items.length === 0) return null;
  const videos = items.filter((m) => !isAudioTrack(m));
  const pool = videos.length > 0 ? videos : items;

  const playlists = pool.filter(
    (m) => m.trackKind === 'playlist' || PLAYLIST_EXTS.has(m.ext.toLowerCase()),
  );
  if (playlists.length > 0) {
    return playlists[0];
  }

  // Prefer actively streaming videos (hitCount >= 2: ongoing playback range fetches)
  // over one-shot prefetched feed videos (hitCount === 1).
  const latestActivity = Math.max(...pool.map((m) => m.lastSeenAt ?? m.capturedAt ?? 0));
  const activeStreams = pool.filter(
    (m) =>
      (m.hitCount ?? 1) >= 2 &&
      latestActivity - (m.lastSeenAt ?? m.capturedAt ?? 0) <= 15_000,
  );
  if (activeStreams.length > 0) {
    return activeStreams.reduce((best, cur) => {
      const bestLast = best.lastSeenAt ?? best.capturedAt ?? 0;
      const curLast = cur.lastSeenAt ?? cur.capturedAt ?? 0;
      // If one stream had a range request significantly more recently (> 2s), user scrolled to it.
      if (curLast - bestLast > 2_000) return cur;
      if (bestLast - curLast > 2_000) return best;
      const bestHits = best.hitCount ?? 1;
      const curHits = cur.hitCount ?? 1;
      if (curHits !== bestHits) return curHits > bestHits ? cur : best;
      return (cur.sizeBytes ?? 0) > (best.sizeBytes ?? 0) ? cur : best;
    });
  }

  // No stream has multiple range hits yet (just opened or scrolled):
  // Within the latest burst (<= 3s), the player requests the visible video FIRST,
  // then prefetches upcoming videos shortly after -> prefer earliest capturedAt in the burst.
  const newestCaptured = Math.max(...pool.map((m) => m.capturedAt ?? 0));
  const recentBurst = pool.filter((m) => newestCaptured - (m.capturedAt ?? 0) <= 3_000);
  const candidates = recentBurst.length > 0 ? recentBurst : pool;

  return candidates.reduce((best, cur) => {
    const bestCap = best.capturedAt ?? 0;
    const curCap = cur.capturedAt ?? 0;
    if (curCap !== bestCap) return curCap < bestCap ? cur : best;
    return (cur.sizeBytes ?? 0) > (best.sizeBytes ?? 0) ? cur : best;
  });
}

export function isStreamOrVideoUrl(rawUrl: string): boolean {
  const lower = rawUrl.split(/[?#]/)[0].toLowerCase();
  return lower.endsWith('.m3u8') || lower.endsWith('.mpd');
}
