import { act, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SpaceDock } from '../base/SpaceDock';
import {
  FALLBACK_DT,
  GLOW_W,
  MAX_DT,
  clampDt,
  computeGlowFrame,
  isSettled,
  retargetSpring,
  stepSpring,
  type SpringState,
} from '../base/spaceDockMotion';
import { computeBarPath, DOCK_CR, fallbackTabCenters } from '../base/spaceDockGeometry';
import type { Space } from '../types/model';

const SPACES: Space[] = [
  { id: 'sp-1', profileId: 'default', name: 'Inicio', accent: '#2F66F5', order: 0, layouts: {} },
  { id: 'sp-2', profileId: 'default', name: 'Trabajo', accent: '#7C5CFF', order: 1, layouts: {} },
  { id: 'sp-3', profileId: 'default', name: 'Estudio', accent: '#0E9F8E', order: 2, layouts: {} },
  { id: 'sp-4', profileId: 'default', name: 'Ocio', accent: '#E8860C', order: 3, layouts: {} },
  { id: 'sp-5', profileId: 'default', name: 'Privado', accent: '#172033', order: 4, layouts: {} },
];

describe('spaceDockMotion helpers', () => {
  it('limita el paso de tiempo y usa un valor seguro si falta', () => {
    expect(clampDt(1016, 1000)).toBeCloseTo(0.016, 5);
    expect(clampDt(5000, 1000)).toBe(MAX_DT);
    expect(clampDt(1000, 1000)).toBe(FALLBACK_DT);
    expect(clampDt(Number.NaN, 1000)).toBe(FALLBACK_DT);
  });

  it('el muelle converge, se asienta exactamente en el objetivo y no se pasa de forma descontrolada', () => {
    let s: SpringState = { x: 0, v: 0, target: 300 };
    let steps = 0;
    let maxX = 0;
    let settled = false;
    while (!settled && steps < 400) {
      const r = stepSpring(s, 1 / 60);
      s = r;
      settled = r.settled;
      maxX = Math.max(maxX, r.x);
      steps += 1;
    }
    expect(settled).toBe(true);
    expect(s.x).toBe(300);
    expect(s.v).toBe(0);
    // ≈ 280 ms nominal; must settle well under a second at 60 fps.
    expect(steps).toBeLessThan(60);
    expect(maxX).toBeLessThan(330);
  });

  it('al cambiar de objetivo hereda posición y velocidad (sin saltos)', () => {
    let s: SpringState = { x: 0, v: 0, target: 300 };
    for (let i = 0; i < 6; i += 1) s = stepSpring(s, 1 / 60);
    const before = { ...s };
    expect(before.v).toBeGreaterThan(0);

    const re = retargetSpring(before, 50);
    expect(re.x).toBe(before.x);
    expect(re.v).toBe(before.v);
    expect(re.target).toBe(50);

    // Next frame continues from the same place: displacement bounded by v*dt.
    const next = stepSpring(re, 1 / 60);
    expect(Math.abs(next.x - before.x)).toBeLessThan(Math.abs(before.v) / 60 + 1);
  });

  it('isSettled respeta los umbrales de distancia y velocidad', () => {
    expect(isSettled(100, 0, 100.2)).toBe(true);
    expect(isSettled(100, 10, 100)).toBe(false);
    expect(isSettled(99, 0, 100)).toBe(false);
  });

  it('el halo sigue a cx solo con transform y se estira con la velocidad', () => {
    const rest = computeGlowFrame(200, 0);
    expect(rest.transform).toContain(`translate3d(${200 - GLOW_W / 2}px, 0, 0)`);
    expect(rest.transform).toContain('scale(1.000, 1.000)');

    const fast = computeGlowFrame(200, 2800);
    expect(fast.transform).toContain('scale(1.180, 0.920)');
    expect(fast.opacity).toBeGreaterThan(rest.opacity);

    const reduced = computeGlowFrame(200, 2800, true);
    expect(reduced.transform).toContain('scale(1.000, 1.000)');
    expect(computeGlowFrame(Number.NaN, Number.NaN).transform).not.toContain('NaN');
  });
});

