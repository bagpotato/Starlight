import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { EmptySpaceState } from '../base/EmptySpaceState';
import {
  clearLiquidGlassMapCache,
  computeRoundedRectSdfAndNormal,
  computeSnellRefraction,
  generateLiquidGlassMaps,
} from '../base/liquidGlass';
import { createSeedState } from '../store/seedData';
import { resetStoreRuntimeForTests, useStarlightStore } from '../store/useStarlightStore';

function seedStore() {
  window.localStorage.clear();
  resetStoreRuntimeForTests();
  const seed = createSeedState();
  useStarlightStore.setState({
    hydrated: true,
    profiles: seed.profiles,
    spaces: seed.spaces,
    activeSpaceId: seed.activeSpaceId,
    cards: seed.cards,
    settings: { ...seed.settings, reduceMotion: false, tourCompleted: true },
  });
}

describe('Liquid Glass óptico (sin blur ni feGaussianBlur)', () => {
  beforeEach(() => {
    seedStore();
    clearLiquidGlassMapCache();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  describe('computeRoundedRectSdfAndNormal', () => {
    it('calcula distancia firmada exacta y normales unitarias simétricas en bordes y esquinas', () => {
      const w = 520;
      const h = 308;
      const r = 26;

      // Center is well inside
      const center = computeRoundedRectSdfAndNormal(w / 2, h / 2, w, h, r);
      expect(center.sdf).toBeLessThan(0);

      // Cardinal edges have sdf === 0 and exact opposite unit normals
      const top = computeRoundedRectSdfAndNormal(w / 2, 0, w, h, r);
      const bottom = computeRoundedRectSdfAndNormal(w / 2, h, w, h, r);
      const left = computeRoundedRectSdfAndNormal(0, h / 2, w, h, r);
      const right = computeRoundedRectSdfAndNormal(w, h / 2, w, h, r);

      expect(top.sdf).toBeCloseTo(0, 6);
      expect(bottom.sdf).toBeCloseTo(0, 6);
      expect(left.sdf).toBeCloseTo(0, 6);
      expect(right.sdf).toBeCloseTo(0, 6);

      expect(top.nx).toBeCloseTo(0, 6);
      expect(top.ny).toBeCloseTo(-1, 6);
      expect(bottom.nx).toBeCloseTo(0, 6);
      expect(bottom.ny).toBeCloseTo(1, 6);
      expect(left.nx).toBeCloseTo(-1, 6);
      expect(left.ny).toBeCloseTo(0, 6);
      expect(right.nx).toBeCloseTo(1, 6);
      expect(right.ny).toBeCloseTo(0, 6);

      // Symmetric corner arc normals
      const d = 10;
      const tl = computeRoundedRectSdfAndNormal(d, d, w, h, r);
      const tr = computeRoundedRectSdfAndNormal(w - d, d, w, h, r);
      const bl = computeRoundedRectSdfAndNormal(d, h - d, w, h, r);
      const br = computeRoundedRectSdfAndNormal(w - d, h - d, w, h, r);

      expect(tl.sdf).toBeCloseTo(tr.sdf, 6);
      expect(tl.sdf).toBeCloseTo(bl.sdf, 6);
      expect(tl.sdf).toBeCloseTo(br.sdf, 6);
      expect(tl.nx).toBeCloseTo(-tr.nx, 6);
      expect(tl.ny).toBeCloseTo(tr.ny, 6);
      expect(tl.ny).toBeCloseTo(-bl.ny, 6);
      expect(Math.hypot(tl.nx, tl.ny)).toBeCloseTo(1, 6);
      expect(Math.hypot(br.nx, br.ny)).toBeCloseTo(1, 6);
    });
  });

  describe('computeSnellRefraction', () => {
    it('devuelve exactamente 0 en el centro plano (t >= 1) y decrece monótonamente en el bisel (0 < t < 1)', () => {
      expect(computeSnellRefraction(1)).toBe(0);
      expect(computeSnellRefraction(1.5)).toBe(0);
      expect(computeSnellRefraction(10)).toBe(0);

      const samples = [0.02, 0.05, 0.1, 0.2, 0.35, 0.5, 0.7, 0.85, 0.95];
      let prev = Infinity;
      for (const t of samples) {
        const disp = computeSnellRefraction(t, 1.52, 26);
        expect(disp).toBeGreaterThan(0);
        expect(disp).toBeLessThan(prev);
        prev = disp;
      }
    });

    it('produce desplazamientos simétricos para puntos opuestos del bisel', () => {
      const w = 400;
      const h = 240;
      const r = 24;
      const bezel = 30;
      const leftPt = computeRoundedRectSdfAndNormal(8, h / 2, w, h, r);
      const rightPt = computeRoundedRectSdfAndNormal(w - 8, h / 2, w, h, r);

      const dispLeft = computeSnellRefraction(-leftPt.sdf / bezel);
      const dispRight = computeSnellRefraction(-rightPt.sdf / bezel);
      expect(dispLeft).toBeCloseTo(dispRight, 6);
      expect(-leftPt.nx * dispLeft).toBeCloseTo(-(-rightPt.nx * dispRight), 6);
    });

    it('retorna null con elegancia en entornos sin Canvas2D (jsdom)', () => {
      vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
      expect(generateLiquidGlassMaps({ width: 520, height: 308 })).toBeNull();
    });
  });

  describe('EmptySpaceState y liquidGlass.css', () => {
    it('renderiza data-liquid-glass="true", <filter> con <feDisplacementMap> y cero <feGaussianBlur>', () => {
      vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
      const { container } = render(
        <EmptySpaceState
          onOpenUrl={vi.fn()}
          onAddWidget={vi.fn()}
          onUseTemplate={vi.fn()}
        />,
      );

      const card = container.querySelector('.sl-empty-space-card') as HTMLElement | null;
      expect(card).not.toBeNull();
      expect(card).toHaveAttribute('data-liquid-glass', 'true');

      const svg = container.querySelector('svg.sl-liquid-glass-defs');
      expect(svg).not.toBeNull();
      const filter = svg!.querySelector('filter');
      expect(filter).not.toBeNull();
      expect(filter!.id).toMatch(/^sl-lg-/);

      const dispMaps = filter!.querySelectorAll('feDisplacementMap');
      expect(dispMaps.length).toBe(3);
      expect(container.querySelectorAll('feGaussianBlur')).toHaveLength(0);
    });

    it('mantiene intactos el texto, envío de URL y botones de widget/plantilla', async () => {
      vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
      const user = userEvent.setup();
      const onOpenUrl = vi.fn();
      const onAddWidget = vi.fn();
      const onUseTemplate = vi.fn();

      const { container } = render(
        <EmptySpaceState
          onOpenUrl={onOpenUrl}
          onAddWidget={onAddWidget}
          onUseTemplate={onUseTemplate}
        />,
      );

      expect(
        screen.getByText(
          'Este espacio está vacío. Escribe una dirección o pulsa Ctrl+K para abrir tu primera tarjeta.',
        ),
      ).toBeInTheDocument();

      const input = screen.getByLabelText('Escribe una dirección o búsqueda');
      await user.type(input, 'starlight.dev');
      await user.click(screen.getByRole('button', { name: 'Abrir' }));
      expect(onOpenUrl).toHaveBeenCalledWith('starlight.dev');

      await user.click(screen.getByRole('button', { name: 'Añadir widget' }));
      expect(onAddWidget).toHaveBeenCalledTimes(1);

      await user.click(screen.getByRole('button', { name: 'Usar plantilla' }));
      expect(onUseTemplate).toHaveBeenCalledTimes(1);

      // Pointer specular tracking updates CSS variables cleanly
      const card = container.querySelector('.sl-empty-space-card') as HTMLElement;
      vi.spyOn(card, 'getBoundingClientRect').mockReturnValue({
        x: 0,
        y: 0,
        left: 0,
        top: 0,
        right: 520,
        bottom: 308,
        width: 520,
        height: 308,
        toJSON: () => ({}),
      });
      fireEvent(
        card,
        new MouseEvent('pointermove', { bubbles: true, clientX: 260, clientY: 154 }),
      );
      expect(card.style.getPropertyValue('--lg-x')).toBe('50.0%');
      expect(card.style.getPropertyValue('--lg-y')).toBe('50.0%');
      expect(card.style.getPropertyValue('--lg-active')).toBe('1');
      fireEvent(card, new MouseEvent('pointerout', { bubbles: true }));
      fireEvent.pointerLeave(card);
      expect(card.style.getPropertyValue('--lg-active')).toBe('0');
    });

    it('garantiza cero llamadas a blur( en liquidGlass.css', async () => {
      const fsModuleName = 'node:fs';
      const pathModuleName = 'node:path';
      const fs = (await import(/* @vite-ignore */ fsModuleName)) as {
        readFileSync: (filePath: string, encoding: 'utf8') => string;
      };
      const path = (await import(/* @vite-ignore */ pathModuleName)) as {
        resolve: (...segments: string[]) => string;
      };
      const cwd = (globalThis as unknown as { process: { cwd(): string } }).process.cwd();
      const css = fs.readFileSync(path.resolve(cwd, 'src/base/liquidGlass.css'), 'utf8');
      expect(css.length).toBeGreaterThan(200);
      expect(css).not.toMatch(/blur\(/i);
      expect(css).toContain('in oklab');
      expect(css).toContain('contrast-color(var(--sl-accent))');
      expect(css).toContain('isolation: isolate');
    });
  });
});
