import type { Card, CardId, Space, SpaceId, WebTileRuntimeState } from '../types/model';

/** A page that is (or just was) playing sound, for the title-bar music controller. */
export interface MediaSource {
  id: CardId;
  title: string;
  favicon?: string;
  playing: boolean;
  muted: boolean;
}

/**
 * The pages the controller can drive: every page playing sound, plus the last one that
 * played (kept after a pause so it can be resumed). Playing ones come first.
 */
export function listMediaSources(
  webTiles: Record<CardId, WebTileRuntimeState>,
  cards: Record<CardId, Card>,
  lastId: CardId | null,
): MediaSource[] {
  const out: MediaSource[] = [];
  for (const t of Object.values(webTiles)) {
    if (!cards[t.id]) continue;
    if (t.audioPlaying || t.id === lastId) {
      out.push({ id: t.id, title: t.title || t.url, favicon: t.favicon, playing: t.audioPlaying, muted: t.muted });
    }
  }
  return out.sort((a, b) => Number(b.playing) - Number(a.playing) || a.title.localeCompare(b.title));
}

/** Picks the source to show: the selected one if still listed, else the first. */
export function pickMediaSource(sources: MediaSource[], selectedId: CardId | null): MediaSource | null {
  return sources.find((s) => s.id === selectedId) ?? sources[0] ?? null;
}

/** Next source after `currentId` (wraps around). */
export function nextMediaSource(sources: MediaSource[], currentId: CardId | null): MediaSource | null {
  if (sources.length === 0) return null;
  const i = sources.findIndex((s) => s.id === currentId);
  return sources[(i + 1) % sources.length] ?? null;
}

/** The space whose layouts contain the card, if any. */
export function spaceIdForCard(spaces: Space[], cardId: CardId): SpaceId | null {
  for (const space of spaces) {
    for (const items of Object.values(space.layouts)) {
      if (Array.isArray(items) && items.some((it) => it.i === cardId)) return space.id;
    }
  }
  return null;
}
