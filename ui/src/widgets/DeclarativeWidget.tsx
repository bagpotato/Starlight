import { useEffect, useMemo, useState, type CSSProperties, type ReactNode } from 'react';
import { ExternalLink, ImageOff, Puzzle, Settings2 } from 'lucide-react';
import { ipc } from '../ipc';
import { hasOwn, isPlainObject } from '../security/objects';
import {
  checklistKey,
  DATA_IMAGE,
  formatNumber,
  isWebUrl,
  validateCard,
  type CardElement,
  type DeclarativeCard,
  type Tone,
} from './declarative';

/** Card JSON per widget id (`widgets.card`), dropped when packages change. */
const cardCache = new Map<string, Promise<unknown>>();
const cardChangeListeners = new Set<() => void>();
let cacheBound = false;

function ensureCardCacheBound(): void {
  if (cacheBound) return;
  cacheBound = true;
  ipc.onEvent('widgets.changed', () => {
    cardCache.clear();
    for (const notify of cardChangeListeners) notify();
  });
}

function loadCard(widgetId: string): Promise<unknown> {
  ensureCardCacheBound();
  let p = cardCache.get(widgetId);
  if (!p) {
    p = ipc.call('widgets.card', { id: widgetId });
    cardCache.set(widgetId, p);
    p.catch(() => cardCache.delete(widgetId));
  }
  return p;
}

export function clearDeclarativeCardCache(): void {
  cardCache.clear();
}

export interface DeclarativeWidgetProps {
  widgetId: string;
  settings: Record<string, unknown>;
  onUpdateSettings?: (patch: Record<string, unknown>) => void;
  /** `openUrl` actions and list links (absent = disabled, e.g. gallery preview). */
  onOpenUrl?: (url: string) => void;
  onOpenSettings?: () => void;
  compact?: boolean;
  /** For tests / previews: render this card instead of fetching it. */
  card?: unknown;
}

const toneVar = (tone?: Tone): string =>
  ({
    default: 'var(--sl-ink)',
    muted: 'var(--sl-ink-soft)',
    accent: 'var(--sl-accent)',
    good: 'var(--sl-success, #0E9F6E)',
    warning: 'var(--sl-warning, #D97706)',
    attention: 'var(--sl-danger, #E11D48)',
  })[tone ?? 'default'];

const GAP: Record<string, number> = { none: 0, sm: 4, md: 8, lg: 14 };

