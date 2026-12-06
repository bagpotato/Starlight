import { useEffect, useLayoutEffect, useState, type RefObject } from 'react';

export type PanelOriginKey =
  | 'palette'
  | 'settings'
  | 'widgets'
  | 'history'
  | 'bookmarks'
  | 'downloads'
  | 'ai'
  | 'editGrid';

export interface OriginRect {
  left: number;
  top: number;
  width: number;
  height: number;
  borderRadius?: number;
}

const originStore = new Map<PanelOriginKey, OriginRect>();

/**
 * Returns true when either the OS prefers-reduced-motion media query or the
 * Starlight `data-reduce-motion="true"` root setting is active.
 */
export function isReducedMotionActive(): boolean {
  if (typeof document !== 'undefined') {
    const root = document.documentElement;
    if (root.dataset.reduceMotion === 'true' || root.getAttribute('data-reduce-motion') === 'true') {
      return true;
    }
  }
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }
  return false;
}

/**
 * Records the bounding box (and optional border radius) of a trigger button or
 * rect so the opening panel can perform a Button-to-Panel FLIP entrance.
 */
export function recordPanelOrigin(
  key: PanelOriginKey,
  elOrRect: Element | OriginRect | null | undefined,
): void {
  if (!elOrRect) {
    originStore.delete(key);
    return;
  }
  if (typeof (elOrRect as Element).getBoundingClientRect === 'function') {
    const el = elOrRect as Element;
    const box = el.getBoundingClientRect();
    let borderRadius: number | undefined;
    if (typeof window !== 'undefined' && typeof window.getComputedStyle === 'function') {
      const parsed = Number.parseFloat(window.getComputedStyle(el).borderRadius);
      if (Number.isFinite(parsed)) {
        borderRadius = parsed;
      }
    }
    originStore.set(key, {
      left: box.left,
      top: box.top,
      width: box.width,
      height: box.height,
      ...(borderRadius !== undefined ? { borderRadius } : {}),
    });
    return;
  }
  const rect = elOrRect as OriginRect;
  originStore.set(key, {
    left: rect.left,
    top: rect.top,
    width: rect.width,
    height: rect.height,
    ...(rect.borderRadius !== undefined ? { borderRadius: rect.borderRadius } : {}),
  });
}

export function peekPanelOrigin(key: PanelOriginKey): OriginRect | null {
  return originStore.get(key) ?? null;
}

export function consumePanelOrigin(key: PanelOriginKey): OriginRect | null {
  const rect = originStore.get(key) ?? null;
  originStore.delete(key);
  return rect;
}

/**
 * Manages mount/unmount presence with enter -> entered -> exit phases.
 * Immediately unmounts when reduced motion is active or `exitMs <= 0`,
 * and cleanly settles via timer so JSDOM / empty `getAnimations()` never hang.
 */
export function usePresence(
  open: boolean,
  exitMs = 190,
): { mounted: boolean; phase: 'enter' | 'entered' | 'exit' } {
  const reduced = isReducedMotionActive();
  const [mounted, setMounted] = useState<boolean>(open);
  const [phase, setPhase] = useState<'enter' | 'entered' | 'exit'>(() =>
    open ? (reduced ? 'entered' : 'enter') : 'exit',
  );

  useEffect(() => {
    const isReduced = isReducedMotionActive();
    if (open) {
      setMounted(true);
      if (isReduced) {
        setPhase('entered');
        return;
      }
      setPhase('enter');
      if (typeof requestAnimationFrame === 'function') {
        let raf2 = 0;
        const raf1 = requestAnimationFrame(() => {
          raf2 = requestAnimationFrame(() => setPhase('entered'));
        });
        return () => {
          cancelAnimationFrame(raf1);
          if (raf2) cancelAnimationFrame(raf2);
        };
      }
      const timer = setTimeout(() => setPhase('entered'), 0);
      return () => clearTimeout(timer);
    }

    if (!mounted) {
      setPhase('exit');
      return;
    }

    if (isReduced || exitMs <= 0) {
      setPhase('exit');
      setMounted(false);
      return;
    }

    setPhase('exit');
    const timer = setTimeout(() => {
      setMounted(false);
    }, exitMs);
    return () => clearTimeout(timer);
  }, [open, exitMs, mounted]);

  return { mounted, phase };
}

/**
 * Performs a spring-eased Button-to-Panel WAAPI FLIP entrance from an
 * `OriginRect` (or `PanelOriginKey`) to the panel element's layout rect.
 * Safely skips in reduced-motion, JSDOM zero-size rects, or missing WAAPI.
 */
