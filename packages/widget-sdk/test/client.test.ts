import { afterEach, describe, expect, it } from 'vitest';
import { connectWith, SlError, type Starlight } from '../src/client.js';
import { createMockHost, isTextual, requestHeaderAllowed, type MockHost, type MockHostOptions } from '../src/dev/mock-host.js';
import type { WidgetManifest } from '../src/manifest.js';
import { fakeWidgetWindow } from './helpers.js';

const manifest: WidgetManifest = {
  id: 'com.test.w',
  name: 'Test',
  version: '1.0.0',
  apiVersion: 1,
  entry: 'dist/index.js',
  permissions: ['storage', 'network:api.example.com', 'geolocation?'],
  settings: { type: 'object', properties: { units: { enum: ['C', 'F'], default: 'C' } } },
};

let host: MockHost | null = null;
let sl: Starlight | null = null;
afterEach(() => {
  sl?.close();
  host?.dispose();
  sl = null;
  host = null;
});

const tick = () => new Promise((r) => setTimeout(r, 10));

async function setup(extra: Partial<MockHostOptions> = {}) {
  const { win, frame } = fakeWidgetWindow();
  host = createMockHost({ frame, manifest, ...extra });
  const p = connectWith({ win, handshakeTimeoutMs: 1000, callTimeoutMs: 500 });
  frame.load();
  sl = await p;
  return { sl, host, win, frame };
}

const READY = { type: 'ready', protocol: 1, widgetId: 'w', instanceId: 'i', size: { w: 1, h: 1, widthPx: 1, heightPx: 1 }, theme: {}, settings: {}, permissions: [] };

describe('handshake', () => {
  it('connects over the transferred port and receives ready info', async () => {
    const { sl, win } = await setup();
    expect(sl.widgetId).toBe('com.test.w');
    expect(sl.instanceId).toBe('dev-instance');
    expect(sl.settings.current()).toEqual({ units: 'C' });
    expect(sl.permissions.has('storage')).toBe(true);
    expect(sl.permissions.has('geolocation')).toBe(false);
    expect(win.count()).toBe(0); // window listener removed after the handshake
  });

  it('ignores init messages from other sources, without a port, or of another type', async () => {
    const { win, parent } = fakeWidgetWindow();
    const p = connectWith({ win, handshakeTimeoutMs: 100 });
    const ch = new MessageChannel();
    win.dispatch({ type: 'starlight:init', v: 1 }, { evil: true }, [ch.port2]); // not the parent
    win.dispatch({ type: 'starlight:init', v: 1 }, parent, []); // no port
    win.dispatch({ type: 'starlight:init', v: 2 }, parent, [ch.port2]); // wrong version
    win.dispatch({ type: 'other' }, parent, [ch.port2]);
    win.dispatch({ type: 'starlight:init', v: 1 }, null, [ch.port2]);
    await expect(p).rejects.toMatchObject({ code: 'handshakeFailed' });
    ch.port1.close();
  });

  it('never posts to window.parent', async () => {
    const { win, frame, parent } = fakeWidgetWindow();
    const posted: unknown[] = [];
    parent.postMessage = (m: unknown) => posted.push(m);
    host = createMockHost({ frame, manifest });
    const p = connectWith({ win, handshakeTimeoutMs: 1000 });
    frame.load();
    sl = await p;
    await sl.settings.get();
    expect(posted).toEqual([]);
  });

  it('fails the handshake on an unsupported protocol', async () => {
    const { win, parent } = fakeWidgetWindow();
    const ch = new MessageChannel();
    const p = connectWith({ win, handshakeTimeoutMs: 1000 });
    ch.port1.onmessage = () => ch.port1.postMessage({ ...READY, protocol: 99 });
    win.dispatch({ type: 'starlight:init', v: 1 }, parent, [ch.port2]);
    await expect(p).rejects.toMatchObject({ code: 'handshakeFailed' });
    ch.port1.close();
  });

  it('closes the transferred port when the handshake times out', async () => {
    const { win, parent } = fakeWidgetWindow();
    let closed = 0;
    const port = {
      postMessage: () => {},
      addEventListener: () => {},
      start: () => {},
      close: () => void closed++,
    };
    const p = connectWith({ win, handshakeTimeoutMs: 30 });
    win.dispatch({ type: 'starlight:init', v: 1 }, parent, [port]); // host never sends ready
    await expect(p).rejects.toMatchObject({ code: 'handshakeFailed' });
    expect(closed).toBe(1);
    expect(win.count()).toBe(0);
  });
});

