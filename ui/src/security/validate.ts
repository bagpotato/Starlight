/**
 * Strict validation for data that crosses a trust boundary into the store:
 * imported ExportBundles (audit C2), persisted `ui.state` from Rust, and the
 * `state:sync` snapshots exchanged between base and overlay (C4).
 */
import {
  clampEditGridDotSize,
  clampEditGridOpacity,
  isEditGridStyle,
} from '../grid/editGridConfig';
import { DEFAULT_SETTINGS, generateUuidV4 } from '../store/seedData';
import { isValidStarVidId } from '../theme/starVids';
import type { CoreSettings } from '../types/generated';
import {
  DEFAULT_PROFILE_ID,
  type AppSettings,
  type BookmarkEntry,
  type Breakpoint,
  type Card,
  type CardId,
  type DownloadEntry,
  type HistoryEntry,
  type LayoutItem,
  type PermissionRecord,
  type PersistedState,
  type Profile,
  type ShortcutMap,
  type Space,
  type WallpaperConfig,
  type WallpaperKind,
} from '../types/model';
import {
  isHexColor,
  isSafeCssColor,
  isSafeGradient,
  isSafeWallpaperImage,
  MAX_USER_CSS_LENGTH,
  safeAccent,
  sanitizeFontFamily,
} from './css';
import { createDict, hasOwn, isPlainObject, sanitizeJsonValue, UnsafeJsonError } from './objects';
import { normalizeSearchEngine, safeImageSrc, sanitizeNavigationUrl, ABOUT_BLANK } from './url';

// ---------------------------------------------------------------- primitives

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const ENTITY_ID_RE = /^[A-Za-z0-9._:-]{1,128}$/;
const WIDGET_ID_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/i;
const SHORTCUT_RE = /^[A-Za-z0-9+ ]{1,32}$/;

export const MAX_IMPORT_BYTES = 5 * 1024 * 1024;
export const MAX_SPACES = 64;
export const MAX_CARDS = 2000;
export const MAX_LAYOUT_ITEMS = 2000;
export const MAX_HISTORY = 500;
export const MAX_BOOKMARKS = 5000;
export const MAX_DOWNLOADS = 200;
export const MAX_PERMISSIONS = 500;
export const MAX_LIVE_TILES_LIMIT = 64;

export const BREAKPOINTS: readonly Breakpoint[] = ['xl', 'lg', 'md', 'sm'];
const BREAKPOINT_SET = new Set<string>(BREAKPOINTS);
const BP_COLS: Record<Breakpoint, number> = { xl: 12, lg: 8, md: 6, sm: 4 };
export const CARD_TINT_IDS: ReadonlySet<string> = new Set(['sky', 'mint', 'lavender', 'sand', 'rose']);
const WALLPAPER_KINDS = new Set<WallpaperKind>(['mica', 'acrylic', 'solid', 'gradient', 'image', 'video']);

export function isUuid(v: unknown): v is string {
  return typeof v === 'string' && UUID_RE.test(v);
}

export function isProfileId(v: unknown): v is string {
  return v === DEFAULT_PROFILE_ID || isUuid(v);
}

function isEntityId(v: unknown): v is string {
  return typeof v === 'string' && ENTITY_ID_RE.test(v);
}

function str(v: unknown, max: number): string | undefined {
  if (typeof v !== 'string') return undefined;
  return v.length > max ? v.slice(0, max) : v;
}

function int(v: unknown, min: number, max: number): number | undefined {
  if (typeof v !== 'number' || !Number.isFinite(v)) return undefined;
  const r = Math.round(v);
  return r < min || r > max ? undefined : r;
}

function clampNum(v: unknown, min: number, max: number): number | undefined {
  if (typeof v !== 'number' || !Number.isFinite(v)) return undefined;
  return Math.min(max, Math.max(min, v));
}

function finiteTime(v: unknown): number | undefined {
  return typeof v === 'number' && Number.isFinite(v) && v >= 0 ? v : undefined;
}

// ------------------------------------------------------------------ settings

export interface SettingsSanitizeOptions {
  /** Whether `userCss` may be taken from the input (never for imported themes/bundles). */
  allowUserCss?: boolean;
}

const LEGACY_PLACEMENT: Record<string, CoreSettings['newCardPlacement']> = {
  'right-of-focus': 'afterFocused',
  'grid-auto': 'end',
  'focus-mode': 'afterFocused',
};

