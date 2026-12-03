import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { beadOffset, TitleSpaceSwitcher, TSW_GAP, TSW_TAB } from '../base/TitleSpaceSwitcher';
import { DEFAULT_SETTINGS } from '../store/seedData';
import { applyTheme, parseImportedTheme } from '../theme/applyTheme';
import type { Space } from '../types/model';

function space(id: string, name: string, order: number): Space {
  return { id, name, order, accent: '#2F66F5' } as unknown as Space;
}

const spaces = [space('b', 'Trabajo', 1), space('a', 'Inicio', 0), space('c', 'Ocio', 2)];

describe('TitleSpaceSwitcher', () => {
  it('renders an accessible tablist sorted by order, with the active tab selected', () => {
    render(
      <TitleSpaceSwitcher spaces={spaces} activeSpaceId="b" onSwitchSpace={() => {}} onCreateSpace={() => {}} />,
    );
    const list = screen.getByRole('tablist', { name: 'Espacios' });
    const tabs = within(list).getAllByRole('tab');
    expect(tabs.map((t) => t.getAttribute('title'))).toEqual([
      'Inicio (Ctrl+1)',
      'Trabajo (Ctrl+2)',
      'Ocio (Ctrl+3)',
    ]);
    expect(tabs[1]).toHaveAttribute('aria-selected', 'true');
    expect(tabs[1]).toHaveAttribute('tabindex', '0');
    expect(tabs[0]).toHaveAttribute('tabindex', '-1');
  });

  it('slides the bead to the active tab with transform only', () => {
    const { rerender } = render(
      <TitleSpaceSwitcher spaces={spaces} activeSpaceId="a" onSwitchSpace={() => {}} onCreateSpace={() => {}} />,
    );
    const bead = screen.getByTestId('tsw-bead');
    expect(bead.style.transform).toBe('translate3d(0px, 0, 0)');
    rerender(
      <TitleSpaceSwitcher spaces={spaces} activeSpaceId="c" onSwitchSpace={() => {}} onCreateSpace={() => {}} />,
    );
    expect(bead.style.transform).toBe(`translate3d(${2 * (TSW_TAB + TSW_GAP)}px, 0, 0)`);
    expect(beadOffset(-1)).toBe(0);
  });

  it('switches with clicks and arrow keys, and creates spaces with +', () => {
    const onSwitch = vi.fn();
    const onCreate = vi.fn();
    render(<TitleSpaceSwitcher spaces={spaces} activeSpaceId="a" onSwitchSpace={onSwitch} onCreateSpace={onCreate} />);
    fireEvent.click(screen.getByRole('tab', { name: /Ocio/ }));
    expect(onSwitch).toHaveBeenLastCalledWith('c');
    fireEvent.keyDown(screen.getByRole('tablist'), { key: 'ArrowLeft' });
    expect(onSwitch).toHaveBeenLastCalledWith('c');
    fireEvent.keyDown(screen.getByRole('tablist'), { key: 'ArrowRight' });
    expect(onSwitch).toHaveBeenLastCalledWith('b');
    fireEvent.click(screen.getByRole('button', { name: 'Crear nuevo espacio' }));
    expect(onCreate).toHaveBeenCalledOnce();
  });

  it('reacts to data-theme changes for TitleSpaceSwitcher and supports 4/8-digit hex + system theme + userCss limits (B13)', async () => {
    try {
      // 4-digit and 8-digit hex accent colors compute --sl-accent-soft.
      applyTheme({ ...DEFAULT_SETTINGS, theme: 'light', accent: '#1234' });
      expect(document.documentElement.style.getPropertyValue('--sl-accent-soft')).toBe('rgba(17, 34, 51, 0.11)');
      applyTheme({ ...DEFAULT_SETTINGS, theme: 'dark', accent: '#10203080' });
      expect(document.documentElement.style.getPropertyValue('--sl-accent-soft')).toBe('rgba(16, 32, 48, 0.18)');

      // parseImportedTheme ignores inherited userCss and oversized (>64 KB) userCss.
      const bigCss = `.a{color:red}${' '.repeat(70 * 1024)}`;
      expect(parseImportedTheme(JSON.stringify({ theme: 'dark', userCss: bigCss }))?.userCss).toBeNull();
      expect(parseImportedTheme(JSON.stringify({ theme: 'dark' }))?.userCss).toBeNull();

      // System theme listens to prefers-color-scheme changes.
      let matches = false;
      const listeners = new Set<(e: MediaQueryListEvent) => void>();
      const mq = {
        get matches() {
          return matches;
        },
        media: '(prefers-color-scheme: dark)',
        addEventListener: (_: string, cb: (e: MediaQueryListEvent) => void) => {
          listeners.add(cb);
        },
        removeEventListener: (_: string, cb: (e: MediaQueryListEvent) => void) => {
          listeners.delete(cb);
        },
      } as unknown as MediaQueryList;
      vi.spyOn(window, 'matchMedia').mockReturnValue(mq);
      applyTheme({ ...DEFAULT_SETTINGS, theme: 'system' });
      expect(document.documentElement.getAttribute('data-theme')).toBe('light');

      const { container } = render(
        <TitleSpaceSwitcher
          spaces={spaces}
          activeSpaceId="a"
          privateSpaceIds={new Set(['a'])}
          onSwitchSpace={() => {}}
          onCreateSpace={() => {}}
        />,
      );
      const rootEl = container.querySelector('.sl-tsw') as HTMLElement;
      expect(rootEl.style.getPropertyValue('--sl-dock-acc')).toBe('#172033');

      matches = true;
      act(() => {
        for (const cb of [...listeners]) cb({ matches: true } as MediaQueryListEvent);
      });
      expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
      await waitFor(() => {
        expect(rootEl.style.getPropertyValue('--sl-dock-acc')).toBe('#3A4560');
      });
    } finally {
      document.documentElement.removeAttribute('data-theme');
      document.documentElement.style.removeProperty('--sl-accent-soft');
      vi.restoreAllMocks();
    }
  });
});
