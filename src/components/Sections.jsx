import { ExternalLink } from 'lucide-react';
import { DownloadPicker } from './DownloadPicker';
import { TYPE_GARDEN_URL } from '../garden/starVids';
import { BrandMark } from './BrandMark';

const STEPS = [
  {
    title: 'Enter edit mode',
    text: 'Grid cells appear beneath your cards. Nothing moves until you decide to move it.',
    keys: ['Edit'],
  },
  {
    title: 'Drag by the handle ⠿',
    text: 'The card slides with the live page inside—no static snapshots. Neighboring cards make room automatically.',
    keys: ['Space', '← ↑ → ↓'],
  },
  {
    title: 'Stretch from the corner',
    text: 'Sizing snaps cleanly cell by cell, keeping every card aligned without pixel-hunting.',
    keys: ['Shift', '← ↑ → ↓'],
  },
  {
    title: 'Exit and keep browsing',
    text: 'Your layout saves to the current space. Come back tomorrow and every card is right where you left it.',
    keys: ['Esc'],
  },
];

export function Steps() {
  return (
    <section id="como-funciona" className="section">
      <div className="wrap">
        <h1 className="h2">Organizing the web is dragging cards.</h1>
        <p className="lead">
          Instead of an endless row of shrinking tabs, every website owns a slot in the grid.
          Rearranging them takes four gestures, with a mouse or purely by keyboard.
        </p>

        <ol className="steps">
          {STEPS.map((s) => (
            <li key={s.title} className="step">
              <h3 className="step-title">{s.title}</h3>
              <p className="step-text">{s.text}</p>
              <p className="step-keys">
                {s.keys.map((k) => (
                  <kbd key={k}>{k}</kbd>
                ))}
              </p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

const WIDGETS = [
  { name: 'System Monitor', does: 'Live CPU %, logical core count, and physical RAM usage.', asks: 'system (CPU and memory).' },
  { name: 'Weather', does: 'Current temperature and 3-day forecast with smart caching.', asks: 'Network (Open-Meteo) & optional location.' },
  { name: 'Music', does: 'Pause or mute any card playing audio without switching spaces.', asks: 'audio (tab playback control).' },
  { name: 'Downloads', does: 'Live progress and one-click access to your latest files.', asks: 'downloads.' },
  { name: 'Bookmarks', does: 'Your bookmark folders ready to open directly as cards.', asks: 'storage.' },
  { name: 'Calendar', does: 'Monthly overview and reminders saved strictly on your PC.', asks: 'storage.' },
  { name: 'Clipboard', does: 'Pinned snippets and frequent links with explicit user consent.', asks: 'storage.' },
  { name: 'Search Bar', does: 'A compact search box that opens results directly as a new card.', asks: 'Open http(s) addresses.' },
  { name: 'Tasks, Notes & Clock', does: 'Three instant native modules built into every space from day one.', asks: 'Included in the UI.' },
];

export function Widgets() {
  return (
    <section id="widgets" className="section section--cells">
      <div className="wrap">
        <h1 className="h2">Real widgets built in — zero filler, transparent permissions.</h1>
        <p className="lead">
          Eight sandboxed packages (<code>.slw</code>) plus Tasks, Notes, and Clock built straight
          into the grid. Each widget runs isolated and only accesses what is listed here.
        </p>

        <div className="catalog" role="table" aria-label="Included widgets">
          <div className="catalog-row catalog-row--head" role="row">
            <span role="columnheader">Widget</span>
            <span role="columnheader">What it does</span>
            <span role="columnheader">Permissions</span>
          </div>
          {WIDGETS.map((w) => (
            <div key={w.name} className="catalog-row" role="row">
              <span role="cell" className="catalog-name">
                {w.name}
              </span>
              <span role="cell">{w.does}</span>
              <span role="cell" className="catalog-asks">
                {w.asks}
              </span>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

const INSIDE = [
  {
    term: 'Liquid Glass & optical refraction',
    text: 'Translucent surfaces with specular highlights, fluid pill edges, and an empty-space optical glass card with zero blur().',
  },
  {
    term: 'Procedural Canvas 2D gardens',
    text: 'Eleven floral scenes with stems, butterflies, and stars inspired by Type Garden that dye the entire browser palette while keeping the installer at 10.6 MB.',
  },
  {
    term: 'Real readings in System Monitor',
    text: 'The widget reads your actual CPU and memory (Win32 on Windows, /proc on Linux) through the system permission.',
  },
  {
    term: 'The web engine your system already has',
    text: 'WebView2 with DirectComposition on Windows, WebKitGTK 6 with GTK 4 on Linux. Every web card is a real page.',
  },
  {
    term: 'Your data & isolated private spaces',
    text: 'History, bookmarks, and sessions stay local in SQLite (sl-core), alongside InPrivate spaces wiped clean the moment they close.',
  },
  {
    term: 'Ad blocker, trackers & safe import',
    text: 'In-memory EasyList and EasyPrivacy filtering plus read-only bookmark and history import from Chrome, Edge, and Firefox.',
  },
  {
    term: 'Ed25519 signed updates',
    text: 'On Windows, verified with Ed25519 signatures and SHA-256 checksums before installation, with automatic rollback if a release fails to launch. On Linux you update by running the install script again.',
  },
];

export function Inside() {
  return (
    <section id="por-dentro" className="section">
      <div className="wrap inside">
        <div className="inside-head">
          <h1 className="h2">Under the hood, written in Rust.</h1>
          <p className="lead">
            The interface, storage and widgets are shared. Only a thin platform layer differs between
            Windows and Linux.
          </p>
        </div>
        <dl className="inside-list">
          {INSIDE.map((item) => (
            <div key={item.term} className="inside-item">
              <dt>{item.term}</dt>
              <dd>{item.text}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}

export function DownloadBand() {
  return (
    <section className="band" aria-labelledby="band-title">
      <div className="wrap band-inner">
        <img
          className="band-star band-star--light"
          src="/brand/starlight-3d-light.png"
          alt=""
          width="220"
          height="220"
          loading="lazy"
        />
        <img
          className="band-star band-star--dark"
          src="/brand/starlight-3d-dark.png"
          alt=""
          width="220"
          height="220"
          loading="lazy"
        />
        <div>
          <h1 id="band-title" className="h2">
            Build your first grid today.
          </h1>
          <p className="lead">
            Install it on Windows, or build it on Linux with one script.
          </p>
          <DownloadPicker />
        </div>
      </div>
    </section>
  );
}

export function Footer() {
  return (
    <footer className="footer">
      <div className="wrap footer-inner">
        <span className="footer-brand">
          <BrandMark size={18} />
          Starlight
        </span>
        <span>A spatial browser for Windows and Linux, in Liquid Glass &amp; living gardens.</span>
        <a href={TYPE_GARDEN_URL} target="_blank" rel="noopener noreferrer">
          Flowers inspired by Type Garden <ExternalLink size={12} style={{ verticalAlign: 'middle' }} aria-hidden="true" />
        </a>
        <a href="#top">Back to top</a>
      </div>
    </footer>
  );
}
