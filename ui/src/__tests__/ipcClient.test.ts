import { afterEach, describe, expect, it, vi } from 'vitest';
import { IpcClient } from '../ipc/client';
import { MOCK_STORAGE_KEY, MockBackend, type IpcTransport } from '../ipc/mockBackend';
import { createSeedState, SEED_IDS } from '../store/seedData';
import type {
  IncomingMessage,
  OutgoingMessage,
  Rect,
  TileGeometry,
} from '../types/contracts';
import { validateImportBundle } from '../security/validate';
import { buildExportBundle } from '../store/exportBundle';

function createStubTransport() {
  const sent: OutgoingMessage[] = [];
  const listeners = new Set<(msg: IncomingMessage) => void>();

  const transport: IpcTransport = {
    postMessage(message: OutgoingMessage) {
      sent.push(message);
    },
    subscribe(listener: (msg: IncomingMessage) => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };

  const emit = (msg: IncomingMessage) => {
    for (const listener of listeners) {
      listener(msg);
    }
  };

  return { transport, sent, emit };
}

function makeTile(id: string, x: number): TileGeometry {
  return {
    id,
    rect: { x, y: 40, w: 400, h: 300 },
    radius: 18,
    scale: 1,
    z: 1,
    visible: true,
    live: true,
    resizing: false,
  };
}

describe('IpcClient', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('performs call/result round-trip with incrementing numeric ids', async () => {
    const { transport, sent, emit } = createStubTransport();
    const client = new IpcClient(transport);

    const p1 = client.call('tile.find', { id: 'web-1', query: 'starlight' });
    const p2 = client.call('tile.snapshot', { id: 'web-1' });

    expect(sent).toHaveLength(2);
    expect(sent[0]).toEqual({
      kind: 'call',
      id: 1,
      method: 'tile.find',
      params: { id: 'web-1', query: 'starlight' },
    });
    expect(sent[1]).toEqual({
      kind: 'call',
      id: 2,
      method: 'tile.snapshot',
      params: { id: 'web-1' },
    });

    emit({ kind: 'result', id: 2, ok: true, value: { url: 'starlight://snapshot/web-1/1.png' } });
    emit({ kind: 'result', id: 1, ok: true, value: { matches: 4 } });

    await expect(p1).resolves.toEqual({ matches: 4 });
    await expect(p2).resolves.toEqual({ url: 'starlight://snapshot/web-1/1.png' });

    const p3 = client.call('tile.focus', { id: 'web-1' });
    expect(sent[2]).toMatchObject({ kind: 'call', id: 3, method: 'tile.focus' });
    emit({
      kind: 'result',
      id: 3,
      ok: false,
      error: { code: 'NOT_FOUND', message: 'Tile does not exist' },
    });
    await expect(p3).rejects.toThrow('[NOT_FOUND] Tile does not exist');

    client.dispose();
  });

  it('rejects call when timeout expires without a matching result', async () => {
    vi.useFakeTimers();
    const { transport } = createStubTransport();
    const client = new IpcClient(transport);

    const pending = client.call('tile.focus', { id: 'web-timeout' }, 250);
    const assertion = expect(pending).rejects.toThrow(/timed out after 250ms/i);

    await vi.advanceTimersByTimeAsync(250);
    await assertion;

    client.dispose();
  });

  it('coalesces 5 sendFrame calls within the same animation frame into 1 frame with seq: 1 and latest tiles', () => {
    const rafQueue: Array<FrameRequestCallback> = [];
    vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    });
    vi.spyOn(globalThis, 'cancelAnimationFrame').mockImplementation(() => {});

    const { transport, sent } = createStubTransport();
    const client = new IpcClient(transport);

    client.sendFrame([makeTile('t1', 10)]);
    client.sendFrame([makeTile('t1', 20)]);
    client.sendFrame([makeTile('t1', 30)]);
    client.sendFrame([makeTile('t1', 40)]);
    const latestTiles = [makeTile('t1', 50), makeTile('t2', 460)];
    client.sendFrame(latestTiles);

    expect(rafQueue).toHaveLength(1);
    expect(sent).toHaveLength(0);

    rafQueue[0]!(16.6);

    expect(sent).toHaveLength(1);
    expect(sent[0]).toEqual({
      kind: 'frame',
      seq: 1,
      tiles: latestTiles,
    });

    // Next frame increments seq to 2
    const nextTiles = [makeTile('t1', 80)];
    client.sendFrame(nextTiles);
    expect(rafQueue).toHaveLength(2);
    rafQueue[1]!(33.3);

    expect(sent).toHaveLength(2);
    expect(sent[1]).toEqual({
      kind: 'frame',
      seq: 2,
      tiles: nextTiles,
    });

    client.dispose();
  });

  it('sends hitRegions and ready payloads matching docs/contracts.md', () => {
    const { transport, sent } = createStubTransport();
    const client = new IpcClient(transport);

    const rects: Rect[] = [
      { x: 120, y: 80, w: 600, h: 420 },
      { x: 900, y: 12, w: 280, h: 64 },
    ];
    client.sendHitRegions(rects);
    client.sendReady('base');
    client.sendReady('overlay');

    expect(sent).toEqual([
      { kind: 'hitRegions', layer: 'overlay', rects },
      { kind: 'ready', layer: 'base' },
      { kind: 'ready', layer: 'overlay' },
    ]);

    client.dispose();
  });

  it('subscribes and unsubscribes via onEvent', () => {
    const { transport, emit } = createStubTransport();
    const client = new IpcClient(transport);

    const titles: Array<{ id: string; title: string }> = [];
    const unsubscribe = client.onEvent('tile.title', (payload) => {
      titles.push(payload);
    });

    emit({ kind: 'event', name: 'tile.title', payload: { id: 'web-1', title: 'Primero' } });
    expect(titles).toEqual([{ id: 'web-1', title: 'Primero' }]);

    unsubscribe();

    emit({ kind: 'event', name: 'tile.title', payload: { id: 'web-1', title: 'Segundo' } });
    expect(titles).toEqual([{ id: 'web-1', title: 'Primero' }]);

    client.dispose();
  });
});

