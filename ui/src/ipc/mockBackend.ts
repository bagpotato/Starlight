import { isValidEventPayload } from '../security/eventGuards';
import { isPlainObject } from '../security/objects';
import { ABOUT_BLANK, sanitizeNavigationUrl } from '../security/url';
import { sanitizePersistedState } from '../security/validate';
import { createSeedState } from '../store/seedData';
import type {
  ActivityHeatmap,
  CallMessage,
  EventMessage,
  FrameMessage,
  HitRegionsMessage,
  IncomingMessage,
  IpcEventMap,
  IpcEventName,
  IpcMethodMap,
  IpcMethodName,
  Layer,
  OutgoingMessage,
  ReadyMessage,
  ResultMessage,
  StoreErrorCode,
  TileCreateParams,
  TileFindParams,

  TileIdParams,
  TileNavigateParams,
  TileSetMutedParams,
  TileSetZoomParams,
} from '../types/contracts';
import type { WindowCaptionButtonsParams } from '../types/generated';
import type { PersistedState } from '../types/model';

export const MOCK_STORAGE_KEY = 'starlight.mock.state.v1';
export const MOCK_BROADCAST_CHANNEL = 'starlight-ipc';

export interface IpcTransport {
  postMessage(message: OutgoingMessage): void;
  subscribe(listener: (message: IncomingMessage) => void): () => void;
  dispose?(): void;
}

export interface MockBackendOptions {
  loadDelayMs?: number;
  storageKey?: string;
  enableBroadcastChannel?: boolean;
}

class MockStoreError extends Error {
  readonly code: StoreErrorCode;

  constructor(code: StoreErrorCode, message: string) {
    super(message);
    this.name = 'MockStoreError';
    this.code = code;
  }
}

interface MockTileState {
  id: string;
  history: string[];
  index: number;
  muted: boolean;
  audioPlaying: boolean;
  zoom: number;
  suspended: boolean;
  loadTimer: ReturnType<typeof setTimeout> | null;
}

type IncomingListener = (message: IncomingMessage) => void;

/** Sample browser profiles for `import.detectBrowsers` outside Starlight. */
const MOCK_BROWSER_PROFILES: ReadonlyArray<IpcMethodMap['import.detectBrowsers']['result'][number]> = [
  {
    browser: 'chrome',
    id: 'chrome:Default',
    displayName: 'Persona 1',
    path: 'C:\\Users\\demo\\AppData\\Local\\Google\\Chrome\\User Data\\Default',
    hasBookmarks: true,
    hasHistory: true,
  },
  {
    browser: 'edge',
    id: 'edge:Default',
    displayName: 'Perfil 1',
    path: 'C:\\Users\\demo\\AppData\\Local\\Microsoft\\Edge\\User Data\\Default',
    hasBookmarks: true,
    hasHistory: true,
  },
  {
    browser: 'firefox',
    id: 'firefox:Profiles/abcd1234.default-release',
    displayName: 'default-release',
    path: 'C:\\Users\\demo\\AppData\\Roaming\\Mozilla\\Firefox\\Profiles\\abcd1234.default-release',
    hasBookmarks: true,
    hasHistory: false,
  },
];

const KNOWN_TITLES: Record<string, string> = {
  'mail.google.com': 'Gmail',
  'github.com': 'GitHub',
  'developer.mozilla.org': 'MDN Web Docs',
  'www.wikipedia.org': 'Wikipedia',
  'wikipedia.org': 'Wikipedia',
  'www.youtube.com': 'YouTube',
  'youtube.com': 'YouTube',
  'music.youtube.com': 'YouTube Music',
  'open.spotify.com': 'Spotify',
  'news.ycombinator.com': 'Hacker News',
  'www.google.com': 'Google',
  'google.com': 'Google',
  'example.com': 'Example Domain',
};

function normalizeMockUrl(raw: string): string {
  // Same policy as the real host should enforce: http(s)/about:blank only.
  return sanitizeNavigationUrl(raw) ?? ABOUT_BLANK;
}

function escapeXml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}

