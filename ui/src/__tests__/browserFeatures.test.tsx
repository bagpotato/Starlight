import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getMockBackend, ipc } from '../ipc';
import { BrowserPanels } from '../overlay/BrowserPanels';
import { OverlayRoot } from '../overlay/OverlayRoot';
import { clearParams } from '../overlay/ProfilesSettings';
import { SettingsSheet } from '../overlay/SettingsSheet';
import { createSeedState, SEED_IDS } from '../store/seedData';
import {
  BROWSER_COMBOS,
  bindIpcListeners,
  comboFromKeyboardEvent,
  handleEscape,
  nextZoom,
  persistableState,
  reconcileTiles,
  reservedCombos,
  resetStoreRuntimeForTests,
  runShortcut,
  useStarlightStore,
} from '../store/useStarlightStore';
import { DEFAULT_PROFILE_ID, type Card, type WebCard } from '../types/model';

type CallSpy = { mock: { calls: unknown[][] }; mockClear(): void; mockRestore(): void };
const store = () => useStarlightStore.getState();
const callsTo = (spy: CallSpy, method: string) => spy.mock.calls.filter((c) => c[0] === method).map((c) => c[1]);

function resetStore(): void {
  const seed = createSeedState();
  useStarlightStore.setState({
    hydrated: true,
    profiles: seed.profiles,
    spaces: seed.spaces,
    activeSpaceId: seed.activeSpaceId,
    cards: seed.cards,
    settings: seed.settings,
    history: [],
    bookmarks: seed.bookmarks,
    downloads: [],
    permissions: [],
    webTiles: {},
    editMode: false,
    selectedCardIds: [],
    focusedCardId: null,
    keyboardFocusCardId: null,
    activeOverlay: null,
    findCardId: null,
    contextMenu: null,
    permissionQueue: [],
    permissionRequest: null,
    toasts: [],
    past: [],
    future: [],
  });
}

function firstWebCard(): WebCard {
  const card = Object.values(store().cards).find((c): c is WebCard => c.kind === 'web');
  if (!card) throw new Error('seed has a web card');
  return card;
}

let spy: CallSpy;
beforeEach(() => {
  resetStoreRuntimeForTests();
  resetStore();
  spy = vi.spyOn(ipc, 'call') as unknown as CallSpy;
  bindIpcListeners();
});
afterEach(() => {
  spy.mockRestore();
  vi.useRealTimers();
});

