/**
 * Exact IPC protocol contracts matching docs/contracts.md
 */

import type {
  DownloadProgress,
  FindResult,
  PermissionKeyParams,
  Rect as GenRect,
  SessionRestored,
  SettingsSetParams,
  ShellKeys,
  ShellSetFocusModeParams,
  SnapshotResult,
  StoreBroadcast,
  TileAudio,
  TileContextMenu,
  TileCrashed,
  TileCreateParams as GenTileCreateParams,
  TileFindParams as GenTileFindParams,
  TileFocusChanged,
  TileFullscreen,
  TileGeometry as GenTileGeometry,
  TileIdParams as GenTileIdParams,
  TileLoadState,
  TileNav as GenTileNav,
  TileNavigateParams as GenTileNavigateParams,
  TileNavState,
  TileNavigationBlocked,
  TileNewWindow,
  TilePermission,
  TilePermissionResponseParams,
  TileSecurity,
  TileSetMutedParams as GenTileSetMutedParams,
  TileMediaParams as GenTileMediaParams,
  TileSetZoomParams as GenTileSetZoomParams,
  TileTitle,
  TileUrl,
  WindowCaptionButtonsParams,
  AdblockEnabledParams,
  AdblockSiteParams,
  ShellLaunch,
  AdblockState,
  TileBlockedCount,
  WidgetCardParams,
  WidgetDeveloperModeParams,
  WidgetEnabledParams,
  WidgetGrantParams,
  WidgetIdParams,
  WidgetInstallParams,
  WidgetMessageParams,
  WidgetOpenParams,
  WidgetOpenUrl,
  WidgetPackageInfo,
  WidgetPermissionPrompt,
  WidgetPermissionResponseParams,
  WidgetPortMessage,
  WidgetsChanged,
  WidgetsState,
  WidgetToast,
  WidgetUpdateParams,
  BrowserExtensionEnabledParams,
  BrowserExtensionIdParams,
  BrowserExtensionInfo,
  ClearBrowsingDataParams,
  CoreProfile,
  ExtensionInspectParams,
  ExtensionInstallParams,
  ExtensionPreview,
  ExtensionsListParams,
  ProfileDeleteParams,
  ShellSetReservedKeysParams,
  BrowserImportProgress,
  BrowserImportReport,
  BrowserImportRunParams,
  BrowserProfile,
} from './generated';
import type { CoreSettings } from './generated';

export type Layer = 'base' | 'overlay';
export type Rect = GenRect;
export type TileGeometry = GenTileGeometry;

// UI -> Rust
export interface CallMessage {
  kind: 'call';
  id: number;
  method: string;
  params: unknown;
}

export interface FrameMessage {
  kind: 'frame';
  seq: number;
  tiles: TileGeometry[];
}

export interface HitRegionsMessage {
  kind: 'hitRegions';
  layer: 'overlay';
  rects: Rect[];
}

export interface ReadyMessage {
  kind: 'ready';
  layer: Layer;
}

export type OutgoingMessage =
  | CallMessage
  | FrameMessage
  | HitRegionsMessage
  | ReadyMessage;

export type StoreErrorCode =
  | 'notFound'
  | 'invalidInput'
  | 'invalidTransition'
  | 'invalidImport'
  | 'schemaTooNew'
  | 'sqlite'
  | 'json'
  | 'io';

export interface ActivityHeatmap {
  /** 7x24 matrix: counts[0] = Monday, columns 0..23 = local hours */
  counts: number[][];
  max: number;
  total: number;
}

// Rust -> UI
export type ResultMessage =
  | { kind: 'result'; id: number; ok: true; value: unknown }
  | {
      kind: 'result';
      id: number;
      ok: false;
      error: { code: StoreErrorCode | string; message: string };
    };

export interface EventMessage<N extends string = string, P = unknown> {
  kind: 'event';
  name: N;
  payload: P;
}

export type IncomingMessage = ResultMessage | EventMessage;

export type TileNav = GenTileNav;
export type TileCreateParams = GenTileCreateParams;
export type TileNavigateParams = GenTileNavigateParams;
export type TileIdParams = GenTileIdParams;
export type TileSetMutedParams = GenTileSetMutedParams;
export type TileMediaParams = GenTileMediaParams;
export type TileSetZoomParams = GenTileSetZoomParams;
export type TileFindParams = GenTileFindParams;

type Empty = Record<string, never>;

