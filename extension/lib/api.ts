import {
  BRIDGE_PORT_SCAN_COUNT,
  DEFAULT_BRIDGE_PORT,
  type BridgeHealth,
  type BridgeTasksResponse,
  type CreateDownloadsResponse,
  type DownloadItemPayload,
} from './types';
import { getCachedPort, setCachedPort } from './storage';

const CLIENT_HEADER_VALUE = 'browser-extension';

async function fetchWithTimeout(
  url: string,
  init: RequestInit,
  timeoutMs: number,
): Promise<Response> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } finally {
    clearTimeout(timer);
  }
}

function buildHeaders(token: string, withJsonBody: boolean): Record<string, string> {
  const headers: Record<string, string> = {
    'X-BoltDL-Client': CLIENT_HEADER_VALUE,
  };
  if (withJsonBody) {
    headers['Content-Type'] = 'application/json';
  }
  const trimmed = token.trim();
  if (trimmed) {
    headers['X-BoltDL-Token'] = trimmed;
  }
  return headers;
}

export async function checkPortHealth(
  port: number,
  token: string,
  timeoutMs = 300,
): Promise<BridgeHealth | null> {
  try {
    const resp = await fetchWithTimeout(
      `http://127.0.0.1:${port}/api/v1/health`,
      {
        method: 'GET',
        headers: buildHeaders(token, false),
      },
      timeoutMs,
    );
    if (!resp.ok) return null;
    const data = (await resp.json()) as BridgeHealth;
    if (data && data.ok && data.app === 'BoltDL') {
      return data;
    }
    return null;
  } catch {
    return null;
  }
}

/**
 * Discovers the running BoltDL loopback bridge:
 * 1. Tries last cached port first (~2-5ms on loopback).
 * 2. Falls back to probing preferredPort..preferredPort+4 in parallel.
 */
export async function discoverBridge(
  preferredPort: number,
  token: string,
): Promise<{ port: number; health: BridgeHealth } | null> {
  const basePort = preferredPort >= 1024 ? preferredPort : DEFAULT_BRIDGE_PORT;
  const cached = await getCachedPort();

  if (cached && cached >= basePort && cached < basePort + BRIDGE_PORT_SCAN_COUNT) {
    const health = await checkPortHealth(cached, token, 260);
    if (health) {
      return { port: cached, health };
    }
  }

  const candidates: number[] = [];
  for (let i = 0; i < BRIDGE_PORT_SCAN_COUNT; i++) {
    const p = basePort + i;
    if (p <= 65535 && p !== cached) {
      candidates.push(p);
    }
  }
  if (cached && !candidates.includes(cached) && cached >= 1024) {
    candidates.unshift(cached);
  }

  const results = await Promise.all(
    candidates.map(async (p) => {
      const health = await checkPortHealth(p, token, 320);
      return health ? { port: p, health } : null;
    }),
  );

  const found = results.find((r): r is { port: number; health: BridgeHealth } => r !== null);
  if (found) {
    await setCachedPort(found.port);
    return found;
  }

  await setCachedPort(null);
  return null;
}

export async function fetchTasks(
  port: number,
  token: string,
  limit = 8,
): Promise<BridgeTasksResponse | null> {
  try {
    const resp = await fetchWithTimeout(
      `http://127.0.0.1:${port}/api/v1/tasks?limit=${limit}`,
      {
        method: 'GET',
        headers: buildHeaders(token, false),
      },
      600,
    );
    if (!resp.ok) return null;
    return (await resp.json()) as BridgeTasksResponse;
  } catch {
    return null;
  }
}

export async function sendDownloads(
  preferredPort: number,
  token: string,
  items: DownloadItemPayload[],
  openWindow: boolean,
): Promise<{ online: boolean; port: number | null; response: CreateDownloadsResponse | null }> {
  const discovered = await discoverBridge(preferredPort, token);
  if (!discovered) {
    return { online: false, port: null, response: null };
  }
  if (discovered.health.auth_required) {
    return {
      online: true,
      port: discovered.port,
      response: { ok: false, task_ids: [], errors: ['Invalid or missing API token'] },
    };
  }

  try {
    const resp = await fetchWithTimeout(
      `http://127.0.0.1:${discovered.port}/api/v1/downloads`,
      {
        method: 'POST',
        headers: buildHeaders(token, true),
        body: JSON.stringify({ items, open_window: openWindow }),
      },
      1200,
    );
    const data = (await resp.json()) as CreateDownloadsResponse;
    return { online: true, port: discovered.port, response: data };
  } catch {
    await setCachedPort(null);
    return { online: false, port: null, response: null };
  }
}

export async function sendTaskAction(
  preferredPort: number,
  token: string,
  id: number,
  action: 'pause' | 'resume' | 'cancel' | 'reveal' | 'open',
): Promise<boolean> {
  const discovered = await discoverBridge(preferredPort, token);
  if (!discovered || discovered.health.auth_required) return false;
  try {
    const resp = await fetchWithTimeout(
      `http://127.0.0.1:${discovered.port}/api/v1/tasks/${id}/${action}`,
      {
        method: 'POST',
        headers: buildHeaders(token, false),
      },
      800,
    );
    if (resp.ok) return true;
    // Graceful fallback when talking to an older desktop build that does not yet expose /open.
    if (action === 'open' && resp.status === 404) {
      const body = await resp.text().catch(() => '');
      if (body.includes('Unknown task action')) {
        return await sendTaskAction(discovered.port, token, id, 'reveal');
      }
    }
    return false;
  } catch {
    return false;
  }
}

export async function requestShowDesktopWindow(
  preferredPort: number,
  token: string,
): Promise<boolean> {
  const discovered = await discoverBridge(preferredPort, token);
  if (!discovered || discovered.health.auth_required) return false;
  try {
    const resp = await fetchWithTimeout(
      `http://127.0.0.1:${discovered.port}/api/v1/window/show`,
      {
        method: 'POST',
        headers: buildHeaders(token, false),
      },
      800,
    );
    return resp.ok;
  } catch {
    return false;
  }
}