describe('find in page and zoom keyboard handling (PLAN §7)', () => {
  it('maps keyboard events to canonical combos the host also reserves', () => {
    const ev = (key: string, mods: Partial<KeyboardEvent> = {}) =>
      comboFromKeyboardEvent({ key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });
    expect(ev('f', { ctrlKey: true })).toBe('Ctrl+F');
    expect(ev('+', { ctrlKey: true })).toBe('Ctrl+Plus');
    expect(ev('=', { ctrlKey: true })).toBe('Ctrl+Plus');
    expect(ev('+', { ctrlKey: true, shiftKey: true })).toBe('Ctrl+Plus');
    expect(ev('-', { ctrlKey: true })).toBe('Ctrl+Minus');
    expect(ev('0', { ctrlKey: true })).toBe('Ctrl+0');
    expect(ev('F12')).toBe('F12');
    const combos = reservedCombos(store().settings.shortcuts);
    for (const c of BROWSER_COMBOS) expect(combos).toContain(c);
    expect(combos).toContain('Ctrl+B');
    expect(combos).not.toContain('Ctrl+Z'); // undo inside a page stays the page's
    expect(combos.length).toBeLessThanOrEqual(32);
  });

  it('Ctrl+F opens the find bar on the focused web card; Esc stops the search and closes it', () => {
    const card = firstWebCard();
    expect(runShortcut('Ctrl+F')).toBe(true);
    expect(store().activeOverlay).toBeNull(); // no web card focused: nothing to search
    act(() => store().setKeyboardFocusCard(card.id));
    expect(runShortcut('Ctrl+F')).toBe(true);
    expect(store().activeOverlay).toBe('find');
    expect(store().findCardId).toBe(card.id);
    expect(handleEscape()).toBe(true);
    expect(store().activeOverlay).toBeNull();
    expect(store().findCardId).toBeNull();
    expect(callsTo(spy, 'tile.find')).toContainEqual({ id: card.id, query: '' });
  });

  it('Ctrl+Plus/Minus/0 zoom the card in Chromium steps and remember the site (never in private spaces)', () => {
    const card = firstWebCard();
    act(() => store().setKeyboardFocusCard(card.id));
    runShortcut('Ctrl+Plus');
    runShortcut('Ctrl+Plus');
    expect((store().cards[card.id] as WebCard).zoom).toBe(1.25);
    const host = new URL(card.url).hostname.toLowerCase();
    expect(store().settings.siteZoom[host]).toBe(1.25);
    expect(callsTo(spy, 'tile.setZoom').at(-1)).toEqual({ id: card.id, factor: 1.25 });
    runShortcut('Ctrl+Minus');
    expect((store().cards[card.id] as WebCard).zoom).toBe(1.1);
    runShortcut('Ctrl+0');
    expect((store().cards[card.id] as WebCard).zoom).toBeUndefined();
    expect(store().settings.siteZoom[host]).toBeUndefined();
    expect(nextZoom(5, 'in')).toBe(5);
    expect(nextZoom(0.25, 'out')).toBe(0.25);

    // A navigation to a remembered site applies its zoom.
    act(() => store().zoomCard(card.id, 'in')); // 110 % for this host
    getMockBackend()?.emitEvent('tile.url', { id: card.id, url: 'https://otro.example/' });
    expect((store().cards[card.id] as WebCard).zoom).toBeUndefined();
    getMockBackend()?.emitEvent('tile.url', { id: card.id, url: card.url });
    expect((store().cards[card.id] as WebCard).zoom).toBe(1.1);

    // Private spaces: the card zooms, the site is not remembered.
    const priv = store().addSpace(null, null, true);
    act(() => store().setActiveSpace(priv));
    const id = store().addWebCard('https://secreto.example/', { spaceId: priv })!;
    act(() => store().setKeyboardFocusCard(id));
    runShortcut('Ctrl+Plus');
    expect((store().cards[id] as WebCard).zoom).toBe(1.1);
    expect(store().settings.siteZoom['secreto.example']).toBeUndefined();
  });

  it('Ctrl+P prints and F12 opens DevTools only for the focused web tile', () => {
    expect(runShortcut('F12')).toBe(false); // nothing focused: never the UI's own devtools
    const card = firstWebCard();
    act(() => store().setKeyboardFocusCard(card.id));
    expect(runShortcut('Ctrl+P')).toBe(true);
    expect(runShortcut('F12')).toBe(true);
    expect(callsTo(spy, 'tile.print')).toEqual([{ id: card.id }]);
    expect(callsTo(spy, 'tile.devtools')).toEqual([{ id: card.id }]);
    // From inside a page the host forwards the reserved combo.
    getMockBackend()?.emitEvent('shell.keys', { combo: 'Ctrl+Minus' });
    expect((store().cards[card.id] as WebCard).zoom).toBe(0.9);
  });
});

describe('private spaces (PLAN §5)', () => {
  it('are never written to disk: spaces, cards, profiles and downloads stay in memory', async () => {
    vi.useFakeTimers();
    const privId = store().addSpace('Banco', null, true);
    const cardId = store().addWebCard('https://banco.example/', { spaceId: privId })!;
    getMockBackend()?.emitEvent('download.progress', {
      id: 'dl-priv',
      url: 'https://banco.example/extracto.pdf',
      file: 'C:\\extracto.pdf',
      received: 1,
      total: 2,
      state: 'completed',
      tileId: cardId,
    });
    expect(store().downloads.some((d) => d.id === 'dl-priv')).toBe(true);
    const disk = persistableState(store());
    const text = JSON.stringify(disk);
    expect(text).not.toContain('banco.example');
    expect(text).not.toContain(privId);
    expect(disk.profiles.every((p) => !p.private)).toBe(true);
    expect(disk.activeSpaceId).not.toBe(privId);
    // The debounced save sends exactly that.
    await act(async () => {
      vi.advanceTimersByTime(500);
    });
    const saved = callsTo(spy, 'store.saveState').at(-1) as { state: unknown };
    expect(JSON.stringify(saved.state)).not.toContain('banco.example');
    // Nor is it exported.
    const { buildExportBundle } = await import('../store/exportBundle');
    expect(JSON.stringify(buildExportBundle(store()))).not.toContain('banco.example');
  });

  it('each private space has its own InPrivate profile; closing one wipes it and only it', () => {
    const a = store().addSpace('A', null, true);
    const b = store().addSpace('B', null, true);
    const pa = store().spaces.find((s) => s.id === a)!.profileId;
    const pb = store().spaces.find((s) => s.id === b)!.profileId;
    expect(pa).not.toBe(pb);
    store().addWebCard('https://a.example/', { spaceId: a });
    store().closePrivateSpace(a);
    expect(store().spaces.some((s) => s.id === a)).toBe(false);
    expect(store().profiles.some((p) => p.id === pa)).toBe(false);
    expect(store().profiles.some((p) => p.id === pb)).toBe(true);
    expect(Object.values(store().cards).some((c) => c.kind === 'web' && c.url === 'https://a.example/')).toBe(false);
    expect(store().past).toHaveLength(0); // undo can never resurrect it
    // Normal spaces are never "closed" this way.
    const normal = store().spaces.find((s) => s.profileId === DEFAULT_PROFILE_ID)!;
    store().closePrivateSpace(normal.id);
    expect(store().spaces.some((s) => s.id === normal.id)).toBe(true);
  });
});

