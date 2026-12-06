import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { BaseApp } from '../base/BaseApp';
import { ConstellationGrid } from '../grid/ConstellationGrid';
import {
  DEFAULT_EDIT_GRID,
  EDIT_GRID_COLOR_SWATCHES,
  EDIT_GRID_STYLES,
} from '../grid/editGridConfig';
import type { GridMetrics } from '../grid/layoutEngine';
import { EditGridSettings } from '../overlay/EditGridSettings';
import { sanitizeSettingsPatch } from '../security/validate';
import { createSeedState, DEFAULT_SETTINGS } from '../store/seedData';
import { resetStoreRuntimeForTests, useStarlightStore } from '../store/useStarlightStore';
import { applyTheme, exportThemeJson, parseImportedTheme } from '../theme/applyTheme';
import type { Space } from '../types/model';

const SAMPLE_METRICS: GridMetrics = {
  cols: 12,
  breakpoint: 'xl',
  gutter: 16,
  cellSize: 80,
  containerWidth: 1168,
  containerPadding: 16,
};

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

function resetRootGridAttributes() {
  const root = document.documentElement;
  root.removeAttribute('data-theme');
  root.removeAttribute('data-reduce-motion');
  root.removeAttribute('data-edit-grid-style');
  root.removeAttribute('data-edit-grid-wave');
  for (const prop of [
    '--sl-accent',
    '--sl-accent-soft',
    '--sl-accent-soft-ink',
    '--sl-grid-dot-size',
    '--sl-grid-opacity',
    '--sl-grid-color',
    '--sl-grid-color-active',
    '--sl-radius-card',
    '--sl-shadow-strength',
    '--sl-gutter',
    '--sl-font-sans',
  ]) {
    root.style.removeProperty(prop);
  }
}

