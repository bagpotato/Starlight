import { Pause, Play, Sparkles } from 'lucide-react';
import { getStarVidById, STAR_VIDS } from '../garden/starVids';

/**
 * Floating Liquid Glass garden control pill.
 * Note on WCAG 2.2.2 (`motion` guide): the Play/Pause button toggles its accessible label
 * ("Pause animated background" / "Resume animated background") without `aria-pressed` so screen readers
 * do not announce a conflicting pressed "Play" button.
 */
export function GardenBar({ gardenId, paused, onNextGarden, onTogglePaused }) {
  const item = getStarVidById(gardenId) ?? STAR_VIDS[0];

  return (
    <div className="garden-bar" role="region" aria-label="Animated botanical background controls">
      <span className="garden-bar-info">
        <span
          className="garden-bar-dot"
          style={{ backgroundColor: item.palette.accent }}
          aria-hidden="true"
        />
        <span className="garden-bar-name">{item.name}</span>
      </span>

      <div className="garden-bar-actions">
        <button
          type="button"
          className="garden-bar-btn"
          onClick={onNextGarden}
          title="Switch to another floral background and sync the palette"
          aria-label={`Next garden (current: ${item.name})`}
        >
          <Sparkles size={14} aria-hidden="true" />
          <span>Next garden</span>
        </button>

        <button
          type="button"
          className="garden-bar-icon"
          onClick={onTogglePaused}
          aria-label={paused ? 'Resume animated background' : 'Pause animated background'}
          title={paused ? 'Resume animation' : 'Pause animation'}
        >
          {paused ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
        </button>
      </div>
    </div>
  );
}
