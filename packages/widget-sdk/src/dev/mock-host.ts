// Development-only mock host: emulates what the Starlight shell + Rust broker do for one widget
// instance so a widget can run standalone (Vite dev server, tests). It enforces the same
// permission rules in a simplified form, but it is NOT a security boundary.

import { INIT_MESSAGE, PROTOCOL_VERSION, type HostMessage, type PermissionState, type SystemMetrics, type ThemeTokens, type ToastKind, type WidgetSize } from '../protocol.js';
import { matchHostPattern, validateManifest, type WidgetManifest } from '../manifest.js';

export interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
  readonly length: number;
  key(i: number): string | null;
}

export interface FrameLike {
  readonly contentWindow: { postMessage(message: unknown, targetOrigin: string, transfer: Transferable[]): void } | null;
  addEventListener(type: 'load', fn: () => void): void;
  removeEventListener(type: 'load', fn: () => void): void;
}

export interface MockHostOptions {
  frame: FrameLike;
  manifest: WidgetManifest;
  instanceId?: string;
  settings?: Record<string, unknown>;
  theme?: ThemeTokens;
  size?: WidgetSize;
  /** Persistent storage (default: in-memory). Keys are prefixed per instance. */
  storage?: StorageLike;
  /** Used for `net.fetch` after the policy checks (default: global fetch). */
  fetch?: typeof fetch;
  /** Decide optional permission prompts (default: `confirm()` if available, else deny). */
  onPermissionRequest?: (permission: string) => boolean | Promise<boolean>;
  onToast?: (message: string, kind: ToastKind) => void;
  onOpenUrl?: (url: string) => void;
  log?: (...args: unknown[]) => void;
  /** Custom response for `system.metrics` (`null` simulates `unsupported`). */
  systemMetrics?: (() => SystemMetrics) | SystemMetrics | null;
  /** Factory for the channel (tests). Default: `new MessageChannel()`. */
  channel?: () => MessageChannel;
}

export const DEFAULT_THEME: ThemeTokens = {
  accent: '#2f66f5',
  bg: '#0f1115',
  surface: '#171a21',
  text: '#e8eaf0',
  'text-muted': '#9aa3b2',
  radius: '14px',
  font: "'Onest Variable', system-ui, sans-serif",
};

