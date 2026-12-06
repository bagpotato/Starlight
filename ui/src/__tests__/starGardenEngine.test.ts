import { render } from '@testing-library/react';
import { createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { buildSceneLayout, mulberry32, StarGardenEngine } from '../base/starGardenEngine';
import { StarGardenThumb } from '../base/StarGardenThumb';
import { createSeedState, DEFAULT_SETTINGS } from '../store/seedData';
import { applyTheme } from '../theme/applyTheme';
import { STAR_VIDS } from '../theme/starVids';

function createMock2dContext() {
  const grad = { addColorStop: vi.fn() };
  return {
    save: vi.fn(),
    restore: vi.fn(),
    setTransform: vi.fn(),
    clearRect: vi.fn(),
    fillRect: vi.fn(),
    drawImage: vi.fn(),
    beginPath: vi.fn(),
    closePath: vi.fn(),
    moveTo: vi.fn(),
    lineTo: vi.fn(),
    bezierCurveTo: vi.fn(),
    quadraticCurveTo: vi.fn(),
    arc: vi.fn(),
    ellipse: vi.fn(),
    fill: vi.fn(),
    stroke: vi.fn(),
    translate: vi.fn(),
    rotate: vi.fn(),
    scale: vi.fn(),
    fillText: vi.fn(),
    strokeText: vi.fn(),
    createLinearGradient: vi.fn(() => grad),
    createRadialGradient: vi.fn(() => grad),
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    lineCap: 'butt',
    globalAlpha: 1,
    font: '',
    textAlign: 'left',
    textBaseline: 'alphabetic',
    shadowColor: '',
    shadowBlur: 0,
  } as unknown as CanvasRenderingContext2D;
}

describe('mulberry32 & deterministic buildSceneLayout', () => {
  it('produces identical deterministic sequences and layouts for the same seed', () => {
    const r1 = mulberry32(123456);
    const r2 = mulberry32(123456);
    expect([r1(), r1(), r1()]).toEqual([r2(), r2(), r2()]);

    const scene = STAR_VIDS[0]!.scene;
    const a = buildSceneLayout(scene, 1440, 900);
    const b = buildSceneLayout(scene, 1440, 900);
    expect(a.vines.length).toBe(scene.vineCount);
    expect(a.blooms.length).toBe(scene.bloomCount);
    expect(a.butterflies.length).toBe(scene.butterflyCount);
    expect(a.particles.length).toBe(scene.particleCount);
    expect(Array.from(a.vines[0]!.bx)).toEqual(Array.from(b.vines[0]!.bx));
    expect(Array.from(a.vines[0]!.by)).toEqual(Array.from(b.vines[0]!.by));
    expect(a.blooms).toEqual(b.blooms);
    expect(a.particles).toEqual(b.particles);
  });

  it('builds valid distinct layouts for all 11 StarVid scenes', () => {
    const signatures = new Set<string>();
    for (const item of STAR_VIDS) {
      const layout = buildSceneLayout(item.scene, 1280, 720);
      expect(layout.vines.length).toBeGreaterThanOrEqual(5);
      expect(layout.blooms.length).toBeGreaterThanOrEqual(5);
      expect(layout.butterflies.length).toBeGreaterThanOrEqual(1);
      expect(layout.particles.length).toBeGreaterThanOrEqual(24);
      signatures.add(`${layout.vines[0]!.bx[10]!.toFixed(2)},${layout.particles[0]!.baseX.toFixed(2)}`);
    }
    expect(signatures.size).toBe(STAR_VIDS.length);
  });
});

describe('StarGardenEngine lifecycle, crossfade, reduceMotion, and pause', () => {
  let rafCallbacks: Map<number, FrameRequestCallback>;
  let nextRafId: number;
  let origRaf: typeof requestAnimationFrame;
  let origCancelRaf: typeof cancelAnimationFrame;
  let origHiddenDesc: PropertyDescriptor | undefined;

  beforeEach(() => {
    rafCallbacks = new Map();
    nextRafId = 1;
    origRaf = globalThis.requestAnimationFrame;
    origCancelRaf = globalThis.cancelAnimationFrame;
    origHiddenDesc = Object.getOwnPropertyDescriptor(document, 'hidden');

    globalThis.requestAnimationFrame = vi.fn((cb: FrameRequestCallback) => {
      const id = nextRafId++;
      rafCallbacks.set(id, cb);
      return id;
    });
    globalThis.cancelAnimationFrame = vi.fn((id: number) => {
      rafCallbacks.delete(id);
    });
  });

  afterEach(() => {
    globalThis.requestAnimationFrame = origRaf;
    globalThis.cancelAnimationFrame = origCancelRaf;
    if (origHiddenDesc) {
      Object.defineProperty(document, 'hidden', origHiddenDesc);
    } else {
      Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    }
    vi.restoreAllMocks();
  });

  function stepRaf(timestamp: number): void {
    const entries = Array.from(rafCallbacks.entries());
    rafCallbacks.clear();
    for (const [, cb] of entries) cb(timestamp);
  }

  it('gracefully handles null 2d context (jsdom default) without throwing', () => {
    const canvas = document.createElement('canvas');
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
    const engine = new StarGardenEngine(canvas, STAR_VIDS[0]!);
    expect(() => {
      engine.resize(1280, 720);
      engine.setPointer(0.5, -0.25);
      engine.setScene(STAR_VIDS[1]!);
      engine.setPaused(true);
      engine.setPaused(false);
      engine.setReduceMotion(true);
      engine.setReduceMotion(false);
      engine.destroy();
    }).not.toThrow();
  });

  it('renders growth, caches backdrop across frames, throttles steady state, and crossfades on setScene', () => {
    const ctxMap = new WeakMap<HTMLCanvasElement, CanvasRenderingContext2D>();
    const contexts: CanvasRenderingContext2D[] = [];
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
      let ctx = ctxMap.get(this);
      if (!ctx) {
        ctx = createMock2dContext();
        ctxMap.set(this, ctx);
        contexts.push(ctx);
      }
      return ctx;
    });

    const onFrame = vi.fn();
    const canvas = document.createElement('canvas');
    canvas.width = 1280;
    canvas.height = 720;

    const engine = new StarGardenEngine(canvas, STAR_VIDS[0]!, { onFrame });
    expect(engine.isRunning()).toBe(true);
    expect(onFrame).toHaveBeenCalledTimes(1); // initial frame

    const mainCtx = contexts[0]!;
    const backdropCtx = contexts[1]!;
    expect(backdropCtx.createLinearGradient).toHaveBeenCalledTimes(1);

    // Step through growth phase (60fps)
    stepRaf(16);
    stepRaf(32);
    expect(onFrame).toHaveBeenCalledTimes(3);
    // Backdrop was cached — no new linear gradients created during animation frames
    expect(backdropCtx.createLinearGradient).toHaveBeenCalledTimes(1);
    expect(mainCtx.drawImage).toHaveBeenCalled();

    // Advance into steady state (> 3.6s) and verify 30fps throttling skips a 16ms frame
    let ts = 32;
    for (let i = 0; i < 42; i++) {
      ts += 100;
      stepRaf(ts);
    }
    const framesBeforeSteady = onFrame.mock.calls.length;
    stepRaf(ts + 16); // < 33ms in steady state -> skipped
    expect(onFrame.mock.calls.length).toBe(framesBeforeSteady);
    stepRaf(ts + 36); // >= 33ms -> drawn
    expect(onFrame.mock.calls.length).toBe(framesBeforeSteady + 1);

    // Trigger setScene crossfade -> rebuilds backdrop once & renders crossfade frames at 60fps
    engine.setScene(STAR_VIDS[1]!);
    expect(backdropCtx.createLinearGradient).toHaveBeenCalledTimes(2);
    const framesAfterSwitch = onFrame.mock.calls.length;
    stepRaf(ts + 52); // 16ms during crossfade -> runs at 60fps
    expect(onFrame.mock.calls.length).toBe(framesAfterSwitch + 1);

    engine.destroy();
    expect(engine.isRunning()).toBe(false);
  });

  it('halts RAF completely on reduceMotion, paused, and document.hidden visibilitychange', () => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(() => createMock2dContext());
    const onFrame = vi.fn();
    const canvas = document.createElement('canvas');

    // Start in reduceMotion: renders one static fully-bloomed frame and never starts RAF
    const engine = new StarGardenEngine(canvas, STAR_VIDS[5]!, { reduceMotion: true, onFrame });
    expect(onFrame).toHaveBeenCalledTimes(1);
    expect(engine.isRunning()).toBe(false);
    expect(rafCallbacks.size).toBe(0);

    // Disable reduceMotion -> starts RAF
    engine.setReduceMotion(false);
    expect(engine.isRunning()).toBe(true);
    expect(rafCallbacks.size).toBe(1);

    // Pause -> cancels RAF completely
    engine.setPaused(true);
    expect(engine.isRunning()).toBe(false);
    expect(rafCallbacks.size).toBe(0);

    // Resume -> restarts RAF
    engine.setPaused(false);
    expect(engine.isRunning()).toBe(true);

    // Tab becomes hidden -> halts RAF completely
    Object.defineProperty(document, 'hidden', { configurable: true, value: true });
    document.dispatchEvent(new Event('visibilitychange'));
    expect(engine.isRunning()).toBe(false);
    expect(rafCallbacks.size).toBe(0);

    // Tab becomes visible again -> resumes RAF
    Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    document.dispatchEvent(new Event('visibilitychange'));
    expect(engine.isRunning()).toBe(true);

    // Re-enabling reduceMotion -> halts RAF and draws one static frame
    const countBeforeStatic = onFrame.mock.calls.length;
    engine.setReduceMotion(true);
    expect(engine.isRunning()).toBe(false);
    expect(onFrame.mock.calls.length).toBe(countBeforeStatic + 1);

    engine.destroy();
  });
});

