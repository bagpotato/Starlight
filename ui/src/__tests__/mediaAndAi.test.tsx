import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AiPanel } from '../base/AiPanel';
import { IpcClient } from '../ipc/client';
import type { IpcTransport } from '../ipc/mockBackend';
import type { IncomingMessage, OutgoingMessage, TileGeometry } from '../types/contracts';
import { DEFAULT_PROFILE_ID, type Card, type Space, type WebTileRuntimeState } from '../types/model';
import { listMediaSources, nextMediaSource, pickMediaSource, spaceIdForCard } from '../base/mediaSources';
import { AI_PANEL_TILE_ID, aiPanelWidth, readAiProvider, writeAiProvider } from '../base/aiAssistant';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import { TitleMediaControl } from '../base/TitleMediaControl';

function tile(id: string, title: string, playing: boolean, muted = false): WebTileRuntimeState {
  return {
    id,
    url: `https://${id}.example`,
    title,
    loading: false,
    loadProgress: 1,
    canBack: false,
    canForward: false,
    audioPlaying: playing,
    muted,
    security: 'secure',
  };
}

const card = (id: string) => ({ kind: 'web', id, url: `https://${id}.example` }) as unknown as Card;

const geo = (id: string): TileGeometry => ({
  id,
  rect: { x: 0, y: 0, w: 100, h: 100 },
  radius: 8,
  scale: 1,
  z: 10,
  visible: true,
  live: true,
  resizing: false,
});

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

describe('mediaSources', () => {
  const tiles = { a: tile('a', 'Radio', false), b: tile('b', 'YouTube', true), c: tile('c', 'Docs', false) };
  const cards = { a: card('a'), b: card('b'), c: card('c') };

  it('lists playing pages first and keeps the last paused one', () => {
    expect(listMediaSources(tiles, cards, null).map((s) => s.id)).toEqual(['b']);
    expect(listMediaSources(tiles, cards, 'a').map((s) => s.id)).toEqual(['b', 'a']);
    // A page whose card was closed is never listed.
    expect(listMediaSources(tiles, { a: cards.a }, 'a').map((s) => s.id)).toEqual(['a']);
  });

  it('picks and cycles sources', () => {
    const sources = listMediaSources(tiles, cards, 'a');
    expect(pickMediaSource(sources, 'a')?.id).toBe('a');
    expect(pickMediaSource(sources, 'zz')?.id).toBe('b');
    expect(nextMediaSource(sources, 'b')?.id).toBe('a');
    expect(nextMediaSource(sources, 'a')?.id).toBe('b');
    expect(pickMediaSource([], null)).toBeNull();
  });

  it('finds the space that holds a card', () => {
    const spaces = [
      { id: 's1', layouts: { lg: [{ i: 'x' }] } },
      { id: 's2', layouts: { lg: [{ i: 'b' }] } },
    ] as unknown as Space[];
    expect(spaceIdForCard(spaces, 'b')).toBe('s2');
    expect(spaceIdForCard(spaces, 'nope')).toBeNull();
  });
});

