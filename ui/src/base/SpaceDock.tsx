import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from 'react';
import { Plus } from 'lucide-react';
import { computeLiquidBulgePath } from '../theme/motionHooks';
import type { Space, SpaceId } from '../types/model';
import {
  BEAD_LIFT,
  BEAD_R,
  DOCK_CR,
  DOCK_TOP,
  clampBeadX,
  computeBarPath,
  computeDockWidth,
  computeShoulders,
  fallbackTabCenters,
  findNearestIndex,
} from './spaceDockGeometry';
import { resolveSpaceAccent, resolveSpaceIconKey, SpaceDockIcon } from './spaceDockIcons';
import {
  computeGlowFrame,
  isReducedMotionActive,
  retargetSpring,
  stepSpring,
  useIconSwap,
  useRafLoop,
} from './spaceDockMotion';
import './spaceDock.css';
import './spaceDockIcons.css';
import './iconMotion.css';

export interface SpaceDockProps {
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
  return typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: dark)').matches;
}

const isReducedMotion = isReducedMotionActive;

export function SpaceDock({
  spaces,
  activeSpaceId,
  privateSpaceIds,
  onSwitchSpace,
  onCreateSpace,
}: SpaceDockProps) {
  const dockRef = useRef<HTMLDivElement | null>(null);
  const barPathRef = useRef<SVGPathElement | null>(null);
  const hoverBulgeRef = useRef<SVGPathElement | null>(null);
  const sheenRef = useRef<SVGPathElement | null>(null);
  const hoverLastRef = useRef<{ x: number; t: number }>({ x: 0, t: 0 });
  const beadRef = useRef<HTMLButtonElement | null>(null);
  const glowRef = useRef<HTMLDivElement | null>(null);
  const tabRefs = useRef<(HTMLButtonElement | null)[]>([]);

  const [dark, setDark] = useState<boolean>(isDarkTheme);
  const [draggingUi, setDraggingUi] = useState(false);
  const [previewIndex, setPreviewIndex] = useState<number | null>(null);

  const rawActiveIndex = spaces.findIndex((s) => s.id === activeSpaceId);
  const activeIndex = rawActiveIndex >= 0 ? rawActiveIndex : 0;
  const displayIndex =
    previewIndex !== null && previewIndex >= 0 && previewIndex < spaces.length
      ? previewIndex
      : activeIndex;

  const dockWidth = computeDockWidth(spaces.length);

  const springRef = useRef({
    x: 0,
    v: 0,
    target: 0,
    width: dockWidth,
    dragging: false,
    lastPx: 0,
    lastT: 0,
  });
  // Latest values for effects that must not re-run on every parent render.
  const activeIndexRef = useRef(activeIndex);
  activeIndexRef.current = activeIndex;
  const spaceCount = spaces.length;

  const measureCenters = useCallback((): number[] => {
    const s = springRef.current;
    const width = dockRef.current?.clientWidth || s.width || dockWidth;
    s.width = width;
    if (spaceCount === 0) return [width / 2];

    const domCenters = Array.from({ length: spaceCount }, (_, i) => {
      const btn = tabRefs.current[i];
      return btn && btn.offsetWidth > 0 ? btn.offsetLeft + btn.offsetWidth / 2 : null;
    });
    if (domCenters.every((c): c is number => c !== null)) {
      return domCenters;
    }
    return fallbackTabCenters(width, spaceCount);
  }, [dockWidth, spaceCount]);

  const drawFrame = useCallback(() => {
    const s = springRef.current;
    const w = s.width > 0 ? s.width : dockWidth;
    const reduced = isReducedMotion();
    const { sL, sR, squash } = reduced ? { sL: 14, sR: 14, squash: 1 } : computeShoulders(s.v);
    const { d, cx } = computeBarPath(w, s.x, sL, sR);

    if (barPathRef.current) {
      barPathRef.current.setAttribute('d', d);
    }
    if (beadRef.current) {
      beadRef.current.style.transform = `translate(${cx - BEAD_R}px, ${DOCK_TOP - BEAD_LIFT - BEAD_R}px) scale(${squash}, ${1 / squash})`;
    }
    if (glowRef.current) {
      const glow = computeGlowFrame(cx, s.v, reduced);
      glowRef.current.style.transform = glow.transform;
      glowRef.current.style.opacity = String(glow.opacity);
    }
  }, [dockWidth]);

  // Single rAF loop: integrates the spring (velocity carries across retargets) and stops once settled.
  const { start: kickSpring, stop: stopRaf } = useRafLoop((dt) => {
    const state = springRef.current;
    if (!state.dragging) {
      if (isReducedMotion()) {
        state.x = state.target;
        state.v = 0;
      } else {
        const next = stepSpring(state, dt);
        state.x = next.x;
        state.v = next.v;
      }
    }
    drawFrame();
    return state.dragging || state.v !== 0 || state.x !== state.target;
  });

  /** Points the bead at `target`, keeping current x/v so rapid switches blend into one motion. */
  const moveTo = useCallback(
    (target: number) => {
      const s = springRef.current;
      const next = retargetSpring(s, target);
      s.x = next.x;
      s.v = next.v;
      s.target = next.target;
      if (isReducedMotion() || (!s.dragging && s.x === s.target && s.v === 0)) {
        s.x = s.target;
        s.v = 0;
        stopRaf();
        drawFrame();
      } else {
        kickSpring();
      }
    },
    [drawFrame, kickSpring, stopRaf],
  );

  // Keep dark state synchronized with document data-theme / system preference
  useEffect(() => {
    if (typeof document === 'undefined') return;
    const sync = () => setDark(isDarkTheme());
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

  // Re-measure on mount, resize or space count change (snaps; switching is animated below)
  useLayoutEffect(() => {
    const syncLayout = () => {
      const centers = measureCenters();
      const s = springRef.current;
      const nextTarget = centers[activeIndexRef.current] ?? s.width / 2;
      s.target = nextTarget;
      if (!s.dragging) {
        s.x = nextTarget;
        s.v = 0;
        stopRaf();
        drawFrame();
      }
    };

    syncLayout();

    const el = dockRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(syncLayout);
    ro.observe(el);
    return () => ro.disconnect();
  }, [measureCenters, drawFrame, stopRaf]);

  // Move bead when activeSpaceId changes (spring or instant when reduced motion)
  useEffect(() => {
    const s = springRef.current;
    if (s.dragging) return;
    const centers = measureCenters();
    moveTo(centers[activeIndex] ?? s.width / 2);
  }, [activeIndex, measureCenters, moveTo]);

  const selectIndex = useCallback(
    (nextIndex: number, moveFocus: boolean) => {
      if (spaces.length === 0) return;
      const clamped = Math.max(0, Math.min(spaces.length - 1, nextIndex));
      const targetSpace = spaces[clamped];
      if (!targetSpace) return;

      const centers = measureCenters();
      moveTo(centers[clamped] ?? springRef.current.width / 2);

      if (moveFocus) {
        tabRefs.current[clamped]?.focus();
      }
      if (targetSpace.id !== activeSpaceId) {
        onSwitchSpace(targetSpace.id);
      }
    },
    [spaces, activeSpaceId, measureCenters, moveTo, onSwitchSpace],
  );

  const handleTabListKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (spaces.length === 0) return;
    const last = spaces.length - 1;
    let next: number | null = null;
    if (event.key === 'ArrowRight') next = activeIndex + 1;
    else if (event.key === 'ArrowLeft') next = activeIndex - 1;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = last;

    if (next !== null) {
      event.preventDefault();
      selectIndex(next, true);
    }
  };

  const handleBeadPointerDown = (event: ReactPointerEvent<HTMLButtonElement>) => {
    // Allow JSDOM synthetic pointer events (button may be undefined) while still ignoring secondary mouse buttons
    if ((typeof event.button === 'number' && event.button !== 0) || spaces.length === 0) return;
    const s = springRef.current;
    s.dragging = true;
    s.lastPx = event.clientX;
    s.lastT = performance.now();
    setDraggingUi(true);
    setPreviewIndex(activeIndex);
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // Synthetic pointer events in tests may not register an active pointerId.
    }
    if (!isReducedMotion()) {
      kickSpring();
    }
  };

  const handleBeadPointerMove = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const s = springRef.current;
    if (!s.dragging) return;
    const now = performance.now();
    const rect = dockRef.current?.getBoundingClientRect();
    const width = rect && rect.width > 0 ? rect.width : s.width || dockWidth;
    const left = rect ? rect.left : 0;
    const nx = clampBeadX(event.clientX - left, width);

    if (isReducedMotion()) {
      s.v = 0;
    } else {
      const dtMs = Math.max(1, now - s.lastT);
      const instV = ((event.clientX - s.lastPx) / dtMs) * 1000;
      s.v = s.v * 0.6 + instV * 0.4;
    }

    s.width = width;
    s.x = nx;
    s.lastPx = event.clientX;
    s.lastT = now;

    const centers = measureCenters();
    const near = findNearestIndex(nx, centers);
    setPreviewIndex(near);
    drawFrame();
  };

  const handleBeadRelease = () => {
    const s = springRef.current;
    if (!s.dragging) return;
    s.dragging = false;
    setDraggingUi(false);

    const centers = measureCenters();
    const near = findNearestIndex(s.x, centers);
    setPreviewIndex(null);
    selectIndex(near, false);
  };

  // A drag must always end: if the window loses focus (Alt+Tab) or the pointer
  // capture is lost without a pointerup, `dragging` would stay true and keep the
  // spring's rAF loop alive forever (MEDIO 17).
  const releaseRef = useRef(handleBeadRelease);
  releaseRef.current = handleBeadRelease;
  useEffect(() => {
    if (!draggingUi) return;
    const onBlur = () => releaseRef.current();
    window.addEventListener('blur', onBlur);
    return () => window.removeEventListener('blur', onBlur);
  }, [draggingUi]);

  const displayedSpace = spaces[displayIndex];
  const displayedPrivate = displayedSpace ? (privateSpaceIds?.has(displayedSpace.id) ?? false) : false;
  const dockAccent = displayedSpace
    ? resolveSpaceAccent(displayedSpace, displayedPrivate, dark)
    : '#2F66F5';
  const beadIconKey = displayedSpace ? resolveSpaceIconKey(displayedSpace, displayedPrivate) : 'home';
  const beadIcon = useIconSwap(beadIconKey);

  const handleTabsPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (isReducedMotion()) return;
    const dockEl = dockRef.current;
    if (!dockEl) return;
    const rect = dockEl.getBoundingClientRect();
    const width = rect.width > 0 ? rect.width : springRef.current.width || dockWidth;
    const localX = Math.max(DOCK_CR, Math.min(width - DOCK_CR, event.clientX - rect.left));
    const now = performance.now();
    const prev = hoverLastRef.current;
    const dt = Math.max(8, now - prev.t);
    const vel = prev.t > 0 ? ((localX - prev.x) / dt) * 1000 : 0;
    hoverLastRef.current = { x: localX, t: now };

    const bulgeD = computeLiquidBulgePath({
      length: width,
      thickness: 10,
      center: localX,
      bulge: 5,
      shoulder: 30,
      velocity: vel,
      orientation: 'horizontal-top',
    });
    if (hoverBulgeRef.current) {
      hoverBulgeRef.current.setAttribute('d', bulgeD);
      hoverBulgeRef.current.setAttribute('data-active', 'true');
    }
    if (sheenRef.current) {
      sheenRef.current.setAttribute('d', bulgeD);
      sheenRef.current.setAttribute('data-active', 'true');
    }
  };

  const handleTabsPointerLeave = () => {
    hoverLastRef.current = { x: 0, t: 0 };
    hoverBulgeRef.current?.removeAttribute('data-active');
    sheenRef.current?.removeAttribute('data-active');
  };

  return (
    <div className="sl-space-dock-row">
      <div
        ref={dockRef}
        className="sl-space-dock"
        style={{ width: `${dockWidth}px`, '--sl-dock-acc': dockAccent } as CSSProperties}
      >
        <div ref={glowRef} className="sl-space-dock-glow" data-testid="space-dock-glow" aria-hidden="true" />
        <svg className="sl-space-dock-svg" aria-hidden="true">
          <defs>
            <linearGradient id="sl-dock-sheen-grad" x1="0%" y1="0%" x2="100%" y2="0%">
              <stop offset="0%" stopColor="rgba(255,255,255,0)" />
              <stop offset="50%" stopColor="rgba(255,255,255,0.48)" />
              <stop offset="100%" stopColor="rgba(255,255,255,0)" />
            </linearGradient>
          </defs>
          <path ref={barPathRef} className="sl-space-dock-bar" />
          <g transform={`translate(0, ${DOCK_TOP - 4})`}>
            <path ref={hoverBulgeRef} className="sl-space-dock-bulge" />
            <path ref={sheenRef} className="sl-space-dock-sheen" />
          </g>
        </svg>

        <div
          className="sl-space-dock-tabs"
          role="tablist"
          aria-label="Espacios"
          style={{ gridTemplateColumns: `repeat(${Math.max(1, spaces.length)}, 1fr)` }}
          onKeyDown={handleTabListKeyDown}
          onPointerMove={handleTabsPointerMove}
          onPointerLeave={handleTabsPointerLeave}
        >
          {spaces.map((space, index) => {
            const isSelected = index === displayIndex;
            const isPrivate = privateSpaceIds?.has(space.id) ?? false;
            const iconKey = resolveSpaceIconKey(space, isPrivate);
            const tabAccent = resolveSpaceAccent(space, isPrivate, dark);
            const shortcutHint = index < 9 ? ` (Ctrl+${index + 1})` : '';

            return (
              <button
                key={space.id}
                ref={(el) => {
                  tabRefs.current[index] = el;
                }}
                type="button"
                role="tab"
                className="sl-space-dock-tab"
                aria-selected={isSelected}
                tabIndex={isSelected ? 0 : -1}
                data-private={isPrivate ? 'true' : undefined}
                aria-label={`Espacio ${isPrivate ? 'privado ' : ''}${space.name}${shortcutHint}`}
                title={`${space.name}${isPrivate ? ' · Privado' : ''}${shortcutHint}`}
                style={{ '--sl-tab-acc': tabAccent } as CSSProperties}
                onClick={() => selectIndex(index, false)}
              >
                <SpaceDockIcon icon={iconKey} />
                <span className="sl-space-dock-label">{space.name}</span>
              </button>
            );
          })}
        </div>

        <button
          ref={beadRef}
          type="button"
          className="sl-space-bead"
          data-testid="space-dock-bead"
          data-dragging={draggingUi ? 'true' : undefined}
          tabIndex={-1}
          aria-hidden="true"
          onPointerDown={handleBeadPointerDown}
          onPointerMove={handleBeadPointerMove}
          onPointerUp={handleBeadRelease}
          onPointerCancel={handleBeadRelease}
          onLostPointerCapture={handleBeadRelease}
        >
          {beadIcon.previous ? (
            <span key={`out-${beadIcon.swapId}`} className="sl-bead-icon" data-phase="out">
              <SpaceDockIcon icon={beadIcon.previous} />
            </span>
          ) : null}
          <span
            key={`in-${beadIcon.swapId}`}
            className="sl-bead-icon"
            data-phase={beadIcon.swapId > 0 && beadIcon.previous ? 'in' : 'rest'}
          >
            <SpaceDockIcon icon={beadIcon.current} />
          </span>
        </button>
      </div>

      <button
        type="button"
        className="sl-space-add-ext sl-im-plus"
        aria-label="Crear nuevo espacio"
        title="Nuevo espacio"
        onClick={onCreateSpace}
      >
        <Plus size={18} aria-hidden="true" />
      </button>
    </div>
  );
}
