import { describe, expect, it } from 'vitest';
import { detectSniffedMedia } from './media';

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
});
