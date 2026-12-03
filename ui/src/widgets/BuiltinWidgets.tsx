import { useEffect, useId, useMemo, useState, type FormEvent } from 'react';
import { ipc } from '../ipc';
import type { ActivityHeatmap } from '../types/contracts';

export interface BuiltinWidgetProps {
  settings: Record<string, unknown>;
  onUpdateSettings: (patch: Record<string, unknown>) => void;
  compact?: boolean;
}

/* ============================================================================
 * 1. Ingresos (metric-ingresos)
 * ========================================================================== */

const DEFAULT_REVENUE_SERIES = [
  28, 34, 30, 33, 27, 29, 32, 33, 41, 37, 43, 48, 51, 45,
];

function buildSmoothSparklinePaths(
  series: number[],
  width: number,
  height: number,
  padTop: number,
  padBottom: number,
): { linePath: string; areaPath: string } {
  const safeSeries = series.length >= 2 ? series : DEFAULT_REVENUE_SERIES;
  let minVal = Infinity;
  let maxVal = -Infinity;
  for (const v of safeSeries) {
    if (v < minVal) minVal = v;
    if (v > maxVal) maxVal = v;
  }
  const span = Math.max(maxVal - minVal, 1);
  const usableH = Math.max(height - padTop - padBottom, 4);
  const stepX = width / (safeSeries.length - 1);

  const pts = safeSeries.map((val, idx) => {
    const x = idx * stepX;
    const norm = (val - minVal) / span;
    const y = padTop + (1 - norm) * usableH;
    return { x, y };
  });

  const first = pts[0];
  const last = pts[pts.length - 1];
  if (!first || !last) {
    return { linePath: '', areaPath: '' };
  }

  // Smooth Catmull-Rom / cubic Bezier segments with gentle tension
  let line = `M ${first.x.toFixed(2)} ${first.y.toFixed(2)}`;
  for (let i = 0; i < pts.length - 1; i += 1) {
    const p0 = pts[Math.max(i - 1, 0)] ?? first;
    const p1 = pts[i] ?? first;
    const p2 = pts[i + 1] ?? last;
    const p3 = pts[Math.min(i + 2, pts.length - 1)] ?? last;

    const tension = 0.22;
    const cp1x = p1.x + (p2.x - p0.x) * tension;
    const cp1y = p1.y + (p2.y - p0.y) * tension;
    const cp2x = p2.x - (p3.x - p1.x) * tension;
    const cp2y = p2.y - (p3.y - p1.y) * tension;

    line += ` C ${cp1x.toFixed(2)} ${cp1y.toFixed(2)}, ${cp2x.toFixed(2)} ${cp2y.toFixed(2)}, ${p2.x.toFixed(2)} ${p2.y.toFixed(2)}`;
  }

  const area = `${line} L ${last.x.toFixed(2)} ${height.toFixed(2)} L ${first.x.toFixed(2)} ${height.toFixed(2)} Z`;
  return { linePath: line, areaPath: area };
}

export function MetricIngresosWidget({ settings }: BuiltinWidgetProps) {
  const gradId = useId();
  const value =
    typeof settings.value === 'string' && settings.value.trim().length > 0
      ? settings.value
      : '$ 48.920';
  const delta =
    typeof settings.delta === 'string' && settings.delta.trim().length > 0
      ? settings.delta
      : '+12,4 %';
  const comparison =
    typeof settings.comparison === 'string' && settings.comparison.trim().length > 0
      ? settings.comparison
      : 'vs. mes anterior';
  const rawSeries = Array.isArray(settings.series)
    ? settings.series.filter((n): n is number => typeof n === 'number' && Number.isFinite(n))
    : DEFAULT_REVENUE_SERIES;
  const series = rawSeries.length >= 2 ? rawSeries : DEFAULT_REVENUE_SERIES;

  const { linePath, areaPath } = useMemo(
    () => buildSmoothSparklinePaths(series, 260, 76, 12, 16),
    [series],
  );

  return (
    <div className="sl-w-metric">
      <div className="sl-w-metric-head">
        <div className="sl-w-metric-value sl-tabular">{value}</div>
        <div className="sl-w-metric-meta">
          <span className="sl-w-metric-pill sl-tabular">{delta}</span>
          <span className="sl-w-metric-comp">{comparison}</span>
        </div>
      </div>

      <div className="sl-w-metric-chart" aria-hidden="true">
        <svg
          className="sl-w-metric-svg"
          viewBox="0 0 260 76"
          preserveAspectRatio="none"
        >
          <defs>
            <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="var(--sl-accent)" stopOpacity="0.22" />
              <stop offset="100%" stopColor="var(--sl-accent)" stopOpacity="0" />
            </linearGradient>
          </defs>
          <path d={areaPath} fill={`url(#${gradId})`} />
          <path
            d={linePath}
            fill="none"
            stroke="var(--sl-accent)"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            vectorEffect="non-scaling-stroke"
          />
        </svg>
      </div>
    </div>
  );
}