describe('MockBackend', () => {
  afterEach(() => {
    vi.useRealTimers();
    localStorage.clear();
  });

  it('handles tile.create and tile.navigate history stack and emits lifecycle events', async () => {
    vi.useFakeTimers();
    const backend = new MockBackend({ loadDelayMs: 40, enableBroadcastChannel: false });
    const client = new IpcClient(backend);

    const loadStates: Array<{ state: string; progress?: number }> = [];
    const titles: string[] = [];
    const urls: string[] = [];
    const securities: string[] = [];
    const navStates: Array<{ canBack: boolean; canForward: boolean }> = [];
    const audios: Array<{ playing: boolean; muted: boolean }> = [];

    client.onEvent('tile.loadState', (p) => loadStates.push({ state: p.state, progress: p.progress }));
    client.onEvent('tile.title', (p) => titles.push(p.title));
    client.onEvent('tile.url', (p) => urls.push(p.url));
    client.onEvent('tile.security', (p) => securities.push(p.state));
    client.onEvent('tile.navState', (p) => navStates.push({ canBack: p.canBack, canForward: p.canForward }));
    client.onEvent('tile.audio', (p) => audios.push({ playing: p.playing, muted: p.muted }));

    await client.call('tile.create', { id: 'web-test', url: 'https://github.com/starlight' });
    expect(loadStates[0]).toEqual({ state: 'loading', progress: 0.35 });

    await vi.advanceTimersByTimeAsync(45);
    expect(urls.at(-1)).toBe('https://github.com/starlight');
    expect(titles.at(-1)).toBe('GitHub');
    expect(securities.at(-1)).toBe('secure');
    expect(navStates.at(-1)).toEqual({ canBack: false, canForward: false });
    expect(loadStates.at(-1)).toEqual({ state: 'complete', progress: 1 });

    // Navigate to an insecure HTTP URL with music keyword
    await client.call('tile.navigate', { id: 'web-test', nav: { url: 'http://music.example.com/mix' } });
    await vi.advanceTimersByTimeAsync(45);
    expect(urls.at(-1)).toBe('http://music.example.com/mix');
    expect(securities.at(-1)).toBe('insecure');
    expect(navStates.at(-1)).toEqual({ canBack: true, canForward: false });
    expect(audios.at(-1)).toEqual({ playing: true, muted: false });

    // Navigate back
    await client.call('tile.navigate', { id: 'web-test', nav: 'back' });
    await vi.advanceTimersByTimeAsync(45);
    expect(urls.at(-1)).toBe('https://github.com/starlight');
    expect(navStates.at(-1)).toEqual({ canBack: false, canForward: true });

    // Navigate forward
    await client.call('tile.navigate', { id: 'web-test', nav: 'forward' });
    await vi.advanceTimersByTimeAsync(45);
    expect(urls.at(-1)).toBe('http://music.example.com/mix');
    expect(navStates.at(-1)).toEqual({ canBack: true, canForward: false });

    // Verify find & snapshot helpers
    const findResult = await client.call('tile.find', { id: 'web-test', query: 'mix' });
    expect(findResult).toEqual({ matches: 2 });

    const snapResult = await client.call('tile.snapshot', { id: 'web-test' });
    expect(snapResult.url.startsWith('data:image/svg+xml')).toBe(true);

    client.dispose();
    backend.dispose();
  });

  it('persists state via store.saveState and restores it via store.loadState using localStorage', async () => {
    const backend = new MockBackend({ enableBroadcastChannel: false });
    const client = new IpcClient(backend);

    const seed = createSeedState();
    seed.activeSpaceId = SEED_IDS.spaceWork;
    seed.settings.theme = 'dark';
    seed.settings.accent = '#0E9F6E';

    await client.call('store.saveState', { state: seed });
    const rawSaved = localStorage.getItem(MOCK_STORAGE_KEY);
    expect(rawSaved).not.toBeNull();

    const loaded = (await client.call('store.loadState', {})) as typeof seed;
    expect(loaded.activeSpaceId).toBe(SEED_IDS.spaceWork);
    expect(loaded.settings.theme).toBe('dark');
    expect(loaded.settings.accent).toBe('#0E9F6E');

    client.dispose();
    backend.dispose();
  });

  it('exports an sl-core-shaped ExportBundle without sensitive data and round-trips through the strict validator', () => {
    const seed = createSeedState();
    const exported = buildExportBundle(seed);
    expect(exported.version).toBe(1);
    expect(typeof exported.exportedAt).toBe('number');
    expect(exported.spaces.map((s) => s.order)).toEqual([0, 1, 2]);
    expect(exported.settings?.radius).toBe(18);
    expect(exported.settings?.density).toBe('comfortable');
    expect(exported.settings?.searchEngine).toContain('{searchTerms}');

    const record = exported as unknown as Record<string, unknown>;
    for (const key of ['history', 'permissions', 'downloads', 'cookies', 'sessions', 'passwords']) {
      expect(record[key]).toBeUndefined();
    }

    const validated = validateImportBundle(JSON.parse(JSON.stringify(exported)));
    expect(validated.spaces).toHaveLength(3);
    // Fresh ids: an import never aliases existing spaces/cards.
    expect(validated.spaces.some((s) => s.id === SEED_IDS.spaceMain)).toBe(false);
    expect(Object.keys(validated.cards)).toHaveLength(exported.cards.length);
    expect(() => validateImportBundle({ ...exported, version: 2 })).toThrow(/más nueva/);
    expect(() => validateImportBundle({ version: 1, spaces: [] })).toThrow();
  });

  it('computes 7x24 ActivityHeatmap adjusted by tzOffsetMinutes', async () => {
    const backend = new MockBackend({ enableBroadcastChannel: false });
    const client = new IpcClient(backend);

    const heatmap = await client.call('store.getActivityHeatmap', { tzOffsetMinutes: 60 });
    expect(heatmap.counts).toHaveLength(7);
    for (const row of heatmap.counts) {
      expect(row).toHaveLength(24);
    }
    const sum = heatmap.counts.flat().reduce((acc, n) => acc + n, 0);
    const max = Math.max(...heatmap.counts.flat());
    expect(heatmap.total).toBe(sum);
    expect(heatmap.max).toBe(max);
    expect(heatmap.total).toBeGreaterThan(0);

    client.dispose();
    backend.dispose();
  });
});
