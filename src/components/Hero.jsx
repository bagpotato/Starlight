import { memo } from 'react';
import { Download } from 'lucide-react';
import { HeroTitle } from './HeroTitle';

const MemoTitle = memo(HeroTitle);

export function Hero({ onOpenDownload }) {
  return (
    <section className="hero" aria-labelledby="hero-heading">
      <div className="hero-cells" aria-hidden="true" />
      <div className="hero-cells hero-cells--lit" aria-hidden="true" />

      <div className="wrap hero-inner">
        <div id="hero-heading">
          <MemoTitle />
        </div>

        <div className="hero-foot">
          <p className="hero-lead">
            Un navegador para Windows sin barra de pestañas. Tus webs y widgets viven como
            tarjetas en una cuadrícula: las arrastras, las estiras y encajan solas, con la página
            viva dentro.
          </p>

          <div className="hero-actions">
            <button type="button" className="btn btn--primary" onClick={onOpenDownload}>
              <Download size={18} aria-hidden="true" />
              Descargar para Windows
            </button>
            <a className="btn btn--quiet" href="/demo.html">
              Probar la cuadrícula
            </a>
            <p className="hero-req">Windows 10 22H2 y Windows 11, 64 bits. Gratis.</p>
          </div>
        </div>
      </div>
    </section>
  );
}
