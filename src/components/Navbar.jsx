import { Moon, Sparkles, Sun } from 'lucide-react';
import { BrandMark } from './BrandMark';

const LINKS = [
  { href: '/como-funciona.html', label: 'How it works' },
  { href: '/demo.html', label: 'Demo' },
  { href: '/widgets.html', label: 'Widgets' },
  { href: '/por-dentro.html', label: 'Under the hood' },
];

export function Navbar({ current, renderedScheme, onToggleTheme, onNextGarden, onOpenDownload }) {
  const dark = renderedScheme === 'dark';
  return (
    <header className="nav">
      <div className="wrap nav-inner">
        <a className="nav-brand" href="/" aria-label="Starlight, home page">
          <BrandMark size={22} />
          <span>Starlight</span>
        </a>

        <nav aria-label="Sections" className="nav-links">
          {LINKS.map((l) => (
            <a key={l.href} href={l.href} aria-current={current === l.href ? 'page' : undefined}>
              {l.label}
            </a>
          ))}
        </nav>

        <div className="nav-actions">
          {onNextGarden ? (
            <button
              type="button"
              className="icon-btn"
              onClick={onNextGarden}
              aria-label="Switch floral background & color"
              title="Switch animated garden and site palette"
            >
              <Sparkles size={18} aria-hidden="true" />
            </button>
          ) : null}
          <button
            type="button"
            className="icon-btn"
            onClick={onToggleTheme}
            aria-label={dark ? 'Switch to light mode' : 'Switch to dark mode'}
          >
            {dark ? <Sun size={18} aria-hidden="true" /> : <Moon size={18} aria-hidden="true" />}
          </button>
          <button type="button" className="btn btn--primary btn--small" onClick={onOpenDownload}>
            Download
          </button>
        </div>
      </div>
    </header>
  );
}
