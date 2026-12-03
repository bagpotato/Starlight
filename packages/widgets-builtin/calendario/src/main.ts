import { connect, SlError, type Starlight, type WidgetSize } from '@starlight/widget-sdk';
import css from './style.css?inline';
import {
  buildMonthGrid,
  formatMonthTitle,
  formatShortSpanishDate,
  normalizeNotesMap,
  readHighlightWeekends,
  shiftMonth,
  toIsoDate,
  WEEKDAYS,
} from './calendar.js';

const STYLE_ID = 'starlight-style-calendario';
const NOTES_STORAGE_KEY = 'notes';

function ensureStyles(): void {
  if (typeof document === 'undefined') return;
  if (document.getElementById(STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent = css;
  document.head.append(style);
}

function resolveTier(size: WidgetSize): 's' | 'm' | 'l' {
  if (size.w <= 2 || size.h <= 2) return 's';
  if (size.w >= 4 || size.h >= 4) return 'l';
  return 'm';
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

export async function mount(root: HTMLElement, sl: Starlight): Promise<() => void> {
  ensureStyles();
  const stopTheme = sl.theme.apply();

  const now = new Date();
  let todayIso = toIsoDate(now.getFullYear(), now.getMonth(), now.getDate());
  let viewYear = now.getFullYear();
  let viewMonth = now.getMonth();
  let selectedIso = todayIso;
  let highlightWeekends = readHighlightWeekends(sl.settings.current());
  let notes = normalizeNotesMap(await sl.storage.get(NOTES_STORAGE_KEY).catch(() => null));
  let disposed = false;

  const refreshToday = () => {
    const d = new Date();
    todayIso = toIsoDate(d.getFullYear(), d.getMonth(), d.getDate());
  };

  const saveNotes = async (next: Record<string, string>) => {
    notes = next;
    await sl.storage.set(NOTES_STORAGE_KEY, notes).catch(() => undefined);
  };

  const render = () => {
    if (disposed) return;
    const tier = resolveTier(sl.size.current());
    root.className = `sl-cal size-${tier}`;
    root.dataset.size = tier;

    const header = el('div', 'sl-cal-header');
    const title = el('h2', 'sl-cal-title', formatMonthTitle(viewYear, viewMonth));
    const nav = el('div', 'sl-cal-nav');

    const prevBtn = el('button', 'sl-cal-btn', '‹');
    prevBtn.type = 'button';
    prevBtn.setAttribute('aria-label', 'Mes anterior');
    prevBtn.addEventListener('click', () => {
      const next = shiftMonth(viewYear, viewMonth, -1);
      viewYear = next.year;
      viewMonth = next.month;
      render();
    });

    const todayBtn = el('button', 'sl-cal-btn', 'Hoy');
    todayBtn.type = 'button';
    todayBtn.setAttribute('aria-label', 'Ir a hoy');
    todayBtn.addEventListener('click', () => {
      refreshToday();
      const d = new Date();
      viewYear = d.getFullYear();
      viewMonth = d.getMonth();
      selectedIso = todayIso;
      render();
    });

    const nextBtn = el('button', 'sl-cal-btn', '›');
    nextBtn.type = 'button';
    nextBtn.setAttribute('aria-label', 'Mes siguiente');
    nextBtn.addEventListener('click', () => {
      const next = shiftMonth(viewYear, viewMonth, 1);
      viewYear = next.year;
      viewMonth = next.month;
      render();
    });

    nav.append(prevBtn, todayBtn, nextBtn);
    header.append(title, nav);

    const weekdaysRow = el('div', 'sl-cal-weekdays');
    weekdaysRow.setAttribute('aria-hidden', 'true');
    for (const dayName of WEEKDAYS) {
      weekdaysRow.append(el('span', 'sl-cal-weekday', dayName));
    }

    const grid = el('div', 'sl-cal-grid');
    grid.setAttribute('role', 'grid');
    grid.setAttribute('aria-label', formatMonthTitle(viewYear, viewMonth));

    const cells = buildMonthGrid(viewYear, viewMonth);
    for (const cell of cells) {
      const btn = el('button', 'sl-cal-day', String(cell.day));
      btn.type = 'button';
      btn.dataset.iso = cell.iso;
      if (!cell.inCurrentMonth) btn.classList.add('is-outside');
      if (highlightWeekends && cell.isWeekend) btn.classList.add('is-weekend');
      if (cell.iso === todayIso) {
        btn.classList.add('is-today');
        btn.setAttribute('aria-current', 'date');
      }
      if (cell.iso === selectedIso) {
        btn.classList.add('is-selected');
        btn.setAttribute('aria-pressed', 'true');
      } else {
        btn.setAttribute('aria-pressed', 'false');
      }
      const hasNote = typeof notes[cell.iso] === 'string' && notes[cell.iso] !== '';
      if (hasNote) {
        btn.classList.add('has-note');
        const dot = el('span', 'sl-cal-dot');
        dot.setAttribute('aria-hidden', 'true');
        btn.append(dot);
      }
      btn.setAttribute(
        'aria-label',
        `${formatShortSpanishDate(cell.iso)}${hasNote ? ', con nota' : ''}`,
      );
      btn.addEventListener('click', () => {
        selectedIso = cell.iso;
        if (!cell.inCurrentMonth) {
          viewYear = cell.year;
          viewMonth = cell.month;
        }
        render();
      });
      grid.append(btn);
    }

    const footer = el('div', 'sl-cal-footer');
    if (tier === 's') {
      const todayIndicator = el('div', 'sl-cal-today-pill');
      const todayNote = notes[todayIso];
      todayIndicator.append(
        el('span', '', `Hoy: ${formatShortSpanishDate(todayIso)}`),
        el('span', '', todayNote ? 'Con nota' : ''),
      );
      footer.append(todayIndicator);
    } else {
      const currentNote = notes[selectedIso] ?? '';
      const labelRow = el('div', 'sl-cal-selected-label');
      labelRow.append(
        el('span', '', formatShortSpanishDate(selectedIso)),
        el('span', '', currentNote ? 'Nota guardada' : 'Sin nota'),
      );

      const form = el('form', 'sl-cal-note-form');
      const input = el('input', 'sl-cal-input');
      input.type = 'text';
      input.maxLength = 240;
      input.value = currentNote;
      input.placeholder = 'Nota rápida para este día...';
      input.setAttribute('aria-label', `Nota para ${formatShortSpanishDate(selectedIso)}`);

      const saveBtn = el('button', 'sl-cal-btn sl-cal-btn-primary', 'Guardar');
      saveBtn.type = 'submit';

      form.append(input, saveBtn);

      if (currentNote) {
        const delBtn = el('button', 'sl-cal-btn', 'Borrar');
        delBtn.type = 'button';
        delBtn.setAttribute('aria-label', 'Borrar nota del día');
        delBtn.addEventListener('click', async () => {
          const next = { ...notes };
          delete next[selectedIso];
          await saveNotes(next);
          await sl.ui.toast('Nota eliminada', 'info').catch(() => undefined);
          render();
        });
        form.append(delBtn);
      }

      form.addEventListener('submit', async (ev) => {
        ev.preventDefault();
        const text = input.value.trim().slice(0, 240);
        const next = { ...notes };
        if (text) {
          next[selectedIso] = text;
        } else {
          delete next[selectedIso];
        }
        await saveNotes(next);
        await sl.ui.toast(text ? 'Nota guardada' : 'Nota eliminada', 'success').catch(() => undefined);
        render();
      });

      footer.append(labelRow, form);
    }

    root.replaceChildren(header, weekdaysRow, grid, footer);
  };

  const stopSettings = sl.settings.onChange((next) => {
    highlightWeekends = readHighlightWeekends(next);
    render();
  });
  const stopResize = sl.size.onResize(() => render());
  const stopVisibility = sl.onVisibilityChange((visible) => {
    if (visible) {
      refreshToday();
      render();
    }
  });
  const unwatch = await sl.storage
    .watch([NOTES_STORAGE_KEY], (change) => {
      if (change.key === NOTES_STORAGE_KEY) {
        notes = normalizeNotesMap(change.value);
        render();
      }
    })
    .catch(() => undefined);

  render();

  return () => {
    disposed = true;
    stopTheme();
    stopSettings();
    stopResize();
    stopVisibility();
    if (unwatch) void unwatch().catch(() => undefined);
  };
}

const isTest = Boolean((globalThis as { __STARLIGHT_TEST__?: boolean }).__STARLIGHT_TEST__);
if (!isTest) {
  const root =
    document.querySelector<HTMLDivElement>('#root') ??
    document.body.appendChild(document.createElement('div'));
  root.id = 'root';
  connect()
    .then((sl) => mount(root, sl))
    .catch((e: unknown) => {
      root.textContent = e instanceof SlError ? `Starlight: ${e.code}` : String(e);
    });
}
