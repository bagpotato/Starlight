import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
import { computeLiquidBulgePath, isReducedMotionActive } from '../theme/motionHooks';
import './settingsTabRail.css';

export interface SettingsTabRailItem<Id extends string = string> {
  id: Id;
  label: string;
  icon: ComponentType<{ size?: number | string; 'aria-hidden'?: boolean | 'true' | 'false' }>;
}

export interface SettingsTabRailProps<Id extends string = string> {
  tabs: ReadonlyArray<SettingsTabRailItem<Id>>;
  activeId: Id;
  onSelect: (id: Id) => void;
  /** Id of the heading, used by the dialog's aria-labelledby. */
  titleId: string;
  title?: string;
}

export interface PillRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const BULGE_THICKNESS = 12;
const BULGE_BASE = 7.5;
const BULGE_HOVER = 10;
const BULGE_SHOULDER = 20;
const BULGE_SPRING_STIFF = 280;
const BULGE_SPRING_DAMP = 24;

/** Measures the active button relative to the rail list (offset* are layout-relative). */
export function measurePill(button: HTMLElement | null | undefined): PillRect | null {
  if (!button) return null;
  const w = button.offsetWidth;
  const h = button.offsetHeight;
  if (!(w > 0 && h > 0)) return null;
  return { x: button.offsetLeft, y: button.offsetTop, w, h };
}

/**
 * Settings section rail with the SpaceDock language: a sliding pill with a small
 * accent bead follows the active section; the active icon pops and its label is accented.
 * Keeps `<nav aria-label="Secciones de ajustes">` and real buttons labelled by their text.
 */
