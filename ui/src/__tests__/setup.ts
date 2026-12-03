import '@testing-library/jest-dom/vitest';

if (typeof globalThis.ResizeObserver === 'undefined') {
  class ResizeObserverPolyfill implements ResizeObserver {
    private readonly callback: ResizeObserverCallback;

    constructor(callback: ResizeObserverCallback) {
      this.callback = callback;
    }

    observe(target: Element): void {
      const rect = target.getBoundingClientRect();
      const entry = {
        target,
        contentRect: rect,
        borderBoxSize: [{ blockSize: rect.height, inlineSize: rect.width }],
        contentBoxSize: [{ blockSize: rect.height, inlineSize: rect.width }],
        devicePixelContentBoxSize: [{ blockSize: rect.height, inlineSize: rect.width }],
      } as unknown as ResizeObserverEntry;
      this.callback([entry], this);
    }

    unobserve(): void {
      // no-op
    }

    disconnect(): void {
      // no-op
    }
  }

  globalThis.ResizeObserver = ResizeObserverPolyfill;
}

if (typeof window !== 'undefined' && typeof window.matchMedia !== 'function') {
  window.matchMedia = (query: string): MediaQueryList => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: () => {},
    removeListener: () => {},
    addEventListener: () => {},
    removeEventListener: () => {},
    dispatchEvent: () => false,
  });
}

if (typeof globalThis.BroadcastChannel === 'undefined') {
  const channelRegistry = new Map<string, Set<BroadcastChannelPolyfill>>();

  class BroadcastChannelPolyfill implements BroadcastChannel {
    readonly name: string;
    onmessage: ((this: BroadcastChannel, ev: MessageEvent) => unknown) | null = null;
    onmessageerror: ((this: BroadcastChannel, ev: MessageEvent) => unknown) | null = null;
    private readonly messageListeners = new Set<(ev: MessageEvent) => void>();
    private closed = false;

    constructor(name: string) {
      this.name = name;
      let peers = channelRegistry.get(name);
      if (!peers) {
        peers = new Set();
        channelRegistry.set(name, peers);
      }
      peers.add(this);
    }

    postMessage(message: unknown): void {
      if (this.closed) return;
      const peers = channelRegistry.get(this.name);
      if (!peers) return;
      for (const peer of peers) {
        if (peer === this || peer.closed) continue;
        const event = new MessageEvent('message', { data: message });
        peer.onmessage?.call(peer, event);
        for (const listener of peer.messageListeners) {
          listener(event);
        }
      }
    }

    close(): void {
      this.closed = true;
      channelRegistry.get(this.name)?.delete(this);
    }

    addEventListener(type: string, listener: EventListenerOrEventListenerObject | null): void {
      if (type !== 'message' || !listener) return;
      if (typeof listener === 'function') {
        this.messageListeners.add(listener as (ev: MessageEvent) => void);
      } else {
        this.messageListeners.add((ev) => listener.handleEvent(ev));
      }
    }

    removeEventListener(type: string, listener: EventListenerOrEventListenerObject | null): void {
      if (type !== 'message' || typeof listener !== 'function') return;
      this.messageListeners.delete(listener as (ev: MessageEvent) => void);
    }

    dispatchEvent(event: Event): boolean {
      if (event.type === 'message') {
        const msgEvent = event as MessageEvent;
        this.onmessage?.call(this, msgEvent);
        for (const listener of this.messageListeners) {
          listener(msgEvent);
        }
      }
      return true;
    }
  }

  globalThis.BroadcastChannel = BroadcastChannelPolyfill as unknown as typeof BroadcastChannel;
}
