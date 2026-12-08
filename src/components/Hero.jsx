import { memo } from 'react';
import { Download } from 'lucide-react';
import { GardenBackground } from './GardenBackground';
import { GardenBar } from './GardenBar';
import { HeroTitle } from './HeroTitle';
import { detectPlatform } from '../utils/platform';

const MemoTitle = memo(HeroTitle);

export function Hero({ onOpenDownload, gardenId, gardenPaused, onNextGarden, onToggleGardenPaused }) {
  return (
    <section className="hero" aria-labelledby="hero-heading">
      <GardenBackground gardenId={gardenId} paused={gardenPaused} />

      <div className="wrap hero-inner">
        <div>
          <div className="hero-top-row">
            <span className="eyebrow-pill" style={{ marginBottom: 0 }}>
              Now on Linux too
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
            A spatial desktop browser for Windows and Linux, reimagined in Liquid Glass. Your websites and
            widgets live over real-time botanical gardens that dye the entire browser to match.
          </p>

          <div className="hero-actions">
            <button type="button" className="btn btn--primary" onClick={onOpenDownload}>
              <Download size={18} aria-hidden="true" />
              {detectPlatform() === 'linux' ? 'Get it for Linux' : 'Download for Windows'}
            </button>
            <a className="btn btn--quiet" href="/demo.html">
              Try the grid
            </a>
            <p className="hero-req">Windows 10 22H2 and 11, or Linux with GTK 4 and WebKitGTK 6.</p>
          </div>
        </div>
      </div>
    </section>
  );
}