describe('rpc', () => {
  it('storage roundtrip and watch', async () => {
    const { sl } = await setup();
    const changes: unknown[] = [];
    const stop = await sl.storage.watch(['a'], (c) => changes.push(c));
    await sl.storage.set('a', { n: 1 });
    await sl.storage.set('b', 2);
    expect(await sl.storage.get('a')).toEqual({ n: 1 });
    expect(await sl.storage.keys()).toEqual(['a', 'b']);
    await tick();
    expect(changes).toEqual([{ key: 'a', value: { n: 1 } }]);
    await stop();
    await sl.storage.delete('a');
    expect(await sl.storage.get('a')).toBeNull();
  });

  it('maps errors to SlError with codes and permission', async () => {
    const { sl } = await setup();
    const e = await sl.geo.current().catch((x: unknown) => x);
    expect(e).toBeInstanceOf(SlError);
    expect(e).toMatchObject({ code: 'permissionRequired', permission: 'geolocation' });
    await expect(sl.browser.history.search()).rejects.toMatchObject({ code: 'permissionDenied' });
    await expect(sl.net.fetch('http://api.example.com/')).rejects.toMatchObject({ code: 'networkBlocked' });
    await expect(sl.net.fetch('https://evil.com/')).rejects.toMatchObject({ code: 'permissionDenied' });
    await expect(sl.ui.openUrl('not a url')).rejects.toMatchObject({ code: 'badParams' });
    await expect(sl.ui.openUrl('javascript:alert(1)')).rejects.toMatchObject({ code: 'permissionDenied' });
    await expect(sl.call('nope' as never, {} as never)).rejects.toMatchObject({ code: 'unknownMethod' });
  });

  it('permission request flow', async () => {
    const { sl } = await setup({ onPermissionRequest: (p) => p === 'geolocation' });
    const seen: unknown[] = [];
    sl.permissions.onChange((s) => seen.push(s));
    expect(await sl.permissions.request('geolocation')).toBe(true);
    expect(await sl.geo.current()).toMatchObject({ latitude: expect.any(Number) });
    await tick();
    expect(sl.permissions.has('geolocation')).toBe(true);
    expect(seen.length).toBe(1);
  });

  it('permissions.request updates the cache even without a permissions event', async () => {
    const { win, parent } = fakeWidgetWindow();
    const ch = new MessageChannel();
    const ready = { ...READY, permissions: [{ permission: 'geolocation', optional: true, granted: false }] };
    ch.port1.onmessage = (ev) => {
      if (ev.data.type === 'hello') ch.port1.postMessage(ready);
      else if (ev.data.type === 'call') ch.port1.postMessage({ type: 'result', id: ev.data.id, value: { granted: true } });
    };
    const p = connectWith({ win, handshakeTimeoutMs: 1000 });
    win.dispatch({ type: 'starlight:init', v: 1 }, parent, [ch.port2]);
    sl = await p;
    expect(sl.permissions.has('geolocation')).toBe(false);
    expect(await sl.permissions.request('geolocation')).toBe(true);
    expect(sl.permissions.has('geolocation')).toBe(true);
    ch.port1.close();
  });

  it('mock host mirrors the broker: storage.unwatch needs storage, header and content-type rules', async () => {
    const { win, frame } = fakeWidgetWindow();
    host = createMockHost({ frame, manifest: { ...manifest, permissions: ['network:api.example.com'] } });
    const p = connectWith({ win, handshakeTimeoutMs: 1000, callTimeoutMs: 500 });
    frame.load();
    sl = await p;
    await expect(sl.call('storage.unwatch', { watchId: 1 })).rejects.toMatchObject({ code: 'permissionDenied' });
    expect(requestHeaderAllowed('Pragma')).toBe(true);
    expect(requestHeaderAllowed('x-api-key')).toBe(true);
    expect(requestHeaderAllowed('x-forwarded-for')).toBe(false);
    expect(requestHeaderAllowed('x-real-ip')).toBe(false);
    expect(requestHeaderAllowed('authorization')).toBe(false);
    expect(isTextual('application/json; charset=utf-8')).toBe(true);
    expect(isTextual('application/jsonp')).toBe(false);
    expect(isTextual('application/atom+xml')).toBe(true);
  });

  it('mock net.fetch refuses redirects to another host or port', async () => {
    const fakeFetch = (async () => {
      const r = new Response('x', { headers: { 'content-type': 'text/plain' } });
      Object.defineProperty(r, 'url', { value: 'https://api.example.com:8443/x' });
      return r;
    }) as unknown as typeof fetch;
    const { sl } = await setup({ fetch: fakeFetch });
    await expect(sl.net.fetch('https://api.example.com/v1')).rejects.toMatchObject({ code: 'networkBlocked' });
  });

  it('net.fetch passes through the mock fetch with filtered headers', async () => {
    const calls: Array<[string, RequestInit]> = [];
    const fakeFetch = (async (url: string, init: RequestInit) => {
      calls.push([url, init]);
      return new Response('{"temp":21}', { headers: { 'content-type': 'application/json', 'set-cookie': 'a=b' } });
    }) as unknown as typeof fetch;
    const { sl } = await setup({ fetch: fakeFetch });
    const r = await sl.net.fetch('https://api.example.com/v1', { headers: { Accept: 'application/json', Cookie: 'x=y' } });
    expect(r.ok).toBe(true);
    expect(r.json()).toEqual({ temp: 21 });
    expect(r.headers.has('set-cookie')).toBe(false);
    const sent = calls[0]![1];
    expect(sent.credentials).toBe('omit');
    expect((sent.headers as Headers).get('cookie')).toBeNull();
    expect((sent.headers as Headers).get('accept')).toBe('application/json');
  });

  it('events update state', async () => {
    const { sl, host } = await setup();
    const sizes: unknown[] = [];
    sl.size.onResize((s) => sizes.push(s));
    const target: Record<string, string> = {};
    sl.theme.apply({ style: { setProperty: (k, v) => (target[k] = v) } });
    host.resize({ w: 4, h: 2, widthPx: 600, heightPx: 300 });
    host.setTheme({ accent: '#ff0000', 'bad key!': 'x' });
    host.setSettings({ units: 'F' });
    await tick();
    expect(sizes).toEqual([{ w: 4, h: 2, widthPx: 600, heightPx: 300 }]);
    expect(sl.size.current().w).toBe(4);
    expect(target['--sl-accent']).toBe('#ff0000');
    expect(Object.keys(target).some((k) => k.includes('bad'))).toBe(false);
    expect(sl.settings.current()).toEqual({ units: 'F' });
  });
});

describe('timeouts and close', () => {
  it('rejects with timeout when the host never answers, and on close', async () => {
    const { win, parent } = fakeWidgetWindow();
    const ch = new MessageChannel();
    const p = connectWith({ win, handshakeTimeoutMs: 1000, callTimeoutMs: 50 });
    ch.port1.onmessage = (ev) => {
      if (ev.data.type === 'hello') ch.port1.postMessage(READY);
    };
    win.dispatch({ type: 'starlight:init', v: 1 }, parent, [ch.port2]);
    sl = await p;
    await expect(sl.theme.tokens()).rejects.toMatchObject({ code: 'timeout' });
    const pending = sl.settings.get();
    sl.close();
    await expect(pending).rejects.toMatchObject({ code: 'closed' });
    await expect(sl.settings.get()).rejects.toMatchObject({ code: 'closed' });
    ch.port1.close();
  });
});
