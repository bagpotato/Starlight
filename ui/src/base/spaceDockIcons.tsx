import type { Space } from '../types/model';
import './spaceDockIcons.css';

export type SpaceIconKey = 'home' | 'work' | 'study' | 'play' | 'lock' | 'grid';

/**
 * Maps a space to its icon key based on privacy flag and normalized Spanish/English name.
 */
export function resolveSpaceIconKey(space: Space, isPrivate: boolean): SpaceIconKey {
  if (isPrivate) return 'lock';
  const normalized = space.name
    .trim()
    .toLowerCase()
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '');

  if (/\b(inicio|home|principal)\b/.test(normalized)) return 'home';
  if (/\b(trabajo|work|desarrollo|dev|codigo|proyecto)\b/.test(normalized)) return 'work';
  if (/\b(estudio|study|apuntes|lectura|investigacion)\b/.test(normalized)) return 'study';
  if (/\b(ocio|explorar|play|musica|video|media)\b/.test(normalized)) return 'play';
  if (/\b(privado|private)\b/.test(normalized)) return 'lock';
  return 'grid';
}

/**
 * Returns the bead/label accent for a space.
 * Private spaces use a dark slate bead (#172033 light / #3A4560 dark) per docs/botones-espacios.html.
 */
export function resolveSpaceAccent(space: Space, isPrivate: boolean, isDark: boolean): string {
  if (isPrivate) {
    return isDark ? '#3A4560' : '#172033';
  }
  return space.accent || '#2F66F5';
}

export function SpaceDockIcon({ icon }: { icon: SpaceIconKey }) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      className="sl-dock-ico"
      data-icon={icon}
    >
      {icon === 'home' ? (
        <>
          <path className="sl-ico-home-roof" d="M3 10.5 12 3l9 7.5" />
          <path className="sl-ico-home-walls" d="M5 9.5V20h14V9.5" />
          <path className="sl-ico-home-door" d="M10 20v-6h4v6" />
        </>
      ) : null}
      {icon === 'work' ? (
        <>
          <rect className="sl-ico-work-case" x="3" y="7" width="18" height="13" rx="2.5" />
          <path className="sl-ico-work-handle" d="M9 7V5.5A1.5 1.5 0 0 1 10.5 4h3A1.5 1.5 0 0 1 15 5.5V7" />
          <path className="sl-ico-work-lid" d="M3 12.5h18" />
        </>
      ) : null}
      {icon === 'study' ? (
        <>
          <path className="sl-ico-study-left" d="M4 5.5A1.5 1.5 0 0 1 5.5 4H11v16H5.5A1.5 1.5 0 0 1 4 18.5z" />
          <path className="sl-ico-study-right" d="M20 5.5A1.5 1.5 0 0 0 18.5 4H13v16h5.5a1.5 1.5 0 0 0 1.5-1.5z" />
        </>
      ) : null}
      {icon === 'play' ? (
        <>
          <circle className="sl-ico-play-ring" cx="12" cy="12" r="9" />
          <path className="sl-ico-play-tri" d="M10 8.5v7l6-3.5z" />
        </>
      ) : null}
      {icon === 'lock' ? (
        <>
          <rect className="sl-ico-lock-body" x="5" y="10.5" width="14" height="10" rx="2.5" />
          <path className="sl-ico-lock-shackle" d="M8 10.5V8a4 4 0 0 1 8 0v2.5" />
        </>
      ) : null}
      {icon === 'grid' ? (
        <>
          <rect className="sl-ico-grid-piece" data-piece="1" x="4" y="4" width="6.5" height="6.5" rx="1.8" />
          <rect className="sl-ico-grid-piece" data-piece="2" x="13.5" y="4" width="6.5" height="6.5" rx="1.8" />
          <rect className="sl-ico-grid-piece" data-piece="3" x="4" y="13.5" width="6.5" height="6.5" rx="1.8" />
          <rect className="sl-ico-grid-piece" data-piece="4" x="13.5" y="13.5" width="6.5" height="6.5" rx="1.8" />
        </>
      ) : null}
    </svg>
  );
}
