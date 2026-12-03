import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { Keyboard, Layers, Palette } from 'lucide-react';
import { SettingsTabRail, measurePill } from '../overlay/SettingsTabRail';

const TABS = [
  { id: 'apariencia', label: 'Apariencia', icon: Palette },
  { id: 'espacios', label: 'Espacios', icon: Layers },
  { id: 'atajos', label: 'Atajos', icon: Keyboard },
] as const;

type TabId = (typeof TABS)[number]['id'];

function mockLayout(el: HTMLElement, rect: { x: number; y: number; w: number; h: number }) {
  Object.defineProperty(el, 'offsetLeft', { configurable: true, value: rect.x });
  Object.defineProperty(el, 'offsetTop', { configurable: true, value: rect.y });
  Object.defineProperty(el, 'offsetWidth', { configurable: true, value: rect.w });
  Object.defineProperty(el, 'offsetHeight', { configurable: true, value: rect.h });
}

describe('SettingsTabRail', () => {
  it('mantiene la navegación accesible con botones reales y aria-current', () => {
    const onSelect = vi.fn();
    render(<SettingsTabRail<TabId> tabs={TABS} activeId="espacios" onSelect={onSelect} titleId="t-rail" />);

    const nav = screen.getByRole('navigation', { name: 'Secciones de ajustes' });
    expect(within(nav).getByRole('heading', { name: 'Ajustes' })).toHaveAttribute('id', 't-rail');
    for (const label of ['Apariencia', 'Espacios', 'Atajos']) {
      expect(within(nav).getByRole('button', { name: label })).toBeInTheDocument();
    }
    expect(within(nav).getByRole('button', { name: 'Espacios' })).toHaveAttribute('aria-current', 'page');
    expect(within(nav).getByRole('button', { name: 'Apariencia' })).not.toHaveAttribute('aria-current');

    fireEvent.click(within(nav).getByRole('button', { name: 'Atajos' }));
    expect(onSelect).toHaveBeenCalledWith('atajos');

    const pill = screen.getByTestId('settings-tab-pill');
    expect(pill).toHaveAttribute('aria-hidden', 'true');
  });

  it('la píldora sigue a la pestaña activa usando transform', () => {
    const { rerender } = render(
      <SettingsTabRail<TabId> tabs={TABS} activeId="apariencia" onSelect={vi.fn()} titleId="t-rail" />,
    );
    const buttons = screen.getAllByRole('button');
    buttons.forEach((b, i) => mockLayout(b, { x: 0, y: i * 40, w: 200, h: 36 }));

    rerender(<SettingsTabRail<TabId> tabs={TABS} activeId="atajos" onSelect={vi.fn()} titleId="t-rail" />);
    const pill = screen.getByTestId('settings-tab-pill');
    expect(pill).toHaveAttribute('data-visible', 'true');
    expect(pill.style.transform).toBe('translate3d(0px, 80px, 0)');
    expect(pill.style.width).toBe('200px');

    rerender(<SettingsTabRail<TabId> tabs={TABS} activeId="espacios" onSelect={vi.fn()} titleId="t-rail" />);
    expect(pill.style.transform).toBe('translate3d(0px, 40px, 0)');
  });

  it('oculta la píldora si no hay medidas de layout', () => {
    render(<SettingsTabRail<TabId> tabs={TABS} activeId="apariencia" onSelect={vi.fn()} titleId="t-rail" />);
    expect(screen.getByTestId('settings-tab-pill')).toHaveAttribute('data-visible', 'false');
    expect(measurePill(null)).toBeNull();
  });

  it('mueve el foco con las flechas, Inicio y Fin sin cambiar de sección', () => {
    const onSelect = vi.fn();
    render(<SettingsTabRail<TabId> tabs={TABS} activeId="apariencia" onSelect={onSelect} titleId="t-rail" />);
    const [first, second, third] = screen.getAllByRole('button');
    first!.focus();
    fireEvent.keyDown(first!, { key: 'ArrowDown' });
    expect(second).toHaveFocus();
    fireEvent.keyDown(second!, { key: 'End' });
    expect(third).toHaveFocus();
    fireEvent.keyDown(third!, { key: 'ArrowDown' });
    expect(first).toHaveFocus();
    fireEvent.keyDown(first!, { key: 'ArrowUp' });
    expect(third).toHaveFocus();
    fireEvent.keyDown(third!, { key: 'Home' });
    expect(first).toHaveFocus();
    expect(onSelect).not.toHaveBeenCalled();
  });
});
