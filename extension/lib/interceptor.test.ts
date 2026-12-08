import { describe, expect, it } from 'vitest';
import {
  classifyGrabbedUrl,
  extractExtension,
  extractFilenameBasename,
  extractLinksFromSelection,
  isHostExcluded,
  pickIncognitoCookieStoreId,
  resolveDownloadFileSize,
  shouldInterceptDownload,
} from './interceptor';
import { DEFAULT_SETTINGS } from './types';

describe('interceptor rules', () => {
  it('intercepts standard http/https large downloads', () => {
    const res = shouldInterceptDownload(
      {
        url: 'https://releases.example.com/app-v2.dmg',
        filename: 'app-v2.dmg',
        fileSize: 50 * 1024 * 1024,
        httpMethod: 'GET',
      },
      DEFAULT_SETTINGS,
    );
    expect(res.intercept).toBe(true);
  });

  it('skips blob, data, localhost, POST, and tiny files', () => {
    expect(
      shouldInterceptDownload({ url: 'blob:https://app.com/abc', fileSize: 5_000_000 }, DEFAULT_SETTINGS)
        .intercept,
    ).toBe(false);
    expect(
      shouldInterceptDownload({ url: 'http://127.0.0.1:8080/export.zip', fileSize: 5_000_000 }, DEFAULT_SETTINGS)
        .intercept,
    ).toBe(false);
    expect(
      shouldInterceptDownload(
        { url: 'https://bank.example.com/export', httpMethod: 'POST', fileSize: 5_000_000 },
        DEFAULT_SETTINGS,
      ).intercept,
    ).toBe(false);
    expect(
      shouldInterceptDownload(
        { url: 'https://cdn.example.com/icon.png', filename: 'icon.png', fileSize: 20 * 1024 },
        DEFAULT_SETTINGS,
      ).intercept,
    ).toBe(false);
  });

  it('always intercepts .torrent even when smaller than minFileSizeKb', () => {
    const res = shouldInterceptDownload(
      {
        url: 'https://linux.example.org/distro.torrent',
        filename: 'distro.torrent',
        fileSize: 32 * 1024,
      },
      DEFAULT_SETTINGS,
    );
    expect(res.intercept).toBe(true);
    expect(res.reason).toBe('torrent');
  });

  it('respects domain exclusion for both download host and referrer host', () => {
    const settings = { ...DEFAULT_SETTINGS, excludedDomains: ['github.com', '*.internal.corp'] };
    expect(isHostExcluded('objects.github.com', settings.excludedDomains)).toBe(true);
    expect(isHostExcluded('sub.internal.corp', settings.excludedDomains)).toBe(true);
    expect(
      shouldInterceptDownload(
        {
          url: 'https://cdn.other.net/archive.zip',
          referrer: 'https://github.com/org/repo/releases',
          fileSize: 20 * 1024 * 1024,
        },
        settings,
      ).intercept,
    ).toBe(false);
  });

  it('extracts extensions and classifies grabbed resources cleanly', () => {
    expect(extractExtension('report.final.pdf', 'https://a.com/dl?id=1')).toBe('pdf');
    expect(extractExtension(undefined, 'https://a.com/files/archive.tar.gz?token=1')).toBe('gz');

    const grabbed = classifyGrabbedUrl('https://cdn.example.com/BoltDL-0.2.0.dmg?sig=1');
    expect(grabbed).toEqual({
      url: 'https://cdn.example.com/BoltDL-0.2.0.dmg?sig=1',
      filename: 'BoltDL-0.2.0.dmg',
      ext: 'dmg',
      category: 'installer',
    });

    const magnet = classifyGrabbedUrl('magnet:?xt=urn:btih:abc123&dn=Ubuntu+ISO');
    expect(magnet?.category).toBe('torrent');
    expect(magnet?.filename).toBe('Ubuntu ISO');
  });

  it('extracts multi-line links and magnets from selected text', () => {
    const links = extractLinksFromSelection(`
      Check https://example.com/a.zip,
      magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567
      and thunder://QUFodHRwczovL2V4YW1wbGUuY29tL2IuemlwWlo=
    `);
    expect(links).toHaveLength(3);
    expect(links[0]).toBe('https://example.com/a.zip');
  });

  it('normalizes Firefox full-path filenames, unknown download sizes, and cookie store IDs', () => {
    expect(extractFilenameBasename('/Users/chao/Downloads/ubuntu-24.04.iso')).toBe('ubuntu-24.04.iso');
    expect(extractFilenameBasename('C:\\Users\\chao\\Downloads\\setup.exe')).toBe('setup.exe');
    expect(extractFilenameBasename('archive.zip')).toBe('archive.zip');
    expect(extractFilenameBasename('   ')).toBeUndefined();

    expect(resolveDownloadFileSize(10_000_000, 10_000_000)).toBe(10_000_000);
    expect(resolveDownloadFileSize(-1, 5_000_000)).toBe(5_000_000);
    expect(resolveDownloadFileSize(0, 5_000_000)).toBe(5_000_000);
    expect(resolveDownloadFileSize(-1, -1)).toBe(-1);
    expect(resolveDownloadFileSize(0, -1)).toBe(-1);
    expect(resolveDownloadFileSize(0, 0)).toBe(0);

    expect(
      pickIncognitoCookieStoreId([
        { id: 'firefox-default' },
        { id: 'firefox-container-1' },
        { id: 'firefox-private' },
      ]),
    ).toBe('firefox-private');
    expect(
      pickIncognitoCookieStoreId([{ id: 'firefox-default' }, { id: 'firefox-container-1' }]),
    ).toBeUndefined();
    expect(pickIncognitoCookieStoreId([{ id: '0' }, { id: '1' }])).toBe('1');
  });
});
