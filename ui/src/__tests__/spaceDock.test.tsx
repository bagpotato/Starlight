import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { SpaceDock } from '../base/SpaceDock';
import {
  DOCK_CR,
  clampBeadX,
  computeBarPath,
  computeDockWidth,
  computeShoulders,
  fallbackTabCenters,
  findNearestIndex,
} from '../base/spaceDockGeometry';
import type { Space } from '../types/model';

const SAMPLE_SPACES: Space[] = [
  { id: 'sp-1', profileId: 'default', name: 'Inicio', accent: '#2F66F5', order: 0, layouts: {} },
  { id: 'sp-2', profileId: 'default', name: 'Desarrollo', accent: '#7C5CFF', order: 1, layouts: {} },
  { id: 'sp-3', profileId: 'default', name: 'Estudio', accent: '#0E9F8E', order: 2, layouts: {} },
  { id: 'sp-4', profileId: 'default', name: 'Ocio', accent: '#E8860C', order: 3, layouts: {} },
  { id: 'sp-5', profileId: 'priv-1', name: 'Privado', accent: '#172033', order: 4, layouts: {} },
];

afterEach(() => {
  delete document.documentElement.dataset.reduceMotion;
  delete document.documentElement.dataset.theme;
});

describe('spaceDockGeometry', () => {
  it('devuelve 440 px para 5 espacios y evita cruces o huecos fuera de la barra en extremos', () => {
    expect(computeDockWidth(5)).toBe(440);

    for (const width of [220, 292, 440, 680]) {
      for (const rawX of [-500, 0, DOCK_CR, width / 2, width - DOCK_CR, width + 500]) {
        for (const vel of [-2400, -900, 0, 900, 2400]) {
          const { sL, sR } = computeShoulders(vel);
          const { d, cx, a0, b0 } = computeBarPath(width, rawX, sL, sR);

          expect(d).not.toContain('NaN');
          expect(Number.isFinite(cx)).toBe(true);
          expect(a0).toBeGreaterThanOrEqual(DOCK_CR - 1e-6);
          expect(b0).toBeLessThanOrEqual(width - DOCK_CR + 1e-6);
          expect(a0).toBeLessThan(cx);
          expect(cx).toBeLessThan(b0);
        }
      }
    }
  });

  it('estira el hombro trasero según la dirección de la velocidad', () => {
    const movingRight = computeShoulders(1400);
    expect(movingRight.sL).toBeGreaterThan(movingRight.sR);

    const movingLeft = computeShoulders(-1400);
    expect(movingLeft.sR).toBeGreaterThan(movingLeft.sL);
  });

  it('encuentra el espacio más cercano dado un desplazamiento X', () => {
    const centers = fallbackTabCenters(440, 5);
    expect(findNearestIndex((centers[0] ?? 0) - 30, centers)).toBe(0);
    expect(findNearestIndex((centers[2] ?? 0) + 4, centers)).toBe(2);
    expect(findNearestIndex((centers[4] ?? 0) + 80, centers)).toBe(4);
    expect(clampBeadX(9999, 440)).toBeLessThan(440 - DOCK_CR);
  });
});

