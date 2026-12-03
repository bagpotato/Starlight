import sdkSchema from '../../../packages/widget-sdk/schema/declarative.schema.json';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { getMockBackend, ipc } from '../ipc';
import { clearDeclarativeCardCache, DeclarativeCardView, DeclarativeWidget } from '../widgets/DeclarativeWidget';
import { CARD_LIMITS, validateCard, type DeclarativeCard } from '../widgets/declarative';

const PNG = 'data:image/png;base64,iVBORw0KGgo=';

const FULL = {
  version: 1,
  title: 'Panel',
  body: [
    { type: 'text', text: 'Hola', size: 'lg', weight: 'bold', tone: 'accent', align: 'center', maxLines: 2 },
    { type: 'number', value: 1234.5, label: 'Ingresos', format: 'currency', currency: 'EUR', delta: -3 },
    { type: 'sparkline', values: [1, 3, 2, 5], label: 'Semana', tone: 'good' },
    { type: 'ring', value: 68, max: 100, label: 'Conversión' },
    { type: 'bars', values: [{ label: 'L', value: 3 }, { label: 'M', value: 5 }] },
    { type: 'list', items: [{ title: 'MDN', subtitle: 'Docs', url: 'https://developer.mozilla.org/' }, { title: 'Sin enlace' }] },
    { type: 'checklist', id: 'todo', items: [{ id: 'a', label: 'Uno', checked: false }, { id: 'b', label: 'Dos', checked: true }] },
    { type: 'image', src: PNG, alt: 'Logo', fit: 'cover' },
    { type: 'row', gap: 'sm', items: [{ type: 'column', items: [{ type: 'text', text: 'Anidado' }] }] },
  ],
  actions: [
    { type: 'openUrl', title: 'Abrir', url: 'https://example.com/' },
    { type: 'openSettings', title: 'Ajustes' },
  ],
};

describe('declarative card schema (SDK validateCard rules)', () => {
  it('accepts every element type of the SDK schema', () => {
    const r = validateCard(FULL);
    expect(r).toEqual({ ok: true, card: FULL });
    // The element types the UI renders are exactly the ones the published JSON Schema lists.
    const schema = sdkSchema as unknown as {
      $defs: { element: { oneOf: Array<{ properties: { type: { const?: string; enum?: string[] } } }> } };
    };
    const types = schema.$defs.element.oneOf.flatMap((e) => e.properties.type.const ?? e.properties.type.enum ?? []);
    expect(types.sort()).toEqual(['bars', 'checklist', 'column', 'image', 'list', 'number', 'ring', 'row', 'sparkline', 'text']);
    for (const t of types) {
      const used = JSON.stringify(FULL).includes(`"type":"${t}"`);
      expect(used, t).toBe(true);
    }
  });

  it.each([
    ['unknown property', { ...FULL, extra: 1 }],
    ['wrong version', { ...FULL, version: 2 }],
    ['unknown element', { version: 1, body: [{ type: 'script', src: 'x.js' }] }],
    ['javascript: link', { version: 1, body: [{ type: 'list', items: [{ title: 'x', url: 'javascript:alert(1)' }] }] }],
    ['remote image', { version: 1, body: [{ type: 'image', src: 'https://evil.example/x.png', alt: 'x' }] }],
    ['svg data image', { version: 1, body: [{ type: 'image', src: 'data:image/svg+xml;base64,PHN2Zz4=', alt: 'x' }] }],
    ['path traversal', { version: 1, body: [{ type: 'image', src: '../secret.png', alt: 'x' }] }],
    ['NaN number', { version: 1, body: [{ type: 'number', value: Number.NaN }] }],
    ['currency without code', { version: 1, body: [{ type: 'number', value: 1, format: 'currency' }] }],
    ['duplicate checklist ids', { version: 1, body: [{ type: 'checklist', id: 'c', items: [{ id: 'a', label: 'x', checked: true }, { id: 'a', label: 'y', checked: false }] }] }],
    ['prototype checklist id (B15)', { version: 1, body: [{ type: 'checklist', id: '__proto__', items: [{ id: 'a', label: 'x', checked: true }] }] }],
    ['prototype checklist item id (B15)', { version: 1, body: [{ type: 'checklist', id: 'c', items: [{ id: '__proto__', label: 'x', checked: true }] }] }],
    ['constructor checklist item id (B15)', { version: 1, body: [{ type: 'checklist', id: 'c', items: [{ id: 'constructor', label: 'x', checked: true }] }] }],
    ['bad action', { version: 1, body: [], actions: [{ type: 'runScript', title: 'x' }] }],
    ['too many actions', { version: 1, body: [], actions: Array.from({ length: 5 }, () => ({ type: 'openSettings', title: 'x' })) }],
    [
      'nesting too deep',
      { version: 1, body: [{ type: 'row', items: [{ type: 'row', items: [{ type: 'row', items: [{ type: 'row', items: [{ type: 'text', text: 'x' }] }] }] }] }] },
    ],
    ['too many elements', { version: 1, body: [{ type: 'row', items: Array.from({ length: 100 }, () => ({ type: 'column', items: Array.from({ length: 3 }, () => ({ type: 'text', text: 'x' })) })) }] }],
    ['not an object', 'card'],
  ])('rejects %s', (_name, card) => {
    const r = validateCard(card);
    expect(r.ok).toBe(false);
  });

  it('caps data images at the SDK limit', () => {
    const big = `data:image/png;base64,${'A'.repeat(CARD_LIMITS.maxImageDataBytes)}`;
    expect(validateCard({ version: 1, body: [{ type: 'image', src: big, alt: 'x' }] }).ok).toBe(false);
  });
});