function parseHostname(url: string): string {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return 'starlight.app';
  }
}

function deriveTitle(url: string): string {
  const host = parseHostname(url);
  const known = KNOWN_TITLES[host];
  if (known) return known;
  const clean = host.replace(/^www\./, '');
  const primary = clean.split('.')[0] ?? clean;
  if (!primary) return url;
  return primary.charAt(0).toUpperCase() + primary.slice(1);
}

function deriveFavicon(url: string): string {
  const title = deriveTitle(url);
  const letter = (title.charAt(0) || 'S').toUpperCase();
  const palette = ['#2F66F5', '#4F46E5', '#0E9F6E', '#D97706', '#DC2626', '#7C3AED'];
  let hash = 0;
  for (let i = 0; i < url.length; i++) {
    hash = (hash * 31 + url.charCodeAt(i)) | 0;
  }
  const bg = palette[Math.abs(hash) % palette.length] ?? '#2F66F5';
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><rect width="32" height="32" rx="8" fill="${bg}"/><text x="16" y="21" text-anchor="middle" font-family="system-ui,sans-serif" font-size="16" font-weight="600" fill="#ffffff">${escapeXml(letter)}</text></svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function deriveSecurity(url: string): 'secure' | 'insecure' | 'error' {
  const lower = url.toLowerCase();
  if (lower.startsWith('https://') || lower.startsWith('starlight://')) {
    return 'secure';
  }
  if (lower.startsWith('http://')) {
    return 'insecure';
  }
  return 'insecure';
}

function hasAudioHint(url: string): boolean {
  return /music|youtube|spotify/i.test(url);
}

function createSnapshotDataUrl(title: string, url: string): string {
  const safeTitle = escapeXml(title.slice(0, 80));
  const safeUrl = escapeXml(url.slice(0, 64));
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400" viewBox="0 0 640 400">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#f5f7fb"/>
      <stop offset="100%" stop-color="#e8eef9"/>
    </linearGradient>
  </defs>
  <rect width="640" height="400" fill="url(#bg)"/>
  <rect x="32" y="32" width="576" height="40" rx="10" fill="#ffffff" stroke="#d9e2f2"/>
  <circle cx="54" cy="52" r="6" fill="#2F66F5"/>
  <text x="72" y="57" font-family="system-ui,sans-serif" font-size="14" font-weight="600" fill="#182235">${safeTitle}</text>
  <text x="32" y="106" font-family="system-ui,sans-serif" font-size="12" fill="#5e6b85">${safeUrl}</text>
  <rect x="32" y="128" width="360" height="16" rx="6" fill="#d7e1f4"/>
  <rect x="32" y="156" width="520" height="12" rx="6" fill="#e4eaf6"/>
  <rect x="32" y="180" width="460" height="12" rx="6" fill="#e4eaf6"/>
  <rect x="32" y="216" width="276" height="140" rx="12" fill="#ffffff" stroke="#d9e2f2"/>
  <rect x="332" y="216" width="276" height="140" rx="12" fill="#ffffff" stroke="#d9e2f2"/>
</svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

function buildActivityHeatmap(state: PersistedState, tzOffsetMinutes: number): ActivityHeatmap {
  if (typeof tzOffsetMinutes !== 'number' || !Number.isFinite(tzOffsetMinutes)) {
    throw new MockStoreError('invalidInput', 'tzOffsetMinutes must be a finite number');
  }

  // Realistic baseline 7x24 matrix (counts[0] = Monday .. counts[6] = Sunday)
  const counts: number[][] = Array.from({ length: 7 }, (_, day) =>
    Array.from({ length: 24 }, (_, hour) => {
      const isWeekend = day >= 5;
      if (hour < 7) return 0;
      if (hour >= 9 && hour <= 18) {
        const wave = ((day * 3 + hour * 5) % 5) + 1;
        return isWeekend ? Math.max(0, wave - 2) : wave + 2;
      }
      if (hour >= 19 && hour <= 22) {
        return ((day + hour) % 3) + (isWeekend ? 2 : 1);
      }
      return (day + hour) % 2;
    }),
  );

  // Add real history entries shifted to caller local timezone
  for (const entry of state.history ?? []) {
    if (typeof entry.visitedAt !== 'number' || !Number.isFinite(entry.visitedAt)) continue;
    const localDate = new Date(entry.visitedAt + tzOffsetMinutes * 60_000);
    // JS getUTCDay(): 0 = Sun, 1 = Mon .. 6 = Sat -> convert to 0 = Mon .. 6 = Sun
    const mondayIndex = (localDate.getUTCDay() + 6) % 7;
    const hour = localDate.getUTCHours();
    const row = counts[mondayIndex];
    if (row && hour >= 0 && hour < 24) {
      row[hour] = (row[hour] ?? 0) + 1;
    }
  }

  let max = 0;
  let total = 0;
  for (const row of counts) {
    for (const val of row) {
      if (val > max) max = val;
      total += val;
    }
  }

  return { counts, max, total };
}

export class MockBackend implements IpcTransport {
  private readonly listeners = new Set<IncomingListener>();
  private readonly tiles = new Map<string, MockTileState>();
  private readonly loadDelayMs: number;
  private readonly storageKey: string;
  private channel: BroadcastChannel | null = null;
  private lastFrame: FrameMessage | null = null;
  private lastHitRegions: HitRegionsMessage | null = null;
  private readonly readyLayers = new Set<Layer>();
  /** Recorded for tests / dev inspection. */
  readonly permissionResponses: Array<IpcMethodMap['tile.permissionResponse']['params']> = [];
  readonly focusModeCalls: Array<IpcMethodMap['shell.setFocusMode']['params']> = [];
  captionButtons: WindowCaptionButtonsParams | null = null;
  private widgetDeveloperMode = false;
  /** Test hooks. */
  reservedKeys: string[] = [];
  readonly deletedProfiles: string[] = [];
  readonly clearDataCalls: Array<IpcMethodMap['profiles.clearData']['params']> = [];
  private readonly profiles: Array<{ id: string; name: string; private: boolean }> = [];
  private readonly extensions = new Map<string, Array<{ id: string; name: string; enabled: boolean; path?: string }>>();
  private adblock = { enabled: true, allowlist: new Set<string>() };
  /** Browser import simulation (`import.*`). */
  readonly importRuns: Array<IpcMethodMap['import.run']['params']> = [];
  /** Delay between simulated `import.progress` steps (tests may lower it). */
  importStepMs = 120;
  private importJob: { cancelled: boolean } | null = null;

  private adblockState(): { enabled: boolean; allowlist: string[]; sessionTotal: number } {
    return { enabled: this.adblock.enabled, allowlist: [...this.adblock.allowlist].sort(), sessionTotal: 0 };
  }
  private disposed = false;

  constructor(options: MockBackendOptions = {}) {
    this.loadDelayMs = options.loadDelayMs ?? 60;
    this.storageKey = options.storageKey ?? MOCK_STORAGE_KEY;

    const enableChannel = options.enableBroadcastChannel ?? true;
    if (enableChannel && typeof BroadcastChannel !== 'undefined') {
      try {
        this.channel = new BroadcastChannel(MOCK_BROADCAST_CHANNEL);
        this.channel.onmessage = (event: MessageEvent<unknown>) => {
          if (this.disposed) return;
          // Other windows may only relay UI broadcasts, and only well-formed ones.
          const data: unknown = event.data;
          if (
            isPlainObject(data) &&
            data.kind === 'event' &&
            data.name === 'store.broadcast' &&
            isValidEventPayload('store.broadcast', data.payload)
          ) {
            this.deliver(data as unknown as IncomingMessage);
          }
        };
      } catch {
        this.channel = null;
      }
    }
  }

  subscribe(listener: IncomingListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  postMessage(message: OutgoingMessage): void {
    if (this.disposed) return;
    switch (message.kind) {
      case 'frame':
        this.lastFrame = message;
        break;
      case 'hitRegions':
        this.lastHitRegions = message;
        break;
      case 'ready':
        this.handleReady(message);
        break;
      case 'call':
        this.handleCall(message);
        break;
    }
  }

  emitEvent<E extends IpcEventName>(name: E, payload: IpcEventMap[E]): void {
    if (this.disposed) return;
    const msg: EventMessage<E, IpcEventMap[E]> = {
      kind: 'event',
      name,
      payload,
    };
    this.deliver(msg);
  }

  getLastFrame(): FrameMessage | null {
    return this.lastFrame;
  }

  getLastHitRegions(): HitRegionsMessage | null {
    return this.lastHitRegions;
  }

  getReadyLayers(): Layer[] {
    return Array.from(this.readyLayers);
  }

  dispose(): void {
    this.disposed = true;
    for (const tile of this.tiles.values()) {
      if (tile.loadTimer !== null) {
        clearTimeout(tile.loadTimer);
        tile.loadTimer = null;
      }
    }
    this.tiles.clear();
    this.listeners.clear();
    if (this.channel) {
      try {
        this.channel.close();
      } catch {
        // Ignore close errors in non-browser environments.
      }
      this.channel = null;
    }
  }

  private deliver(message: IncomingMessage): void {
    for (const listener of this.listeners) {
      listener(message);
    }
  }

  private postToChannel(message: EventMessage): void {
    if (!this.channel || this.disposed) return;
    try {
      this.channel.postMessage(message);
    } catch {
      // Ignore broadcast channel errors (e.g., closed channel).
    }
  }

  private handleReady(message: ReadyMessage): void {
    this.readyLayers.add(message.layer);
  }

  private handleCall(message: CallMessage): void {
    const method = message.method as IpcMethodName;
    const replyOk = (value: unknown) => {
      const res: ResultMessage = { kind: 'result', id: message.id, ok: true, value };
      queueMicrotask(() => {
        if (!this.disposed) this.deliver(res);
      });
    };
    const replyErr = (code: StoreErrorCode, errMessage: string) => {
      const res: ResultMessage = {
        kind: 'result',
        id: message.id,
        ok: false,
        error: { code, message: errMessage },
      };
      queueMicrotask(() => {
        if (!this.disposed) this.deliver(res);
      });
    };

    if (method === 'import.run') {
      this.simulateImport(message.id, message.params as IpcMethodMap['import.run']['params']);
      return;
    }

    try {
      const result = this.dispatchMethod(method, message.params);
      replyOk(result);
    } catch (err) {
      if (err instanceof MockStoreError) {
        replyErr(err.code, err.message);
      } else if (err instanceof SyntaxError) {
        replyErr('json', err.message);
      } else {
        const msg = err instanceof Error ? err.message : String(err);
        replyErr('invalidInput', msg);
      }
    }
  }

  private dispatchMethod(method: IpcMethodName, params: unknown): unknown {
    switch (method) {
      case 'tile.create': {
        const p = params as TileCreateParams;
        const url = normalizeMockUrl(p.url);
        const existing = this.tiles.get(p.id);
        if (existing?.loadTimer) {
          clearTimeout(existing.loadTimer);
        }
        const tile: MockTileState = {
          id: p.id,
          history: [url],
          index: 0,
          muted: false,
          audioPlaying: hasAudioHint(url),
          zoom: 1,
          suspended: false,
          loadTimer: null,
        };
        this.tiles.set(p.id, tile);
        this.simulateTileLoad(tile);
        return null;
      }

      case 'tile.navigate': {
        const p = params as TileNavigateParams;
        let tile = this.tiles.get(p.id);
        if (!tile) {
          const initialUrl =
            typeof p.nav === 'object' && 'url' in p.nav
              ? normalizeMockUrl(p.nav.url)
              : 'https://example.com/';
          tile = {
            id: p.id,
            history: [initialUrl],
            index: 0,
            muted: false,
            audioPlaying: hasAudioHint(initialUrl),
            zoom: 1,
            suspended: false,
            loadTimer: null,
          };
          this.tiles.set(p.id, tile);
          if (typeof p.nav === 'object' && 'url' in p.nav) {
            this.simulateTileLoad(tile);
            return null;
          }
        }

        if (p.nav === 'stop') {
          if (tile.loadTimer !== null) {
            clearTimeout(tile.loadTimer);
            tile.loadTimer = null;
          }
          this.emitEvent('tile.loadState', { id: tile.id, state: 'complete', progress: 1 });
          return null;
        }

        if (p.nav === 'reload') {
          this.simulateTileLoad(tile);
          return null;
        }

        if (p.nav === 'back') {
          if (tile.index > 0) {
            tile.index -= 1;
            const currentUrl = tile.history[tile.index] ?? 'https://example.com/';
            tile.audioPlaying = hasAudioHint(currentUrl);
            this.simulateTileLoad(tile);
          } else {
            this.emitNavState(tile);
          }
          return null;
        }

        if (p.nav === 'forward') {
          if (tile.index < tile.history.length - 1) {
            tile.index += 1;
            const currentUrl = tile.history[tile.index] ?? 'https://example.com/';
            tile.audioPlaying = hasAudioHint(currentUrl);
            this.simulateTileLoad(tile);
          } else {
            this.emitNavState(tile);
          }
          return null;
        }

        if (typeof p.nav === 'object' && 'url' in p.nav) {
          const nextUrl = normalizeMockUrl(p.nav.url);
          tile.history = tile.history.slice(0, tile.index + 1);
          tile.history.push(nextUrl);
          tile.index = tile.history.length - 1;
          tile.audioPlaying = hasAudioHint(nextUrl);
          this.simulateTileLoad(tile);
          return null;
        }

        return null;
      }

      case 'tile.destroy': {
        const p = params as TileIdParams;
        const tile = this.tiles.get(p.id);
        if (tile?.loadTimer !== null && tile?.loadTimer !== undefined) {
          clearTimeout(tile.loadTimer);
        }
        this.tiles.delete(p.id);
        return null;
      }

      case 'tile.focus': {
        const p = params as TileIdParams;
        this.emitEvent('tile.focusChanged', { id: p.id });
        return null;
      }

      case 'tile.setMuted': {
        const p = params as TileSetMutedParams;
        const tile = this.tiles.get(p.id);
        if (tile) {
          tile.muted = p.muted;
        }
        this.emitEvent('tile.audio', {
          id: p.id,
          playing: tile?.audioPlaying ?? false,
          muted: p.muted,
        });
        return null;
      }

      case 'tile.media': {
        const p = params as { id: string; play: boolean };
        const tile = this.tiles.get(p.id);
        if (tile) {
          tile.audioPlaying = p.play;
        }
        this.emitEvent('tile.audio', {
          id: p.id,
          playing: p.play,
          muted: tile?.muted ?? false,
        });
        return null;
      }

      case 'tile.setZoom': {
        const p = params as TileSetZoomParams;
        const tile = this.tiles.get(p.id);
        if (tile) {
          tile.zoom = p.factor;
        }
        return null;
      }

      case 'tile.find': {
        const _p = params as TileFindParams;
        void _p;
        return { matches: 2 } satisfies IpcMethodMap['tile.find']['result'];
      }

      case 'tile.print':
      case 'tile.devtools': {
        return null;
      }

      case 'tile.suspend': {
        const p = params as TileIdParams;
        const tile = this.tiles.get(p.id);
        if (tile) {
          tile.suspended = true;
        }
        return null;
      }

      case 'tile.resume': {
        const p = params as TileIdParams;
        const tile = this.tiles.get(p.id);
        if (tile) {
          tile.suspended = false;
        }
        return null;
      }

      case 'tile.snapshot': {
        const p = params as TileIdParams;
        const tile = this.tiles.get(p.id);
        const currentUrl = tile?.history[tile.index] ?? 'https://starlight.app/';
        const title = deriveTitle(currentUrl);
        return {
          url: createSnapshotDataUrl(title, currentUrl),
        } satisfies IpcMethodMap['tile.snapshot']['result'];
      }

      case 'shell.focusUi': {
        this.emitEvent('tile.focusChanged', { id: null });
        return null;
      }

      case 'window.minimize':
      case 'window.maximize':
      case 'window.close':
      case 'window.startDrag': {
        return null;
      }

      case 'store.loadState': {
        return this.loadStateFromStorage();
      }

      case 'store.saveState': {
        const p = params as IpcMethodMap['store.saveState']['params'];
        this.saveStateToStorage(p.state);
        return null;
      }

      case 'store.settings.set':
      case 'store.permissions.remove': {
        return null;
      }

      case 'store.getActivityHeatmap': {
        const p = params as IpcMethodMap['store.getActivityHeatmap']['params'];
        const state = this.loadStateFromStorage();
        return buildActivityHeatmap(state, p?.tzOffsetMinutes);
      }

      case 'tile.permissionResponse': {
        const p = params as IpcMethodMap['tile.permissionResponse']['params'];
        this.permissionResponses.push(p);
        return null;
      }

      case 'shell.setFocusMode': {
        this.focusModeCalls.push(params as IpcMethodMap['shell.setFocusMode']['params']);
        return null;
      }

      case 'window.setCaptionButtons': {
        this.captionButtons = params as WindowCaptionButtonsParams;
        return null;
      }

      case 'store.broadcast': {
        const p = params as IpcMethodMap['store.broadcast']['params'];
        const event: EventMessage<'store.broadcast', IpcEventMap['store.broadcast']> = {
          kind: 'event',
          name: 'store.broadcast',
          payload: { channel: p.channel, payload: p.payload },
        };
        this.postToChannel(event);
        return null;
      }

      // Outside WebView2 there is no widget runtime: packaged widgets show their
      // "unavailable" state; the gallery/settings show an empty package list.
      case 'widget.open':
        throw new MockStoreError('notFound', 'La plataforma de widgets requiere Starlight');
      case 'widget.message':
      case 'widget.update':
      case 'widget.close':
      case 'widget.permissionResponse':
        return null;
      case 'widgets.list':
        return { developerMode: this.widgetDeveloperMode, packages: [] };
      case 'widgets.install':
        throw new MockStoreError('notFound', 'Instalar widgets requiere Starlight');
      case 'widgets.setEnabled':
      case 'widgets.uninstall':
      case 'widgets.setGrant':
        throw new MockStoreError('notFound', 'No hay widgets instalados');
      case 'widgets.setDeveloperMode':
        this.widgetDeveloperMode = Boolean((params as { on?: unknown }).on);
        return null;
      case 'adblock.getState':
        return this.adblockState();
      case 'adblock.setEnabled':
        this.adblock.enabled = Boolean((params as { enabled?: unknown }).enabled);
        return this.adblockState();
      case 'adblock.allowSite':
      case 'adblock.disallowSite': {
        const site = String((params as { site?: unknown }).site ?? '')
          .trim()
          .toLowerCase()
          .replace(/^https?:\/\//, '')
          .replace(/\/.*$/, '')
          .replace(/^www\./, '');
        if (!site) throw new MockStoreError('invalidInput', 'sitio no válido');
        if (method === 'adblock.allowSite') this.adblock.allowlist.add(site);
        else this.adblock.allowlist.delete(site);
        return this.adblockState();
      }

      case 'shell.setReservedKeys':
        this.reservedKeys = [...((params as { combos?: string[] }).combos ?? [])];
        return null;
      case 'store.profiles.create': {
        const name = String((params as { name?: unknown }).name ?? '').trim();
        if (!name) throw new MockStoreError('invalidInput', 'profile name must not be empty');
        const profile = { id: mockUuid(), name, private: false };
        this.profiles.push(profile);
        return profile;
      }
      case 'store.profiles.rename':
        return null;
      // Browser extensions: the mock keeps an in-memory list per profile.
      case 'extensions.list': {
        const pid = (params as { profileId?: string }).profileId ?? 'default';
        return [...(this.extensions.get(pid) ?? [])];
      }
      case 'extensions.inspect': {
        const path = (params as { path?: string }).path;
        if (path === undefined) return null; // no native picker outside Starlight
        return {
          path,
          name: 'Extensión de prueba',
          version: '1.0',
          manifestVersion: 3,
          permissions: ['storage'],
          hostPermissions: ['<all_urls>'],
          files: 2,
          bytes: 512,
        };
      }
      case 'extensions.install': {
        const p = params as { path: string; profileId?: string };
        const pid = p.profileId ?? 'default';
        const info = { id: `ext${(this.extensions.get(pid)?.length ?? 0) + 1}`.padEnd(32, 'a'), name: 'Extensión de prueba', enabled: true, path: p.path };
        this.extensions.set(pid, [...(this.extensions.get(pid) ?? []), info]);
        return info;
      }
      case 'extensions.setEnabled': {
        const p = params as { id: string; enabled: boolean; profileId?: string };
        const list = this.extensions.get(p.profileId ?? 'default') ?? [];
        const e = list.find((x) => x.id === p.id);
        if (!e) throw new MockStoreError('notFound', 'esa extensión no está cargada en el perfil');
        e.enabled = p.enabled;
        return null;
      }
      case 'extensions.remove': {
        const p = params as { id: string; profileId?: string };
        const pid = p.profileId ?? 'default';
        this.extensions.set(pid, (this.extensions.get(pid) ?? []).filter((x) => x.id !== p.id));
        return null;
      }
      case 'profiles.delete': {
        const id = (params as { id?: string }).id;
        if (id === 'default') throw new MockStoreError('invalidInput', 'el perfil predeterminado no se puede borrar');
        this.deletedProfiles.push(String(id));
        this.extensions.delete(String(id));
        return null;
      }
      case 'profiles.clearData':
        this.clearDataCalls.push(params as IpcMethodMap['profiles.clearData']['params']);
        return null;
      case 'widgets.card':
        throw new MockStoreError('notFound', 'no hay un widget declarativo instalado con ese id');
      // Browser import: fixed sample profiles; `import.run` is simulated in `simulateImport`.
      case 'import.detectBrowsers':
        return MOCK_BROWSER_PROFILES.map((p) => ({ ...p }));
      case 'import.cancel': {
        if (!this.importJob) return false;
        this.importJob.cancelled = true;
        return true;
      }
      case 'import.run':
        throw new MockStoreError('invalidInput', 'import.run se simula de forma asíncrona');

      default: {
        const exhaustive: never = method;
        throw new MockStoreError('notFound', `Unknown IPC method: ${String(exhaustive)}`);
      }
    }
  }

  /**
   * `import.run` in the browser: same checks as the host (one at a time, never into a private
   * profile, the source must be a detected profile), a few `import.progress` events, then the
   * report. `import.cancel` makes it fail with `cancelled`.
   */
  private simulateImport(id: number, p: IpcMethodMap['import.run']['params']): void {
    const reply = (msg: ResultMessage) => {
      queueMicrotask(() => {
        if (!this.disposed) this.deliver(msg);
      });
    };
    const fail = (code: string, message: string) => reply({ kind: 'result', id, ok: false, error: { code, message } });
    this.importRuns.push(p);
    const target = p.targetProfileId ?? 'default';
    if (this.importJob) return fail('busy', 'ya hay una importación en curso');
    if (this.profiles.some((x) => x.id === target && x.private) || target.startsWith('p-')) {
      return fail('privateProfile', 'no se puede importar en un perfil privado');
    }
    const source = MOCK_BROWSER_PROFILES.find((x) => x.browser === p.browser && x.id === p.profileId);
    if (!source) return fail('notFound', 'no se encontró ese perfil del navegador');
    const bookmarks = p.scope?.bookmarks ?? true;
    const history = p.scope?.history ?? true;
    if (!bookmarks && !history) return fail('invalidInput', 'elige marcadores, historial o ambos');

    const total = Math.min(source.hasHistory ? 1_240 : 0, p.maxHistoryRows ?? 100_000);
    const steps: Array<IpcEventMap['import.progress']> = [];
    if (bookmarks) steps.push({ stage: 'bookmarks', done: 0, total: null });
    if (history && total > 0) {
      steps.push({ stage: 'history', done: 0, total }, { stage: 'history', done: Math.min(500, total), total }, { stage: 'history', done: total, total });
    }
    const bookmarksImported = bookmarks && source.hasBookmarks ? 42 : 0;
    const historyImported = history ? total : 0;
    steps.push({ stage: 'done', done: bookmarksImported + historyImported, total: null });

    const job = { cancelled: false };
    this.importJob = job;
    let i = 0;
    const next = () => {
      if (this.disposed) return;
      if (job.cancelled) {
        this.importJob = null;
        return fail('cancelled', 'importación cancelada');
      }
      const step = steps[i++];
      if (step) {
        this.emitEvent('import.progress', step);
        setTimeout(next, this.importStepMs);
        return;
      }
      this.importJob = null;
      reply({
        kind: 'result',
        id,
        ok: true,
        value: {
          browser: source.browser,
          profileName: source.displayName,
          bookmarksImported,
          foldersImported: bookmarksImported > 0 ? 4 : 0,
          bookmarksSkipped: bookmarks ? 1 : 0,
          historyImported,
          historySkipped: history ? 3 : 0,
          errors: [],
        } satisfies IpcMethodMap['import.run']['result'],
      });
    };
    setTimeout(next, this.importStepMs);
  }

  private emitNavState(tile: MockTileState): void {
    this.emitEvent('tile.navState', {
      id: tile.id,
      canBack: tile.index > 0,
      canForward: tile.index < tile.history.length - 1,
    });
  }

  private simulateTileLoad(tile: MockTileState): void {
    if (tile.loadTimer !== null) {
      clearTimeout(tile.loadTimer);
      tile.loadTimer = null;
    }

    const currentUrl = tile.history[tile.index] ?? 'https://example.com/';
    this.emitEvent('tile.loadState', { id: tile.id, state: 'loading', progress: 0.35 });

    tile.loadTimer = setTimeout(() => {
      tile.loadTimer = null;
      if (this.disposed || !this.tiles.has(tile.id)) return;

      const title = deriveTitle(currentUrl);
      const favicon = deriveFavicon(currentUrl);
      const security = deriveSecurity(currentUrl);

      this.emitEvent('tile.url', { id: tile.id, url: currentUrl });
      this.emitEvent('tile.title', { id: tile.id, title });
      this.emitEvent('tile.favicon', { id: tile.id, url: favicon });
      this.emitEvent('tile.security', { id: tile.id, state: security });
      this.emitNavState(tile);
      this.emitEvent('tile.loadState', { id: tile.id, state: 'complete', progress: 1 });

      if (hasAudioHint(currentUrl)) {
        tile.audioPlaying = true;
        this.emitEvent('tile.audio', {
          id: tile.id,
          playing: true,
          muted: tile.muted,
        });
      }
    }, this.loadDelayMs);
  }

  private loadStateFromStorage(): PersistedState {
    if (typeof localStorage !== 'undefined') {
      try {
        const raw = localStorage.getItem(this.storageKey);
        if (raw) {
          const parsed = sanitizePersistedState(JSON.parse(raw));
          if (parsed) {
            return parsed;
          }
        }
      } catch {
        // Ignore storage read / JSON parse errors and fall back to seed state.
      }
    }
    return createSeedState();
  }

  private saveStateToStorage(state: unknown): void {
    if (typeof localStorage === 'undefined') return;
    try {
      localStorage.setItem(this.storageKey, JSON.stringify(state));
    } catch {
      // Ignore quota / private mode storage errors safely.
    }
  }
}

function mockUuid(): string {
  const hex = (n: number) => Array.from({ length: n }, () => Math.floor(Math.random() * 16).toString(16)).join('');
  return `${hex(8)}-${hex(4)}-4${hex(3)}-8${hex(3)}-${hex(12)}`;
}