function Sparkline({ values, tone }: { values: number[]; tone?: Tone }) {
  if (values.length < 2) return <div className="sl-decl-spark sl-decl-spark--empty" />;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const span = max - min || 1;
  const pts = values.map((v, i) => `${(i / (values.length - 1)) * 100},${30 - ((v - min) / span) * 28 - 1}`).join(' ');
  return (
    <svg className="sl-decl-spark" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">
      <polyline points={pts} fill="none" stroke={toneVar(tone === 'default' || !tone ? 'accent' : tone)} strokeWidth="2" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

function Ring({ value, max = 100, label, tone }: { value: number; max?: number; label?: string; tone?: Tone }) {
  const pct = Math.max(0, Math.min(1, value / (max > 0 ? max : 100)));
  const r = 16;
  const c = 2 * Math.PI * r;
  return (
    <div className="sl-decl-ring" role="img" aria-label={`${label ?? 'Progreso'}: ${Math.round(pct * 100)} %`}>
      <svg viewBox="0 0 40 40" aria-hidden="true">
        <circle cx="20" cy="20" r={r} fill="none" stroke="var(--sl-cell)" strokeWidth="5" />
        <circle
          cx="20"
          cy="20"
          r={r}
          fill="none"
          stroke={toneVar(tone === 'default' || !tone ? 'accent' : tone)}
          strokeWidth="5"
          strokeLinecap="round"
          strokeDasharray={`${pct * c} ${c}`}
          transform="rotate(-90 20 20)"
        />
      </svg>
      <span className="sl-decl-ring-value sl-tabular">{Math.round(pct * 100)} %</span>
      {label ? <span className="sl-decl-label">{label}</span> : null}
    </div>
  );
}

interface RenderCtx {
  settings: Record<string, unknown>;
  onUpdateSettings?: (patch: Record<string, unknown>) => void;
  onOpenUrl?: (url: string) => void;
}

function renderElement(e: CardElement, key: string, ctx: RenderCtx): ReactNode {
  switch (e.type) {
    case 'text': {
      const style: CSSProperties = {
        color: toneVar(e.tone),
        textAlign: e.align === 'center' ? 'center' : e.align === 'end' ? 'right' : 'left',
        fontWeight: e.weight === 'bold' ? 650 : 400,
        ...(e.maxLines ? { WebkitLineClamp: e.maxLines, display: '-webkit-box', WebkitBoxOrient: 'vertical', overflow: 'hidden' } : {}),
      };
      return (
        <p key={key} className={`sl-decl-text sl-decl-text--${e.size ?? 'md'}`} style={style}>
          {e.text}
        </p>
      );
    }
    case 'number':
      return (
        <div key={key} className="sl-decl-number">
          {e.label ? <span className="sl-decl-label">{e.label}</span> : null}
          <span className="sl-decl-number-value sl-tabular">
            {formatNumber(e)}
            {e.unit ? <span className="sl-decl-unit"> {e.unit}</span> : null}
          </span>
          {typeof e.delta === 'number' ? (
            <span className="sl-decl-delta sl-tabular" style={{ color: toneVar(e.delta >= 0 ? 'good' : 'attention') }}>
              {e.delta >= 0 ? '▲' : '▼'} {new Intl.NumberFormat('es-ES', { maximumFractionDigits: 2 }).format(Math.abs(e.delta))}
            </span>
          ) : null}
        </div>
      );
    case 'sparkline':
      return (
        <div key={key} className="sl-decl-block">
          {e.label ? <span className="sl-decl-label">{e.label}</span> : null}
          <Sparkline values={e.values} tone={e.tone} />
        </div>
      );
    case 'ring':
      return <Ring key={key} value={e.value} max={e.max} label={e.label} tone={e.tone} />;
    case 'bars': {
      const max = Math.max(1e-9, ...e.values.map((b) => b.value));
      return (
        <div key={key} className="sl-decl-block">
          {e.label ? <span className="sl-decl-label">{e.label}</span> : null}
          <div className="sl-decl-bars" role="img" aria-label={e.label ?? 'Barras'}>
            {e.values.map((b, i) => (
              <div key={i} className="sl-decl-bar" title={`${b.label}: ${b.value}`}>
                <span
                  className="sl-decl-bar-fill"
                  style={{ height: `${Math.max(2, (Math.max(0, b.value) / max) * 100)}%`, background: toneVar(e.tone === 'default' || !e.tone ? 'accent' : e.tone) }}
                />
                <span className="sl-decl-bar-label">{b.label}</span>
              </div>
            ))}
          </div>
        </div>
      );
    }
    case 'list':
      return (
        <ul key={key} className="sl-decl-list">
          {e.items.map((it, i) => {
            const link = it.url && isWebUrl(it.url) && ctx.onOpenUrl ? it.url : null;
            const body = (
              <>
                <span className="sl-decl-list-title">{it.title}</span>
                {it.subtitle ? <span className="sl-decl-list-sub">{it.subtitle}</span> : null}
              </>
            );
            return (
              <li key={i}>
                {link ? (
                  <button type="button" className="sl-decl-list-link" onClick={() => ctx.onOpenUrl?.(link)}>
                    {body}
                  </button>
                ) : (
                  <div className="sl-decl-list-item">{body}</div>
                )}
              </li>
            );
          })}
        </ul>
      );
    case 'checklist': {
      const stateKey = checklistKey(e.id);
      const saved = isPlainObject(ctx.settings[stateKey]) ? (ctx.settings[stateKey] as Record<string, unknown>) : {};
      return (
        <ul key={key} className="sl-decl-checklist">
          {e.items.map((it) => {
            const checked = hasOwn(saved, it.id) && typeof saved[it.id] === 'boolean' ? (saved[it.id] as boolean) : it.checked;
            return (
              <li key={it.id}>
                <label>
                  <input
                    type="checkbox"
                    checked={checked}
                    disabled={!ctx.onUpdateSettings}
                    onChange={(ev) => ctx.onUpdateSettings?.({ [stateKey]: { ...saved, [it.id]: ev.currentTarget.checked } })}
                  />
                  <span>{it.label}</span>
                </label>
              </li>
            );
          })}
        </ul>
      );
    }
    case 'image':
      // Only inlined `data:` images reach the DOM (the app's CSP allows nothing else anyway).
      return DATA_IMAGE.test(e.src) ? (
        <img key={key} className="sl-decl-image" src={e.src} alt={e.alt} style={{ objectFit: e.fit ?? 'contain' }} />
      ) : (
        <div key={key} className="sl-decl-image sl-decl-image--missing" role="img" aria-label={e.alt}>
          <ImageOff size={16} aria-hidden="true" />
        </div>
      );
    case 'row':
    case 'column':
      return (
        <div
          key={key}
          className={`sl-decl-${e.type}`}
          style={{ gap: GAP[e.gap ?? 'md'] }}
        >
          {e.items.map((c, i) => renderElement(c, `${key}.${i}`, ctx))}
        </div>
      );
    default:
      return null;
  }
}

/** Renders a validated declarative card. */
export function DeclarativeCardView({
  card,
  settings,
  onUpdateSettings,
  onOpenUrl,
  onOpenSettings,
}: {
  card: DeclarativeCard;
  settings: Record<string, unknown>;
  onUpdateSettings?: (patch: Record<string, unknown>) => void;
  onOpenUrl?: (url: string) => void;
  onOpenSettings?: () => void;
}) {
  const ctx: RenderCtx = { settings, onUpdateSettings, onOpenUrl };
  return (
    <div className="sl-decl" data-testid="declarative-card">
      {card.title ? <h4 className="sl-decl-title">{card.title}</h4> : null}
      <div className="sl-decl-body">{card.body.map((e, i) => renderElement(e, String(i), ctx))}</div>
      {card.actions?.length ? (
        <div className="sl-decl-actions">
          {card.actions.map((a, i) =>
            a.type === 'openUrl' ? (
              <button
                key={i}
                type="button"
                className="sl-decl-action"
                disabled={!onOpenUrl || !isWebUrl(a.url)}
                onClick={() => onOpenUrl?.(a.url)}
              >
                <ExternalLink size={12} aria-hidden="true" />
                {a.title}
              </button>
            ) : (
              <button key={i} type="button" className="sl-decl-action" disabled={!onOpenSettings} onClick={() => onOpenSettings?.()}>
                <Settings2 size={12} aria-hidden="true" />
                {a.title}
              </button>
            ),
          )}
        </div>
      ) : null}
    </div>
  );
}

/** A declarative package: fetches its card from the host, validates it, renders it. */
export function DeclarativeWidget({ widgetId, settings, onUpdateSettings, onOpenUrl, onOpenSettings, card: given }: DeclarativeWidgetProps) {
  const [raw, setRaw] = useState<{ ok: true; value: unknown } | { ok: false; message: string } | null>(
    given !== undefined ? { ok: true, value: given } : null,
  );
  const [refreshTick, setRefreshTick] = useState(0);

  useEffect(() => {
    if (given !== undefined) return;
    ensureCardCacheBound();
    const bump = () => setRefreshTick((n) => n + 1);
    cardChangeListeners.add(bump);
    return () => {
      cardChangeListeners.delete(bump);
    };
  }, [given]);

  useEffect(() => {
    if (given !== undefined) {
      setRaw({ ok: true, value: given });
      return;
    }
    let alive = true;
    setRaw(null);
    loadCard(widgetId).then(
      (value) => alive && setRaw({ ok: true, value }),
      (err: unknown) => alive && setRaw({ ok: false, message: err instanceof Error ? err.message : String(err) }),
    );
    return () => {
      alive = false;
    };
  }, [widgetId, given, refreshTick]);
  const result = useMemo(() => (raw?.ok ? validateCard(raw.value) : null), [raw]);

  if (!raw) return <div className="sl-decl sl-decl--loading" aria-busy="true" />;
  if (!raw.ok || !result || !result.ok) {
    const detail = !raw.ok ? raw.message : result && !result.ok ? result.errors.slice(0, 3).join(' · ') : '';
    return (
      <div className="sl-widget-unavailable" role="status">
        <Puzzle size={18} aria-hidden="true" />
        <span>Tarjeta declarativa no válida</span>
        <span className="sl-widget-unavailable-detail">{detail}</span>
      </div>
    );
  }
  return (
    <DeclarativeCardView
      card={result.card}
      settings={settings}
      onUpdateSettings={onUpdateSettings}
      onOpenUrl={onOpenUrl}
      onOpenSettings={onOpenSettings}
    />
  );
}