export function SettingsTabRail<Id extends string>({
  tabs,
  activeId,
  onSelect,
  titleId,
  title = 'Ajustes',
}: SettingsTabRailProps<Id>) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const pillRef = useRef<HTMLSpanElement | null>(null);
  const bulgePathRef = useRef<SVGPathElement | null>(null);
  const buttonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const [ready, setReady] = useState(false);
  const [bulgeVisible, setBulgeVisible] = useState(false);
  const [bulgeLength, setBulgeLength] = useState(160);

  const bulgeStateRef = useRef({
    y: 0,
    v: 0,
    targetY: 0,
    activeCenterY: 0,
    bulge: BULGE_BASE,
    targetBulge: BULGE_BASE,
    length: 160,
    initialized: false,
    rafId: 0,
    lastTime: 0,
  });

  const drawBulge = useCallback(() => {
    const pathEl = bulgePathRef.current;
    if (!pathEl) return;
    const s = bulgeStateRef.current;
    const d = computeLiquidBulgePath({
      length: s.length,
      thickness: BULGE_THICKNESS,
      center: s.y,
      bulge: s.bulge,
      shoulder: BULGE_SHOULDER,
      velocity: s.v,
      orientation: 'vertical-left',
    });
    pathEl.setAttribute('d', d);
  }, []);

  const stopBulgeRaf = useCallback(() => {
    const s = bulgeStateRef.current;
    if (s.rafId && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(s.rafId);
    }
    s.rafId = 0;
    s.lastTime = 0;
  }, []);

  const kickBulgeSpring = useCallback(() => {
    const s = bulgeStateRef.current;
    if (isReducedMotionActive() || typeof requestAnimationFrame !== 'function') {
      stopBulgeRaf();
      s.y = s.targetY;
      s.v = 0;
      s.bulge = BULGE_BASE;
      drawBulge();
      return;
    }
    if (s.rafId) return;
    s.lastTime = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const tick = (now: number) => {
      const st = bulgeStateRef.current;
      const dt = Math.min(0.032, Math.max(0.004, (now - st.lastTime) / 1000 || 0.016));
      st.lastTime = now;

      const accel = BULGE_SPRING_STIFF * (st.targetY - st.y) - BULGE_SPRING_DAMP * st.v;
      st.v = Math.max(-2400, Math.min(2400, st.v + accel * dt));
      st.y += st.v * dt;
      st.bulge += (st.targetBulge - st.bulge) * Math.min(1, dt * 12);

      const settled =
        Math.abs(st.targetY - st.y) < 0.25 &&
        Math.abs(st.v) < 3 &&
        Math.abs(st.targetBulge - st.bulge) < 0.05;

      if (settled) {
        st.y = st.targetY;
        st.v = 0;
        st.bulge = st.targetBulge;
        st.rafId = 0;
        st.lastTime = 0;
        drawBulge();
        return;
      }

      drawBulge();
      st.rafId = requestAnimationFrame(tick);
    };
    s.rafId = requestAnimationFrame(tick);
  }, [drawBulge, stopBulgeRaf]);

  const syncPill = useCallback(() => {
    const pill = pillRef.current;
    if (!pill) return;
    const rect = measurePill(buttonRefs.current.get(activeId));
    if (!rect) {
      pill.dataset.visible = 'false';
      setBulgeVisible(false);
      return;
    }
    pill.dataset.visible = 'true';
    pill.style.width = `${rect.w}px`;
    pill.style.height = `${rect.h}px`;
    pill.style.transform = `translate3d(${rect.x}px, ${rect.y}px, 0)`;

    const centerY = rect.y + rect.h / 2;
    const listHeight = Math.max(listRef.current?.offsetHeight ?? 0, rect.y + rect.h + 4, 80);
    const s = bulgeStateRef.current;
    s.length = listHeight;
    s.activeCenterY = centerY;
    s.targetY = centerY;
    setBulgeLength(listHeight);
    setBulgeVisible(true);

    if (!s.initialized || isReducedMotionActive()) {
      s.y = centerY;
      s.v = 0;
      s.bulge = BULGE_BASE;
      s.targetBulge = BULGE_BASE;
      s.initialized = true;
      drawBulge();
    } else {
      if (Math.abs(centerY - s.y) > 1) {
        s.bulge = BULGE_HOVER;
      }
      s.targetBulge = BULGE_BASE;
      kickBulgeSpring();
    }
  }, [activeId, drawBulge, kickBulgeSpring]);

  useEffect(() => () => stopBulgeRaf(), [stopBulgeRaf]);

  useLayoutEffect(() => {
    syncPill();
    const list = listRef.current;
    if (!list || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(() => syncPill());
    ro.observe(list);
    return () => ro.disconnect();
  }, [syncPill]);

  // Enable the slide transition only after the first placement (no fly-in on open).
  useLayoutEffect(() => {
    if (ready) return;
    const id = requestAnimationFrame(() => setReady(true));
    return () => cancelAnimationFrame(id);
  }, [ready]);

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const keys = ['ArrowDown', 'ArrowUp', 'ArrowRight', 'ArrowLeft', 'Home', 'End'];
    if (!keys.includes(event.key) || tabs.length === 0) return;
    const buttons = tabs.map((t) => buttonRefs.current.get(t.id)).filter((b): b is HTMLButtonElement => !!b);
    const current = buttons.findIndex((b) => b === document.activeElement);
    const from = current >= 0 ? current : Math.max(0, tabs.findIndex((t) => t.id === activeId));
    let next = from;
    if (event.key === 'ArrowDown' || event.key === 'ArrowRight') next = (from + 1) % buttons.length;
    else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') next = (from - 1 + buttons.length) % buttons.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = buttons.length - 1;
    event.preventDefault();
    buttons[next]?.focus();
  };

  return (
    <nav className="sl-settings-nav sl-tab-rail" aria-label="Secciones de ajustes">
      <h2 id={titleId} className="sl-settings-nav-title">
        {title}
      </h2>
      <div
        ref={listRef}
        className="sl-tab-rail-list"
        data-ready={ready ? 'true' : undefined}
        onKeyDown={handleKeyDown}
        onPointerLeave={() => {
          const s = bulgeStateRef.current;
          if (!s.initialized) return;
          s.targetY = s.activeCenterY;
          s.targetBulge = BULGE_BASE;
          kickBulgeSpring();
        }}
      >
        <svg
          className="sl-liquid-bulge-svg sl-tab-rail-bulge"
          aria-hidden="true"
          data-visible={bulgeVisible ? 'true' : 'false'}
          viewBox={`0 0 ${BULGE_THICKNESS} ${bulgeLength}`}
          style={{ height: `${bulgeLength}px` }}
        >
          <path ref={bulgePathRef} className="sl-tab-rail-bulge-path" />
        </svg>
        <span ref={pillRef} className="sl-tab-rail-pill" data-testid="settings-tab-pill" aria-hidden="true" />
        {tabs.map((tab) => {
          const Icon = tab.icon;
          const active = tab.id === activeId;
          return (
            <button
              key={tab.id}
              ref={(el) => {
                if (el) buttonRefs.current.set(tab.id, el);
                else buttonRefs.current.delete(tab.id);
              }}
              type="button"
              className={`sl-settings-nav-btn sl-tab-rail-btn${active ? ' sl-tab-rail-btn--active' : ''}`}
              data-active={active ? 'true' : undefined}
              aria-current={active ? 'page' : undefined}
              onPointerEnter={(e) => {
                const hoverRect = measurePill(e.currentTarget);
                const s = bulgeStateRef.current;
                if (!hoverRect || !s.initialized || isReducedMotionActive()) return;
                const hoverCenter = hoverRect.y + hoverRect.h / 2;
                const pull = Math.max(-18, Math.min(18, (hoverCenter - s.activeCenterY) * 0.25));
                s.targetY = s.activeCenterY + pull;
                s.targetBulge = BULGE_HOVER;
                kickBulgeSpring();
              }}
              onClick={() => onSelect(tab.id)}
            >
              <span className="sl-tab-rail-icon" key={active ? `${tab.id}-on` : tab.id}>
                <Icon size={16} aria-hidden="true" />
              </span>
              <span className="sl-tab-rail-label">{tab.label}</span>
            </button>
          );
        })}
      </div>
    </nav>
  );
}
