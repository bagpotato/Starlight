import { act, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { releaseHostSurfaces } from '../components/ErrorBoundary';
import { resizeCardInLayout, resolveSpaceLayout } from '../grid/layoutEngine';
import { getMockBackend, ipc } from '../ipc';
import { BrowserPanels } from '../overlay/BrowserPanels';
import { PERMISSION_ARMING_DELAY_MS, PermissionDialog } from '../overlay/PermissionDialog';
import { createSeedState, SEED_IDS } from '../store/seedData';
import {
  bindIpcListeners,
  computeCardOwners,
  isTileCreated,
  MAX_PERMISSION_QUEUE,
  normalizeCombo,
  reconcileTiles,
  resetStoreRuntimeForTests,
  runShortcut,
  useStarlightStore,
} from '../store/useStarlightStore';
import type { Card, WebCard } from '../types/model';
import { WidgetHost } from '../widgets/WidgetHost';

type CallSpy = { mock: { calls: unknown[][] }; mockClear(): void; mockRestore(): void };

function resetStore(hydrated = true): void {
  const seed = createSeedState();
  useStarlightStore.setState({
    hydrated,
    profiles: seed.profiles,
    spaces: seed.spaces,
    activeSpaceId: seed.activeSpaceId,
    cards: seed.cards,
    settings: seed.settings,
    history: seed.history,
    bookmarks: seed.bookmarks,
    downloads: seed.downloads,
    permissions: seed.permissions,
    webTiles: {},
    editMode: false,
    editOriginCardId: null,
    selectedCardIds: [],
    focusedCardId: null,
    keyboardFocusCardId: null,
    leftRailOpen: false,
    activeOverlay: null,
    contextMenu: null,
    permissionQueue: [],
    permissionRequest: null,
    toasts: [],
    past: [],
    future: [],
  });
}

function callsTo(spy: CallSpy, method: string): unknown[] {
  return spy.mock.calls.filter((c) => c[0] === method).map((c) => c[1]);
}

const store = () => useStarlightStore.getState();
const PRIVATE_SPACE = '99999999-9999-4999-8999-999999999999';

function addPrivateSpace(): void {
  useStarlightStore.setState((s) => {
    s.spaces.push({ id: PRIVATE_SPACE, profileId: SEED_IDS.profilePrivate, name: 'Priv', accent: '#000000', order: 9, layouts: { xl: [] } });
  });
}

/** Places a card directly in the private space (moving it there is blocked by A10). */
function putInPrivateSpace(cardId: string): void {
  useStarlightStore.setState((s) => {
    for (const sp of s.spaces) {
      for (const bp of Object.keys(sp.layouts) as Array<keyof typeof sp.layouts>) {
        sp.layouts[bp] = (sp.layouts[bp] ?? []).filter((it) => it.i !== cardId);
      }
    }
    s.spaces.find((sp) => sp.id === PRIVATE_SPACE)!.layouts.xl!.push({ i: cardId, x: 0, y: 0, w: 6, h: 4 });
  });
}

let callSpy: CallSpy;

beforeEach(() => {
  resetStoreRuntimeForTests();
  resetStore();
  callSpy = vi.spyOn(ipc, 'call') as unknown as CallSpy;
  bindIpcListeners();
});

afterEach(() => {
  callSpy.mockRestore();
  vi.useRealTimers();
});

describe('permission queue (C5)', () => {
  const req = (n: number, id: string = SEED_IDS.webMail) => ({ id, requestId: n, kind: 'camera', origin: `https://o${n}.example` });

  it('queues several requests, dedupes and answers with tile.permissionResponse (numeric id)', () => {
    store().enqueuePermissionRequest(req(1));
    store().enqueuePermissionRequest(req(2));
    store().enqueuePermissionRequest(req(1));
    expect(store().permissionQueue.map((p) => p.requestId)).toEqual([1, 2]);
    expect(store().permissionRequest?.requestId).toBe(1);

    store().respondPermission(1, true, false);
    expect(callsTo(callSpy, 'tile.permissionResponse')).toEqual([
      { id: SEED_IDS.webMail, requestId: 1, state: 'allow', remember: false },
    ]);
    expect(callsTo(callSpy, 'store.respondPermission')).toHaveLength(0);
    expect(store().permissionRequest?.requestId).toBe(2);
  });

  it('auto-denies when the queue is full or the tile is unknown', () => {
    for (let i = 0; i < MAX_PERMISSION_QUEUE + 2; i++) store().enqueuePermissionRequest(req(i));
    expect(store().permissionQueue).toHaveLength(MAX_PERMISSION_QUEUE);
    store().enqueuePermissionRequest(req(999, 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee'));
    const denies = callsTo(callSpy, 'tile.permissionResponse') as Array<{ state: string }>;
    expect(denies).toHaveLength(3);
    expect(denies.every((d) => d.state === 'deny')).toBe(true);
  });

  it('never auto-approves from stored records (the host remembers)', () => {
    getMockBackend()!.emitEvent('tile.permission', { id: SEED_IDS.webMail, requestId: 5, kind: 'notifications', origin: 'https://mail.google.com' });
    expect(store().permissionRequest?.requestId).toBe(5);
    expect(callsTo(callSpy, 'tile.permissionResponse')).toHaveLength(0);
  });

  it('does not remember decisions for private profiles', () => {
    addPrivateSpace();
    putInPrivateSpace(SEED_IDS.webMail);
    store().enqueuePermissionRequest(req(3));
    store().respondPermission(3, true, true);
    expect(callsTo(callSpy, 'tile.permissionResponse')[0]).toMatchObject({ remember: false });
  });

  it('denies pending requests when their card is closed', () => {
    act(() => store().setActiveSpace(SEED_IDS.spaceMain));
    reconcileTiles();
    expect(isTileCreated(SEED_IDS.webMail)).toBe(true);
    store().enqueuePermissionRequest(req(4));
    store().closeCard(SEED_IDS.webMail);
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.permissionResponse')).toEqual([
      { id: SEED_IDS.webMail, requestId: 4, state: 'deny', remember: false },
    ]);
    expect(callsTo(callSpy, 'tile.destroy')).toEqual([{ id: SEED_IDS.webMail }]);
    expect(store().permissionQueue).toHaveLength(0);
  });

  it('dialog: "recordar" off by default, buttons armed only after 500 ms, close = deny', () => {
    vi.useFakeTimers();
    store().enqueuePermissionRequest(req(6));
    render(<PermissionDialog />);
    const allow = screen.getByRole('button', { name: 'Permitir' });
    expect(allow).toBeDisabled();
    expect(screen.getByRole('checkbox')).not.toBeChecked();
    act(() => {
      vi.advanceTimersByTime(PERMISSION_ARMING_DELAY_MS - 10);
    });
    expect(allow).toBeDisabled();
    act(() => {
      vi.advanceTimersByTime(20);
    });
    expect(allow).toBeEnabled();
    act(() => screen.getByRole('button', { name: 'Cerrar y bloquear' }).click());
    expect(callsTo(callSpy, 'tile.permissionResponse')).toEqual([
      { id: SEED_IDS.webMail, requestId: 6, state: 'deny', remember: false },
    ]);
  });
});

describe('tile lifecycle & profile isolation (L7, S5)', () => {
  it('creates tiles with profileId/private and destroys them on undo/redo', () => {
    addPrivateSpace();
    store().setActiveSpace(PRIVATE_SPACE);
    const id = store().addWebCard('https://example.com/')!;
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.create')).toContainEqual({
      id,
      url: 'https://example.com/',
      profileId: SEED_IDS.profilePrivate,
      private: true,
    });
    // Private: no history entry.
    expect(store().history.some((h) => h.url === 'https://example.com/')).toBe(false);

    store().undo();
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.destroy')).toContainEqual({ id });

    callSpy.mockClear();
    store().redo();
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.create')).toContainEqual({
      id,
      url: 'https://example.com/',
      profileId: SEED_IDS.profilePrivate,
      private: true,
    });
  });

  it('deleteSpace removes its cards and destroys their tiles', () => {
    store().setActiveSpace(SEED_IDS.spaceWork);
    reconcileTiles();
    expect(isTileCreated(SEED_IDS.webGithub)).toBe(true);
    store().deleteSpace(SEED_IDS.spaceWork);
    reconcileTiles();
    expect(store().cards[SEED_IDS.webGithub]).toBeUndefined();
    expect(store().cards[SEED_IDS.notas]).toBeUndefined(); // group child
    expect(callsTo(callSpy, 'tile.destroy')).toContainEqual({ id: SEED_IDS.webGithub });
  });

  it('does not create tiles for suspended cards and never creates twice', () => {
    useStarlightStore.setState((s) => {
      (s.cards[SEED_IDS.webMail] as WebCard).suspended = true;
    });
    reconcileTiles();
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.create')).toHaveLength(0);
    store().resumeCard(SEED_IDS.webMail);
    reconcileTiles();
    reconcileTiles();
    expect(callsTo(callSpy, 'tile.create')).toHaveLength(1);
  });
});

