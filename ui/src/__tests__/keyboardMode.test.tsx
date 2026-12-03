import { useState } from 'react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { CardShell, type CardMoveDirection } from '../cards/CardShell';
import { WebCard } from '../cards/WebCard';
import { GridCanvas } from '../grid/GridCanvas';
import { createSeedState, SEED_IDS } from '../store/seedData';
import { resetStoreRuntimeForTests, useStarlightStore } from '../store/useStarlightStore';
import type {
  Breakpoint,
  Card,
  CardId,
  LayoutItem,
  Space,
  SpaceId,
  WebCard as WebCardModel,
  WebTileRuntimeState,
} from '../types/model';

function createFixture() {
  const cards: Record<CardId, Card> = {
    'web-gmail': {
      id: 'web-gmail',
      kind: 'web',
      url: 'https://mail.google.com/mail/u/0/#inbox',
      title: 'Gmail',
      pill: '3 nuevos',
    },
    'w-tareas': {
      id: 'w-tareas',
      kind: 'widget',
      widgetId: 'tasks-checklist',
      title: 'Tareas',
      instanceSettings: {},
    },
    'w-ingresos': {
      id: 'w-ingresos',
      kind: 'widget',
      widgetId: 'metric-ingresos',
      title: 'Ingresos',
      pill: 'Este mes',
      instanceSettings: {},
    },
  };

  const initialSpace: Space = {
    id: 'space-main',
    profileId: 'profile-default',
    name: 'Inicio',
    accent: '#2F66F5',
    order: 0,
    layouts: {
      xl: [
        { i: 'web-gmail', x: 0, y: 0, w: 6, h: 4 },
        { i: 'w-tareas', x: 6, y: 0, w: 6, h: 4 },
        { i: 'w-ingresos', x: 0, y: 4, w: 4, h: 2 },
      ],
      lg: [
        { i: 'web-gmail', x: 0, y: 0, w: 6, h: 4 },
        { i: 'w-tareas', x: 6, y: 0, w: 2, h: 4 },
        { i: 'w-ingresos', x: 0, y: 4, w: 4, h: 2 },
      ],
    },
  };

  const secondarySpace: Space = {
    id: 'space-work',
    profileId: 'profile-default',
    name: 'Desarrollo',
    accent: '#4F46E5',
    order: 1,
    layouts: { xl: [] },
  };

  return { cards, initialSpace, secondarySpace };
}

interface HarnessProps {
  initialEditMode?: boolean;
  initialKeyboardFocus?: CardId | null;
  onSendToSpace?: (cardId: string, targetSpaceId: SpaceId) => void;
  onLayoutSpy?: (layout: LayoutItem[]) => void;
}

