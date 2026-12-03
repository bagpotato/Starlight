/**
 * CSS value validation for user/imported theme data (audit S4 + "Inyección
 * CSS secundaria"). Everything that ends up in a style attribute or a
 * <style> element is validated here first.
 */

export const MAX_USER_CSS_LENGTH = 64 * 1024;
export const DEFAULT_ACCENT = '#2F66F5';

const HEX_COLOR_RE = /^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const FUNC_COLOR_RE = /^(?:rgb|rgba|hsl|hsla)\(\s*[0-9.%+-]+(?:\s*[,\s/]\s*[0-9.%+-]+){2,3}\s*\)$/i;

export function isHexColor(value: unknown): value is string {
  return typeof value === 'string' && HEX_COLOR_RE.test(value.trim());
}

/** Hex or numeric rgb()/hsl() colors only — no keywords, url(), var(), etc. */
export function isSafeCssColor(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  const v = value.trim();
  return v.length <= 64 && (HEX_COLOR_RE.test(v) || FUNC_COLOR_RE.test(v));
}

export function safeColor(value: unknown, fallback = DEFAULT_ACCENT): string {
  return isSafeCssColor(value) ? value.trim() : fallback;
}

export function safeAccent(value: unknown, fallback = DEFAULT_ACCENT): string {
  return isHexColor(value) ? value.trim() : fallback;
}

