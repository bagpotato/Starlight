import { Moon, Sun } from 'lucide-react';
import { BrandMark } from './BrandMark';

const LINKS = [
  { href: '/como-funciona.html', label: 'Cómo funciona' },
  { href: '/demo.html', label: 'Demo' },
  { href: '/widgets.html', label: 'Widgets' },
  { href: '/por-dentro.html', label: 'Por dentro' },
];

export function Navbar({ current, renderedScheme, onToggleTheme, onOpenDownload }) {
  const dark = renderedScheme === 'dark';
  return (
    <header className="nav">
      <div className="wrap nav-inner">
        <a className="nav-brand" href="/" aria-label="Starlight, página de inicio">
          <BrandMark size={22} />
          <span>Starlight</span>
        </a>

        <nav aria-label="Secciones" className="nav-links">
          {LINKS.map((l) => (
            <a key={l.href} href={l.href} aria-current={current === l.href ? 'page' : undefined}>
              {l.label}
            </a>
          ))}
        </nav>

        <div className="nav-actions">
          <button
            type="button"
            className="icon-btn"
            onClick={onToggleTheme}
            aria-label={dark ? 'Cambiar a modo claro' : 'Cambiar a modo oscuro'}
          >
            {dark ? <Sun size={18} aria-hidden="true" /> : <Moon size={18} aria-hidden="true" />}
          </button>
          <button type="button" className="btn btn--primary btn--small" onClick={onOpenDownload}>
            Descargar
          </button>
        </div>
      </div>
    </header>
  );
}