/* ============================================================================
 * 2. Conversión (ring-conversion)
 * ========================================================================== */

export function RingConversionWidget({ settings }: BuiltinWidgetProps) {
  const rawPercent = typeof settings.percent === 'number' ? settings.percent : 68;
  const percent = Math.max(0, Math.min(100, Math.round(rawPercent)));

  const radius = 44;
  const strokeWidth = 10;
  const circumference = 2 * Math.PI * radius;
  const dashOffset = circumference * (1 - percent / 100);

  return (
    <div
      className="sl-w-ring"
      role="img"
      aria-label={`Conversión: ${percent} %`}
    >
      <div className="sl-w-ring-wrap">
        <svg className="sl-w-ring-svg" viewBox="0 0 120 120">
          <circle
            className="sl-w-ring-track"
            cx="60"
            cy="60"
            r={radius}
            strokeWidth={strokeWidth}
          />
          <circle
            className="sl-w-ring-progress"
            cx="60"
            cy="60"
            r={radius}
            strokeWidth={strokeWidth}
            strokeDasharray={circumference}
            strokeDashoffset={dashOffset}
            strokeLinecap="round"
            transform="rotate(-90 60 60)"
          />
        </svg>
        <span className="sl-w-ring-label sl-tabular">{percent} %</span>
      </div>
    </div>
  );
}

/* ============================================================================
 * 3. Visitas por hora (bars-visitas)
 * ========================================================================== */

const DEFAULT_HOURLY_VISITS = [
  16, 26, 20, 32, 42, 46, 56, 62, 58, 66, 72, 74,
  68, 86, 72, 66, 60, 50, 48, 44, 36, 28, 30, 18,
];

const HOUR_TICKS = ['00', '06', '12', '18', '24'] as const;

export function BarsVisitasWidget({
  settings,
  onUpdateSettings,
  compact,
}: BuiltinWidgetProps) {
  const rawValues = Array.isArray(settings.values)
    ? settings.values.filter((v): v is number => typeof v === 'number' && Number.isFinite(v))
    : DEFAULT_HOURLY_VISITS;

  const values = useMemo(() => {
    const out: number[] = [];
    for (let i = 0; i < 24; i += 1) {
      out.push(rawValues[i] ?? DEFAULT_HOURLY_VISITS[i] ?? 20);
    }
    return out;
  }, [rawValues]);

  const settingsHour =
    typeof settings.activeHour === 'number' &&
    settings.activeHour >= 0 &&
    settings.activeHour < 24
      ? Math.floor(settings.activeHour)
      : 13;

  const [hoveredHour, setHoveredHour] = useState<number | null>(null);
  const [inspected, setInspected] = useState(false);

  const maxVal = useMemo(() => {
    let m = 1;
    for (const v of values) {
      if (v > m) m = v;
    }
    return m;
  }, [values]);

  const readoutHour = hoveredHour ?? (inspected ? settingsHour : null);
  const readoutVal = readoutHour !== null ? values[readoutHour] ?? 0 : null;

  const handleSelectHour = (hour: number) => {
    if (compact) return;
    setInspected(true);
    onUpdateSettings({ activeHour: hour });
  };

  return (
    <div
      className="sl-w-bars"
      onMouseLeave={() => setHoveredHour(null)}
    >
      {readoutHour !== null && readoutVal !== null && !compact ? (
        <div className="sl-w-bars-readout sl-tabular" aria-live="polite">
          {String(readoutHour).padStart(2, '0')}:00 · {readoutVal} visitas
        </div>
      ) : null}

      <div className="sl-w-bars-plot" role="group" aria-label="Visitas por hora">
        {values.map((val, hour) => {
          const pct = Math.max(8, Math.round((val / maxVal) * 100));
          const isActive = hour === settingsHour;
          const label = `${String(hour).padStart(2, '0')}:00, ${val} visitas`;

          return (
            <button
              key={hour}
              type="button"
              className={`sl-w-bar-col${isActive ? ' is-active' : ''}`}
              aria-label={label}
              aria-pressed={isActive}
              disabled={compact}
              onClick={() => handleSelectHour(hour)}
              onMouseEnter={() => {
                if (!compact) setHoveredHour(hour);
              }}
              onFocus={() => {
                if (!compact) setHoveredHour(hour);
              }}
              onBlur={() => setHoveredHour(null)}
            >
              <span
                className="sl-w-bar-fill"
                style={{ height: `${pct}%` }}
              />
            </button>
          );
        })}
      </div>

      <div className="sl-w-bars-axis sl-tabular" aria-hidden="true">
        {HOUR_TICKS.map((tick) => (
          <span key={tick}>{tick}</span>
        ))}
      </div>
    </div>
  );
}

