import { act, fireEvent, render, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import { createWidgetBinding, WIDGET_INIT_MESSAGE, WidgetHost } from '../widgets/WidgetHost';

const READY = { type: 'ready', protocol: 1, widgetId: 'dev.x', instanceId: 'card-1', size: {}, theme: {}, settings: {}, permissions: [] };

/** Next message received on a port. */
function next(port: MessagePort): Promise<unknown> {
  return new Promise((resolve) => {
    port.onmessage = (ev) => resolve(ev.data);
  });
}

function fakeFrame() {
  const posted: Array<{ msg: unknown; target: string; ports: MessagePort[] }> = [];
  const win = {
    postMessage: (msg: unknown, target: string, transfer: MessagePort[]) => posted.push({ msg, target, ports: transfer }),
  } as unknown as Window;
  return { win, posted };
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe('widget MessageChannel handshake', () => {
  it('sends starlight:init with one port, relays tagged with the card id and posts replies back', async () => {
    const call = vi.spyOn(ipc, 'call').mockImplementation(async (method: string, params: unknown) => {
      if (method === 'widget.open') return READY;
      if (method === 'widget.message') {
        const m = (params as { message: { id: number } }).message;
        return { type: 'result', id: m.id, value: 42 };
      }
      return null;
    });
    const status = vi.fn();
    const b = createWidgetBinding({
      cardId: 'card-1',
      widgetId: 'dev.x',
      getSize: () => ({ w: 2, h: 2, widthPx: 200, heightPx: 100 }),
      getSettings: () => ({ units: 'C' }),
      getTheme: () => ({ accent: '#2f66f5' }),
      onStatus: status,
    });
    const { win, posted } = fakeFrame();
    b.attach(win);
    expect(posted).toHaveLength(1);
    expect(posted[0]!.msg).toEqual(WIDGET_INIT_MESSAGE);
    expect(posted[0]!.target).toBe('*');
    expect(posted[0]!.ports).toHaveLength(1);
    const widgetPort = posted[0]!.ports[0]!;

    // Calls before hello are ignored (no instance yet).
    widgetPort.postMessage({ type: 'call', id: 0, method: 'storage.keys' });
    const ready = next(widgetPort);
    widgetPort.postMessage({ type: 'hello', sdkVersion: '0.1.0', protocol: 1 });
    expect(await ready).toEqual(READY);
    expect(call).toHaveBeenCalledWith('widget.open', {
      cardId: 'card-1',
      widgetId: 'dev.x',
      size: { w: 2, h: 2, widthPx: 200, heightPx: 100 },
      theme: { accent: '#2f66f5' },
      settings: { units: 'C' },
    });
    expect(status).toHaveBeenCalledWith('ready');
    expect(call.mock.calls.filter(([m]) => m === 'widget.message')).toHaveLength(0);

    // The instance id comes from the binding, never from the widget's message.
    const reply = next(widgetPort);
    widgetPort.postMessage({ type: 'call', id: 7, method: 'storage.get', params: { key: 'k' }, instanceId: 'card-2' });
    expect(await reply).toEqual({ type: 'result', id: 7, value: 42 });
    const relayed = call.mock.calls.find(([m]) => m === 'widget.message')!;
    expect((relayed[1] as { cardId: string }).cardId).toBe('card-1');

    // Host events (widget.message event) go to the same port.
    const ev = next(widgetPort);
    b.deliver({ type: 'event', name: 'storage', data: { watchId: 1, key: 'k', value: 1 } });
    expect(await ev).toEqual({ type: 'event', name: 'storage', data: { watchId: 1, key: 'k', value: 1 } });

    // A reload closes the instance and hands out a new port; the old one is dead.
    b.attach(win);
    expect(call).toHaveBeenCalledWith('widget.close', { cardId: 'card-1' });
    expect(posted).toHaveLength(2);
    expect(posted[1]!.ports[0]).not.toBe(widgetPort);
    b.dispose();
    widgetPort.close();
    posted[1]!.ports[0]!.close();
  });

  it('non-object and oversized messages are dropped', async () => {
    const call = vi.spyOn(ipc, 'call').mockResolvedValue(READY);
    const b = createWidgetBinding({
      cardId: 'c',
      widgetId: 'dev.x',
      getSize: () => ({ w: 1, h: 1, widthPx: 1, heightPx: 1 }),
      getSettings: () => ({}),
      getTheme: () => ({}),
      onStatus: () => {},
    });
    const { win, posted } = fakeFrame();
    b.attach(win);
    const port = posted[0]!.ports[0]!;
    port.postMessage('hello');
    port.postMessage({ type: 'hello', pad: 'x'.repeat(1024 * 1024 + 1) });
    await new Promise((r) => setTimeout(r, 20));
    expect(call).not.toHaveBeenCalled();
    b.dispose();
    port.close();
  });

  it('renders packaged widgets in a scripts-only sandbox; previews never start them', () => {
    const card = { id: 'card-9', kind: 'widget' as const, widgetId: 'dev.starlight.tiempo', instanceSettings: {} };
    const { container, unmount } = render(<WidgetHost card={card} onUpdateSettings={() => {}} />);
    const frame = container.querySelector('iframe')!;
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('src')).toBe('starlight-widget://dev.starlight.tiempo/');
    unmount();
    const preview = render(<WidgetHost card={card} onUpdateSettings={() => {}} preview compact />);
    expect(preview.container.querySelector('iframe')).toBeNull();
    // Built-ins keep rendering as React components.
    const builtin = render(
      <WidgetHost card={{ id: 'b', kind: 'widget', widgetId: 'clock-world', instanceSettings: {} }} onUpdateSettings={() => {}} />,
    );
    expect(builtin.container.querySelector('iframe')).toBeNull();
  });

  it('widget permission prompts reuse the queue and answer with widget.permissionResponse', () => {
    const call = vi.spyOn(ipc, 'call').mockResolvedValue(null);
    useStarlightStore.setState((s) => {
      s.cards['wcard'] = { id: 'wcard', kind: 'widget', widgetId: 'dev.x', instanceSettings: {} };
      s.permissionQueue = [];
      s.permissionRequest = null;
    });
    const store = useStarlightStore.getState();
    store.enqueuePermissionRequest({
      id: 'wcard',
      requestId: 2 ** 40 + 1,
      kind: 'geolocation',
      origin: 'Tiempo',
      source: 'widget',
      widgetName: 'Tiempo',
    });
    expect(useStarlightStore.getState().permissionRequest?.source).toBe('widget');
    useStarlightStore.getState().respondPermission(2 ** 40 + 1, true, true);
    expect(call).toHaveBeenCalledWith('widget.permissionResponse', { cardId: 'wcard', requestId: 2 ** 40 + 1, granted: true });
    expect(call.mock.calls.some(([m]) => m === 'tile.permissionResponse')).toBe(false);
    expect(useStarlightStore.getState().permissionQueue).toHaveLength(0);
  });

  it('ignores duplicate hello while opening, closes leaked instance if disposed in flight, and pushes theme updates (M13)', async () => {
    let resolveOpen!: (v: unknown) => void;
    const call = vi.spyOn(ipc, 'call').mockImplementation((method: string) => {
      if (method === 'widget.open') {
        return new Promise((r) => {
          resolveOpen = r;
        });
      }
      return Promise.resolve(null);
    });
    const b = createWidgetBinding({
      cardId: 'card-race',
      widgetId: 'dev.x',
      getSize: () => ({ w: 2, h: 2, widthPx: 100, heightPx: 100 }),
      getSettings: () => ({}),
      getTheme: () => ({ accent: '#2f66f5' }),
      onStatus: () => {},
    });
    const { win, posted } = fakeFrame();
    b.attach(win);
    const port = posted[0]!.ports[0]!;
    port.postMessage({ type: 'hello', protocol: 1 });
    port.postMessage({ type: 'hello', protocol: 1 });
    await new Promise((r) => setTimeout(r, 15));
    expect(call.mock.calls.filter(([m]) => m === 'widget.open')).toHaveLength(1);

    // Unmount/dispose before widget.open resolves -> widget.close must fire when it settles.
    b.dispose();
    await act(async () => {
      resolveOpen(READY);
      await Promise.resolve();
    });
    expect(call).toHaveBeenCalledWith('widget.close', { cardId: 'card-race' });
    port.close();

    // PackagedWidgetFrame: no widget.update before opened; theme mutation triggers widget.update({ theme }) once open.
    call.mockClear();
    let frameResolve!: (v: unknown) => void;
    call.mockImplementation((method: string) => {
      if (method === 'widget.open') {
        return new Promise((r) => {
          frameResolve = r;
        });
      }
      return Promise.resolve(null);
    });
    const card = { id: 'card-theme', kind: 'widget' as const, widgetId: 'dev.x', instanceSettings: { a: 1 } };
    const { container, rerender, unmount } = render(<WidgetHost card={card} onUpdateSettings={() => {}} />);
    const iframe = container.querySelector('iframe')!;
    const frameMessages: Array<{ ports: MessagePort[] }> = [];
    Object.defineProperty(iframe, 'contentWindow', {
      value: {
        postMessage: (_m: unknown, _t: string, ports: MessagePort[]) => frameMessages.push({ ports }),
      },
      configurable: true,
    });
    fireEvent.load(iframe);
    const framePort = frameMessages[0]!.ports[0]!;

    // Update settings while still opening -> widget.update must NOT be sent prematurely.
    rerender(<WidgetHost card={{ ...card, instanceSettings: { a: 2 } }} onUpdateSettings={() => {}} />);
    expect(call.mock.calls.some(([m]) => m === 'widget.update')).toBe(false);

    // Finish open and mutate theme token on <html> -> widget.update({ theme }) fires.
    framePort.postMessage({ type: 'hello', protocol: 1 });
    await waitFor(() => expect(call).toHaveBeenCalledWith('widget.open', expect.any(Object)));
    await act(async () => {
      frameResolve(READY);
      await Promise.resolve();
    });
    document.documentElement.style.setProperty('--sl-accent', '#112233');
    await waitFor(() => {
      expect(call).toHaveBeenCalledWith('widget.update', {
        cardId: 'card-theme',
        theme: expect.objectContaining({ accent: '#112233' }),
      });
    });
    framePort.close();
    unmount();
    document.documentElement.style.removeProperty('--sl-accent');
  });
});
