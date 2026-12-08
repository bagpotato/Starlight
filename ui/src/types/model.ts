/**
 * Domain data model matching PLAN.md §5, §6, §7, §8, §9, §10.
 * Settings / downloads / permissions / export shapes come from the ts-rs
 * bindings in crates/sl-ipc/bindings (see ./generated.ts).
 */
import type { EditGridStyle } from '../grid/editGridConfig';
import type {
  CoreDensity,
  CoreExportBundle,
  CoreSettings,
  CoreTheme,
  DownloadState,
  NewCardPlacement,
} from './generated';

export type CardId = string;
export type SpaceId = string;
export type ProfileId = string;
export type Breakpoint = 'xl' | 'lg' | 'md' | 'sm';

/** Default profile id created by sl-core first migration */
export const DEFAULT_PROFILE_ID: ProfileId = 'default';

export interface Profile {
  id: ProfileId;
  name: string;
  private: boolean;
}

export interface LayoutItem {
  i: CardId;
  x: number;
  y: number;
  w: number;
  h: number;
}

export type WallpaperKind = 'mica' | 'acrylic' | 'solid' | 'gradient' | 'image' | 'video';

export interface WallpaperConfig {
  kind: WallpaperKind;
  value?: string; // color hex, CSS gradient, image URL/data-url, or StarVid id
  opacity?: number;
  autoRotate?: boolean;
  rotateSeconds?: number;
}

export interface Space {
  id: SpaceId;
  profileId: ProfileId;
  name: string;
  accent: string;
  /** 0-based display order for the bottom space dots bar (docs/contract-changes.md) */
  order: number;
  wallpaper?: WallpaperConfig;
  layouts: Partial<Record<Breakpoint, LayoutItem[]>>;
  pinnedCardIds?: CardId[];
}

export interface ExportSpace {
  id: SpaceId;
  name: string;
  accent: string;
  order: number;
  wallpaper?: WallpaperConfig;
  pinnedCardIds?: CardId[];
}

/** Exported bundle: the sl-core `ExportBundle` (exportedAt in ms, core settings). */
export type ExportBundle = CoreExportBundle;

export interface WebCard {
  id: CardId;
  kind: 'web';
  url: string;
  title?: string;
  pill?: string;
  muted?: boolean;
  zoom?: number;
  suspended?: boolean;
  cardTint?: string;
}

export interface WidgetCard {
  id: CardId;
  kind: 'widget';
  widgetId: string;
  title?: string;
  instanceSettings: Record<string, unknown>;
  pill?: string;
  cardTint?: string;
}

export interface GroupCard {
  id: CardId;
  kind: 'group';
  title: string;
  pill?: string;
  childLayout: LayoutItem[];
  cardTint?: string;
}

export type Card = WebCard | WidgetCard | GroupCard;

export interface WebTileRuntimeState {
  id: CardId;
  url: string;
  title: string;
  favicon?: string;
  loading: boolean;
  loadProgress: number;
  canBack: boolean;
  canForward: boolean;
  audioPlaying: boolean;
  muted: boolean;
  security: 'secure' | 'insecure' | 'error';
  crashed?: string;
  snapshotUrl?: string;
  fullscreen?: boolean;
  /** Requests blocked by the ad blocker on the current page (`tile.blockedCount`). */
  blockedCount?: number;
}

export type ThemeMode = CoreTheme;
export type DensityMode = CoreDensity;
export type { EditGridStyle, NewCardPlacement };

export interface ShortcutMap {
  commandPalette: string;
  newCard: string;
  editMode: string;
  closeCard: string;
  undo: string;
  redo: string;
  toggleRail: string;
}

/** UI-only settings that sl-core does not know about (kept in `ui.state`). */
export interface UiOnlySettings {
  fontFamily: string;
  shortcuts: ShortcutMap;
  passwordAutosave: boolean;
  autofillEnabled: boolean;
  adblockEnabled: boolean;
  tourCompleted: boolean;
  /** Zoom remembered per site (`host` → factor), never for private spaces. */
  siteZoom: Record<string, number>;
  /** Edit mode background grid appearance & wave animation. */
  editGridStyle: EditGridStyle;
  editGridDotSize: number;
  editGridOpacity: number;
  editGridColor: string;
  editGridWave: boolean;
}

/**
 * Settings = sl-core `Settings` (same field names/values: `radius`, `shadow`
 * 0..1, `density: 'comfortable'`, `searchEngine` URL template,
 * `newCardPlacement`) + UI-only fields.
 */
export type AppSettings = CoreSettings & UiOnlySettings;

export interface HistoryEntry {
  id: string;
  url: string;
  title: string;
  favicon?: string;
  visitedAt: number;
  /** Profile of the space the page was visited in (absent = default). */
  profileId?: ProfileId;
}

export interface BookmarkEntry {
  id: string;
  url: string;
  title: string;
  folder?: string;
  favicon?: string;
  createdAt: number;
}

export interface DownloadEntry {
  id: string;
  url: string;
  file: string;
  received: number;
  /** `null` when the server did not send a length. */
  total: number | null;
  state: DownloadState;
  startedAt: number;
  /** Profile of the card that started it (absent = default). */
  profileId?: ProfileId;
}

export interface PermissionRequestItem {
  id: string; // card id
  /** `tile.permission.requestId` (u64 on the Rust side). */
  requestId: number;
  kind: string;
  origin: string;
  receivedAt?: number;
  anchorRect?: { x: number; y: number; w: number; h: number };
  /** `widget`: a `widget.permission` prompt (answered with `widget.permissionResponse`). */
  source?: 'tile' | 'widget';
  /** Name of the widget asking (widget prompts only). */
  widgetName?: string;
}

export interface PermissionRecord {
  origin: string;
  kind: string;
  allow: boolean;
  updatedAt: number;
}

export interface ContextMenuState {
  id: CardId;
  x: number;
  y: number;
  kind: string;
  linkUrl?: string;
  srcUrl?: string;
  selection?: string;
}

export interface ToastItem {
  id: string;
  message: string;
  actionLabel?: string;
  actionType?: 'undo-close' | 'open-downloads' | 'reload-card';
  actionPayload?: string;
  createdAt: number;
  durationMs?: number;
}

export type OverlayPanel =
  | null
  | 'palette'
  | 'settings'
  | 'widgets'
  | 'history'
  | 'bookmarks'
  | 'downloads'
  | 'tour'
  /** Find-in-page bar for `findCardId`. */
  | 'find'
  /** "Nuevo espacio" dialog (name + profile). */
  | 'newSpace'
  /** Confirmation before closing (wiping) the active private space. */
  | 'closePrivate'
  /** Edit-mode grid menu, anchored to its button (must paint above web tiles). */
  | 'editGrid';

export type SettingsTab =
  | 'apariencia'
  | 'espacios'
  | 'privacidad'
  | 'perfiles'
  | 'extensiones'
  | 'widgets'
  | 'atajos'
  | 'avanzado';

export interface PersistedState {
  version: number;
  profiles: Profile[];
  spaces: Space[];
  activeSpaceId: SpaceId;
  cards: Record<CardId, Card>;
  settings: AppSettings;
  history: HistoryEntry[];
  bookmarks: BookmarkEntry[];
  downloads: DownloadEntry[];
  permissions: PermissionRecord[];
}