/* ============================================================================
 * 4. Tareas (tasks-checklist)
 * ========================================================================== */

interface TaskItem {
  id: string;
  text: string;
  done: boolean;
}

const DEFAULT_TASKS: TaskItem[] = [
  { id: 't1', text: 'Revisar las métricas de la semana', done: true },
  { id: 't2', text: 'Responder las solicitudes de soporte', done: true },
  { id: 't3', text: 'Actualizar la documentación', done: false },
];

function parseTasks(raw: unknown): TaskItem[] {
  if (!Array.isArray(raw)) return DEFAULT_TASKS;
  const parsed: TaskItem[] = [];
  for (let i = 0; i < raw.length; i += 1) {
    const entry = raw[i];
    if (
      typeof entry === 'object' &&
      entry !== null &&
      'text' in entry &&
      typeof (entry as { text: unknown }).text === 'string'
    ) {
      const rec = entry as { id?: unknown; text: string; done?: unknown };
      parsed.push({
        id: typeof rec.id === 'string' ? rec.id : `task-${i}`,
        text: rec.text,
        done: Boolean(rec.done),
      });
    }
  }
  return parsed.length > 0 ? parsed : DEFAULT_TASKS;
}

export function TasksChecklistWidget({
  settings,
  onUpdateSettings,
  compact,
}: BuiltinWidgetProps) {
  const items = useMemo(() => parseTasks(settings.items), [settings.items]);
  const [draft, setDraft] = useState('');

  const handleToggle = (id: string) => {
    if (compact) return;
    const next = items.map((item) =>
      item.id === id ? { ...item, done: !item.done } : item,
    );
    onUpdateSettings({ items: next });
  };

  const handleAdd = (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (compact) return;
    const text = draft.trim();
    if (!text) return;
    const next: TaskItem[] = [
      ...items,
      { id: `t-${Date.now().toString(36)}`, text, done: false },
    ];
    setDraft('');
    onUpdateSettings({ items: next });
  };

  return (
    <div className="sl-w-tasks">
      <ul className="sl-w-tasks-list">
        {items.map((item) => (
          <li key={item.id} className="sl-w-task-row">
            <button
              type="button"
              className={`sl-w-task-btn${item.done ? ' is-done' : ''}`}
              role="checkbox"
              aria-checked={item.done}
              disabled={compact}
              onClick={() => handleToggle(item.id)}
            >
              <span className="sl-w-task-box" aria-hidden="true">
                {item.done ? (
                  <svg viewBox="0 0 14 14" className="sl-w-task-check">
                    <path
                      d="M3 7.3L5.7 10L11 4.4"
                      fill="none"
                      stroke="currentColor"
                      strokeWidth="2.1"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                ) : null}
              </span>
              <span className="sl-w-task-text">{item.text}</span>
            </button>
          </li>
        ))}
      </ul>

      {!compact ? (
        <form className="sl-w-tasks-add" onSubmit={handleAdd}>
          <input
            type="text"
            className="sl-w-tasks-input"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder="Añadir tarea…"
            aria-label="Añadir tarea"
          />
        </form>
      ) : null}
    </div>
  );
}

