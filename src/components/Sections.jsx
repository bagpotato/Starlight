import { Download, ExternalLink } from 'lucide-react';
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
  { name: 'System Monitor', does: 'Live CPU %, logical core count, and physical RAM usage on Windows.', asks: 'system (Win32 metrics).' },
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
    term: 'Real Win32 telemetry in System Monitor',
    text: 'The System Monitor widget reads GetSystemTimes and GlobalMemoryStatusEx through Rust’s system permission—never fabricated demo numbers.',
  },
  {
    term: 'WebView2 + DirectComposition engine',
    text: 'Uses the WebView2 runtime already built into Windows and clips every web card on GPU with hardware rounded corners at 60 fps.',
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
    text: 'Verified with Ed25519 signatures and SHA-256 checksums before installation, with automatic rollback if a release fails to launch.',
  },
];

export function Inside() {
  return (
    <section id="por-dentro" className="section">
      <div className="wrap inside">
        <div className="inside-head">
          <h1 className="h2">Under the hood, built for Windows.</h1>
          <p className="lead">
            Starlight is written in Rust over native Windows 11 APIs: Mica backdrop, Snap Layouts,
            and Windows Narrator work like any first-party system app.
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

export function DownloadBand({ onOpenDownload }) {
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
            Installs per-user without admin privileges and uninstalls cleanly from Windows Settings,
            just like any native app.
          </p>
          <button type="button" className="btn btn--primary btn--large" onClick={onOpenDownload}>
            <Download size={20} aria-hidden="true" />
            Download Starlight 2.0
          </button>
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
        <span>A spatial Windows browser in Liquid Glass &amp; living gardens.</span>
        <a href={TYPE_GARDEN_URL} target="_blank" rel="noopener noreferrer">
          Flowers inspired by Type Garden <ExternalLink size={12} style={{ verticalAlign: 'middle' }} aria-hidden="true" />
        </a>
        <a href="#top">Back to top</a>
      </div>
    </footer>
  );
}