export function useButtonToPanelFlip(
  panelRef: RefObject<HTMLElement | null>,
  originKeyOrRect: PanelOriginKey | OriginRect | null,
  active = true,
): void {
  useLayoutEffect(() => {
    if (!active || !originKeyOrRect) return;

    const origin =
      typeof originKeyOrRect === 'string'
        ? consumePanelOrigin(originKeyOrRect)
        : originKeyOrRect;
    if (!origin) return;
    if (isReducedMotionActive()) return;

    const el = panelRef.current;
    if (!el || typeof el.animate !== 'function') return;

    const target = el.getBoundingClientRect();
    if (target.width <= 0 || target.height <= 0 || origin.width <= 0 || origin.height <= 0) {
      return;
    }

    const dx = origin.left + origin.width / 2 - (target.left + target.width / 2);
    const dy = origin.top + origin.height / 2 - (target.top + target.height / 2);
    const sx = Math.max(0.18, Math.min(2, origin.width / target.width));
    const sy = Math.max(0.18, Math.min(2, origin.height / target.height));

    const fromFrame: Keyframe = {
      transform: `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})`,
      opacity: 0.72,
    };
    const toFrame: Keyframe = {
      transform: 'translate3d(0px, 0px, 0) scale(1, 1)',
      opacity: 1,
    };

    if (origin.borderRadius !== undefined) {
      const targetRadius =
        typeof window !== 'undefined' && typeof window.getComputedStyle === 'function'
          ? window.getComputedStyle(el).borderRadius || '14px'
          : '14px';
      fromFrame.borderRadius = `${origin.borderRadius}px`;
      toFrame.borderRadius = targetRadius;
    }

    let anim: Animation | undefined;
    try {
      anim = el.animate([fromFrame, toFrame], {
        duration: 320,
        easing: 'cubic-bezier(0.22, 1.18, 0.36, 1)',
        fill: 'none',
      });
    } catch {
      return;
    }
    return () => {
      try {
        anim?.cancel();
      } catch {
        // Ignore cleanup errors if element disconnected
      }
    };
  }, [panelRef, originKeyOrRect, active]);
}

export interface SlidingHighlightRect {
  x: number;
  y: number;
  width: number;
  height: number;
  visible: boolean;
  ready: boolean;
}

/**
 * Measures the active descendant matching `activeSelector` inside `containerRef`
 * for spring-sliding highlight pills, updating on `deps` and ResizeObserver.
 */