function sanitizeShortcuts(raw: unknown, base: ShortcutMap): ShortcutMap {
  const out: ShortcutMap = { ...base };
  if (!isPlainObject(raw)) return out;
  for (const key of Object.keys(base) as Array<keyof ShortcutMap>) {
    const v = raw[key];
    if (hasOwn(raw, key) && typeof v === 'string' && SHORTCUT_RE.test(v)) {
      out[key] = v;
    }
  }
  return out;
}

/**
 * Validates a settings patch field by field (unknown/invalid fields are
 * dropped). Accepts the legacy UI names (`cardRadius`, `shadowIntensity`
 * 0..100, density `'normal'`, engine ids, `newCardBehavior`) and maps them
 * to the sl-core names/values.
 */
export function sanitizeSettingsPatch(
  raw: unknown,
  options: SettingsSanitizeOptions = {},
  base: AppSettings = DEFAULT_SETTINGS,
): Partial<AppSettings> {
  const out: Partial<AppSettings> = {};
  if (!isPlainObject(raw)) return out;
  const has = (k: string) => hasOwn(raw, k);

  if (has('theme') && (raw.theme === 'light' || raw.theme === 'dark' || raw.theme === 'system')) {
    out.theme = raw.theme;
  }
  if (has('accent') && isHexColor(raw.accent)) out.accent = (raw.accent as string).trim();
  if (has('density')) {
    if (raw.density === 'compact' || raw.density === 'comfortable' || raw.density === 'spacious') {
      out.density = raw.density;
    } else if (raw.density === 'normal') {
      out.density = 'comfortable';
    }
  }
  const radius = has('radius') ? clampNum(raw.radius, 0, 28) : has('cardRadius') ? clampNum(raw.cardRadius, 0, 28) : undefined;
  if (radius !== undefined) out.radius = Math.round(radius);
  if (has('shadow')) {
    const v = clampNum(raw.shadow, 0, 1);
    if (v !== undefined) out.shadow = v;
  } else if (has('shadowIntensity')) {
    const v = clampNum(raw.shadowIntensity, 0, 100);
    if (v !== undefined) out.shadow = Math.round(v) / 100;
  }
  if (has('reduceMotion') && typeof raw.reduceMotion === 'boolean') out.reduceMotion = raw.reduceMotion;
  if (has('maxLiveTiles')) {
    const v = clampNum(raw.maxLiveTiles, 1, MAX_LIVE_TILES_LIMIT);
    if (v !== undefined) out.maxLiveTiles = Math.round(v);
  }
  if (has('searchEngine') && typeof raw.searchEngine === 'string') {
    out.searchEngine = normalizeSearchEngine(raw.searchEngine);
  }
  if (
    has('newCardPlacement') &&
    (raw.newCardPlacement === 'afterFocused' || raw.newCardPlacement === 'end' || raw.newCardPlacement === 'start')
  ) {
    out.newCardPlacement = raw.newCardPlacement;
  } else if (has('newCardBehavior') && typeof raw.newCardBehavior === 'string') {
    const mapped = LEGACY_PLACEMENT[raw.newCardBehavior];
    if (mapped) out.newCardPlacement = mapped;
  }
  if (options.allowUserCss && has('userCss') && typeof raw.userCss === 'string') {
    out.userCss = raw.userCss.slice(0, MAX_USER_CSS_LENGTH);
  }
  if (has('fontFamily') && typeof raw.fontFamily === 'string') {
    out.fontFamily = sanitizeFontFamily(raw.fontFamily, base.fontFamily);
  }
  if (has('shortcuts')) out.shortcuts = sanitizeShortcuts(raw.shortcuts, base.shortcuts);
  for (const key of ['passwordAutosave', 'autofillEnabled', 'adblockEnabled', 'tourCompleted'] as const) {
    if (has(key) && typeof raw[key] === 'boolean') out[key] = raw[key] as boolean;
  }
  if (has('siteZoom')) out.siteZoom = sanitizeSiteZoom(raw.siteZoom);
  if (has('editGridStyle') && isEditGridStyle(raw.editGridStyle)) {
    out.editGridStyle = raw.editGridStyle;
  }
  if (has('editGridDotSize') && typeof raw.editGridDotSize === 'number' && Number.isFinite(raw.editGridDotSize)) {
    out.editGridDotSize = clampEditGridDotSize(raw.editGridDotSize);
  }
  if (has('editGridOpacity') && typeof raw.editGridOpacity === 'number' && Number.isFinite(raw.editGridOpacity)) {
    out.editGridOpacity = clampEditGridOpacity(raw.editGridOpacity);
  }
  if (has('editGridColor') && typeof raw.editGridColor === 'string') {
    const trimmed = raw.editGridColor.trim();
    if (trimmed === 'auto' || trimmed === 'accent' || isHexColor(trimmed)) {
      out.editGridColor = trimmed;
    }
  }
  if (has('editGridWave') && typeof raw.editGridWave === 'boolean') {
    out.editGridWave = raw.editGridWave;
  }
  return out;
}

