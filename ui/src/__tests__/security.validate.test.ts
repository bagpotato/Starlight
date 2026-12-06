import { describe, expect, it } from 'vitest';
import { IpcClient } from '../ipc/client';
import type { IpcTransport } from '../ipc/mockBackend';
import { isValidEventPayload, isValidIncomingMessage } from '../security/eventGuards';
import { sanitizeJsonValue } from '../security/objects';
import {
  ImportError,
  MAX_IMPORT_BYTES,
  parseImportBundleText,
  sanitizePersistedState,
  sanitizeSettings,
  validateImportBundle,
} from '../security/validate';
import { buildExportBundle } from '../store/exportBundle';
import { createSeedState, SEED_IDS } from '../store/seedData';
import type { IncomingMessage } from '../types/contracts';

const S1 = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa1';
const S2 = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaa2';
const C1 = 'cccccccc-cccc-4ccc-8ccc-ccccccccccc1';
const C2 = 'cccccccc-cccc-4ccc-8ccc-ccccccccccc2';
const G1 = 'cccccccc-cccc-4ccc-8ccc-ccccccccccc3';
const G2 = 'cccccccc-cccc-4ccc-8ccc-ccccccccccc4';

function bundle(overrides: Record<string, unknown> = {}) {
  return {
    version: 1,
    exportedAt: 1700000000000,
    spaces: [{ id: S1, name: 'Uno', accent: '#2F66F5', order: 0 }],
    cards: [
      { spaceId: S1, card: { kind: 'web', id: C1, url: 'https://example.com/' } },
      { spaceId: S1, card: { kind: 'widget', id: C2, widgetId: 'notes-pad', instanceSettings: { text: 'x' } } },
    ],
    layouts: [{ spaceId: S1, breakpoint: 'xl', items: [{ i: C1, x: 0, y: 0, w: 6, h: 4 }, { i: C2, x: 6, y: 0, w: 4, h: 2 }] }],
    widgetSettings: {},
    ...overrides,
  };
}

function expectImportError(fn: () => unknown, code?: string): void {
  try {
    fn();
  } catch (err) {
    expect(err).toBeInstanceOf(ImportError);
    if (code) expect((err as ImportError).code).toBe(code);
    return;
  }
  throw new Error('expected ImportError');
}