describe('navigation policy in the store (S1)', () => {
  it('blocks non-http URLs from links, bookmarks and newWindow', () => {
    const before = Object.keys(store().cards).length;
    expect(store().addWebCard('javascript:alert(1)')).toBeNull();
    expect(store().addWebCard('file:///C:/Windows')).toBeNull();
    expect(store().addBookmark('edge://settings', 'x')).toBeNull();
    getMockBackend()!.emitEvent('tile.newWindow', { openerId: SEED_IDS.webMail, url: 'data:text/html,x', profileId: null, private: false });
    expect(Object.keys(store().cards)).toHaveLength(before);
  });

  it('resolves typed input with the configured search engine', () => {
    store().updateSettings({ searchEngine: 'https://duckduckgo.com/?q={searchTerms}' });
    const id = store().addWebCard('hola mundo', { typed: true })!;
    expect((store().cards[id] as WebCard).url).toBe('https://duckduckgo.com/?q=hola%20mundo');
    const id2 = store().addWebCard('localhost:3000', { typed: true })!;
    expect((store().cards[id2] as WebCard).url).toBe('http://localhost:3000/');
  });

  it('tile.newWindow opens in the opener space/profile and is rate limited', () => {
    addPrivateSpace();
    putInPrivateSpace(SEED_IDS.webMail);
    store().setActiveSpace(SEED_IDS.spaceWork);
    getMockBackend()!.emitEvent('tile.newWindow', { openerId: SEED_IDS.webMail, url: 'https://popup.example/', profileId: SEED_IDS.profilePrivate, private: true });
    const owners = computeCardOwners(store());
    const popup = Object.values(store().cards).find((c) => c.kind === 'web' && c.url === 'https://popup.example/')!;
    expect(owners.get(popup.id)).toBe(PRIVATE_SPACE);
    for (let i = 0; i < 10; i++) {
      getMockBackend()!.emitEvent('tile.newWindow', { openerId: SEED_IDS.webMail, url: `https://p${i}.example/`, profileId: SEED_IDS.profilePrivate, private: true });
    }
    const popups = Object.values(store().cards).filter((c) => c.kind === 'web' && /popup|p\d\.example/.test(c.url));
    expect(popups.length).toBeLessThanOrEqual(4);
  });

  it('tile.url with an unsafe URL does not overwrite the persisted card URL', () => {
    getMockBackend()!.emitEvent('tile.url', { id: SEED_IDS.webMail, url: 'data:text/html,evil' });
    expect((store().cards[SEED_IDS.webMail] as WebCard).url).toMatch(/^https:/);
  });
});

