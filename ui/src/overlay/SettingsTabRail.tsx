import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react';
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
  const buttonRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const [ready, setReady] = useState(false);

  const syncPill = useCallback(() => {
    const pill = pillRef.current;
    if (!pill) return;
    const rect = measurePill(buttonRefs.current.get(activeId));
    if (!rect) {
      pill.dataset.visible = 'false';
      return;
    }
    pill.dataset.visible = 'true';
    pill.style.width = `${rect.w}px`;
    pill.style.height = `${rect.h}px`;
    pill.style.transform = `translate3d(${rect.x}px, ${rect.y}px, 0)`;
  }, [activeId]);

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
      >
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
