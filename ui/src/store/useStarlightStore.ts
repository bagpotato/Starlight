import { create } from 'zustand';
import { immer } from 'zustand/middleware/immer';
import { moveCardInLayout } from '../grid/layoutEngine';
import { getMockBackend, ipc } from '../ipc';
import { isHexColor, isSafeWallpaperImage, MAX_USER_CSS_LENGTH } from '../security/css';
import { createDict, isPlainObject, sanitizeJsonValue } from '../security/objects';
import {
  ABOUT_BLANK,
  resolveOmniboxInput,
  safeImageSrc,
  sanitizeNavigationUrl,
} from '../security/url';
import {
  CARD_TINT_IDS,
  ImportError,
  pickCoreSettings,
  sanitizePersistedState,
  sanitizeSettingsPatch,
  validateImportBundle,
} from '../security/validate';
import { applyTheme } from '../theme/applyTheme';
import { getNextStarVid, getStarVidById, isValidStarVidId } from '../theme/starVids';
import type { TileNav } from '../types/contracts';
import {
  DEFAULT_PROFILE_ID,
  type AppSettings,
  type BookmarkEntry,
  type Breakpoint,
  type Card,
  type CardId,
  type ContextMenuState,
  type DownloadEntry,
  type GroupCard,
  type HistoryEntry,
  type LayoutItem,
  type OverlayPanel,
  type PermissionRecord,
  type PermissionRequestItem,
  type PersistedState,
  type Profile,
  type SettingsTab,
  type ShortcutMap,
  type Space,
  type SpaceId,
  type ToastItem,
  type WallpaperConfig,
  type WebCard,
  type WebTileRuntimeState,
  type WidgetCard,
} from '../types/model';
import { createSeedState, generateUuidV4, SEED_IDS } from './seedData';
import { canMoveBetweenSpaces, PRIVATE_MOVE_BLOCKED_MESSAGE } from './spacePrivacy';
import { AI_PANEL_TILE_ID } from '../base/aiAssistant';

const MAX_UNDO_HISTORY = 50;
const MAX_HISTORY_ENTRIES = 500;
const MAX_TOASTS = 5;
const PERSIST_DEBOUNCE_MS = 150;
const SYNC_DEBOUNCE_MS = 30;
export const MAX_PERMISSION_QUEUE = 8;
const POPUP_WINDOW_MS = 10_000;
const POPUP_MAX_PER_WINDOW = 4;

const BP_COLS: Record<Breakpoint, number> = {
  xl: 12,
  lg: 8,
  md: 6,
  sm: 4,
};

const SPACE_ACCENTS = ['#2F66F5', '#4F46E5', '#0E9F6E', '#D97706', '#E11D48', '#7C3AED', '#0284C7'];

const WINDOW_INSTANCE_ID = `win-${generateUuidV4()}`;

// ------------------------------------------------------------------ roles

/**
 * `base` (base.html, or the browser dev page that embeds the overlay) is the
 * single authority for mutating events, persistence and undo/redo. `overlay`
 * (overlay.html in WebView2) renders from `state:sync` snapshots and sends
 * every mutation to base as an intent (audit C4).
 */
export type StoreRole = 'base' | 'overlay';
let storeRole: StoreRole = 'base';

export function getStoreRole(): StoreRole {
  return storeRole;
}

export interface AnchorBox {
  left: number;
  top: number;
  width: number;
  height: number;
}

function sanitizeAnchor(raw: unknown): AnchorBox | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const { left, top, width, height } = raw as Record<string, unknown>;
  const ok = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n);
  return ok(left) && ok(top) && ok(width) && ok(height) ? { left, top, width, height } : null;
}

export interface UndoSnapshot {
  spaces: Space[];
  cards: Record<CardId, Card>;
  activeSpaceId: SpaceId;
}

export interface AddWebCardOptions {
  spaceId?: SpaceId;
  title?: string;
  pill?: string;
  w?: number;
  h?: number;
  x?: number;
  y?: number;
  focus?: boolean;
  /** Text typed by the user: may be resolved as a search with the configured engine. */
  typed?: boolean;
  /** Place the new card next to this one (tile.newWindow opener, context menu source). */
  afterCardId?: CardId;
}

export interface AddWidgetCardOptions {
  spaceId?: SpaceId;
  title?: string;
  pill?: string;
  instanceSettings?: Record<string, unknown>;
  w?: number;
  h?: number;
  x?: number;
  y?: number;
}

export interface ImportOptions {
  /** Apply the bundle's appearance settings (off by default). */
  applySettings?: boolean;
  /** Apply the bundle's user CSS (requires explicit confirmation). */
  applyUserCss?: boolean;
}

export type NewToastInput = Omit<ToastItem, 'id' | 'createdAt'> & {
  id?: string;
};

export interface StarlightState {
  hydrated: boolean;
  profiles: Profile[];
  spaces: Space[];
  activeSpaceId: SpaceId;
  cards: Record<CardId, Card>;
  settings: AppSettings;
  history: HistoryEntry[];
  bookmarks: BookmarkEntry[];
  downloads: DownloadEntry[];
  permissions: PermissionRecord[];
  webTiles: Record<CardId, WebTileRuntimeState>;
  editMode: boolean;
  editOriginCardId: CardId | null;
  selectedCardIds: CardId[];
  focusedCardId: CardId | null;
  keyboardFocusCardId: CardId | null;
  leftRailOpen: boolean;
  activeOverlay: OverlayPanel;
  /** Viewport box of the button that opened the `editGrid` overlay. */
  editGridAnchor: AnchorBox | null;
  settingsTab: SettingsTab;
  contextMenu: ContextMenuState | null;
  /** Pending `tile.permission` requests, oldest first (C5). */
  permissionQueue: PermissionRequestItem[];
  /** Head of `permissionQueue` (the one the dialog shows). */
  permissionRequest: PermissionRequestItem | null;
  /** Web card the find-in-page bar works on (`activeOverlay === 'find'`). */
  findCardId: CardId | null;
  toasts: ToastItem[];
  past: UndoSnapshot[];
  future: UndoSnapshot[];
}

export interface StarlightActions {
  hydrate: () => Promise<void>;
  setActiveSpace: (spaceId: SpaceId) => void;
  addSpace: (
    name?: string | null,
    accent?: string | null,
    isPrivate?: boolean | null,
    id?: SpaceId | null,
    profileId?: string | null,
  ) => SpaceId;
  /** Adds a profile created in sl-core (`store.profiles.create`). */
  addProfile: (profile: Profile) => void;
  /** Base: `store.profiles.create` + `addProfile` (from the overlay: an intent). */
  createProfile: (name: string) => void;
  renameProfile: (profileId: string, name: string) => void;
  /** Deletes a profile: its spaces and cards, then `profiles.delete` (wipes its WebView2 data). */
  removeProfile: (profileId: string) => void;
  /** Closes a private space: its tiles (and with them the InPrivate session) and everything it touched. */
  closePrivateSpace: (spaceId: SpaceId) => void;
  /** Clears the UI's own lists for "Borrar datos de navegación" (the host clears the rest). */
  clearLocalBrowsingData: (opts: LocalClearOptions) => void;
  openFind: (cardId?: CardId | null) => void;
  closeFind: () => void;
  /** Ctrl+Plus / Ctrl+Minus / Ctrl+0 on a web card (remembered per site). */
  zoomCard: (cardId: CardId, dir: 'in' | 'out' | 'reset') => void;
  updateSpace: (spaceId: SpaceId, patch: Partial<Pick<Space, 'name' | 'accent' | 'wallpaper'>>) => void;
  setSpaceVideoWallpaper: (
    spaceId: SpaceId,
    videoId: string,
    options?: { autoRotate?: boolean; rotateSeconds?: number },
  ) => void;
  cycleSpaceVideoWallpaper: (spaceId: SpaceId, direction?: 1 | -1) => void;
  moveSpace: (spaceId: SpaceId, delta: number) => void;
  deleteSpace: (spaceId: SpaceId) => void;
  setSpaceLayout: (
    spaceId: SpaceId,
    bp: Breakpoint,
    layout: LayoutItem[],
    pushUndo?: boolean,
    /** Layout to restore on undo when previews already mutated the store (A11). */
    undoBase?: LayoutItem[],
  ) => void;
  addWebCard: (url: string, opts?: AddWebCardOptions) => CardId | null;
  openFromOpener: (openerId: CardId, url: string, hostPrivate?: boolean | null) => CardId | null;
  addWidgetCard: (widgetId: string, opts?: AddWidgetCardOptions) => CardId;
  applyTemplateToSpace: (spaceId: SpaceId) => void;
  closeCard: (cardId: CardId) => void;
  closeSelectedCards: () => void;
  updateCard: (cardId: CardId, patch: Partial<WebCard> | Partial<WidgetCard> | Partial<GroupCard>) => void;
  updateWidgetSettings: (cardId: CardId, patch: Record<string, unknown>) => void;
  moveCardToSpace: (cardId: CardId, targetSpaceId: SpaceId) => void;
  moveSelectedToSpace: (targetSpaceId: SpaceId) => void;
  groupSelectedCards: (title?: string) => CardId | null;
  ungroupCard: (groupId: CardId) => void;
  togglePinCard: (cardId: CardId) => void;
  setGroupChildLayout: (groupId: CardId, childLayout: LayoutItem[]) => void;
  navigateCard: (cardId: CardId, nav: TileNav) => void;
  toggleMuteCard: (cardId: CardId) => void;
  suspendCard: (cardId: CardId) => void;
  resumeCard: (cardId: CardId) => void;
  updateWebTileRuntime: (cardId: CardId, patch: Partial<WebTileRuntimeState>) => void;
  setEditMode: (on: boolean, originCardId?: CardId | null) => void;
  toggleEditMode: (originCardId?: CardId | null) => void;
  setSelectedCards: (ids: CardId[]) => void;
  toggleSelectCard: (id: CardId, multi: boolean) => void;
  clearSelection: () => void;
  setFocusedCard: (cardId: CardId | null) => void;
  setKeyboardFocusCard: (cardId: CardId | null) => void;
  setLeftRailOpen: (open: boolean) => void;
  setActiveOverlay: (panel: OverlayPanel, settingsTab?: SettingsTab) => void;
  setSettingsTab: (tab: SettingsTab) => void;
  openEditGrid: (anchor: AnchorBox) => void;
  setContextMenu: (menu: ContextMenuState | null) => void;
  enqueuePermissionRequest: (req: PermissionRequestItem) => void;
  respondPermission: (requestId: number, allow: boolean, remember: boolean) => void;
  revokePermission: (origin: string, kind: string) => void;
  pushToast: (toast: NewToastInput) => string;
  dismissToast: (id: string) => void;
  undo: () => void;
  redo: () => void;
  updateSettings: (patch: Partial<AppSettings>) => void;
  importBundle: (bundle: unknown, options?: ImportOptions) => boolean;
  addBookmark: (url: string, title: string, folder?: string) => BookmarkEntry | null;
  removeBookmark: (id: string) => void;
  addHistory: (url: string, title: string, cardId?: CardId) => void;
  simulateDownload: (file?: string, url?: string) => string;
}

export type StarlightStore = StarlightState & StarlightActions;

export interface LocalClearOptions {
  profileId: string;
  /** ms since the epoch; absent = all time. */
  from?: number | null;
  to?: number | null;
  history?: boolean;
  downloads?: boolean;
  permissions?: boolean;
}

/** Chromium's zoom steps. */
export const ZOOM_STEPS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5] as const;

export function nextZoom(current: number, dir: 'in' | 'out' | 'reset'): number {
  if (dir === 'reset') return 1;
  const c = Number.isFinite(current) ? current : 1;
  if (dir === 'in') return ZOOM_STEPS.find((z) => z > c + 0.001) ?? ZOOM_STEPS[ZOOM_STEPS.length - 1]!;
  return [...ZOOM_STEPS].reverse().find((z) => z < c - 0.001) ?? ZOOM_STEPS[0]!;
}

/** Lowercase host of an http(s) URL (zoom memory key), or null. */
export function siteOf(url: string | undefined): string | null {
  if (!url) return null;
  try {
    const u = new URL(url);
    return u.protocol === 'http:' || u.protocol === 'https:' ? u.hostname.toLowerCase() : null;
  } catch {
    return null;
  }
}

function cloneJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function normalizeSpacesOrder(spaces: Space[]): Space[] {
  return spaces
    .map((space, idx) => ({
      ...space,
      order: typeof space.order === 'number' && Number.isFinite(space.order) ? space.order : idx,
    }))
    .sort((a, b) => a.order - b.order)
    .map((space, idx) => ({ ...space, order: idx }));
}

function sortAndReindexSpacesInPlace(spaces: Space[]): void {
  spaces.sort((a, b) => (a.order ?? 0) - (b.order ?? 0));
  spaces.forEach((space, idx) => {
    space.order = idx;
  });
}

function createInitialWebTile(card: WebCard): WebTileRuntimeState {
  return {
    id: card.id,
    url: card.url,
    title: card.title ?? card.url,
    loading: false,
    loadProgress: 1,
    canBack: false,
    canForward: false,
    audioPlaying: false,
    muted: Boolean(card.muted),
    security: card.url.toLowerCase().startsWith('https://') ? 'secure' : 'insecure',
  };
}

function buildWebTilesMap(
  cards: Record<CardId, Card>,
  existing: Record<CardId, WebTileRuntimeState> = {},
): Record<CardId, WebTileRuntimeState> {
  const next = createDict<WebTileRuntimeState>();
  for (const card of Object.values(cards)) {
    if (card.kind === 'web') {
      next[card.id] = existing[card.id] ?? createInitialWebTile(card);
    }
  }
  return next;
}

function getBottomY(layout: LayoutItem[]): number {
  let maxY = 0;
  for (const item of layout) {
    const bottom = item.y + item.h;
    if (bottom > maxY) maxY = bottom;
  }
  return maxY;
}

type Placement = { x: number; y: number } | 'end';

function appendCardToSpaceLayouts(
  space: Space,
  cardId: CardId,
  w: number,
  h: number,
  placement: Placement | ((bp: Breakpoint, list: LayoutItem[]) => Placement) = 'end',
  cardMap?: Record<CardId, Card>,
): void {
  const existingBps = Object.keys(space.layouts) as Breakpoint[];
  const bps: Breakpoint[] = existingBps.length > 0 ? existingBps : ['xl'];
  if (!bps.includes('xl')) bps.push('xl');

  for (const bp of bps) {
    const cols = BP_COLS[bp] ?? 12;
    const list = (space.layouts[bp] ?? []).map((it) => ({ ...it }));
    if (list.some((item) => item.i === cardId)) continue;
    const clampedW = Math.max(1, Math.min(w, cols));
    const where = typeof placement === 'function' ? placement(bp, list) : placement;
    if (where === 'end') {
      list.push({ i: cardId, x: 0, y: getBottomY(list), w: clampedW, h: Math.max(1, h) });
      space.layouts[bp] = list;
    } else {
      const x = Math.max(0, Math.min(Math.round(where.x), cols - clampedW));
      const y = Math.max(0, Math.round(where.y));
      list.push({ i: cardId, x, y, w: clampedW, h: Math.max(1, h) });
      // Resolve overlaps by pushing the others down (no vertical compaction).
      space.layouts[bp] = moveCardInLayout(list, cardId, x, y, cols, { freePlacement: true, cardMap });
    }
  }
}