describe('profiles (Settings → Perfiles)', () => {
  it('deleting a profile removes its spaces and asks the host to wipe its data; default cannot be deleted', async () => {
    const pid = '33333333-3333-4333-8333-333333333333';
    store().addProfile({ id: pid, name: 'Trabajo', private: false });
    const sid = store().addSpace('Oficina', null, false, null, pid);
    expect(store().spaces.find((s) => s.id === sid)!.profileId).toBe(pid);
    store().addWebCard('https://intranet.example/', { spaceId: sid });
    store().removeProfile(DEFAULT_PROFILE_ID);
    expect(store().profiles.some((p) => p.id === DEFAULT_PROFILE_ID)).toBe(true);
    store().removeProfile(pid);
    await act(async () => {
      await Promise.resolve();
    });
    expect(store().profiles.some((p) => p.id === pid)).toBe(false);
    expect(store().spaces.some((s) => s.profileId === pid)).toBe(false);
    expect(callsTo(spy, 'profiles.delete')).toEqual([{ id: pid }]);
    expect(getMockBackend()?.deletedProfiles).toContain(pid);
  });

  it('a space can be created in a chosen profile (private profiles are not selectable)', () => {
    const sid = store().addSpace('X', null, false, null, SEED_IDS.profilePrivate);
    expect(store().spaces.find((s) => s.id === sid)!.profileId).toBe(DEFAULT_PROFILE_ID);
  });

  it('clear browsing data builds the host request for the range', () => {
    const now = 1_000_000_000;
    expect(clearParams('p', { range: 'hour', history: true, cookies: true, cache: false, downloads: false, permissions: false }, now)).toEqual({
      profileId: 'p',
      from: now - 3_600_000,
      to: now,
      history: true,
      cookies: true,
      cache: false,
      downloads: false,
      permissions: false,
    });
    const all = clearParams('p', { range: 'all', history: false, cookies: false, cache: true, downloads: true, permissions: true }, now);
    expect('from' in all).toBe(false);
    store().addHistory('https://viejo.example/', 'v');
    useStarlightStore.setState((s) => {
      s.history[0]!.visitedAt = now - 10 * 3_600_000;
    });
    store().addHistory('https://nuevo.example/', 'n');
    store().clearLocalBrowsingData({ profileId: DEFAULT_PROFILE_ID, from: Date.now() - 3_600_000, to: Date.now() + 1, history: true });
    expect(store().history.map((h) => h.url)).toEqual(['https://viejo.example/']);
  });
});

