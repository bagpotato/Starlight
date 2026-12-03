import { afterEach, describe, expect, it } from 'vitest';
import {
  isSafeCssColor,
  isSafeGradient,
  isSafeWallpaperImage,
  sanitizeFontFamily,
  sanitizeUserCss,
} from '../security/css';
import { DEFAULT_SETTINGS, createSeedState } from '../store/seedData';
import { applyTheme, getSpaceWallpaperStyle, parseImportedTheme } from '../theme/applyTheme';
import type { Space } from '../types/model';

describe('sanitizeUserCss (S4)', () => {
  it('keeps ordinary rules', () => {
    const r = sanitizeUserCss(':root { --sl-canvas: #eef4ff; }\n.sl-card { border-radius: 4px; }');
    expect(r.rejected).toBe(false);
    expect(r.css).toContain('--sl-canvas: #eef4ff');
  });

  it('strips @import / @font-face / @layer', () => {
    const r = sanitizeUserCss('@import "https://evil/x.css";\n@layer evil { a{} }\n.a { color: red; }');
    expect(r.css).not.toMatch(/@import|@layer/);
    expect(r.css).toContain('.a { color: red; }');
    expect(r.warnings.length).toBeGreaterThan(0);
  });

  it.each([
    ['url()', '[title^="a"] { background: url(https://evil.example/?a) }'],
    ['URL() uppercase', 'a { background: URL(//evil) }'],
    ['image-set()', 'a { background-image: image-set("x.png" 1x) }'],
    ['-webkit-image-set()', 'a { background-image: -webkit-image-set("x.png" 1x) }'],
    ['escaped url', 'a { background: u\\72l(//evil) }'],
    ['unbalanced closing brace escapes @layer', '} .sl-permission-card { display:none }'],
    ['unclosed block', '.a { color: red;'],
    ['unclosed comment', '.a{} /* '],
    ['</style> breakout', '</style><script>alert(1)</script>'],
    ['oversize', `.a{color:red}${' '.repeat(70 * 1024)}`],
    ['NUL byte (A9)', '.a { color: red\u0000 }'],
    ['CR string breakout (A9)', 'a{content:"\r}} .sl-web-insecure-chip{display:none} .x{content:"}'],
    ['FF string breakout (A9)', 'a{content:"\f}} .sl-private-pill{display:none} .x{content:"}'],
  ])('rejects %s', (_label, css) => {
    const r = sanitizeUserCss(css);
    expect(r.rejected).toBe(true);
    expect(r.css).toBe('');
  });

  it('ignores braces inside strings', () => {
    expect(sanitizeUserCss('.a::after { content: "}"; }').rejected).toBe(false);
  });

  it('strips @charset and @property while preserving at-rule strings (B12)', () => {
    const r = sanitizeUserCss(
      '@charset "UTF-8";\n@property --x { syntax: "*"; inherits: false; }\n.a::before { content: "@import"; color: blue; }',
    );
    expect(r.rejected).toBe(false);
    expect(r.css).not.toMatch(/@charset|@property/);
    expect(r.css).toContain('content: "@import"');
    expect(r.css).toContain('color: blue');
  });
});

describe('CSS value validators', () => {
  it('colors', () => {
    expect(isSafeCssColor('#abc')).toBe(true);
    expect(isSafeCssColor('rgb(1, 2, 3)')).toBe(true);
    expect(isSafeCssColor('red; background: url(x)')).toBe(false);
    expect(isSafeCssColor('url(https://evil)')).toBe(false);
    expect(isSafeCssColor('var(--x)')).toBe(false);
  });
  it('gradients', () => {
    expect(isSafeGradient('linear-gradient(135deg, #e7f0ff 0%, #f4ebff 100%)')).toBe(true);
    expect(isSafeGradient('linear-gradient(red, blue), url(https://evil)')).toBe(false);
    expect(isSafeGradient('linear-gradient(url(x), red)')).toBe(false);
    expect(isSafeGradient('image-set("x" 1x)')).toBe(false);
  });
  it('wallpaper images', () => {
    expect(isSafeWallpaperImage('data:image/png;base64,iVBORw0KGgo=')).toBe(true);
    expect(isSafeWallpaperImage('https://example.com/a.jpg')).toBe(false);
    expect(isSafeWallpaperImage('data:image/png;base64,AAA") ; background: url("https://evil')).toBe(false);
    expect(isSafeWallpaperImage('data:image/svg+xml,<svg/>')).toBe(false);
  });
  it('font families', () => {
    expect(sanitizeFontFamily('Segoe UI')).toBe('Segoe UI');
    expect(sanitizeFontFamily("x', url(evil), '")).toBe('Onest');
  });
});

describe('applyTheme / wallpaper / theme import', () => {
  afterEach(() => {
    document.getElementById('sl-user-css')?.remove();
  });

  it('never injects userCss when allowUserCss is false (overlay)', () => {
    applyTheme({ ...DEFAULT_SETTINGS, userCss: '.x { color: red }' }, undefined, { allowUserCss: false });
    expect(document.getElementById('sl-user-css')).toBeNull();
    applyTheme({ ...DEFAULT_SETTINGS, userCss: '.x { color: red }' }, undefined, { allowUserCss: true });
    expect(document.getElementById('sl-user-css')?.textContent).toContain('@layer user');
  });

  it('does not inject rejected userCss even in base', () => {
    applyTheme({ ...DEFAULT_SETTINGS, userCss: '} body{display:none}' }, undefined, { allowUserCss: true });
    expect(document.getElementById('sl-user-css')).toBeNull();
  });

  it('ignores unsafe accents and wallpapers', () => {
    const space = createSeedState().spaces[0]!;
    applyTheme(DEFAULT_SETTINGS, { ...space, accent: 'red;background:url(x)' });
    expect(document.documentElement.style.getPropertyValue('--sl-accent')).toBe(DEFAULT_SETTINGS.accent);
    const evil: Space = { ...space, wallpaper: { kind: 'image', value: 'https://evil.example/x.png' } };
    expect(getSpaceWallpaperStyle(evil).backgroundImage).toBeUndefined();
    const evilGradient: Space = { ...space, wallpaper: { kind: 'gradient', value: 'linear-gradient(red,blue), url(//evil)' } };
    expect(getSpaceWallpaperStyle(evilGradient).backgroundImage).toBeUndefined();
  });

  it('theme import never applies userCss directly', () => {
    const parsed = parseImportedTheme(
      JSON.stringify({ theme: 'dark', accent: '#112233', cardRadius: 40, userCss: 'a{color:red}', adblockEnabled: false }),
    );
    expect(parsed?.patch).toEqual({ theme: 'dark', accent: '#112233', radius: 28 });
    expect(parsed?.patch).not.toHaveProperty('userCss');
    expect(parsed?.patch).not.toHaveProperty('adblockEnabled');
    expect(parsed?.userCss).toBe('a{color:red}');
  });
});