function KeyboardGridHarness({
  initialEditMode = false,
  initialKeyboardFocus = 'web-gmail',
  onSendToSpace,
  onLayoutSpy,
}: HarnessProps) {
  const fixture = useState(() => createFixture())[0];
  const [space, setSpace] = useState<Space>(fixture.initialSpace);
  const [cards, setCards] = useState<Record<CardId, Card>>(fixture.cards);
  const [editMode, setEditMode] = useState(initialEditMode);
  const [selectedCardIds, setSelectedCardIds] = useState<CardId[]>([]);
  const [focusedCardId, setFocusedCardId] = useState<CardId | null>(null);
  const [keyboardFocusCardId, setKeyboardFocusCardId] = useState<CardId | null>(
    initialKeyboardFocus,
  );

  const spaces = [space, fixture.secondarySpace];

  const handleLayoutChange = (bp: Breakpoint, nextLayout: LayoutItem[]) => {
    setSpace((prev) => ({
      ...prev,
      layouts: {
        ...prev.layouts,
        [bp]: nextLayout,
      },
    }));
    onLayoutSpy?.(nextLayout);
  };

  const handleMoveDirection = (
    item: LayoutItem,
    direction: CardMoveDirection,
    onMoveTo: (x: number, y: number) => void,
  ) => {
    if (direction === 'up') onMoveTo(item.x, Math.max(0, item.y - 1));
    else if (direction === 'down') onMoveTo(item.x, item.y + 1);
    else if (direction === 'left') onMoveTo(Math.max(0, item.x - 1), item.y);
    else if (direction === 'right') onMoveTo(item.x + 1, item.y);
    else if (direction === 'top') onMoveTo(0, 0);
  };

  return (
    <div style={{ width: 1500, height: 900 }}>
      <GridCanvas
        space={space}
        cards={cards}
        density="comfortable"
        cardRadius={18}
        editMode={editMode}
        editOriginCardId={null}
        selectedCardIds={selectedCardIds}
        focusedCardId={focusedCardId}
        keyboardFocusCardId={keyboardFocusCardId}
        onLayoutChange={handleLayoutChange}
        onEnterEditMode={() => setEditMode(true)}
        onExitEditMode={() => setEditMode(false)}
        onSelectCards={setSelectedCardIds}
        onToggleSelectCard={(id, multi) => {
          setSelectedCardIds((prev) =>
            multi
              ? prev.includes(id)
                ? prev.filter((x) => x !== id)
                : [...prev, id]
              : [id],
          );
        }}
        onKeyboardFocusCard={setKeyboardFocusCardId}
        onFocusCard={setFocusedCardId}
        renderCard={(ctx) => {
          const cardLabel =
            ctx.card.title || (ctx.card.kind === 'web' ? ctx.card.url : ctx.card.id);
          return (
            <CardShell
              card={ctx.card}
              item={ctx.item}
              label={cardLabel}
              editMode={ctx.editMode}
              isFocused={ctx.isKeyboardFocused}
              isFocusMode={ctx.isFullscreenFocus}
              isSelected={ctx.isSelected}
              isDragging={ctx.isDragging}
              isResizing={ctx.isResizing}
              isLifted={ctx.isLifted}
              maxCols={ctx.cols}
              spaces={spaces}
              activeSpaceId={space.id}
              onFocusCard={setKeyboardFocusCardId}
              onMoveDirection={(_id, dir) =>
                handleMoveDirection(ctx.item, dir, ctx.onMoveTo)
              }
              onResizeTo={(_id, w, h) => ctx.onResizeTo(w, h)}
              onSendToSpace={onSendToSpace}
              onUpdateCard={(id, patch) => {
                setCards((prev) => {
                  const target = prev[id];
                  if (!target) return prev;
                  return {
                    ...prev,
                    [id]: { ...target, ...patch },
                  };
                });
              }}
            >
              <div>Contenido de {cardLabel}</div>
            </CardShell>
          );
        }}
      />
    </div>
  );
}

