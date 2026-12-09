export interface ExtensionSettings {
  enabled: boolean;
  port: number;
  token: string;
  minFileSizeKb: number;
  excludedDomains: string[];
  excludedExtensions: string[];
  interceptTorrents: boolean;
  bypassPostRequests: boolean;
  openWindowOnAdd: boolean;
  showNotifications: boolean;
  promptLaunchWhenOffline: boolean;
}

export const DEFAULT_BRIDGE_PORT = 16789;
export const BRIDGE_PORT_SCAN_COUNT = 5;

export const DEFAULT_SETTINGS: ExtensionSettings = {
  enabled: true,
  port: DEFAULT_BRIDGE_PORT,
  token: '',
  minFileSizeKb: 1024, // 1 MB default: tiny files stay instant in browser
  excludedDomains: [],
  excludedExtensions: ['html', 'htm', 'mhtml', 'crx', 'xpi'],
  interceptTorrents: true,
  bypassPostRequests: true,
  openWindowOnAdd: false,
  showNotifications: true,
  promptLaunchWhenOffline: true,
};

export interface BridgeHealth {
  ok: boolean;
  app: string;
  version: string;
  port: number;
  active_count: number;
  completed_count: number;
  total_speed_bps: number;
  language: string;
  theme: string;
  auth_required: boolean;
  media_tools_ready?: boolean;
}

export interface BridgeTaskSummary {
  id: number;
  kind: 'http' | 'torrent' | 'media';
  filename: string;
  url: string;
  status: 'queued' | 'probing' | 'downloading' | 'paused' | 'completed' | 'failed' | 'canceled';
  phase?: string | null;
  status_detail?: string | null;
  indeterminate?: boolean;
  error: string | null;
  total_size: number | null;
  downloaded_bytes: number;
  speed_bps: number;
  eta_secs: number | null;
  progress: number;
  created_at: number;
}

export interface BridgeTasksResponse {
  ok: boolean;
  active_count: number;
  completed_count: number;
  total_speed_bps: number;
  tasks: BridgeTaskSummary[];
}

export interface EphemeralCookiePayload {
  domain: string;
  host_only: boolean;
  path: string;
  secure: boolean;
  http_only: boolean;
  expiration_date?: number | null;
  name: string;
  value: string;
}

export type MediaTrackKind = 'muxed' | 'video' | 'audio' | 'playlist';

export interface DownloadItemPayload {
  url: string;
  audio_url?: string;
  filename?: string;
  referrer?: string;
  headers?: Array<[string, string]>;
  media_mode?: 'auto' | 'force_http' | 'force_media';
  format_selector?: string;
  cookies?: EphemeralCookiePayload[];
}

export interface CreateDownloadsResponse {
  ok: boolean;
  task_ids: number[];
  errors: string[];
}

export type ResourceCategory =
  | 'archive'
  | 'installer'
  | 'video'
  | 'torrent'
  | 'document'
  | 'image'
  | 'other';

export interface GrabbedResource {
  url: string;
  audioUrl?: string;
  filename: string;
  ext: string;
  category: ResourceCategory;
  sizeBytes?: number | null;
  source?: 'dom' | 'network';
  trackKind?: MediaTrackKind;
}

export interface SniffedMediaItem {
  url: string;
  filename: string;
  contentType: string;
  sizeBytes: number | null;
  ext: string;
  tabId: number;
  pageUrl?: string;
  capturedAt: number;
  lastSeenAt?: number;
  hitCount?: number;
  trackKind?: MediaTrackKind;
}

export type PopupStatusResponse = {
  online: boolean;
  authRequired: boolean;
  health: BridgeHealth | null;
  tasks: BridgeTaskSummary[];
  settings: ExtensionSettings;
  activePort: number | null;
  currentHost: string | null;
  currentTabUrl: string | null;
  currentTabTitle: string | null;
  isCurrentVideoPage: boolean;
  sniffedMedia: SniffedMediaItem[];
};

export interface PendingWakeupInfo {
  reqId: string;
  filename: string;
  url: string;
  fileSize: number | null;
}

export type RuntimeMessage =
  | { type: 'GET_STATUS' }
  | { type: 'UPDATE_SETTINGS'; patch: Partial<ExtensionSettings> }
  | { type: 'TOGGLE_SITE_EXCLUSION'; host: string }
  | { type: 'ADD_DOWNLOADS'; items: DownloadItemPayload[]; openWindow?: boolean }
  | { type: 'DOWNLOAD_CURRENT_VIDEO' }
  | { type: 'TASK_ACTION'; id: number; action: 'pause' | 'resume' | 'cancel' | 'reveal' | 'open' }
  | { type: 'SHOW_DESKTOP_WINDOW' }
  | { type: 'TEST_CONNECTION'; port: number; token: string }
  | { type: 'SET_ALT_BYPASS'; durationMs: number }
  | { type: 'CLEAR_SNIFFED_MEDIA' }
  | { type: 'GET_WAKEUP_INFO'; reqId: string }
  | { type: 'CHECK_BRIDGE_ONLINE' }
  | { type: 'WAKEUP_DECISION'; reqId: string; action: 'boltdl' | 'browser' };