/* ============================================================================
 * 5. Actividad (heatmap-actividad)
 * ========================================================================== */

const HEATMAP_DAYS = 7;
const HEATMAP_HOURS = 24;

// 7 rows (Lunes..Domingo) × 24 columns (00..23 local hours),
// with soft diurnal density faithful to image.png / image copy.png.
const DEFAULT_HEATMAP_COUNTS: number[][] = [
  [1, 0, 0, 0, 1, 2, 4, 7, 10, 11, 13, 12, 11, 14, 12, 11, 10, 9, 8, 6, 5, 4, 2, 1],
  [0, 0, 0, 0, 0, 2, 5, 8, 9, 12, 11, 10, 12, 15, 13, 12, 11, 10, 8, 7, 5, 3, 2, 1],
  [1, 0, 0, 0, 1, 3, 4, 7, 11, 10, 12, 13, 10, 13, 14, 11, 9, 9, 7, 6, 4, 3, 2, 1],
  [0, 0, 0, 0, 0, 1, 4, 6, 9, 11, 10, 12, 14, 16, 12, 10, 11, 9, 8, 6, 4, 3, 1, 0],
  [1, 0, 0, 0, 1, 2, 5, 7, 10, 11, 12, 11, 10, 12, 11, 9, 8, 7, 6, 5, 4, 3, 2, 1],
  [0, 0, 0, 0, 0, 1, 2, 3, 5, 7, 8, 9, 8, 7, 6, 7, 6, 5, 5, 4, 3, 2, 1, 0],
  [0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 6, 7, 6, 5, 5, 4, 4, 3, 3, 2, 2, 1, 0, 0],
];

function buildActivityHeatmap(counts: number[][]): ActivityHeatmap {
  let max = 0;
  let total = 0;
  for (const row of counts) {
    for (const val of row) {
      if (val > max) max = val;
      total += val;
    }
  }
  return { counts, max, total };
}

const DEFAULT_ACTIVITY_HEATMAP: ActivityHeatmap = buildActivityHeatmap(
  DEFAULT_HEATMAP_COUNTS,
);

const DAY_NAMES = [
  'Lunes',
  'Martes',
  'Miércoles',
  'Jueves',
  'Viernes',
  'Sábado',
  'Domingo',
] as const;

function parseActivityHeatmap(raw: unknown): ActivityHeatmap | null {
  if (typeof raw !== 'object' || raw === null || !('counts' in raw)) {
    return null;
  }
  const candidate = raw as { counts?: unknown; max?: unknown; total?: unknown };
  if (!Array.isArray(candidate.counts) || candidate.counts.length !== HEATMAP_DAYS) {
    return null;
  }

  const normalized: number[][] = [];
  let computedMax = 0;
  let computedTotal = 0;

  for (let d = 0; d < HEATMAP_DAYS; d += 1) {
    const row = candidate.counts[d];
    if (!Array.isArray(row) || row.length !== HEATMAP_HOURS) {
      return null;
    }
    const cleanRow: number[] = [];
    for (let h = 0; h < HEATMAP_HOURS; h += 1) {
      const val = row[h];
      const n =
        typeof val === 'number' && Number.isFinite(val) && val > 0
          ? Math.round(val)
          : 0;
      if (n > computedMax) computedMax = n;
      computedTotal += n;
      cleanRow.push(n);
    }
    normalized.push(cleanRow);
  }

  const max =
    typeof candidate.max === 'number' &&
    Number.isFinite(candidate.max) &&
    candidate.max >= computedMax
      ? candidate.max
      : computedMax;

  const total =
    typeof candidate.total === 'number' &&
    Number.isFinite(candidate.total) &&
    candidate.total >= 0
      ? candidate.total
      : computedTotal;

  return { counts: normalized, max, total };
}

