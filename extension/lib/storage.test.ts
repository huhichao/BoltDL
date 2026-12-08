import { afterEach, describe, expect, it, vi } from 'vitest';

function makeMemoryStorageArea() {
  const data = new Map<string, unknown>();
  return {
    async get(key: string) {
      return data.has(key) ? { [key]: data.get(key) } : {};
    },
    async set(items: Record<string, unknown>) {
      for (const [k, v] of Object.entries(items)) {
        data.set(k, v);
      }
    },
    async remove(key: string) {
      data.delete(key);
    },
  };
}

describe('storage Firefox MV2 browser namespace compatibility', () => {
  const origBrowser = (globalThis as Record<string, unknown>).browser;
  const origChrome = (globalThis as Record<string, unknown>).chrome;

  afterEach(() => {
    vi.resetModules();
    if (origBrowser === undefined) {
      delete (globalThis as Record<string, unknown>).browser;
    } else {
      (globalThis as Record<string, unknown>).browser = origBrowser;
    }
    if (origChrome === undefined) {
      delete (globalThis as Record<string, unknown>).chrome;
    } else {
      (globalThis as Record<string, unknown>).chrome = origChrome;
    }
  });

  it('uses Promise-based globalThis.browser in Firefox MV2 even when chrome.* returns undefined', async () => {
    const localArea = makeMemoryStorageArea();
    const sessionArea = makeMemoryStorageArea();

    // Simulate Firefox MV2: `browser.*` returns Promises; `chrome.*` is callback-only and returns undefined.
    (globalThis as Record<string, unknown>).browser = {
      runtime: { id: 'boltdl-extension@huhichao.github.io' },
      storage: { local: localArea, session: sessionArea },
    };
    (globalThis as Record<string, unknown>).chrome = {
      runtime: { id: 'boltdl-extension@huhichao.github.io' },
      storage: {
        local: {
          get: () => undefined,
          set: () => undefined,
          remove: () => undefined,
        },
      },
    };

    vi.resetModules();
    const storage = await import('./storage');

    expect(await storage.isAltBypassActive()).toBe(false);
    await storage.setAltBypassWindow(5000);
    expect(await storage.isAltBypassActive()).toBe(true);

    const defaults = await storage.getSettings();
    expect(defaults.enabled).toBe(true);

    const updated = await storage.saveSettings({ port: 16790 });
    expect(updated.port).toBe(16790);
    expect((await storage.getSettings()).port).toBe(16790);
  });
});