describe('SpaceDock animación', () => {
  let clock = 0;
  let queue: Array<{ id: number; cb: FrameRequestCallback }> = [];
  let nextId = 1;
  let rafCalls = 0;

  const flushFrames = (count: number) => {
    for (let i = 0; i < count && queue.length > 0; i += 1) {
      clock += 16;
      const batch = queue;
      queue = [];
      act(() => {
        for (const { cb } of batch) cb(clock);
      });
    }
  };

  beforeEach(() => {
    clock = 1000;
    queue = [];
    nextId = 1;
    rafCalls = 0;
    vi.spyOn(performance, 'now').mockImplementation(() => clock);
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      rafCalls += 1;
      const id = nextId++;
      queue.push({ id, cb });
      return id;
    });
    vi.stubGlobal('cancelAnimationFrame', (id: number) => {
      queue = queue.filter((f) => f.id !== id);
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    delete document.documentElement.dataset.reduceMotion;
  });

  const beadX = (bead: HTMLElement): number => {
    const m = /translate\((-?[\d.]+)px/.exec(bead.style.transform);
    return m ? Number(m[1]) : Number.NaN;
  };

  it('renderiza el halo decorativo sin eventos de puntero y lo coloca bajo la gota', () => {
    render(<SpaceDock spaces={SPACES} activeSpaceId="sp-1" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    const glow = screen.getByTestId('space-dock-glow');
    expect(glow).toHaveAttribute('aria-hidden', 'true');
    expect(glow).toHaveClass('sl-space-dock-glow');
    const c0 = fallbackTabCenters(440, 5)[0] ?? 0;
    expect(glow.style.transform).toContain(`translate3d(${Math.round((c0 - GLOW_W / 2) * 100) / 100}px`);
  });

  it('anima con muelle al cambiar de espacio, hereda la velocidad en cambios rápidos y detiene rAF al asentarse', () => {
    const { rerender } = render(
      <SpaceDock spaces={SPACES} activeSpaceId="sp-1" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />,
    );
    const bead = screen.getByTestId('space-dock-bead');
    const glow = screen.getByTestId('space-dock-glow');
    flushFrames(5);
    const startX = beadX(bead);

    rerender(<SpaceDock spaces={SPACES} activeSpaceId="sp-5" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    // No snap on switch: the bead is still at the start before any frame runs.
    expect(beadX(bead)).toBe(startX);

    flushFrames(4);
    const midX = beadX(bead);
    expect(midX).toBeGreaterThan(startX);
    // While moving, the bead deforms and the glow stretches.
    expect(bead.style.transform).not.toContain('scale(1, 1)');
    expect(glow.style.transform).not.toContain('scale(1.000, 1.000)');

    // Rapid switch back: continues from the current position without a jump.
    rerender(<SpaceDock spaces={SPACES} activeSpaceId="sp-2" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    expect(beadX(bead)).toBe(midX);
    flushFrames(1);
    expect(Math.abs(beadX(bead) - midX)).toBeLessThan(60);

    flushFrames(200);
    expect(queue).toHaveLength(0);
    const target = (fallbackTabCenters(440, 5)[1] ?? 0) - 26;
    expect(beadX(bead)).toBeCloseTo(target, 5);
    expect(bead.style.transform).toContain('scale(1, 1)');

    const callsAfterSettle = rafCalls;
    flushFrames(10);
    expect(rafCalls).toBe(callsAfterSettle);
  });

  it('cruza el icono de la gota al cambiar de espacio', () => {
    const { rerender, container } = render(
      <SpaceDock spaces={SPACES} activeSpaceId="sp-1" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />,
    );
    const bead = screen.getByTestId('space-dock-bead');
    expect(bead.querySelectorAll('.sl-bead-icon')).toHaveLength(1);
    expect(bead.querySelector('.sl-bead-icon')).toHaveAttribute('data-phase', 'rest');

    rerender(<SpaceDock spaces={SPACES} activeSpaceId="sp-2" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    const layers = bead.querySelectorAll('.sl-bead-icon');
    expect(layers).toHaveLength(2);
    expect(layers[0]).toHaveAttribute('data-phase', 'out');
    expect(layers[0]?.querySelector('svg')).toHaveAttribute('data-icon', 'home');
    expect(layers[1]).toHaveAttribute('data-phase', 'in');
    expect(layers[1]?.querySelector('svg')).toHaveAttribute('data-icon', 'work');

    // Icons expose part classes for micro-animations.
    expect(container.querySelector('.sl-ico-home-door')).not.toBeNull();
    expect(container.querySelector('.sl-ico-work-handle')).not.toBeNull();
    expect(container.querySelector('.sl-ico-study-left')).not.toBeNull();
    expect(container.querySelector('.sl-ico-play-tri')).not.toBeNull();
    expect(container.querySelector('.sl-ico-lock-shackle, .sl-ico-grid-piece')).not.toBeNull();
  });

  it('con reduceMotion: salto instantáneo, sin rAF, sin deformación ni capa de salida del icono', () => {
    document.documentElement.dataset.reduceMotion = 'true';
    const { rerender } = render(
      <SpaceDock spaces={SPACES} activeSpaceId="sp-1" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />,
    );
    const bead = screen.getByTestId('space-dock-bead');
    const glow = screen.getByTestId('space-dock-glow');
    flushFrames(5);
    const callsBefore = rafCalls;

    rerender(<SpaceDock spaces={SPACES} activeSpaceId="sp-4" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    expect(rafCalls).toBe(callsBefore);
    expect(queue).toHaveLength(0);
    const target = (fallbackTabCenters(440, 5)[3] ?? 0) - 26;
    expect(beadX(bead)).toBeCloseTo(target, 5);
    expect(bead.style.transform).toContain('scale(1, 1)');
    expect(glow.style.transform).toContain('scale(1.000, 1.000)');

    const layers = bead.querySelectorAll('.sl-bead-icon');
    expect(layers).toHaveLength(1);
    expect(layers[0]).toHaveAttribute('data-phase', 'rest');
  });

  it('el botón "+" externo lleva la clase de micro-animación', () => {
    render(<SpaceDock spaces={SPACES} activeSpaceId="sp-1" onSwitchSpace={vi.fn()} onCreateSpace={vi.fn()} />);
    expect(screen.getByRole('button', { name: 'Crear nuevo espacio' })).toHaveClass('sl-im-plus');
  });

  it('computeBarPath cae al ancho seguro para anchos estrechos en (44, 121.7] sin auto-intersección (B14)', () => {
    for (const w of [50, 80, 120]) {
      const res = computeBarPath(w, w / 2, 14, 14);
      expect(res.a0).toBeGreaterThanOrEqual(DOCK_CR);
      expect(res.b0).toBeLessThanOrEqual(220 - DOCK_CR);
      expect(res.a0).toBeLessThan(res.b0);
    }
  });
});