describe('SpaceDock', () => {
  it('renderiza tablist con roles tab, gota decorativa, espacio privado y botón "+" externo', () => {
    const onSwitchSpace = vi.fn();
    const onCreateSpace = vi.fn();
    const privateIds = new Set(['sp-5']);

    render(
      <SpaceDock
        spaces={SAMPLE_SPACES}
        activeSpaceId="sp-1"
        privateSpaceIds={privateIds}
        onSwitchSpace={onSwitchSpace}
        onCreateSpace={onCreateSpace}
      />,
    );

    const tablist = screen.getByRole('tablist', { name: 'Espacios' });
    expect(tablist).toBeInTheDocument();

    const tabs = screen.getAllByRole('tab');
    expect(tabs).toHaveLength(5);
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[0]).toHaveAttribute('tabindex', '0');
    expect(tabs[1]).toHaveAttribute('aria-selected', 'false');
    expect(tabs[1]).toHaveAttribute('tabindex', '-1');
    expect(tabs[4]).toHaveAttribute('data-private', 'true');

    const bead = screen.getByTestId('space-dock-bead');
    expect(bead).toHaveAttribute('aria-hidden', 'true');
    expect(bead).toHaveAttribute('tabindex', '-1');

    const addBtn = screen.getByRole('button', { name: 'Crear nuevo espacio' });
    expect(tablist.closest('.sl-space-dock')?.contains(addBtn)).toBe(false);
    fireEvent.click(addBtn);
    expect(onCreateSpace).toHaveBeenCalledTimes(1);
  });

  it('soporta navegación por teclado con ArrowRight, ArrowLeft, Home y End', () => {
    const onSwitchSpace = vi.fn();

    render(
      <SpaceDock
        spaces={SAMPLE_SPACES}
        activeSpaceId="sp-2"
        onSwitchSpace={onSwitchSpace}
        onCreateSpace={vi.fn()}
      />,
    );

    const tablist = screen.getByRole('tablist', { name: 'Espacios' });
    const tabs = screen.getAllByRole('tab');

    fireEvent.keyDown(tablist, { key: 'ArrowRight' });
    expect(onSwitchSpace).toHaveBeenLastCalledWith('sp-3');
    expect(tabs[2]).toHaveFocus();

    fireEvent.keyDown(tablist, { key: 'ArrowLeft' });
    expect(onSwitchSpace).toHaveBeenLastCalledWith('sp-1');
    expect(tabs[0]).toHaveFocus();

    fireEvent.keyDown(tablist, { key: 'End' });
    expect(onSwitchSpace).toHaveBeenLastCalledWith('sp-5');
    expect(tabs[4]).toHaveFocus();

    fireEvent.keyDown(tablist, { key: 'Home' });
    expect(onSwitchSpace).toHaveBeenLastCalledWith('sp-1');
    expect(tabs[0]).toHaveFocus();
  });

  it('arrastra la gota y encaja en el espacio más cercano al soltar', () => {
    const onSwitchSpace = vi.fn();

    render(
      <SpaceDock
        spaces={SAMPLE_SPACES}
        activeSpaceId="sp-1"
        onSwitchSpace={onSwitchSpace}
        onCreateSpace={vi.fn()}
      />,
    );

    const dockEl = screen.getByRole('tablist', { name: 'Espacios' }).closest('.sl-space-dock') as HTMLDivElement;
    vi.spyOn(dockEl, 'getBoundingClientRect').mockReturnValue({
      x: 0,
      y: 0,
      left: 0,
      top: 0,
      right: 440,
      bottom: 112,
      width: 440,
      height: 112,
      toJSON: () => ({}),
    });

    const bead = screen.getByTestId('space-dock-bead');
    const centers = fallbackTabCenters(440, 5);
    const dispatchPointer = (type: string, clientX: number) => {
      const ev = new MouseEvent(type, { bubbles: true, cancelable: true, button: 0, clientX });
      fireEvent(bead, ev);
    };

    dispatchPointer('pointerdown', centers[0] ?? 70);
    dispatchPointer('pointermove', (centers[3] ?? 290) + 2);
    expect(screen.getAllByRole('tab')[3]).toHaveAttribute('aria-selected', 'true');

    dispatchPointer('pointerup', (centers[3] ?? 290) + 2);
    expect(onSwitchSpace).toHaveBeenCalledWith('sp-4');
  });

  it('con reduceMotion activo salta al instante sin deformar la gota', () => {
    document.documentElement.dataset.reduceMotion = 'true';
    const onSwitchSpace = vi.fn();

    const { rerender } = render(
      <SpaceDock
        spaces={SAMPLE_SPACES}
        activeSpaceId="sp-1"
        onSwitchSpace={onSwitchSpace}
        onCreateSpace={vi.fn()}
      />,
    );

    const bead = screen.getByTestId('space-dock-bead');
    const initialTransform = bead.style.transform;

    rerender(
      <SpaceDock
        spaces={SAMPLE_SPACES}
        activeSpaceId="sp-4"
        onSwitchSpace={onSwitchSpace}
        onCreateSpace={vi.fn()}
      />,
    );

    expect(bead.style.transform).not.toBe(initialTransform);
    expect(bead.style.transform).toContain('scale(1, 1)');
  });
});
