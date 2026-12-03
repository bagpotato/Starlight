import { useEffect, useRef, useState, type ComponentType } from 'react';
import { Puzzle } from 'lucide-react';
import type { WidgetCard } from '../types/model';
import { ipc, isWebView2 } from '../ipc';
import { isPlainObject } from '../security/objects';
import { cardProfileOf, computeCardOwners, useStarlightStore } from '../store/useStarlightStore';
import { DeclarativeWidget } from './DeclarativeWidget';
import { usePackageKind } from './packageKinds';
import { subscribeThemeTokens } from './widgetTheme';
import {
  BarsVisitasWidget,
  ClockWorldWidget,
  HeatmapActividadWidget,
  MetricIngresosWidget,
  NotesPadWidget,
  RingConversionWidget,
  TasksChecklistWidget,
  type BuiltinWidgetProps,
} from './BuiltinWidgets';
import './widgets.css';

export interface WidgetHostProps {
  card: WidgetCard;
  onUpdateSettings: (patch: Record<string, unknown>) => void;
  compact?: boolean;
  /**
   * Static preview (gallery, overlay): packaged widgets are never started here — their
   * code only ever runs in the base layer, bound to a real card.
   */
  preview?: boolean;
  /** Card size in grid cells (passed to the widget as `sl.size`). */
  gridSize?: { w: number; h: number };
  /**
   * Gallery live preview: installed packages run for real, sandboxed, as a `preview-<id>`
   * instance (read-only storage, no UI side effects on the host).
   */
  livePreview?: boolean;
}

const BUILTIN_WIDGET_MAP: Record<string, ComponentType<BuiltinWidgetProps>> = {
  'metric-ingresos': MetricIngresosWidget,
  'ring-conversion': RingConversionWidget,
  'bars-visitas': BarsVisitasWidget,
  'tasks-checklist': TasksChecklistWidget,
  'heatmap-actividad': HeatmapActividadWidget,
  'notes-pad': NotesPadWidget,
  'clock-world': ClockWorldWidget,
};

export function isBuiltinWidget(widgetId: string): boolean {
  return Object.prototype.hasOwnProperty.call(BUILTIN_WIDGET_MAP, widgetId);
}

/** Same rule as sl-core `is_valid_package_id`. */
export function isValidPackageId(id: string): boolean {
  return /^[A-Za-z0-9._-]{1,128}$/.test(id) && id !== '.' && id !== '..';
}

export const WIDGET_SCHEME = 'starlight-widget';
/** `{type:'starlight:init', v:1}` + one transferred port (the SDK's `connect()` waits for it). */
export const WIDGET_INIT_MESSAGE = { type: 'starlight:init', v: 1 } as const;
/** `net.fetch` may take up to 15 s on the host. */
const WIDGET_CALL_TIMEOUT_MS = 20_000;
/** Largest message relayed from a widget (the broker's limit). */
const MAX_WIDGET_MESSAGE_CHARS = 1024 * 1024;

export function widgetFrameSrc(widgetId: string): string {
  return `${WIDGET_SCHEME}://${widgetId}/`;
}

/** CSS custom property → SDK theme token (`sl.theme`, written back as `--sl-<token>`). */
const THEME_TOKENS: Array<[token: string, cssVar: string]> = [
  ['accent', '--sl-accent'],
  ['bg', '--sl-card'],
  ['surface', '--sl-canvas-subtle'],
  ['text', '--sl-ink'],
  ['text-muted', '--sl-ink-soft'],
  ['border', '--sl-border'],
  ['danger', '--sl-danger'],
  ['radius', '--sl-radius-button'],
  ['font', '--sl-font-sans'],
];

export function readThemeTokens(el: Element | null = typeof document !== 'undefined' ? document.documentElement : null): Record<string, string> {
  const out: Record<string, string> = {};
  if (!el || typeof getComputedStyle !== 'function') return out;
  const cs = getComputedStyle(el);
  for (const [token, cssVar] of THEME_TOKENS) {
    const v = cs.getPropertyValue(cssVar).trim();
    if (v && v.length <= 256) out[token] = v;
  }
  return out;
}

type FrameStatus = 'loading' | 'ready' | 'error';

interface WidgetBinding {
  /** Called on the iframe's `load` (every reload gets a fresh port and instance). */
  attach(frameWindow: Window | null): void;
  /** Rust → widget (`widget.message` events) for this card. */
  deliver(message: unknown): void;
  postEvent(name: string, data: unknown): void;
  /** Whether the host instance is open (`widget.open` succeeded for the current frame). */
  isOpen(): boolean;
  dispose(): void;
}

export interface BindingOptions {
  cardId: string;
  widgetId: string;
  getSize: () => { w: number; h: number; widthPx: number; heightPx: number };
  getSettings: () => Record<string, unknown>;
  getTheme: () => Record<string, string>;
  /** Profile of the card's space (`sl.browser.*` data scope). */
  getProfile?: () => { profileId: string; private: boolean } | null;
  onStatus: (s: FrameStatus, detail?: string) => void;
  /** For tests. */
  channelFactory?: () => MessageChannel;
}

