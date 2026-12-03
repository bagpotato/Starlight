import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import { BaseApp } from '../base/BaseApp';
import { OverlayRoot } from '../overlay/OverlayRoot';
import { createSeedState } from '../store/seedData';
import { useStarlightStore } from '../store/useStarlightStore';

describe('Integración de BaseApp y OverlayRoot (PLAN §6-§10)', () => {
  beforeEach(() => {
    window.localStorage.clear();
    const seed = createSeedState();
    useStarlightStore.setState({
      hydrated: true,
      profiles: seed.profiles,
      spaces: seed.spaces,
      activeSpaceId: seed.activeSpaceId,
      cards: seed.cards,
      settings: seed.settings,
      history: seed.history,
      bookmarks: seed.bookmarks,
      downloads: seed.downloads,
      permissions: seed.permissions,
      webTiles: {},
      editMode: false,
      editOriginCardId: null,
      selectedCardIds: [],
      focusedCardId: null,
      keyboardFocusCardId: null,
      leftRailOpen: false,
      activeOverlay: null,
      settingsTab: 'apariencia',
      contextMenu: null,
      permissionRequest: null,
      toasts: [],
      past: [],
      future: [],
    });
  });

  it('renderiza las 5 tarjetas widget de referencia + Gmail, activa modo edición y muestra la barra de edición', async () => {
    const user = userEvent.setup();
    render(<BaseApp />);

    expect(await screen.findByText('Ingresos')).toBeInTheDocument();
    expect(screen.getByText('Conversión')).toBeInTheDocument();
    expect(screen.getByText('Visitas por hora')).toBeInTheDocument();
    expect(screen.getByText('Tareas')).toBeInTheDocument();
    expect(screen.getByText('Actividad')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: /Tarjeta: Gmail/i })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Editar' }));
    expect(
      screen.getByText('Modo edición · Arrastra para mover · Esc para salir'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Listo' })).toBeInTheDocument();
  });

  it('abre la paleta Ctrl+K, la Galería de widgets, Ajustes (8 pestañas) y el estado de espacio vacío', async () => {
    const user = userEvent.setup();
    render(<BaseApp />);

    // Open Command Palette via title bar button
    await user.click(screen.getByRole('button', { name: /Buscar o ir a una dirección/i }));
    expect(
      screen.getByPlaceholderText(/Escribe una URL, busca en la web/i),
    ).toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Open Widgets Gallery
    await user.click(screen.getByRole('button', { name: 'Widgets' }));
    expect(screen.getByText('Galería de widgets')).toBeInTheDocument();
    await user.keyboard('{Escape}');

    // Open Settings and check all 8 tabs
    await user.click(screen.getByRole('button', { name: 'Ajustes' }));
    const settingsNav = screen.getByRole('navigation', { name: 'Secciones de ajustes' });
    for (const tab of [
      'Apariencia',
      'Espacios',
      'Privacidad',
      'Perfiles',
      'Extensiones',
      'Widgets',
      'Atajos',
      'Avanzado',
    ]) {
      expect(within(settingsNav).getByRole('button', { name: tab })).toBeInTheDocument();
    }
    await user.keyboard('{Escape}');

    // Switch to empty space ("Explorar") and verify PLAN §10 copy
    await user.click(screen.getByRole('tab', { name: /Explorar/i }));
    await waitFor(() => {
      expect(
        screen.getByText(
          'Este espacio está vacío. Escribe una dirección o pulsa Ctrl+K para abrir tu primera tarjeta.',
        ),
      ).toBeInTheDocument();
    });
    expect(screen.getByRole('button', { name: /Añadir widget/i })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Usar plantilla/i })).toBeInTheDocument();
  });

  it('al cerrar una tarjeta muestra el toast "Tarjeta cerrada" con botón "Deshacer" y restaura al pulsar', async () => {
    const user = userEvent.setup();
    render(<BaseApp />);

    const ingresosCard = await screen.findByRole('region', { name: /Tarjeta: Ingresos/i });
    expect(ingresosCard).toBeInTheDocument();

    act(() => {
      useStarlightStore.getState().closeCard(
        Object.values(useStarlightStore.getState().cards).find((c) => c.title === 'Ingresos')!.id,
      );
    });

    expect(await screen.findByText('Tarjeta cerrada')).toBeInTheDocument();
    const undoBtn = screen.getByRole('button', { name: 'Deshacer' });
    await user.click(undoBtn);

    expect(await screen.findByRole('region', { name: /Tarjeta: Ingresos/i })).toBeInTheDocument();
  });

  it('OverlayRoot standalone monta correctamente el recorrido inicial con los textos exactos de PLAN §10', async () => {
    const user = userEvent.setup();
    useStarlightStore.setState({ activeOverlay: 'tour' });
    render(<OverlayRoot standalone={false} />);

    expect(
      screen.getByText(
        'Todo es una tarjeta: arrástrala por ⠿ y cámbiale el tamaño desde la esquina.',
      ),
    ).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /Siguiente/i }));
    expect(
      screen.getByText('Pulsa Editar para ver la cuadrícula y reorganizar.'),
    ).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /Siguiente/i }));
    expect(
      screen.getByText(
        'Doble clic en una tarjeta para verla a pantalla completa; Esc para volver.',
      ),
    ).toBeInTheDocument();
  });
});
