export * from './protocol.js';
export { SlError, SlResponse, Starlight, connectWith } from './client.js';
export type { ConnectOptions, FetchInit, PortLike, WindowLike } from './client.js';
export { validateManifest, isSafePackagePath, matchHostPattern } from './manifest.js';
export type { WidgetManifest, ManifestResult } from './manifest.js';
export { validateCard } from './declarative.js';
export type { Card, CardElement, CardAction, CardResult } from './declarative.js';

import { connectWith, type Starlight } from './client.js';

let shared: Promise<Starlight> | null = null;

function inWidgetFrame(): boolean {
  const w = (globalThis as { window?: Window }).window;
  return !!w && w.parent !== w;
}

/**
 * Connects to the host (memoized). The handshake listener is installed as soon as this module
 * is imported inside a widget frame, so the host's init message cannot be missed.
 */
export function connect(): Promise<Starlight> {
  if (!shared) {
    const p = connectWith();
    shared = p;
    // A failed handshake can be retried by calling connect() again.
    p.catch(() => {
      if (shared === p) shared = null;
    });
  }
  return shared;
}

if (inWidgetFrame()) {
  void connect().catch(() => undefined);
}
