import type { WidgetSize } from '@starlight/widget-sdk';

// Note: sl-widgets broker does not yet expose `browser.bookmarks.*` (future IPC).
// Until native bookmark IPC is available, this widget manages a persisted local
// bookmark collection in `sl.storage`.

export type LayoutSize = 'compact' | 'medium' | 'large';

export interface BookmarkItem {
  id: string;
  title: string;
  url: string;
  folder: string;
  createdAt: number;
}

export const BOOKMARKS_STORAGE_KEY = 'bookmarks:v1';

export const DEFAULT_BOOKMARKS: ReadonlyArray<BookmarkItem> = [
  {
    id: 'bm-github',
    title: 'GitHub',
    url: 'https://github.com/',
    folder: 'Trabajo',
    createdAt: 1,
  },
  {
    id: 'bm-mdn',
    title: 'MDN Web Docs',
    url: 'https://developer.mozilla.org/',
    folder: 'Lectura',
    createdAt: 2,
  },
  {
    id: 'bm-wikipedia',
    title: 'Wikipedia',
    url: 'https://es.wikipedia.org/',
    folder: 'Lectura',
    createdAt: 3,
  },
];

/** Maps a widget grid size to S (`compact`), M (`medium`), or L (`large`). */
export function getLayoutSize(size: Pick<WidgetSize, 'w' | 'h'>): LayoutSize {
  if (size.w <= 2 && size.h <= 2) return 'compact';
  if (size.w >= 4 || size.h >= 3) return 'large';
  return 'medium';
}

/**
 * Strictly validates a bookmark URL, allowing only `http:` and `https:` schemes
 * without embedded credentials. Rejects `javascript:`, `data:`, `file:`, etc.
 */
export function validateSafeHttpUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || /[\u0000-\u001f\u007f]/.test(trimmed)) return null;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null;
  if (!parsed.hostname) return null;
  if (parsed.username || parsed.password) return null;
  return parsed.toString();
}

/** Normalizes a folder name (sentence-case fallback `'General'`, max 40 chars). */
export function normalizeFolder(raw: string): string {
  const cleaned = raw.trim().replace(/\s+/g, ' ').slice(0, 40);
  if (!cleaned || cleaned.toLowerCase() === 'todos') return 'General';
  return cleaned;
}

/** Extracts display hostname for a valid URL without throwing. */
export function formatHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./i, '');
  } catch {
    return url;
  }
}

/** Returns folder pills beginning with `Todos` followed by sorted unique folders. */
export function getFolders(items: readonly BookmarkItem[]): string[] {
  const unique = new Set<string>();
  for (const item of items) {
    const f = item.folder.trim();
    if (f && f.toLowerCase() !== 'todos') unique.add(f);
  }
  return ['Todos', ...[...unique].sort((a, b) => a.localeCompare(b, 'es'))];
}

/** Filters bookmarks by active folder and search query. */
export function filterBookmarks(
  items: readonly BookmarkItem[],
  folder: string,
  query: string,
): BookmarkItem[] {
  const q = query.trim().toLowerCase();
  const activeFolder = folder.trim();
  const matchAll = !activeFolder || activeFolder === 'Todos';
  return items.filter((item) => {
    if (!matchAll && item.folder.toLowerCase() !== activeFolder.toLowerCase()) {
      return false;
    }
    if (!q) return true;
    return (
      item.title.toLowerCase().includes(q) ||
      item.url.toLowerCase().includes(q) ||
      item.folder.toLowerCase().includes(q)
    );
  });
}

/** Validates and sanitizes stored bookmark entries loaded from `sl.storage`. */
export function parseStoredBookmarks(raw: unknown): BookmarkItem[] | null {
  if (!Array.isArray(raw)) return null;
  const out: BookmarkItem[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== 'object') continue;
    const obj = entry as Record<string, unknown>;
    const safeUrl = typeof obj.url === 'string' ? validateSafeHttpUrl(obj.url) : null;
    const title = typeof obj.title === 'string' ? obj.title.trim() : '';
    if (!safeUrl || !title) continue;
    out.push({
      id: typeof obj.id === 'string' && obj.id ? obj.id : `bm-${out.length + 1}`,
      title: title.slice(0, 120),
      url: safeUrl,
      folder: typeof obj.folder === 'string' ? normalizeFolder(obj.folder) : 'General',
      createdAt: typeof obj.createdAt === 'number' && Number.isFinite(obj.createdAt) ? obj.createdAt : 0,
    });
  }
  return out;
}

/** Reads `defaultFolder` setting safely. */
export function readDefaultFolder(raw: Record<string, unknown>): string {
  const f = typeof raw.defaultFolder === 'string' ? raw.defaultFolder.trim().slice(0, 40) : '';
  return f || 'Todos';
}
