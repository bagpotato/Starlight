import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { Plus } from 'lucide-react';
import { computeLiquidBulgePath, isReducedMotionActive } from '../theme/motionHooks';
import type { Space, SpaceId } from '../types/model';
import { resolveSpaceAccent, resolveSpaceIconKey, SpaceDockIcon } from './spaceDockIcons';
import './spaceDockIcons.css';
import './iconMotion.css';
import './titleSpaceSwitcher.css';

/** Tab width + gap (px): keep in sync with titleSpaceSwitcher.css. */
export const TSW_TAB = 30;
export const TSW_GAP = 2;
const TSW_BULGE_THICKNESS = 8;
const TSW_BULGE_REST = 4;
const TSW_BULGE_HOVER = 6.2;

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
  const sorted = useMemo(() => [...spaces].sort((a, b) => a.order - b.order), [spaces]);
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

  const trackRef = useRef<HTMLDivElement | null>(null);
  const bulgePathRef = useRef<SVGPathElement | null>(null);
  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);

  const trackWidth = Math.max(34, sorted.length * TSW_TAB + Math.max(0, sorted.length - 1) * TSW_GAP + 4);
  const activeCenter = beadOffset(activeIndex) + 2 + TSW_TAB / 2;

  const springRef = useRef({
    center: activeCenter,
    v: 0,
    targetCenter: activeCenter,
    bulge: TSW_BULGE_REST,
    bulgeV: 0,
    targetBulge: TSW_BULGE_REST,
    rafId: 0,
    lastTime: 0,
  });

  const paintBulge = useCallback(
    (center: number, bulge: number, velocity: number) => {
      const el = bulgePathRef.current;
      if (!el) return;
      const w = trackRef.current?.clientWidth || trackWidth;
      const d = computeLiquidBulgePath({
        length: w,
        thickness: TSW_BULGE_THICKNESS,
        center,
        bulge,
        shoulder: 14,
        velocity,
        orientation: 'horizontal-bottom',
      });
      el.setAttribute('d', d);
    },
    [trackWidth],
  );

  const scheduleBulgeLoop = useCallback(() => {
    const s = springRef.current;
    if (isReducedMotionActive() || typeof requestAnimationFrame !== 'function') {
      s.center = s.targetCenter;
      s.v = 0;
      s.bulge = s.targetBulge;
      s.bulgeV = 0;
      paintBulge(s.center, s.bulge, 0);
      return;
    }
    if (s.rafId) return;
    s.lastTime = performance.now();

    const tick = (now: number) => {
      const dt = Math.min(0.032, Math.max(0.004, (now - s.lastTime) / 1000));
      s.lastTime = now;

      const stiffness = 280;
      const damping = 24;
      const aC = -stiffness * (s.center - s.targetCenter) - damping * s.v;
      s.v += aC * dt;
      s.center += s.v * dt;

      const aB = -stiffness * (s.bulge - s.targetBulge) - damping * s.bulgeV;
      s.bulgeV += aB * dt;
      s.bulge += s.bulgeV * dt;

      paintBulge(s.center, s.bulge, s.v);

      const settled =
        Math.abs(s.center - s.targetCenter) < 0.08 &&
        Math.abs(s.v) < 0.6 &&
        Math.abs(s.bulge - s.targetBulge) < 0.05 &&
        Math.abs(s.bulgeV) < 0.3;

      if (settled) {
        s.center = s.targetCenter;
        s.v = 0;
        s.bulge = s.targetBulge;
        s.bulgeV = 0;
        s.rafId = 0;
        paintBulge(s.center, s.bulge, 0);
        return;
      }
      s.rafId = requestAnimationFrame(tick);
    };

    s.rafId = requestAnimationFrame(tick);
  }, [paintBulge]);

  useEffect(() => {
    const s = springRef.current;
    s.targetCenter = activeCenter;
    scheduleBulgeLoop();
  }, [activeCenter, scheduleBulgeLoop]);

  useEffect(() => {
    const s = springRef.current;
    return () => {
      if (s.rafId && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(s.rafId);
        s.rafId = 0;
      }
    };
  }, []);

  const handleTrackPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (isReducedMotionActive()) return;
    const track = trackRef.current;
    if (!track) return;
    const box = track.getBoundingClientRect();
    if (box.width <= 0) return;
    const localX = event.clientX - box.left + track.scrollLeft;
    const s = springRef.current;
    s.targetCenter = activeCenter * 0.72 + localX * 0.28;
    s.targetBulge = TSW_BULGE_HOVER;
    scheduleBulgeLoop();
  };

  const handleTrackPointerLeave = () => {
    const s = springRef.current;
    s.targetCenter = activeCenter;
    s.targetBulge = TSW_BULGE_REST;
    scheduleBulgeLoop();
  };

  const initialBulgeD = useMemo(
    () =>
      computeLiquidBulgePath({
        length: trackWidth,
        thickness: TSW_BULGE_THICKNESS,
        center: activeCenter,
        bulge: TSW_BULGE_REST,
        shoulder: 14,
        velocity: 0,
        orientation: 'horizontal-bottom',
      }),
    [trackWidth, activeCenter],
  );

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
      <div
        ref={trackRef}
        className="sl-tsw-track"
        role="tablist"
        aria-label="Espacios"
        onKeyDown={handleKeyDown}
        onPointerMove={handleTrackPointerMove}
        onPointerLeave={handleTrackPointerLeave}
      >
        <svg
          className="sl-tsw-bulge sl-liquid-bulge-svg"
          aria-hidden="true"
          viewBox={`0 0 ${trackWidth} ${TSW_BULGE_THICKNESS}`}
          preserveAspectRatio="none"
        >
          <path ref={bulgePathRef} className="sl-tsw-bulge-path" d={initialBulgeD} />
        </svg>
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
