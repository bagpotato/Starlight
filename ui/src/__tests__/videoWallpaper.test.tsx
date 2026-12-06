import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BaseApp } from '../base/BaseApp';
import { StarGardenEngine } from '../base/starGardenEngine';
import { VideoWallpaper } from '../base/VideoWallpaper';
import { SettingsSheet } from '../overlay/SettingsSheet';
import { createSeedState } from '../store/seedData';
import { resetStoreRuntimeForTests, useStarlightStore } from '../store/useStarlightStore';
import { DEFAULT_STAR_VID_ID, STAR_VIDS, TYPE_GARDEN_URL } from '../theme/starVids';

function seedTestStore() {
  window.localStorage.clear();
  resetStoreRuntimeForTests();
  const seed = createSeedState();
  useStarlightStore.setState({
    hydrated: true,
    profiles: seed.profiles,
    spaces: seed.spaces,
    activeSpaceId: seed.activeSpaceId,
    cards: seed.cards,
    settings: { ...seed.settings, tourCompleted: true },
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
    settingsTab: 'apariencia',
    contextMenu: null,
    permissionRequest: null,
    toasts: [],
    past: [],
    future: [],
  });
}

describe('VideoWallpaper (Canvas2D) y galería Star-Vids', () => {
  beforeEach(() => {
    seedTestStore();
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  describe('VideoWallpaper', () => {
    it('renderiza la capa full-bleed con un único <canvas data-garden-canvas="true"> y sin <video>', () => {
      const firstVid = STAR_VIDS[0]!;
      const { container } = render(<VideoWallpaper videoId={firstVid.id} />);

      const wrapper = container.querySelector('.sl-video-wallpaper') as HTMLElement | null;
      expect(wrapper).not.toBeNull();
      expect(wrapper).toHaveAttribute('aria-hidden', 'true');
      expect(wrapper).toHaveAttribute('data-video-wallpaper', 'true');
      expect(wrapper).toHaveAttribute('data-video-id', firstVid.id);
      expect(wrapper).toHaveAttribute('data-tone', firstVid.themeTone);

      const canvas = container.querySelector('canvas[data-garden-canvas="true"]');
      expect(canvas).not.toBeNull();
      expect(canvas).toHaveClass('sl-video-wallpaper-canvas');
      expect(container.querySelectorAll('video')).toHaveLength(0);
      expect(container.querySelectorAll('img')).toHaveLength(0);
    });

    it('llama a engine.setScene al cambiar videoId manteniendo el mismo canvas', () => {
      const setSceneSpy = vi.spyOn(StarGardenEngine.prototype, 'setScene');
      const firstVid = STAR_VIDS[0]!;
      const secondVid = STAR_VIDS[1]!;

      const { container, rerender } = render(<VideoWallpaper videoId={firstVid.id} />);
      const initialCanvas = container.querySelector('canvas[data-garden-canvas="true"]');
      expect(setSceneSpy).not.toHaveBeenCalled();

      rerender(<VideoWallpaper videoId={secondVid.id} />);
      expect(setSceneSpy).toHaveBeenCalledTimes(1);
      expect(setSceneSpy).toHaveBeenCalledWith(secondVid);
      expect(container.querySelector('canvas[data-garden-canvas="true"]')).toBe(initialCanvas);
      expect(container.querySelector('.sl-video-wallpaper')).toHaveAttribute(
        'data-video-id',
        secondVid.id,
      );
    });

    it('reenvía paused y reduceMotion al motor y gestiona el parallax pasivo de pointermove', () => {
      const setPausedSpy = vi.spyOn(StarGardenEngine.prototype, 'setPaused');
      const setReduceSpy = vi.spyOn(StarGardenEngine.prototype, 'setReduceMotion');
      const setPointerSpy = vi.spyOn(StarGardenEngine.prototype, 'setPointer');

      const { container, rerender } = render(
        <VideoWallpaper videoId={DEFAULT_STAR_VID_ID} reduceMotion={false} paused={false} />,
      );

      // Active state: pointermove forwards normalized coordinates in [-1, 1]
      fireEvent(window, new MouseEvent('pointermove', { clientX: window.innerWidth, clientY: 0 }));
      expect(setPointerSpy).toHaveBeenCalledWith(1, -1);

      // Pause halts pointermove listener and calls engine.setPaused(true)
      setPointerSpy.mockClear();
      rerender(<VideoWallpaper videoId={DEFAULT_STAR_VID_ID} reduceMotion={false} paused />);
      expect(setPausedSpy).toHaveBeenCalledWith(true);
      expect(container.querySelector('.sl-video-wallpaper')).toHaveAttribute('data-paused', 'true');

      fireEvent(window, new MouseEvent('pointermove', { clientX: 0, clientY: 0 }));
      expect(setPointerSpy).not.toHaveBeenCalled();

      // reduceMotion forwards to engine.setReduceMotion(true) and keeps pointermove detached
      rerender(<VideoWallpaper videoId={DEFAULT_STAR_VID_ID} reduceMotion paused={false} />);
      expect(setReduceSpy).toHaveBeenCalledWith(true);
      expect(container.querySelector('.sl-video-wallpaper')).toHaveAttribute(
        'data-reduce-motion',
        'true',
      );

      fireEvent(window, new MouseEvent('pointermove', { clientX: 50, clientY: 50 }));
      expect(setPointerSpy).not.toHaveBeenCalled();
    });

    it('ejecuta onAutoCycle cada rotateSeconds y se detiene con reduceMotion o paused', () => {
      vi.useFakeTimers();
      const onAutoCycle = vi.fn();

      const { rerender } = render(
        <VideoWallpaper
          videoId={DEFAULT_STAR_VID_ID}
          autoRotate
          rotateSeconds={15}
          reduceMotion={false}
          paused={false}
          onAutoCycle={onAutoCycle}
        />,
      );

      act(() => {
        vi.advanceTimersByTime(14_999);
      });
      expect(onAutoCycle).not.toHaveBeenCalled();

      act(() => {
        vi.advanceTimersByTime(1);
      });
      expect(onAutoCycle).toHaveBeenCalledTimes(1);

      // Paused stops auto-rotation
      rerender(
        <VideoWallpaper
          videoId={DEFAULT_STAR_VID_ID}
          autoRotate
          rotateSeconds={15}
          reduceMotion={false}
          paused
          onAutoCycle={onAutoCycle}
        />,
      );
      act(() => {
        vi.advanceTimersByTime(30_000);
      });
      expect(onAutoCycle).toHaveBeenCalledTimes(1);

      // reduceMotion also stops auto-rotation
      rerender(
        <VideoWallpaper
          videoId={DEFAULT_STAR_VID_ID}
          autoRotate
          rotateSeconds={15}
          reduceMotion
          paused={false}
          onAutoCycle={onAutoCycle}
        />,
      );
      act(() => {
        vi.advanceTimersByTime(30_000);
      });
      expect(onAutoCycle).toHaveBeenCalledTimes(1);
    });
  });

  describe('BaseApp: capa Canvas2D, pausa por focusedCardId y botón rápido en TitleBar', () => {
    it('monta VideoWallpaper como primer hijo, pausa al enfocar una tarjeta y cicla tema + color desde TitleBar', async () => {
      const user = userEvent.setup();
      const setPausedSpy = vi.spyOn(StarGardenEngine.prototype, 'setPaused');

      const { container } = render(<BaseApp />);

      const shell = container.querySelector('.sl-app-shell') as HTMLElement;
      expect(shell).not.toBeNull();
      expect(shell.firstElementChild).toHaveClass('sl-video-wallpaper');
      expect(shell.querySelector('canvas[data-garden-canvas="true"]')).not.toBeNull();
      expect(shell.querySelectorAll('video')).toHaveLength(0);

      // Entering card focus mode pauses the procedural background animation
      const anyCardId = Object.keys(useStarlightStore.getState().cards)[0]!;
      act(() => {
        useStarlightStore.getState().setFocusedCard(anyCardId);
      });
      expect(setPausedSpy).toHaveBeenCalledWith(true);
      expect(shell.firstElementChild).toHaveAttribute('data-paused', 'true');

      // Exiting card focus mode resumes background animation
      act(() => {
        useStarlightStore.getState().setFocusedCard(null);
      });
      expect(setPausedSpy).toHaveBeenCalledWith(false);
      expect(shell.firstElementChild).not.toHaveAttribute('data-paused');

      // TitleBar quick-switcher cycles theme & morphs browser accent color
      const initialSpace = useStarlightStore
        .getState()
        .spaces.find((s) => s.id === useStarlightStore.getState().activeSpaceId)!;
      const initialVidId = initialSpace.wallpaper?.value;

      const quickSwitchBtn = screen.getByRole('button', {
        name: /Cambiar fondo animado \(Star-Vids\)/i,
      });
      await user.click(quickSwitchBtn);

      const updatedSpace = useStarlightStore
        .getState()
        .spaces.find((s) => s.id === useStarlightStore.getState().activeSpaceId)!;
      expect(updatedSpace.wallpaper?.kind).toBe('video');
      expect(updatedSpace.wallpaper?.value).not.toBe(initialVidId);

      const nextVid = STAR_VIDS.find((v) => v.id === updatedSpace.wallpaper?.value)!;
      expect(nextVid).toBeDefined();
      expect(updatedSpace.accent.toLowerCase()).toBe(nextVid.palette.accent.toLowerCase());
    });
  });

  describe('SettingsSheet: 11 miniaturas vectoriales Star-Vids y atribución Type Garden', () => {
    it('muestra 11 miniaturas SVG vectoriales en Apariencia y al pulsar un mosaico actualiza el fondo y el color de acento', async () => {
      const user = userEvent.setup();
      useStarlightStore.setState({ activeOverlay: 'settings', settingsTab: 'apariencia' });

      render(<SettingsSheet />);

      expect(screen.getByText('Fondos animados (Star-Vids)')).toBeInTheDocument();
      const gallery = screen.getByRole('group', { name: 'Galería de fondos animados Star-Vids' });
      const tiles = within(gallery).getAllByRole('button');
      expect(tiles).toHaveLength(11);
      expect(gallery.querySelectorAll('svg[data-garden-thumb]')).toHaveLength(11);
      expect(gallery.querySelectorAll('img')).toHaveLength(0);

      const targetVid = STAR_VIDS[3]!;
      const targetTile = within(gallery).getByRole('button', {
        name: new RegExp(targetVid.name, 'i'),
      });
      await user.click(targetTile);

      const state = useStarlightStore.getState();
      const activeSpace = state.spaces.find((s) => s.id === state.activeSpaceId)!;
      expect(activeSpace.wallpaper?.kind).toBe('video');
      expect(activeSpace.wallpaper?.value).toBe(targetVid.id);
      expect(activeSpace.accent.toLowerCase()).toBe(targetVid.palette.accent.toLowerCase());
      expect(
        document.documentElement.style.getPropertyValue('--sl-accent').trim().toLowerCase(),
      ).toBe(targetVid.palette.accent.toLowerCase());
    });

    it('permite activar rotación automática e intervalo en Espacios con la opción Video animado', async () => {
      const user = userEvent.setup();
      useStarlightStore.setState({ activeOverlay: 'settings', settingsTab: 'espacios' });

      render(<SettingsSheet />);

      const videoOption = screen.getByRole('button', { name: 'Video animado' });
      expect(videoOption).toBeInTheDocument();
      await user.click(videoOption);

      const rotateToggle = screen.getByRole('switch', { name: 'Rotación automática' });
      await user.click(rotateToggle);

      const intervalGroup = screen.getByRole('group', { name: 'Intervalo de rotación' });
      await user.click(within(intervalGroup).getByRole('button', { name: '15 s' }));

      const state = useStarlightStore.getState();
      const activeSpace = state.spaces.find((s) => s.id === state.activeSpaceId)!;
      expect(activeSpace.wallpaper?.kind).toBe('video');
      expect(activeSpace.wallpaper?.autoRotate).toBe(true);
      expect(activeSpace.wallpaper?.rotateSeconds).toBe(15);
    });

    it('el botón de atribución de Type Garden llama a addWebCard con la URL de Type Garden y cierra Ajustes', async () => {
      const user = userEvent.setup();
      useStarlightStore.setState({ activeOverlay: 'settings', settingsTab: 'apariencia' });

      const origAddWebCard = useStarlightStore.getState().addWebCard;
      const addWebCardSpy = vi.fn((...args: Parameters<typeof origAddWebCard>) =>
        origAddWebCard(...args),
      );
      useStarlightStore.setState({ addWebCard: addWebCardSpy });

      render(<SettingsSheet />);

      expect(
        screen.getByText(/Animaciones generativas inspiradas en Type Garden/i),
      ).toBeInTheDocument();
      const typeGardenBtn = screen.getByRole('button', { name: /type-garden\.vercel\.app/i });
      await user.click(typeGardenBtn);

      expect(addWebCardSpy).toHaveBeenCalledWith(TYPE_GARDEN_URL);
      expect(useStarlightStore.getState().activeOverlay).toBeNull();
    });
  });
});
