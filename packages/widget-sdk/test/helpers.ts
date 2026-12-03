import type { WindowLike } from '../src/client.js';
import type { FrameLike } from '../src/dev/mock-host.js';

type L = (ev: MessageEvent) => void;

/** A fake widget window whose parent is `parent`, plus a frame the mock host can post into. */
export function fakeWidgetWindow() {
  const parent: Record<string, unknown> = { name: 'parent' };
  const listeners = new Set<L>();
  const win: WindowLike & { dispatch(data: unknown, source: unknown, ports: unknown[]): void; count(): number } = {
    parent,
    addEventListener: (_t, l) => void listeners.add(l),
    removeEventListener: (_t, l) => void listeners.delete(l),
    dispatch(data, source, ports) {
      const ev = { data, source, ports } as unknown as MessageEvent;
      for (const l of [...listeners]) l(ev);
    },
    count: () => listeners.size,
  };
  const loadListeners = new Set<() => void>();
  const frame: FrameLike & { load(): void } = {
    contentWindow: {
      postMessage(message: unknown, _origin: string, transfer: unknown[]) {
        win.dispatch(message, parent, transfer);
      },
    },
    addEventListener: (_t, fn) => void loadListeners.add(fn),
    removeEventListener: (_t, fn) => void loadListeners.delete(fn),
    load() {
      for (const fn of loadListeners) fn();
    },
  };
  return { win, frame, parent };
}
