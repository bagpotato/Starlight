import { STAR_VIDS, getStarVidById } from '../garden/starVids';

const STORAGE_KEY = 'sl-web-garden';
const PAUSE_KEY = 'sl-web-garden-paused';

const listeners = new Set();

function notify() {
  for (const fn of listeners) {
    try {
      fn();
    } catch {
      // ignore listener errors
    }
  }
}

export function getDefaultGardenId(renderedScheme) {
  return renderedScheme === 'dark' ? 'cobalt-night-star' : 'ivory-indigo-star';
}

export function getGardenId(renderedScheme = 'light') {
  try {
    const saved = window.localStorage.getItem(STORAGE_KEY);
    if (saved && getStarVidById(saved)) return saved;
  } catch {
    // ignore storage failures
  }
  return getDefaultGardenId(renderedScheme);
}

export function setGardenId(id) {
  const item = getStarVidById(id) ?? STAR_VIDS[0];
  try {
    window.localStorage.setItem(STORAGE_KEY, item.id);
  } catch {
    // ignore
  }
  notify();
  return item.id;
}

export function nextGardenId(renderedScheme = 'light') {
  const current = getGardenId(renderedScheme);
  const idx = STAR_VIDS.findIndex((v) => v.id === current);
  const next = STAR_VIDS[(idx + 1) % STAR_VIDS.length] ?? STAR_VIDS[0];
  return setGardenId(next.id);
}

export function isGardenPaused() {
  try {
    const saved = window.localStorage.getItem(PAUSE_KEY);
    if (saved === '1') return true;
    if (saved === '0') return false;
  } catch {
    // ignore
  }
  return typeof window !== 'undefined'
    ? (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false)
    : false;
}

export function toggleGardenPaused() {
  const next = !isGardenPaused();
  try {
    window.localStorage.setItem(PAUSE_KEY, next ? '1' : '0');
  } catch {
    // ignore
  }
  notify();
  return next;
}

export function subscribeGarden(fn) {
  listeners.add(fn);
  const onStorage = (ev) => {
    if (ev.key === STORAGE_KEY || ev.key === PAUSE_KEY) fn();
  };
  window.addEventListener('storage', onStorage);
  return () => {
    listeners.delete(fn);
    window.removeEventListener('storage', onStorage);
  };
}

/**
 * Dynamically tints the website CSS custom properties to match the active floral scene,
 * mixing safely in `oklab` (never `oklch` with neutrals) per modern-web-guidance `color`.
 */
export function applyGardenPalette(gardenId, renderedScheme) {
  const item = getStarVidById(gardenId) ?? STAR_VIDS[0];
  const root = document.documentElement;
  const dark = renderedScheme === 'dark';
  const accent = item.palette.accent;

  root.style.setProperty('--sl-accent', accent);
  root.style.setProperty('--sl-accent-deep', `color-mix(in oklab, ${accent}, #081226 22%)`);
  root.style.setProperty('--sl-accent-soft', dark ? item.palette.accentSoftDark : item.palette.accentSoftLight);
  root.style.setProperty('--sl-border-strong', dark ? item.palette.borderDark : item.palette.borderLight);
  if (item.themeTone === 'dark') {
    root.style.setProperty('--sky-base', `color-mix(in oklab, ${accent}, #ffffff 55%)`);
    root.style.setProperty('--sky-deep', '#f4f8ff');
    root.style.setProperty('--sky-glow', '#ffffff');
  } else {
    root.style.setProperty('--sky-base', `color-mix(in oklab, ${accent}, #09112b 62%)`);
    root.style.setProperty('--sky-deep', accent);
    root.style.setProperty('--sky-glow', `color-mix(in oklab, ${accent}, #ffffff 42%)`);
  }
}