function removeCardFromAllSpaces(spaces: Space[], cardId: CardId): { w: number; h: number } | null {
  let prevSize: { w: number; h: number } | null = null;
  for (const space of spaces) {
    for (const bp of Object.keys(space.layouts) as Breakpoint[]) {
      const list = space.layouts[bp];
      if (!list) continue;
      const found = list.find((item) => item.i === cardId);
      if (found && !prevSize) prevSize = { w: found.w, h: found.h };
      space.layouts[bp] = list.filter((item) => item.i !== cardId);
    }
    if (space.pinnedCardIds) {
      space.pinnedCardIds = space.pinnedCardIds.filter((id) => id !== cardId);
    }
  }
  return prevSize;
}

/** Top-level card ids of a space (union over breakpoints). */
function topLevelIds(space: Space): Set<CardId> {
  const ids = new Set<CardId>();
  for (const list of Object.values(space.layouts)) {
    for (const item of list ?? []) ids.add(item.i);
  }
  return ids;
}

/** cardId → spaceId, for top-level cards and group children. */
export function computeCardOwners(state: Pick<StarlightState, 'spaces' | 'cards'>): Map<CardId, SpaceId> {
  const owners = new Map<CardId, SpaceId>();
  for (const space of state.spaces) {
    for (const id of topLevelIds(space)) {
      if (owners.has(id)) continue;
      owners.set(id, space.id);
      const card = state.cards[id];
      if (card?.kind === 'group') {
        for (const child of card.childLayout) {
          if (!owners.has(child.i)) owners.set(child.i, space.id);
        }
      }
    }
  }
  return owners;
}

/** Whether `cardId` may move to `targetSpaceId` without crossing a privacy boundary (A10). */
function canMoveCardToSpace(
  state: Pick<StarlightState, 'spaces' | 'cards' | 'profiles'>,
  cardId: CardId,
  targetSpaceId: SpaceId,
): boolean {
  return canMoveBetweenSpaces(state.profiles, state.spaces, computeCardOwners(state).get(cardId), targetSpaceId);
}

/**
 * Space that receives pages opened by the AI side panel (`sl-ai-panel`, not a
 * card): its tile always runs in the default, non-private profile, so only a
 * space of that very profile qualifies — the active one if possible (MEDIO 14).
 */
function aiPanelTargetSpace(state: Pick<StarlightState, 'spaces' | 'profiles' | 'activeSpaceId'>): Space | undefined {
  const fits = (sp: Space) => sp.profileId === DEFAULT_PROFILE_ID && !profileContext(state, sp).private;
  const active = state.spaces.find((sp) => sp.id === state.activeSpaceId);
  if (active && fits(active)) return active;
  return [...state.spaces].sort((a, b) => a.order - b.order).find(fits);
}

/** Removes `cardId` from every group's child layout; returns its last child size. */
function detachFromGroups(state: Pick<StarlightState, 'cards'>, cardId: CardId): { w: number; h: number } | null {
  let childSize: { w: number; h: number } | null = null;
  for (const other of Object.values(state.cards)) {
    if (other.kind !== 'group') continue;
    const child = other.childLayout.find((c) => c.i === cardId);
    if (child) {
      childSize = { w: Math.max(3, child.w), h: Math.max(2, child.h) };
      other.childLayout = other.childLayout.filter((c) => c.i !== cardId);
    }
  }
  return childSize;
}

function findGroupOf(cards: Record<CardId, Card>, childId: CardId): GroupCard | undefined {
  for (const card of Object.values(cards)) {
    if (card.kind === 'group' && card.childLayout.some((c) => c.i === childId)) return card;
  }
  return undefined;
}

interface ProfileContext {
  profileId: string;
  private: boolean;
}

function profileContext(state: Pick<StarlightState, 'profiles'>, space: Space | undefined): ProfileContext {
  const profileId = space?.profileId ?? DEFAULT_PROFILE_ID;
  const profile = state.profiles.find((p) => p.id === profileId);
  return { profileId, private: Boolean(profile?.private) };
}

function cardProfileContext(state: StarlightState, cardId: CardId): ProfileContext | null {
  const spaceId = computeCardOwners(state).get(cardId);
  if (!spaceId) return null;
  return profileContext(state, state.spaces.find((s) => s.id === spaceId));
}

/** Profile of a card's space (`null` if the card is not in any space). */
export function cardProfileOf(
  state: Pick<StarlightState, 'spaces' | 'cards' | 'profiles'>,
  cardId: CardId,
): { profileId: string; private: boolean } | null {
  const spaceId = computeCardOwners(state).get(cardId);
  if (!spaceId) return null;
  return profileContext(state, state.spaces.find((s) => s.id === spaceId));
}

function captureSnapshot(state: Pick<StarlightState, 'spaces' | 'cards' | 'activeSpaceId'>): UndoSnapshot {
  return {
    spaces: cloneJson(state.spaces),
    cards: cloneJson(state.cards),
    activeSpaceId: state.activeSpaceId,
  };
}

function pushUndoSnapshot(state: StarlightState): void {
  state.past.push(captureSnapshot(state));
  if (state.past.length > MAX_UNDO_HISTORY) state.past.shift();
  state.future = [];
}

/**
 * Download ids started by tiles of private spaces (never written to disk) →
 * the private profile that started them, so closing one private space only
 * forgets its own downloads (audit BAJO 16).
 */
const privateDownloadIds = new Map<string, string>();

/** Private profile ids of a state. */
function privateProfileIds(state: Pick<StarlightState, 'profiles'>): Set<string> {
  return new Set(state.profiles.filter((p) => p.private).map((p) => p.id));
}

/**
 * What base writes to disk (`store.saveState`): the synced state minus everything private —
 * spaces of private profiles, the cards only they reach, the private profiles themselves and
 * downloads started in them. Private spaces are never saved to the session (the host strips
 * them again on its side).
 */
export function persistableState(state: StarlightState): PersistedState {
  const full = extractPersistedState(state);
  const priv = privateProfileIds(state);
  if (priv.size === 0 && privateDownloadIds.size === 0) return full;
  const spaces = full.spaces.filter((sp) => !priv.has(sp.profileId));
  const keep = computeCardOwners({ spaces, cards: full.cards });
  const cards = createDict<Card>();
  for (const [id, card] of Object.entries(full.cards)) {
    // Cards reached only from private spaces stay in memory, never on disk.
    // Orphans (no owner at all) are not written either: a card moved out of a
    // private space and left dangling must not reach disk (A10).
    if (keep.has(id)) cards[id] = card;
  }
  const activeSpaceId = spaces.some((sp) => sp.id === full.activeSpaceId) ? full.activeSpaceId : (spaces[0]?.id ?? '');
  return {
    ...full,
    profiles: full.profiles.filter((p) => !p.private),
    spaces,
    cards,
    activeSpaceId,
    downloads: full.downloads.filter(
      (d) => !privateDownloadIds.has(d.id) && (!d.profileId || !priv.has(d.profileId)),
    ),
    history: full.history.filter((h) => !h.profileId || !priv.has(h.profileId)),
  };
}

function extractPersistedState(state: StarlightState): PersistedState {
  return {
    version: 1,
    profiles: state.profiles,
    spaces: state.spaces,
    activeSpaceId: state.activeSpaceId,
    cards: state.cards,
    settings: state.settings,
    history: state.history,
    bookmarks: state.bookmarks,
    downloads: state.downloads,
    permissions: state.permissions,
  };
}

/** Clears every dangling reference to removed card ids (L10). */
function clearCardReferences(state: StarlightState, removed: ReadonlySet<CardId>): void {
  state.selectedCardIds = state.selectedCardIds.filter((id) => !removed.has(id));
  if (state.focusedCardId && removed.has(state.focusedCardId)) state.focusedCardId = null;
  if (state.keyboardFocusCardId && removed.has(state.keyboardFocusCardId)) state.keyboardFocusCardId = null;
  if (state.editOriginCardId && removed.has(state.editOriginCardId)) state.editOriginCardId = null;
  if (state.contextMenu && removed.has(state.contextMenu.id)) state.contextMenu = null;
  if (state.findCardId && removed.has(state.findCardId)) state.findCardId = null;
  for (const space of state.spaces) {
    if (space.pinnedCardIds) space.pinnedCardIds = space.pinnedCardIds.filter((id) => !removed.has(id));
  }
  for (const card of Object.values(state.cards)) {
    if (card.kind === 'group') card.childLayout = card.childLayout.filter((item) => !removed.has(item.i));
  }
}

/**
 * After undo/redo swapped `cards`: drops every UI reference to a card that no
 * longer exists (selection, focus, edit origin, context menu, find bar) —
 * redo used to keep a stale context menu / edit origin / find target (MEDIO 18).
 */
function clearDanglingReferences(state: StarlightState): void {
  const gone = new Set<CardId>();
  const check = (id: CardId | null | undefined) => {
    if (id && !state.cards[id]) gone.add(id);
  };
  state.selectedCardIds.forEach(check);
  check(state.focusedCardId);
  check(state.keyboardFocusCardId);
  check(state.editOriginCardId);
  check(state.contextMenu?.id);
  check(state.findCardId);
  if (gone.size > 0) clearCardReferences(state, gone);
}

function deleteCardsInPlace(state: StarlightState, ids: Iterable<CardId>): Set<CardId> {
  const removed = new Set<CardId>();
  for (const id of ids) {
    const card = state.cards[id];
    if (!card) continue;
    removed.add(id);
    if (card.kind === 'group') {
      for (const child of card.childLayout) removed.add(child.i);
    }
  }
  for (const id of removed) {
    removeCardFromAllSpaces(state.spaces, id);
    delete state.cards[id];
    delete state.webTiles[id];
  }
  clearCardReferences(state, removed);
  return removed;
}

/** A fresh empty space in the default profile (when the last space goes away). */
function blankSpace(state: Pick<StarlightState, 'spaces'>): Space {
  return {
    id: generateUuidV4(),
    profileId: DEFAULT_PROFILE_ID,
    name: 'Espacio',
    accent: SPACE_ACCENTS[0]!,
    order: state.spaces.length,
    wallpaper: { kind: 'mica' },
    layouts: { xl: [] },
    pinnedCardIds: [],
  };
}

function syncPermissionHead(state: StarlightState): void {
  state.permissionRequest = state.permissionQueue[0] ?? null;
}

// ------------------------------------------------------- persistence & sync

let persistTimer: ReturnType<typeof setTimeout> | null = null;
let lastCoreSettingsJson: string | null = null;

function schedulePersist(): void {
  // Only base persists, and never before hydration finished: a save racing
  // `hydrate()` could otherwise overwrite the DB with the seed (L8).
  if (storeRole !== 'base' || !useStarlightStore.getState().hydrated) return;
  if (persistTimer !== null) clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    persistTimer = null;
    const state = useStarlightStore.getState();
    if (!state.hydrated) return;
    const disk = persistableState(state);
    // A state made only of private spaces is never written (nothing to restore from it).
    if (disk.spaces.length > 0) void ipc.call('store.saveState', { state: disk }).catch(() => {});
    const core = pickCoreSettings(state.settings);
    const json = JSON.stringify(core);
    if (json !== lastCoreSettingsJson) {
      lastCoreSettingsJson = json;
      void ipc.call('store.settings.set', { settings: core }).catch(() => {});
    }
  }, PERSIST_DEBOUNCE_MS);
}

function broadcastChannel(channel: string, payload: unknown): void {
  void ipc
    .call('store.broadcast', {
      channel,
      payload: { senderId: WINDOW_INSTANCE_ID, data: payload },
    })
    .catch(() => {});
}

function applyCurrentTheme(state: Pick<StarlightState, 'settings' | 'spaces' | 'activeSpaceId'>): void {
  const activeSpace = state.spaces.find((s) => s.id === state.activeSpaceId);
  applyTheme(state.settings, activeSpace, { allowUserCss: storeRole === 'base' });
}

export const SYNC_CHANNEL = 'state:sync';
export const INTENT_CHANNEL = 'intent';

/** Actions the overlay forwards to base instead of executing locally. */
export const INTENT_ACTIONS = [
  'setActiveSpace',
  'addSpace',
  'addProfile',
  'createProfile',
  'renameProfile',
  'removeProfile',
  'closePrivateSpace',
  'clearLocalBrowsingData',
  'zoomCard',
  'updateSpace',
  'setSpaceVideoWallpaper',
  'cycleSpaceVideoWallpaper',
  'moveSpace',
  'deleteSpace',
  'setSpaceLayout',
  'addWebCard',
  'openFromOpener',
  'addWidgetCard',
  'applyTemplateToSpace',
  'closeCard',
  'closeSelectedCards',
  'updateCard',
  'updateWidgetSettings',
  'moveCardToSpace',
  'moveSelectedToSpace',
  'groupSelectedCards',
  'ungroupCard',
  'togglePinCard',
  'setGroupChildLayout',
  'navigateCard',
  'toggleMuteCard',
  'suspendCard',
  'resumeCard',
  'setEditMode',
  'toggleEditMode',
  'setSelectedCards',
  'toggleSelectCard',
  'clearSelection',
  'setFocusedCard',
  'setKeyboardFocusCard',
  'setLeftRailOpen',
  'enqueuePermissionRequest',
  'respondPermission',
  'revokePermission',
  'pushToast',
  'dismissToast',
  'undo',
  'redo',
  'updateSettings',
  'importBundle',
  'addBookmark',
  'removeBookmark',
  'addHistory',
  'simulateDownload',
] as const satisfies ReadonlyArray<keyof StarlightActions>;

type IntentAction = (typeof INTENT_ACTIONS)[number];
const INTENT_SET: ReadonlySet<string> = new Set<string>([...INTENT_ACTIONS, 'requestSync']);

function sendIntent(action: IntentAction | 'requestSync', args: unknown[]): void {
  broadcastChannel(INTENT_CHANNEL, { action, args });
}

interface SyncSnapshot {
  persisted: PersistedState;
  ui: {
    editMode: boolean;
    editOriginCardId: CardId | null;
    focusedCardId: CardId | null;
    keyboardFocusCardId: CardId | null;
    selectedCardIds: CardId[];
    leftRailOpen: boolean;
    toasts: ToastItem[];
    permissionQueue: PermissionRequestItem[];
    webTiles: Record<CardId, WebTileRuntimeState>;
  };
}

function buildSyncSnapshot(state: StarlightState): SyncSnapshot {
  return {
    persisted: extractPersistedState(state),
    ui: {
      editMode: state.editMode,
      editOriginCardId: state.editOriginCardId,
      focusedCardId: state.focusedCardId,
      keyboardFocusCardId: state.keyboardFocusCardId,
      selectedCardIds: state.selectedCardIds,
      leftRailOpen: state.leftRailOpen,
      toasts: state.toasts,
      permissionQueue: state.permissionQueue,
      webTiles: state.webTiles,
    },
  };
}

let syncTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleSync(immediate = false): void {
  if (storeRole !== 'base') return;
  if (syncTimer !== null) clearTimeout(syncTimer);
  syncTimer = setTimeout(
    () => {
      syncTimer = null;
      const state = useStarlightStore.getState();
      if (!state.hydrated) return;
      broadcastChannel(SYNC_CHANNEL, buildSyncSnapshot(state));
    },
    immediate ? 0 : SYNC_DEBOUNCE_MS,
  );
}

const TOAST_ACTIONS = new Set(['undo-close', 'open-downloads', 'reload-card']);

function sanitizeToasts(raw: unknown): ToastItem[] {
  if (!Array.isArray(raw)) return [];
  const out: ToastItem[] = [];
  for (const t of raw.slice(0, MAX_TOASTS)) {
    if (!isPlainObject(t) || typeof t.id !== 'string' || typeof t.message !== 'string') continue;
    out.push({
      id: t.id.slice(0, 64),
      message: t.message.slice(0, 300),
      createdAt: typeof t.createdAt === 'number' && Number.isFinite(t.createdAt) ? t.createdAt : Date.now(),
      ...(typeof t.actionLabel === 'string' ? { actionLabel: t.actionLabel.slice(0, 40) } : {}),
      ...(typeof t.actionType === 'string' && TOAST_ACTIONS.has(t.actionType)
        ? { actionType: t.actionType as ToastItem['actionType'] }
        : {}),
      ...(typeof t.actionPayload === 'string' ? { actionPayload: t.actionPayload.slice(0, 128) } : {}),
      ...(typeof t.durationMs === 'number' && Number.isFinite(t.durationMs) ? { durationMs: t.durationMs } : {}),
    });
  }
  return out;
}

function sanitizePermissionItem(raw: unknown): PermissionRequestItem | null {
  if (!isPlainObject(raw)) return null;
  const { id, requestId, kind, origin } = raw;
  if (typeof id !== 'string' || id.length > 128) return null;
  if (typeof requestId !== 'number' || !Number.isInteger(requestId) || requestId < 0) return null;
  if (typeof kind !== 'string' || kind.length > 64 || typeof origin !== 'string' || origin.length > 2048) return null;
  return {
    id,
    requestId,
    kind,
    origin,
    ...(typeof raw.receivedAt === 'number' && Number.isFinite(raw.receivedAt) ? { receivedAt: raw.receivedAt } : {}),
    ...(raw.source === 'widget' ? { source: 'widget' as const } : {}),
    ...(typeof raw.widgetName === 'string' ? { widgetName: raw.widgetName.slice(0, 128) } : {}),
  };
}

function sanitizeWebTiles(raw: unknown, cards: Record<CardId, Card>): Record<CardId, WebTileRuntimeState> {
  const out = createDict<WebTileRuntimeState>();
  if (!isPlainObject(raw)) return out;
  for (const [id, t] of Object.entries(raw)) {
    const card = cards[id];
    if (!card || card.kind !== 'web' || !isPlainObject(t)) continue;
    const base = createInitialWebTile(card);
    const security = t.security === 'secure' || t.security === 'insecure' || t.security === 'error' ? t.security : base.security;
    const favicon = safeImageSrc(t.favicon);
    const snapshotUrl = safeImageSrc(t.snapshotUrl);
    out[id] = {
      ...base,
      url: typeof t.url === 'string' ? t.url.slice(0, 8192) : base.url,
      title: typeof t.title === 'string' ? t.title.slice(0, 512) : base.title,
      loading: t.loading === true,
      loadProgress: typeof t.loadProgress === 'number' && Number.isFinite(t.loadProgress) ? Math.min(1, Math.max(0, t.loadProgress)) : 1,
      canBack: t.canBack === true,
      canForward: t.canForward === true,
      audioPlaying: t.audioPlaying === true,
      muted: t.muted === true,
      security,
      ...(favicon ? { favicon } : {}),
      ...(snapshotUrl ? { snapshotUrl } : {}),
      ...(typeof t.crashed === 'string' ? { crashed: t.crashed.slice(0, 256) } : {}),
      ...(t.fullscreen === true ? { fullscreen: true } : {}),
      ...(typeof t.blockedCount === 'number' && Number.isInteger(t.blockedCount) && t.blockedCount >= 0
        ? { blockedCount: t.blockedCount }
        : {}),
    };
  }
  return out;
}

/** Overlay side: applies a validated `state:sync` snapshot from base. */
export function applySyncSnapshot(raw: unknown): boolean {
  if (!isPlainObject(raw)) return false;
  const persisted = sanitizePersistedState(raw.persisted);
  if (!persisted) return false;
  const ui = isPlainObject(raw.ui) ? raw.ui : {};
  const cards = persisted.cards;
  const cardId = (v: unknown): CardId | null => (typeof v === 'string' && cards[v] ? v : null);
  const queue = Array.isArray(ui.permissionQueue)
    ? ui.permissionQueue
        .slice(0, MAX_PERMISSION_QUEUE)
        .map(sanitizePermissionItem)
        .filter((p): p is PermissionRequestItem => p !== null)
    : [];

  useStarlightStore.setState((state) => {
    state.profiles = persisted.profiles;
    state.spaces = normalizeSpacesOrder(persisted.spaces);
    state.activeSpaceId = persisted.activeSpaceId;
    state.cards = persisted.cards;
    state.settings = persisted.settings;
    state.history = persisted.history;
    state.bookmarks = persisted.bookmarks;
    state.downloads = persisted.downloads;
    state.permissions = persisted.permissions;
    state.webTiles = sanitizeWebTiles(ui.webTiles, cards);
    state.editMode = ui.editMode === true;
    state.editOriginCardId = cardId(ui.editOriginCardId);
    state.focusedCardId = cardId(ui.focusedCardId);
    state.keyboardFocusCardId = cardId(ui.keyboardFocusCardId);
    state.selectedCardIds = Array.isArray(ui.selectedCardIds)
      ? ui.selectedCardIds.filter((id): id is string => cardId(id) !== null)
      : [];
    state.leftRailOpen = ui.leftRailOpen === true;
    state.toasts = sanitizeToasts(ui.toasts);
    state.permissionQueue = queue;
    syncPermissionHead(state);
    state.hydrated = true;
  });
  applyCurrentTheme(useStarlightStore.getState());
  return true;
}

// --------------------------------------------------------- tile lifecycle

interface CreatedTile extends ProfileContext {
  lastActive: number;
}

/** Tiles this window asked Rust to create (base only). */
const createdTiles = new Map<CardId, CreatedTile>();
let reconcileScheduled = false;

function scheduleReconcile(): void {
  if (storeRole !== 'base' || reconcileScheduled) return;
  reconcileScheduled = true;
  queueMicrotask(() => {
    reconcileScheduled = false;
    reconcileTiles();
  });
}

function denyPermissionsForTile(tileId: CardId): void {
  const pending = useStarlightStore.getState().permissionQueue.filter((p) => p.id === tileId);
  for (const req of pending) {
    useStarlightStore.getState().respondPermission(req.requestId, false, false);
  }
}

/**
 * Single place that creates/destroys WebView2 tiles (L7, S5): tiles are
 * created lazily for the active space's web cards, always with the space's
 * `profileId`/`private`, and destroyed as soon as their card disappears
 * (close, delete space, undo/redo) or moves to a different profile.
 */
export function reconcileTiles(): void {
  if (storeRole !== 'base') return;
  const state = useStarlightStore.getState();
  if (!state.hydrated) return;
  const owners = computeCardOwners(state);

  for (const [id, info] of [...createdTiles]) {
    const card = state.cards[id];
    const spaceId = owners.get(id);
    const ctx = spaceId ? profileContext(state, state.spaces.find((s) => s.id === spaceId)) : null;
    if (!card || card.kind !== 'web' || !ctx || ctx.profileId !== info.profileId || ctx.private !== info.private) {
      createdTiles.delete(id);
      denyPermissionsForTile(id);
      void ipc.call('tile.destroy', { id }).catch(() => {});
    }
  }

  const active = state.spaces.find((s) => s.id === state.activeSpaceId);
  if (!active) return;
  const ctx = profileContext(state, active);
  const now = Date.now();
  const activeIds = topLevelIds(active);
  for (const id of activeIds) {
    const card = state.cards[id];
    if (card?.kind !== 'web') continue;
    const existing = createdTiles.get(id);
    if (existing) {
      existing.lastActive = now;
      continue;
    }
    if (card.suspended) continue;
    createdTiles.set(id, { ...ctx, lastActive: now });
    // Per-site zoom memory is never consulted for private spaces (MEDIO 15):
    // reading it would reveal, through the zoom level, sites visited normally.
    const zoom = card.zoom ?? (ctx.private ? undefined : state.settings.siteZoom?.[siteOf(card.url) ?? '']) ?? 1;
    void ipc
      .call('tile.create', {
        id,
        url: sanitizeNavigationUrl(card.url) ?? ABOUT_BLANK,
        profileId: ctx.profileId,
        private: ctx.private,
      })
      .then(() => {
        if (Math.abs(zoom - 1) > 0.001) void ipc.call('tile.setZoom', { id, factor: zoom }).catch(() => {});
      })
      .catch(() => {});
  }

  // maxLiveTiles: suspend the least recently shown tiles outside the active space.
  const max = Math.max(1, state.settings.maxLiveTiles);
  const live = [...createdTiles.entries()].filter(([id]) => {
    const card = state.cards[id];
    return card?.kind === 'web' && !card.suspended;
  });
  if (live.length > max) {
    const victims = live
      .filter(([id]) => !activeIds.has(id))
      .sort((a, b) => a[1].lastActive - b[1].lastActive)
      .slice(0, live.length - max)
      .map(([id]) => id);
    if (victims.length > 0) {
      queueMicrotask(() => {
        for (const id of victims) useStarlightStore.getState().suspendCard(id);
      });
    }
  }
}

export function isTileCreated(id: CardId): boolean {
  return createdTiles.has(id);
}

/** Test helper: forget created tiles and pending timers. */
export function resetStoreRuntimeForTests(): void {
  createdTiles.clear();
  popupLog.length = 0;
  lastFocusModeSent = null;
  if (persistTimer !== null) clearTimeout(persistTimer);
  if (syncTimer !== null) clearTimeout(syncTimer);
  persistTimer = null;
  syncTimer = null;
}

// ------------------------------------------------------------ focus mode

let lastFocusModeSent: CardId | null = null;

function reportFocusMode(focused: CardId | null, reduceMotion: boolean): void {
  if (focused === lastFocusModeSent) return;
  const prev = lastFocusModeSent;
  lastFocusModeSent = focused;
  // L4: tell the host so Esc inside the page is reserved while in focus mode.
  void ipc
    .call('shell.setFocusMode', {
      on: focused !== null,
      ...(focused ?? prev ? { id: (focused ?? prev)! } : {}),
      durationMs: reduceMotion ? 0 : 250,
    })
    .catch(() => {});
}

let baseSyncInstalled = false;

function installBaseSubscriptions(): void {
  if (baseSyncInstalled) return;
  baseSyncInstalled = true;
  useStarlightStore.subscribe((state, prev) => {
    if (storeRole !== 'base') return;
    if (
      state.cards !== prev.cards ||
      state.spaces !== prev.spaces ||
      state.activeSpaceId !== prev.activeSpaceId ||
      state.profiles !== prev.profiles ||
      state.hydrated !== prev.hydrated ||
      state.settings.maxLiveTiles !== prev.settings.maxLiveTiles
    ) {
      scheduleReconcile();
    }
    if (state.focusedCardId !== prev.focusedCardId) {
      reportFocusMode(state.focusedCardId, state.settings.reduceMotion);
    }
    if (
      state.cards !== prev.cards ||
      state.spaces !== prev.spaces ||
      state.activeSpaceId !== prev.activeSpaceId ||
      state.profiles !== prev.profiles ||
      state.settings !== prev.settings ||
      state.history !== prev.history ||
      state.bookmarks !== prev.bookmarks ||
      state.downloads !== prev.downloads ||
      state.permissions !== prev.permissions ||
      state.webTiles !== prev.webTiles ||
      state.editMode !== prev.editMode ||
      state.focusedCardId !== prev.focusedCardId ||
      state.keyboardFocusCardId !== prev.keyboardFocusCardId ||
      state.selectedCardIds !== prev.selectedCardIds ||
      state.leftRailOpen !== prev.leftRailOpen ||
      state.toasts !== prev.toasts ||
      state.permissionQueue !== prev.permissionQueue
    ) {
      scheduleSync();
    }
  });
}

// ----------------------------------------------------------- popups (S1)

const popupLog: number[] = [];
let lastBlockedNotice = 0;

function allowBlockedNotice(now: number): boolean {
  if (now - lastBlockedNotice < 3000) return false;
  lastBlockedNotice = now;
  return true;
}

function allowPopup(now: number): boolean {
  while (popupLog.length > 0 && now - popupLog[0]! > POPUP_WINDOW_MS) popupLog.shift();
  if (popupLog.length >= POPUP_MAX_PER_WINDOW) return false;
  popupLog.push(now);
  return true;
}

/** `tile.newWindow` from the AI side panel (already sanitized URL). */
function openFromAiPanel(url: string, hostPrivate: boolean | null | undefined): CardId | null {
  const st = useStarlightStore.getState();
  // The panel never runs InPrivate; a host report saying otherwise is refused.
  if (hostPrivate === true) return null;
  const target = aiPanelTargetSpace(st);
  if (!target) {
    st.pushToast({ message: 'No hay un espacio normal donde abrir el enlace del asistente' });
    return null;
  }
  if (!allowPopup(Date.now())) {
    st.pushToast({ message: 'Se bloquearon ventanas emergentes repetidas' });
    return null;
  }
  return st.addWebCard(url, { spaceId: target.id });
}

// ------------------------------------------------------------- wallpaper

function sanitizeWallpaperDraft(raw: unknown): WallpaperConfig | undefined {
  if (!isPlainObject(raw)) return undefined;
  const kind = raw.kind;
  if (kind === 'mica' || kind === 'acrylic') return { kind };
  if ((kind === 'solid' || kind === 'gradient') && (raw.value === undefined || typeof raw.value === 'string')) {
    // Drafts are stored as typed; rendering only uses values that pass the CSS validators.
    return { kind, value: typeof raw.value === 'string' ? raw.value.slice(0, 512) : undefined };
  }
  if (kind === 'image') {
    if (raw.value === undefined || raw.value === '') return { kind, value: '' };
    return isSafeWallpaperImage(raw.value) ? { kind, value: raw.value } : undefined;
  }
  if (kind === 'video') {
    if (!isValidStarVidId(raw.value)) return undefined;
    const autoRotate = typeof raw.autoRotate === 'boolean' ? raw.autoRotate : undefined;
    const rotateSeconds =
      typeof raw.rotateSeconds === 'number' && Number.isFinite(raw.rotateSeconds)
        ? Math.round(Math.min(600, Math.max(10, raw.rotateSeconds)))
        : undefined;
    return {
      kind,
      value: raw.value,
      ...(autoRotate !== undefined ? { autoRotate } : {}),
      ...(rotateSeconds !== undefined ? { rotateSeconds } : {}),
    };
  }
  return undefined;
}