describe('validateImportBundle (C2)', () => {
  it('accepts a valid bundle and remaps every id to a fresh UUID', () => {
    const v = validateImportBundle(bundle());
    expect(v.spaces).toHaveLength(1);
    expect(v.spaces[0]!.id).not.toBe(S1);
    expect(v.spaces[0]!.profileId).toBe('default');
    const ids = Object.keys(v.cards);
    expect(ids).toHaveLength(2);
    expect(ids).not.toContain(C1);
    expect(v.spaces[0]!.layouts.xl!.map((i) => i.i).sort()).toEqual([...ids].sort());
    expect(Object.getPrototypeOf(v.cards)).toBeNull();
  });

  it('rejects __proto__ / constructor keys anywhere (prototype pollution)', () => {
    const raw = JSON.parse(
      '{"version":1,"spaces":[{"id":"' + S1 + '","name":"x","accent":"#000","order":0}],"cards":[],"layouts":[],"settings":{"__proto__":{"polluted":true}}}',
    );
    expectImportError(() => validateImportBundle(raw), 'invalidImport');
    const raw2 = bundle({ widgetSettings: JSON.parse('{"constructor":{"prototype":{"x":1}}}') });
    expectImportError(() => validateImportBundle(raw2));
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it('rejects oversize files before parsing', () => {
    expectImportError(() => parseImportBundleText(' '.repeat(MAX_IMPORT_BYTES + 1)), 'tooLarge');
    expectImportError(() => parseImportBundleText('{not json'), 'invalidImport');
  });

  it('rejects group cycles, nesting and self-references', () => {
    const selfGroup = bundle({
      cards: [{ spaceId: S1, card: { kind: 'group', id: G1, title: 'g', childLayout: [{ i: G1, x: 0, y: 0, w: 3, h: 2 }] } }],
      layouts: [],
    });
    expectImportError(() => validateImportBundle(selfGroup));
    const cycle = bundle({
      cards: [
        { spaceId: S1, card: { kind: 'group', id: G1, title: 'a', childLayout: [{ i: G2, x: 0, y: 0, w: 3, h: 2 }] } },
        { spaceId: S1, card: { kind: 'group', id: G2, title: 'b', childLayout: [{ i: G1, x: 0, y: 0, w: 3, h: 2 }] } },
      ],
      layouts: [],
    });
    expectImportError(() => validateImportBundle(cycle));
  });

  it('rejects children in another space and JS object cycles', () => {
    const cross = bundle({
      spaces: [
        { id: S1, name: 'a', accent: '#000000', order: 0 },
        { id: S2, name: 'b', accent: '#000000', order: 1 },
      ],
      cards: [
        { spaceId: S2, card: { kind: 'web', id: C1, url: 'https://a.example/' } },
        { spaceId: S1, card: { kind: 'group', id: G1, title: 'g', childLayout: [{ i: C1, x: 0, y: 0, w: 3, h: 2 }] } },
      ],
      layouts: [],
    });
    expectImportError(() => validateImportBundle(cross));
    const cyclic: Record<string, unknown> = bundle();
    cyclic.self = cyclic;
    expectImportError(() => validateImportBundle(cyclic));
  });

  it('rejects non-UUID ids, unknown spaces and bad versions', () => {
    expectImportError(() => validateImportBundle(bundle({ spaces: [{ id: '../x', name: 'x', accent: '#000', order: 0 }] })));
    expectImportError(() =>
      validateImportBundle(bundle({ cards: [{ spaceId: S2, card: { kind: 'web', id: C1, url: 'https://a/' } }] })),
    );
    expectImportError(() => validateImportBundle(bundle({ version: 2 })), 'schemaTooNew');
    expectImportError(() => validateImportBundle(bundle({ version: '1' })));
  });

  it('drops web cards with disallowed URLs and never imports userCss into settings', () => {
    const v = validateImportBundle(
      bundle({
        cards: [
          { spaceId: S1, card: { kind: 'web', id: C1, url: 'javascript:alert(1)' } },
          { spaceId: S1, card: { kind: 'web', id: C2, url: 'file:///C:/x' } },
        ],
        layouts: [],
        settings: { theme: 'dark', userCss: 'a{color:red}', maxLiveTiles: 4294967295, searchEngine: 'javascript:{searchTerms}', tourCompleted: false },
      }),
    );
    expect(v.droppedCards).toBe(2);
    expect(Object.keys(v.cards)).toHaveLength(0);
    expect(v.settingsPatch.userCss).toBeUndefined();
    expect(v.userCss).toBe('a{color:red}');
    expect(v.settingsPatch.maxLiveTiles).toBe(64);
    expect(v.settingsPatch.searchEngine).toBe('https://www.google.com/search?q={searchTerms}');
    expect(v.settingsPatch.tourCompleted).toBeUndefined();
  });

  it('round-trips the UI export and excludes private spaces', () => {
    const seed = createSeedState();
    seed.spaces[2]!.profileId = SEED_IDS.profilePrivate;
    const exported = buildExportBundle(seed);
    expect(exported.spaces).toHaveLength(2);
    expect(validateImportBundle(JSON.parse(JSON.stringify(exported))).spaces).toHaveLength(2);
  });
});

describe('sanitizePersistedState', () => {
  it('migrates legacy UI settings names to the sl-core ones (C7)', () => {
    const seed = createSeedState() as unknown as Record<string, unknown>;
    seed.settings = {
      density: 'normal',
      cardRadius: 10,
      shadowIntensity: 40,
      searchEngine: 'duckduckgo',
      newCardBehavior: 'grid-auto',
    };
    const s = sanitizePersistedState(seed)!;
    expect(s.settings.density).toBe('comfortable');
    expect(s.settings.radius).toBe(10);
    expect(s.settings.shadow).toBeCloseTo(0.4);
    expect(s.settings.searchEngine).toBe('https://duckduckgo.com/?q={searchTerms}');
    expect(s.settings.newCardPlacement).toBe('end');
  });

  it('neutralizes unsafe restored data', () => {
    const seed = createSeedState();
    (seed.cards[SEED_IDS.webMail] as { url: string }).url = 'javascript:alert(1)';
    seed.spaces[0]!.accent = 'red;background:url(//evil)';
    seed.spaces[0]!.wallpaper = { kind: 'image', value: 'https://evil.example/a.png' };
    seed.history.push({ id: 'hx', url: 'file:///C:/x', title: 'x', visitedAt: 1 });
    (seed.downloads[0] as { state: string }).state = 'in_progress';
    const s = sanitizePersistedState(JSON.parse(JSON.stringify(seed)))!;
    expect((s.cards[SEED_IDS.webMail] as { url: string }).url).toBe('about:blank');
    expect(s.spaces[0]!.accent).toBe('#2F66F5');
    expect(s.spaces[0]!.wallpaper).toEqual({ kind: 'mica' });
    expect(s.history.some((h) => h.id === 'hx')).toBe(false);
    expect(s.downloads[0]!.state).toBe('inProgress');
  });

  it('drops cards whose key does not match their id and orphan layout items', () => {
    const seed = createSeedState() as unknown as { cards: Record<string, unknown>; spaces: Array<{ layouts: { xl: unknown[] } }> };
    Object.defineProperty(seed.cards, '__proto__', { value: { kind: 'web', id: '__proto__', url: 'https://x/' }, enumerable: true, configurable: true, writable: true });
    seed.spaces[0]!.layouts.xl.push({ i: 'dddddddd-dddd-4ddd-8ddd-dddddddddddd', x: 0, y: 0, w: 1, h: 1 });
    const s = sanitizePersistedState(seed)!;
    expect(Object.keys(s.cards)).not.toContain('__proto__');
    expect(s.spaces[0]!.layouts.xl!.some((i) => i.i.startsWith('dddd'))).toBe(false);
  });

  it('prunes retired widget cards and their layout references', () => {
    const seed = createSeedState() as unknown as {
      cards: Record<string, unknown>;
      spaces: Array<{ pinnedCardIds?: string[]; layouts: { xl: Array<{ i: string; x: number; y: number; w: number; h: number }> } }>;
    };
    const retiredId = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee';
    seed.cards[retiredId] = {
      id: retiredId,
      kind: 'widget',
      widgetId: 'metric-ingresos',
      title: 'Ingresos',
      instanceSettings: {},
    };
    seed.spaces[0]!.layouts.xl.push({ i: retiredId, x: 0, y: 6, w: 4, h: 2 });
    seed.spaces[0]!.pinnedCardIds = [...(seed.spaces[0]!.pinnedCardIds ?? []), retiredId];
    const s = sanitizePersistedState(seed)!;
    expect(s.cards[retiredId]).toBeUndefined();
    expect(s.spaces[0]!.layouts.xl!.some((i) => i.i === retiredId)).toBe(false);
    expect(s.spaces[0]!.pinnedCardIds?.includes(retiredId)).toBe(false);
  });

  it('settings merge ignores prototype keys', () => {
    const s = sanitizeSettings(JSON.parse('{"__proto__":{"theme":"dark"},"theme":"light"}'));
    expect(s.theme).toBe('light');
    expect(() => sanitizeJsonValue(JSON.parse('{"__proto__":1}'), { rejectForbiddenKeys: true })).toThrow();
  });
});

describe('inbound event guards', () => {
  it('accepts contract-shaped payloads', () => {
    expect(isValidEventPayload('tile.permission', { id: 'a', requestId: 7, kind: 'camera', origin: 'https://a' })).toBe(true);
    expect(
      isValidEventPayload('download.progress', { id: 'dl-1', url: 'u', file: 'f', received: 1, total: null, state: 'inProgress' }),
    ).toBe(true);
    expect(isValidEventPayload('tile.focusChanged', { id: null })).toBe(true);
  });

  it('rejects malformed payloads', () => {
    expect(isValidEventPayload('tile.permission', { id: 'a', requestId: '7', kind: 'camera', origin: 'x' })).toBe(false);
    expect(isValidEventPayload('tile.permission', { id: 'a', requestId: -1, kind: 'camera', origin: 'x' })).toBe(false);
    expect(isValidEventPayload('download.progress', { id: 'd', url: 'u', file: 'f', received: 1, total: 2, state: 'in_progress' })).toBe(false);
    expect(isValidEventPayload('tile.loadState', { id: 'a', state: 'loading', progress: 50 })).toBe(false);
    expect(isValidEventPayload('tile.contextMenu', { id: 'a', x: 1, y: 2, kind: 'evil' })).toBe(false);
    expect(isValidEventPayload('tile.title', null)).toBe(false);
    expect(isValidIncomingMessage({ kind: 'event', name: 'unknown.event', payload: {} })).toBe(false);
    expect(isValidIncomingMessage({ kind: 'result', id: '1', ok: true })).toBe(false);
  });

  it('IpcClient drops malformed events instead of calling listeners', () => {
    const listeners = new Set<(m: IncomingMessage) => void>();
    const transport: IpcTransport = {
      postMessage() {},
      subscribe(l) {
        listeners.add(l);
        return () => listeners.delete(l);
      },
    };
    const client = new IpcClient(transport);
    const seen: unknown[] = [];
    client.onEvent('tile.title', (p) => seen.push(p));
    const emit = (m: unknown) => listeners.forEach((l) => l(m as IncomingMessage));
    emit({ kind: 'event', name: 'tile.title', payload: { id: 'a', title: 42 } });
    emit({ kind: 'event', name: 'tile.title', payload: { id: 'a', title: 'ok' } });
    expect(seen).toEqual([{ id: 'a', title: 'ok' }]);
    client.dispose();
  });
});
