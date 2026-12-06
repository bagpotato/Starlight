import {
  INIT_MESSAGE,
  PROTOCOL_VERSION,
  SDK_VERSION,
  type AudioAction,
  type ErrorCode,
  type FetchMethod,
  type FetchResult,
  type HostMessage,
  type JsonObject,
  type PermissionState,
  type ReadyInfo,
  type ThemeTokens,
  type ToastKind,
  type WidgetMethod,
  type WidgetRpcMethods,
  type WidgetSize,
} from './protocol.js';

/** Error thrown by every SDK call. `code` is stable (see `ErrorCode`). */
export class SlError extends Error {
  readonly code: ErrorCode | 'handshakeFailed' | 'closed';
  readonly permission?: string;
  constructor(code: SlError['code'], message: string, permission?: string) {
    super(message);
    this.name = 'SlError';
    this.code = code;
    if (permission !== undefined) this.permission = permission;
  }
}

/** Minimal window surface the handshake needs (lets tests inject a fake). */
export interface WindowLike {
  readonly parent: unknown;
  addEventListener(type: 'message', listener: (ev: MessageEvent) => void): void;
  removeEventListener(type: 'message', listener: (ev: MessageEvent) => void): void;
}

/** Minimal port surface (a DOM `MessagePort`). */
export interface PortLike {
  postMessage(message: unknown): void;
  addEventListener(type: 'message', listener: (ev: MessageEvent) => void): void;
  start?(): void;
  close?(): void;
}

export interface ConnectOptions {
  /** Max wait for the host's init + ready (ms). Default 10 000. */
  handshakeTimeoutMs?: number;
  /** Default per-call timeout (ms). Default 15 000; `net.fetch` 25 000; `permissions.request` 120 000. */
  callTimeoutMs?: number;
  /** For tests / non-browser environments. Default: `globalThis` window. */
  win?: WindowLike;
}

export interface FetchInit {
  method?: FetchMethod;
  headers?: Record<string, string> | Array<[string, string]>;
  body?: string;
  timeoutMs?: number;
}