/**
 * The MessageChannel handshake of `crates/sl-widgets/README.md`: on every frame load a new
 * channel; `port2` goes to the frame with `starlight:init`; everything arriving on `port1`
 * is relayed to Rust tagged with **this card's id** (the widget never names its instance),
 * and Rust's replies are posted back on the same port.
 */
export function createWidgetBinding(o: BindingOptions): WidgetBinding {
  let port: MessagePort | null = null;
  let opened = false;
  /** Generation whose `widget.open` is in flight (a repeated `hello` is ignored). */
  let openingGen: number | null = null;
  let generation = 0;
  let disposed = false;

  const close = () => {
    if (port) {
      port.onmessage = null;
      port.close();
      port = null;
    }
    if (opened) {
      opened = false;
      void ipc.call('widget.close', { cardId: o.cardId }).catch(() => {});
    }
  };

  const post = (gen: number, msg: unknown) => {
    if (gen === generation && port && msg !== null && msg !== undefined) port.postMessage(msg);
  };

  const relay = async (gen: number, data: unknown) => {
    if (disposed || gen !== generation || !isPlainObject(data) || typeof data.type !== 'string') return;
    let size = 0;
    try {
      size = JSON.stringify(data).length;
    } catch {
      return;
    }
    if (size > MAX_WIDGET_MESSAGE_CHARS) return;
    if (data.type === 'hello') {
      // One `widget.open` per frame load: a widget spamming `hello` must not
      // open (and leak) host instances (MEDIO 13).
      if (opened || openingGen === gen) return;
      openingGen = gen;
      try {
        const profile = o.getProfile?.() ?? null;
        const ready = await ipc.call('widget.open', {
          cardId: o.cardId,
          widgetId: o.widgetId,
          size: o.getSize(),
          theme: o.getTheme(),
          settings: o.getSettings(),
          ...(profile ? { profileId: profile.profileId, private: profile.private } : {}),
        });
        if (openingGen === gen) openingGen = null;
        if (gen !== generation || disposed) {
          // Unmounted (or reloaded) while the open was in flight: the host already
          // created the instance, close it unless a newer frame is opening it again.
          if (disposed || (!opened && openingGen === null)) {
            void ipc.call('widget.close', { cardId: o.cardId }).catch(() => {});
          }
          return;
        }
        opened = true;
        post(gen, ready);
        o.onStatus('ready');
      } catch (err) {
        if (openingGen === gen) openingGen = null;
        if (gen === generation && !disposed) o.onStatus('error', err instanceof Error ? err.message : String(err));
      }
      return;
    }
    if (!opened) return;
    try {
      const reply = await ipc.call('widget.message', { cardId: o.cardId, message: data }, WIDGET_CALL_TIMEOUT_MS);
      post(gen, reply);
    } catch {
      // The widget's own call timeout reports it.
    }
  };

  return {
    attach(frameWindow) {
      if (disposed) return;
      close();
      generation += 1;
      const gen = generation;
      if (!frameWindow) return;
      const ch = o.channelFactory ? o.channelFactory() : new MessageChannel();
      port = ch.port1;
      port.onmessage = (ev: MessageEvent) => void relay(gen, ev.data);
      port.start?.();
      // The frame has an opaque origin (sandbox without allow-same-origin): '*' is the only
      // possible target; the SDK accepts the init only from its parent with exactly one port.
      frameWindow.postMessage(WIDGET_INIT_MESSAGE, '*', [ch.port2]);
    },
    deliver(message) {
      if (opened) post(generation, message);
    },
    postEvent(name, data) {
      if (opened) post(generation, { type: 'event', name, data });
    },
    isOpen() {
      return opened && !disposed;
    },
    dispose() {
      disposed = true;
      close();
    },
  };
}

