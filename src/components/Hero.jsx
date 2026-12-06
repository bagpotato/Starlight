import { memo } from 'react';
import { Download } from 'lucide-react';
import { GardenBackground } from './GardenBackground';
import { GardenBar } from './GardenBar';
import { HeroTitle } from './HeroTitle';

const MemoTitle = memo(HeroTitle);

export function Hero({ onOpenDownload, gardenId, gardenPaused, onNextGarden, onToggleGardenPaused }) {
  return (
    <section className="hero" aria-labelledby="hero-heading">
      <GardenBackground gardenId={gardenId} paused={gardenPaused} />

      <div className="wrap hero-inner">
        <div>
          <div className="hero-top-row">
            <span className="eyebrow-pill" style={{ marginBottom: 0 }}>
              Starlight 2.0 · Liquid Glass
            </span>
            <GardenBar
              gardenId={gardenId}
              paused={gardenPaused}
              onNextGarden={onNextGarden}
              onTogglePaused={onToggleGardenPaused}
            />
          </div>

          <div id="hero-heading">
            <MemoTitle />
          </div>
        </div>

        <div className="hero-foot">
          <p className="hero-lead">
            A spatial desktop browser for Windows, reimagined in Liquid Glass. Your websites and
            widgets live over real-time botanical gardens that dye the entire browser to match.
          </p>

          <div className="hero-actions">
            <button type="button" className="btn btn--primary" onClick={onOpenDownload}>
              <Download size={18} aria-hidden="true" />
              Download v2.0.0
            </button>
            <a className="btn btn--quiet" href="/demo.html">
              Try the grid
            </a>
            <p className="hero-req">Windows 10 22H2 &amp; Windows 11, 64-bit · 10.6 MB native Rust.</p>
          </div>
        </div>
      </div>
    </section>
  );
}