describe('declarative renderer', () => {
  it('renders the card, persists checklist state and routes actions', () => {
    const onUpdate = vi.fn();
    const onOpenUrl = vi.fn();
    const onOpenSettings = vi.fn();
    render(
      <DeclarativeCardView
        card={FULL as DeclarativeCard}
        settings={{}}
        onUpdateSettings={onUpdate}
        onOpenUrl={onOpenUrl}
        onOpenSettings={onOpenSettings}
      />,
    );
    expect(screen.getByText('Hola')).toBeInTheDocument();
    expect(screen.getByText('Ingresos')).toBeInTheDocument();
    expect(screen.getByRole('img', { name: /Conversión: 68 %/ })).toBeInTheDocument();
    expect(screen.getByAltText('Logo')).toHaveAttribute('src', PNG);
    fireEvent.click(screen.getByLabelText('Uno'));
    expect(onUpdate).toHaveBeenCalledWith({ 'checklist:todo': { a: true } });
    fireEvent.click(screen.getByText('MDN'));
    expect(onOpenUrl).toHaveBeenCalledWith('https://developer.mozilla.org/');
    fireEvent.click(screen.getByRole('button', { name: /Abrir/ }));
    expect(onOpenUrl).toHaveBeenLastCalledWith('https://example.com/');
    fireEvent.click(screen.getByRole('button', { name: /Ajustes/ }));
    expect(onOpenSettings).toHaveBeenCalled();
  });

  it('saved checklist state wins over the card defaults; previews are read-only', () => {
    render(<DeclarativeCardView card={FULL as DeclarativeCard} settings={{ 'checklist:todo': { b: false } }} />);
    expect(screen.getByLabelText('Dos')).not.toBeChecked();
    expect(screen.getByLabelText('Uno')).toBeDisabled();
    expect(screen.getByRole('button', { name: /Abrir/ })).toBeDisabled();
  });

  it('never renders an invalid card; package images that were not inlined become placeholders', () => {
    render(<DeclarativeWidget widgetId="dev.x" settings={{}} card={{ version: 1, body: [{ type: 'html', html: '<img onerror>' }] }} />);
    expect(screen.getByText('Tarjeta declarativa no válida')).toBeInTheDocument();
    render(<DeclarativeWidget widgetId="dev.y" settings={{}} card={{ version: 1, body: [{ type: 'image', src: 'img/logo.png', alt: 'Sin inline' }] }} />);
    const ph = screen.getByRole('img', { name: 'Sin inline' });
    expect(ph.tagName).not.toBe('IMG');
  });

  it('refreshes mounted DeclarativeWidget when widgets.changed fires (B15)', async () => {
    clearDeclarativeCardCache();
    let version = 1;
    const callSpy = vi.spyOn(ipc, 'call').mockImplementation(async (method) => {
      if (method === 'widgets.card') {
        return { version: 1, body: [{ type: 'text', text: `Versión ${version}` }] };
      }
      return null;
    });
    try {
      render(<DeclarativeWidget widgetId="dev.refresh" settings={{}} />);
      expect(await screen.findByText('Versión 1')).toBeInTheDocument();
      version = 2;
      getMockBackend()?.emitEvent('widgets.changed', { state: { developerMode: false, packages: [] } });
      await waitFor(() => {
        expect(screen.getByText('Versión 2')).toBeInTheDocument();
      });
    } finally {
      callSpy.mockRestore();
      clearDeclarativeCardCache();
    }
  });
});