const GRADIENT_RE = /^(?:repeating-)?(?:linear|radial|conic)-gradient\([#a-z0-9%.,\s()/-]*\)$/i;

function parensBalanced(value: string): boolean {
  let depth = 0;
  for (const ch of value) {
    if (ch === '(') depth += 1;
    else if (ch === ')') {
      depth -= 1;
      if (depth < 0) return false;
    }
  }
  return depth === 0;
}

/** `linear-gradient(135deg, #e7f0ff 0%, #f4ebff 100%)` and friends; no url()/image-set/var(). */
export function isSafeGradient(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  const v = value.trim();
  if (v.length === 0 || v.length > 512) return false;
  if (!GRADIENT_RE.test(v) || !parensBalanced(v)) return false;
  return !/url|image|var|expression|attr|env/i.test(v);
}

const WALLPAPER_IMAGE_RE = /^data:image\/(?:png|jpeg|gif|webp|avif);base64,[A-Za-z0-9+/]+={0,2}$/;
const STARLIGHT_IMAGE_RE = /^starlight:\/\/[a-z0-9.-]+\/[A-Za-z0-9._~/-]+$/i;
export const MAX_WALLPAPER_IMAGE_LENGTH = 6 * 1024 * 1024;

/** Wallpaper images: inline raster data URLs or host-served `starlight://` only. */
export function isSafeWallpaperImage(value: unknown): value is string {
  if (typeof value !== 'string') return false;
  if (value.length > MAX_WALLPAPER_IMAGE_LENGTH) return false;
  return WALLPAPER_IMAGE_RE.test(value) || STARLIGHT_IMAGE_RE.test(value);
}

const FONT_FAMILY_RE = /^[A-Za-z0-9][A-Za-z0-9 -]{0,63}$/;

export function sanitizeFontFamily(value: unknown, fallback = 'Onest'): string {
  if (typeof value !== 'string') return fallback;
  const v = value.trim();
  return FONT_FAMILY_RE.test(v) ? v : fallback;
}

export interface UserCssResult {
  css: string;
  /** Human-readable reasons when something was removed or the CSS was rejected. */
  warnings: string[];
  rejected: boolean;
}

const BLOCKED_AT_RULE_NAMES = /^@(?:import|namespace|font-face|charset|layer|property)\b/i;
const BLOCKED_AT_RULE_RESIDUAL = /@(?:import|namespace|font-face|charset|layer|property)\b/i;

/** Index just past the string literal that opens at `i` (or `css.length` if unterminated). */
function skipString(css: string, i: number): number {
  const quote = css[i];
  let j = i + 1;
  while (j < css.length && css[j] !== quote && css[j] !== '\n') j++;
  return Math.min(css.length, j + 1);
}

/** Position of the next blocked at-rule outside string literals, or null. */
function findBlockedAtRule(css: string): { start: number; end: number } | null {
  for (let i = 0; i < css.length; i++) {
    const ch = css[i];
    if (ch === '"' || ch === "'") {
      i = skipString(css, i) - 1;
      continue;
    }
    if (ch !== '@') continue;
    const m = BLOCKED_AT_RULE_NAMES.exec(css.slice(i));
    if (m) return { start: i, end: i + m[0].length };
  }
  return null;
}

/**
 * Removes blocked at-rules: statements up to `;`, blocks with balanced (nested)
 * braces. String literals are skipped both when looking for the at-rule and
 * when scanning its prelude/body, so `content: "@import;"` or a `"}"` inside a
 * blocked block never truncates unrelated CSS (audit BAJO 12).
 */
function stripBlockedAtRules(input: string): string {
  let css = input;
  for (let guard = 0; guard < 1000; guard++) {
    const m = findBlockedAtRule(css);
    if (!m) break;
    const { start } = m;
    let i = m.end;
    while (i < css.length && css[i] !== ';' && css[i] !== '{') {
      if (css[i] === '"' || css[i] === "'") i = skipString(css, i);
      else i++;
    }
    if (i >= css.length) {
      css = css.slice(0, start);
      break;
    }
    if (css[i] === ';') {
      css = css.slice(0, start) + css.slice(i + 1);
      continue;
    }
    let depth = 0;
    let j = i;
    for (; j < css.length; j++) {
      const ch = css[j];
      if (ch === '"' || ch === "'") {
        j = skipString(css, j) - 1;
        continue;
      }
      if (ch === '{') depth++;
      else if (ch === '}') {
        depth--;
        if (depth === 0) break;
      }
    }
    css = css.slice(0, start) + css.slice(Math.min(css.length, j + 1));
  }
  return css;
}

/** The CSS with every string literal blanked out (for residual checks). */
function withoutStrings(css: string): string {
  let out = '';
  for (let i = 0; i < css.length; i++) {
    const ch = css[i];
    if (ch === '"' || ch === "'") {
      const end = skipString(css, i);
      out += ' '.repeat(end - i);
      i = end - 1;
    } else {
      out += ch;
    }
  }
  return out;
}

const BLOCKED_FUNCTIONS = /\b(?:url|image-set|-webkit-image-set|image|cross-fade|element|expression|paint|src)\s*\(/i;

/**
 * Sanitizes user CSS before injecting it into `@layer user { … }`:
 * removes comments, `@import`/`@font-face`/`@namespace`/`@layer`/`@charset`/
 * `@property`, rejects any resource-loading function (url(), image-set(), …),
 * CSS escapes (used to obfuscate those), NUL, `<`, and unbalanced/out-of-order
 * braces (which would escape the layer). Rejected CSS yields an empty string.
 */
export function sanitizeUserCss(raw: unknown): UserCssResult {
  const warnings: string[] = [];
  if (typeof raw !== 'string' || raw.trim() === '') {
    return { css: '', warnings, rejected: false };
  }
  if (raw.length > MAX_USER_CSS_LENGTH) {
    return { css: '', warnings: ['El CSS supera el tamaño máximo (64 KB)'], rejected: true };
  }
  if (raw.includes('\u0000')) {
    return { css: '', warnings: ['Carácter nulo no permitido'], rejected: true };
  }

  // CSS Syntax §3.3 preprocessing turns CR, CRLF and FF into LF *before*
  // tokenizing, so a raw `\r`/`\f` ends a string (bad-string) in the browser.
  // Normalize first so the balance check sees exactly what the browser sees (A9).
  let css = raw.replace(/\r\n?|\f/g, '\n').replace(/\/\*[\s\S]*?\*\//g, '');
  if (css.includes('/*')) {
    return { css: '', warnings: ['Comentario sin cerrar'], rejected: true };
  }
  if (css.includes('\\')) {
    return { css: '', warnings: ['No se permiten secuencias de escape CSS (\\)'], rejected: true };
  }
  if (css.includes('<')) {
    return { css: '', warnings: ['Carácter «<» no permitido'], rejected: true };
  }

  const withoutAtRules = stripBlockedAtRules(css);
  if (withoutAtRules !== css) {
    warnings.push('Se eliminaron reglas @import/@font-face/@namespace/@layer/@charset/@property');
    css = withoutAtRules;
  }
  if (BLOCKED_AT_RULE_RESIDUAL.test(withoutStrings(css))) {
    return { css: '', warnings: [...warnings, 'Regla @ no permitida'], rejected: true };
  }

  if (BLOCKED_FUNCTIONS.test(css)) {
    return {
      css: '',
      warnings: [...warnings, 'No se permite cargar recursos (url(), image-set(), …)'],
      rejected: true,
    };
  }

  let depth = 0;
  let inString: '"' | "'" | null = null;
  for (const ch of css) {
    if (inString) {
      if (ch === inString) inString = null;
      else if (ch === '\n') {
        return { css: '', warnings: [...warnings, 'Cadena sin cerrar'], rejected: true };
      }
      continue;
    }
    if (ch === '"' || ch === "'") inString = ch;
    else if (ch === '{') depth += 1;
    else if (ch === '}') {
      depth -= 1;
      if (depth < 0) {
        return { css: '', warnings: [...warnings, 'Llaves desequilibradas'], rejected: true };
      }
    }
  }
  if (inString || depth !== 0) {
    return { css: '', warnings: [...warnings, 'Llaves o cadenas desequilibradas'], rejected: true };
  }

  return { css: css.trim(), warnings, rejected: false };
}
