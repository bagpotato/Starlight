import {
  clampEditGridDotSize,
  clampEditGridOpacity,
  DEFAULT_EDIT_GRID,
  hexToRgbTuple,
  resolveEditGridColors,
  sanitizeEditGridColor,
  sanitizeEditGridStyle,
} from '../grid/editGridConfig';
import {
  DEFAULT_ACCENT,
  isHexColor,
  isSafeCssColor,
  isSafeGradient,
  isSafeWallpaperImage,
  MAX_USER_CSS_LENGTH,
  sanitizeFontFamily,
  sanitizeUserCss,
} from '../security/css';
import { hasOwn } from '../security/objects';
import { sanitizeSettingsPatch } from '../security/validate';
import type { AppSettings, DensityMode, EditGridStyle, Space, ThemeMode } from '../types/model';

const USER_CSS_STYLE_ID = 'sl-user-css';

export const DENSITY_GUTTERS: Record<DensityMode, number> = {
  compact: 12,
  comfortable: 16,
  spacious: 24,
};

export function resolveThemeMode(mode: ThemeMode): 'light' | 'dark' {
  if (mode === 'light' || mode === 'dark') return mode;
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'light';
}

let systemMq: MediaQueryList | null = null;
let lastSystemThemeArgs: { settings: AppSettings; activeSpace?: Space; options: ApplyThemeOptions } | null = null;

function handleSystemThemeChange(): void {
  if (lastSystemThemeArgs && lastSystemThemeArgs.settings.theme === 'system') {
    applyTheme(lastSystemThemeArgs.settings, lastSystemThemeArgs.activeSpace, lastSystemThemeArgs.options);
  }
}

export interface ApplyThemeOptions {
  /**
   * Inject `settings.userCss`. Must be false in overlay.html so user/imported
   * CSS can never restyle security UI (permission dialog, "No seguro"…).
   */
  allowUserCss?: boolean;
}

export function applyTheme(settings: AppSettings, activeSpace?: Space, options: ApplyThemeOptions = {}): void {
  if (typeof document === 'undefined') return;
  if (settings.theme === 'system' && typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    lastSystemThemeArgs = { settings, activeSpace, options };
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    if (systemMq !== mq) {
      systemMq?.removeEventListener?.('change', handleSystemThemeChange);
      systemMq = mq;
      systemMq.addEventListener?.('change', handleSystemThemeChange);
    }
  } else {
    systemMq?.removeEventListener?.('change', handleSystemThemeChange);
    systemMq = null;
    lastSystemThemeArgs = null;
  }
  const root = document.documentElement;
  const resolved = resolveThemeMode(settings.theme);
  root.setAttribute('data-theme', resolved);
  root.setAttribute('data-reduce-motion', settings.reduceMotion ? 'true' : 'false');

  const effectiveAccent = isHexColor(activeSpace?.accent)
    ? activeSpace.accent
    : isHexColor(settings.accent)
      ? settings.accent
      : resolved === 'dark'
        ? '#5B8CFF'
        : DEFAULT_ACCENT;
  root.style.setProperty('--sl-accent', effectiveAccent);

  const rgb = hexToRgbTuple(effectiveAccent);
  if (rgb) {
    const [r, g, b] = rgb;
    root.style.setProperty(
      '--sl-accent-soft',
      resolved === 'dark' ? `rgba(${r}, ${g}, ${b}, 0.18)` : `rgba(${r}, ${g}, ${b}, 0.11)`,
    );
    root.style.setProperty(
      '--sl-accent-soft-ink',
      resolved === 'dark'
        ? `rgb(${Math.min(255, r + 55)}, ${Math.min(255, g + 55)}, ${Math.min(255, b + 55)})`
        : effectiveAccent,
    );
  }

  const gridStyle = sanitizeEditGridStyle(settings.editGridStyle);
  const gridDotSize = clampEditGridDotSize(settings.editGridDotSize);
  const gridOpacity = clampEditGridOpacity(settings.editGridOpacity);
  const gridColor = sanitizeEditGridColor(settings.editGridColor);
  const gridWave =
    typeof settings.editGridWave === 'boolean' ? settings.editGridWave : DEFAULT_EDIT_GRID.editGridWave;

  const { color: resolvedGridColor, activeColor: resolvedGridActiveColor } = resolveEditGridColors(
    gridColor,
    gridStyle,
    effectiveAccent,
    resolved,
  );
  root.setAttribute('data-edit-grid-style', gridStyle);
  root.setAttribute('data-edit-grid-wave', gridWave ? 'true' : 'false');
  root.style.setProperty('--sl-grid-dot-size', `${gridDotSize}px`);
  root.style.setProperty('--sl-grid-opacity', String(gridOpacity));
  root.style.setProperty('--sl-grid-color', resolvedGridColor);
  root.style.setProperty('--sl-grid-color-active', resolvedGridActiveColor);

  const radius = Number.isFinite(settings.radius) ? Math.max(0, Math.min(28, Math.round(settings.radius))) : 18;
  root.style.setProperty('--sl-radius-card', `${radius}px`);
  const shadow = Number.isFinite(settings.shadow) ? Math.max(0, Math.min(1, settings.shadow)) : 0.5;
  root.style.setProperty('--sl-shadow-strength', String(shadow));
  root.style.setProperty('--sl-gutter', `${DENSITY_GUTTERS[settings.density] ?? 16}px`);

  const fontFamily = sanitizeFontFamily(settings.fontFamily);
  if (fontFamily !== 'Onest') {
    root.style.setProperty(
      '--sl-font-sans',
      `'${fontFamily}', 'Onest Variable', 'Onest', system-ui, sans-serif`,
    );
  } else {
    root.style.setProperty(
      '--sl-font-sans',
      `'Onest Variable', 'Onest', system-ui, -apple-system, 'Segoe UI', sans-serif`,
    );
  }

  // Inject sanitized user CSS into @layer user (base layer only, never overlay — S4).
  let styleEl = document.getElementById(USER_CSS_STYLE_ID) as HTMLStyleElement | null;
  const { css } = options.allowUserCss ? sanitizeUserCss(settings.userCss) : { css: '' };
  if (!css) {
    styleEl?.remove();
    return;
  }
  if (!styleEl) {
    styleEl = document.createElement('style');
    styleEl.id = USER_CSS_STYLE_ID;
    document.head.appendChild(styleEl);
  }
  styleEl.textContent = `@layer user {\n${css}\n}`;
}

