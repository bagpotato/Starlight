import type {
  CallMessage,
  FrameMessage,
  HitRegionsMessage,
  IncomingMessage,
  IpcEventMap,
  IpcEventName,
  IpcMethodMap,
  IpcMethodName,
  Layer,
  OutgoingMessage,
  ReadyMessage,
  Rect,
  ResultMessage,
  TileGeometry,
} from '../types/contracts';
import { isValidIncomingMessage } from '../security/eventGuards';
import { MockBackend, type IpcTransport } from './mockBackend';

export function isWebView2(): boolean {
  return Boolean(typeof window !== 'undefined' && window.chrome?.webview);
}

class WebView2Transport implements IpcTransport {
  postMessage(message: OutgoingMessage): void {
    window.chrome?.webview?.postMessage(message);
  }

  subscribe(listener: (message: IncomingMessage) => void): () => void {
    const handler = (event: MessageEvent<IncomingMessage>) => {
      const data: unknown = event.data;
      if (isValidIncomingMessage(data)) {
        listener(data);
      }
    };
    window.chrome?.webview?.addEventListener('message', handler);
    return () => {
      window.chrome?.webview?.removeEventListener('message', handler);
    };
  }
}

export class IpcError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(`[${code}] ${message}`);
    this.name = 'IpcError';
    this.code = code;
  }
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

type AnyEventListener = (payload: never) => void;

export class IpcClient {
  private readonly transport: IpcTransport;
  private readonly ownsTransport: boolean;
  private readonly unsubscribeTransport: () => void;
  private readonly pending = new Map<number, PendingCall>();
  private readonly eventListeners = new Map<IpcEventName, Set<AnyEventListener>>();

  private nextCallId = 1;
  private frameSeq = 0;
  private pendingFrameTiles: TileGeometry[] | null = null;
  /** Last grid frame, kept so extra tiles (AI side panel) can be re-sent with it. */
  private lastGridTiles: TileGeometry[] = [];
  /** Tiles placed outside the grid (AI side panel). Merged into every frame. */
  private extraTiles: TileGeometry[] = [];
  private rafId: number | null = null;
  private fallbackTimerId: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;

  constructor(transport?: IpcTransport) {
    if (transport) {
      this.transport = transport;
      this.ownsTransport = false;
    } else if (isWebView2()) {
      this.transport = new WebView2Transport();
      this.ownsTransport = true;
    } else {
      this.transport = new MockBackend();
      this.ownsTransport = true;
    }

    this.unsubscribeTransport = this.transport.subscribe((msg) => {
      this.handleIncoming(msg);
    });
  }

  call<M extends IpcMethodName>(
    method: M,
    params: IpcMethodMap[M]['params'],
    timeoutMs = 8000,
  ): Promise<IpcMethodMap[M]['result']> {
    if (this.disposed) {
      return Promise.reject(new Error(`IPC client is disposed (method: ${method})`));
    }

    const id = this.nextCallId++;
    const message: CallMessage = {
      kind: 'call',
      id,
      method,
      params,
    };

    return new Promise<IpcMethodMap[M]['result']>((resolve, reject) => {
      const timer = setTimeout(() => {
        if (!this.pending.has(id)) return;
        this.pending.delete(id);
        reject(new Error(`IPC call "${method}" (id=${id}) timed out after ${timeoutMs}ms`));
      }, timeoutMs);

      this.pending.set(id, {
        resolve: resolve as (value: unknown) => void,
        reject,
        timer,
      });

      this.transport.postMessage(message);
    });
  }

  sendFrame(tiles: TileGeometry[]): void {
    if (this.disposed) return;
    this.lastGridTiles = tiles;
    this.scheduleFrame();
  }

  /**
   * Tiles that live outside the grid (the AI side panel). A frame is the whole set of
   * visible tiles, so these are appended to every grid frame instead of replacing it.
   */
  setExtraTiles(tiles: TileGeometry[]): void {
    if (this.disposed) return;
    this.extraTiles = tiles;
    this.scheduleFrame();
  }

  private scheduleFrame(): void {
    const extraIds = new Set(this.extraTiles.map((t) => t.id));
    this.pendingFrameTiles = [...this.lastGridTiles.filter((t) => !extraIds.has(t.id)), ...this.extraTiles];

    if (this.rafId !== null || this.fallbackTimerId !== null) {
      return;
    }

    const flush = () => {
      this.rafId = null;
      this.fallbackTimerId = null;
      if (this.disposed) return;
      const latest = this.pendingFrameTiles;
      this.pendingFrameTiles = null;
      if (latest === null) return;

      this.frameSeq += 1;
      const msg: FrameMessage = {
        kind: 'frame',
        seq: this.frameSeq,
        tiles: latest,
      };
      this.transport.postMessage(msg);
    };

    if (typeof requestAnimationFrame === 'function') {
      this.rafId = requestAnimationFrame(flush);
    } else {
      this.fallbackTimerId = setTimeout(flush, 16);
    }
  }

  sendHitRegions(rects: Rect[]): void {
    if (this.disposed) return;
    const msg: HitRegionsMessage = {
      kind: 'hitRegions',
      layer: 'overlay',
      rects,
    };
    this.transport.postMessage(msg);
  }

  sendReady(layer: Layer): void {
    if (this.disposed) return;
    const msg: ReadyMessage = {
      kind: 'ready',
      layer,
    };
    this.transport.postMessage(msg);
  }

  onEvent<E extends IpcEventName>(
    name: E,
    listener: (payload: IpcEventMap[E]) => void,
  ): () => void {
    let set = this.eventListeners.get(name);
    if (!set) {
      set = new Set<AnyEventListener>();
      this.eventListeners.set(name, set);
    }
    const typedListener = listener as AnyEventListener;
    set.add(typedListener);

    return () => {
      const current = this.eventListeners.get(name);
      if (!current) return;
      current.delete(typedListener);
      if (current.size === 0) {
        this.eventListeners.delete(name);
      }
    };
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;

    if (this.rafId !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    if (this.fallbackTimerId !== null) {
      clearTimeout(this.fallbackTimerId);
      this.fallbackTimerId = null;
    }
    this.pendingFrameTiles = null;

    for (const pending of this.pending.values()) {
      clearTimeout(pending.timer);
    }
    this.pending.clear();
    this.eventListeners.clear();
    this.unsubscribeTransport();

    if (this.ownsTransport) {
      this.transport.dispose?.();
    }
  }

  private handleIncoming(message: IncomingMessage): void {
    if (this.disposed) return;
    // Every inbound message (WebView2 or mock) is shape-checked against the
    // generated contract; malformed events are dropped (audit: event guards).
    if (!isValidIncomingMessage(message)) return;
    if (message.kind === 'result') {
      this.handleResult(message);
    } else if (message.kind === 'event') {
      const name = message.name as IpcEventName;
      const listeners = this.eventListeners.get(name);
      if (!listeners) return;
      for (const listener of [...listeners]) {
        try {
          listener(message.payload as never);
        } catch (err) {
          console.error(`[ipc] listener for ${name} failed`, err);
        }
      }
    }
  }

  private handleResult(message: ResultMessage): void {
    const entry = this.pending.get(message.id);
    if (!entry) return;
    clearTimeout(entry.timer);
    this.pending.delete(message.id);

    if (message.ok) {
      entry.resolve(message.value);
    } else {
      entry.reject(new IpcError(message.error.code, message.error.message));
    }
  }
}