const initialSeed = createSeedState();

export const useStarlightStore = create<StarlightStore>()(
  immer((set, get) => ({
    hydrated: false,
    profiles: initialSeed.profiles,
    spaces: initialSeed.spaces,
    activeSpaceId: initialSeed.activeSpaceId,
    cards: initialSeed.cards,
    settings: initialSeed.settings,
    history: initialSeed.history,
    bookmarks: initialSeed.bookmarks,
    downloads: initialSeed.downloads,
    permissions: initialSeed.permissions,
    webTiles: buildWebTilesMap(initialSeed.cards),
    editMode: false,
    editOriginCardId: null,
    selectedCardIds: [],
    focusedCardId: null,
    keyboardFocusCardId: null,
    leftRailOpen: false,
    activeOverlay: null,
    editGridAnchor: null,
    settingsTab: 'apariencia',
    contextMenu: null,
    permissionQueue: [],
    permissionRequest: null,
    findCardId: null,
    toasts: [],
    past: [],
    future: [],

    hydrate: async () => {
      bindIpcListeners();
      let loaded: PersistedState | null = null;
      try {
        loaded = sanitizePersistedState(await ipc.call('store.loadState', {}));
      } catch {
        loaded = null;
      }
      if (!loaded) loaded = createSeedState();
      const data = loaded;

      const sortedSpaces = normalizeSpacesOrder(data.spaces);
      const validActiveSpaceId = sortedSpaces.some((s) => s.id === data.activeSpaceId)
        ? data.activeSpaceId
        : (sortedSpaces[0]?.id ?? SEED_IDS.spaceMain);

      const forceTour =
        typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('tour') === '1';

      set((state) => {
        state.profiles = data.profiles?.length ? data.profiles : initialSeed.profiles;
        state.spaces = sortedSpaces;
        state.activeSpaceId = validActiveSpaceId;
        state.cards = data.cards;
        state.settings = data.settings;
        state.history = data.history;
        state.bookmarks = data.bookmarks;
        state.downloads = data.downloads;
        state.permissions = data.permissions;
        state.webTiles = buildWebTilesMap(data.cards, state.webTiles);
        state.hydrated = true;
        if (forceTour || !data.settings.tourCompleted) {
          state.activeOverlay = 'tour';
        }
      });

      applyCurrentTheme(get());
      if (storeRole === 'base') {
        syncReservedKeys(get().settings.shortcuts);
        installBaseSubscriptions();
        runPendingLaunches();
        scheduleReconcile();
        scheduleSync(true);
        void ipc
          .call('adblock.getState', {})
          .then((ab) => {
            if (isPlainObject(ab) && typeof ab.enabled === 'boolean' && ab.enabled !== get().settings.adblockEnabled) {
              set((state) => {
                state.settings.adblockEnabled = ab.enabled;
              });
              scheduleSync(true);
            }
          })
          .catch(() => {});
      } else {
        sendIntent('requestSync', []);
      }
    },

    setActiveSpace: (spaceId) => {
      if (!get().spaces.some((s) => s.id === spaceId)) return;
      set((state) => {
        state.activeSpaceId = spaceId;
        state.selectedCardIds = [];
        state.focusedCardId = null;
        state.contextMenu = null;
      });
      applyCurrentTheme(get());
      schedulePersist();
    },

    addSpace: (name, accent, isPrivate, presetId, requestedProfile) => {
      const id: SpaceId = typeof presetId === 'string' && /^[0-9a-f-]{36}$/i.test(presetId) ? presetId : generateUuidV4();
      if (get().spaces.some((s) => s.id === id)) return id;
      set((state) => {
        let profileId = DEFAULT_PROFILE_ID;
        if (isPrivate) {
          // Every private space gets its own InPrivate profile: closing one never touches another.
          profileId = generateUuidV4();
          state.profiles.push({ id: profileId, name: 'Privado', private: true });
        } else if (typeof requestedProfile === 'string') {
          const p = state.profiles.find((x) => x.id === requestedProfile && !x.private);
          if (p) profileId = p.id;
        }
        const chosenAccent = isHexColor(accent)
          ? accent
          : (SPACE_ACCENTS[state.spaces.length % SPACE_ACCENTS.length] ?? state.settings.accent);
        const chosenName =
          (typeof name === 'string' ? name.trim().slice(0, 80) : '') ||
          (isPrivate ? 'Espacio privado' : `Espacio ${state.spaces.length + 1}`);
        const nextOrder = state.spaces.reduce((max, s) => Math.max(max, s.order), -1) + 1;

        state.spaces.push({
          id,
          profileId,
          name: chosenName,
          accent: chosenAccent,
          order: nextOrder,
          wallpaper: { kind: 'mica' },
          layouts: { xl: [] },
          pinnedCardIds: [],
        });
        sortAndReindexSpacesInPlace(state.spaces);
        state.activeSpaceId = id;
        state.selectedCardIds = [];
        state.focusedCardId = null;
      });
      applyCurrentTheme(get());
      schedulePersist();
      return id;
    },

    addProfile: (profile) => {
      if (!isPlainObject(profile) || typeof profile.id !== 'string' || !/^[0-9a-f-]{36}$/i.test(profile.id)) return;
      const name = typeof profile.name === 'string' ? profile.name.trim().slice(0, 128) : '';
      if (!name || get().profiles.some((p) => p.id === profile.id)) return;
      set((state) => {
        state.profiles.push({ id: profile.id, name, private: false });
      });
      schedulePersist();
    },

    createProfile: (rawName) => {
      const name = typeof rawName === 'string' ? rawName.trim().slice(0, 128) : '';
      if (!name) return;
      // The profile is created in sl-core first so history, downloads, permissions and
      // extensions of its spaces are recorded under the same id.
      void ipc
        .call('store.profiles.create', { name })
        .then((p) => {
          if (isPlainObject(p) && typeof p.id === 'string') {
            get().addProfile({ id: p.id, name, private: false });
            get().pushToast({ message: `Perfil «${name}» creado` });
          }
        })
        .catch(() => get().pushToast({ message: 'No se pudo crear el perfil' }));
    },

    renameProfile: (profileId, rawName) => {
      const name = typeof rawName === 'string' ? rawName.trim().slice(0, 128) : '';
      const target = get().profiles.find((p) => p.id === profileId);
      if (!name || !target || target.private) return;
      set((state) => {
        const p = state.profiles.find((x) => x.id === profileId);
        if (p) p.name = name;
      });
      void ipc.call('store.profiles.rename', { id: profileId, name }).catch(() => {});
      schedulePersist();
    },

    removeProfile: (profileId) => {
      if (profileId === DEFAULT_PROFILE_ID) return;
      const target = get().profiles.find((p) => p.id === profileId);
      if (!target) return;
      set((state) => {
        const doomed = state.spaces.filter((sp) => sp.profileId === profileId);
        const others = state.spaces.filter((sp) => sp.profileId !== profileId);
        const kept = computeCardOwners({ spaces: others, cards: state.cards });
        const owned = [...computeCardOwners({ spaces: doomed, cards: state.cards }).keys()].filter((id) => !kept.has(id));
        state.spaces = others;
        deleteCardsInPlace(state, owned);
        if (state.spaces.length === 0) state.spaces.push(blankSpace(state));
        sortAndReindexSpacesInPlace(state.spaces);
        if (!state.spaces.some((sp) => sp.id === state.activeSpaceId)) {
          state.activeSpaceId = state.spaces[0]!.id;
          state.focusedCardId = null;
          state.selectedCardIds = [];
        }
        state.profiles = state.profiles.filter((p) => p.id !== profileId);
        state.history = state.history.filter((h) => h.profileId !== profileId);
        state.downloads = state.downloads.filter((d) => d.profileId !== profileId);
        state.past = [];
        state.future = [];
      });
      applyCurrentTheme(get());
      schedulePersist();
      // After the reconciler destroyed its tiles: WebView2 deletes the profile's data folder.
      queueMicrotask(() => {
        void ipc
          .call('profiles.delete', { id: profileId })
          .then(() => get().pushToast({ message: `Perfil «${target.name}» borrado con sus datos` }))
          .catch(() => get().pushToast({ message: 'No se pudieron borrar los datos del perfil' }));
      });
    },

    closePrivateSpace: (spaceId) => {
      const st = get();
      const space = st.spaces.find((sp) => sp.id === spaceId);
      if (!space || !st.profiles.find((p) => p.id === space.profileId)?.private) return;
      const privateProfile = space.profileId;
      set((state) => {
        const others = state.spaces.filter((sp) => sp.id !== spaceId);
        const kept = computeCardOwners({ spaces: others, cards: state.cards });
        const owned = [...computeCardOwners({ spaces: [space], cards: state.cards }).keys()].filter((id) => !kept.has(id));
        state.spaces = others;
        deleteCardsInPlace(state, owned);
        if (state.spaces.length === 0) state.spaces.push(blankSpace(state));
        sortAndReindexSpacesInPlace(state.spaces);
        if (state.activeSpaceId === spaceId) {
          state.activeSpaceId = state.spaces[0]!.id;
          state.focusedCardId = null;
          state.selectedCardIds = [];
        }
        if (!state.spaces.some((sp) => sp.profileId === privateProfile)) {
          state.profiles = state.profiles.filter((p) => p.id !== privateProfile);
        }
        // Nothing of it survives: downloads list entries, undo snapshots that could resurrect it.
        state.downloads = state.downloads.filter(
          (d) => d.profileId !== privateProfile && privateDownloadIds.get(d.id) !== privateProfile,
        );
        for (const [downloadId, owner] of privateDownloadIds) {
          if (owner === privateProfile) privateDownloadIds.delete(downloadId);
        }
        state.history = state.history.filter((h) => h.profileId !== privateProfile);
        state.past = [];
        state.future = [];
      });
      applyCurrentTheme(get());
      schedulePersist();
      get().pushToast({ message: 'Espacio privado cerrado: sus páginas, cookies y datos se han borrado' });
    },

    clearLocalBrowsingData: (opts) => {
      if (!isPlainObject(opts) || typeof opts.profileId !== 'string') return;
      const from = typeof opts.from === 'number' && Number.isFinite(opts.from) ? opts.from : -Infinity;
      const to = typeof opts.to === 'number' && Number.isFinite(opts.to) ? opts.to : Infinity;
      const mine = (p: string | undefined) => (p ?? DEFAULT_PROFILE_ID) === opts.profileId;
      set((state) => {
        if (opts.history) {
          state.history = state.history.filter((h) => !(mine(h.profileId) && h.visitedAt >= from && h.visitedAt <= to));
        }
        if (opts.downloads) {
          state.downloads = state.downloads.filter(
            (d) => !(mine(d.profileId) && d.state !== 'inProgress' && d.startedAt >= from && d.startedAt <= to),
          );
        }
        if (opts.permissions && opts.profileId === DEFAULT_PROFILE_ID) state.permissions = [];
      });
      schedulePersist();
    },

    openFind: (cardId) => {
      const st = get();
      const target = typeof cardId === 'string' && st.cards[cardId]?.kind === 'web' ? cardId : targetWebCard(st);
      if (!target) {
        st.pushToast({ message: 'Selecciona una tarjeta web para buscar en la página' });
        return;
      }
      set((state) => {
        state.findCardId = target;
      });
      get().setActiveOverlay('find');
    },

    closeFind: () => {
      const id = get().findCardId;
      if (id) void ipc.call('tile.find', { id, query: '' }).catch(() => {});
      set((state) => {
        state.findCardId = null;
      });
      if (get().activeOverlay === 'find') get().setActiveOverlay(null);
      if (id) void ipc.call('tile.focus', { id }).catch(() => {});
    },

    zoomCard: (cardId, dir) => {
      const st = get();
      const card = st.cards[cardId];
      if (card?.kind !== 'web' || (dir !== 'in' && dir !== 'out' && dir !== 'reset')) return;
      const site = siteOf(st.webTiles[cardId]?.url ?? card.url);
      const priv = cardProfileContext(st, cardId)?.private ?? true;
      const current = card.zoom ?? (site && !priv ? st.settings.siteZoom?.[site] : undefined) ?? 1;
      const factor = nextZoom(current, dir);
      set((state) => {
        const c = state.cards[cardId];
        if (c?.kind === 'web') {
          if (Math.abs(factor - 1) < 0.001) delete c.zoom;
          else c.zoom = factor;
        }
        // Per-site memory, never for private spaces.
        if (site && !priv) {
          const map = { ...(state.settings.siteZoom ?? {}) };
          if (Math.abs(factor - 1) < 0.001) delete map[site];
          else map[site] = factor;
          state.settings.siteZoom = map;
        }
      });
      void ipc.call('tile.setZoom', { id: cardId, factor }).catch(() => {});
      get().pushToast({ id: `zoom-${cardId}`, message: `Zoom ${Math.round(factor * 100)} %`, durationMs: 1500 });
      schedulePersist();
    },

    updateSpace: (spaceId, patch) => {
      if (!isPlainObject(patch)) return;
      set((state) => {
        const space = state.spaces.find((s) => s.id === spaceId);
        if (!space) return;
        const hasExplicitAccent = typeof patch.accent === 'string' && isHexColor(patch.accent);
        if (typeof patch.name === 'string') space.name = patch.name.slice(0, 80);
        if (hasExplicitAccent) space.accent = patch.accent as string;
        if ('wallpaper' in patch) {
          const wp = sanitizeWallpaperDraft(patch.wallpaper);
          if (wp) {
            space.wallpaper = wp;
            if (wp.kind === 'video' && !hasExplicitAccent) {
              const video = getStarVidById(wp.value);
              if (video) space.accent = video.palette.accent;
            }
          }
        }
      });
      if (get().activeSpaceId === spaceId) applyCurrentTheme(get());
      schedulePersist();
    },

    setSpaceVideoWallpaper: (spaceId, videoId, options) => {
      const video = getStarVidById(videoId);
      if (!video) return;
      let changed = false;
      set((state) => {
        const space = state.spaces.find((s) => s.id === spaceId);
        if (!space) return;
        const prevWp = space.wallpaper?.kind === 'video' ? space.wallpaper : undefined;
        const autoRotate =
          typeof options?.autoRotate === 'boolean' ? options.autoRotate : (prevWp?.autoRotate ?? false);
        const rotateSeconds =
          typeof options?.rotateSeconds === 'number' && Number.isFinite(options.rotateSeconds)
            ? Math.round(Math.min(600, Math.max(10, options.rotateSeconds)))
            : (prevWp?.rotateSeconds ?? 30);
        space.wallpaper = {
          kind: 'video',
          value: video.id,
          autoRotate,
          rotateSeconds,
        };
        space.accent = video.palette.accent;
        changed = true;
      });
      if (!changed) return;
      if (get().activeSpaceId === spaceId) applyCurrentTheme(get());
      schedulePersist();
    },

    cycleSpaceVideoWallpaper: (spaceId, direction = 1) => {
      let changed = false;
      set((state) => {
        const space = state.spaces.find((s) => s.id === spaceId);
        if (!space) return;
        const prevWp = space.wallpaper?.kind === 'video' ? space.wallpaper : undefined;
        const step: 1 | -1 = direction === -1 ? -1 : 1;
        const next = getNextStarVid(prevWp?.value, step);
        if (!next) return;
        const autoRotate = prevWp?.autoRotate ?? false;
        const rotateSeconds = prevWp?.rotateSeconds ?? 30;
        space.wallpaper = {
          kind: 'video',
          value: next.id,
          autoRotate,
          rotateSeconds,
        };
        space.accent = next.palette.accent;
        changed = true;
      });
      if (!changed) return;
      if (get().activeSpaceId === spaceId) applyCurrentTheme(get());
      schedulePersist();
    },

    moveSpace: (spaceId, delta) => {
      if (typeof delta !== 'number' || !Number.isFinite(delta) || delta === 0) return;
      set((state) => {
        sortAndReindexSpacesInPlace(state.spaces);
        const idx = state.spaces.findIndex((s) => s.id === spaceId);
        const target = idx + Math.sign(delta);
        if (idx < 0 || target < 0 || target >= state.spaces.length) return;
        const [moved] = state.spaces.splice(idx, 1);
        state.spaces.splice(target, 0, moved!);
        state.spaces.forEach((s, i) => {
          s.order = i;
        });
      });
      schedulePersist();
    },

    deleteSpace: (spaceId) => {
      const st = get();
      const doomedSpace = st.spaces.find((s) => s.id === spaceId);
      // A private space is closed, never "deleted" with an undo snapshot that
      // Ctrl+Z could use to resurrect it (A10).
      if (doomedSpace && profileContext(st, doomedSpace).private) {
        st.closePrivateSpace(spaceId);
        return;
      }
      if (st.spaces.length <= 1) return;
      set((state) => {
        const idx = state.spaces.findIndex((s) => s.id === spaceId);
        if (idx === -1) return;
        pushUndoSnapshot(state);
        const doomed = state.spaces[idx]!;
        // Cards owned only by this space are deleted with it (their tiles are
        // then destroyed by the reconciler) instead of leaking (L7).
        const others = new Set<CardId>();
        state.spaces.forEach((s, i) => {
          if (i !== idx) for (const id of topLevelIds(s)) others.add(id);
        });
        const owned = [...topLevelIds(doomed)].filter((id) => !others.has(id));
        state.spaces.splice(idx, 1);
        deleteCardsInPlace(state, owned);
        sortAndReindexSpacesInPlace(state.spaces);
        if (state.activeSpaceId === spaceId) {
          state.activeSpaceId = state.spaces[0]?.id ?? '';
          state.selectedCardIds = [];
          state.focusedCardId = null;
        }
      });
      applyCurrentTheme(get());
      schedulePersist();
    },

    setSpaceLayout: (spaceId, bp, layout, pushUndo = true, undoBase) => {
      if (!Object.prototype.hasOwnProperty.call(BP_COLS, bp) || !Array.isArray(layout)) return;
      set((state) => {
        const space = state.spaces.find((s) => s.id === spaceId);
        if (!space) return;
        const clean = (items: LayoutItem[]) =>
          items
            .filter((item) => isPlainObject(item) && typeof item.i === 'string' && state.cards[item.i])
            .map((item) => ({ i: item.i, x: item.x, y: item.y, w: item.w, h: item.h }));
        if (pushUndo) {
          // Drag/resize/keyboard previews already wrote intermediate layouts:
          // the undo snapshot must hold the layout from before the gesture (A11).
          if (Array.isArray(undoBase)) space.layouts[bp] = clean(undoBase);
          pushUndoSnapshot(state);
        }
        space.layouts[bp] = clean(layout);
      });
      schedulePersist();
    },

    addWebCard: (rawUrl, opts) => {
      const st = get();
      let url = sanitizeNavigationUrl(rawUrl);
      if (!url && opts?.typed) {
        url = resolveOmniboxInput(rawUrl, st.settings.searchEngine)?.url ?? null;
      }
      if (!url) {
        get().pushToast({ message: 'Dirección bloqueada: solo se permiten páginas http(s)' });
        return null;
      }
      const targetSpace =
        (opts?.spaceId ? st.spaces.find((s) => s.id === opts.spaceId) : undefined) ??
        st.spaces.find((s) => s.id === st.activeSpaceId) ??
        st.spaces[0];
      if (!targetSpace) return null;
      const ctx = profileContext(st, targetSpace);
      const id: CardId = generateUuidV4();
      const w = opts?.w ?? 6;
      const h = opts?.h ?? 4;
      const anchorId =
        opts?.afterCardId ??
        (targetSpace.id === st.activeSpaceId ? (st.focusedCardId ?? st.keyboardFocusCardId) : null);
      const placementMode = st.settings.newCardPlacement;

      set((state) => {
        const space = state.spaces.find((s) => s.id === targetSpace.id);
        if (!space) return;
        pushUndoSnapshot(state);
        const title = typeof opts?.title === 'string' ? opts.title.slice(0, 512) : undefined;
        const pill = typeof opts?.pill === 'string' ? opts.pill.slice(0, 60) : undefined;
        const card: WebCard = { id, kind: 'web', url, ...(title ? { title } : {}), ...(pill ? { pill } : {}) };
        state.cards[id] = card;
        state.webTiles[id] = createInitialWebTile(card);

        const placement =
          opts?.x !== undefined || opts?.y !== undefined
            ? { x: opts?.x ?? 0, y: opts?.y ?? 0 }
            : (bp: Breakpoint, list: LayoutItem[]): Placement => {
                if (placementMode === 'start') return { x: 0, y: 0 };
                if (placementMode === 'afterFocused' && anchorId) {
                  const anchor = list.find((it) => it.i === anchorId);
                  if (anchor) {
                    const cols = BP_COLS[bp];
                    return anchor.x + anchor.w + Math.min(w, cols) <= cols
                      ? { x: anchor.x + anchor.w, y: anchor.y }
                      : { x: anchor.x, y: anchor.y + anchor.h };
                  }
                }
                return 'end';
              };
        appendCardToSpaceLayouts(space, id, w, h, placement, state.cards);

        if (opts?.focus && space.id === state.activeSpaceId) state.focusedCardId = id;

        if (!ctx.private) {
          state.history.unshift({
            id: generateUuidV4(),
            url,
            title: title ?? url,
            visitedAt: Date.now(),
            ...(ctx.profileId !== DEFAULT_PROFILE_ID ? { profileId: ctx.profileId } : {}),
          });
          if (state.history.length > MAX_HISTORY_ENTRIES) state.history.length = MAX_HISTORY_ENTRIES;
        }
      });

      schedulePersist();
      return id;
    },

    openFromOpener: (openerId, rawUrl, hostPrivate) => {
      const st = get();
      const url = sanitizeNavigationUrl(rawUrl);
      if (!url || url === ABOUT_BLANK) {
        get().pushToast({ message: 'Se bloqueó una ventana nueva con una dirección no permitida' });
        return null;
      }
      if (openerId === AI_PANEL_TILE_ID) return openFromAiPanel(url, hostPrivate);
      // Resolve space/profile from the opener, never from the active space (S1/S5).
      const spaceId = computeCardOwners(st).get(openerId);
      if (!spaceId) return null;
      // The host also reports the opener's privacy; on disagreement, refuse
      // rather than risk opening an InPrivate URL in a normal space.
      const ctx = profileContext(st, st.spaces.find((s) => s.id === spaceId));
      if (typeof hostPrivate === 'boolean' && hostPrivate !== ctx.private) return null;
      if (!allowPopup(Date.now())) {
        get().pushToast({ message: 'Se bloquearon ventanas emergentes repetidas' });
        return null;
      }
      const group = findGroupOf(st.cards, openerId);
      return get().addWebCard(url, { spaceId, afterCardId: group?.id ?? openerId });
    },

    addWidgetCard: (widgetId, opts) => {
      if (typeof widgetId !== 'string' || !/^[a-z0-9][a-z0-9._-]{0,63}$/i.test(widgetId)) return '';
      const id: CardId = generateUuidV4();
      let instanceSettings: Record<string, unknown> = {};
      if (opts?.instanceSettings) {
        try {
          const clean = sanitizeJsonValue(opts.instanceSettings, { maxDepth: 12 });
          if (isPlainObject(clean)) instanceSettings = cloneJson(clean);
        } catch {
          instanceSettings = {};
        }
      }
      set((state) => {
        const targetSpaceId = opts?.spaceId ?? state.activeSpaceId;
        const space = state.spaces.find((s) => s.id === targetSpaceId) ?? state.spaces[0];
        if (!space) return;
        pushUndoSnapshot(state);
        const card: WidgetCard = {
          id,
          kind: 'widget',
          widgetId,
          ...(typeof opts?.title === 'string' ? { title: opts.title.slice(0, 120) } : {}),
          ...(typeof opts?.pill === 'string' ? { pill: opts.pill.slice(0, 60) } : {}),
          instanceSettings,
        };
        state.cards[id] = card;
        const placement = opts?.x !== undefined || opts?.y !== undefined ? { x: opts?.x ?? 0, y: opts?.y ?? 0 } : 'end';
        appendCardToSpaceLayouts(space, id, opts?.w ?? 4, opts?.h ?? 2, placement, state.cards);
      });
      schedulePersist();
      return id;
    },

    applyTemplateToSpace: (spaceId) => {
      const webCardId: CardId = generateUuidV4();
      const webUrl = 'https://developer.mozilla.org/es/';
      set((state) => {
        const space = state.spaces.find((s) => s.id === spaceId);
        if (!space) return;
        pushUndoSnapshot(state);

        const clockId = generateUuidV4();
        const tasksId = generateUuidV4();
        const notesId = generateUuidV4();

        state.cards[clockId] = {
          id: clockId,
          kind: 'widget',
          widgetId: 'clock-world',
          title: 'Reloj',
          pill: 'Local',
          instanceSettings: {},
        };
        state.cards[tasksId] = {
          id: tasksId,
          kind: 'widget',
          widgetId: 'tasks-checklist',
          title: 'Tareas rápidas',
          instanceSettings: {
            items: [
              { id: 'tpl-1', text: 'Organizar el nuevo espacio', done: true },
              { id: 'tpl-2', text: 'Fijar tarjetas principales', done: false },
              { id: 'tpl-3', text: 'Personalizar acento y fondo', done: false },
            ],
          },
        };
        state.cards[notesId] = {
          id: notesId,
          kind: 'widget',
          widgetId: 'notes-pad',
          title: 'Notas',
          pill: 'Plantilla',
          instanceSettings: { text: 'Apuntes rápidos de este espacio.' },
        };
        const webCard: WebCard = { id: webCardId, kind: 'web', url: webUrl, title: 'MDN Web Docs' };
        state.cards[webCardId] = webCard;
        state.webTiles[webCardId] = createInitialWebTile(webCard);

        space.layouts.xl = [
          { i: clockId, x: 0, y: 0, w: 4, h: 2 },
          { i: tasksId, x: 4, y: 0, w: 4, h: 2 },
          { i: notesId, x: 8, y: 0, w: 4, h: 2 },
          { i: webCardId, x: 0, y: 2, w: 12, h: 4 },
        ];
        space.layouts.lg = [
          { i: clockId, x: 0, y: 0, w: 4, h: 2 },
          { i: tasksId, x: 4, y: 0, w: 4, h: 2 },
          { i: notesId, x: 0, y: 2, w: 4, h: 2 },
          { i: webCardId, x: 4, y: 2, w: 4, h: 4 },
        ];
      });
      schedulePersist();
    },

    closeCard: (cardId) => {
      if (!get().cards[cardId]) return;
      set((state) => {
        pushUndoSnapshot(state);
        deleteCardsInPlace(state, [cardId]);
      });
      get().pushToast({ message: 'Tarjeta cerrada', actionLabel: 'Deshacer', actionType: 'undo-close' });
      schedulePersist();
    },

    closeSelectedCards: () => {
      const ids = get().selectedCardIds.filter((id) => get().cards[id]);
      if (ids.length === 0) return;
      set((state) => {
        pushUndoSnapshot(state);
        deleteCardsInPlace(state, ids);
        state.selectedCardIds = [];
      });
      get().pushToast({
        message: ids.length === 1 ? 'Tarjeta cerrada' : `${ids.length} tarjetas cerradas`,
        actionLabel: 'Deshacer',
        actionType: 'undo-close',
      });
      schedulePersist();
    },

    updateCard: (cardId, patch) => {
      if (!isPlainObject(patch)) return;
      let zoomToApply: number | null = null;
      set((state) => {
        const card = state.cards[cardId];
        if (!card) return;
        if ('pill' in patch) {
          if (typeof patch.pill === 'string' && patch.pill.trim()) card.pill = patch.pill.slice(0, 60);
          else delete card.pill;
        }
        if ('cardTint' in patch) {
          if (typeof patch.cardTint === 'string' && CARD_TINT_IDS.has(patch.cardTint)) card.cardTint = patch.cardTint;
          else delete card.cardTint;
        }
        if ('title' in patch && typeof patch.title === 'string') {
          if (card.kind === 'group') card.title = patch.title.slice(0, 120) || 'Grupo';
          else card.title = patch.title.slice(0, 512);
        }
        if (card.kind === 'web' && typeof (patch as { zoom?: unknown }).zoom === 'number' && Number.isFinite((patch as { zoom: number }).zoom)) {
          card.zoom = Math.min(5, Math.max(0.25, (patch as { zoom: number }).zoom));
          zoomToApply = card.zoom;
        }
      });
      if (zoomToApply !== null) {
        void ipc.call('tile.setZoom', { id: cardId, factor: zoomToApply }).catch(() => {});
      }
      schedulePersist();
    },

    updateWidgetSettings: (cardId, patch) => {
      let clean: unknown;
      try {
        clean = sanitizeJsonValue(patch, { maxDepth: 12, maxNodes: 20_000 });
      } catch {
        return;
      }
      if (!isPlainObject(clean)) return;
      const safe = cloneJson(clean);
      set((state) => {
        const card = state.cards[cardId];
        if (!card || card.kind !== 'widget') return;
        card.instanceSettings = { ...card.instanceSettings, ...safe };
      });
      schedulePersist();
    },

    moveCardToSpace: (cardId, targetSpaceId) => {
      const before = get();
      if (!before.cards[cardId]) return;
      if (!before.spaces.some((s) => s.id === targetSpaceId)) return;
      if (!canMoveCardToSpace(before, cardId, targetSpaceId)) {
        get().pushToast({ message: PRIVATE_MOVE_BLOCKED_MESSAGE });
        return;
      }
      set((state) => {
        const targetSpace = state.spaces.find((s) => s.id === targetSpaceId);
        const card = state.cards[cardId];
        if (!targetSpace || !card) return;
        pushUndoSnapshot(state);
        // A group child leaves its group first, otherwise it would live in two places (L10).
        const childSize = detachFromGroups(state, cardId);
        const prevSize = removeCardFromAllSpaces(state.spaces, cardId) ?? childSize;
        appendCardToSpaceLayouts(
          targetSpace,
          cardId,
          prevSize?.w ?? (card.kind === 'widget' ? 4 : 6),
          prevSize?.h ?? (card.kind === 'widget' ? 2 : 4),
        );
        state.selectedCardIds = state.selectedCardIds.filter((id) => id !== cardId);
        if (state.focusedCardId === cardId) state.focusedCardId = null;
      });
      schedulePersist();
    },

    moveSelectedToSpace: (targetSpaceId) => {
      const before = get();
      if (!before.spaces.some((s) => s.id === targetSpaceId)) return;
      const ids = before.selectedCardIds.filter((id) => canMoveCardToSpace(before, id, targetSpaceId));
      if (ids.length < before.selectedCardIds.length) get().pushToast({ message: PRIVATE_MOVE_BLOCKED_MESSAGE });
      if (ids.length === 0) return;
      set((state) => {
        const targetSpace = state.spaces.find((s) => s.id === targetSpaceId);
        if (!targetSpace) return;
        pushUndoSnapshot(state);
        for (const cardId of ids) {
          const card = state.cards[cardId];
          if (!card) continue;
          // A child whose group is moving too travels inside it.
          const parent = findGroupOf(state.cards, cardId);
          if (parent && ids.includes(parent.id)) continue;
          // Same as moveCardToSpace: a group child leaves its group (MEDIO 16).
          const childSize = detachFromGroups(state, cardId);
          const prevSize = removeCardFromAllSpaces(state.spaces, cardId) ?? childSize;
          appendCardToSpaceLayouts(
            targetSpace,
            cardId,
            prevSize?.w ?? (card.kind === 'widget' ? 4 : 6),
            prevSize?.h ?? (card.kind === 'widget' ? 2 : 4),
          );
        }
        state.selectedCardIds = [];
        if (state.focusedCardId && ids.includes(state.focusedCardId)) state.focusedCardId = null;
      });
      schedulePersist();
    },

    groupSelectedCards: (title) => {
      const before = get();
      const validIds = before.selectedCardIds.filter((id) => {
        const card = before.cards[id];
        return Boolean(card && card.kind !== 'group');
      });
      if (validIds.length < 2) return null;
      const groupId: CardId = generateUuidV4();
      set((state) => {
        const space = state.spaces.find((s) => s.id === state.activeSpaceId);
        if (!space) return;
        pushUndoSnapshot(state);
        const xlLayout = space.layouts.xl ?? [];
        const firstAnchor = xlLayout.find((item) => validIds.includes(item.i));
        for (const id of validIds) removeCardFromAllSpaces(state.spaces, id);
        // 6-column mini grid, matching GroupCard and the seed (L12).
        const childLayout: LayoutItem[] = validIds.map((id, idx) => ({
          i: id,
          x: (idx % 2) * 3,
          y: Math.floor(idx / 2) * 2,
          w: 3,
          h: 2,
        }));
        state.cards[groupId] = {
          id: groupId,
          kind: 'group',
          title: (typeof title === 'string' ? title.trim().slice(0, 120) : '') || 'Grupo',
          pill: `${validIds.length} tarjetas`,
          childLayout,
        };
        appendCardToSpaceLayouts(
          space,
          groupId,
          6,
          Math.max(3, Math.ceil(validIds.length / 2) * 2 + 1),
          firstAnchor ? { x: firstAnchor.x, y: firstAnchor.y } : 'end',
          state.cards,
        );
        state.selectedCardIds = [groupId];
        if (state.focusedCardId && validIds.includes(state.focusedCardId)) state.focusedCardId = null;
      });
      schedulePersist();
      return groupId;
    },

    ungroupCard: (groupId) => {
      const group = get().cards[groupId];
      if (!group || group.kind !== 'group') return;
      set((state) => {
        const currentGroup = state.cards[groupId];
        if (!currentGroup || currentGroup.kind !== 'group') return;
        pushUndoSnapshot(state);
        const containingSpace =
          state.spaces.find((space) => topLevelIds(space).has(groupId)) ??
          state.spaces.find((s) => s.id === state.activeSpaceId);
        const groupAnchor = containingSpace?.layouts.xl?.find((item) => item.i === groupId);
        removeCardFromAllSpaces(state.spaces, groupId);
        if (containingSpace) {
          currentGroup.childLayout.forEach((child, idx) => {
            if (!state.cards[child.i]) return;
            const w = Math.max(3, child.w);
            const h = Math.max(2, child.h);
            appendCardToSpaceLayouts(
              containingSpace,
              child.i,
              w,
              h,
              groupAnchor
                ? { x: (groupAnchor.x + (idx % 2) * 4) % 12, y: groupAnchor.y + Math.floor(idx / 2) * h }
                : 'end',
              state.cards,
            );
          });
        }
        delete state.cards[groupId];
        clearCardReferences(state, new Set([groupId]));
      });
      schedulePersist();
    },

    togglePinCard: (cardId) => {
      set((state) => {
        const space =
          state.spaces.find((s) => topLevelIds(s).has(cardId)) ??
          state.spaces.find((s) => s.id === state.activeSpaceId);
        if (!space || !state.cards[cardId]) return;
        const pinned = space.pinnedCardIds ?? [];
        space.pinnedCardIds = pinned.includes(cardId) ? pinned.filter((id) => id !== cardId) : [...pinned, cardId];
      });
      schedulePersist();
    },

    setGroupChildLayout: (groupId, childLayout) => {
      if (!Array.isArray(childLayout)) return;
      set((state) => {
        const card = state.cards[groupId];
        if (!card || card.kind !== 'group') return;
        pushUndoSnapshot(state);
        const allowed = new Set(card.childLayout.map((c) => c.i));
        card.childLayout = childLayout
          .filter((item) => isPlainObject(item) && allowed.has(item.i))
          .map((item) => ({ i: item.i, x: item.x, y: item.y, w: item.w, h: item.h }));
      });
      schedulePersist();
    },

    navigateCard: (cardId, nav) => {
      if (typeof nav === 'object' && nav !== null && 'url' in nav) {
        // Typed in the card's address field: strict URL or search with the configured engine.
        const resolved =
          sanitizeNavigationUrl(nav.url) ?? resolveOmniboxInput(nav.url, get().settings.searchEngine)?.url ?? null;
        if (!resolved) return;
        set((state) => {
          const card = state.cards[cardId];
          if (card?.kind === 'web') card.url = resolved;
          const tile = state.webTiles[cardId];
          if (tile) {
            tile.url = resolved;
            tile.loading = true;
            tile.loadProgress = 0.2;
            tile.crashed = undefined;
          }
        });
        void ipc.call('tile.navigate', { id: cardId, nav: { url: resolved } }).catch(() => {});
        schedulePersist();
      } else if (nav === 'back' || nav === 'forward' || nav === 'reload' || nav === 'stop') {
        set((state) => {
          const tile = state.webTiles[cardId];
          if (tile && nav !== 'stop') {
            tile.loading = true;
            tile.crashed = undefined;
          }
        });
        void ipc.call('tile.navigate', { id: cardId, nav }).catch(() => {});
      }
    },

    toggleMuteCard: (cardId) => {
      const current = get();
      const card = current.cards[cardId];
      const runtime = current.webTiles[cardId];
      const nextMuted = !(runtime?.muted ?? (card?.kind === 'web' ? Boolean(card.muted) : false));
      set((state) => {
        const c = state.cards[cardId];
        if (c?.kind === 'web') c.muted = nextMuted;
        const t = state.webTiles[cardId];
        if (t) t.muted = nextMuted;
      });
      void ipc.call('tile.setMuted', { id: cardId, muted: nextMuted }).catch(() => {});
      schedulePersist();
    },

    suspendCard: (cardId) => {
      const card = get().cards[cardId];
      if (card?.kind !== 'web' || card.suspended) return;
      set((state) => {
        const c = state.cards[cardId];
        if (c?.kind === 'web') c.suspended = true;
      });
      if (createdTiles.has(cardId)) {
        void ipc
          .call('tile.snapshot', { id: cardId })
          .then((res) => {
            const snapshotUrl = safeImageSrc(res?.url);
            if (snapshotUrl) get().updateWebTileRuntime(cardId, { snapshotUrl });
          })
          .catch(() => {});
        void ipc.call('tile.suspend', { id: cardId }).catch(() => {});
      }
      schedulePersist();
    },

    resumeCard: (cardId) => {
      set((state) => {
        const c = state.cards[cardId];
        if (c?.kind === 'web') c.suspended = false;
      });
      if (createdTiles.has(cardId)) {
        void ipc.call('tile.resume', { id: cardId }).catch(() => {});
      } else {
        scheduleReconcile();
      }
      schedulePersist();
    },

    updateWebTileRuntime: (cardId, patch) => {
      set((state) => {
        const existing = state.webTiles[cardId];
        if (existing) {
          Object.assign(existing, patch);
          return;
        }
        const card = state.cards[cardId];
        if (card?.kind !== 'web') return;
        state.webTiles[cardId] = { ...createInitialWebTile(card), ...patch };
      });
    },

    setEditMode: (on, originCardId = null) => {
      set((state) => {
        state.editMode = Boolean(on);
        state.editOriginCardId = on && typeof originCardId === 'string' ? originCardId : null;
        if (!on) state.selectedCardIds = [];
      });
    },

    toggleEditMode: (originCardId = null) => {
      const next = !get().editMode;
      get().setEditMode(next, next ? originCardId : null);
    },

    setSelectedCards: (ids) => {
      if (!Array.isArray(ids)) return;
      set((state) => {
        state.selectedCardIds = Array.from(new Set(ids.filter((id) => typeof id === 'string' && state.cards[id])));
      });
    },

    toggleSelectCard: (id, multi) => {
      set((state) => {
        if (!state.cards[id]) return;
        const exists = state.selectedCardIds.includes(id);
        if (multi) {
          state.selectedCardIds = exists
            ? state.selectedCardIds.filter((item) => item !== id)
            : [...state.selectedCardIds, id];
        } else {
          state.selectedCardIds = exists && state.selectedCardIds.length === 1 ? [] : [id];
        }
      });
    },

    clearSelection: () => {
      set((state) => {
        state.selectedCardIds = [];
      });
    },

    setFocusedCard: (cardId) => {
      const st = get();
      if (cardId !== null) {
        // Only top-level cards of the active space can enter focus mode;
        // focusing a group child produced a phantom focus mode (L12).
        const active = st.spaces.find((s) => s.id === st.activeSpaceId);
        if (!active || !st.cards[cardId] || !topLevelIds(active).has(cardId)) return;
      }
      set((state) => {
        state.focusedCardId = cardId;
      });
      if (cardId && get().cards[cardId]?.kind === 'web') {
        void ipc.call('tile.focus', { id: cardId }).catch(() => {});
      } else {
        void ipc.call('shell.focusUi', { layer: 'base' }).catch(() => {});
      }
    },

    setKeyboardFocusCard: (cardId) => {
      set((state) => {
        state.keyboardFocusCardId = cardId !== null && typeof cardId === 'string' && state.cards[cardId] ? cardId : null;
      });
    },

    setLeftRailOpen: (open) => {
      set((state) => {
        state.leftRailOpen = Boolean(open);
      });
    },

    setActiveOverlay: (panel, settingsTab) => {
      const prev = get().activeOverlay;
      set((state) => {
        state.activeOverlay = panel;
        if (settingsTab) state.settingsTab = settingsTab;
        if (panel !== null) state.contextMenu = null;
      });
      // Closing the tour by any means (Esc, backdrop) marks it as completed.
      if (prev === 'tour' && panel !== 'tour' && !get().settings.tourCompleted) {
        get().updateSettings({ tourCompleted: true });
      }
      void ipc.call('shell.focusUi', { layer: panel !== null ? 'overlay' : 'base' }).catch(() => {});
      const next = get();
      broadcastChannel('overlay:state', {
        activeOverlay: next.activeOverlay,
        settingsTab: next.settingsTab,
        findCardId: next.findCardId,
        editGridAnchor: next.editGridAnchor,
      });
    },

    openEditGrid: (anchor) => {
      set((state) => {
        state.editGridAnchor = anchor;
      });
      get().setActiveOverlay('editGrid');
    },

    setSettingsTab: (tab) => {
      set((state) => {
        state.settingsTab = tab;
      });
      const next = get();
      broadcastChannel('overlay:state', { activeOverlay: next.activeOverlay, settingsTab: next.settingsTab });
    },

    setContextMenu: (menu) => {
      set((state) => {
        state.contextMenu = menu;
      });
      broadcastChannel('overlay:contextMenu', menu);
    },

    enqueuePermissionRequest: (raw) => {
      const req = sanitizePermissionItem(raw);
      if (!req) return;
      const st = get();
      if (st.permissionQueue.some((p) => p.requestId === req.requestId)) return;
      const knownTile = Boolean(st.cards[req.id]) || (req.id === AI_PANEL_TILE_ID && req.source !== 'widget');
      if (!knownTile || st.permissionQueue.length >= MAX_PERMISSION_QUEUE) {
        // Unknown tile or queue flooded: deny instead of stacking prompts.
        if (req.source === 'widget') {
          void ipc
            .call('widget.permissionResponse', { cardId: req.id, requestId: req.requestId, granted: false })
            .catch(() => {});
        } else {
          void ipc
            .call('tile.permissionResponse', { id: req.id, requestId: req.requestId, state: 'deny' })
            .catch(() => {});
        }
        return;
      }
      set((state) => {
        state.permissionQueue.push({ ...req, receivedAt: Date.now() });
        syncPermissionHead(state);
      });
    },

    respondPermission: (requestId, allow, remember) => {
      const st = get();
      const req = st.permissionQueue.find((p) => p.requestId === requestId);
      if (!req) return;
      if (req.source === 'widget') {
        // Widget grants are per package and persisted by the host (Settings → Widgets).
        void ipc
          .call('widget.permissionResponse', { cardId: req.id, requestId: req.requestId, granted: Boolean(allow) })
          .catch(() => {});
        set((state) => {
          state.permissionQueue = state.permissionQueue.filter((p) => p.requestId !== requestId);
          syncPermissionHead(state);
        });
        return;
      }
      const ctx =
        req.id === AI_PANEL_TILE_ID
          ? { profileId: DEFAULT_PROFILE_ID, private: false }
          : cardProfileContext(st, req.id);
      // Never remember anything for private profiles.
      const persist = Boolean(remember) && !ctx?.private;
      void ipc
        .call('tile.permissionResponse', {
          id: req.id,
          requestId: req.requestId,
          state: allow ? 'allow' : 'deny',
          remember: persist,
        })
        .catch(() => {});
      set((state) => {
        state.permissionQueue = state.permissionQueue.filter((p) => p.requestId !== requestId);
        syncPermissionHead(state);
        if (persist) {
          const record: PermissionRecord = {
            origin: req.origin,
            kind: req.kind,
            allow: Boolean(allow),
            updatedAt: Date.now(),
          };
          const idx = state.permissions.findIndex((p) => p.origin === req.origin && p.kind === req.kind);
          if (idx >= 0) state.permissions[idx] = record;
          else state.permissions.unshift(record);
        }
      });
      if (persist) schedulePersist();
    },

    revokePermission: (origin, kind) => {
      set((state) => {
        state.permissions = state.permissions.filter((p) => !(p.origin === origin && p.kind === kind));
      });
      void ipc.call('store.permissions.remove', { origin, kind }).catch(() => {});
      schedulePersist();
    },

    pushToast: (toast) => {
      if (!isPlainObject(toast) || typeof toast.message !== 'string') return '';
      const id = typeof toast.id === 'string' && toast.id ? toast.id.slice(0, 64) : generateUuidV4();
      const item: ToastItem = {
        id,
        message: toast.message.slice(0, 300),
        actionLabel: toast.actionLabel,
        actionType: toast.actionType && TOAST_ACTIONS.has(toast.actionType) ? toast.actionType : undefined,
        actionPayload: toast.actionPayload,
        createdAt: Date.now(),
        durationMs: toast.durationMs ?? 5000,
      };
      set((state) => {
        state.toasts.push(item);
        if (state.toasts.length > MAX_TOASTS) state.toasts.shift();
      });
      return id;
    },

    dismissToast: (id) => {
      set((state) => {
        state.toasts = state.toasts.filter((t) => t.id !== id);
      });
    },

    undo: () => {
      let changed = false;
      set((state) => {
        const snapshot = state.past.pop();
        if (!snapshot) return;
        changed = true;
        state.future.push(captureSnapshot(state));
        if (state.future.length > MAX_UNDO_HISTORY) state.future.shift();
        state.spaces = snapshot.spaces;
        state.cards = snapshot.cards;
        state.activeSpaceId = snapshot.activeSpaceId;
        state.webTiles = buildWebTilesMap(snapshot.cards, state.webTiles);
        clearDanglingReferences(state);
      });
      if (!changed) return;
      applyCurrentTheme(get());
      schedulePersist();
    },

    redo: () => {
      let changed = false;
      set((state) => {
        const snapshot = state.future.pop();
        if (!snapshot) return;
        changed = true;
        state.past.push(captureSnapshot(state));
        if (state.past.length > MAX_UNDO_HISTORY) state.past.shift();
        state.spaces = snapshot.spaces;
        state.cards = snapshot.cards;
        state.activeSpaceId = snapshot.activeSpaceId;
        state.webTiles = buildWebTilesMap(snapshot.cards, state.webTiles);
        clearDanglingReferences(state);
      });
      if (!changed) return;
      applyCurrentTheme(get());
      schedulePersist();
    },

    updateSettings: (patch) => {
      const clean = sanitizeSettingsPatch(patch, { allowUserCss: true }, get().settings);
      if (Object.keys(clean).length === 0) return;
      set((state) => {
        Object.assign(state.settings, clean);
        if (clean.shortcuts) state.settings.shortcuts = { ...clean.shortcuts };
      });
      if (clean.shortcuts && storeRole === 'base') syncReservedKeys(get().settings.shortcuts);
      if (typeof clean.adblockEnabled === 'boolean' && storeRole === 'base') {
        // The host's blocker is the source of truth (sl-core `adblockEnabled`).
        void ipc.call('adblock.setEnabled', { enabled: clean.adblockEnabled }).catch(() => {});
      }
      applyCurrentTheme(get());
      schedulePersist();
    },

    importBundle: (bundle, options) => {
      let validated;
      try {
        validated = validateImportBundle(bundle);
      } catch (err) {
        get().pushToast({
          message:
            err instanceof ImportError ? `Importación rechazada: ${err.message}` : 'No se pudo importar la configuración',
        });
        return false;
      }
      const { spaces, cards, settingsPatch, userCss, droppedCards } = validated;
      set((state) => {
        pushUndoSnapshot(state);
        let order = state.spaces.reduce((max, s) => Math.max(max, s.order), -1) + 1;
        for (const space of [...spaces].sort((a, b) => a.order - b.order)) {
          state.spaces.push({ ...space, order: order++ });
        }
        for (const card of Object.values(cards)) {
          state.cards[card.id] = card;
          if (card.kind === 'web') state.webTiles[card.id] = createInitialWebTile(card);
        }
        if (options?.applySettings) {
          Object.assign(state.settings, settingsPatch);
          if (settingsPatch.shortcuts) state.settings.shortcuts = { ...settingsPatch.shortcuts };
        }
        if (options?.applyUserCss && userCss !== null && userCss.length <= MAX_USER_CSS_LENGTH) {
          state.settings.userCss = userCss;
        }
      });
      applyCurrentTheme(get());
      schedulePersist();
      get().pushToast({
        message:
          droppedCards > 0
            ? `Configuración importada (${droppedCards} tarjetas con direcciones no permitidas se omitieron)`
            : 'Configuración importada correctamente',
      });
      return true;
    },

    addBookmark: (url, title, folder) => {
      const safe = sanitizeNavigationUrl(url);
      if (!safe || safe === ABOUT_BLANK) {
        get().pushToast({ message: 'Solo se pueden guardar direcciones http(s)' });
        return null;
      }
      const entry: BookmarkEntry = {
        id: generateUuidV4(),
        url: safe,
        title: (typeof title === 'string' ? title.trim().slice(0, 512) : '') || safe,
        ...(typeof folder === 'string' && folder.trim() ? { folder: folder.trim().slice(0, 80) } : {}),
        createdAt: Date.now(),
      };
      set((state) => {
        state.bookmarks = [entry, ...state.bookmarks.filter((b) => b.url !== safe)];
      });
      schedulePersist();
      return entry;
    },

    removeBookmark: (id) => {
      set((state) => {
        state.bookmarks = state.bookmarks.filter((b) => b.id !== id);
      });
      schedulePersist();
    },

    addHistory: (url, title, cardId) => {
      const safe = sanitizeNavigationUrl(url);
      if (!safe || safe === ABOUT_BLANK) return;
      if (cardId) {
        const ctx = cardProfileContext(get(), cardId);
        if (!ctx || ctx.private) return; // InPrivate never records history.
      }
      const profileId = cardId ? cardProfileContext(get(), cardId)?.profileId : undefined;
      set((state) => {
        state.history.unshift({
          id: generateUuidV4(),
          url: safe,
          title: (typeof title === 'string' ? title.trim().slice(0, 512) : '') || safe,
          visitedAt: Date.now(),
          ...(profileId && profileId !== DEFAULT_PROFILE_ID ? { profileId } : {}),
        });
        if (state.history.length > MAX_HISTORY_ENTRIES) state.history.length = MAX_HISTORY_ENTRIES;
      });
      schedulePersist();
    },

    simulateDownload: (file, url) => {
      const id = `dl-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
      const fileName = (typeof file === 'string' && file.trim()) || 'informe-starlight.pdf';
      const downloadUrl =
        (typeof url === 'string' && url.trim()) || `https://starlight.app/downloads/${encodeURIComponent(fileName)}`;
      const total = 3_600_000;

      const emitStep = (received: number, dlState: DownloadEntry['state'], knownTotal: number | null) => {
        const mock = getMockBackend();
        if (mock) {
          mock.emitEvent('download.progress', {
            id,
            url: downloadUrl,
            file: fileName,
            received,
            total: knownTotal,
            state: dlState,
          });
        } else {
          applyDownloadProgress({ id, url: downloadUrl, file: fileName, received, total: knownTotal, state: dlState });
        }
      };

      emitStep(Math.round(total * 0.15), 'inProgress', null);
      get().pushToast({ message: `Descargando ${fileName}`, actionLabel: 'Ver descargas', actionType: 'open-downloads' });
      setTimeout(() => emitStep(Math.round(total * 0.55), 'inProgress', total), 220);
      setTimeout(() => emitStep(total, 'completed', total), 480);
      return id;
    },
  })),
);