describe('StarGardenThumb vector previews', () => {
  it('renders crisp SVG miniatures with unique gradient IDs for all 11 themes', () => {
    const seenBgIds = new Set<string>();
    for (const item of STAR_VIDS) {
      const { container, unmount } = render(
        createElement(StarGardenThumb, { item, className: 'sl-starvid-poster' }),
      );
      const svg = container.querySelector('svg');
      expect(svg).not.toBeNull();
      expect(svg?.getAttribute('viewBox')).toBe('0 0 240 135');
      expect(svg?.getAttribute('data-garden-thumb')).toBe(item.id);
      expect(svg?.getAttribute('class')).toContain('sl-starvid-poster');

      const grad = container.querySelector('linearGradient');
      expect(grad?.id).toBeTruthy();
      seenBgIds.add(grad!.id);

      if (item.scene.motif === 'wordmark') {
        expect(container.querySelector('text')?.textContent).toBe('Starlight');
      }
      unmount();
    }
    expect(seenBgIds.size).toBe(STAR_VIDS.length);
  });
});

describe('applyTheme memoization', () => {
  afterEach(() => {
    document.getElementById('sl-user-css')?.remove();
  });

  it('skips redundant DOM style mutations when theme inputs are unchanged and reapplies on change', () => {
    const space = createSeedState().spaces[0]!;
    applyTheme(DEFAULT_SETTINGS, space, { allowUserCss: true });

    const setPropSpy = vi.spyOn(document.documentElement.style, 'setProperty');
    // Identical call -> memoized no-op
    applyTheme(DEFAULT_SETTINGS, space, { allowUserCss: true });
    expect(setPropSpy).not.toHaveBeenCalled();

    // Changing theme -> applies updates
    applyTheme({ ...DEFAULT_SETTINGS, theme: 'dark' }, space, { allowUserCss: true });
    expect(setPropSpy).toHaveBeenCalled();

    // External DOM mutation invalidates cache and reapplies
    setPropSpy.mockClear();
    document.documentElement.style.setProperty('--sl-accent', '#000000');
    setPropSpy.mockClear();
    applyTheme({ ...DEFAULT_SETTINGS, theme: 'dark' }, space, { allowUserCss: true });
    expect(setPropSpy).toHaveBeenCalled();
  });
});
