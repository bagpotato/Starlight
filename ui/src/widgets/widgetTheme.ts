/**
 * Theme changes for packaged widgets (audit MEDIO 13): the tokens sent with
 * `widget.open` are a snapshot, so a running widget must be told when the
 * theme (light/dark, accent of the active space, font, radius…) changes.
 * `applyTheme` writes everything on `<html>` (attributes + inline custom
 * properties), so a MutationObserver there catches every change.
 */
export function subscribeThemeTokens(
  read: () => Record<string, string>,
  onChange: (tokens: Record<string, string>) => void,
  root: Element | null = typeof document !== 'undefined' ? document.documentElement : null,
): () => void {
  if (!root || typeof MutationObserver !== 'function') return () => {};
  let last = JSON.stringify(read());
  const check = () => {
    const tokens = read();
    const json = JSON.stringify(tokens);
    if (json === last) return;
    last = json;
    onChange(tokens);
  };
  const mo = new MutationObserver(check);
  mo.observe(root, { attributes: true, attributeFilter: ['style', 'data-theme', 'class'] });
  return () => mo.disconnect();
}