// --------------------------------------------------------- role switching

/**
 * Must be called before rendering. In `overlay`, every mutating action is
 * replaced by a proxy that sends an intent to base; the overlay never
 * persists, never runs undo/redo and never handles host events itself.
 */
export function configureStoreRole(role: StoreRole): void {
  storeRole = role;
  if (role !== 'overlay') return;
  const proxies: Record<string, (...args: unknown[]) => unknown> = {};
  for (const name of INTENT_ACTIONS) {
    proxies[name] = (...args: unknown[]) => {
      sendIntent(name, args);
      return undefined;
    };
  }
  proxies.addSpace = (...args: unknown[]) => {
    const id = typeof args[3] === 'string' ? args[3] : generateUuidV4();
    sendIntent('addSpace', [args[0] ?? null, args[1] ?? null, args[2] ?? null, id, args[4] ?? null]);
    return id;
  };
  proxies.pushToast = (...args: unknown[]) => {
    const toast = isPlainObject(args[0]) ? args[0] : {};
    const id = typeof toast.id === 'string' ? toast.id : generateUuidV4();
    sendIntent('pushToast', [{ ...toast, id }]);
    return id;
  };
  useStarlightStore.setState(proxies as unknown as Partial<StarlightStore>);
}

// ------------------------------------------------------------- shortcuts