describe('Modo teclado y accesibilidad de tarjetas (PLAN §6 y §10)', () => {
  it('renderiza cada tarjeta como una región ARIA con nombre y dimensiones exactas', () => {
    // Ensure xl breakpoint (12 cols) in jsdom
    Object.defineProperty(window, 'innerWidth', { writable: true, value: 1500 });
    render(<KeyboardGridHarness />);

    expect(
      screen.getByRole('region', { name: 'Tarjeta: Gmail, 6 por 4' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Tareas, 6 por 4' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Ingresos, 4 por 2' }),
    ).toBeInTheDocument();
  });

  it('las flechas mueven el foco entre tarjetas y lo anuncian por aria-live', async () => {
    Object.defineProperty(window, 'innerWidth', { writable: true, value: 1500 });
    const user = userEvent.setup();
    render(<KeyboardGridHarness initialKeyboardFocus="web-gmail" />);

    const gmailCard = screen.getByRole('region', {
      name: 'Tarjeta: Gmail, 6 por 4',
    });
    const tareasCard = screen.getByRole('region', {
      name: 'Tarjeta: Tareas, 6 por 4',
    });
    const ingresosCard = screen.getByRole('region', {
      name: 'Tarjeta: Ingresos, 4 por 2',
    });

    gmailCard.focus();
    expect(document.activeElement).toBe(gmailCard);

    await user.keyboard('{ArrowRight}');
    expect(tareasCard).toHaveAttribute('data-focused', 'true');
    expect(document.activeElement).toBe(tareasCard);

    const liveRegion = screen.getByRole('status');
    expect(liveRegion.textContent).toMatch(/Tareas/i);

    await user.keyboard('{ArrowLeft}');
    expect(gmailCard).toHaveAttribute('data-focused', 'true');
    expect(document.activeElement).toBe(gmailCard);

    await user.keyboard('{ArrowDown}');
    expect(ingresosCard).toHaveAttribute('data-focused', 'true');
    expect(document.activeElement).toBe(ingresosCard);
  });

  it('en modo edición, Espacio levanta la tarjeta, flechas mueven, Shift+ArrowRight redimensiona y Esc cancela restaurando el layout', async () => {
    Object.defineProperty(window, 'innerWidth', { writable: true, value: 1500 });
    const user = userEvent.setup();
    let latestLayout: LayoutItem[] = [];

    render(
      <KeyboardGridHarness
        initialEditMode
        initialKeyboardFocus="web-gmail"
        onLayoutSpy={(l) => {
          latestLayout = l;
        }}
      />,
    );

    const gmailCard = screen.getByRole('region', {
      name: 'Tarjeta: Gmail, 6 por 4',
    });
    gmailCard.focus();

    // 1. Space lifts the focused card and announces via aria-live
    await user.keyboard(' ');
    expect(gmailCard).toHaveAttribute('data-lifted', 'true');
    const liveRegion = screen.getByRole('status');
    expect(liveRegion.textContent).toMatch(/levantada/i);

    // 2. ArrowRight moves the card to a new column
    await user.keyboard('{ArrowRight}');
    const movedItem = latestLayout.find((it) => it.i === 'web-gmail');
    expect(movedItem?.x).toBe(1);
    expect(liveRegion.textContent).toMatch(/columna 2/i);

    // 3. Shift+ArrowRight resizes the card wider (6 -> 7)
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}');
    const resizedItem = latestLayout.find((it) => it.i === 'web-gmail');
    expect(resizedItem?.w).toBe(7);
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Gmail, 7 por 4' }),
    ).toBeInTheDocument();
    expect(liveRegion.textContent).toMatch(/7 por 4/i);

    // 4. Escape cancels, restores original layout (x=0, y=0, w=6, h=4), and announces cancellation
    await user.keyboard('{Escape}');
    const restoredItem = latestLayout.find((it) => it.i === 'web-gmail');
    expect(restoredItem).toMatchObject({ x: 0, y: 0, w: 6, h: 4 });
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Gmail, 6 por 4' }),
    ).not.toHaveAttribute('data-lifted');
    expect(liveRegion.textContent).toMatch(/cancelado/i);
  });

  it('los menús accesibles "Mover a…" y "Tamaño" (WCAG 2.5.7) funcionan sin arrastre de puntero', async () => {
    Object.defineProperty(window, 'innerWidth', { writable: true, value: 1500 });
    const user = userEvent.setup();
    const onSendToSpace = vi.fn();
    let latestLayout: LayoutItem[] = [];

    render(
      <KeyboardGridHarness
        initialEditMode
        onSendToSpace={onSendToSpace}
        onLayoutSpy={(l) => {
          latestLayout = l;
        }}
      />,
    );

    const gmailCard = screen.getByRole('region', {
      name: 'Tarjeta: Gmail, 6 por 4',
    });

    // Open accessible card menu
    const optionsBtn = within(gmailCard).getByRole('button', {
      name: 'Opciones de tarjeta',
    });
    await user.click(optionsBtn);

    const menuDialog = screen.getByRole('dialog', { name: 'Opciones de Gmail' });
    expect(menuDialog).toBeInTheDocument();
    expect(within(menuDialog).getByText('Mover a…')).toBeInTheDocument();
    expect(within(menuDialog).getByText('Tamaño')).toBeInTheDocument();

    // Move right via menu button (no pointer drag)
    await user.click(within(menuDialog).getByRole('button', { name: 'Derecha' }));
    expect(latestLayout.find((it) => it.i === 'web-gmail')?.x).toBe(1);

    // Move back to top-left ("Principio")
    await user.click(
      within(menuDialog).getByRole('button', { name: 'Principio' }),
    );
    expect(latestLayout.find((it) => it.i === 'web-gmail')).toMatchObject({
      x: 0,
      y: 0,
    });

    // Resize via preset button "Grande" (8x5 for web cards)
    await user.click(within(menuDialog).getByRole('button', { name: 'Grande' }));
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Gmail, 8 por 5' }),
    ).toBeInTheDocument();

    // Increment width with + button (8 -> 9)
    await user.click(
      within(menuDialog).getByRole('button', { name: 'Aumentar ancho' }),
    );
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Gmail, 9 por 5' }),
    ).toBeInTheDocument();

    // Send card to another space
    await user.click(
      within(menuDialog).getByRole('button', { name: 'Desarrollo' }),
    );
    expect(onSendToSpace).toHaveBeenCalledWith('web-gmail', 'space-work');
  });

  it('WebCard edita la URL desde el dominio, muestra "No seguro" y oculta 🔊 sin audio activo', async () => {
    const user = userEvent.setup();
    const onNavigate = vi.fn();
    const onToggleMute = vi.fn();

    const webCard: WebCardModel = {
      id: 'web-http',
      kind: 'web',
      url: 'http://example.com/docs',
      title: 'Example',
      pill: 'Prueba',
    };
    const item: LayoutItem = { i: 'web-http', x: 0, y: 0, w: 6, h: 4 };
    const runtimeQuiet: WebTileRuntimeState = {
      id: 'web-http',
      url: 'http://example.com/docs',
      title: 'Example',
      loading: false,
      loadProgress: 0,
      canBack: true,
      canForward: false,
      audioPlaying: false,
      muted: false,
      security: 'insecure',
    };

    const { rerender } = render(
      <WebCard
        card={webCard}
        item={item}
        runtime={runtimeQuiet}
        onNavigate={onNavigate}
        onToggleMute={onToggleMute}
      />,
    );

    // Accessible region label
    expect(
      screen.getByRole('region', { name: 'Tarjeta: Example, 6 por 4' }),
    ).toBeInTheDocument();

    // Insecure chip visible
    expect(screen.getByText('No seguro')).toBeInTheDocument();

    // Audio mute button MUST NOT appear while audioPlaying is false
    expect(
      screen.queryByRole('button', { name: /silenciar|activar sonido/i }),
    ).not.toBeInTheDocument();

    // Clicking domain switches to inline editable URL input
    await user.click(
      screen.getByRole('button', { name: 'Editar dirección: example.com' }),
    );
    const urlInput = screen.getByRole('textbox', { name: 'Dirección URL' });
    await user.clear(urlInput);
    await user.type(urlInput, 'starlight.app{Enter}');
    expect(onNavigate).toHaveBeenCalledWith('web-http', {
      url: 'starlight.app', // raw text; the store applies sanitizeNavigationUrl/search engine
    });

    // When audioPlaying becomes true, mute button appears and toggles
    rerender(
      <WebCard
        card={webCard}
        item={item}
        runtime={{ ...runtimeQuiet, audioPlaying: true, muted: false }}
        onNavigate={onNavigate}
        onToggleMute={onToggleMute}
      />,
    );
    const muteBtn = screen.getByRole('button', { name: 'Silenciar' });
    await user.click(muteBtn);
    expect(onToggleMute).toHaveBeenCalledWith('web-http', true);
  });

  it('A11: Ctrl+Z (undo) genuinely reverts keyboard lifted moves and pointer drag/resize commits after preview mutations', async () => {
    Object.defineProperty(window, 'innerWidth', { writable: true, value: 1500 });
    const user = userEvent.setup();
    resetStoreRuntimeForTests();
    const seed = createSeedState();
    useStarlightStore.setState({
      hydrated: true,
      profiles: seed.profiles,
      spaces: seed.spaces,
      activeSpaceId: SEED_IDS.spaceMain,
      cards: seed.cards,
      settings: seed.settings,
      editMode: true,
      keyboardFocusCardId: SEED_IDS.ingresos,
      past: [],
      future: [],
    });

    const initialXl = useStarlightStore
      .getState()
      .spaces.find((s) => s.id === SEED_IDS.spaceMain)!
      .layouts.xl!.map((it) => ({ ...it }));
    const initialIngresos = initialXl.find((it) => it.i === SEED_IDS.ingresos)!;

    function StoreGridHarness() {
      const space = useStarlightStore((s) => s.spaces.find((sp) => sp.id === s.activeSpaceId)!);
      const cards = useStarlightStore((s) => s.cards);
      const editMode = useStarlightStore((s) => s.editMode);
      const keyboardFocusCardId = useStarlightStore((s) => s.keyboardFocusCardId);
      const setSpaceLayout = useStarlightStore((s) => s.setSpaceLayout);
      const setEditMode = useStarlightStore((s) => s.setEditMode);
      const setKeyboardFocusCard = useStarlightStore((s) => s.setKeyboardFocusCard);
      return (
        <div style={{ width: 1500, height: 900 }}>
          <GridCanvas
            space={space}
            cards={cards}
            density="comfortable"
            cardRadius={18}
            editMode={editMode}
            editOriginCardId={null}
            selectedCardIds={[]}
            focusedCardId={null}
            keyboardFocusCardId={keyboardFocusCardId}
            onLayoutChange={(bp, next, pushUndo, undoBase) =>
              setSpaceLayout(space.id, bp, next, pushUndo, undoBase)
            }
            onEnterEditMode={() => setEditMode(true)}
            onExitEditMode={() => setEditMode(false)}
            onSelectCards={() => {}}
            onToggleSelectCard={() => {}}
            onKeyboardFocusCard={setKeyboardFocusCard}
            onFocusCard={() => {}}
            renderCard={({ card }) => (
              <div tabIndex={0} data-testid={`store-card-${card.id}`}>
                {card.id}
              </div>
            )}
          />
        </div>
      );
    }

    render(<StoreGridHarness />);
    const cardEl = screen.getByTestId(`store-card-${SEED_IDS.ingresos}`);
    cardEl.focus();

    // Lift, move right by 1 column (preview calls onLayoutChange(..., false)), then drop with Enter (commits with undoBase).
    await user.keyboard(' ');
    await user.keyboard('{ArrowRight}');
    await user.keyboard('{Enter}');

    const movedIngresos = useStarlightStore
      .getState()
      .spaces.find((s) => s.id === SEED_IDS.spaceMain)!
      .layouts.xl!.find((it) => it.i === SEED_IDS.ingresos)!;
    expect(movedIngresos.x).toBe(initialIngresos.x + 1);
    expect(useStarlightStore.getState().past).toHaveLength(1);

    // Undo must restore the pre-gesture baseline!
    useStarlightStore.getState().undo();
    const revertedIngresos = useStarlightStore
      .getState()
      .spaces.find((s) => s.id === SEED_IDS.spaceMain)!
      .layouts.xl!.find((it) => it.i === SEED_IDS.ingresos)!;
    expect(revertedIngresos.x).toBe(initialIngresos.x);

    // Pointer drag/resize pattern: preview mutation with pushUndo=false followed by commit with undoBase.
    const dragged = initialXl.map((it) => (it.i === SEED_IDS.ingresos ? { ...it, w: 6 } : it));
    useStarlightStore.getState().setSpaceLayout(SEED_IDS.spaceMain, 'xl', dragged, false);
    useStarlightStore.getState().setSpaceLayout(SEED_IDS.spaceMain, 'xl', dragged, true, initialXl);
    expect(
      useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!.layouts.xl!.find((it) => it.i === SEED_IDS.ingresos)!.w,
    ).toBe(6);
    useStarlightStore.getState().undo();
    expect(
      useStarlightStore.getState().spaces.find((s) => s.id === SEED_IDS.spaceMain)!.layouts.xl!.find((it) => it.i === SEED_IDS.ingresos)!.w,
    ).toBe(initialIngresos.w);
  });
});