function countToIntensityLevel(count: number, max: number): 0 | 1 | 2 | 3 | 4 {
  if (count <= 0 || max <= 0) return 0;
  const ratio = count / max;
  if (ratio <= 0.25) return 1;
  if (ratio <= 0.5) return 2;
  if (ratio <= 0.75) return 3;
  return 4;
}

function formatHeatmapTooltip(dayIdx: number, hourIdx: number, count: number): string {
  const day = DAY_NAMES[dayIdx] ?? 'Día';
  const hour = `${String(hourIdx).padStart(2, '0')}:00`;
  return `${day} ${hour} · ${count} ${count === 1 ? 'visita' : 'visitas'}`;
}

export function HeatmapActividadWidget({ settings, compact }: BuiltinWidgetProps) {
  const settingsHeatmap = useMemo(
    () => parseActivityHeatmap(settings.heatmap),
    [settings.heatmap],
  );
  const [fetchedHeatmap, setFetchedHeatmap] = useState<ActivityHeatmap | null>(null);
  const [selected, setSelected] = useState<{ day: number; hour: number } | null>(null);
  const [hovered, setHovered] = useState<{ day: number; hour: number } | null>(null);

  useEffect(() => {
    if (compact || settingsHeatmap !== null) return;
    let cancelled = false;
    const tzOffsetMinutes = -new Date().getTimezoneOffset();

    ipc
      .call('store.getActivityHeatmap', { tzOffsetMinutes })
      .then((res) => {
        if (cancelled) return;
        const parsed = parseActivityHeatmap(res);
        if (parsed && parsed.total > 0) {
          setFetchedHeatmap(parsed);
        }
      })
      .catch(() => {
        // Fall back silently to DEFAULT_ACTIVITY_HEATMAP if backend is unavailable.
      });

    return () => {
      cancelled = true;
    };
  }, [compact, settingsHeatmap]);

  const heatmap = settingsHeatmap ?? fetchedHeatmap ?? DEFAULT_ACTIVITY_HEATMAP;
  const activeCell = hovered ?? selected;

  const activeSummary = useMemo(() => {
    if (!activeCell) return null;
    const count = heatmap.counts[activeCell.day]?.[activeCell.hour] ?? 0;
    return formatHeatmapTooltip(activeCell.day, activeCell.hour, count);
  }, [activeCell, heatmap.counts]);

  const handleCellClick = (day: number, hour: number) => {
    if (compact) return;
    setSelected((prev) =>
      prev && prev.day === day && prev.hour === hour ? null : { day, hour },
    );
  };

  return (
    <div
      className="sl-w-heatmap"
      onMouseLeave={() => setHovered(null)}
    >
      <div
        className="sl-w-heatmap-grid"
        role="grid"
        aria-label="Actividad por semana y hora"
      >
        {heatmap.counts.map((rowArr, dayIdx) =>
          rowArr.map((count, hourIdx) => {
            const level = countToIntensityLevel(count, heatmap.max);
            const isSelected =
              selected !== null && selected.day === dayIdx && selected.hour === hourIdx;
            const tooltip = formatHeatmapTooltip(dayIdx, hourIdx, count);

            return (
              <button
                key={`${dayIdx}-${hourIdx}`}
                type="button"
                className={`sl-w-heat-cell sl-w-heat-l${level}${isSelected ? ' is-selected' : ''}`}
                disabled={compact}
                title={compact ? undefined : tooltip}
                aria-label={tooltip}
                aria-pressed={isSelected}
                onClick={() => handleCellClick(dayIdx, hourIdx)}
                onMouseEnter={() => {
                  if (!compact) setHovered({ day: dayIdx, hour: hourIdx });
                }}
                onFocus={() => {
                  if (!compact) setHovered({ day: dayIdx, hour: hourIdx });
                }}
                onBlur={() => setHovered(null)}
              />
            );
          }),
        )}
      </div>

      <div className="sl-w-heatmap-footer">
        <span className="sl-w-heatmap-label">Menos</span>
        {activeSummary && !compact ? (
          <span className="sl-w-heatmap-status sl-tabular" aria-live="polite">
            {activeSummary}
          </span>
        ) : (
          <div className="sl-w-heatmap-legend" aria-hidden="true">
            {[0, 1, 2, 3, 4].map((lvl) => (
              <span
                key={lvl}
                className={`sl-w-heat-swatch sl-w-heat-l${lvl}`}
              />
            ))}
          </div>
        )}
        <span className="sl-w-heatmap-label">Más</span>
      </div>
    </div>
  );
}

