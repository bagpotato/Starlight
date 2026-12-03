// Pure calendar math and Spanish formatting helpers for the Calendario widget.

export const WEEKDAYS = ['Lun', 'Mar', 'Mié', 'Jue', 'Vie', 'Sáb', 'Dom'] as const;

export const MONTHS = [
  'Enero',
  'Febrero',
  'Marzo',
  'Abril',
  'Mayo',
  'Junio',
  'Julio',
  'Agosto',
  'Septiembre',
  'Octubre',
  'Noviembre',
  'Diciembre',
] as const;

const MONTHS_SHORT = [
  'ene',
  'feb',
  'mar',
  'abr',
  'may',
  'jun',
  'jul',
  'ago',
  'sep',
  'oct',
  'nov',
  'dic',
] as const;

export interface CalendarCell {
  year: number;
  month: number; // 0-11
  day: number;
  iso: string; // YYYY-MM-DD
  inCurrentMonth: boolean;
  isWeekend: boolean;
  weekdayIndex: number; // 0 = Lun .. 6 = Dom
}

function pad2(n: number): string {
  return String(n).padStart(2, '0');
}

export function toIsoDate(year: number, month: number, day: number): string {
  const normalized = new Date(year, month, day);
  return `${normalized.getFullYear()}-${pad2(normalized.getMonth() + 1)}-${pad2(normalized.getDate())}`;
}

export function formatMonthTitle(year: number, month: number): string {
  const m = ((month % 12) + 12) % 12;
  const name = MONTHS[m] ?? 'Enero';
  return `${name} ${year}`;
}

export function formatShortSpanishDate(iso: string): string {
  const parts = iso.split('-').map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isInteger(n))) return iso;
  const [y, m, d] = parts as [number, number, number];
  const monthLabel = MONTHS_SHORT[m - 1] ?? '';
  return `${d} ${monthLabel} ${y}`.trim();
}

export function shiftMonth(year: number, month: number, delta: number): { year: number; month: number } {
  const d = new Date(year, month + delta, 1);
  return { year: d.getFullYear(), month: d.getMonth() };
}

/**
 * Builds a Monday-first monthly calendar grid (5x7 or 6x7 cells) for `month` (0-11).
 */
export function buildMonthGrid(year: number, month: number): CalendarCell[] {
  const first = new Date(year, month, 1);
  const targetYear = first.getFullYear();
  const targetMonth = first.getMonth();
  const daysInMonth = new Date(targetYear, targetMonth + 1, 0).getDate();
  const mondayFirstOffset = (first.getDay() + 6) % 7;
  const rowCount = Math.max(5, Math.ceil((mondayFirstOffset + daysInMonth) / 7));
  const totalCells = rowCount * 7;

  const cells: CalendarCell[] = [];
  for (let i = 0; i < totalCells; i++) {
    const dayOffset = i - mondayFirstOffset + 1;
    const cellDate = new Date(targetYear, targetMonth, dayOffset);
    const cy = cellDate.getFullYear();
    const cm = cellDate.getMonth();
    const cd = cellDate.getDate();
    const weekdayIndex = i % 7;
    cells.push({
      year: cy,
      month: cm,
      day: cd,
      iso: `${cy}-${pad2(cm + 1)}-${pad2(cd)}`,
      inCurrentMonth: cy === targetYear && cm === targetMonth,
      isWeekend: weekdayIndex >= 5,
      weekdayIndex,
    });
  }
  return cells;
}

export function readHighlightWeekends(settings: Record<string, unknown>): boolean {
  return settings.highlightWeekends !== false;
}

export function normalizeNotesMap(raw: unknown): Record<string, string> {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const out: Record<string, string> = {};
  for (const [k, v] of Object.entries(raw)) {
    if (/^\d{4}-\d{2}-\d{2}$/.test(k) && typeof v === 'string') {
      const trimmed = v.trim().slice(0, 240);
      if (trimmed) out[k] = trimmed;
    }
  }
  return out;
}
