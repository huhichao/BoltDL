import { browser } from 'wxt/browser';
import { isChineseUi, t } from '../../lib/format';
import { getSettings } from '../../lib/storage';
import { DEFAULT_BRIDGE_PORT, type BridgeHealth, type RuntimeMessage } from '../../lib/types';

const zh = isChineseUi();

const elEnabled = document.getElementById('opt-enabled') as HTMLInputElement;
const elTorrents = document.getElementById('opt-torrents') as HTMLInputElement;
const elBypassPost = document.getElementById('opt-bypass-post') as HTMLInputElement;
const elOpenWindow = document.getElementById('opt-open-window') as HTMLInputElement;
const elNotifications = document.getElementById('opt-notifications') as HTMLInputElement;
const elPromptLaunch = document.getElementById('opt-prompt-launch') as HTMLInputElement;
const elMinSize = document.getElementById('opt-min-size') as HTMLInputElement;
const elExcludedExts = document.getElementById('opt-excluded-exts') as HTMLInputElement;
const elExcludedDomains = document.getElementById('opt-excluded-domains') as HTMLTextAreaElement;
const elPort = document.getElementById('opt-port') as HTMLInputElement;
const elToken = document.getElementById('opt-token') as HTMLInputElement;

const btnTest = document.getElementById('btn-test') as HTMLButtonElement;
const elConnResult = document.getElementById('conn-result') as HTMLSpanElement;
const btnSave = document.getElementById('btn-save') as HTMLButtonElement;
const elSaveToast = document.getElementById('save-toast') as HTMLSpanElement;

function localize(): void {
  (document.getElementById('opt-title') as HTMLElement).textContent = t('optTitle');
  (document.getElementById('opt-subtitle') as HTMLElement).textContent = zh
    ? '所有下载链接与登录 Cookie 仅发送至本机 127.0.0.1 的 BoltDL 进程。提示：按住 Alt（macOS 为 Option）点击链接可单次绕过接管。'
    : 'All URLs and cookies go strictly to your local 127.0.0.1 BoltDL app. Tip: Hold Alt (Option on macOS) while clicking to bypass interception once.';

  (document.getElementById('sec-interception') as HTMLElement).textContent = zh ? '下载接管规则' : 'Interception Rules';
  (document.getElementById('lbl-enabled') as HTMLElement).textContent = t('toggleAutoIntercept');
  (document.getElementById('lbl-torrents') as HTMLElement).textContent = zh
    ? '始终接管 .torrent 种子文件（在 BoltDL 中自动转 P2P 下载）'
    : 'Always intercept .torrent files (auto P2P in BoltDL)';
  (document.getElementById('lbl-bypass-post') as HTMLElement).textContent = zh
    ? '自动放行 POST 请求触发的下载（推荐，避免报表/导出失效）'
    : 'Bypass POST-initiated downloads (recommended for exports/banking)';
  (document.getElementById('lbl-open-window') as HTMLElement).textContent = zh
    ? '添加任务时自动置顶显示 BoltDL 桌面窗口'
    : 'Bring BoltDL window to front when adding downloads';
  (document.getElementById('lbl-notifications') as HTMLElement).textContent = zh
    ? '接管下载后显示桌面提示通知'
    : 'Show notification when a download is sent to BoltDL';
  (document.getElementById('lbl-prompt-launch') as HTMLElement).textContent = zh
    ? '下载时若桌面端未启动，弹窗询问是否启动（拒绝则自动回退浏览器下载）'
    : 'Prompt to launch BoltDL when offline (declining falls back to browser)';
  (document.getElementById('lbl-min-size') as HTMLElement).textContent = zh
    ? '最小接管文件体积（KB，0 表示接管全部）'
    : 'Minimum file size to intercept (KB, 0 = all)';
  (document.getElementById('lbl-excluded-exts') as HTMLElement).textContent = zh
    ? '不接管的文件后缀（英文逗号分隔）'
    : 'Excluded extensions (comma-separated)';
  (document.getElementById('lbl-excluded-domains') as HTMLElement).textContent = zh
    ? '不接管的域名列表（每行一个，支持 *.example.com）'
    : 'Excluded domains (one per line, supports *.example.com)';

  (document.getElementById('sec-connection') as HTMLElement).textContent = zh ? '桌面端本地接口' : 'Desktop Bridge Connection';
  (document.getElementById('lbl-port') as HTMLElement).textContent = zh
    ? '本地接口端口（默认 16789，冲突自动顺延检测）'
    : 'Local Bridge Port (default 16789, auto-scans +0..+4)';
  (document.getElementById('lbl-token') as HTMLElement).textContent = zh
    ? '可选 API 密钥（默认留空即免配置直连）'
    : 'Optional API Token (leave blank by default)';

  btnTest.textContent = t('optTestConn');
  btnSave.textContent = t('optSave');
}