const MODIFIER_ORDER = ['Ctrl', 'Alt', 'Shift', 'Meta'] as const;

/**
 * Browser shortcuts that must also work while a page has keyboard focus: the host reserves
 * them (`shell.setReservedKeys`) and they arrive as `shell.keys`.
 */
export const BROWSER_COMBOS = ['Ctrl+F', 'Ctrl+P', 'Ctrl+Plus', 'Ctrl+Minus', 'Ctrl+0', 'F12', 'Ctrl+Shift+N'] as const;

/** Combos the host reserves for this UI: the browser ones + remapped app shortcuts. */
export function reservedCombos(shortcuts: ShortcutMap): string[] {
  const out = new Set<string>(BROWSER_COMBOS);
  for (const key of ['commandPalette', 'newCard', 'editMode', 'closeCard', 'toggleRail'] as const) {
    const c = normalizeCombo(shortcuts[key] ?? '');
    // The host accepts letters/digits with Ctrl/Alt and F-keys; skip anything else.
    if (/^(Ctrl\+)?(Alt\+)?(Shift\+)?([A-Z0-9]|F\d{1,2})$/.test(c) && (/^(Ctrl|Alt)\+/.test(c) || /^F\d/.test(c))) {
      out.add(c.replace(/^(Ctrl\+)?(Alt\+)?(Shift\+)?/, (_m, ctrl, alt, shift) => `${ctrl ?? ''}${shift ?? ''}${alt ?? ''}`));
    }
  }
  return [...out].slice(0, 32);
}

