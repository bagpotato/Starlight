import { useEffect, useMemo, useRef, useState } from 'react';
import { Pause, Play, Repeat2, Volume2, VolumeX } from 'lucide-react';
import { ipc } from '../ipc';
import type { Card, CardId, WebTileRuntimeState } from '../types/model';
import { listMediaSources, nextMediaSource, pickMediaSource } from './mediaSources';
import './titleMediaControl.css';

export interface TitleMediaControlProps {
  webTiles: Record<CardId, WebTileRuntimeState>;
  cards: Record<CardId, Card>;
  onToggleMute: (cardId: CardId) => void;
  /** Shows the page (switches space if needed and focuses its card). */
  onShowCard: (cardId: CardId) => void;
}

/**
 * Compact music controller in the title bar (right side). Drives whichever page is playing
 * sound: play / pause, mute and, with several sources, cycling between them. Lives in the
 * title bar because web pages are composited above anything floating over the grid.
 */
export function TitleMediaControl({ webTiles, cards, onToggleMute, onShowCard }: TitleMediaControlProps) {
  const [lastId, setLastId] = useState<CardId | null>(null);
  const [selectedId, setSelectedId] = useState<CardId | null>(null);
  const [cycleTick, setCycleTick] = useState(0);
  const prevIdRef = useRef<CardId | null>(null);

  // Remember the most recent page that played so a paused one stays controllable.
  const playingIds = useMemo(
    () => Object.values(webTiles).filter((t) => t.audioPlaying && cards[t.id]).map((t) => t.id),
    [webTiles, cards],
  );
  useEffect(() => {
    if (playingIds.length === 0) return;
    if (selectedId && playingIds.includes(selectedId)) setLastId(selectedId);
    else setLastId((prev) => (prev && playingIds.includes(prev) ? prev : playingIds[0]!));
  }, [playingIds, selectedId]);

  const sources = useMemo(() => listMediaSources(webTiles, cards, lastId), [webTiles, cards, lastId]);
  const current = pickMediaSource(sources, selectedId ?? lastId);

  useEffect(() => {
    const id = current?.id ?? null;
    if (prevIdRef.current && id && prevIdRef.current !== id) {
      setCycleTick((n) => n + 1);
    }
    prevIdRef.current = id;
  }, [current?.id]);

  if (!current) return null;

  const playPause = () => {
    setSelectedId(current.id);
    void ipc.call('tile.media', { id: current.id, play: !current.playing }).catch(() => {});
  };

  return (
    <div
      className="sl-tmc"
      role="group"
      aria-label="Control de música"
      data-playing={current.playing ? 'true' : undefined}
    >
      <button
        type="button"
        className="sl-tmc-info"
        title={`Ir a ${current.title}`}
        aria-label={`Ir a ${current.title}`}
        onClick={() => onShowCard(current.id)}
      >
        <span className="sl-tmc-eq" aria-hidden="true">
          <span />
          <span />
          <span />
        </span>
        <span key={cycleTick > 0 ? `src-${cycleTick}` : 'src-0'} className={cycleTick > 0 ? 'sl-tmc-source sl-tmc-source-cycled' : 'sl-tmc-source'}>
          {current.favicon ? <img className="sl-tmc-favicon" src={current.favicon} alt="" /> : null}
          <span className="sl-tmc-title">{current.title}</span>
        </span>
      </button>

      <button
        type="button"
        className="sl-tmc-btn sl-tmc-play-btn"
        aria-label={current.playing ? 'Pausar' : 'Reproducir'}
        title={current.playing ? 'Pausar' : 'Reproducir'}
        onClick={playPause}
      >
        <span key={current.playing ? 'pause' : 'play'} className="sl-tmc-icon-swap">
          {current.playing ? <Pause size={14} aria-hidden="true" /> : <Play size={14} aria-hidden="true" />}
        </span>
      </button>

      <button
        type="button"
        className="sl-tmc-btn"
        aria-label={current.muted ? 'Activar sonido' : 'Silenciar'}
        aria-pressed={current.muted}
        title={current.muted ? 'Activar sonido' : 'Silenciar'}
        onClick={() => onToggleMute(current.id)}
      >
        {current.muted ? <VolumeX size={14} aria-hidden="true" /> : <Volume2 size={14} aria-hidden="true" />}
      </button>

      {sources.length > 1 ? (
        <button
          type="button"
          className="sl-tmc-btn sl-tmc-cycle-btn"
          aria-label={`Cambiar de fuente (${sources.length})`}
          title={`Cambiar de fuente (${sources.length})`}
          onClick={() => {
            setSelectedId(nextMediaSource(sources, current.id)?.id ?? null);
            setCycleTick((n) => n + 1);
          }}
        >
          <Repeat2 size={14} aria-hidden="true" />
        </button>
      ) : null}
    </div>
  );
}
