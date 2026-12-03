/**
 * Two-state color-scheme toggle synchronized with <meta name="color-scheme"> and localStorage.
 * Follows the modern-web-guidance `dark-mode-toggle` pattern:
 * - Never stores the OS-matching preference retroactively.
 * - Switching back to match the OS removes localStorage and sets meta to "light dark".
 */

const STORAGE_KEY = 'color-scheme';

function getMeta() {
  return document.querySelector('meta[name="color-scheme"]');
}

export function getStoredScheme() {
  try {
    const val = localStorage.getItem(STORAGE_KEY);
    return val === 'light' || val === 'dark' ? val : null;
  } catch {
    return null;
  }
}

export function getSystemScheme() {
  return window.matchMedia?.('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

/** The scheme pinned on `<meta name="color-scheme">` (`light` / `dark`), or null for "light dark". */
export function getMetaScheme() {
  const val = getMeta()?.content?.trim();
  return val === 'light' || val === 'dark' ? val : null;
}

export function getRenderedScheme() {
  // With storage blocked (privacy mode, sandboxed iframe) the toggle still pins <meta>; read it so
  // the next toggle flips from what is actually rendered instead of getting stuck.
  return getStoredScheme() ?? getMetaScheme() ?? getSystemScheme();
}

export function applyMetaScheme(stored) {
  const meta = getMeta();
  if (meta) {
    meta.content = stored ?? 'light dark';
  }
}

export function toggleColorScheme() {
  const rendered = getRenderedScheme();
  const target = rendered === 'dark' ? 'light' : 'dark';
  const system = getSystemScheme();

  if (target !== system) {
    try {
      localStorage.setItem(STORAGE_KEY, target);
    } catch {
      // Ignore blocked storage; still apply to <meta> for the session.
    }
    applyMetaScheme(target);
    return target;
  }

  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // Ignore blocked storage.
  }
  applyMetaScheme(null);
  return target;
}

export function subscribeColorScheme(onChange) {
  // Keep a session-only pin (storage blocked) instead of resetting it to "light dark".
  applyMetaScheme(getStoredScheme() ?? getMetaScheme());

  const handleStorage = (event) => {
    if (event.key === STORAGE_KEY || event.key === null) {
      applyMetaScheme(getStoredScheme());
      onChange();
    }
  };

  const mq = window.matchMedia?.('(prefers-color-scheme: dark)');
  const handleMedia = () => {
    // Never remove a pinned value if OS catches up; only notify listeners.
    onChange();
  };

  window.addEventListener('storage', handleStorage);
  mq?.addEventListener?.('change', handleMedia);

  return () => {
    window.removeEventListener('storage', handleStorage);
    mq?.removeEventListener?.('change', handleMedia);
  };
}
