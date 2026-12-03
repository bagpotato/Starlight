/**
 * C4: overlay.html is not an authority. This file runs in its own module
 * graph (vitest isolates test files), so switching the store role here does
 * not affect the base-role tests.
 */
import { act, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { GridCanvas } from '../grid/GridCanvas';
import { getMockBackend, ipc } from '../ipc';
import { useDialogFocus } from '../overlay/useDialogFocus';
import { createSeedState, SEED_IDS } from '../store/seedData';
import {
  applySyncSnapshot,
  bindIpcListeners,
  configureStoreRole,
  INTENT_CHANNEL,
  useStarlightStore,
} from '../store/useStarlightStore';
import type { TileGeometry } from '../types/contracts';

const store = () => useStarlightStore.getState();

beforeAll(() => {
  configureStoreRole('overlay');
  bindIpcListeners();
  const seed = createSeedState();
  useStarlightStore.setState({ hydrated: true, ...seed, permissionQueue: [], permissionRequest: null, toasts: [] });
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('overlay role (C4)', () => {
  it('sends mutations to base as intents instead of applying them', () => {
    const call = vi.spyOn(ipc, 'call');
    const before = Object.keys(store().cards).length;
    store().addWebCard('https://example.com/', { typed: true });
    store().undo();
    store().respondPermission(7, true, false);
    expect(Object.keys(store().cards)).toHaveLength(before);
    const intents = call.mock.calls
      .filter((c) => c[0] === 'store.broadcast' && (c[1] as { channel: string }).channel === INTENT_CHANNEL)
      .map((c) => ((c[1] as { payload: { data: { action: string } } }).payload.data.action));
    expect(intents).toEqual(['addWebCard', 'undo', 'respondPermission']);
    expect(call.mock.calls.some((c) => c[0] === 'store.saveState' || c[0] === 'tile.create')).toBe(false);
  });

  it('ignores host events (base handles them once)', () => {
    const call = vi.spyOn(ipc, 'call');
    const before = Object.keys(store().cards).length;
    const mock = getMockBackend()!;
    mock.emitEvent('tile.newWindow', { openerId: SEED_IDS.webMail, url: 'https://popup.example/', profileId: null, private: false });
    mock.emitEvent('tile.permission', { id: SEED_IDS.webMail, requestId: 1, kind: 'camera', origin: 'https://x' });
    mock.emitEvent('shell.keys', { combo: 'Ctrl+T' });
    mock.emitEvent('tile.crashed', { id: SEED_IDS.webMail, reason: 'renderProcessExited' });
    expect(Object.keys(store().cards)).toHaveLength(before);
    expect(store().permissionQueue).toHaveLength(0);
    expect(store().toasts).toHaveLength(0);
    expect(call).not.toHaveBeenCalled();
  });

  it('applies validated state:sync snapshots from base', () => {
    const seed = createSeedState();
    seed.spaces[0]!.name = 'Desde base';
    const ok = applySyncSnapshot({
      persisted: seed,
      ui: {
        permissionQueue: [{ id: SEED_IDS.webMail, requestId: 3, kind: 'camera', origin: 'https://a' }, { requestId: 'x' }],
        toasts: [{ id: 't', message: 'hola', createdAt: 1, actionType: 'evil' }],
        focusedCardId: 'not-a-card',
      },
    });
    expect(ok).toBe(true);
    expect(store().spaces[0]!.name).toBe('Desde base');
    expect(store().permissionRequest?.requestId).toBe(3);
    expect(store().permissionQueue).toHaveLength(1);
    expect(store().toasts[0]!.actionType).toBeUndefined();
    expect(store().focusedCardId).toBeNull();
    expect(applySyncSnapshot({ persisted: { spaces: [] } })).toBe(false);
  });

  it('never injects userCss in the overlay document (S4)', () => {
    const seed = createSeedState();
    seed.settings.userCss = '.sl-permission-card { display: none }';
    applySyncSnapshot({ persisted: seed, ui: {} });
    expect(document.getElementById('sl-user-css')).toBeNull();
  });
});

describe('GridCanvas frames (C8)', () => {
  it('sends an empty frame on first render of a space without web tiles and on unmount; scale is always 1', () => {
    vi.useFakeTimers();
    const frames: TileGeometry[][] = [];
    const seed = createSeedState();
    const space = seed.spaces[0]!;
    const { unmount } = render(
      <GridCanvas
        space={space}
        cards={seed.cards}
        density="comfortable"
        cardRadius={18}
        editMode={false}
        editOriginCardId={null}
        selectedCardIds={[]}
        focusedCardId={null}
        keyboardFocusCardId={null}
        onLayoutChange={() => {}}
        onEnterEditMode={() => {}}
        onExitEditMode={() => {}}
        onSelectCards={() => {}}
        onToggleSelectCard={() => {}}
        onKeyboardFocusCard={() => {}}
        onFocusCard={() => {}}
        onSendFrame={(tiles) => frames.push(tiles)}
        renderCard={(ctx) => <div ref={ctx.registerContentEl}>{ctx.card.id}</div>}
      />,
    );
    act(() => {
      vi.advanceTimersByTime(50);
    });
    expect(frames.length).toBeGreaterThan(0);
    expect(frames.flat().every((t) => t.scale === 1)).toBe(true);
    unmount();
    expect(frames.at(-1)).toEqual([]);
    vi.useRealTimers();
  });
});

describe('useDialogFocus (M19)', () => {
  function DialogHarness() {
    const [open, setOpen] = useState(false);
    const ref = useDialogFocus<HTMLDivElement>();
    return (
      <div>
        <button type="button" onClick={() => setOpen(true)}>
          Abrir diálogo
        </button>
        {open ? (
          <div ref={ref} role="dialog" aria-modal="true">
            <button type="button">Primero</button>
            <button type="button" onClick={() => setOpen(false)}>
              Último
            </button>
          </div>
        ) : null}
      </div>
    );
  }

  it('moves focus into the dialog, wraps Tab/Shift+Tab, and restores previous focus on close', async () => {
    render(<DialogHarness />);
    const trigger = screen.getByRole('button', { name: 'Abrir diálogo' });
    trigger.focus();
    expect(document.activeElement).toBe(trigger);

    fireEvent.click(trigger);
    await act(async () => {
      await Promise.resolve();
    });
    const first = screen.getByRole('button', { name: 'Primero' });
    const last = screen.getByRole('button', { name: 'Último' });
    const dialog = screen.getByRole('dialog');
    expect(document.activeElement).toBe(first);

    // Shift+Tab from first wraps to last.
    fireEvent.keyDown(dialog, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(last);

    // Tab from last wraps to first.
    fireEvent.keyDown(dialog, { key: 'Tab' });
    expect(document.activeElement).toBe(first);

    // Closing restores focus to trigger.
    fireEvent.click(last);
    expect(document.activeElement).toBe(trigger);
  });
});
