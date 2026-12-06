import { isHexColor } from '../security/css';

export type EditGridStyle = 'dots' | 'cross' | 'squares' | 'lines';

export interface EditGridConfig {
  editGridStyle: EditGridStyle;
  editGridDotSize: number;
  editGridOpacity: number;
  editGridColor: string;
  editGridWave: boolean;
}

export const EDIT_GRID_STYLES: readonly EditGridStyle[] = [
  'dots',
  'cross',
  'squares',
  'lines',
] as const;

export const EDIT_GRID_DOT_SIZE_MIN = 3;
export const EDIT_GRID_DOT_SIZE_MAX = 18;
export const EDIT_GRID_OPACITY_MIN = 0.15;
export const EDIT_GRID_OPACITY_MAX = 1;

export const DEFAULT_EDIT_GRID: EditGridConfig = {
  editGridStyle: 'dots',
  editGridDotSize: 6,
  editGridOpacity: 0.78,
  editGridColor: 'auto',
  editGridWave: true,
};

export const EDIT_GRID_STYLE_LABELS: Record<EditGridStyle, string> = {
  dots: 'Puntos',
  cross: 'Cruces',
  squares: 'Cuadrados',
  lines: 'Líneas',
};

export const EDIT_GRID_STYLE_OPTIONS: ReadonlyArray<{ value: EditGridStyle; label: string }> = [
  { value: 'dots', label: 'Puntos' },
  { value: 'cross', label: 'Cruces' },
  { value: 'squares', label: 'Cuadrados' },
  { value: 'lines', label: 'Líneas' },
];

export interface EditGridPreset {
  id: string;
  label: string;
  config: EditGridConfig;
}

export const EDIT_GRID_PRESETS: readonly EditGridPreset[] = [
  {
    id: 'dots-default',
    label: 'Puntos suaves',
    config: { ...DEFAULT_EDIT_GRID },
  },
  {
    id: 'cross-technical',
    label: 'Cruces técnicas',
    config: {
      editGridStyle: 'cross',
      editGridDotSize: 8,
      editGridOpacity: 0.72,
      editGridColor: 'accent',
      editGridWave: true,
    },
  },
  {
    id: 'squares-classic',
    label: 'Cuadrados clásicos',
    config: {
      editGridStyle: 'squares',
      editGridDotSize: 6,
      editGridOpacity: 0.88,
      editGridColor: 'auto',
      editGridWave: true,
    },
  },
  {
    id: 'lines-subtle',
    label: 'Líneas sutiles',
    config: {
      editGridStyle: 'lines',
      editGridDotSize: 4,
      editGridOpacity: 0.55,
      editGridColor: 'auto',
      editGridWave: false,
    },
  },
];

export interface EditGridColorSwatch {
  hex: string;
  label: string;
}

export const EDIT_GRID_COLOR_SWATCHES: readonly EditGridColorSwatch[] = [
  { hex: '#64748B', label: 'Pizarra' },
  { hex: '#2F66F5', label: 'Azul Starlight' },
  { hex: '#4F46E5', label: 'Índigo' },
  { hex: '#0E9F6E', label: 'Esmeralda' },
  { hex: '#D97706', label: 'Ámbar' },
  { hex: '#E11D48', label: 'Carmín' },
  { hex: '#7C3AED', label: 'Violeta' },
  { hex: '#FFFFFF', label: 'Blanco' },
];

const EDIT_GRID_STYLE_SET: ReadonlySet<string> = new Set(EDIT_GRID_STYLES);

export function isEditGridStyle(value: unknown): value is EditGridStyle {
  return typeof value === 'string' && EDIT_GRID_STYLE_SET.has(value);
}

export function sanitizeEditGridStyle(
  value: unknown,
  fallback: EditGridStyle = DEFAULT_EDIT_GRID.editGridStyle,
): EditGridStyle {
  return isEditGridStyle(value) ? value : fallback;
}

export function clampEditGridDotSize(
  value: unknown,
  fallback: number = DEFAULT_EDIT_GRID.editGridDotSize,
): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.round(Math.min(EDIT_GRID_DOT_SIZE_MAX, Math.max(EDIT_GRID_DOT_SIZE_MIN, value)));
}

export function clampEditGridOpacity(
  value: unknown,
  fallback: number = DEFAULT_EDIT_GRID.editGridOpacity,
): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  const clamped = Math.min(EDIT_GRID_OPACITY_MAX, Math.max(EDIT_GRID_OPACITY_MIN, value));
  return Math.round(clamped * 100) / 100;
}

export function sanitizeEditGridColor(
  value: unknown,
  fallback: string = DEFAULT_EDIT_GRID.editGridColor,
): string {
  if (typeof value !== 'string') return fallback;
  const trimmed = value.trim();
  if (trimmed === 'auto' || trimmed === 'accent') return trimmed;
  return isHexColor(trimmed) ? trimmed : fallback;
}

export function hexToRgbTuple(hex: string): [number, number, number] | null {
  const cleaned = hex.replace('#', '').trim();
  if (!/^[0-9a-f]+$/i.test(cleaned)) return null;
  if (cleaned.length === 3 || cleaned.length === 4) {
    const r = parseInt(cleaned[0]! + cleaned[0]!, 16);
    const g = parseInt(cleaned[1]! + cleaned[1]!, 16);
    const b = parseInt(cleaned[2]! + cleaned[2]!, 16);
    return [r, g, b];
  }
  if (cleaned.length === 6 || cleaned.length === 8) {
    const r = parseInt(cleaned.slice(0, 2), 16);
    const g = parseInt(cleaned.slice(2, 4), 16);
    const b = parseInt(cleaned.slice(4, 6), 16);
    return [r, g, b];
  }
  return null;
}

export function resolveEditGridColors(
  color: string,
  style: EditGridStyle,
  effectiveAccent: string,
  resolvedTheme: 'light' | 'dark',
): { color: string; activeColor: string } {
  const safeColor = sanitizeEditGridColor(color);
  if (safeColor === 'accent') {
    const rgb = hexToRgbTuple(effectiveAccent);
    if (rgb) {
      const [r, g, b] = rgb;
      if (style === 'squares') {
        return {
          color: `rgba(${r}, ${g}, ${b}, ${resolvedTheme === 'dark' ? 0.26 : 0.18})`,
          activeColor: `rgba(${r}, ${g}, ${b}, ${resolvedTheme === 'dark' ? 0.48 : 0.34})`,
        };
      }
      return {
        color: `rgba(${r}, ${g}, ${b}, ${resolvedTheme === 'dark' ? 0.62 : 0.52})`,
        activeColor: effectiveAccent,
      };
    }
    return { color: effectiveAccent, activeColor: effectiveAccent };
  }
  if (safeColor !== 'auto' && isHexColor(safeColor)) {
    return {
      color: safeColor,
      activeColor: safeColor,
    };
  }
  if (style === 'squares') {
    return {
      color: 'var(--sl-cell)',
      activeColor: 'var(--sl-cell-active)',
    };
  }
  return resolvedTheme === 'dark'
    ? {
        color: 'rgba(160, 184, 235, 0.38)',
        activeColor: 'rgba(160, 184, 235, 0.72)',
      }
    : {
        color: 'rgba(62, 84, 128, 0.36)',
        activeColor: 'rgba(47, 102, 245, 0.60)',
      };
}