/* ============================================================================
 * 6. Notas (notes-pad)
 * ========================================================================== */

export function NotesPadWidget({
  settings,
  onUpdateSettings,
  compact,
}: BuiltinWidgetProps) {
  const externalText = typeof settings.text === 'string' ? settings.text : '';
  const [text, setText] = useState(externalText);

  useEffect(() => {
    setText(externalText);
  }, [externalText]);

  const handleChange = (next: string) => {
    setText(next);
    onUpdateSettings({ text: next });
  };

  if (compact) {
    const previewText =
      text.trim().length > 0
        ? text
        : 'Ideas para hoy:\n• Revisar diseño de tarjetas\n• Preparar notas de reunión';
    return (
      <div className="sl-w-notes sl-w-notes--preview" aria-hidden="true">
        {previewText}
      </div>
    );
  }

  return (
    <div className="sl-w-notes">
      <textarea
        className="sl-w-notes-area"
        value={text}
        onChange={(e) => handleChange(e.target.value)}
        placeholder="Escribe una nota rápida…"
        aria-label="Notas"
        spellCheck={false}
      />
    </div>
  );
}

/* ============================================================================
 * 7. Reloj (clock-world)
 * ========================================================================== */

function formatClockParts(date: Date, timeZone?: string): {
  hm: string;
  sec: string;
  dateLabel: string;
  zoneLabel: string;
} {
  const safeTz = (() => {
    if (!timeZone) return undefined;
    try {
      new Intl.DateTimeFormat('es-ES', { timeZone }).format(date);
      return timeZone;
    } catch {
      return undefined;
    }
  })();

  const timeParts = new Intl.DateTimeFormat('es-ES', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
    timeZone: safeTz,
  }).formatToParts(date);

  const hour = timeParts.find((p) => p.type === 'hour')?.value ?? '00';
  const minute = timeParts.find((p) => p.type === 'minute')?.value ?? '00';
  const second = timeParts.find((p) => p.type === 'second')?.value ?? '00';

  const dateLabel = new Intl.DateTimeFormat('es-ES', {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    timeZone: safeTz,
  }).format(date);

  const zoneLabel =
    safeTz ??
    Intl.DateTimeFormat().resolvedOptions().timeZone.split('/').pop()?.replace(/_/g, ' ') ??
    'Hora local';

  return {
    hm: `${hour}:${minute}`,
    sec: second,
    dateLabel,
    zoneLabel,
  };
}

export function ClockWorldWidget({ settings, compact }: BuiltinWidgetProps) {
  const [now, setNow] = useState<Date>(() => new Date());

  useEffect(() => {
    if (compact) return;
    const timer = window.setInterval(() => {
      setNow(new Date());
    }, 1000);
    return () => window.clearInterval(timer);
  }, [compact]);

  const timeZone =
    typeof settings.timeZone === 'string' && settings.timeZone.trim().length > 0
      ? settings.timeZone.trim()
      : undefined;

  const { hm, sec, dateLabel, zoneLabel } = useMemo(
    () => formatClockParts(now, timeZone),
    [now, timeZone],
  );

  return (
    <div className="sl-w-clock">
      <div className="sl-w-clock-time sl-tabular" aria-live="off">
        <span className="sl-w-clock-hm">{hm}</span>
        <span className="sl-w-clock-sec">:{sec}</span>
      </div>
      <div className="sl-w-clock-date">{dateLabel}</div>
      <div className="sl-w-clock-meta">
        <span className="sl-w-clock-dot" aria-hidden="true" />
        <span className="sl-w-clock-zone">{zoneLabel}</span>
      </div>
    </div>
  );
}