class MemoryStorage implements StorageLike {
  #m = new Map<string, string>();
  getItem(k: string) {
    return this.#m.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.#m.set(k, v);
  }
  removeItem(k: string) {
    this.#m.delete(k);
  }
  get length() {
    return this.#m.size;
  }
  key(i: number) {
    return [...this.#m.keys()][i] ?? null;
  }
}

type Err = { code: string; message: string; permission?: string };

/** Request headers the broker forwards (sl-widgets `net::header_allowed`); others are dropped. */
const ALLOWED_HEADERS = new Set([
  'accept',
  'accept-language',
  'content-type',
  'cache-control',
  'pragma',
  'if-none-match',
  'if-modified-since',
]);
const BLOCKED_X_HEADERS = new Set(['x-real-ip', 'x-client-ip', 'x-http-method-override', 'x-csrf-token', 'x-xsrf-token']);

export function requestHeaderAllowed(name: string): boolean {
  const n = name.toLowerCase();
  return ALLOWED_HEADERS.has(n) || (n.startsWith('x-') && !n.startsWith('x-forwarded') && !BLOCKED_X_HEADERS.has(n));
}

/** Same as sl-widgets `net::is_textual`. */
export function isTextual(contentType: string): boolean {
  const ct = (contentType.split(';')[0] ?? '').trim().toLowerCase();
  return (
    ct.startsWith('text/') ||
    ct === 'application/json' ||
    ct.endsWith('+json') ||
    ct === 'application/xml' ||
    ct.endsWith('+xml') ||
    ct === 'application/javascript'
  );
}
const fail = (code: string, message: string, permission?: string): never => {
  throw permission ? { code, message, permission } : { code, message };
};

export interface MockHost {
  /** Push a resize / theme / settings / visibility event. */
  resize(size: WidgetSize): void;
  setTheme(theme: ThemeTokens): void;
  setSettings(settings: Record<string, unknown>): void;
  setVisible(visible: boolean): void;
  grant(permission: string, granted: boolean): void;
  dispose(): void;
}

export function createMockHost(opts: MockHostOptions): MockHost {
  const check = validateManifest(opts.manifest);
  if (!check.ok) throw new Error(`invalid manifest:\n${check.errors.join('\n')}`);
  for (const w of check.warnings) console.warn(`[starlight] manifest: ${w}`);
  const m = opts.manifest;
  const log = opts.log ?? (() => {});
  const instanceId = opts.instanceId ?? 'dev-instance';
  const storage = opts.storage ?? new MemoryStorage();
  const prefix = `sl:${m.id}:${instanceId}:`;
  const perms = (m.permissions ?? []).map((p) => ({ name: p.replace(/\?$/, ''), optional: p.endsWith('?') }));
  const grants = new Set<string>();
  let size: WidgetSize = opts.size ?? { w: m.size?.default[0] ?? 2, h: m.size?.default[1] ?? 2, widthPx: 320, heightPx: 320 };
  let theme = opts.theme ?? DEFAULT_THEME;
  let settings = opts.settings ?? defaultsFromSchema(m.settings);
  let port: MessagePort | null = null;
  const watches = new Map<number, string[] | null>();
  let nextWatch = 1;

  const states = (): PermissionState[] =>
    perms.map((p) => ({ permission: p.name, optional: p.optional, granted: !p.optional || grants.has(p.name) }));
  const send = (msg: HostMessage) => port?.postMessage(msg);
  const need = (name: string) => {
    const p = perms.find((x) => x.name === name);
    if (!p) fail('permissionDenied', `the manifest does not declare \`${name}\``, name);
    if (p!.optional && !grants.has(name)) fail('permissionRequired', `\`${name}\` has not been granted`, name);
  };
  const storageKeys = () => {
    const out: string[] = [];
    for (let i = 0; i < storage.length; i++) {
      const k = storage.key(i);
      if (k?.startsWith(prefix)) out.push(k.slice(prefix.length));
    }
    return out.sort();
  };
  const notify = (key: string, value: unknown) => {
    for (const [watchId, keys] of watches) {
      if (!keys || keys.includes(key)) send({ type: 'event', name: 'storage', data: { watchId, key, value } });
    }
  };

  async function handle(method: string, p: Record<string, unknown>): Promise<unknown> {
    switch (method) {
      case 'storage.get':
        need('storage');
        return JSON.parse(storage.getItem(prefix + String(p.key)) ?? 'null');
      case 'storage.set': {
        need('storage');
        const json = JSON.stringify(p.value ?? null);
        if (json.length > 256 * 1024) fail('quotaExceeded', 'value too large');
        storage.setItem(prefix + String(p.key), json);
        notify(String(p.key), p.value ?? null);
        return null;
      }
      case 'storage.delete':
        need('storage');
        storage.removeItem(prefix + String(p.key));
        notify(String(p.key), null);
        return null;
      case 'storage.keys':
        need('storage');
        return storageKeys();
      case 'storage.watch': {
        need('storage');
        const id = nextWatch++;
        watches.set(id, Array.isArray(p.keys) ? (p.keys as string[]) : null);
        return { watchId: id };
      }
      case 'storage.unwatch':
        need('storage'); // the broker authorizes every `storage.*` method
        watches.delete(Number(p.watchId));
        return null;
      case 'net.fetch': {
        let url: URL;
        try {
          url = new URL(String(p.url));
        } catch {
          return fail('badParams', 'invalid URL');
        }
        if (url.protocol !== 'https:') fail('networkBlocked', 'only https:// URLs can be fetched');
        if (url.username || url.password) fail('networkBlocked', 'credentials in URLs are not allowed');
        const port = url.port ? Number(url.port) : 443;
        const net = perms.filter((x) => x.name.startsWith('network:'));
        const match = net.find((x) => matchHostPattern(x.name.slice(8), url.hostname, port));
        if (!match) fail('permissionDenied', `host \`${url.hostname}\` is not declared in the manifest`);
        if (match!.optional && !grants.has(match!.name)) fail('permissionRequired', 'network grant needed', match!.name);
        const headers = new Headers();
        for (const [k, v] of (p.headers as Array<[string, string]> | undefined) ?? []) {
          const n = k.toLowerCase();
          if (/[\r\n\0]/.test(v) || v.length > 4096) fail('badParams', `invalid value for header \`${n}\``);
          if (requestHeaderAllowed(n)) headers.set(n, v);
        }
        const f = opts.fetch ?? fetch;
        const init: RequestInit = { method: String(p.method ?? 'GET'), headers, credentials: 'omit', redirect: 'follow', referrerPolicy: 'no-referrer' };
        if (typeof p.body === 'string') init.body = p.body;
        const res = await f(url.toString(), init);
        // The broker follows at most 3 same-host redirects (same hostname, any https port it allows).
        if (res.url) {
          const final = new URL(res.url);
          if (final.protocol !== 'https:') fail('networkBlocked', 'redirect refused: only https:// URLs can be fetched');
          if (final.hostname !== url.hostname || (final.port || '443') !== (url.port || '443')) fail('networkBlocked', `redirect to another host (${final.hostname}) refused`);
        }
        const buf = new Uint8Array(await res.arrayBuffer());
        if (buf.length > 2 * 1024 * 1024) fail('tooLarge', 'response body too large');
        const ct = res.headers.get('content-type') ?? '';
        const textual = isTextual(ct) || ct === '';
        let body: string;
        let bodyEncoding: 'text' | 'base64' = 'text';
        if (textual) body = new TextDecoder().decode(buf);
        else {
          bodyEncoding = 'base64';
          let bin = '';
          for (const b of buf) bin += String.fromCharCode(b);
          body = btoa(bin);
        }
        const outHeaders: Array<[string, string]> = [];
        res.headers.forEach((v, k) => {
          if (!k.startsWith('set-cookie') && !k.startsWith('proxy-')) outHeaders.push([k, v]);
        });
        return { status: res.status, url: res.url || url.toString(), headers: outHeaders, body, bodyEncoding, redirected: res.redirected };
      }
      case 'settings.get':
        return settings;
      case 'theme.tokens':
        return theme;
      case 'ui.openUrl': {
        if (typeof p.url !== 'string') return fail('badParams', 'invalid URL');
        let u: URL;
        try {
          u = new URL(p.url);
        } catch {
          return fail('badParams', 'invalid URL');
        }
        if (u.protocol !== 'https:' && u.protocol !== 'http:') fail('permissionDenied', 'only http(s) URLs can be opened');
        (opts.onOpenUrl ?? ((x: string) => (globalThis as { open?: (u: string, t: string, f: string) => void }).open?.(x, '_blank', 'noopener')))(u.toString());
        return null;
      }
      case 'ui.toast':
        (opts.onToast ?? ((msg: string, kind: ToastKind) => log(`[toast:${kind}]`, msg)))(String(p.message), (p.kind as ToastKind) ?? 'info');
        return null;
      case 'browser.history.search':
        need('history');
        return [{ url: 'https://example.com/', title: 'Example (mock)', visitedAt: Date.now() }];
      case 'browser.downloads.list':
        need('downloads');
        return [{ id: 'dl-1', fileName: 'report.pdf', state: 'completed', receivedBytes: 1024, totalBytes: 1024 }];
      case 'browser.audio.list':
        need('audio');
        return [{ tileId: 'tile-1', title: 'Music (mock)', muted: false, playing: true }];
      case 'browser.audio.control':
        need('audio');
        return null;
      case 'geo.current':
        need('geolocation');
        return { latitude: 40.4168, longitude: -3.7038, accuracyM: 5000 };
      case 'system.metrics':
        need('system');
        if (opts.systemMetrics === null) fail('unsupported', 'system metrics unavailable');
        if (typeof opts.systemMetrics === 'function') return opts.systemMetrics();
        if (opts.systemMetrics) return opts.systemMetrics;
        return { cpuPercent: 24, ramUsedGb: 7.2, ramTotalGb: 16, ramPercent: 45, cores: 8 };
      case 'permissions.query':
        return states();
      case 'permissions.request': {
        const name = String(p.permission);
        const decl = perms.find((x) => x.name === name);
        if (!decl) fail('permissionDenied', 'permission not declared in the manifest', name);
        if (!decl!.optional || grants.has(name)) return { granted: true };
        const ask =
          opts.onPermissionRequest ??
          ((x: string) => (globalThis as { confirm?: (s: string) => boolean }).confirm?.(`${m.name} wants: ${x}`) ?? false);
        const granted = await ask(name);
        if (granted) {
          grants.add(name);
          send({ type: 'event', name: 'permissions', data: states() });
        }
        return { granted };
      }
      default:
        return fail('unknownMethod', `unknown method \`${method}\``);
    }
  }

  function connect(): void {
    port?.close();
    watches.clear();
    const ch = opts.channel ? opts.channel() : new MessageChannel();
    port = ch.port1;
    const myPort = port;
    myPort.onmessage = async (ev: MessageEvent) => {
      const msg = ev.data as { type?: string; id?: number; method?: string; params?: unknown };
      if (msg?.type === 'hello') {
        send({ type: 'ready', protocol: PROTOCOL_VERSION, widgetId: m.id, instanceId, size, theme, settings, permissions: states() });
        return;
      }
      if (msg?.type !== 'call' || typeof msg.id !== 'number' || typeof msg.method !== 'string') return;
      const params = (msg.params && typeof msg.params === 'object' ? msg.params : {}) as Record<string, unknown>;
      try {
        const value = await handle(msg.method, params);
        if (port === myPort) send({ type: 'result', id: msg.id, value });
      } catch (e) {
        const err: Err = e && typeof e === 'object' && 'code' in e ? (e as Err) : { code: 'networkError', message: String(e) };
        log('[mock-host]', msg.method, err);
        if (port === myPort) send({ type: 'result', id: msg.id, error: err as never });
      }
    };
    // Target origin "*" is required for an opaque-origin sandboxed frame; the message carries only the port.
    opts.frame.contentWindow?.postMessage({ type: INIT_MESSAGE, v: PROTOCOL_VERSION }, '*', [ch.port2]);
  }

  // Each (re)load of the frame — including Vite HMR full reloads — gets a fresh channel.
  const onLoad = () => connect();
  opts.frame.addEventListener('load', onLoad);

  return {
    resize(s) {
      size = s;
      send({ type: 'event', name: 'resize', data: s });
    },
    setTheme(t) {
      theme = t;
      send({ type: 'event', name: 'theme', data: t });
    },
    setSettings(s) {
      settings = s;
      send({ type: 'event', name: 'settings', data: s });
    },
    setVisible(visible) {
      send({ type: 'event', name: 'visibility', data: { visible } });
    },
    grant(permission, granted) {
      if (granted) grants.add(permission);
      else grants.delete(permission);
      send({ type: 'event', name: 'permissions', data: states() });
    },
    dispose() {
      opts.frame.removeEventListener('load', onLoad);
      port?.close();
      port = null;
    },
  };
}

/** Builds default settings from a JSON Schema's `properties.*.default`. */
export function defaultsFromSchema(schema: unknown): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const props = (schema as { properties?: Record<string, { default?: unknown }> } | undefined)?.properties;
  if (props && typeof props === 'object') {
    for (const [k, v] of Object.entries(props)) {
      if (k !== '__proto__' && v && typeof v === 'object' && 'default' in v) out[k] = v.default;
    }
  }
  return out;
}