function PackagedWidgetFrame({ card, gridSize, compact }: { card: WidgetCard; gridSize?: { w: number; h: number }; compact?: boolean }) {
  const frameRef = useRef<HTMLIFrameElement | null>(null);
  const hostRef = useRef<HTMLDivElement | null>(null);
  const bindingRef = useRef<WidgetBinding | null>(null);
  const [status, setStatus] = useState<{ s: FrameStatus; detail?: string }>({ s: 'loading' });
  const latest = useRef({ card, gridSize });
  latest.current = { card, gridSize };

  const measure = () => {
    const el = hostRef.current;
    const g = latest.current.gridSize;
    return {
      w: Math.max(1, Math.round(g?.w ?? 2)),
      h: Math.max(1, Math.round(g?.h ?? 2)),
      widthPx: el?.clientWidth ?? 0,
      heightPx: el?.clientHeight ?? 0,
    };
  };

  useEffect(() => {
    const binding = createWidgetBinding({
      cardId: card.id,
      widgetId: card.widgetId,
      getSize: measure,
      getSettings: () => latest.current.card.instanceSettings ?? {},
      getTheme: () => readThemeTokens(),
      getProfile: () => cardProfileOf(useStarlightStore.getState(), card.id),
      onStatus: (s, detail) => setStatus({ s, ...(detail ? { detail } : {}) }),
    });
    bindingRef.current = binding;
    const unsub = ipc.onEvent('widget.message', ({ cardId, message }) => {
      if (cardId === card.id) binding.deliver(message);
    });
    // The frame may already have loaded before this effect ran.
    const frame = frameRef.current;
    if (frame?.contentWindow && frame.dataset.loaded === '1') binding.attach(frame.contentWindow);
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver === 'function' && hostRef.current) {
      ro = new ResizeObserver(() => binding.postEvent('resize', measure()));
      ro.observe(hostRef.current);
    }
    // Light/dark, accent or font changes while the widget runs (MEDIO 13).
    const unsubTheme = subscribeThemeTokens(
      () => readThemeTokens(),
      (theme) => {
        if (!binding.isOpen()) return;
        binding.postEvent('theme', theme);
        void ipc.call('widget.update', { cardId: card.id, theme }).catch(() => {});
      },
    );
    return () => {
      unsubTheme();
      ro?.disconnect();
      unsub();
      binding.dispose();
      bindingRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [card.id, card.widgetId]);

  // Settings edited by the user: tell the host (sl.settings.get) and the widget.
  // Only once the instance is open — `widget.open` already carries the initial
  // settings, and the host has no instance to update before it (MEDIO 13).
  useEffect(() => {
    const binding = bindingRef.current;
    if (!binding?.isOpen()) return;
    const settings = card.instanceSettings ?? {};
    binding.postEvent('settings', settings);
    void ipc.call('widget.update', { cardId: card.id, settings }).catch(() => {});
  }, [card.id, card.instanceSettings]);

  return (
    <div ref={hostRef} className="sl-widget-frame-wrap" data-status={status.s}>
      <iframe
        ref={frameRef}
        className="sl-widget-iframe"
        sandbox="allow-scripts"
        referrerPolicy="no-referrer"
        title={card.title ?? card.widgetId}
        src={widgetFrameSrc(card.widgetId)}
        onLoad={(e) => {
          const f = e.currentTarget;
          f.dataset.loaded = '1';
          bindingRef.current?.attach(f.contentWindow);
        }}
        style={compact ? { pointerEvents: 'none' } : undefined}
      />
      {status.s === 'error' && (
        <div className="sl-widget-unavailable" role="status">
          <Puzzle size={18} aria-hidden="true" />
          <span>Widget no disponible</span>
          <span className="sl-widget-unavailable-detail">{status.detail ?? card.widgetId}</span>
        </div>
      )}
    </div>
  );
}

function PackagedWidgetPreview({ card }: { card: WidgetCard }) {
  return (
    <div className="sl-widget-unavailable sl-widget-preview" aria-hidden="true">
      <Puzzle size={22} />
      <span>{card.title ?? card.widgetId}</span>
      <span className="sl-widget-unavailable-detail">{widgetFrameSrc(card.widgetId)}</span>
    </div>
  );
}

function PackagedWidget({ card, onUpdateSettings, compact, preview, gridSize, livePreview }: WidgetHostProps) {
  const kind = usePackageKind(card.widgetId);
  if (kind === 'declarative') {
    const interactive = !preview && !livePreview;
    return (
      <DeclarativeWidget
        widgetId={card.widgetId}
        settings={card.instanceSettings ?? {}}
        onUpdateSettings={interactive ? onUpdateSettings : undefined}
        onOpenUrl={
          interactive
            ? (url) => {
                const st = useStarlightStore.getState();
                const spaceId = computeCardOwners(st).get(card.id);
                st.addWebCard(url, { ...(spaceId ? { spaceId } : {}), afterCardId: card.id });
              }
            : undefined
        }
        onOpenSettings={interactive ? () => useStarlightStore.getState().setActiveOverlay('settings', 'widgets') : undefined}
        compact={compact}
      />
    );
  }
  const live = !preview || (livePreview && kind === 'code' && isWebView2());
  return live ? <PackagedWidgetFrame card={card} gridSize={gridSize} compact={compact} /> : <PackagedWidgetPreview card={card} />;
}

export function WidgetHost({ card, onUpdateSettings, compact, preview, gridSize, livePreview }: WidgetHostProps) {
  // hasOwn: a widgetId such as "constructor" or "__proto__" must not resolve
  // to an Object.prototype member.
  const BuiltinComponent = isBuiltinWidget(card.widgetId) ? BUILTIN_WIDGET_MAP[card.widgetId] : undefined;
  const hostClass = compact ? 'sl-widget-host sl-widget-host--compact' : 'sl-widget-host';

  if (BuiltinComponent) {
    return (
      <div className={hostClass} data-widget-id={card.widgetId}>
        <BuiltinComponent settings={card.instanceSettings} onUpdateSettings={onUpdateSettings} compact={compact} />
      </div>
    );
  }

  return (
    <div className={`${hostClass} sl-widget-host--packaged`} data-widget-id={card.widgetId}>
      {!isValidPackageId(card.widgetId) ? (
        <PackagedWidgetPreview card={card} />
      ) : (
        <PackagedWidget
          card={card}
          onUpdateSettings={onUpdateSettings}
          compact={compact}
          preview={preview}
          gridSize={gridSize}
          livePreview={livePreview}
        />
      )}
    </div>
  );
}
