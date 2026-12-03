// Pure clipboard history helpers (cap, dedupe, pin, filter, normalization).

export interface ClipboardItem {
  id: string;
  text: string;
  pinned: boolean;
  createdAt: number;
}

const DEFAULT_MAX_ITEMS = 50;
const MIN_ITEMS = 10;
const MAX_ITEMS = 100;
const MAX_TEXT_LENGTH = 4000;

export function readMaxItems(settings: Record<string, unknown>): number {
  const raw = settings.maxItems;
  if (typeof raw !== 'number' || !Number.isFinite(raw)) return DEFAULT_MAX_ITEMS;
  return Math.min(MAX_ITEMS, Math.max(MIN_ITEMS, Math.floor(raw)));
}

function sortAndCap(items: readonly ClipboardItem[], maxItems: number): ClipboardItem[] {
  const pinned = items.filter((item) => item.pinned).sort((a, b) => b.createdAt - a.createdAt);
  const unpinned = items.filter((item) => !item.pinned).sort((a, b) => b.createdAt - a.createdAt);
  return [...pinned, ...unpinned].slice(0, Math.max(1, maxItems));
}

export function normalizeStoredItems(raw: unknown, maxItems = DEFAULT_MAX_ITEMS): ClipboardItem[] {
  if (!Array.isArray(raw)) return [];
  const seenText = new Set<string>();
  const out: ClipboardItem[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) continue;
    const obj = entry as Record<string, unknown>;
    if (typeof obj.id !== 'string' || !obj.id.trim()) continue;
    if (typeof obj.text !== 'string' || !obj.text.trim()) continue;
    const text = obj.text.slice(0, MAX_TEXT_LENGTH);
    if (seenText.has(text)) continue;
    seenText.add(text);
    const createdAt =
      typeof obj.createdAt === 'number' && Number.isFinite(obj.createdAt) ? obj.createdAt : 0;
    out.push({
      id: obj.id,
      text,
      pinned: obj.pinned === true,
      createdAt,
    });
  }
  return sortAndCap(out, maxItems);
}

/**
 * Adds a snippet, deduplicating matching text (preserving pinned state) and capping at `maxItems`.
 */
export function addClipboardItem(
  items: readonly ClipboardItem[],
  rawText: string,
  maxItems = DEFAULT_MAX_ITEMS,
  now = Date.now(),
  id?: string,
): ClipboardItem[] {
  if (!rawText.trim()) return [...items];
  const text = rawText.slice(0, MAX_TEXT_LENGTH);
  const existing = items.find((item) => item.text === text);
  const remaining = items.filter((item) => item.text !== text);
  const nextItem: ClipboardItem = {
    id: existing?.id ?? id ?? `clip-${now}-${Math.random().toString(36).slice(2, 7)}`,
    text,
    pinned: existing?.pinned ?? false,
    createdAt: now,
  };
  return sortAndCap([nextItem, ...remaining], maxItems);
}

export function togglePinItem(items: readonly ClipboardItem[], id: string): ClipboardItem[] {
  let changed = false;
  const updated = items.map((item) => {
    if (item.id !== id) return item;
    changed = true;
    return { ...item, pinned: !item.pinned };
  });
  return changed ? sortAndCap(updated, updated.length) : [...items];
}

export function removeClipboardItem(items: readonly ClipboardItem[], id: string): ClipboardItem[] {
  return items.filter((item) => item.id !== id);
}

export function filterClipboardItems(items: readonly ClipboardItem[], query: string): ClipboardItem[] {
  const q = query.trim().toLocaleLowerCase('es-ES');
  if (!q) return [...items];
  return items.filter((item) => item.text.toLocaleLowerCase('es-ES').includes(q));
}

export function capClipboardItems(items: readonly ClipboardItem[], maxItems: number): ClipboardItem[] {
  return sortAndCap(items, maxItems);
}

/** `sl.storage.set` rejects values whose JSON is over 256 KiB; keep a small safety margin. */
export const STORAGE_BUDGET_BYTES = 250 * 1024;

const utf8Length = (s: string): number => new TextEncoder().encode(s).length;

/**
 * Drops the oldest snippets (unpinned first, then pinned) until the JSON of the list fits in
 * `maxBytes`, so persisting never fails silently with `quotaExceeded`.
 */
export function fitStorageBudget(
  items: readonly ClipboardItem[],
  maxBytes = STORAGE_BUDGET_BYTES,
): { items: ClipboardItem[]; dropped: number } {
  const sizes = new Map(items.map((item) => [item, utf8Length(JSON.stringify(item)) + 1]));
  let total = 2 + [...sizes.values()].reduce((a, b) => a + b, 0);
  if (total <= maxBytes) return { items: [...items], dropped: 0 };
  const byAge = (a: ClipboardItem, b: ClipboardItem) => a.createdAt - b.createdAt;
  const victims = [
    ...items.filter((item) => !item.pinned).sort(byAge),
    ...items.filter((item) => item.pinned).sort(byAge),
  ];
  const removed = new Set<ClipboardItem>();
  for (const v of victims) {
    if (total <= maxBytes) break;
    removed.add(v);
    total -= sizes.get(v) ?? 0;
  }
  return { items: items.filter((item) => !removed.has(item)), dropped: removed.size };
}
