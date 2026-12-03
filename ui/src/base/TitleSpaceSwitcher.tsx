import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { Plus } from 'lucide-react';
import type { Space, SpaceId } from '../types/model';
import { resolveSpaceAccent, resolveSpaceIconKey, SpaceDockIcon } from './spaceDockIcons';
import './spaceDockIcons.css';
import './iconMotion.css';
import './titleSpaceSwitcher.css';

/** Tab width + gap (px): keep in sync with titleSpaceSwitcher.css. */
export const TSW_TAB = 30;
export const TSW_GAP = 2;

/** Horizontal offset (px) of the sliding bead for a tab index. */
export function beadOffset(index: number): number {
  return Math.max(0, index) * (TSW_TAB + TSW_GAP);
}

export interface TitleSpaceSwitcherProps {
  spaces: Space[];
  activeSpaceId: SpaceId;
  privateSpaceIds?: ReadonlySet<string>;
  onSwitchSpace: (spaceId: SpaceId) => void;
  onCreateSpace: () => void;
}

function isDarkTheme(): boolean {
  if (typeof document === 'undefined') return false;
  const theme = document.documentElement.dataset.theme;
  if (theme === 'dark') return true;
  if (theme === 'light') return false;
  return typeof window !== 'undefined' && !!window.matchMedia?.('(prefers-color-scheme: dark)').matches;
}

/**
 * Compact space switcher that lives in the title bar. Web pages are composited above
 * the base UI, so anything floating over the grid gets covered; the title bar never is.
 */
export function TitleSpaceSwitcher({
  spaces,
  activeSpaceId,
  privateSpaceIds,
  onSwitchSpace,
  onCreateSpace,
}: TitleSpaceSwitcherProps) {
  const sorted = [...spaces].sort((a, b) => a.order - b.order);
  const activeIndex = Math.max(
    0,
    sorted.findIndex((s) => s.id === activeSpaceId),
  );
  const [dark, setDark] = useState(isDarkTheme);
  useEffect(() => {
    if (typeof document === 'undefined') return;
    const sync = () => setDark(isDarkTheme());
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme'],
    });
    const mq = typeof window !== 'undefined' ? window.matchMedia?.('(prefers-color-scheme: dark)') : null;
    mq?.addEventListener?.('change', sync);
    return () => {
      observer.disconnect();
      mq?.removeEventListener?.('change', sync);
    };
  }, []);
  const active = sorted[activeIndex];
  const activePrivate = active ? (privateSpaceIds?.has(active.id) ?? false) : false;
  const accent = active ? resolveSpaceAccent(active, activePrivate, dark) : '#2F66F5';

  // Skip the slide on first paint so the bead doesn't fly in from the left.
  const [ready, setReady] = useState(false);
  useEffect(() => {
    const id = requestAnimationFrame(() => setReady(true));
    return () => cancelAnimationFrame(id);
  }, []);

  // Bump on each switch so the arriving icon replays its entrance animation.
  const swapRef = useRef({ id: activeSpaceId, n: 0 });
  if (swapRef.current.id !== activeSpaceId) swapRef.current = { id: activeSpaceId, n: swapRef.current.n + 1 };
  const swapN = swapRef.current.n;

  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const count = sorted.length;
    if (count === 0) return;
    let next: number | null = null;
    if (event.key === 'ArrowRight') next = (activeIndex + 1) % count;
    else if (event.key === 'ArrowLeft') next = (activeIndex - 1 + count) % count;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = count - 1;
    if (next === null) return;
    event.preventDefault();
    const target = sorted[next];
    if (target) {
      onSwitchSpace(target.id);
      tabRefs.current[next]?.focus();
    }
  };

  return (
    <div className="sl-tsw" style={{ '--sl-dock-acc': accent } as CSSProperties}>
      <div className="sl-tsw-track" role="tablist" aria-label="Espacios" onKeyDown={handleKeyDown}>
        <span
          className="sl-tsw-bead"
          data-ready={ready ? 'true' : undefined}
          data-testid="tsw-bead"
          aria-hidden="true"
          style={{ transform: `translate3d(${beadOffset(activeIndex)}px, 0, 0)` }}
        />
        {sorted.map((space, index) => {
          const selected = index === activeIndex;
          const isPrivate = privateSpaceIds?.has(space.id) ?? false;
          const shortcutHint = index < 9 ? ` (Ctrl+${index + 1})` : '';
          const icon = resolveSpaceIconKey(space, isPrivate);
          return (
            <button
              key={space.id}
              ref={(el) => {
                tabRefs.current[index] = el;
              }}
              type="button"
              role="tab"
              className="sl-tsw-tab"
              aria-selected={selected}
              tabIndex={selected ? 0 : -1}
              data-private={isPrivate ? 'true' : undefined}
              aria-label={`Espacio ${isPrivate ? 'privado ' : ''}${space.name}${shortcutHint}`}
              title={`${space.name}${isPrivate ? ' · Privado' : ''}${shortcutHint}`}
              onClick={() => onSwitchSpace(space.id)}
            >
              {selected ? (
                <span key={`in-${swapN}`} className="sl-bead-icon" data-phase={swapN > 0 ? 'in' : 'rest'}>
                  <SpaceDockIcon icon={icon} />
                </span>
              ) : (
                <SpaceDockIcon icon={icon} />
              )}
            </button>
          );
        })}
      </div>
      <button
        type="button"
        className="sl-tsw-add sl-im-plus"
        aria-label="Crear nuevo espacio"
        title="Nuevo espacio"
        onClick={onCreateSpace}
      >
        <Plus size={15} aria-hidden="true" />
      </button>
    </div>
  );
}