/** Lowercase host names (no port) as zoom keys. */
const SITE_HOST = /^[a-z0-9.-]{1,253}$/;
export const MAX_SITE_ZOOM_ENTRIES = 500;

/** `host → factor` (0.25..5); unknown shapes are dropped, at most 500 sites. */
export function sanitizeSiteZoom(raw: unknown): Record<string, number> {
  const out = createDict<number>();
  if (!isPlainObject(raw)) return out;
  let n = 0;
  for (const [host, v] of Object.entries(raw)) {
    if (n >= MAX_SITE_ZOOM_ENTRIES) break;
    if (!SITE_HOST.test(host) || typeof v !== 'number' || !Number.isFinite(v)) continue;
    const f = Math.min(5, Math.max(0.25, v));
    if (Math.abs(f - 1) < 0.001) continue;
    out[host] = Math.round(f * 100) / 100;
    n += 1;
  }
  return out;
}

export function sanitizeSettings(
  raw: unknown,
  options: SettingsSanitizeOptions = { allowUserCss: true },
  base: AppSettings = DEFAULT_SETTINGS,
): AppSettings {
  const patch = sanitizeSettingsPatch(raw, options, base);
  return {
    ...base,
    ...patch,
    shortcuts: { ...base.shortcuts, ...(patch.shortcuts ?? {}) },
  };
}

/** The sl-core part of the settings, with exactly the ts-rs field names. */
export function pickCoreSettings(s: AppSettings): CoreSettings {
  return {
    theme: s.theme,
    accent: s.accent,
    density: s.density,
    radius: s.radius,
    shadow: s.shadow,
    reduceMotion: s.reduceMotion,
    maxLiveTiles: s.maxLiveTiles,
    searchEngine: s.searchEngine,
    newCardPlacement: s.newCardPlacement,
    userCss: s.userCss,
  };
}

// ------------------------------------------------------------- cards/layout

export function sanitizeWallpaper(raw: unknown): WallpaperConfig | undefined {
  if (!isPlainObject(raw) || typeof raw.kind !== 'string' || !WALLPAPER_KINDS.has(raw.kind as WallpaperKind)) {
    return undefined;
  }
  const kind = raw.kind as WallpaperKind;
  const opacity = clampNum(raw.opacity, 0, 1);
  const withOpacity = (w: WallpaperConfig): WallpaperConfig => (opacity !== undefined ? { ...w, opacity } : w);
  switch (kind) {
    case 'mica':
    case 'acrylic':
      return withOpacity({ kind });
    case 'solid':
      return isSafeCssColor(raw.value) ? withOpacity({ kind, value: raw.value.trim() }) : { kind: 'mica' };
    case 'gradient':
      return isSafeGradient(raw.value) ? withOpacity({ kind, value: raw.value.trim() }) : { kind: 'mica' };
    case 'image':
      if (raw.value === undefined || raw.value === '') return withOpacity({ kind, value: '' });
      return isSafeWallpaperImage(raw.value) ? withOpacity({ kind, value: raw.value }) : { kind: 'mica' };
    case 'video': {
      if (!isValidStarVidId(raw.value)) return { kind: 'mica' };
      const autoRotate = typeof raw.autoRotate === 'boolean' ? raw.autoRotate : undefined;
      const rawRotate = clampNum(raw.rotateSeconds, 10, 600);
      const rotateSeconds = rawRotate !== undefined ? Math.round(rawRotate) : undefined;
      return withOpacity({
        kind,
        value: raw.value,
        ...(autoRotate !== undefined ? { autoRotate } : {}),
        ...(rotateSeconds !== undefined ? { rotateSeconds } : {}),
      });
    }
  }
}

