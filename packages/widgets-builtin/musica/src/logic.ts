import type { AudioAction, AudioTile, WidgetSize } from '@starlight/widget-sdk';

export type LayoutSize = 'compact' | 'medium' | 'large';

/** Maps a widget grid size to S (`compact`), M (`medium`), or L (`large`). */
export function getLayoutSize(size: Pick<WidgetSize, 'w' | 'h'>): LayoutSize {
  if (size.w <= 2 && size.h <= 2) return 'compact';
  if (size.w >= 4 || size.h >= 3) return 'large';
  return 'medium';
}

/** Computes the next play/pause action for a tile. */
export function togglePlayAction(playing: boolean): Extract<AudioAction, 'play' | 'pause'> {
  return playing ? 'pause' : 'play';
}

/** Computes the next mute/unmute action for a tile. */
export function toggleMuteAction(muted: boolean): Extract<AudioAction, 'mute' | 'unmute'> {
  return muted ? 'unmute' : 'mute';
}

/** Returns Spanish sentence-case status text for an audio tile. */
export function describeTileStatus(tile: Pick<AudioTile, 'playing' | 'muted'>): string {
  if (tile.playing && tile.muted) return 'Reproduciendo · Silenciada';
  if (tile.playing) return 'Reproduciendo';
  if (tile.muted) return 'En pausa · Silenciada';
  return 'En pausa';
}

/** Picks the primary tile for compact S (`2×2`) mode, preferring an actively playing tile. */
export function pickPrimaryTile(tiles: readonly AudioTile[]): AudioTile | null {
  return tiles.find((t) => t.playing) ?? tiles[0] ?? null;
}

/** Applies an audio control action to a tile list (pure state transition helper). */
export function applyAudioControl(
  tiles: readonly AudioTile[],
  tileId: string,
  action: AudioAction,
): AudioTile[] {
  return tiles.map((tile) => {
    if (tile.tileId !== tileId) return tile;
    switch (action) {
      case 'play':
        return { ...tile, playing: true };
      case 'pause':
        return { ...tile, playing: false };
      case 'mute':
        return { ...tile, muted: true };
      case 'unmute':
        return { ...tile, muted: false };
    }
  });
}

/** Reads `autoRefreshSec` setting clamped to [2, 30] seconds and returns milliseconds. */
export function readAutoRefreshMs(raw: Record<string, unknown>): number {
  const sec = raw.autoRefreshSec;
  const clamped =
    typeof sec === 'number' && Number.isFinite(sec)
      ? Math.min(30, Math.max(2, Math.floor(sec)))
      : 5;
  return clamped * 1000;
}