export interface IpcMethodMap {
  'tile.create': { params: TileCreateParams; result: null };
  'tile.navigate': { params: TileNavigateParams; result: null };
  'tile.destroy': { params: TileIdParams; result: null };
  'tile.focus': { params: TileIdParams; result: null };
  'tile.setMuted': { params: TileSetMutedParams; result: null };
  'tile.media': { params: TileMediaParams; result: null };
  'tile.setZoom': { params: TileSetZoomParams; result: null };
  'tile.find': { params: TileFindParams; result: FindResult };
  'tile.print': { params: TileIdParams; result: null };
  'tile.devtools': { params: TileIdParams; result: null };
  'tile.suspend': { params: TileIdParams; result: null };
  'tile.resume': { params: TileIdParams; result: null };
  'tile.snapshot': { params: TileIdParams; result: SnapshotResult };
  'tile.permissionResponse': { params: TilePermissionResponseParams; result: null };
  'shell.focusUi': { params: { layer: Layer }; result: null };
  'shell.setFocusMode': { params: ShellSetFocusModeParams; result: null };
  'shell.setReservedKeys': { params: ShellSetReservedKeysParams; result: null };
  'window.minimize': { params: Empty; result: null };
  'window.maximize': { params: Empty; result: null };
  'window.close': { params: Empty; result: null };
  'window.startDrag': { params: Empty; result: null };
  'window.setCaptionButtons': { params: WindowCaptionButtonsParams; result: null };
  // Store methods (routed to sl-core in Rust, localStorage mock in browser)
  'store.loadState': { params: Empty; result: unknown };
  'store.saveState': { params: { state: unknown }; result: null };
  'store.getActivityHeatmap': { params: { tzOffsetMinutes: number }; result: ActivityHeatmap };
  'store.permissions.remove': { params: PermissionKeyParams; result: null };
  'store.settings.set': { params: SettingsSetParams; result: null };
  'store.broadcast': { params: { channel: string; payload: unknown }; result: null };
  'store.profiles.create': { params: { name: string; private?: boolean }; result: CoreProfile };
  'store.profiles.rename': { params: { id: string; name: string }; result: null };
  // Browser extensions (unpacked only: there is no Chrome Web Store in WebView2) and profiles.
  'extensions.list': { params: ExtensionsListParams; result: BrowserExtensionInfo[] };
  'extensions.inspect': { params: ExtensionInspectParams; result: ExtensionPreview | null };
  'extensions.install': { params: ExtensionInstallParams; result: BrowserExtensionInfo };
  'extensions.setEnabled': { params: BrowserExtensionEnabledParams; result: null };
  'extensions.remove': { params: BrowserExtensionIdParams; result: null };
  'profiles.delete': { params: ProfileDeleteParams; result: null };
  'profiles.clearData': { params: ClearBrowsingDataParams; result: null };
  'widgets.card': { params: WidgetIdParams; result: unknown };
  // Widget runtime (base layer only): the card's MessagePort relayed to the Rust broker.
  'widget.open': { params: WidgetOpenParams; result: unknown };
  'widget.message': { params: WidgetMessageParams; result: unknown };
  'widget.update': { params: WidgetUpdateParams; result: null };
  'widget.close': { params: WidgetCardParams; result: null };
  'widget.permissionResponse': { params: WidgetPermissionResponseParams; result: null };
  // Widget packages (both layers).
  'widgets.list': { params: Empty; result: WidgetsState };
  'widgets.install': { params: WidgetInstallParams; result: WidgetPackageInfo | null };
  'widgets.setEnabled': { params: WidgetEnabledParams; result: null };
  'widgets.uninstall': { params: WidgetIdParams; result: null };
  'widgets.setGrant': { params: WidgetGrantParams; result: null };
  'widgets.setDeveloperMode': { params: WidgetDeveloperModeParams; result: null };
  // Ad blocker (both layers).
  'adblock.getState': { params: Empty; result: AdblockState };
  'adblock.setEnabled': { params: AdblockEnabledParams; result: AdblockState };
  'adblock.allowSite': { params: AdblockSiteParams; result: AdblockState };
  'adblock.disallowSite': { params: AdblockSiteParams; result: AdblockState };
  // Browser import (overlay layer only: Ajustes). `import.run` replies when it ends.
  'import.detectBrowsers': { params: Empty; result: BrowserProfile[] };
  'import.run': { params: BrowserImportRunParams; result: BrowserImportReport };
  'import.cancel': { params: Empty; result: boolean };
}

export type IpcMethodName = keyof IpcMethodMap;

/** Event payloads, exactly as generated from `sl-ipc::events`. */
export interface IpcEventMap {
  'tile.title': TileTitle;
  'tile.favicon': TileUrl;
  'tile.url': TileUrl;
  'tile.loadState': TileLoadState;
  'tile.audio': TileAudio;
  'tile.security': TileSecurity;
  'tile.navState': TileNavState;
  'tile.newWindow': TileNewWindow;
  'tile.navigationBlocked': TileNavigationBlocked;
  'tile.contextMenu': TileContextMenu;
  'tile.permission': TilePermission;
  'tile.fullscreen': TileFullscreen;
  'tile.crashed': TileCrashed;
  'tile.focusChanged': TileFocusChanged;
  'download.progress': DownloadProgress;
  'shell.keys': ShellKeys;
  'store.broadcast': StoreBroadcast;
  'session.restored': SessionRestored;
  'tile.blockedCount': TileBlockedCount;
  'widget.message': WidgetPortMessage;
  'widget.permission': WidgetPermissionPrompt;
  'widget.toast': WidgetToast;
  'widget.openUrl': WidgetOpenUrl;
  'widgets.changed': WidgetsChanged;
  'shell.launch': ShellLaunch;
  'import.progress': BrowserImportProgress;
}

export type { AdblockState, WidgetPackageInfo, WidgetsState, BrowserExtensionInfo, ExtensionPreview };
export type { BrowserImportProgress, BrowserImportReport, BrowserImportRunParams, BrowserProfile };

export type IpcEventName = keyof IpcEventMap;

export type { CoreSettings };

declare global {
  interface Window {
    chrome?: {
      webview?: {
        postMessage(message: unknown): void;
        addEventListener(
          type: 'message',
          listener: (event: MessageEvent<IncomingMessage>) => void,
        ): void;
        removeEventListener(
          type: 'message',
          listener: (event: MessageEvent<IncomingMessage>) => void,
        ): void;
      };
    };
  }
}