/** Response of `sl.net.fetch` (body already buffered by the host). */
export class SlResponse {
  readonly status: number;
  readonly ok: boolean;
  readonly url: string;
  readonly redirected: boolean;
  readonly headers: ReadonlyMap<string, string>;
  readonly #body: string;
  readonly #encoding: 'text' | 'base64';
  constructor(r: FetchResult) {
    this.status = r.status;
    this.ok = r.status >= 200 && r.status < 300;
    this.url = r.url;
    this.redirected = r.redirected;
    this.headers = new Map(r.headers.map(([k, v]) => [k.toLowerCase(), v]));
    this.#body = r.body;
    this.#encoding = r.bodyEncoding;
  }
  text(): string {
    if (this.#encoding === 'text') return this.#body;
    return new TextDecoder().decode(this.bytes());
  }
  json<T = unknown>(): T {
    return JSON.parse(this.text()) as T;
  }
  bytes(): Uint8Array {
    if (this.#encoding === 'text') return new TextEncoder().encode(this.#body);
    const bin = atob(this.#body);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }
}

type Listener<T> = (value: T) => void;

class Emitter<T> {
  #ls = new Set<Listener<T>>();
  on(fn: Listener<T>): () => void {
    this.#ls.add(fn);
    return () => this.#ls.delete(fn);
  }
  emit(v: T): void {
    for (const fn of [...this.#ls]) {
      try {
        fn(v);
      } catch (e) {
        console.error('[starlight] listener error', e);
      }
    }
  }
}

interface Pending {
  resolve: (v: unknown) => void;
  reject: (e: SlError) => void;
  timer: ReturnType<typeof setTimeout>;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

/** The connected widget API (`sl`). */
export class Starlight {
  readonly widgetId: string;
  readonly instanceId: string;
  #port: PortLike;
  #nextId = 1;
  #pending = new Map<number, Pending>();
  #callTimeout: number;
  #closed = false;
  #size: WidgetSize;
  #theme: ThemeTokens;
  #settings: JsonObject;
  #permissions: PermissionState[];
  #resize = new Emitter<WidgetSize>();
  #themeEv = new Emitter<ThemeTokens>();
  #settingsEv = new Emitter<JsonObject>();
  #visibility = new Emitter<boolean>();
  #permissionsEv = new Emitter<PermissionState[]>();
  #watchers = new Map<number, Listener<{ key: string; value: unknown }>>();

  /** @internal use `connect()` */
  constructor(port: PortLike, ready: ReadyInfo, callTimeoutMs: number) {
    this.#port = port;
    this.widgetId = ready.widgetId;
    this.instanceId = ready.instanceId;
    this.#size = ready.size;
    this.#theme = ready.theme;
    this.#settings = ready.settings;
    this.#permissions = ready.permissions;
    this.#callTimeout = callTimeoutMs;
  }

  /** @internal */
  _onMessage(msg: HostMessage): void {
    if (msg.type === 'result') {
      const p = this.#pending.get(msg.id);
      if (!p) return; // late reply after timeout
      this.#pending.delete(msg.id);
      clearTimeout(p.timer);
      if (msg.error) {
        const e = msg.error;
        p.reject(new SlError(e.code, e.message, e.permission));
      } else {
        p.resolve(msg.value ?? null);
      }
      return;
    }
    if (msg.type !== 'event') return;
    switch (msg.name) {
      case 'resize':
        this.#size = msg.data;
        this.#resize.emit(msg.data);
        break;
      case 'theme':
        this.#theme = msg.data;
        this.#themeEv.emit(msg.data);
        break;
      case 'settings':
        this.#settings = msg.data;
        this.#settingsEv.emit(msg.data);
        break;
      case 'visibility':
        this.#visibility.emit(msg.data.visible);
        break;
      case 'permissions':
        this.#permissions = msg.data;
        this.#permissionsEv.emit(msg.data);
        break;
      case 'storage': {
        const w = this.#watchers.get(msg.data.watchId);
        w?.({ key: msg.data.key, value: msg.data.value });
        break;
      }
    }
  }

  /** Low-level typed call. */
  call<M extends WidgetMethod>(
    method: M,
    params: WidgetRpcMethods[M]['params'],
    timeoutMs?: number,
  ): Promise<WidgetRpcMethods[M]['result']> {
    if (this.#closed) return Promise.reject(new SlError('closed', 'connection closed'));
    const id = this.#nextId++;
    const ms =
      timeoutMs ?? (method === 'permissions.request' ? 120_000 : method === 'net.fetch' ? 25_000 : this.#callTimeout);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#pending.delete(id);
        reject(new SlError('timeout', `${method} timed out after ${ms} ms`));
      }, ms);
      this.#pending.set(id, { resolve: resolve as (v: unknown) => void, reject, timer });
      try {
        this.#port.postMessage({ type: 'call', id, method, params });
      } catch (e) {
        clearTimeout(timer);
        this.#pending.delete(id);
        reject(new SlError('badParams', `cannot send ${method}: ${String(e)}`));
      }
    });
  }

  /** Rejects every pending call and stops talking to the host. */
  close(): void {
    this.#closed = true;
    for (const [, p] of this.#pending) {
      clearTimeout(p.timer);
      p.reject(new SlError('closed', 'connection closed'));
    }
    this.#pending.clear();
    this.#port.close?.();
  }

  readonly storage = {
    get: <T = unknown>(key: string): Promise<T | null> => this.call('storage.get', { key }) as Promise<T | null>,
    set: (key: string, value: unknown): Promise<null> => this.call('storage.set', { key, value }),
    delete: (key: string): Promise<null> => this.call('storage.delete', { key }),
    keys: (): Promise<string[]> => this.call('storage.keys', {}),
    /** Watches keys (all when omitted). Returns an unsubscribe function. */
    watch: async (
      keys: string[] | undefined,
      cb: (change: { key: string; value: unknown }) => void,
    ): Promise<() => Promise<void>> => {
      const { watchId } = await this.call('storage.watch', keys ? { keys } : {});
      this.#watchers.set(watchId, cb);
      return async () => {
        this.#watchers.delete(watchId);
        await this.call('storage.unwatch', { watchId });
      };
    },
  };

  readonly net = {
    /** Fetch through the host broker (only https hosts declared as `network:<host>`). */
    fetch: async (url: string, init: FetchInit = {}): Promise<SlResponse> => {
      const headers = Array.isArray(init.headers)
        ? init.headers
        : init.headers
          ? Object.entries(init.headers)
          : undefined;
      const params: WidgetRpcMethods['net.fetch']['params'] = { url };
      if (init.method) params.method = init.method;
      if (headers) params.headers = headers;
      if (init.body !== undefined) params.body = init.body;
      return new SlResponse(await this.call('net.fetch', params, init.timeoutMs));
    },
  };

  readonly settings = {
    /** Last known settings (from `ready` / `settings` events). */
    current: (): JsonObject => this.#settings,
    get: async (): Promise<JsonObject> => (this.#settings = await this.call('settings.get', {})),
    onChange: (cb: Listener<JsonObject>) => this.#settingsEv.on(cb),
  };

  readonly size = {
    current: (): WidgetSize => this.#size,
    onResize: (cb: Listener<WidgetSize>) => this.#resize.on(cb),
  };

  readonly theme = {
    current: (): ThemeTokens => this.#theme,
    tokens: async (): Promise<ThemeTokens> => (this.#theme = await this.call('theme.tokens', {})),
    onChange: (cb: Listener<ThemeTokens>) => this.#themeEv.on(cb),
    /** Writes tokens as CSS custom properties (`--sl-<name>`) on `el` (default `<html>`), and keeps them in sync. */
    apply: (el?: { style: { setProperty(k: string, v: string): void } }): (() => void) => {
      const target = el ?? (globalThis as { document?: Document }).document?.documentElement;
      if (!target) return () => {};
      const write = (t: ThemeTokens) => {
        for (const [k, v] of Object.entries(t)) {
          if (/^[a-zA-Z0-9-]{1,64}$/.test(k)) target.style.setProperty(`--sl-${k}`, String(v));
        }
      };
      write(this.#theme);
      return this.#themeEv.on(write);
    },
  };

  readonly ui = {
    openUrl: (url: string): Promise<null> => this.call('ui.openUrl', { url }),
    toast: (message: string, kind: ToastKind = 'info'): Promise<null> => this.call('ui.toast', { message, kind }),
  };

  readonly browser = {
    history: {
      search: (opts: { query?: string; limit?: number } = {}) => this.call('browser.history.search', opts),
    },
    downloads: {
      list: (opts: { limit?: number } = {}) => this.call('browser.downloads.list', opts),
    },
    audio: {
      list: () => this.call('browser.audio.list', {}),
      control: (tileId: string, action: AudioAction) => this.call('browser.audio.control', { tileId, action }),
    },
  };

  readonly geo = {
    current: () => this.call('geo.current', {}),
  };

  readonly system = {
    metrics: () => this.call('system.metrics', {}),
  };

  readonly permissions = {
    current: (): PermissionState[] => this.#permissions,
    has: (permission: string): boolean => this.#permissions.some((p) => p.permission === permission && p.granted),
    query: async () => (this.#permissions = await this.call('permissions.query', {})),
    /** Asks the user for an optional (`?`) permission. Resolves `true` if granted. */
    request: async (permission: string): Promise<boolean> => {
      const { granted } = await this.call('permissions.request', { permission });
      // Keep the local cache in step even if the host's `permissions` event is late or missing,
      // so `has()` right after a grant does not prompt again.
      if (granted && this.#permissions.some((p) => p.permission === permission && !p.granted)) {
        this.#permissions = this.#permissions.map((p) => (p.permission === permission ? { ...p, granted: true } : p));
      }
      return granted;
    },
    onChange: (cb: Listener<PermissionState[]>) => this.#permissionsEv.on(cb),
  };

  onVisibilityChange(cb: Listener<boolean>): () => void {
    return this.#visibility.on(cb);
  }
}

function isHostMessage(v: unknown): v is HostMessage {
  if (!isObj(v) || typeof v.type !== 'string') return false;
  if (v.type === 'result') return typeof v.id === 'number' && (v.error === undefined || isObj(v.error));
  if (v.type === 'event') return typeof v.name === 'string';
  if (v.type === 'ready') return typeof v.widgetId === 'string' && typeof v.instanceId === 'string' && isObj(v.size);
  return false;
}

/**
 * Waits for the host's `starlight:init` (sent from `window.parent` with exactly one transferred
 * `MessagePort`), then performs the hello/ready exchange **over that port only**. The SDK never
 * posts to `window.parent`.
 */
export function connectWith(opts: ConnectOptions = {}): Promise<Starlight> {
  const win = opts.win ?? (globalThis as unknown as { window?: WindowLike }).window;
  if (!win) return Promise.reject(new SlError('handshakeFailed', 'no window: not running inside a widget frame'));
  const handshakeMs = opts.handshakeTimeoutMs ?? 10_000;
  const callMs = opts.callTimeoutMs ?? 15_000;
  return new Promise<Starlight>((resolve, reject) => {
    let done = false;
    /** Port taken from `starlight:init`, closed if the handshake does not complete. */
    let pending: PortLike | null = null;
    const finish = (err: SlError | null, sl?: Starlight) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      win.removeEventListener('message', onWindowMessage);
      if (err) {
        try {
          pending?.close?.();
        } catch {
          /* already closed */
        }
        pending = null;
        reject(err);
      } else resolve(sl!);
    };
    const timer = setTimeout(
      () => finish(new SlError('handshakeFailed', `no host handshake within ${handshakeMs} ms`)),
      handshakeMs,
    );
    function onWindowMessage(ev: MessageEvent): void {
      if (done) return;
      // Only our embedder, only the init message, exactly one port.
      if (ev.source !== win!.parent || ev.source === null) return;
      const d: unknown = ev.data;
      if (!isObj(d) || d.type !== INIT_MESSAGE || d.v !== PROTOCOL_VERSION) return;
      if (!ev.ports || ev.ports.length !== 1) return;
      const port = ev.ports[0] as unknown as PortLike;
      pending = port;
      win!.removeEventListener('message', onWindowMessage);
      let sl: Starlight | null = null;
      port.addEventListener('message', (pev: MessageEvent) => {
        const msg: unknown = pev.data;
        if (!isHostMessage(msg)) return;
        if (done && !sl) return; // handshake already failed (timeout): port is closed
        if (msg.type === 'ready') {
          if (sl) return; // only one ready
          if (msg.protocol !== PROTOCOL_VERSION) {
            finish(new SlError('handshakeFailed', `unsupported protocol ${String(msg.protocol)}`));
            return;
          }
          sl = new Starlight(port, msg, callMs);
          finish(null, sl);
          return;
        }
        sl?._onMessage(msg);
      });
      port.start?.();
      port.postMessage({ type: 'hello', sdkVersion: SDK_VERSION, protocol: PROTOCOL_VERSION });
    }
    win.addEventListener('message', onWindowMessage);
  });
}
