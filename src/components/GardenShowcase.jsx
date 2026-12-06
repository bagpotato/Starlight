import { ExternalLink, Sparkles } from 'lucide-react';
import { STAR_VIDS, TYPE_GARDEN_URL } from '../garden/starVids';
import { StarGardenThumb } from '../garden/StarGardenThumb';

export function GardenShowcase({ activeGardenId, onSelectGarden }) {
  return (
    <section className="section section--glass" aria-labelledby="garden-showcase-title">
      <div className="wrap">
        <div className="garden-showcase-head">
          <div>
            <span className="eyebrow-pill">
              <Sparkles size={14} aria-hidden="true" />
              <span>Starlight 2.0 · Living Backgrounds</span>
            </span>
            <h2 id="garden-showcase-title" className="h2">
              Eleven procedural gardens that dye your entire browser.
            </h2>
            <p className="lead">
              Procedural roses, peonies, orchids, sakura, and fireflies rendered in real-time
              Canvas 2D — zero heavy video files — dynamically harmonizing every accent, glass card,
              and top bar.
            </p>
          </div>
          <a
            className="btn btn--quiet btn--small garden-credit-link"
            href={TYPE_GARDEN_URL}
            target="_blank"
            rel="noopener noreferrer"
          >
            <span>Inspired by Type Garden</span>
            <ExternalLink size={14} aria-hidden="true" />
          </a>
        </div>

        <div className="garden-strip" role="listbox" aria-label="Choose animated garden">
          {STAR_VIDS.map((vid) => {
            const active = vid.id === activeGardenId;
            return (
              <button
                key={vid.id}
                type="button"
                role="option"
                aria-selected={active}
                className="garden-card"
                data-active={active ? 'true' : undefined}
                onClick={() => onSelectGarden(vid.id)}
              >
                <div className="garden-card-preview">
                  <StarGardenThumb item={vid} className="garden-card-thumb" />
                  {active ? <span className="garden-card-badge">Active</span> : null}
                </div>
                <div className="garden-card-meta">
                  <span className="garden-card-title">
                    <span
                      className="garden-card-dot"
                      style={{ backgroundColor: vid.palette.accent }}
                      aria-hidden="true"
                    />
                    {vid.name}
                  </span>
                  <span className="garden-card-desc">{vid.description}</span>
                </div>
              </button>
            );
          })}
        </div>
      </div>
    </section>
  );
}
