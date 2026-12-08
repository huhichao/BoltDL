import { browser } from 'wxt/browser';
import { formatBytes, isChineseUi } from '../../lib/format';
import type { PendingWakeupInfo, RuntimeMessage } from '../../lib/types';

const zh = isChineseUi();
const params = new URLSearchParams(window.location.search);
const reqId = params.get('reqId') ?? '';

const elTitle = document.getElementById('wk-title') as HTMLHeadingElement;
const elDesc = document.getElementById('wk-desc') as HTMLParagraphElement;
const elFilename = document.getElementById('wk-filename') as HTMLDivElement;
const elMeta = document.getElementById('wk-meta') as HTMLDivElement;
const elStatus = document.getElementById('wk-status') as HTMLDivElement;
const btnBrowser = document.getElementById('btn-browser') as HTMLButtonElement;
const btnLaunch = document.getElementById('btn-launch') as HTMLButtonElement;

let decided = false;

function applyLabels(): void {
  document.title = zh ? '启动 BoltDL' : 'Launch BoltDL';
  elTitle.textContent = zh ? 'BoltDL 桌面端未运行' : 'BoltDL Desktop is Offline';
  elDesc.textContent = zh
    ? '是否启动 BoltDL 接管本次下载？点击「改用浏览器下载」或关闭窗口将自动回退浏览器原生下载。'
    : 'Launch BoltDL to accelerate this download? Declining or closing this window continues in your browser.';
  btnBrowser.textContent = zh ? '改用浏览器下载' : 'Use Browser';
  btnLaunch.textContent = zh ? '启动 BoltDL 并下载' : 'Launch BoltDL';
}

async function sendMsg<T>(msg: RuntimeMessage): Promise<T> {
  return (await browser.runtime.sendMessage(msg)) as T;
}

function setStatus(text: string, isError = false): void {
  elStatus.textContent = text;
  elStatus.classList.toggle('error', isError);
  elStatus.classList.remove('hidden');
}

async function finish(action: 'boltdl' | 'browser'): Promise<void> {
  if (decided) return;
  decided = true;
  try {
    await sendMsg({ type: 'WAKEUP_DECISION', reqId, action });
  } catch {
    // Ignore
  }
  window.close();
}

async function waitForBridge(timeoutMs: number): Promise<boolean> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (decided) return false;
    try {
      const res = await sendMsg<{ online: boolean }>({ type: 'CHECK_BRIDGE_ONLINE' });
      if (res?.online) return true;
    } catch {
      // Retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  return false;
}

async function handleLaunch(): Promise<void> {
  btnLaunch.disabled = true;
  btnLaunch.textContent = zh ? '正在启动...' : 'Launching...';
  setStatus(
    zh ? '正在唤醒 BoltDL，请在系统弹窗中允许打开…' : 'Waking BoltDL — allow opening if prompted…',
    false,
  );

  // Trigger custom URL protocol without unloading this prompt page.
  const a = document.createElement('a');
  a.href = 'boltdl://open';
  a.click();

  const online = await waitForBridge(6000);
  if (decided) return;

  if (online) {
    setStatus(zh ? '已连接 BoltDL，正在移交下载…' : 'Connected! Handing off download…', false);
    await finish('boltdl');
    return;
  }

  btnLaunch.disabled = false;
  btnLaunch.textContent = zh ? '重试启动' : 'Retry Launch';
  setStatus(
    zh
      ? '未能自动启动 BoltDL（未安装或被取消）。可点「重试启动」或「改用浏览器下载」。'
      : 'Could not launch BoltDL (not installed or cancelled). Retry or continue in browser.',
    true,
  );
}

btnBrowser.addEventListener('click', () => {
  void finish('browser');
});

btnLaunch.addEventListener('click', () => {
  void handleLaunch();
});

window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') {
    void finish('browser');
  }
});

applyLabels();

void (async () => {
  if (!reqId) {
    window.close();
    return;
  }
  const info = await sendMsg<PendingWakeupInfo | null>({ type: 'GET_WAKEUP_INFO', reqId });
  if (!info) {
    window.close();
    return;
  }
  elFilename.textContent = info.filename;
  elFilename.title = info.filename;
  const sizePart = info.fileSize && info.fileSize > 0 ? `${formatBytes(info.fileSize)} · ` : '';
  elMeta.textContent = `${sizePart}${info.url}`;
})();
