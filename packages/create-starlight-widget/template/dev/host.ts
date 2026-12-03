// Dev-only mocked host: same handshake / RPC as Starlight, backed by localStorage and fetch.
import { createMockHost, DEFAULT_THEME } from '@starlight/widget-sdk/dev';
import type { WidgetManifest } from '@starlight/widget-sdk/manifest';
import manifestJson from '../manifest.json';

const manifest = manifestJson as unknown as WidgetManifest;
const CELL = 160;
const frame = document.querySelector<HTMLIFrameElement>('#widget')!;
const slot = document.querySelector<HTMLDivElement>('#slot')!;
const logEl = document.querySelector<HTMLPreElement>('#log')!;
const log = (...a: unknown[]) => {
  const line = a.map((x) => (typeof x === 'string' ? x : JSON.stringify(x))).join(' ');
  logEl.textContent = `${line}\n${logEl.textContent ?? ''}`;
};
const LIGHT = { ...DEFAULT_THEME, bg: '#f6f7fb', surface: '#ffffff', text: '#111318', 'text-muted': '#5b6475' };

function sizeFor(v: string) {
  const [w = 2, h = 2] = v.split('x').map(Number);
  slot.style.width = `${w * CELL}px`;
  slot.style.height = `${h * CELL}px`;
  return { w, h, widthPx: w * CELL, heightPx: h * CELL };
}

const sizeSel = document.querySelector<HTMLSelectElement>('#size')!;
const dark = document.querySelector<HTMLInputElement>('#dark')!;
const host = createMockHost({
  frame,
  manifest,
  storage: localStorage,
  size: sizeFor(sizeSel.value),
  log,
  onToast: (m, k) => log(`toast(${k}):`, m),
  onOpenUrl: (u) => {
    log('openUrl:', u);
    window.open(u, '_blank', 'noopener');
  },
  onPermissionRequest: (p) => confirm(`${manifest.name} wants permission: ${p}`),
});
sizeSel.onchange = () => host.resize(sizeFor(sizeSel.value));
dark.onchange = () => host.setTheme(dark.checked ? DEFAULT_THEME : LIGHT);
// The sandboxed frame is cross-origin to us: reload it by resetting src (the load event re-handshakes).
document.querySelector<HTMLButtonElement>('#reload')!.onclick = () => {
  frame.src = '/widget.html';
};
frame.src = '/widget.html';