export function useSlidingHighlight(
  containerRef: RefObject<HTMLElement | null>,
  activeSelector: string,
  deps: readonly unknown[],
): SlidingHighlightRect {
  const [rect, setRect] = useState<SlidingHighlightRect>({
    x: 0,
    y: 0,
    width: 0,
    height: 0,
    visible: false,
    ready: false,
  });

  useLayoutEffect(() => {
    const container = containerRef.current;
    if (!container) {
      setRect((prev) => (prev.visible ? { ...prev, visible: false } : prev));
      return;
    }

    const measure = () => {
      const activeEl = container.querySelector<HTMLElement>(activeSelector);
      if (!activeEl) {
        setRect((prev) => (prev.visible ? { ...prev, visible: false } : prev));
        return;
      }

      let x = 0;
      let y = 0;
      let width = activeEl.offsetWidth;
      let height = activeEl.offsetHeight;

      if (width > 0 && height > 0) {
        if (activeEl.offsetParent === container) {
          x = activeEl.offsetLeft;
          y = activeEl.offsetTop;
        } else {
          const cBox = container.getBoundingClientRect();
          const aBox = activeEl.getBoundingClientRect();
          if (aBox.width > 0 && aBox.height > 0 && cBox.width > 0 && cBox.height > 0) {
            x = aBox.left - cBox.left + container.scrollLeft;
            y = aBox.top - cBox.top + container.scrollTop;
            width = aBox.width;
            height = aBox.height;
          } else {
            x = activeEl.offsetLeft;
            y = activeEl.offsetTop;
          }
        }
      } else {
        const cBox = container.getBoundingClientRect();
        const aBox = activeEl.getBoundingClientRect();
        if (aBox.width > 0 && aBox.height > 0) {
          x = aBox.left - cBox.left + container.scrollLeft;
          y = aBox.top - cBox.top + container.scrollTop;
          width = aBox.width;
          height = aBox.height;
        }
      }

      if (width <= 0 || height <= 0) {
        setRect((prev) => (prev.visible ? { ...prev, visible: false } : prev));
        return;
      }

      setRect((prev) => {
        if (
          prev.visible &&
          prev.x === x &&
          prev.y === y &&
          prev.width === width &&
          prev.height === height
        ) {
          return prev;
        }
        return {
          x,
          y,
          width,
          height,
          visible: true,
          ready: prev.ready,
        };
      });
    };

    measure();
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(measure) : null;
    ro?.observe(container);
    return () => {
      ro?.disconnect();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [containerRef, activeSelector, ...deps]);

  useLayoutEffect(() => {
    if (!rect.visible || rect.ready) return;
    if (typeof requestAnimationFrame === 'function') {
      const id = requestAnimationFrame(() => {
        setRect((prev) => (prev.ready ? prev : { ...prev, ready: true }));
      });
      return () => cancelAnimationFrame(id);
    }
    setRect((prev) => (prev.ready ? prev : { ...prev, ready: true }));
    return undefined;
  }, [rect.visible, rect.ready]);

  return rect;
}

/**
 * Computes a closed cubic-Bezier SVG path for a liquid bulge strip clamped
 * strictly within [0, length] x [0, thickness], with velocity-skewed shoulders.
 */
export function computeLiquidBulgePath(opts: {
  length: number;
  thickness: number;
  center: number;
  bulge: number;
  shoulder?: number;
  velocity?: number;
  orientation: 'horizontal-top' | 'horizontal-bottom' | 'vertical-left' | 'vertical-right';
}): string {
  const L = Number.isFinite(opts.length) && opts.length > 0 ? opts.length : 100;
  const T = Number.isFinite(opts.thickness) && opts.thickness > 0 ? opts.thickness : 20;
  const rawBulge = Number.isFinite(opts.bulge) ? Math.max(0, opts.bulge) : 0;
  const amp = Math.min(T, rawBulge);

  const rawShoulder =
    opts.shoulder !== undefined && Number.isFinite(opts.shoulder) && opts.shoulder > 0
      ? opts.shoulder
      : Math.max(10, Math.min(L * 0.25, 24));
  const vel =
    opts.velocity !== undefined && Number.isFinite(opts.velocity)
      ? Math.max(-1, Math.min(1, opts.velocity / 1200))
      : 0;

  let sL = Math.max(4, rawShoulder * (1 + (vel > 0 ? vel * 0.55 : vel * 0.25)));
  let sR = Math.max(4, rawShoulder * (1 + (vel < 0 ? -vel * 0.55 : -vel * 0.25)));

  if (sL + sR > L) {
    const scale = L / (sL + sR);
    sL *= scale;
    sR *= scale;
  }

  const rawCenter = Number.isFinite(opts.center) ? opts.center : L / 2;
  const cx = Math.min(L - sR, Math.max(sL, rawCenter));
  const a = Math.max(0, cx - sL);
  const b = Math.min(L, cx + sR);

  const f = (n: number) => Number(n.toFixed(2));

  switch (opts.orientation) {
    case 'horizontal-top': {
      const baseY = amp;
      const peakY = 0;
      return [
        `M0 ${f(T)}`,
        `L0 ${f(baseY)}`,
        `L${f(a)} ${f(baseY)}`,
        `C${f(a + sL * 0.45)} ${f(baseY)} ${f(cx - sL * 0.35)} ${f(peakY)} ${f(cx)} ${f(peakY)}`,
        `C${f(cx + sR * 0.35)} ${f(peakY)} ${f(b - sR * 0.45)} ${f(baseY)} ${f(b)} ${f(baseY)}`,
        `L${f(L)} ${f(baseY)}`,
        `L${f(L)} ${f(T)}`,
        'Z',
      ].join(' ');
    }
    case 'horizontal-bottom': {
      const baseY = T - amp;
      const peakY = T;
      return [
        `M0 0`,
        `L${f(L)} 0`,
        `L${f(L)} ${f(baseY)}`,
        `L${f(b)} ${f(baseY)}`,
        `C${f(b - sR * 0.45)} ${f(baseY)} ${f(cx + sR * 0.35)} ${f(peakY)} ${f(cx)} ${f(peakY)}`,
        `C${f(cx - sL * 0.35)} ${f(peakY)} ${f(a + sL * 0.45)} ${f(baseY)} ${f(a)} ${f(baseY)}`,
        `L0 ${f(baseY)}`,
        'Z',
      ].join(' ');
    }
    case 'vertical-left': {
      const baseX = amp;
      const peakX = 0;
      return [
        `M${f(T)} 0`,
        `L${f(baseX)} 0`,
        `L${f(baseX)} ${f(a)}`,
        `C${f(baseX)} ${f(a + sL * 0.45)} ${f(peakX)} ${f(cx - sL * 0.35)} ${f(peakX)} ${f(cx)}`,
        `C${f(peakX)} ${f(cx + sR * 0.35)} ${f(baseX)} ${f(b - sR * 0.45)} ${f(baseX)} ${f(b)}`,
        `L${f(baseX)} ${f(L)}`,
        `L${f(T)} ${f(L)}`,
        'Z',
      ].join(' ');
    }
    case 'vertical-right': {
      const baseX = T - amp;
      const peakX = T;
      return [
        `M0 0`,
        `L${f(baseX)} 0`,
        `L${f(baseX)} ${f(a)}`,
        `C${f(baseX)} ${f(a + sL * 0.45)} ${f(peakX)} ${f(cx - sL * 0.35)} ${f(peakX)} ${f(cx)}`,
        `C${f(peakX)} ${f(cx + sR * 0.35)} ${f(baseX)} ${f(b - sR * 0.45)} ${f(baseX)} ${f(b)}`,
        `L${f(baseX)} ${f(L)}`,
        `L0 ${f(L)}`,
        'Z',
      ].join(' ');
    }
  }
}
