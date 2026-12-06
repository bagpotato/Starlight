import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { Settings, Sliders } from 'lucide-react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BaseApp } from '../base/BaseApp';
import { FloatingNotch } from '../base/FloatingNotch';
import { GooeyMenu } from '../base/GooeyMenu';
import { SpaceBar } from '../base/SpaceBar';
import { beadOffset, TitleSpaceSwitcher } from '../base/TitleSpaceSwitcher';
import { CardShell } from '../cards/CardShell';
import { CommandPalette } from '../overlay/CommandPalette';
import { FindBar } from '../overlay/FindBar';
import { SettingsTabRail } from '../overlay/SettingsTabRail';
import { createSeedState } from '../store/seedData';
import { resetStoreRuntimeForTests, useStarlightStore } from '../store/useStarlightStore';
import {
  computeLiquidBulgePath,
  consumePanelOrigin,
  isReducedMotionActive,
  peekPanelOrigin,
  recordPanelOrigin,
  usePresence,
} from '../theme/motionHooks';
import type { Card, Space } from '../types/model';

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
    settings: { ...seed.settings },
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
    findCardId: null,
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

function makeSpace(id: string, name: string, order: number, accent = '#2F66F5'): Space {
  return {
    id,
    profileId: 'default',
    name,
    accent,
    order,
    layouts: {},
  };
}

function PresenceProbe({ open, exitMs = 180 }: { open: boolean; exitMs?: number }) {
  const { mounted, phase } = usePresence(open, exitMs);
  if (!mounted) return <div data-testid="presence-probe" data-mounted="false" />;
  return <div data-testid="presence-probe" data-mounted="true" data-phase={phase} />;
}

