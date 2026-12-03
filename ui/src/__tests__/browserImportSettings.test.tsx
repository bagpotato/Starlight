import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { getMockBackend, ipc } from '../ipc';
import { IpcError } from '../ipc/client';
import { BrowserImportSettings, importErrorText, importSummary } from '../overlay/BrowserImportSettings';
import { createSeedState, SEED_IDS } from '../store/seedData';
import { useStarlightStore } from '../store/useStarlightStore';
import { DEFAULT_PROFILE_ID } from '../types/model';

type CallSpy = { mock: { calls: unknown[][] }; mockRestore(): void };
const callsTo = (spy: CallSpy, method: string) => spy.mock.calls.filter((c) => c[0] === method).map((c) => c[1]);

let spy: CallSpy;
beforeEach(() => {
  useStarlightStore.setState({ profiles: createSeedState().profiles });
  const mock = getMockBackend();
  if (mock) mock.importStepMs = 5;
  spy = vi.spyOn(ipc, 'call') as unknown as CallSpy;
});
afterEach(() => {
  cleanup();
  spy.mockRestore();
});

async function renderLoaded() {
  render(<BrowserImportSettings />);
  const source = await screen.findByLabelText('Navegador y perfil');
  await waitFor(() => expect(within(source).getAllByRole('option')).toHaveLength(3));
  return source as HTMLSelectElement;
}

describe('Ajustes → importar desde otro navegador', () => {
  it('lists detected profiles and never offers a private Starlight profile as target', async () => {
    const source = await renderLoaded();
    expect(within(source).getByRole('option', { name: 'Chrome · Persona 1' })).toBeInTheDocument();
    expect(within(source).getByRole('option', { name: 'Firefox · default-release' })).toBeInTheDocument();
    const target = screen.getByLabelText('Perfil de Starlight');
    const ids = within(target).getAllByRole('option').map((o) => (o as HTMLOptionElement).value);
    expect(ids).toContain(DEFAULT_PROFILE_ID);
    expect(ids).not.toContain(SEED_IDS.profilePrivate);
  });

  it('imports with progress (progressbar) and announces a Spanish summary', async () => {
    await renderLoaded();
    fireEvent.click(screen.getByRole('button', { name: 'Importar' }));
    const bar = await screen.findByRole('progressbar');
    expect(bar).toHaveAttribute('aria-valuemin', '0');
    expect(await screen.findByRole('button', { name: 'Cancelar importación' })).toBeInTheDocument();
    const summary = await screen.findByTestId('import-summary', {}, { timeout: 3000 });
    expect(summary).toHaveTextContent('Importado desde Chrome (Persona 1): 42 marcadores en 4 carpetas y 1240 entradas del historial.'.replace('1240', (1240).toLocaleString('es-ES')));
    expect(summary.closest('[aria-live="polite"]')).not.toBeNull();
    expect(screen.queryByRole('progressbar')).toBeNull();
    expect(callsTo(spy, 'import.run')).toEqual([
      {
        targetProfileId: DEFAULT_PROFILE_ID,
        browser: 'chrome',
        profileId: 'chrome:Default',
        scope: { bookmarks: true, history: true },
        targetFolderName: 'Importado de Chrome',
      },
    ]);
  });

  it('respects what the source has and what is checked', async () => {
    const source = await renderLoaded();
    fireEvent.change(source, { target: { value: '2' } }); // Firefox: bookmarks only
    const history = screen.getByRole('checkbox', { name: /Historial/ });
    expect(history).toBeDisabled();
    expect(history).not.toBeChecked();
    fireEvent.click(screen.getByRole('checkbox', { name: /Marcadores/ }));
    expect(screen.getByRole('button', { name: 'Importar' })).toBeDisabled();
  });

  it('can be cancelled', async () => {
    const mock = getMockBackend();
    if (mock) mock.importStepMs = 40;
    await renderLoaded();
    fireEvent.click(screen.getByRole('button', { name: 'Importar' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Cancelar importación' }));
    const summary = await screen.findByTestId('import-summary', {}, { timeout: 3000 });
    expect(summary).toHaveTextContent('Importación cancelada');
    expect(callsTo(spy, 'import.cancel')).toHaveLength(1);
  });

  it('the host refuses private profiles with privateProfile', async () => {
    const err = await ipc
      .call('import.run', { targetProfileId: 'p-1234', browser: 'chrome', profileId: 'chrome:Default' })
      .catch((e: unknown) => e);
    expect(err).toBeInstanceOf(IpcError);
    expect((err as IpcError).code).toBe('privateProfile');
    expect(importErrorText(err)).toBe('No se puede importar en un perfil privado.');
  });

  it('summarises reports with skipped items', () => {
    expect(
      importSummary({
        browser: 'edge',
        profileName: 'Perfil 1',
        bookmarksImported: 1,
        foldersImported: 1,
        bookmarksSkipped: 2,
        historyImported: 0,
        historySkipped: 0,
        errors: [],
      }),
    ).toBe('Importado desde Edge (Perfil 1): 1 marcador en 1 carpeta. Se omitieron 2 elementos repetidos o no válidos.');
  });
});