describe('audit regressions (A10, M15, M16, M18, B16)', () => {
  it('A10: deleteSpace on a private space closes it without undo history and SettingsSheet labels it clearly', () => {
    const privId = store().addSpace('Secreto', null, true);
    store().addWebCard('https://secreto.example/', { spaceId: privId });
    useStarlightStore.setState({ activeOverlay: 'settings', settingsTab: 'espacios', activeSpaceId: privId });

    render(<SettingsSheet />);
    const btn = screen.getByRole('button', { name: 'Cerrar espacio privado' });
    expect(btn).toBeEnabled();
    fireEvent.click(btn);

    expect(store().spaces.some((s) => s.id === privId)).toBe(false);
    expect(store().past).toHaveLength(0);

    // Calling deleteSpace directly on a private space also delegates without undo.
    const priv2 = store().addSpace('Secreto 2', null, true);
    store().deleteSpace(priv2);
    expect(store().spaces.some((s) => s.id === priv2)).toBe(false);
    expect(store().past).toHaveLength(0);
  });

  it('A10 + M16 + B16: blocks moving across privacy boundaries, detaches group children on moveSelectedToSpace, drops orphan cards and isolates private downloads per profile', () => {
    const privA = store().addSpace('Priv A', null, true);
    const privB = store().addSpace('Priv B', null, true);
    const privCard = store().addWebCard('https://priv-a.example/', { spaceId: privA })!;
    store().moveCardToSpace(privCard, SEED_IDS.spaceMain);
    store().moveCardToSpace(privCard, privB);
    expect(store().spaces.find((s) => s.id === privA)!.layouts.xl?.some((it) => it.i === privCard)).toBe(true);

    // moveSelectedToSpace detaches group child from childLayout and never crosses private/normal.
    store().setActiveSpace(SEED_IDS.spaceWork);
    store().setSelectedCards([SEED_IDS.notas, privCard]);
    store().moveSelectedToSpace(SEED_IDS.spaceMain);
    const group = store().cards[SEED_IDS.groupRef] as Extract<Card, { kind: 'group' }>;
    expect(group.childLayout.some((c) => c.i === SEED_IDS.notas)).toBe(false);
    expect(store().spaces.find((s) => s.id === SEED_IDS.spaceMain)!.layouts.xl?.some((it) => it.i === SEED_IDS.notas)).toBe(true);
    expect(store().spaces.find((s) => s.id === SEED_IDS.spaceMain)!.layouts.xl?.some((it) => it.i === privCard)).toBe(false);

    // Orphan cards (no space owner) are never persisted.
    useStarlightStore.setState((s) => {
      s.cards['orphan-1'] = { id: 'orphan-1', kind: 'web', url: 'https://orphan.example/' };
    });
    expect(persistableState(store()).cards['orphan-1']).toBeUndefined();

    // Two concurrent private spaces track downloads separately.
    const cardB = store().addWebCard('https://priv-b.example/', { spaceId: privB })!;
    getMockBackend()?.emitEvent('download.progress', {
      id: 'dl-a',
      url: 'https://priv-a.example/a.pdf',
      file: 'a.pdf',
      received: 1,
      total: 1,
      state: 'completed',
      tileId: privCard,
    });
    getMockBackend()?.emitEvent('download.progress', {
      id: 'dl-b',
      url: 'https://priv-b.example/b.pdf',
      file: 'b.pdf',
      received: 1,
      total: 1,
      state: 'completed',
      tileId: cardB,
    });
    store().closePrivateSpace(privA);
    expect(store().downloads.some((d) => d.id === 'dl-a')).toBe(false);
    expect(store().downloads.some((d) => d.id === 'dl-b')).toBe(true);
    expect(persistableState(store()).downloads.some((d) => d.id === 'dl-b')).toBe(false);
  });

  it('M15: siteZoom is never read or applied in private spaces', () => {
    store().updateSettings({ siteZoom: { 'bank.example': 1.5 } });
    const privId = store().addSpace('Priv', null, true);
    store().setActiveSpace(privId);
    const id = store().addWebCard('https://bank.example/', { spaceId: privId })!;
    reconcileTiles();
    expect(callsTo(spy, 'tile.setZoom')).toHaveLength(0);

    getMockBackend()?.emitEvent('tile.url', { id, url: 'https://bank.example/login' });
    expect((store().cards[id] as WebCard).zoom).toBeUndefined();
    expect(callsTo(spy, 'tile.setZoom')).toHaveLength(0);
  });

  it('M18: OverlayRoot Escape calls closeFind and undo/redo clear stale find/edit/context references', () => {
    useStarlightStore.setState({
      activeOverlay: 'find',
      findCardId: SEED_IDS.webMail,
    });
    render(<OverlayRoot standalone />);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(store().activeOverlay).toBeNull();
    expect(store().findCardId).toBeNull();
    expect(callsTo(spy, 'tile.find')).toContainEqual({ id: SEED_IDS.webMail, query: '' });

    // Create a card, point find/edit/contextMenu to it, undo -> all cleared.
    const added = store().addWebCard('https://temp.example/')!;
    useStarlightStore.setState({
      findCardId: added,
      editOriginCardId: added,
      contextMenu: { id: added, x: 10, y: 10, kind: 'page' },
    });
    store().undo();
    expect(store().findCardId).toBeNull();
    expect(store().editOriginCardId).toBeNull();
    expect(store().contextMenu).toBeNull();
  });

  it('B16: BrowserPanels rejects invalid non-URL bookmark input instead of saving a Google search', () => {
    const beforeCount = store().bookmarks.length;
    useStarlightStore.setState({ activeOverlay: 'bookmarks' });
    render(<BrowserPanels />);
    fireEvent.click(screen.getByRole('button', { name: /Nuevo|Añadir/i }));
    fireEvent.change(screen.getByLabelText('Dirección URL del marcador'), { target: { value: 'texto cualquiera sin url' } });
    fireEvent.click(screen.getByRole('button', { name: 'Guardar' }));
    expect(store().bookmarks).toHaveLength(beforeCount);
    expect(store().toasts.at(-1)?.message).toContain('dirección web válida');
  });
});
