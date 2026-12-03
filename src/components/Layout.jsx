import { useEffect, useState } from 'react';
import { getRenderedScheme, subscribeColorScheme, toggleColorScheme } from '../utils/theme';
import { Navbar } from './Navbar';
import { Footer } from './Sections';
import { DownloadDialog } from './DownloadDialog';

/** Shared page shell: nav, footer, download dialog and an optional link to the next page. */
export function Layout({ current, next, children }) {
  const [renderedScheme, setRenderedScheme] = useState(getRenderedScheme);
  const [downloadOpen, setDownloadOpen] = useState(false);

  useEffect(() => subscribeColorScheme(() => setRenderedScheme(getRenderedScheme())), []);

  const openDownload = () => setDownloadOpen(true);

  return (
    <>
      <a className="skip" href="#main">Saltar al contenido</a>
      <Navbar
        current={current}
        renderedScheme={renderedScheme}
        onToggleTheme={() => setRenderedScheme(toggleColorScheme())}
        onOpenDownload={openDownload}
      />
      <main id="main">
        {typeof children === 'function' ? children({ openDownload, renderedScheme }) : children}
        {next ? (
          <nav className="wrap next" aria-label="Siguiente apartado">
            <a className="next-link" href={next.href}>
              <span className="next-label">Siguiente</span>
              <span className="next-title">{next.label}</span>
            </a>
          </nav>
        ) : null}
      </main>
      <Footer />
      <DownloadDialog open={downloadOpen} onClose={() => setDownloadOpen(false)} />
    </>
  );
}