let lastReservedKeys = '';
function syncReservedKeys(shortcuts: ShortcutMap): void {
  const combos = reservedCombos(shortcuts);
  const sig = combos.join(',');
  if (sig === lastReservedKeys) return;
  lastReservedKeys = sig;
  void ipc.call('shell.setReservedKeys', { combos }).catch(() => {});
}

/** The web card browser shortcuts act on: focus mode, else keyboard focus. */
export function targetWebCard(st: Pick<StarlightState, 'cards' | 'focusedCardId' | 'keyboardFocusCardId'>): CardId | null {
  for (const id of [st.focusedCardId, st.keyboardFocusCardId]) {
    if (id && st.cards[id]?.kind === 'web') return id;
  }
  return null;
}

/** `ctrl+shift+z` / `Shift+Ctrl+Z` → `Ctrl+Shift+Z`; `Esc` → `Escape`. */
export function normalizeCombo(combo: string): string {
  const parts = combo
    .split('+')
    .map((p) => p.trim())
    .filter(Boolean);
  const mods = new Set<string>();
  let key = '';
  for (const p of parts) {
    const lower = p.toLowerCase();
    if (lower === 'ctrl' || lower === 'control') mods.add('Ctrl');
    else if (lower === 'alt') mods.add('Alt');
    else if (lower === 'shift') mods.add('Shift');
    else if (lower === 'meta' || lower === 'cmd' || lower === 'win') mods.add('Meta');
    else key = p;
  }
  if (key.toLowerCase() === 'esc') key = 'Escape';
  else if (key === '=' || key.toLowerCase() === 'plus') key = 'Plus';
  else if (key === '-' || key.toLowerCase() === 'minus') key = 'Minus';
  else if (key.length === 1) key = key.toUpperCase();
  return [...MODIFIER_ORDER.filter((m) => mods.has(m)), key].join('+');
}

export function comboFromKeyboardEvent(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>): string | null {
  if (['Control', 'Shift', 'Alt', 'Meta', 'OS'].includes(e.key)) return null;
  const parts: string[] = [];
  if (e.ctrlKey) parts.push('Ctrl');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  if (e.metaKey) parts.push('Meta');
  // `+` cannot travel inside a `+`-joined combo: name the zoom keys.
  const key = e.key === ' ' ? 'Space' : e.key === '+' || e.key === '=' ? 'Plus' : e.key === '-' ? 'Minus' : e.key;
  parts.push(key);
  // Ctrl+Shift+'+' (US layouts) is still "zoom in".
  const combo = normalizeCombo(parts.join('+'));
  return combo === 'Ctrl+Shift+Plus' ? 'Ctrl+Plus' : combo;
}

/** Esc cascade shared by the base keyboard handler and `shell.keys {combo:'Esc'}`. */
export function handleEscape(): boolean {
  const s = useStarlightStore.getState();
  if (s.contextMenu) {
    s.setContextMenu(null);
    return true;
  }
  if (s.activeOverlay === 'find') {
    s.closeFind();
    return true;
  }
  if (s.activeOverlay) {
    s.setActiveOverlay(null);
    return true;
  }
  if (s.focusedCardId) {
    s.setFocusedCard(null);
    return true;
  }
  if (s.editMode) {
    s.setEditMode(false);
    return true;
  }
  if (s.selectedCardIds.length > 0) {
    s.clearSelection();
    return true;
  }
  return false;
}

/**
 * Single shortcut dispatcher (L9): honours the user's remapped
 * `settings.shortcuts` for both DOM key events and `shell.keys` from the host.
 * `newCard` always opens the palette (same behaviour from page or UI).
 */
