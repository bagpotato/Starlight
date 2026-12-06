import { useEffect, useState } from 'react';
import { getRenderedScheme, subscribeColorScheme, toggleColorScheme } from '../utils/theme';
import {
  applyGardenPalette,
  getGardenId,
  isGardenPaused,
  nextGardenId,
  setGardenId,
  subscribeGarden,
  toggleGardenPaused,
} from '../utils/gardenTheme';
import { Navbar } from './Navbar';
import { Footer } from './Sections';
import { DownloadDialog } from './DownloadDialog';

/** Shared page shell: nav, footer, download dialog, live garden palette sync, and next link. */
export function Layout({ current, next, children }) {
  const [renderedScheme, setRenderedScheme] = useState(getRenderedScheme);
  const [gardenId, setGardenState] = useState(() => getGardenId(getRenderedScheme()));
  const [gardenPaused, setGardenPaused] = useState(isGardenPaused);
  const [downloadOpen, setDownloadOpen] = useState(false);

  useEffect(() => {
    const unsubScheme = subscribeColorScheme(() => {
      const nextScheme = getRenderedScheme();
      setRenderedScheme(nextScheme);
      setGardenState(getGardenId(nextScheme));
    });
    const unsubGarden = subscribeGarden(() => {
      const nextScheme = getRenderedScheme();
      setGardenState(getGardenId(nextScheme));
      setGardenPaused(isGardenPaused());
    });
    return () => {
      unsubScheme();
      unsubGarden();
    };
  }, []);

  useEffect(() => {
    applyGardenPalette(gardenId, renderedScheme);
  }, [gardenId, renderedScheme]);

  const openDownload = () => setDownloadOpen(true);

  return (
    <>
      <a className="skip" href="#main">Skip to content</a>
      <Navbar
        current={current}
        renderedScheme={renderedScheme}
        onToggleTheme={() => setRenderedScheme(toggleColorScheme())}
        onNextGarden={() => nextGardenId(renderedScheme)}
        onOpenDownload={openDownload}
      />
      <main id="main">
        {typeof children === 'function'
          ? children({
              openDownload,
              renderedScheme,
              gardenId,
              gardenPaused,
              onSelectGarden: (id) => setGardenId(id),
              onNextGarden: () => nextGardenId(renderedScheme),
              onToggleGardenPaused: () => setGardenPaused(toggleGardenPaused()),
            })
          : children}
        {next ? (
          <nav className="wrap next" aria-label="Next section">
            <a className="next-link" href={next.href}>
              <span className="next-label">Next</span>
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