export function sanitizeLayoutItems(raw: unknown, cols = 12, validIds?: ReadonlySet<string>): LayoutItem[] {
  if (!Array.isArray(raw)) return [];
  const seen = new Set<string>();
  const out: LayoutItem[] = [];
  for (const it of raw.slice(0, MAX_LAYOUT_ITEMS)) {
    if (!isPlainObject(it) || !isUuid(it.i) || seen.has(it.i)) continue;
    if (validIds && !validIds.has(it.i)) continue;
    const w = int(it.w, 1, 64);
    const h = int(it.h, 1, 200);
    const x = int(it.x, 0, 1000);
    const y = int(it.y, 0, 100_000);
    if (w === undefined || h === undefined || x === undefined || y === undefined) continue;
    const cw = Math.min(w, cols);
    seen.add(it.i);
    out.push({ i: it.i, x: Math.min(x, Math.max(0, cols - cw)), y, w: cw, h });
  }
  return out;
}

export type CardUrlPolicy = 'replace' | 'reject';

/** Validates one card. Web URLs failing the navigation policy are replaced by `about:blank` or rejected. */
export function sanitizeCard(raw: unknown, urlPolicy: CardUrlPolicy = 'replace'): Card | null {
  if (!isPlainObject(raw) || !isUuid(raw.id)) return null;
  const pill = str(raw.pill, 60);
  const cardTint = typeof raw.cardTint === 'string' && CARD_TINT_IDS.has(raw.cardTint) ? raw.cardTint : undefined;
  const common = {
    id: raw.id,
    ...(pill !== undefined && pill !== '' ? { pill } : {}),
    ...(cardTint ? { cardTint } : {}),
  };

  if (raw.kind === 'web') {
    const url = sanitizeNavigationUrl(raw.url);
    if (!url && urlPolicy === 'reject') return null;
    const title = str(raw.title, 512);
    const zoom = clampNum(raw.zoom, 0.25, 5);
    return {
      ...common,
      kind: 'web',
      url: url ?? ABOUT_BLANK,
      ...(title !== undefined ? { title } : {}),
      ...(typeof raw.muted === 'boolean' ? { muted: raw.muted } : {}),
      ...(zoom !== undefined ? { zoom } : {}),
      ...(typeof raw.suspended === 'boolean' ? { suspended: raw.suspended } : {}),
    };
  }
  if (raw.kind === 'widget') {
    if (typeof raw.widgetId !== 'string' || !WIDGET_ID_RE.test(raw.widgetId)) return null;
    let instanceSettings: Record<string, unknown> = {};
    if (raw.instanceSettings !== undefined && raw.instanceSettings !== null) {
      try {
        const clean = sanitizeJsonValue(raw.instanceSettings, { maxDepth: 12, maxNodes: 20_000 });
        if (isPlainObject(clean)) instanceSettings = clean;
        else return null;
      } catch {
        return null;
      }
    }
    const title = str(raw.title, 120);
    return {
      ...common,
      kind: 'widget',
      widgetId: raw.widgetId,
      instanceSettings,
      ...(title !== undefined ? { title } : {}),
    };
  }
  if (raw.kind === 'group') {
    return {
      ...common,
      kind: 'group',
      title: str(raw.title, 120)?.trim() || 'Grupo',
      childLayout: sanitizeLayoutItems(raw.childLayout, 6),
    };
  }
  return null;
}

/**
 * Enforces the group invariants on a card map (in place): children exist,
 * are not groups (no nesting ⇒ no cycles), are not the group itself and
 * belong to at most one group. Returns false if any rule was violated.
 */
export function enforceGroupInvariants(cards: Record<CardId, Card>, strict = false): boolean {
  const owner = new Map<CardId, CardId>();
  let ok = true;
  for (const card of Object.values(cards)) {
    if (card.kind !== 'group') continue;
    const kept: LayoutItem[] = [];
    for (const child of card.childLayout) {
      const target = cards[child.i];
      const valid =
        child.i !== card.id && target !== undefined && target.kind !== 'group' && !owner.has(child.i);
      if (!valid) {
        ok = false;
        if (strict) return false;
        continue;
      }
      owner.set(child.i, card.id);
      kept.push(child);
    }
    card.childLayout = kept;
  }
  return ok;
}

// ---------------------------------------------------------- persisted state