describe('logic regressions', () => {
  it('L6: reordering spaces actually swaps them', () => {
    store().moveSpace(SEED_IDS.spaceWork, -1);
    const order = [...store().spaces].sort((a, b) => a.order - b.order).map((s) => s.id);
    expect(order.slice(0, 2)).toEqual([SEED_IDS.spaceWork, SEED_IDS.spaceMain]);
  });

  it('L8: nothing is persisted before hydration', () => {
    vi.useFakeTimers();
    resetStore(false);
    store().togglePinCard(SEED_IDS.webMail);
    vi.advanceTimersByTime(1000);
    expect(callsTo(callSpy, 'store.saveState')).toHaveLength(0);
  });

  it('L10: closing a group clears child references; moving a child out removes it from the group', () => {
    store().setActiveSpace(SEED_IDS.spaceWork);
    store().setKeyboardFocusCard(SEED_IDS.notas);
    store().setSelectedCards([SEED_IDS.reloj]);
    store().moveCardToSpace(SEED_IDS.reloj, SEED_IDS.spaceMain);
    const group = store().cards[SEED_IDS.groupRef] as Extract<Card, { kind: 'group' }>;
    expect(group.childLayout.map((c) => c.i)).toEqual([SEED_IDS.notas]);
    store().closeCard(SEED_IDS.groupRef);
    expect(store().cards[SEED_IDS.notas]).toBeUndefined();
    expect(store().keyboardFocusCardId).toBeNull();
    expect(store().cards[SEED_IDS.reloj]).toBeDefined();
  });

  it('L12: focusing a group child does not enter a phantom focus mode', () => {
    store().setActiveSpace(SEED_IDS.spaceWork);
    store().setFocusedCard(SEED_IDS.notas);
    expect(store().focusedCardId).toBeNull();
  });

  it('L9: shortcuts honour remapping, Ctrl+T opens the palette, Esc cascades', () => {
    expect(normalizeCombo('shift+ctrl+z')).toBe('Ctrl+Shift+Z');
    store().updateSettings({ shortcuts: { ...store().settings.shortcuts, commandPalette: 'Ctrl+P' } });
    expect(runShortcut('Ctrl+P')).toBe(true);
    expect(store().activeOverlay).toBe('palette');
    expect(runShortcut('Esc')).toBe(true);
    expect(store().activeOverlay).toBeNull();
    expect(runShortcut('Ctrl+K')).toBe(false);
    runShortcut('Ctrl+T');
    expect(store().activeOverlay).toBe('palette');
    expect(Object.values(store().cards).filter((c) => c.kind === 'web')).toHaveLength(3);
  });

  it('L4: focus mode is reported to the host', async () => {
    resetStoreRuntimeForTests();
    await act(async () => {
      await store().hydrate();
    });
    callSpy.mockClear();
    store().setFocusedCard(SEED_IDS.webMail);
    expect(callsTo(callSpy, 'shell.setFocusMode')).toContainEqual(
      expect.objectContaining({ on: true, id: SEED_IDS.webMail }),
    );
    store().setFocusedCard(null);
    expect(callsTo(callSpy, 'shell.setFocusMode')).toContainEqual(
      expect.objectContaining({ on: false, id: SEED_IDS.webMail }),
    );
  });

  it('closing the tour by any means marks it completed', () => {
    store().updateSettings({ tourCompleted: false });
    store().setActiveOverlay('tour');
    store().setActiveOverlay(null);
    expect(store().settings.tourCompleted).toBe(true);
  });

  it('S4/prototype: updateWidgetSettings and updateCard ignore forbidden keys', () => {
    store().updateWidgetSettings(SEED_IDS.notas, JSON.parse('{"__proto__":{"polluted":1},"text":"ok"}'));
    const card = store().cards[SEED_IDS.notas] as Extract<Card, { kind: 'widget' }>;
    expect(card.instanceSettings.text).toBe('ok');
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    store().updateCard(SEED_IDS.notas, { cardTint: 'red;background:url(x)' } as never);
    expect(store().cards[SEED_IDS.notas]!.cardTint).toBeUndefined();
  });

  it('layout: cards on the right edge can grow and orphan items are filtered', () => {
    const layout = [{ i: 'a', x: 8, y: 0, w: 4, h: 3 }];
    const out = resizeCardInLayout(layout, 'a', 8, 3, 12);
    expect(out[0]).toMatchObject({ x: 4, w: 8 });
    const space = { ...createSeedState().spaces[0]!, layouts: { xl: [{ i: 'ghost', x: 0, y: 0, w: 2, h: 2 }] } };
    expect(resolveSpaceLayout(space, 'xl', {})).toEqual([]);
  });
});