describe('TitleMediaControl', () => {
  it('is hidden with no sound and drives play/pause, mute and focus', () => {
    const call = vi.spyOn(ipc, 'call').mockResolvedValue(null as never);
    const onMute = vi.fn();
    const onShow = vi.fn();
    const { rerender, container } = render(
      <TitleMediaControl webTiles={{ a: tile('a', 'Radio', false) }} cards={{ a: card('a') }} onToggleMute={onMute} onShowCard={onShow} />,
    );
    expect(container.firstChild).toBeNull();

    rerender(
      <TitleMediaControl webTiles={{ a: tile('a', 'Radio', true) }} cards={{ a: card('a') }} onToggleMute={onMute} onShowCard={onShow} />,
    );
    expect(screen.getByRole('group', { name: 'Control de música' })).toHaveAttribute('data-playing', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Pausar' }));
    expect(call).toHaveBeenCalledWith('tile.media', { id: 'a', play: false });
    fireEvent.click(screen.getByRole('button', { name: 'Silenciar' }));
    expect(onMute).toHaveBeenCalledWith('a');
    fireEvent.click(screen.getByRole('button', { name: 'Ir a Radio' }));
    expect(onShow).toHaveBeenCalledWith('a');

    // After pausing, the page stays in the controller with a play button.
    rerender(
      <TitleMediaControl webTiles={{ a: tile('a', 'Radio', false) }} cards={{ a: card('a') }} onToggleMute={onMute} onShowCard={onShow} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Reproducir' }));
    expect(call).toHaveBeenLastCalledWith('tile.media', { id: 'a', play: true });
  });
});

describe('AI assistant', () => {
  it('stores the provider and sizes the panel', () => {
    expect(readAiProvider()).toBe('claude');
    writeAiProvider('gemini');
    expect(readAiProvider()).toBe('gemini');
    expect(aiPanelWidth(1600)).toBe(400);
    expect(aiPanelWidth(800)).toBe(300);
  });

  it('merges the side-panel tile into every grid frame', () => {
    const raf: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((cb) => {
      raf.push(cb);
      return raf.length;
    });
    vi.spyOn(globalThis, 'cancelAnimationFrame').mockImplementation(() => {});
    const sent: OutgoingMessage[] = [];
    const transport: IpcTransport = {
      postMessage: (m: OutgoingMessage) => {
        sent.push(m);
      },
      subscribe: (_l: (msg: IncomingMessage) => void) => () => {},
    };
    const client = new IpcClient(transport);

    client.sendFrame([geo('g1')]);
    client.setExtraTiles([geo(AI_PANEL_TILE_ID)]);
    raf.shift()!(16);
    expect(sent.at(-1)).toMatchObject({ kind: 'frame', tiles: [geo('g1'), geo(AI_PANEL_TILE_ID)] });

    client.sendFrame([geo('g2')]);
    raf.shift()!(32);
    expect(sent.at(-1)).toMatchObject({ tiles: [geo('g2'), geo(AI_PANEL_TILE_ID)] });

    client.setExtraTiles([]);
    raf.shift()!(48);
    expect(sent.at(-1)).toMatchObject({ tiles: [geo('g2')] });
    client.dispose();
  });

  it('AiPanel creates tile with default non-private profile, re-reports on animationend, and allows permission prompts (M14)', () => {
    const call = vi.spyOn(ipc, 'call').mockResolvedValue(null as never);
    const extra = vi.spyOn(ipc, 'setExtraTiles');
    const { container, unmount } = render(<AiPanel open onClose={() => {}} onOpenAsCard={() => {}} />);

    expect(call).toHaveBeenCalledWith('tile.create', {
      id: AI_PANEL_TILE_ID,
      url: expect.stringMatching(/^https:/),
      profileId: DEFAULT_PROFILE_ID,
      private: false,
    });

    const callsBefore = extra.mock.calls.length;
    const aside = container.querySelector('.sl-ai-panel')!;
    fireEvent.animationEnd(aside);
    expect(extra.mock.calls.length).toBeGreaterThan(callsBefore);

    useStarlightStore.setState({ permissionQueue: [], permissionRequest: null });
    useStarlightStore.getState().enqueuePermissionRequest({
      id: AI_PANEL_TILE_ID,
      requestId: 4242,
      kind: 'microphone',
      origin: 'https://claude.ai',
    });
    expect(useStarlightStore.getState().permissionRequest?.id).toBe(AI_PANEL_TILE_ID);
    useStarlightStore.getState().respondPermission(4242, true, true);
    expect(call).toHaveBeenCalledWith('tile.permissionResponse', {
      id: AI_PANEL_TILE_ID,
      requestId: 4242,
      state: 'allow',
      remember: true,
    });
    unmount();
  });
});
