import { useEffect, useMemo, useState, type FormEvent } from 'react';

export interface BuiltinWidgetProps {
  settings: Record<string, unknown>;
  onUpdateSettings: (patch: Record<string, unknown>) => void;
  compact?: boolean;
}

/* ============================================================================
 * 1. Tareas (tasks-checklist)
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
 * 2. Notas (notes-pad)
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
 * 3. Reloj (clock-world)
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