function sanitizeProfiles(raw: unknown): Profile[] {
  const out: Profile[] = [];
  const seen = new Set<string>();
  if (Array.isArray(raw)) {
    for (const p of raw.slice(0, 32)) {
      if (!isPlainObject(p) || !isProfileId(p.id) || seen.has(p.id)) continue;
      seen.add(p.id);
      out.push({
        id: p.id,
        name: str(p.name, 60) || 'Perfil',
        private: p.private === true,
      });
    }
  }
  if (!seen.has(DEFAULT_PROFILE_ID)) {
    out.unshift({ id: DEFAULT_PROFILE_ID, name: 'Personal', private: false });
  }
  return out;
}

function sanitizeHistory(raw: unknown): HistoryEntry[] {
  if (!Array.isArray(raw)) return [];
  const out: HistoryEntry[] = [];
  for (const h of raw.slice(0, MAX_HISTORY)) {
    if (!isPlainObject(h) || !isEntityId(h.id)) continue;
    const url = sanitizeNavigationUrl(h.url);
    const visitedAt = finiteTime(h.visitedAt);
    if (!url || url === ABOUT_BLANK || visitedAt === undefined) continue;
    const favicon = safeImageSrc(h.favicon);
    out.push({
      id: h.id,
      url,
      title: str(h.title, 512) || url,
      visitedAt,
      ...(favicon ? { favicon } : {}),
      ...(isProfileId(h.profileId) && h.profileId !== DEFAULT_PROFILE_ID ? { profileId: h.profileId } : {}),
    });
  }
  return out;
}

function sanitizeBookmarks(raw: unknown): BookmarkEntry[] {
  if (!Array.isArray(raw)) return [];
  const out: BookmarkEntry[] = [];
  for (const b of raw.slice(0, MAX_BOOKMARKS)) {
    if (!isPlainObject(b) || !isEntityId(b.id)) continue;
    const url = sanitizeNavigationUrl(b.url);
    if (!url || url === ABOUT_BLANK) continue;
    const folder = str(b.folder, 80);
    const favicon = safeImageSrc(b.favicon);
    out.push({
      id: b.id,
      url,
      title: str(b.title, 512) || url,
      createdAt: finiteTime(b.createdAt) ?? 0,
      ...(folder ? { folder } : {}),
      ...(favicon ? { favicon } : {}),
    });
  }
  return out;
}

export function normalizeDownloadState(raw: unknown): DownloadEntry['state'] | null {
  switch (raw) {
    case 'inProgress':
    case 'in_progress':
      return 'inProgress';
    case 'completed':
      return 'completed';
    case 'interrupted':
    case 'cancelled':
      return 'interrupted';
    default:
      return null;
  }
}

function sanitizeDownloads(raw: unknown): DownloadEntry[] {
  if (!Array.isArray(raw)) return [];
  const out: DownloadEntry[] = [];
  for (const d of raw.slice(0, MAX_DOWNLOADS)) {
    if (!isPlainObject(d) || !isEntityId(d.id)) continue;
    const state = normalizeDownloadState(d.state);
    const received = finiteTime(d.received);
    if (!state || received === undefined) continue;
    const total = d.total === null || d.total === undefined ? null : (finiteTime(d.total) ?? null);
    out.push({
      id: d.id,
      url: str(d.url, 8192) ?? '',
      file: str(d.file, 1024) ?? 'descarga',
      received,
      total,
      state,
      startedAt: finiteTime(d.startedAt) ?? 0,
      ...(isProfileId(d.profileId) && d.profileId !== DEFAULT_PROFILE_ID ? { profileId: d.profileId } : {}),
    });
  }
  return out;
}

function sanitizePermissions(raw: unknown): PermissionRecord[] {
  if (!Array.isArray(raw)) return [];
  const out: PermissionRecord[] = [];
  for (const p of raw.slice(0, MAX_PERMISSIONS)) {
    if (!isPlainObject(p) || typeof p.allow !== 'boolean') continue;
    const origin = str(p.origin, 2048);
    const kind = str(p.kind, 64);
    if (!origin || !kind) continue;
    out.push({ origin, kind, allow: p.allow, updatedAt: finiteTime(p.updatedAt) ?? 0 });
  }
  return out;
}