export function runShortcut(combo: string, opts: { editable?: boolean } = {}): boolean {
  const s = useStarlightStore.getState();
  const c = normalizeCombo(combo);
  if (c === 'Escape') return opts.editable ? false : handleEscape();
  const map = s.settings.shortcuts;
  const is = (key: keyof ShortcutMap) => normalizeCombo(map[key] ?? '') === c;

  if (is('commandPalette') || is('newCard')) {
    s.setActiveOverlay(s.activeOverlay === 'palette' ? null : 'palette');
    return true;
  }
  if (is('editMode')) {
    s.toggleEditMode(s.keyboardFocusCardId);
    return true;
  }
  // Browser shortcuts (also reserved while a page has focus).
  if (c === 'Ctrl+F') {
    if (s.activeOverlay === 'find') s.closeFind();
    else s.openFind();
    return true;
  }
  const target = targetWebCard(s);
  if (c === 'Ctrl+P' || c === 'F12' || c === 'Ctrl+Plus' || c === 'Ctrl+Minus' || c === 'Ctrl+0') {
    if (!target) return false;
    if (c === 'Ctrl+P') void ipc.call('tile.print', { id: target }).catch(() => {});
    // DevTools only ever for web tiles (the UI webviews have them off in release).
    else if (c === 'F12') void ipc.call('tile.devtools', { id: target }).catch(() => {});
    else s.zoomCard(target, c === 'Ctrl+Plus' ? 'in' : c === 'Ctrl+Minus' ? 'out' : 'reset');
    return true;
  }
  if (c === 'Ctrl+Shift+N') {
    const id = s.addSpace(null, null, true);
    if (id) s.setActiveSpace(id);
    return true;
  }
  if (opts.editable) return false;
  if (is('toggleRail')) {
    s.setLeftRailOpen(!s.leftRailOpen);
    return true;
  }
  if (is('redo') || c === 'Ctrl+Y') {
    s.redo();
    return true;
  }
  if (is('undo')) {
    s.undo();
    return true;
  }
  if (is('closeCard')) {
    if (s.focusedCardId) s.closeCard(s.focusedCardId);
    else if (s.selectedCardIds.length > 0) s.closeSelectedCards();
    else if (s.keyboardFocusCardId) s.closeCard(s.keyboardFocusCardId);
    return true;
  }
  const spaceMatch = /^Ctrl\+([1-9])$/.exec(c);
  if (spaceMatch) {
    const sorted = [...s.spaces].sort((a, b) => a.order - b.order);
    const space = sorted[Number(spaceMatch[1]) - 1];
    if (space) {
      s.setActiveSpace(space.id);
      return true;
    }
  }
  return false;
}

// ----------------------------------------------------------- IPC events

function applyDownloadProgress(payload: {
  id: string;
  url: string;
  file: string;
  received: number;
  total: number | null;
  state: DownloadEntry['state'];
  tileId?: string | null;
}): void {
  const st = useStarlightStore.getState();
  const ctx = payload.tileId ? cardProfileContext(st, payload.tileId) : null;
  if (ctx?.private) privateDownloadIds.set(payload.id, ctx.profileId);
  useStarlightStore.setState((state) => {
    const idx = state.downloads.findIndex((d) => d.id === payload.id);
    const existing = idx >= 0 ? state.downloads[idx] : undefined;
    const entry: DownloadEntry = {
      id: payload.id,
      url: payload.url,
      file: payload.file,
      received: payload.received,
      total: payload.total,
      state: payload.state,
      startedAt: existing?.startedAt ?? Date.now(),
      ...(existing?.profileId
        ? { profileId: existing.profileId }
        : ctx && ctx.profileId !== DEFAULT_PROFILE_ID
          ? { profileId: ctx.profileId }
          : {}),
    };
    if (idx >= 0) state.downloads[idx] = entry;
    else {
      state.downloads.unshift(entry);
      if (state.downloads.length > 200) state.downloads.length = 200;
    }
  });
  if (payload.state !== 'inProgress') schedulePersist();
}

let boundCleanup: (() => void) | null = null;

function isBroadcastEnvelope(value: unknown): value is { senderId: string; data: unknown } {
  return isPlainObject(value) && typeof value.senderId === 'string' && 'data' in value;
}

const OVERLAY_PANELS = new Set<OverlayPanel>([
  null,
  'palette',
  'settings',
  'widgets',
  'history',
  'bookmarks',
  'downloads',
  'tour',
  'find',
  'newSpace',
  'closePrivate',
  'editGrid',
]);
const SETTINGS_TABS = new Set<SettingsTab>([
  'apariencia',
  'espacios',
  'privacidad',
  'perfiles',
  'extensiones',
  'widgets',
  'atajos',
  'avanzado',
]);
const CONTEXT_KINDS = new Set(['page', 'link', 'image', 'selection', 'audio', 'video']);

function sanitizeContextMenu(raw: unknown): ContextMenuState | null {
  if (!isPlainObject(raw)) return null;
  const { id, x, y, kind } = raw;
  if (typeof id !== 'string' || typeof x !== 'number' || typeof y !== 'number') return null;
  if (!Number.isFinite(x) || !Number.isFinite(y) || typeof kind !== 'string' || !CONTEXT_KINDS.has(kind)) return null;
  const linkUrl = sanitizeNavigationUrl(raw.linkUrl) ?? undefined;
  const srcUrl = sanitizeNavigationUrl(raw.srcUrl) ?? undefined;
  return {
    id,
    x,
    y,
    kind,
    ...(linkUrl && linkUrl !== ABOUT_BLANK ? { linkUrl } : {}),
    ...(srcUrl && srcUrl !== ABOUT_BLANK ? { srcUrl } : {}),
    ...(typeof raw.selection === 'string' ? { selection: raw.selection.slice(0, 1000) } : {}),
  };
}

function handleBroadcast(channel: string, payload: unknown): void {
  let data = payload;
  if (isBroadcastEnvelope(payload)) {
    if (payload.senderId === WINDOW_INSTANCE_ID) return;
    data = payload.data;
  } else {
    return; // Only enveloped messages from our own UI layers are accepted.
  }

  if (channel === SYNC_CHANNEL) {
    if (storeRole === 'overlay') applySyncSnapshot(data);
    return;
  }
  if (channel === INTENT_CHANNEL) {
    if (storeRole !== 'base' || !isPlainObject(data)) return;
    const { action, args } = data;
    if (typeof action !== 'string' || !INTENT_SET.has(action) || !Array.isArray(args) || args.length > 6) return;
    if (action === 'requestSync') {
      scheduleSync(true);
      return;
    }
    const fn = useStarlightStore.getState()[action as IntentAction] as (...a: unknown[]) => unknown;
    try {
      fn(...args);
    } catch (err) {
      console.error(`[store] intent ${action} failed`, err);
    }
    return;
  }
  if (channel === 'overlay:state' && isPlainObject(data)) {
    useStarlightStore.setState((state) => {
      if ('activeOverlay' in data && OVERLAY_PANELS.has(data.activeOverlay as OverlayPanel)) {
        state.activeOverlay = data.activeOverlay as OverlayPanel;
      }
      if (typeof data.settingsTab === 'string' && SETTINGS_TABS.has(data.settingsTab as SettingsTab)) {
        state.settingsTab = data.settingsTab as SettingsTab;
      }
      if ('editGridAnchor' in data) {
        state.editGridAnchor = sanitizeAnchor(data.editGridAnchor);
      }
      if ('findCardId' in data) {
        state.findCardId = typeof data.findCardId === 'string' && state.cards[data.findCardId] ? data.findCardId : null;
      }
    });
    return;
  }
  if (channel === 'overlay:contextMenu') {
    const menu = data === null ? null : sanitizeContextMenu(data);
    if (data !== null && !menu) return;
    useStarlightStore.setState((state) => {
      state.contextMenu = menu;
    });
  }
}

export function bindIpcListeners(): () => void {
  if (boundCleanup) return boundCleanup;
  const unsubs: Array<() => void> = [];
  unsubs.push(ipc.onEvent('store.broadcast', ({ channel, payload }) => handleBroadcast(channel, payload)));

  // Host events mutate state, so only the base layer handles them: both
  // layers receive every event, and handling them twice duplicated cards,
  // toasts and permission prompts (C4).
  if (storeRole === 'base') {
    const store = () => useStarlightStore.getState();

    unsubs.push(
      ipc.onEvent('tile.title', ({ id, title }) => {
        const clean = title.slice(0, 512);
        useStarlightStore.setState((state) => {
          const runtime = state.webTiles[id];
          if (runtime) runtime.title = clean;
          const card = state.cards[id];
          if (card?.kind === 'web') card.title = clean;
        });
      }),
      ipc.onEvent('tile.favicon', ({ id, url }) => {
        store().updateWebTileRuntime(id, { favicon: safeImageSrc(url) });
      }),
      ipc.onEvent('tile.url', ({ id, url }) => {
        const prevUrl = store().webTiles[id]?.url;
        const safe = sanitizeNavigationUrl(url);
        const newSite = siteOf(url);
        if (
          newSite &&
          newSite !== siteOf(prevUrl) &&
          store().cards[id]?.kind === 'web' &&
          // Never apply the per-site memory inside a private space (MEDIO 15).
          cardProfileContext(store(), id)?.private === false
        ) {
          const remembered = store().settings.siteZoom?.[newSite] ?? 1;
          const card = store().cards[id] as WebCard;
          if (Math.abs((card.zoom ?? 1) - remembered) > 0.001) {
            useStarlightStore.setState((state) => {
              const c = state.cards[id];
              if (c?.kind === 'web') {
                if (Math.abs(remembered - 1) < 0.001) delete c.zoom;
                else c.zoom = remembered;
              }
            });
            void ipc.call('tile.setZoom', { id, factor: remembered }).catch(() => {});
          }
        }
        useStarlightStore.setState((state) => {
          const runtime = state.webTiles[id];
          if (runtime) runtime.url = url.slice(0, 8192);
          const card = state.cards[id];
          if (card?.kind === 'web' && safe) card.url = safe;
        });
        if (safe && prevUrl && prevUrl !== url) {
          store().addHistory(safe, store().webTiles[id]?.title ?? safe, id);
        } else if (safe) {
          schedulePersist();
        }
      }),
      ipc.onEvent('tile.loadState', ({ id, state: loadState, progress }) => {
        const p = typeof progress === 'number' ? Math.min(1, Math.max(0, progress)) : undefined;
        store().updateWebTileRuntime(id, {
          loading: loadState === 'loading',
          loadProgress: p ?? (loadState === 'complete' ? 1 : 0),
        });
      }),
      ipc.onEvent('tile.audio', ({ id, playing, muted }) => {
        useStarlightStore.setState((state) => {
          const runtime = state.webTiles[id];
          if (runtime) {
            runtime.audioPlaying = playing;
            runtime.muted = muted;
          }
          const card = state.cards[id];
          if (card?.kind === 'web') card.muted = muted;
        });
      }),
      ipc.onEvent('tile.security', ({ id, state }) => {
        store().updateWebTileRuntime(id, { security: state });
      }),
      ipc.onEvent('tile.navState', ({ id, canBack, canForward }) => {
        store().updateWebTileRuntime(id, { canBack, canForward });
      }),
      ipc.onEvent('tile.newWindow', (payload) => {
        store().openFromOpener(payload.openerId, payload.url, payload.private);
      }),
      ipc.onEvent('tile.navigationBlocked', ({ id, reason }) => {
        if ((!store().cards[id] && id !== AI_PANEL_TILE_ID) || !allowBlockedNotice(Date.now())) return;
        store().pushToast({
          message:
            reason === 'popup'
              ? 'Se bloqueó una ventana emergente'
              : reason === 'externalScheme'
                ? 'Se bloqueó la apertura de una aplicación externa'
                : 'Se bloqueó una dirección no permitida',
        });
      }),
      ipc.onEvent('tile.contextMenu', (payload) => {
        const menu = sanitizeContextMenu(payload);
        if (menu && store().cards[menu.id]) store().setContextMenu(menu);
      }),
      ipc.onEvent('tile.permission', (payload) => {
        store().enqueuePermissionRequest({
          id: payload.id,
          requestId: payload.requestId,
          kind: payload.kind,
          origin: payload.origin,
        });
      }),
      ipc.onEvent('tile.fullscreen', ({ id, on }) => {
        const s = store();
        s.updateWebTileRuntime(id, { fullscreen: on });
        if (on) s.setFocusedCard(id);
        else if (s.focusedCardId === id) s.setFocusedCard(null);
      }),
      ipc.onEvent('tile.crashed', ({ id, reason }) => {
        const s = store();
        if (!s.cards[id] && id !== AI_PANEL_TILE_ID) return;
        s.updateWebTileRuntime(id, { crashed: reason, loading: false });
        s.pushToast({
          message: 'Una tarjeta web dejó de responder',
          actionLabel: 'Recargar',
          actionType: 'reload-card',
          actionPayload: id,
        });
      }),
      ipc.onEvent('tile.focusChanged', ({ id }) => {
        store().setKeyboardFocusCard(id);
      }),
      ipc.onEvent('download.progress', (payload) => {
        applyDownloadProgress(payload);
      }),
      ipc.onEvent('shell.keys', ({ combo }) => {
        runShortcut(combo);
      }),
      ipc.onEvent('tile.blockedCount', ({ id, count }) => {
        if (store().webTiles[id]?.blockedCount === count) return;
        store().updateWebTileRuntime(id, { blockedCount: count });
      }),
      ipc.onEvent('widget.permission', (p) => {
        store().enqueuePermissionRequest({
          id: p.cardId,
          requestId: p.requestId,
          kind: p.permission,
          origin: p.widgetName,
          source: 'widget',
          widgetName: p.widgetName,
        });
      }),
      ipc.onEvent('widget.toast', ({ cardId, message }) => {
        if (!store().cards[cardId]) return;
        store().pushToast({ message: message.slice(0, 200) });
      }),
      ipc.onEvent('widget.openUrl', ({ cardId, url }) => {
        const s = store();
        if (s.cards[cardId]?.kind !== 'widget') return;
        const safe = sanitizeNavigationUrl(url);
        if (!safe) return;
        const spaceId = computeCardOwners(s).get(cardId);
        s.addWebCard(safe, { ...(spaceId ? { spaceId } : {}), afterCardId: cardId });
      }),
      ipc.onEvent('shell.launch', (launch) => {
        // Launches can arrive before the saved state is loaded: applied right after it.
        if (!store().hydrated) {
          if (pendingLaunches.length < 64) pendingLaunches.push(launch);
          return;
        }
        runLaunch(launch);
      }),
    );
  }

  boundCleanup = () => {
    for (const unsub of unsubs) unsub();
    boundCleanup = null;
  };
  return boundCleanup;
}

type Launch = import('../types/contracts').IpcEventMap['shell.launch'];
const pendingLaunches: Launch[] = [];

/** `shell.launch`: URL from the command line / Jump List, new card, private space. */
function runLaunch(launch: Launch): void {
  const s = useStarlightStore.getState();
  if (launch.kind === 'openUrl') {
    const safe = sanitizeNavigationUrl(launch.url);
    if (safe) s.addWebCard(safe);
  } else if (launch.kind === 'newCard') {
    s.setActiveOverlay('palette');
  } else {
    const id = s.addSpace('Privado', null, true);
    if (id) s.setActiveSpace(id);
  }
}

function runPendingLaunches(): void {
  for (const l of pendingLaunches.splice(0)) runLaunch(l);
}
