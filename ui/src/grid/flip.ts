const FLIP_DURATION_MS = 220;
const FLIP_EASING = 'cubic-bezier(0.22, 1, 0.36, 1)';

const activeCleanups = new WeakMap<HTMLElement, () => void>();

export function prefersReducedMotion(): boolean {
  if (typeof document !== 'undefined') {
    if (document.documentElement.getAttribute('data-reduce-motion') === 'true') {
      return true;
    }
  }
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }
  return false;
}

export function captureRects(container: HTMLElement): Map<string, DOMRect> {
  const rects = new Map<string, DOMRect>();
  const nodes = container.querySelectorAll<HTMLElement>('[data-card-id]');
  for (const node of nodes) {
    const id = node.dataset['cardId'];
    if (!id) continue;
    rects.set(id, node.getBoundingClientRect());
  }
  return rects;
}

export function playFlip(
  container: HTMLElement,
  prevRects: Map<string, DOMRect>,
  skipIds?: Set<string>,
): void {
  if (prefersReducedMotion() || prevRects.size === 0) {
    return;
  }

  const nodes = container.querySelectorAll<HTMLElement>('[data-card-id]');
  const pending: Array<{
    el: HTMLElement;
    dx: number;
    dy: number;
    sx: number;
    sy: number;
  }> = [];

  for (const el of nodes) {
    const id = el.dataset['cardId'];
    if (!id || skipIds?.has(id)) continue;

    const prev = prevRects.get(id);
    if (!prev) continue;

    // Cancel any in-flight FLIP animation before measuring final position
    const existingCleanup = activeCleanups.get(el);
    if (existingCleanup) {
      existingCleanup();
    }

    const next = el.getBoundingClientRect();
    if (next.width <= 0 || next.height <= 0) continue;

    const dx = prev.left - next.left;
    const dy = prev.top - next.top;
    const sx = prev.width / next.width;
    const sy = prev.height / next.height;

    const moved = Math.abs(dx) >= 0.5 || Math.abs(dy) >= 0.5;
    const scaled = Math.abs(sx - 1) >= 0.01 || Math.abs(sy - 1) >= 0.01;
    if (!moved && !scaled) continue;

    pending.push({ el, dx, dy, sx, sy });
  }

  if (pending.length === 0) {
    return;
  }

  // Invert: immediately place elements back at their previous visual bounds
  for (const { el, dx, dy, sx, sy } of pending) {
    el.style.transition = 'none';
    el.style.transformOrigin = 'top left';
    el.style.willChange = 'transform';
    el.style.transform = `translate3d(${dx}px, ${dy}px, 0) scale(${sx}, ${sy})`;
  }

  // Force a single synchronous reflow so the browser commits the inverted state
  void container.offsetHeight;

  // Play: animate smoothly to final layout position
  for (const { el } of pending) {
    let cleaned = false;
    let fallbackTimer: ReturnType<typeof setTimeout> | null = null;

    const cleanup = () => {
      if (cleaned) return;
      cleaned = true;
      if (fallbackTimer !== null) {
        clearTimeout(fallbackTimer);
        fallbackTimer = null;
      }
      el.removeEventListener('transitionend', onTransitionEnd);
      el.style.transition = '';
      el.style.transform = '';
      el.style.transformOrigin = '';
      el.style.willChange = '';
      if (activeCleanups.get(el) === cleanup) {
        activeCleanups.delete(el);
      }
    };

    const onTransitionEnd = (event: TransitionEvent) => {
      if (event.target === el && event.propertyName === 'transform') {
        cleanup();
      }
    };

    activeCleanups.set(el, cleanup);
    el.addEventListener('transitionend', onTransitionEnd);
    fallbackTimer = setTimeout(cleanup, FLIP_DURATION_MS + 60);

    el.style.transition = `transform ${FLIP_DURATION_MS}ms ${FLIP_EASING}`;
    el.style.transform = 'none';
  }
}