function sanitizeSpace(raw: unknown, profiles: ReadonlySet<string>, cardIds: ReadonlySet<string>, idx: number): Space | null {
  if (!isPlainObject(raw) || !isUuid(raw.id)) return null;
  const layouts: Space['layouts'] = {};
  if (isPlainObject(raw.layouts)) {
    for (const bp of BREAKPOINTS) {
      if (hasOwn(raw.layouts, bp)) {
        layouts[bp] = sanitizeLayoutItems(raw.layouts[bp], BP_COLS[bp], cardIds);
      }
    }
  }
  const pinned = Array.isArray(raw.pinnedCardIds)
    ? Array.from(new Set(raw.pinnedCardIds.filter((id): id is string => isUuid(id) && cardIds.has(id))))
    : undefined;
  const wallpaper = sanitizeWallpaper(raw.wallpaper);
  return {
    id: raw.id,
    profileId: isProfileId(raw.profileId) && profiles.has(raw.profileId) ? raw.profileId : DEFAULT_PROFILE_ID,
    name: str(raw.name, 80)?.trim() || `Espacio ${idx + 1}`,
    accent: safeAccent(raw.accent),
    order: typeof raw.order === 'number' && Number.isFinite(raw.order) ? raw.order : idx,
    layouts,
    ...(wallpaper ? { wallpaper } : {}),
    ...(pinned ? { pinnedCardIds: pinned } : {}),
  };
}

/**
 * Validates a persisted `ui.state` blob (from `store.loadState`, the mock's
 * localStorage, or a `state:sync`). Returns `null` when unusable. Invalid
 * entries are dropped; web URLs failing the policy become `about:blank`.
 */
const RETIRED_WIDGET_IDS = new Set([
  'metric-ingresos',
  'ring-conversion',
  'bars-visitas',
  'heatmap-actividad',
  'starlight.builtin.rss',
]);

export function sanitizePersistedState(raw: unknown): PersistedState | null {
  let clean: unknown;
  try {
    clean = sanitizeJsonValue(raw, { maxDepth: 40, maxNodes: 1_000_000 });
  } catch {
    return null;
  }
  if (!isPlainObject(clean) || !Array.isArray(clean.spaces) || clean.spaces.length === 0) return null;
  if (!isPlainObject(clean.cards)) return null;

  const profiles = sanitizeProfiles(clean.profiles);
  const profileIds = new Set(profiles.map((p) => p.id));

  const cards = createDict<Card>();
  let count = 0;
  for (const [key, value] of Object.entries(clean.cards)) {
    if (count >= MAX_CARDS) break;
    const card = sanitizeCard(value, 'replace');
    if (!card || card.id !== key) continue;
    if (card.kind === 'widget' && RETIRED_WIDGET_IDS.has(card.widgetId)) continue;
    cards[card.id] = card;
    count += 1;
  }
  enforceGroupInvariants(cards);
  const cardIds = new Set(Object.keys(cards));

  const spaces: Space[] = [];
  const spaceIds = new Set<string>();
  clean.spaces.slice(0, MAX_SPACES).forEach((sp, idx) => {
    const space = sanitizeSpace(sp, profileIds, cardIds, idx);
    if (space && !spaceIds.has(space.id)) {
      spaceIds.add(space.id);
      spaces.push(space);
    }
  });
  if (spaces.length === 0) return null;

  const activeSpaceId =
    typeof clean.activeSpaceId === 'string' && spaceIds.has(clean.activeSpaceId)
      ? clean.activeSpaceId
      : spaces[0]!.id;

  return {
    version: 1,
    profiles,
    spaces,
    activeSpaceId,
    cards,
    settings: sanitizeSettings(clean.settings, { allowUserCss: true }),
    history: sanitizeHistory(clean.history),
    bookmarks: sanitizeBookmarks(clean.bookmarks),
    downloads: sanitizeDownloads(clean.downloads),
    permissions: sanitizePermissions(clean.permissions),
  };
}

// ------------------------------------------------------------ import bundle

export type ImportErrorCode = 'invalidImport' | 'schemaTooNew' | 'tooLarge';

export class ImportError extends Error {
  readonly code: ImportErrorCode;

  constructor(code: ImportErrorCode, message: string) {
    super(message);
    this.name = 'ImportError';
    this.code = code;
  }
}

export interface ValidatedImport {
  /** Spaces with fresh UUIDs, all in the default (non-private) profile. */
  spaces: Space[];
  /** Cards with fresh UUIDs, keyed by id (prototype-less map). */
  cards: Record<CardId, Card>;
  /** Safe appearance settings (never `userCss`). */
  settingsPatch: Partial<AppSettings>;
  /** User CSS carried by the bundle; applied only after explicit confirmation. */
  userCss: string | null;
  /** Web cards dropped because their URL failed the navigation policy. */
  droppedCards: number;
}

