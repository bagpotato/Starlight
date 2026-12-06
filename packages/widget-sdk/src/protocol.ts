// Wire types. Mirrors crates/sl-widgets/bindings (ts-rs); test/bindings.test.ts checks they agree.

export const PROTOCOL_VERSION = 1;
export const SDK_VERSION = '0.1.0';
/** Type of the one-shot window message that carries the port. */
export const INIT_MESSAGE = 'starlight:init';

export type ErrorCode =
  | 'badParams'
  | 'unknownMethod'
  | 'permissionDenied'
  | 'permissionRequired'
  | 'quotaExceeded'
  | 'rateLimited'
  | 'networkBlocked'
  | 'networkError'
  | 'tooLarge'
  | 'timeout'
  | 'notFound'
  | 'unsupported'
  | 'notReady'
  | 'internal';

export const ERROR_CODES: readonly ErrorCode[] = [
  'badParams',
  'unknownMethod',
  'permissionDenied',
  'permissionRequired',
  'quotaExceeded',
  'rateLimited',
  'networkBlocked',
  'networkError',
  'tooLarge',
  'timeout',
  'notFound',
  'unsupported',
  'notReady',
  'internal',
];

export interface RpcError {
  code: ErrorCode;
  message: string;
  permission?: string;
}

export interface WidgetSize {
  w: number;
  h: number;
  widthPx: number;
  heightPx: number;
}

export interface PermissionState {
  permission: string;
  optional: boolean;
  granted: boolean;
}

export type ThemeTokens = Record<string, string>;
export type JsonObject = Record<string, unknown>;

export interface ReadyInfo {
  protocol: number;
  widgetId: string;
  instanceId: string;
  size: WidgetSize;
  theme: ThemeTokens;
  settings: JsonObject;
  permissions: PermissionState[];
}

export interface StorageChange {
  watchId: number;
  key: string;
  value: unknown;
}

export type WidgetEvent =
  | { name: 'resize'; data: WidgetSize }
  | { name: 'theme'; data: ThemeTokens }
  | { name: 'settings'; data: JsonObject }
  | { name: 'storage'; data: StorageChange }
  | { name: 'visibility'; data: { visible: boolean } }
  | { name: 'permissions'; data: PermissionState[] };

export type WidgetMessage =
  | { type: 'hello'; sdkVersion: string; protocol: number }
  | { type: 'call'; id: number; method: string; params?: unknown };

export type HostMessage =
  | ({ type: 'ready' } & ReadyInfo)
  | { type: 'result'; id: number; value?: unknown; error?: RpcError }
  | ({ type: 'event' } & WidgetEvent);

export type FetchMethod = 'GET' | 'HEAD' | 'POST';
export interface FetchParams {
  url: string;
  method?: FetchMethod;
  headers?: Array<[string, string]>;
  body?: string;
}
export interface FetchResult {
  status: number;
  url: string;
  headers: Array<[string, string]>;
  body: string;
  bodyEncoding: 'text' | 'base64';
  redirected: boolean;
}
export type ToastKind = 'info' | 'success' | 'warning' | 'error';
export interface HistoryItem {
  url: string;
  title: string;
  visitedAt: number;
}
export interface DownloadItem {
  id: string;
  fileName: string;
  state: string;
  receivedBytes: number;
  totalBytes: number | null;
}
export interface AudioTile {
  tileId: string;
  title: string;
  muted: boolean;
  playing: boolean;
}
export type AudioAction = 'play' | 'pause' | 'mute' | 'unmute';
export interface GeoPosition {
  latitude: number;
  longitude: number;
  accuracyM: number;
}
export interface SystemMetrics {
  cpuPercent: number;
  ramUsedGb: number;
  ramTotalGb: number;
  ramPercent: number;
  cores: number;
}

type Empty = Record<string, never>;

/** method → { params, result }. Same as the generated `WidgetRpcMethods`. */
export interface WidgetRpcMethods {
  'storage.get': { params: { key: string }; result: unknown };
  'storage.set': { params: { key: string; value: unknown }; result: null };
  'storage.delete': { params: { key: string }; result: null };
  'storage.keys': { params: Empty; result: string[] };
  'storage.watch': { params: { keys?: string[] }; result: { watchId: number } };
  'storage.unwatch': { params: { watchId: number }; result: null };
  'net.fetch': { params: FetchParams; result: FetchResult };
  'settings.get': { params: Empty; result: JsonObject };
  'theme.tokens': { params: Empty; result: ThemeTokens };
  'ui.openUrl': { params: { url: string }; result: null };
  'ui.toast': { params: { message: string; kind?: ToastKind }; result: null };
  'browser.history.search': { params: { query?: string; limit?: number }; result: HistoryItem[] };
  'browser.downloads.list': { params: { limit?: number }; result: DownloadItem[] };
  'browser.audio.list': { params: Empty; result: AudioTile[] };
  'browser.audio.control': { params: { tileId: string; action: AudioAction }; result: null };
  'geo.current': { params: Empty; result: GeoPosition };
  'system.metrics': { params: Empty; result: SystemMetrics };
  'permissions.query': { params: Empty; result: PermissionState[] };
  'permissions.request': { params: { permission: string }; result: { granted: boolean } };
}

export type WidgetMethod = keyof WidgetRpcMethods;

export const METHODS: readonly WidgetMethod[] = [
  'storage.get',
  'storage.set',
  'storage.delete',
  'storage.keys',
  'storage.watch',
  'storage.unwatch',
  'net.fetch',
  'settings.get',
  'theme.tokens',
  'ui.openUrl',
  'ui.toast',
  'browser.history.search',
  'browser.downloads.list',
  'browser.audio.list',
  'browser.audio.control',
  'geo.current',
  'system.metrics',
  'permissions.query',
  'permissions.request',
];