describe('Personalización de cuadrícula en modo edición', () => {
  beforeEach(() => {
    seedTestStore();
  });

  afterEach(() => {
    resetRootGridAttributes();
  });

  describe('sanitizeSettingsPatch y tema exportado/importado', () => {
    it('acepta valores válidos para los 5 campos y recorta/normaliza rangos', () => {
      const patch = sanitizeSettingsPatch({
        editGridStyle: 'cross',
        editGridDotSize: 12.4,
        editGridOpacity: 0.654,
        editGridColor: '  #4F46E5  ',
        editGridWave: false,
      });

      expect(patch).toEqual({
        editGridStyle: 'cross',
        editGridDotSize: 12,
        editGridOpacity: 0.65,
        editGridColor: '#4F46E5',
        editGridWave: false,
      });

      const clamped = sanitizeSettingsPatch({
        editGridStyle: 'lines',
        editGridDotSize: 100,
        editGridOpacity: 0.01,
        editGridColor: 'accent',
        editGridWave: true,
      });

      expect(clamped).toEqual({
        editGridStyle: 'lines',
        editGridDotSize: 18,
        editGridOpacity: 0.15,
        editGridColor: 'accent',
        editGridWave: true,
      });

      const lowerBound = sanitizeSettingsPatch({
        editGridDotSize: -5,
        editGridOpacity: 4,
        editGridColor: 'auto',
      });
      expect(lowerBound).toEqual({
        editGridDotSize: 3,
        editGridOpacity: 1,
        editGridColor: 'auto',
      });
    });

    it('descarta valores inválidos o inseguros sin contaminar el parche', () => {
      const patch = sanitizeSettingsPatch({
        editGridStyle: 'hexagons',
        editGridDotSize: '10',
        editGridOpacity: Number.NaN,
        editGridColor: 'javascript:alert(1)',
        editGridWave: 'true',
      });

      expect(patch).toEqual({});

      const nonFinite = sanitizeSettingsPatch({
        editGridDotSize: Number.POSITIVE_INFINITY,
        editGridOpacity: Number.NEGATIVE_INFINITY,
        editGridColor: 'rgb(255, 0, 0)',
      });
      expect(nonFinite).toEqual({});
    });

    it('exporta e importa las 5 propiedades en exportThemeJson / parseImportedTheme', () => {
      const json = exportThemeJson({
        ...DEFAULT_SETTINGS,
        editGridStyle: 'lines',
        editGridDotSize: 10,
        editGridOpacity: 0.55,
        editGridColor: '#0E9F6E',
        editGridWave: false,
      });
      const parsed = parseImportedTheme(json);
      expect(parsed).not.toBeNull();
      expect(parsed?.patch).toMatchObject({
        editGridStyle: 'lines',
        editGridDotSize: 10,
        editGridOpacity: 0.55,
        editGridColor: '#0E9F6E',
        editGridWave: false,
      });
    });
  });

  describe('applyTheme y reglas de movimiento reducido', () => {
    it.each(EDIT_GRID_STYLES)(
      'aplica data-edit-grid-* y variables CSS para el estilo %s',
      (style) => {
        applyTheme({
          ...DEFAULT_SETTINGS,
          theme: 'light',
          editGridStyle: style,
          editGridDotSize: 11,
          editGridOpacity: 0.64,
          editGridColor: 'auto',
          editGridWave: style !== 'lines',
        });

        const root = document.documentElement;
        expect(root.getAttribute('data-edit-grid-style')).toBe(style);
        expect(root.getAttribute('data-edit-grid-wave')).toBe(
          style !== 'lines' ? 'true' : 'false',
        );
        expect(root.style.getPropertyValue('--sl-grid-dot-size')).toBe('11px');
        expect(root.style.getPropertyValue('--sl-grid-opacity')).toBe('0.64');
        expect(root.style.getPropertyValue('--sl-grid-color')).not.toBe('');
        expect(root.style.getPropertyValue('--sl-grid-color-active')).not.toBe('');
      },
    );

    it('resuelve correctamente color auto, accent (espacio/tema) y hex personalizado', () => {
      const space = {
        id: 'sp-1',
        profileId: 'default',
        name: 'Espacio',
        accent: '#E11D48',
        order: 0,
        layouts: {},
      } as Space;

      applyTheme(
        {
          ...DEFAULT_SETTINGS,
          theme: 'dark',
          editGridStyle: 'dots',
          editGridColor: 'accent',
        },
        space,
      );
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color')).toBe(
        'rgba(225, 29, 72, 0.62)',
      );
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color-active')).toBe(
        '#E11D48',
      );

      applyTheme({
        ...DEFAULT_SETTINGS,
        theme: 'light',
        editGridStyle: 'squares',
        editGridColor: 'auto',
      });
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color')).toBe(
        'var(--sl-cell)',
      );
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color-active')).toBe(
        'var(--sl-cell-active)',
      );

      applyTheme({
        ...DEFAULT_SETTINGS,
        editGridStyle: 'cross',
        editGridColor: '#0E9F6E',
      });
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color')).toBe('#0E9F6E');
      expect(document.documentElement.style.getPropertyValue('--sl-grid-color-active')).toBe(
        '#0E9F6E',
      );
    });

    it('desactiva la animación de onda con reduceMotion y editGridWave=false', () => {
      applyTheme({
        ...DEFAULT_SETTINGS,
        reduceMotion: true,
        editGridWave: false,
      });
      expect(document.documentElement.getAttribute('data-reduce-motion')).toBe('true');
      expect(document.documentElement.getAttribute('data-edit-grid-wave')).toBe('false');

      applyTheme({
        ...DEFAULT_SETTINGS,
        reduceMotion: false,
        editGridWave: true,
      });
      expect(document.documentElement.getAttribute('data-reduce-motion')).toBe('false');
      expect(document.documentElement.getAttribute('data-edit-grid-wave')).toBe('true');
    });
  });

  describe('ConstellationGrid', () => {
    it('renderiza puntos por defecto (style="dots") y no renderiza si visible=false', () => {
      const { rerender, container } = render(
        <ConstellationGrid metrics={SAMPLE_METRICS} rows={4} origin={null} visible={false} />,
      );
      expect(container.querySelector('[data-constellation-grid="true"]')).toBeNull();

      rerender(<ConstellationGrid metrics={SAMPLE_METRICS} rows={4} origin={null} visible />);
      const grid = container.querySelector('[data-constellation-grid="true"]') as HTMLElement;
      expect(grid).not.toBeNull();
      expect(grid).toHaveAttribute('data-grid-style', 'dots');
      expect(grid).toHaveAttribute('data-grid-wave', 'true');

      const cells = container.querySelectorAll('.sl-constellation-cell');
      expect(cells).toHaveLength(12 * 4);
      const delays = Array.from(cells).map((el) =>
        (el as HTMLElement).style.getPropertyValue('--sl-wave-delay'),
      );
      expect(delays.some((d) => d !== '0ms')).toBe(true);
    });

    it('aplica props personalizadas de estilo, tamaño, opacidad, color hex y waveEnabled=false', () => {
      const { container } = render(
        <ConstellationGrid
          metrics={SAMPLE_METRICS}
          rows={4}
          origin={{ x: 0, y: 0 }}
          visible
          style="cross"
          dotSize={14}
          opacity={0.45}
          color="#7C3AED"
          waveEnabled={false}
        />,
      );

      const grid = container.querySelector('[data-constellation-grid="true"]') as HTMLElement;
      expect(grid).toHaveAttribute('data-grid-style', 'cross');
      expect(grid).toHaveAttribute('data-grid-wave', 'false');
      expect(grid.style.getPropertyValue('--sl-grid-dot-size')).toBe('14px');
      expect(grid.style.getPropertyValue('--sl-grid-opacity')).toBe('0.45');
      expect(grid.style.getPropertyValue('--sl-grid-color')).toBe('#7C3AED');

      const cells = container.querySelectorAll('.sl-constellation-cell');
      expect(cells.length).toBeGreaterThan(0);
      for (const cell of cells) {
        expect((cell as HTMLElement).style.getPropertyValue('--sl-wave-delay')).toBe('0ms');
      }
    });
  });

  describe('BaseApp: Ctrl+E y popover en vivo "Cuadrícula"', () => {
    it('entra en modo edición con Ctrl+E mostrando puntos, abre Cuadrícula, persiste cambios y Restablecer restaura valores por defecto', async () => {
      const user = userEvent.setup();
      const { container } = render(<BaseApp />);

      expect(await screen.findByText('Ingresos')).toBeInTheDocument();

      // Enter edit mode via Ctrl+E shortcut
      fireEvent.keyDown(window, { key: 'e', ctrlKey: true });

      const grid = container.querySelector('[data-constellation-grid="true"]') as HTMLElement;
      expect(grid).not.toBeNull();
      expect(grid).toHaveAttribute('data-grid-style', 'dots');
      expect(document.documentElement.getAttribute('data-edit-grid-style')).toBe('dots');

      // Open live Cuadrícula popover
      const trigger = screen.getByRole('button', { name: 'Cuadrícula' });
      await user.click(trigger);

      const popover = screen.getByRole('dialog', { name: 'Personalizar cuadrícula' });
      expect(popover).toBeInTheDocument();

      // Change style to Cruces -> Líneas -> Cuadrados
      await user.click(within(popover).getByRole('button', { name: 'Cruces' }));
      expect(useStarlightStore.getState().settings.editGridStyle).toBe('cross');
      expect(container.querySelector('[data-constellation-grid="true"]')).toHaveAttribute(
        'data-grid-style',
        'cross',
      );
      expect(document.documentElement.getAttribute('data-edit-grid-style')).toBe('cross');

      await user.click(within(popover).getByRole('button', { name: 'Líneas' }));
      expect(useStarlightStore.getState().settings.editGridStyle).toBe('lines');

      // Change size
      const sizeSlider = within(popover).getByLabelText('Tamaño') as HTMLInputElement;
      fireEvent.change(sizeSlider, { target: { value: '14' } });
      expect(useStarlightStore.getState().settings.editGridDotSize).toBe(14);
      expect(within(popover).getByText('14 px')).toBeInTheDocument();

      // Change opacity
      const opacitySlider = within(popover).getByLabelText('Opacidad') as HTMLInputElement;
      fireEvent.change(opacitySlider, { target: { value: '42' } });
      expect(useStarlightStore.getState().settings.editGridOpacity).toBe(0.42);
      expect(within(popover).getByText('42 %')).toBeInTheDocument();

      // Change color via Acento and custom swatch
      await user.click(within(popover).getByRole('button', { name: 'Acento' }));
      expect(useStarlightStore.getState().settings.editGridColor).toBe('accent');

      const firstSwatch = EDIT_GRID_COLOR_SWATCHES[3]!;
      await user.click(within(popover).getByRole('button', { name: `Color ${firstSwatch.label}` }));
      expect(useStarlightStore.getState().settings.editGridColor).toBe(firstSwatch.hex);

      // Toggle wave off
      const waveSwitch = within(popover).getByRole('switch', { name: 'Onda al entrar' });
      expect(waveSwitch).toHaveAttribute('aria-checked', 'true');
      await user.click(waveSwitch);
      expect(useStarlightStore.getState().settings.editGridWave).toBe(false);
      expect(container.querySelector('[data-constellation-grid="true"]')).toHaveAttribute(
        'data-grid-wave',
        'false',
      );
      expect(document.documentElement.getAttribute('data-edit-grid-wave')).toBe('false');

      // Reset to defaults
      await user.click(within(popover).getByRole('button', { name: 'Restablecer' }));
      expect(useStarlightStore.getState().settings).toMatchObject(DEFAULT_EDIT_GRID);
      expect(container.querySelector('[data-constellation-grid="true"]')).toHaveAttribute(
        'data-grid-style',
        'dots',
      );

      // Escape closes the popover WITHOUT exiting edit mode
      fireEvent.keyDown(window, { key: 'Escape' });
      await waitFor(() => {
        expect(screen.queryByRole('dialog', { name: 'Personalizar cuadrícula' })).toBeNull();
      });
      expect(useStarlightStore.getState().editMode).toBe(true);
      expect(screen.getByRole('button', { name: 'Listo' })).toBeInTheDocument();
    });
  });

  describe('EditGridSettings en Ajustes → Apariencia', () => {
    it('renderiza la vista previa y controles, actualiza el store y restablece valores', async () => {
      const user = userEvent.setup();
      render(<EditGridSettings />);

      const preview = screen.getByRole('img', { name: /Vista previa de cuadrícula/i });
      expect(preview).toHaveAttribute('data-edit-grid-preview', 'true');
      expect(preview).toHaveAttribute('data-grid-style', 'dots');

      // Size slider is enabled for dots and disabled for squares
      const sizeSlider = screen.getByLabelText('Tamaño de marca') as HTMLInputElement;
      expect(sizeSlider).not.toBeDisabled();
      fireEvent.change(sizeSlider, { target: { value: '12' } });
      expect(useStarlightStore.getState().settings.editGridDotSize).toBe(12);

      await user.click(screen.getByRole('button', { name: 'Cuadrados' }));
      expect(useStarlightStore.getState().settings.editGridStyle).toBe('squares');
      expect(preview).toHaveAttribute('data-grid-style', 'squares');
      expect(sizeSlider).toBeDisabled();

      // Switch to Cruces -> size slider enabled again
      await user.click(screen.getByRole('button', { name: 'Cruces' }));
      expect(useStarlightStore.getState().settings.editGridStyle).toBe('cross');
      expect(sizeSlider).not.toBeDisabled();

      // Opacity
      const opacitySlider = screen.getByLabelText('Opacidad') as HTMLInputElement;
      fireEvent.change(opacitySlider, { target: { value: '60' } });
      expect(useStarlightStore.getState().settings.editGridOpacity).toBe(0.6);

      // Color modes & swatches & color input
      await user.click(screen.getByRole('button', { name: 'Acento' }));
      expect(useStarlightStore.getState().settings.editGridColor).toBe('accent');

      const colorInput = screen.getByLabelText('Elegir color personalizado para la cuadrícula');
      fireEvent.change(colorInput, { target: { value: '#123456' } });
      expect(useStarlightStore.getState().settings.editGridColor).toBe('#123456');

      // Wave switch
      const waveSwitch = screen.getByRole('switch', {
        name: 'Onda de constelación al entrar en modo edición',
      });
      await user.click(waveSwitch);
      expect(useStarlightStore.getState().settings.editGridWave).toBe(false);

      // Reset
      await user.click(screen.getByRole('button', { name: 'Restablecer cuadrícula' }));
      expect(useStarlightStore.getState().settings).toMatchObject(DEFAULT_EDIT_GRID);
      expect(preview).toHaveAttribute('data-grid-style', 'dots');
    });

    it('se muestra dentro de Ajustes → Apariencia al abrir Ajustes en BaseApp', async () => {
      const user = userEvent.setup();
      render(<BaseApp />);

      await user.click(await screen.findByRole('button', { name: 'Ajustes' }));
      expect(
        screen.getByText('Vista previa de cuadrícula en modo edición'),
      ).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Restablecer cuadrícula' })).toBeInTheDocument();
    });
  });
});
