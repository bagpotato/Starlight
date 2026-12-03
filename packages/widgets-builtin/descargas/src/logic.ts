import type { DownloadItem, WidgetSize } from '@starlight/widget-sdk';

export type DownloadFilter = 'all' | 'inProgress' | 'completed';
export type CanonicalDownloadState = 'inProgress' | 'completed' | 'interrupted' | 'canceled';
export type LayoutSize = 'compact' | 'medium' | 'large';

export interface DownloadSettings {
  limit: number;
  filter: DownloadFilter;
}

/** Maps a widget grid size to S (`compact`), M (`medium`), or L (`large`). */
export function getLayoutSize(size: Pick<WidgetSize, 'w' | 'h'>): LayoutSize {
  if (size.w <= 2 && size.h <= 2) return 'compact';
  if (size.w >= 4 || size.h >= 3) return 'large';
  return 'medium';
}

/** Normalizes host download state strings (supports both camelCase and snake_case). */
export function normalizeDownloadState(state: string): CanonicalDownloadState {
  const s = state.trim().toLowerCase();
  if (s === 'inprogress' || s === 'in_progress' || s === 'in-progress') return 'inProgress';
  if (s === 'completed' || s === 'complete') return 'completed';
  if (s === 'canceled' || s === 'cancelled') return 'canceled';
  return 'interrupted';
}

/** Returns Spanish sentence-case label and canonical kind for a download state. */
export function formatDownloadState(state: string): { label: string; kind: CanonicalDownloadState } {
  const kind = normalizeDownloadState(state);
  switch (kind) {
    case 'inProgress':
      return { label: 'En curso', kind };
    case 'completed':
      return { label: 'Completada', kind };
    case 'canceled':
      return { label: 'Cancelada', kind };
    case 'interrupted':
      return { label: 'Interrumpida', kind };
  }
}

/** Formats byte counts into B, KB, MB, or GB with tabular-friendly precision. */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return '0 B';
  }
  const units = ['B', 'KB', 'MB', 'GB'] as const;
  let value = bytes;
  let unitIdx = 0;
  while (value >= 1024 && unitIdx < units.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }
  const unit = units[unitIdx] ?? 'GB';
  if (unitIdx === 0) return `${Math.round(value)} ${unit}`;
  const rounded = value >= 100 ? Math.round(value) : Number(value.toFixed(1));
  return `${rounded} ${unit}`;
}

/** Computes a clamped 0..100 percentage when totalBytes is positive. */
export function computeProgress(receivedBytes: number, totalBytes: number | null): number | null {
  if (totalBytes === null || !Number.isFinite(totalBytes) || totalBytes <= 0) return null;
  const safeReceived = Number.isFinite(receivedBytes) ? Math.max(0, Math.min(totalBytes, receivedBytes)) : 0;
  return Math.round((safeReceived / totalBytes) * 100);
}

/** Filters download items according to the active filter chip. */
export function filterDownloads(items: readonly DownloadItem[], filter: DownloadFilter): DownloadItem[] {
  if (filter === 'all') return [...items];
  return items.filter((item) => normalizeDownloadState(item.state) === filter);
}

/** Sanitizes widget settings into valid bounds. */
export function readDownloadSettings(raw: Record<string, unknown>): DownloadSettings {
  const rawLimit = raw.limit;
  const limit =
    typeof rawLimit === 'number' && Number.isFinite(rawLimit)
      ? Math.min(30, Math.max(3, Math.floor(rawLimit)))
      : 10;
  const rawFilter = raw.filter;
  const filter: DownloadFilter =
    rawFilter === 'inProgress' || rawFilter === 'completed' || rawFilter === 'all' ? rawFilter : 'all';
  return { limit, filter };
}