export function getSpaceWallpaperStyle(space?: Space): React.CSSProperties {
  const wp = space?.wallpaper;
  if (!wp || wp.kind === 'mica') {
    return { backgroundColor: 'var(--sl-canvas)' };
  }
  if (wp.kind === 'acrylic') {
    return {
      backgroundColor: 'var(--sl-canvas)',
      backgroundImage:
        'radial-gradient(circle at 12% 18%, var(--sl-accent-soft), transparent 46%), radial-gradient(circle at 88% 82%, var(--sl-accent-soft), transparent 42%)',
    };
  }
  if (wp.kind === 'solid' && isSafeCssColor(wp.value)) {
    return { backgroundColor: wp.value.trim() };
  }
  if (wp.kind === 'gradient' && isSafeGradient(wp.value)) {
    return { backgroundImage: wp.value.trim() };
  }
  if (wp.kind === 'image' && isSafeWallpaperImage(wp.value)) {
    // The regex only admits [A-Za-z0-9+/=:;,._~-], so no quote can escape url("…").
    return {
      backgroundColor: 'var(--sl-canvas)',
      backgroundImage: `url("${wp.value}")`,
      backgroundSize: 'cover',
      backgroundPosition: 'center',
    };
  }
  return { backgroundColor: 'var(--sl-canvas)' };
}

export interface ExportedTheme {
  starlightThemeVersion: 1;
  name: string;
  theme: ThemeMode;
  accent: string;
  density: DensityMode;
  radius: number;
  shadow: number;
  fontFamily: string;
  editGridStyle?: EditGridStyle;
  editGridDotSize?: number;
  editGridOpacity?: number;
  editGridColor?: string;
  editGridWave?: boolean;
  userCss: string;
}

export function exportThemeJson(settings: AppSettings, name = 'Mi tema Starlight'): string {
  const payload: ExportedTheme = {
    starlightThemeVersion: 1,
    name,
    theme: settings.theme,
    accent: settings.accent,
    density: settings.density,
    radius: settings.radius,
    shadow: settings.shadow,
    fontFamily: settings.fontFamily,
    editGridStyle: settings.editGridStyle,
    editGridDotSize: settings.editGridDotSize,
    editGridOpacity: settings.editGridOpacity,
    editGridColor: settings.editGridColor,
    editGridWave: settings.editGridWave,
    userCss: settings.userCss,
  };
  return JSON.stringify(payload, null, 2);
}

export interface ImportedTheme {
  /** Validated appearance fields (never includes `userCss`). */
  patch: Partial<AppSettings>;
  /** CSS carried by the theme; only applied after explicit user confirmation. */
  userCss: string | null;
}

export const MAX_THEME_FILE_BYTES = 256 * 1024;

/**
 * Parses a theme JSON. Only appearance keys are accepted (theme, accent,
 * density, radius, shadow, fontFamily, editGrid*; legacy names are mapped) and
 * `userCss` is returned separately so it is never applied silently.
 */
export function parseImportedTheme(raw: string): ImportedTheme | null {
  if (typeof raw !== 'string' || raw.length > MAX_THEME_FILE_BYTES) return null;
  try {
    const data: unknown = JSON.parse(raw);
    if (!data || typeof data !== 'object' || Array.isArray(data)) return null;
    const full = sanitizeSettingsPatch(data, { allowUserCss: false });
    const patch: Partial<AppSettings> = {};
    for (const key of [
      'theme',
      'accent',
      'density',
      'radius',
      'shadow',
      'fontFamily',
      'editGridStyle',
      'editGridDotSize',
      'editGridOpacity',
      'editGridColor',
      'editGridWave',
    ] as const) {
      if (full[key] !== undefined) {
        (patch as Record<string, unknown>)[key] = full[key];
      }
    }
    const css = hasOwn(data, 'userCss') ? (data as { userCss?: unknown }).userCss : undefined;
    const userCss =
      typeof css === 'string' && css.trim() !== '' && css.length <= MAX_USER_CSS_LENGTH
        ? css
        : null;
    return { patch, userCss };
  } catch {
    return null;
  }
}