describe('downloads & widgets & error boundary', () => {
  it('C6: download panel renders inProgress with unknown total without crashing', () => {
    getMockBackend()!.emitEvent('download.progress', {
      id: 'dl-x',
      url: 'https://e/x',
      file: 'x.bin',
      received: 1024,
      total: null,
      state: 'inProgress',
    });
    useStarlightStore.setState({ activeOverlay: 'downloads' });
    render(<BrowserPanels />);
    expect(screen.getByText('x.bin')).toBeInTheDocument();
    expect(screen.getByText('En curso')).toBeInTheDocument();
    expect(screen.getByText(/tamaño desconocido/)).toBeInTheDocument();
  });

  it('WidgetHost does not resolve prototype keys as built-in widgets and sandboxes the placeholder', () => {
    const { container } = render(
      <WidgetHost card={{ id: 'x', kind: 'widget', widgetId: 'constructor', instanceSettings: {} }} onUpdateSettings={() => {}} />,
    );
    const frame = container.querySelector('iframe')!;
    // Not a built-in: a packaged widget, scripts only, never same-origin.
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('src')).toBe('starlight-widget://constructor/');
    expect(frame.hasAttribute('srcdoc')).toBe(false);
  });

  it('ErrorBoundary releases hit regions (overlay) and tiles (base)', () => {
    const regions = vi.spyOn(ipc, 'sendHitRegions');
    const frame = vi.spyOn(ipc, 'sendFrame');
    releaseHostSurfaces('overlay');
    releaseHostSurfaces('base');
    expect(regions).toHaveBeenCalledWith([]);
    expect(frame).toHaveBeenCalledWith([]);
  });
});
