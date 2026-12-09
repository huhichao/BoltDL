import { describe, expect, it } from 'vitest';
import {
  cleanPageTitle,
  detectSniffedMedia,
  findMatchingAudioTrack,
  isDirectCdnMediaUrl,
  isStreamOrVideoUrl,
  normalizeVideoPageUrl,
  pickBestSniffedMedia,
} from './media';

describe('network media sniffer', () => {
  it('captures mp4 video responses with content-length', () => {
    const item = detectSniffedMedia({
      url: 'https://cdn.video.example/stream/clip-1080p.mp4?token=xyz',
      tabId: 12,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'video/mp4' },
        { name: 'Content-Length', value: '15728640' },
      ],
    });
    expect(item).not.toBeNull();
    expect(item?.ext).toBe('mp4');
    expect(item?.filename).toBe('clip-1080p.mp4');
    expect(item?.sizeBytes).toBe(15728640);
  });

  it('captures small HLS m3u8 playlists even under 64KB', () => {
    const item = detectSniffedMedia({
      url: 'https://hls.example.com/live/master.m3u8',
      tabId: 3,
      statusCode: 200,
      responseHeaders: [
        { name: 'Content-Type', value: 'application/vnd.apple.mpegurl' },
        { name: 'Content-Length', value: '1024' },
      ],
    });
    expect(item).not.toBeNull();
    expect(item?.ext).toBe('m3u8');
  });

  it('filters out micro-segments (.ts/.m4s), tiny probes, non-2xx, and non-media', () => {
    expect(
      detectSniffedMedia({
        url: 'https://hls.example.com/seg-001.ts',
        tabId: 3,
        statusCode: 200,
        responseHeaders: [{ name: 'Content-Type', value: 'video/mp2t' }],
      }),
    ).toBeNull();

    expect(
      detectSniffedMedia({
        url: 'https://cdn.example.com/tiny-click.mp3',
        tabId: 3,
        statusCode: 200,
        responseHeaders: [
          { name: 'Content-Type', value: 'audio/mpeg' },
          { name: 'Content-Length', value: '4096' },
        ],
      }),
    ).toBeNull();

    expect(
      detectSniffedMedia({
        url: 'https://example.com/api/data.json',
        tabId: 3,
        statusCode: 200,
        responseHeaders: [{ name: 'Content-Type', value: 'application/json' }],
      }),
    ).toBeNull();
  });

  it('cleans notification prefixes and invalid filename characters from page titles', () => {
    expect(cleanPageTitle('(153) Rust Async Deep Dive')).toBe('Rust Async Deep Dive');
    expect(cleanPageTitle('Demo: Part 1 / 2?')).toBe('Demo Part 1 2');
  });

  it('identifies direct CDN media URLs and streaming playlists generically', () => {
    const directCdn =
      'https://cdn.example.com/video/tos/stream/obj123/?a=1988&mime_type=video_mp4';
    expect(isDirectCdnMediaUrl(directCdn)).toBe(true);
    expect(isStreamOrVideoUrl('https://cdn.example.com/live/master.m3u8')).toBe(true);
    expect(isStreamOrVideoUrl('https://cdn.example.com/dash/manifest.mpd')).toBe(true);
    expect(isStreamOrVideoUrl('https://huggingface.co/org/model')).toBe(false);
    expect(normalizeVideoPageUrl('  https://example.com/watch/123  ')).toBe(
      'https://example.com/watch/123',
    );
  });

  it('filters out query-sliced MSE chunks without Content-Range total', () => {
    expect(
      detectSniffedMedia({
        url: 'https://cdn.example.com/videoplayback?id=abc&range=0-131071',
        tabId: 4,
        statusCode: 200,
        responseHeaders: [
          { name: 'Content-Type', value: 'video/mp4' },
          { name: 'Content-Length', value: '131072' },
        ],
      }),
    ).toBeNull();
  });

  it('captures trailing-slash CDN video URLs with .mp4 filename', () => {
    const item = detectSniffedMedia({
      url: 'https://cdn.example.com/abc/video/tos/cn/oM07cvwAT1wI8AvijAMainsPCNsKIYhrjBE8Q/?a=6383&mime_type=video_mp4',
      tabId: 5,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'application/octet-stream' },
        { name: 'Content-Length', value: '5242880' },
      ],
    });
    expect(item).not.toBeNull();
    expect(item?.ext).toBe('mp4');
    expect(item?.filename).toBe('oM07cvwAT1wI8AvijAMainsPCNsKIYhrjBE8Q.mp4');
  });

  it('picks the best recent sniffed video stream over audio-only tracks', () => {
    const now = Date.now();
    const best = pickBestSniffedMedia([
      {
        url: 'https://cdn.example/audio.m4a',
        filename: 'audio.m4a',
        contentType: 'audio/mp4',
        sizeBytes: 500_000,
        ext: 'm4a',
        tabId: 1,
        capturedAt: now,
      },
      {
        url: 'https://cdn.example.com/video/tos/v1/?mime_type=video_mp4',
        filename: 'v1.mp4',
        contentType: 'video/mp4',
        sizeBytes: 4_500_000,
        ext: 'mp4',
        tabId: 1,
        capturedAt: now - 500,
      },
    ]);
    expect(best?.filename).toBe('v1.mp4');
  });

  it('uses Content-Range total length when 206 probe chunk is smaller than 64KB', () => {
    const item = detectSniffedMedia({
      url: 'https://cdn.example.com/abc/6b1a52f9/video/tos/cn/vid1/media-video-avc1/?mime_type=video_mp4',
      tabId: 7,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'video/mp4' },
        { name: 'Content-Length', value: '1024' },
        { name: 'Content-Range', value: 'bytes 0-1023/36977522' },
      ],
    });
    expect(item).not.toBeNull();
    expect(item?.sizeBytes).toBe(36977522);
    expect(item?.trackKind).toBe('video');
  });

  it('pairs separated video-only and audio-only DASH tracks across concurrent preloaded streams', () => {
    const now = Date.now();
    const v1 = detectSniffedMedia({
      url: 'https://cdn.example.com/aaa/6b1a52f9/video/tos/cn/obj1/media-video-avc1/?mime_type=video_mp4',
      tabId: 1,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'video/mp4' },
        { name: 'Content-Range', value: 'bytes 0-1023/36000000' },
      ],
    })!;
    const a1 = detectSniffedMedia({
      url: 'https://cdn.example.com/bbb/6b1a52f9/video/tos/cn/obj2/media-audio-und-mp4a/?mime_type=video_mp4',
      tabId: 1,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'video/mp4' },
        { name: 'Content-Range', value: 'bytes 0-1023/1500000' },
      ],
    })!;
    const a2 = detectSniffedMedia({
      url: 'https://cdn.example.com/ccc/6b1a52d3/video/tos/cn/obj3/media-audio-und-mp4a/?mime_type=video_mp4',
      tabId: 1,
      statusCode: 206,
      responseHeaders: [
        { name: 'Content-Type', value: 'video/mp4' },
        { name: 'Content-Range', value: 'bytes 0-1023/1100000' },
      ],
    })!;
    v1.capturedAt = now;
    a1.capturedAt = now + 50;
    a2.capturedAt = now + 40;

    expect(v1.trackKind).toBe('video');
    expect(a1.trackKind).toBe('audio');
    const matched = findMatchingAudioTrack(v1, [a2, a1, v1]);
    expect(matched?.url).toBe(a1.url);
  });

  it('prefers actively playing streams over larger single-hit prefetched streams', () => {
    const now = Date.now();
    const playing = {
      url: 'https://cdn.example.com/v-playing/media-video-avc1/',
      filename: 'playing.mp4',
      contentType: 'video/mp4',
      sizeBytes: 15_000_000,
      ext: 'mp4',
      tabId: 1,
      capturedAt: now - 5_000,
      lastSeenAt: now - 300,
      hitCount: 4,
      trackKind: 'video' as const,
    };
    const prefetched = {
      url: 'https://cdn.example.com/v-prefetched/media-video-avc1/',
      filename: 'prefetched.mp4',
      contentType: 'video/mp4',
      sizeBytes: 47_000_000,
      ext: 'mp4',
      tabId: 1,
      capturedAt: now - 200,
      lastSeenAt: now - 200,
      hitCount: 1,
      trackKind: 'video' as const,
    };
    expect(pickBestSniffedMedia([prefetched, playing])?.url).toBe(playing.url);
  });
});