describe('Sistema de animaciones y microinteracciones (motionSystem)', () => {
  beforeEach(() => {
    seedTestStore();
  });

  afterEach(() => {
    document.documentElement.removeAttribute('data-reduce-motion');
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  describe('motionHooks: geometría líquida, orígenes, presencia y movimiento reducido', () => {
    it('computeLiquidBulgePath genera rutas SVG cerradas válidas en las 4 orientaciones y acota entradas extremas', () => {
      const orientations = [
        'horizontal-top',
        'horizontal-bottom',
        'vertical-left',
        'vertical-right',
      ] as const;

      for (const orientation of orientations) {
        const d = computeLiquidBulgePath({
          length: 120,
          thickness: 10,
          center: 60,
          bulge: 6,
          shoulder: 16,
          velocity: 480,
          orientation,
        });
        expect(d.startsWith('M')).toBe(true);
        expect(d.endsWith('Z')).toBe(true);
        expect(d).toContain('C');
      }

      const clamped = computeLiquidBulgePath({
        length: 80,
        thickness: 8,
        center: 9999,
        bulge: 500,
        shoulder: 10,
        velocity: -5000,
        orientation: 'horizontal-bottom',
      });
      expect(clamped.startsWith('M0 0 L80 0')).toBe(true);
      expect(clamped).not.toContain('NaN');
    });

    it('recordPanelOrigin, peekPanelOrigin y consumePanelOrigin guardan y consumen el origen una sola vez', () => {
      recordPanelOrigin('palette', { left: 100, top: 12, width: 220, height: 32, borderRadius: 16 });
      expect(peekPanelOrigin('palette')).toEqual({
        left: 100,
        top: 12,
        width: 220,
        height: 32,
        borderRadius: 16,
      });
      expect(consumePanelOrigin('palette')).toEqual({
        left: 100,
        top: 12,
        width: 220,
        height: 32,
        borderRadius: 16,
      });
      expect(peekPanelOrigin('palette')).toBeNull();
      expect(consumePanelOrigin('palette')).toBeNull();

      const btn = document.createElement('button');
      btn.getBoundingClientRect = () =>
        ({ left: 10, top: 20, width: 40, height: 24, right: 50, bottom: 44, x: 10, y: 20, toJSON: () => ({}) }) as DOMRect;
      recordPanelOrigin('settings', btn);
      expect(consumePanelOrigin('settings')).toMatchObject({ left: 10, top: 20, width: 40, height: 24 });

      recordPanelOrigin('settings', { left: 1, top: 2, width: 3, height: 4 });
      recordPanelOrigin('settings', null);
      expect(peekPanelOrigin('settings')).toBeNull();
    });

    it('isReducedMotionActive detecta tanto data-reduce-motion="true" como prefers-reduced-motion', () => {
      expect(isReducedMotionActive()).toBe(false);

      document.documentElement.setAttribute('data-reduce-motion', 'true');
      expect(isReducedMotionActive()).toBe(true);
      document.documentElement.removeAttribute('data-reduce-motion');
      expect(isReducedMotionActive()).toBe(false);

      vi.spyOn(window, 'matchMedia').mockImplementation(
        (query: string) =>
          ({
            matches: query.includes('prefers-reduced-motion'),
            media: query,
            onchange: null,
            addListener: () => {},
            removeListener: () => {},
            addEventListener: () => {},
            removeEventListener: () => {},
            dispatchEvent: () => false,
          }) as MediaQueryList,
      );
      expect(isReducedMotionActive()).toBe(true);
    });

    it('usePresence transiciona fase de salida y desmonta inmediatamente cuando hay movimiento reducido', () => {
      vi.useFakeTimers();
      const { rerender } = render(<PresenceProbe open exitMs={180} />);
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-mounted', 'true');

      rerender(<PresenceProbe open={false} exitMs={180} />);
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-mounted', 'true');
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-phase', 'exit');

      act(() => {
        vi.advanceTimersByTime(190);
      });
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-mounted', 'false');

      // Reduced motion unmounts synchronously on close
      document.documentElement.setAttribute('data-reduce-motion', 'true');
      rerender(<PresenceProbe open exitMs={180} />);
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-phase', 'entered');
      rerender(<PresenceProbe open={false} exitMs={180} />);
      expect(screen.getByTestId('presence-probe')).toHaveAttribute('data-mounted', 'false');
    });
  });

  describe('BaseApp: escenario Push Back y filtro SVG #sl-gooey-filter', () => {
    it('monta #sl-gooey-filter y actualiza data-pushback / data-pushback-kind según el overlay activo', async () => {
      const { container } = render(<BaseApp />);
      expect(await screen.findByText('Ingresos')).toBeInTheDocument();

      const filter = container.querySelector('svg.sl-svg-defs filter#sl-gooey-filter');
      expect(filter).not.toBeNull();

      const stage = container.querySelector('.sl-app-stage') as HTMLElement;
      expect(stage).not.toBeNull();
      expect(stage).not.toHaveAttribute('data-pushback');

      act(() => {
        useStarlightStore.getState().setActiveOverlay('palette');
      });
      expect(stage).toHaveAttribute('data-pushback', 'true');
      expect(stage).toHaveAttribute('data-pushback-kind', 'palette');

      act(() => {
        useStarlightStore.getState().setActiveOverlay('settings');
      });
      expect(stage).toHaveAttribute('data-pushback', 'true');
      expect(stage).toHaveAttribute('data-pushback-kind', 'sheet');

      act(() => {
        useStarlightStore.getState().setActiveOverlay('history');
      });
      expect(stage).toHaveAttribute('data-pushback', 'true');
      expect(stage).toHaveAttribute('data-pushback-kind', 'side');

      act(() => {
        useStarlightStore.getState().setActiveOverlay(null);
      });
      expect(stage).not.toHaveAttribute('data-pushback');
      expect(stage).not.toHaveAttribute('data-pushback-kind');
    });
  });

  describe('FloatingNotch', () => {
    it('cambia entre estados idle, edit, media y downloads y dispara la paleta al hacer clic', async () => {
      const user = userEvent.setup();
      const onOpenPalette = vi.fn();
      const space = makeSpace('s1', 'Inicio', 0, '#2F66F5');

      const { container, rerender } = render(
        <FloatingNotch
          activeSpace={space}
          editMode={false}
          selectedCount={0}
          mediaActive={false}
          activeDownloadsCount={0}
          onOpenPalette={onOpenPalette}
        />,
      );

      const shell = container.querySelector('.sl-notch-shell') as HTMLElement;
      expect(shell).toHaveAttribute('data-notch-state', 'idle');
      expect(screen.getByText('Ctrl+K')).toBeInTheDocument();

      await user.click(screen.getByRole('button', { name: 'Buscar o ir a una dirección (Ctrl+K)' }));
      expect(onOpenPalette).toHaveBeenCalledOnce();

      rerender(
        <FloatingNotch
          activeSpace={space}
          editMode={false}
          mediaActive
          mediaTitle="Lo-Fi Radio"
          onOpenPalette={onOpenPalette}
        />,
      );
      expect(shell).toHaveAttribute('data-notch-state', 'media');
      expect(screen.getByText('Lo-Fi Radio')).toBeInTheDocument();
      expect(screen.getByText('En vivo')).toBeInTheDocument();

      rerender(
        <FloatingNotch
          activeSpace={space}
          editMode={false}
          mediaActive
          activeDownloadsCount={2}
          onOpenPalette={onOpenPalette}
        />,
      );
      expect(shell).toHaveAttribute('data-notch-state', 'downloads');
      expect(screen.getByText('2 descargas activas')).toBeInTheDocument();

      rerender(
        <FloatingNotch
          activeSpace={space}
          editMode
          selectedCount={3}
          activeDownloadsCount={2}
          onOpenPalette={onOpenPalette}
        />,
      );
      expect(shell).toHaveAttribute('data-notch-state', 'edit');
      expect(screen.getByText('Modo edición')).toBeInTheDocument();
      expect(screen.getByText('3 sel.')).toBeInTheDocument();
    });
  });

  describe('GooeyMenu', () => {
    it('abre el menú gooey con capa metaball aria-hidden, ejecuta acciones y cierra con Escape', async () => {
      const user = userEvent.setup();
      const onAddWebCard = vi.fn();
      const onOpenWidgets = vi.fn();
      const onToggleEditMode = vi.fn();
      const onCreateSpace = vi.fn();

      const { container } = render(
        <GooeyMenu
          editMode={false}
          onAddWebCard={onAddWebCard}
          onOpenWidgets={onOpenWidgets}
          onToggleEditMode={onToggleEditMode}
          onCreateSpace={onCreateSpace}
        />,
      );

      const toggle = screen.getByRole('button', { name: 'Acciones rápidas' });
      expect(toggle).toHaveAttribute('aria-expanded', 'false');

      await user.click(toggle);
      expect(toggle).toHaveAttribute('aria-expanded', 'true');

      const metaballs = container.querySelector('.sl-gooey-metaballs');
      expect(metaballs).toHaveAttribute('aria-hidden', 'true');
      expect(container.querySelectorAll('.sl-gooey-ball')).toHaveLength(4);

      expect(screen.getByRole('button', { name: 'Nueva tarjeta web' })).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Añadir widget' })).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Modo edición' })).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Nuevo espacio' })).toBeInTheDocument();

      // Escape closes menu and restores focus to toggle
      fireEvent.keyDown(window, { key: 'Escape' });
      expect(toggle).toHaveAttribute('aria-expanded', 'false');
      expect(document.activeElement).toBe(toggle);

      // Open again and click an action
      await user.click(toggle);
      await user.click(screen.getByRole('button', { name: 'Nuevo espacio' }));
      expect(onCreateSpace).toHaveBeenCalledOnce();
      expect(toggle).toHaveAttribute('aria-expanded', 'false');
    });
  });

  describe('CardShell: icono kebab cinético y popover con presencia', () => {
    it('renderiza .sl-kebab-icon, abre .sl-card-popover y cierra con Escape sin desmontar de golpe en modo normal', async () => {
      vi.useFakeTimers();
      const card: Card = {
        id: 'card-1',
        kind: 'widget',
        widgetId: 'notes-pad',
        title: 'Notas',
        instanceSettings: {},
      };

      const { container } = render(
        <CardShell card={card} item={{ i: 'card-1', x: 0, y: 0, w: 4, h: 3 }} label="Notas">
          <div>Contenido</div>
        </CardShell>,
      );

      const trigger = screen.getByRole('button', { name: 'Opciones de tarjeta' });
      const kebab = trigger.querySelector('.sl-kebab-icon');
      expect(kebab).not.toBeNull();
      expect(kebab?.querySelectorAll('circle')).toHaveLength(3);
      expect(trigger).toHaveAttribute('aria-expanded', 'false');

      fireEvent.click(trigger);
      expect(trigger).toHaveAttribute('aria-expanded', 'true');

      const popover = screen.getByRole('dialog', { name: 'Opciones de Notas' });
      expect(popover).toHaveClass('sl-card-popover');

      // Escape transitions to exit phase then unmounts after 170ms
      fireEvent.keyDown(document, { key: 'Escape' });
      expect(trigger).toHaveAttribute('aria-expanded', 'false');
      expect(container.querySelector('.sl-card-popover')).toHaveAttribute('data-phase', 'exit');

      act(() => {
        vi.advanceTimersByTime(180);
      });
      expect(screen.queryByRole('dialog', { name: 'Opciones de Notas' })).toBeNull();
    });
  });

  describe('FindBar y SpaceBar Fold Down', () => {
    it('FindBar usa .sl-fold-panel y transiciona a exit antes de desmontar al pulsar Esc', () => {
      vi.useFakeTimers();
      useStarlightStore.setState({ findCardId: 'card-web-1' });
      const { container } = render(<FindBar />);

      const findbar = container.querySelector('.sl-findbar.sl-fold-panel') as HTMLElement;
      expect(findbar).not.toBeNull();
      expect(findbar).toHaveAttribute('role', 'search');

      fireEvent.keyDown(findbar, { key: 'Escape' });
      expect(useStarlightStore.getState().findCardId).toBeNull();
      expect(findbar).toHaveAttribute('data-phase', 'exit');

      act(() => {
        vi.advanceTimersByTime(180);
      });
      expect(container.querySelector('.sl-findbar')).toBeNull();
    });

    it('SpaceBar renderiza .sl-edit-banner.sl-fold-panel y .sl-space-move-menu.sl-fold-panel con presencia', () => {
      vi.useFakeTimers();
      const spaces = [makeSpace('s1', 'Inicio', 0), makeSpace('s2', 'Trabajo', 1, '#4F46E5')];

      const { container } = render(
        <SpaceBar
          spaces={spaces}
          activeSpaceId="s1"
          editMode
          selectedCardIds={['c1', 'c2']}
          onExitEditMode={() => {}}
          onMoveSelectedToSpace={() => {}}
        />,
      );

      expect(container.querySelector('.sl-edit-banner.sl-fold-panel')).not.toBeNull();

      const moveBtn = screen.getByRole('button', { name: 'Mover a espacio' });
      fireEvent.click(moveBtn);

      const moveMenu = container.querySelector('.sl-space-move-menu.sl-fold-panel') as HTMLElement;
      expect(moveMenu).not.toBeNull();
      expect(within(moveMenu).getByRole('menuitem', { name: /Trabajo/i })).toBeInTheDocument();

      fireEvent.click(moveBtn);
      expect(moveMenu).toHaveAttribute('data-phase', 'exit');
      act(() => {
        vi.advanceTimersByTime(160);
      });
      expect(container.querySelector('.sl-space-move-menu')).toBeNull();
    });
  });

  describe('CommandPalette: filtros de categoría y píldora activa deslizante', () => {
    it('muestra filtros de categoría, .sl-palette-active-pill y actualiza el elemento activo con teclado', async () => {
      const user = userEvent.setup();
      const { container } = render(<CommandPalette />);

      expect(container.querySelector('.sl-palette-active-pill')).not.toBeNull();
      expect(container.querySelector('.sl-palette-filter-pill-bg')).not.toBeNull();

      const filterGroup = screen.getByRole('group', { name: 'Filtrar categoría' });
      for (const label of ['Todo', 'Tarjetas', 'Marcadores', 'Comandos']) {
        expect(within(filterGroup).getByRole('button', { name: label })).toBeInTheDocument();
      }

      await user.click(within(filterGroup).getByRole('button', { name: 'Comandos' }));
      expect(within(filterGroup).getByRole('button', { name: 'Comandos' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
      expect(screen.getByText('Abrir ajustes')).toBeInTheDocument();

      const input = screen.getByRole('combobox');
      fireEvent.keyDown(input, { key: 'ArrowDown' });
      await waitFor(() => {
        const options = screen.getAllByRole('option');
        expect(options[1]).toHaveAttribute('aria-selected', 'true');
        expect(options[1]).toHaveClass('sl-palette-item--active');
      });
      expect(container.querySelector('.sl-kbd--pressed')).not.toBeNull();
    });
  });

  describe('TitleSpaceSwitcher y SettingsTabRail: Liquid Bulge SVG e invariantes', () => {
    it('TitleSpaceSwitcher renderiza .sl-tsw-bulge manteniendo tsw-bead y tablist', () => {
      const spaces = [
        makeSpace('a', 'Inicio', 0),
        makeSpace('b', 'Trabajo', 1, '#4F46E5'),
        makeSpace('c', 'Ocio', 2, '#0E9F6E'),
      ];

      const { container, rerender } = render(
        <TitleSpaceSwitcher
          spaces={spaces}
          activeSpaceId="a"
          onSwitchSpace={() => {}}
          onCreateSpace={() => {}}
        />,
      );

      expect(screen.getByRole('tablist', { name: 'Espacios' })).toBeInTheDocument();
      const bulgeSvg = container.querySelector('svg.sl-tsw-bulge.sl-liquid-bulge-svg');
      const bulgePath = container.querySelector('path.sl-tsw-bulge-path');
      expect(bulgeSvg).not.toBeNull();
      expect(bulgePath?.getAttribute('d')).toMatch(/^M.*Z$/);

      const bead = screen.getByTestId('tsw-bead');
      expect(bead.style.transform).toBe('translate3d(0px, 0, 0)');

      rerender(
        <TitleSpaceSwitcher
          spaces={spaces}
          activeSpaceId="c"
          onSwitchSpace={() => {}}
          onCreateSpace={() => {}}
        />,
      );
      expect(bead.style.transform).toBe(`translate3d(${beadOffset(2)}px, 0, 0)`);
    });

    it('SettingsTabRail renderiza .sl-tab-rail-bulge manteniendo settings-tab-pill', () => {
      const tabs = [
        { id: 'apariencia', label: 'Apariencia', icon: Sliders },
        { id: 'avanzado', label: 'Avanzado', icon: Settings },
      ] as const;

      const { container } = render(
        <SettingsTabRail
          tabs={tabs}
          activeId="apariencia"
          onSelect={() => {}}
          titleId="settings-title"
        />,
      );

      const pill = screen.getByTestId('settings-tab-pill');
      expect(pill).toBeInTheDocument();
      expect(container.querySelector('svg.sl-tab-rail-bulge.sl-liquid-bulge-svg')).not.toBeNull();
      expect(container.querySelector('path.sl-tab-rail-bulge-path')).not.toBeNull();
    });
  });
});