async function sendMsg<T>(msg: RuntimeMessage): Promise<T> {
  return (await browser.runtime.sendMessage(msg)) as T;
}

async function loadForm(): Promise<void> {
  const s = await getSettings();
  elEnabled.checked = s.enabled;
  elTorrents.checked = s.interceptTorrents;
  elBypassPost.checked = s.bypassPostRequests;
  elOpenWindow.checked = s.openWindowOnAdd;
  elNotifications.checked = s.showNotifications;
  elPromptLaunch.checked = s.promptLaunchWhenOffline;
  elMinSize.value = String(s.minFileSizeKb);
  elExcludedExts.value = s.excludedExtensions.join(', ');
  elExcludedDomains.value = s.excludedDomains.join('\n');
  elPort.value = String(s.port);
  elToken.value = s.token;
}

async function saveForm(): Promise<void> {
  const parsedPort = Number.parseInt(elPort.value.trim(), 10);
  const port =
    Number.isFinite(parsedPort) && parsedPort >= 1024 && parsedPort <= 65535
      ? parsedPort
      : DEFAULT_BRIDGE_PORT;
  const parsedMin = Number.parseInt(elMinSize.value.trim(), 10);
  const minFileSizeKb = Number.isFinite(parsedMin) && parsedMin >= 0 ? parsedMin : 0;

  const excludedExtensions = elExcludedExts.value
    .split(/[,;\s]+/)
    .map((x) => x.trim().replace(/^\./, '').toLowerCase())
    .filter(Boolean);

  const excludedDomains = elExcludedDomains.value
    .split(/\r?\n/)
    .map((x) => x.trim().toLowerCase())
    .filter(Boolean);

  await sendMsg({
    type: 'UPDATE_SETTINGS',
    patch: {
      enabled: elEnabled.checked,
      interceptTorrents: elTorrents.checked,
      bypassPostRequests: elBypassPost.checked,
      openWindowOnAdd: elOpenWindow.checked,
      showNotifications: elNotifications.checked,
      promptLaunchWhenOffline: elPromptLaunch.checked,
      minFileSizeKb,
      excludedExtensions,
      excludedDomains,
      port,
      token: elToken.value.trim(),
    },
  });

  elPort.value = String(port);
  elSaveToast.textContent = t('optSaved');
  window.setTimeout(() => {
    elSaveToast.textContent = '';
  }, 2200);
}

async function testConnection(): Promise<void> {
  const parsedPort = Number.parseInt(elPort.value.trim(), 10);
  const port =
    Number.isFinite(parsedPort) && parsedPort >= 1024 && parsedPort <= 65535
      ? parsedPort
      : DEFAULT_BRIDGE_PORT;
  elConnResult.className = 'conn-result';
  elConnResult.textContent = zh ? '检测中...' : 'Testing...';

  const res = await sendMsg<{ ok: boolean; health: BridgeHealth | null; port: number | null }>({
    type: 'TEST_CONNECTION',
    port,
    token: elToken.value.trim(),
  });

  if (res.ok && res.health && res.port) {
    if (res.health.auth_required) {
      elConnResult.className = 'conn-result err';
      elConnResult.textContent = zh
        ? '已找到 BoltDL，但 API 密钥不匹配。'
        : 'BoltDL reached, but API token is invalid.';
    } else {
      elConnResult.className = 'conn-result ok';
      elConnResult.textContent = t('optConnOk', [res.health.version, String(res.port)]);
    }
  } else {
    elConnResult.className = 'conn-result err';
    elConnResult.textContent = t('optConnFail');
  }
}

btnSave.addEventListener('click', () => {
  void saveForm();
});

btnTest.addEventListener('click', () => {
  void testConnection();
});

localize();
void loadForm();