function fail(message: string): never {
  throw new ImportError('invalidImport', message);
}

/** Size cap + JSON parse + strict validation of a bundle file's text. */
export function parseImportBundleText(text: string): ValidatedImport {
  if (typeof text !== 'string') fail('Contenido no válido');
  if (text.length > MAX_IMPORT_BYTES) {
    throw new ImportError('tooLarge', 'El archivo supera el tamaño máximo de 5 MB');
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    fail('El archivo no es JSON válido');
  }
  return validateImportBundle(parsed);
}

/**
 * Strict validation of an `ExportBundle` (sl-core shape, also accepting the
 * legacy UI export with string `exportedAt`/legacy settings names). Throws
 * `ImportError` on any structural problem, `__proto__`/`constructor` keys,
 * cycles, unknown references or oversize input. All ids are remapped to new
 * UUIDs so an import can never overwrite or alias existing cards/spaces.
 */
export function validateImportBundle(raw: unknown): ValidatedImport {
  let clean: unknown;
  try {
    clean = sanitizeJsonValue(raw, { maxDepth: 40, maxNodes: 500_000, rejectForbiddenKeys: true });
  } catch (err) {
    fail(err instanceof UnsafeJsonError ? `Contenido inseguro: ${err.message}` : 'Contenido no válido');
  }
  if (!isPlainObject(clean)) fail('El paquete debe ser un objeto JSON');

  const version = clean.version;
  if (typeof version !== 'number' || !Number.isInteger(version) || version < 1) {
    fail('Falta una versión de esquema válida');
  }
  if (version > 1) {
    throw new ImportError('schemaTooNew', `La versión ${version} es más nueva que la soportada (1)`);
  }
  if (!(clean.exportedAt === undefined || typeof clean.exportedAt === 'number' || typeof clean.exportedAt === 'string')) {
    fail('exportedAt no válido');
  }
  if (!Array.isArray(clean.spaces) || clean.spaces.length === 0 || clean.spaces.length > MAX_SPACES) {
    fail(`Debe contener entre 1 y ${MAX_SPACES} espacios`);
  }
  if (!Array.isArray(clean.cards) || clean.cards.length > MAX_CARDS) fail('Lista de tarjetas no válida');
  if (!Array.isArray(clean.layouts) || clean.layouts.length > MAX_SPACES * BREAKPOINTS.length) {
    fail('Lista de distribuciones no válida');
  }
  if (clean.widgetSettings !== undefined && !isPlainObject(clean.widgetSettings)) {
    fail('widgetSettings debe ser un objeto');
  }

  // Spaces
  const spaceMap = new Map<string, string>(); // old id -> new id
  const spaces: Space[] = [];
  clean.spaces.forEach((sp, idx) => {
    if (!isPlainObject(sp) || !isUuid(sp.id) || typeof sp.name !== 'string' || typeof sp.accent !== 'string') {
      fail('Entrada de espacio no válida');
    }
    if (spaceMap.has(sp.id)) fail('Espacio duplicado');
    if (sp.order !== undefined && (typeof sp.order !== 'number' || !Number.isFinite(sp.order))) {
      fail('Orden de espacio no válido');
    }
    const newId = generateUuidV4();
    spaceMap.set(sp.id, newId);
    const wallpaper = sanitizeWallpaper(sp.wallpaper);
    spaces.push({
      id: newId,
      profileId: DEFAULT_PROFILE_ID,
      name: sp.name.trim().slice(0, 80) || `Espacio ${idx + 1}`,
      accent: safeAccent(sp.accent),
      order: typeof sp.order === 'number' ? sp.order : idx,
      layouts: {},
      ...(wallpaper ? { wallpaper } : {}),
    });
  });

  // Cards
  const cardSpace = new Map<string, string>(); // old card id -> old space id
  const oldCards = createDict<Card>();
  let droppedCards = 0;
  for (const entry of clean.cards) {
    if (!isPlainObject(entry) || !isUuid(entry.spaceId) || !spaceMap.has(entry.spaceId)) {
      fail('Tarjeta con espacio desconocido');
    }
    const rawCard = entry.card;
    if (!isPlainObject(rawCard) || !isUuid(rawCard.id)) fail('Tarjeta no válida');
    if (cardSpace.has(rawCard.id)) fail('Tarjeta duplicada');
    cardSpace.set(rawCard.id, entry.spaceId);
    const card = sanitizeCard(rawCard, 'reject');
    if (!card) {
      if (rawCard.kind === 'web') {
        droppedCards += 1;
        continue;
      }
      fail('Tarjeta no válida');
    }
    oldCards[card.id] = card;
  }

  // Groups: children must exist in the same space, not be groups (no
  // nesting ⇒ no cycles), not be the group itself, and have a single owner.
  const childOwner = new Map<string, string>();
  for (const card of Object.values(oldCards)) {
    if (card.kind !== 'group') continue;
    const groupSpace = cardSpace.get(card.id);
    const kept: LayoutItem[] = [];
    for (const child of card.childLayout) {
      if (child.i === card.id) fail('Grupo que se contiene a sí mismo (ciclo)');
      const target = oldCards[child.i];
      if (!target) {
        if (cardSpace.has(child.i)) continue; // dropped web card
        fail('Grupo con hijo inexistente');
      }
      if (target.kind === 'group') fail('Grupos anidados o cíclicos no permitidos');
      if (cardSpace.get(child.i) !== groupSpace) fail('Hijo de grupo en otro espacio');
      if (childOwner.has(child.i)) fail('Tarjeta en más de un grupo');
      childOwner.set(child.i, card.id);
      kept.push(child);
    }
    card.childLayout = kept;
  }

  // Remap card ids
  const cardMap = new Map<string, string>();
  for (const id of Object.keys(oldCards)) cardMap.set(id, generateUuidV4());
  const cards = createDict<Card>();
  for (const card of Object.values(oldCards)) {
    const newId = cardMap.get(card.id)!;
    if (card.kind === 'group') {
      cards[newId] = {
        ...card,
        id: newId,
        childLayout: card.childLayout.map((c) => ({ ...c, i: cardMap.get(c.i)! })),
      };
    } else {
      cards[newId] = { ...card, id: newId };
    }
  }

  // Layouts
  const spaceById = new Map(spaces.map((s) => [s.id, s]));
  const seenLayouts = new Set<string>();
  for (const l of clean.layouts) {
    if (!isPlainObject(l) || !isUuid(l.spaceId) || !spaceMap.has(l.spaceId)) fail('Distribución con espacio desconocido');
    if (typeof l.breakpoint !== 'string' || !BREAKPOINT_SET.has(l.breakpoint)) fail('Punto de corte no válido');
    if (!Array.isArray(l.items) || l.items.length > MAX_LAYOUT_ITEMS) fail('Elementos de distribución no válidos');
    const key = `${l.spaceId}|${l.breakpoint}`;
    if (seenLayouts.has(key)) fail('Distribución duplicada');
    seenLayouts.add(key);
    const bp = l.breakpoint as Breakpoint;
    const oldSpaceId = l.spaceId;
    const allowed = new Set(
      [...cardSpace.entries()]
        .filter(([cid, sid]) => sid === oldSpaceId && oldCards[cid] !== undefined && !childOwner.has(cid))
        .map(([cid]) => cid),
    );
    const items = sanitizeLayoutItems(l.items, BP_COLS[bp], allowed);
    const space = spaceById.get(spaceMap.get(oldSpaceId)!)!;
    space.layouts[bp] = items.map((it) => ({ ...it, i: cardMap.get(it.i)! }));
  }

  // Pinned ids (legacy UI exports)
  clean.spaces.forEach((sp) => {
    if (!isPlainObject(sp) || !Array.isArray(sp.pinnedCardIds)) return;
    const space = spaceById.get(spaceMap.get(sp.id as string)!);
    if (!space) return;
    space.pinnedCardIds = sp.pinnedCardIds
      .filter((id): id is string => typeof id === 'string' && cardMap.has(id))
      .map((id) => cardMap.get(id)!);
  });

  let settingsPatch: Partial<AppSettings> = {};
  let userCss: string | null = null;
  if (clean.settings !== undefined && clean.settings !== null) {
    if (!isPlainObject(clean.settings)) fail('Ajustes no válidos');
    settingsPatch = sanitizeSettingsPatch(clean.settings, { allowUserCss: false });
    delete settingsPatch.tourCompleted;
    if (typeof clean.settings.userCss === 'string' && clean.settings.userCss.trim() !== '') {
      if (clean.settings.userCss.length > MAX_USER_CSS_LENGTH) fail('CSS de usuario demasiado grande');
      userCss = clean.settings.userCss;
    }
  }

  return { spaces, cards, settingsPatch, userCss, droppedCards };
}
