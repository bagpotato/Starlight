import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  connectWith,
  type Starlight,
  type ThemeTokens,
  type ToastKind,
  type WidgetSize,
  type WindowLike,
} from '@starlight/widget-sdk';
import {
  createMockHost,
  type FrameLike,
  type MockHost,
  type MockHostOptions,
} from '@starlight/widget-sdk/dev';
import type { WidgetManifest } from '@starlight/widget-sdk';

export const LIGHT_THEME: ThemeTokens = {
  canvas: '#EEF3FB',
  card: '#FFFFFF',
  cell: '#DCE7FA',
  ink: '#172033',
  'ink-soft': '#6B7690',
  accent: '#2F66F5',
  bg: '#EEF3FB',
  surface: '#FFFFFF',
  text: '#172033',
  'text-muted': '#6B7690',
  radius: '18px',
  font: "'Onest Variable', 'Onest', system-ui, sans-serif",
};

export const DARK_THEME: ThemeTokens = {
  canvas: '#0E1424',
  card: '#161E33',
  cell: '#1F2A45',
  ink: '#E6ECF8',
  'ink-soft': '#8E99B3',
  accent: '#5B8CFF',
  bg: '#0E1424',
  surface: '#161E33',
  text: '#E6ECF8',
  'text-muted': '#8E99B3',
  radius: '18px',
  font: "'Onest Variable', 'Onest', system-ui, sans-serif",
};

export function loadManifest(widgetDir: string): WidgetManifest {
  const fromImport = fileURLToPath(new URL(`../../${widgetDir}/manifest.json`, import.meta.url));
  const candidate = existsSync(fromImport)
    ? fromImport
    : resolve(dirname(fromImport).includes('widgets-builtin') ? dirname(fromImport) : process.cwd(), widgetDir, 'manifest.json');
  const raw = readFileSync(candidate, 'utf8');
  return JSON.parse(raw) as WidgetManifest;
}

class FakePort {
  peer: FakePort | null = null;
  onmessage: ((ev: MessageEvent) => void) | null = null;
  #listeners = new Set<(ev: MessageEvent) => void>();
  #closed = false;

  addEventListener(type: 'message', listener: (ev: MessageEvent) => void): void {
    if (type === 'message') this.#listeners.add(listener);
  }
  removeEventListener(type: 'message', listener: (ev: MessageEvent) => void): void {
    if (type === 'message') this.#listeners.delete(listener);
  }
  start(): void {}
  close(): void {
    this.#closed = true;
    this.#listeners.clear();
    this.onmessage = null;
  }
  postMessage(data: unknown): void {
    if (this.#closed || !this.peer || this.peer.#closed) return;
    const target = this.peer;
    queueMicrotask(() => {
      if (target.#closed) return;
      const ev = { data } as MessageEvent;
      target.onmessage?.(ev);
      for (const fn of [...target.#listeners]) fn(ev);
    });
  }
}

function createFakeChannel(): MessageChannel {
  const port1 = new FakePort();
  const port2 = new FakePort();
  port1.peer = port2;
  port2.peer = port1;
  return { port1, port2 } as unknown as MessageChannel;
}

export interface TestHarness {
  sl: Starlight;
  host: MockHost;
  openedUrls: string[];
  toasts: Array<{ message: string; kind: ToastKind }>;
  dispose(): void;
}

export interface ConnectMockOptions {
  manifest: WidgetManifest;
  settings?: Record<string, unknown>;
  size?: WidgetSize;
  theme?: ThemeTokens;
  fetch?: typeof fetch;
  onPermissionRequest?: (permission: string) => boolean | Promise<boolean>;
  systemMetrics?: MockHostOptions['systemMetrics'];
}

/**
 * Connects a real `@starlight/widget-sdk` Starlight client to `createMockHost()`
 * over an in-memory MessageChannel so tests verify real handshake, permissions,
 * storage, network policy, resize, settings, and theme events.
 */
export async function connectToMockHost(opts: ConnectMockOptions): Promise<TestHarness> {
  const openedUrls: string[] = [];
  const toasts: Array<{ message: string; kind: ToastKind }> = [];
  const parentToken = {};
  const msgListeners = new Set<(ev: MessageEvent) => void>();
  const loadListeners = new Set<() => void>();

  const fakeWin: WindowLike = {
    parent: parentToken,
    addEventListener(type, listener) {
      if (type === 'message') msgListeners.add(listener);
    },
    removeEventListener(type, listener) {
      if (type === 'message') msgListeners.delete(listener);
    },
  };

  const frame: FrameLike = {
    contentWindow: {
      postMessage(message: unknown, _targetOrigin: string, transfer: Transferable[]) {
        queueMicrotask(() => {
          const ev = {
            source: parentToken,
            data: message,
            ports: transfer as unknown as readonly MessagePort[],
          } as unknown as MessageEvent;
          for (const fn of [...msgListeners]) fn(ev);
        });
      },
    },
    addEventListener(type, fn) {
      if (type === 'load') loadListeners.add(fn);
    },
    removeEventListener(type, fn) {
      if (type === 'load') loadListeners.delete(fn);
    },
  };

  const host = createMockHost({
    frame,
    manifest: opts.manifest,
    settings: opts.settings,
    size: opts.size,
    theme: opts.theme ?? LIGHT_THEME,
    fetch: opts.fetch,
    onPermissionRequest: opts.onPermissionRequest,
    systemMetrics: opts.systemMetrics,
    onOpenUrl: (u) => openedUrls.push(u),
    onToast: (message, kind) => toasts.push({ message, kind }),
    channel: createFakeChannel,
  });

  const slPromise = connectWith({ win: fakeWin, handshakeTimeoutMs: 3000, callTimeoutMs: 3000 });
  for (const fn of [...loadListeners]) fn();
  const sl = await slPromise;

  return {
    sl,
    host,
    openedUrls,
    toasts,
    dispose() {
      sl.close();
      host.dispose();
    },
  };
}
