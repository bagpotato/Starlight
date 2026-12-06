import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { CardShell, type CardMoveDirection, type CardSpaceOption } from '../cards/CardShell';
import { WebCard } from '../cards/WebCard';
import { GridCanvas, type GridCardRenderContext } from '../grid/GridCanvas';
import { GroupCard } from '../grid/GroupCard';
import { getCardMinSize, resolveSpaceLayout } from '../grid/layoutEngine';
import { ipc, isWebView2 } from '../ipc';
import { OverlayRoot } from '../overlay/OverlayRoot';
import { moveTargetSpaces } from '../store/spacePrivacy';
import { comboFromKeyboardEvent, runShortcut, useStarlightStore } from '../store/useStarlightStore';
import { getSpaceWallpaperStyle } from '../theme/applyTheme';
import { recordPanelOrigin } from '../theme/motionHooks';
import type { Rect, TileGeometry } from '../types/contracts';
import type { Card } from '../types/model';
import { WidgetHost } from '../widgets/WidgetHost';
import { EmptySpaceState } from './EmptySpaceState';
import { LeftRail } from './LeftRail';
import { SpaceBar } from './SpaceBar';
import { TitleSpaceSwitcher } from './TitleSpaceSwitcher';
import { TitleMediaControl } from './TitleMediaControl';
import { AiPanel } from './AiPanel';
import { spaceIdForCard } from './mediaSources';
import { Film, Sparkles } from 'lucide-react';
import { getStarVidById } from '../theme/starVids';
import './aiPanel.css';
import { TitleBar, type WindowAction } from './TitleBar';
import { VideoWallpaper } from './VideoWallpaper';
import { generateAmbientLensMap } from './liquidGlass';

let mockPermissionRequestId = 1;

function getCardLabel(card: Card, runtimeTitle?: string): string {
  if (card.kind === 'web') {
    if (runtimeTitle) return runtimeTitle;
    if (card.title) return card.title;
    try {
      return new URL(card.url).hostname.replace(/^www\./, '');
    } catch {
      return card.url;
    }
  }
  if (card.kind === 'group') {
    return card.title || 'Grupo';
  }
  return card.title || card.widgetId;
}

export function BaseApp() {
  const hydrated = useStarlightStore((s) => s.hydrated);
  const spaces = useStarlightStore((s) => s.spaces);
  const activeSpaceId = useStarlightStore((s) => s.activeSpaceId);
  const cards = useStarlightStore((s) => s.cards);
  const settings = useStarlightStore((s) => s.settings);
  const webTiles = useStarlightStore((s) => s.webTiles);
  const downloads = useStarlightStore((s) => s.downloads);
  const editMode = useStarlightStore((s) => s.editMode);
  const editOriginCardId = useStarlightStore((s) => s.editOriginCardId);
  const selectedCardIds = useStarlightStore((s) => s.selectedCardIds);
  const focusedCardId = useStarlightStore((s) => s.focusedCardId);
  const keyboardFocusCardId = useStarlightStore((s) => s.keyboardFocusCardId);
  const leftRailOpen = useStarlightStore((s) => s.leftRailOpen);
  const activeOverlay = useStarlightStore((s) => s.activeOverlay);
  const permissionRequest = useStarlightStore((s) => s.permissionRequest);

  const hydrate = useStarlightStore((s) => s.hydrate);
  const setActiveSpace = useStarlightStore((s) => s.setActiveSpace);
  const addSpace = useStarlightStore((s) => s.addSpace);
  const setSpaceLayout = useStarlightStore((s) => s.setSpaceLayout);
  const cycleSpaceVideoWallpaper = useStarlightStore((s) => s.cycleSpaceVideoWallpaper);
  const addWebCard = useStarlightStore((s) => s.addWebCard);
  const applyTemplateToSpace = useStarlightStore((s) => s.applyTemplateToSpace);
  const closeCard = useStarlightStore((s) => s.closeCard);
  const closeSelectedCards = useStarlightStore((s) => s.closeSelectedCards);
  const updateCard = useStarlightStore((s) => s.updateCard);
  const updateWidgetSettings = useStarlightStore((s) => s.updateWidgetSettings);
  const moveCardToSpace = useStarlightStore((s) => s.moveCardToSpace);
  const moveSelectedToSpace = useStarlightStore((s) => s.moveSelectedToSpace);
  const groupSelectedCards = useStarlightStore((s) => s.groupSelectedCards);
  const ungroupCard = useStarlightStore((s) => s.ungroupCard);
  const togglePinCard = useStarlightStore((s) => s.togglePinCard);
  const navigateCard = useStarlightStore((s) => s.navigateCard);
  const toggleMuteCard = useStarlightStore((s) => s.toggleMuteCard);
  const [aiOpen, setAiOpen] = useState(false);
  const resumeCard = useStarlightStore((s) => s.resumeCard);
  const updateWebTileRuntime = useStarlightStore((s) => s.updateWebTileRuntime);
  const setEditMode = useStarlightStore((s) => s.setEditMode);
  const toggleEditMode = useStarlightStore((s) => s.toggleEditMode);
  const updateSettings = useStarlightStore((s) => s.updateSettings);
  const setSelectedCards = useStarlightStore((s) => s.setSelectedCards);
  const toggleSelectCard = useStarlightStore((s) => s.toggleSelectCard);
  const setFocusedCard = useStarlightStore((s) => s.setFocusedCard);
  const setKeyboardFocusCard = useStarlightStore((s) => s.setKeyboardFocusCard);
  const setLeftRailOpen = useStarlightStore((s) => s.setLeftRailOpen);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);
  const setContextMenu = useStarlightStore((s) => s.setContextMenu);
  const enqueuePermissionRequest = useStarlightStore((s) => s.enqueuePermissionRequest);
  const openFromOpener = useStarlightStore((s) => s.openFromOpener);
  const inWebView2 = isWebView2();
  const embedOverlay = useMemo(() => {
    if (inWebView2) return false;
    if (typeof window === 'undefined') return true;
    return !new URLSearchParams(window.location.search).has('noOverlay');
  }, [inWebView2]);

  // Hydrate & notify shell that base layer is ready
  useEffect(() => {
    void hydrate().then(() => {
      if (typeof window !== 'undefined') {
        const params = new URLSearchParams(window.location.search);
        if (params.get('tour') === '1') {
          useStarlightStore.getState().setActiveOverlay('tour');
        } else if (!useStarlightStore.getState().settings.tourCompleted) {
          useStarlightStore.getState().setActiveOverlay('tour');
        }
      }
    });
    ipc.sendReady('base');
  }, [hydrate]);

  const sortedSpaces = useMemo(
    () => [...spaces].sort((a, b) => a.order - b.order),
    [spaces],
  );

  const activeSpace = useMemo(
    () => sortedSpaces.find((s) => s.id === activeSpaceId) ?? sortedSpaces[0],
    [sortedSpaces, activeSpaceId],
  );
  const profiles = useStarlightStore((s) => s.profiles);
  const privateSpaceIds = useMemo(() => {
    const priv = new Set(profiles.filter((p) => p.private).map((p) => p.id));
    return new Set(spaces.filter((sp) => priv.has(sp.profileId)).map((sp) => sp.id));
  }, [profiles, spaces]);
  const activeIsPrivate = Boolean(activeSpace && privateSpaceIds.has(activeSpace.id));

  // Tiles are created/destroyed by the store's reconciler (single owner of
  // tile lifecycle, always with profileId/private) — see reconcileTiles().

  // Global keyboard shortcuts on the base layer: one dispatcher shared with
  // `shell.keys`, honouring the user's remapped shortcuts (L9).
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const target = e.target as HTMLElement | null;
      const isEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement ||
        Boolean(target?.isContentEditable);
      const combo = comboFromKeyboardEvent(e);
      if (!combo) return;
      if (combo === 'Escape' && target?.closest('[role="dialog"], [role="alertdialog"], [role="menu"]')) {
        // Dialogs/menus handle their own Esc first.
        return;
      }
      if (runShortcut(combo, { editable: isEditable })) {
        e.preventDefault();
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, []);

  // Windows 11 Snap Layouts: report the maximize button rect (L4).
  const lastCaptionSigRef = useRef<string | null>(null);
  const handleCaptionRect = useCallback((rect: Rect | null) => {
    const sig = rect ? `${rect.x},${rect.y},${rect.w},${rect.h}` : 'none';
    if (sig === lastCaptionSigRef.current) return;
    lastCaptionSigRef.current = sig;
    void ipc.call('window.setCaptionButtons', rect ? { maximize: rect } : {}).catch(() => {});
  }, []);

  const handleWindowAction = useCallback((action: WindowAction) => {
    switch (action) {
      case 'minimize':
        void ipc.call('window.minimize', {}).catch(() => {});
        break;
      case 'maximize':
        void ipc.call('window.maximize', {}).catch(() => {});
        break;
      case 'close':
        void ipc.call('window.close', {}).catch(() => {});
        break;
      case 'startDrag':
        void ipc.call('window.startDrag', {}).catch(() => {});
        break;
    }
  }, []);

  const handleSendFrame = useCallback((tiles: TileGeometry[]) => {
    ipc.sendFrame(tiles);
  }, []);

  const handleCanvasDragOver = useCallback((e: React.DragEvent) => {
    if (e.dataTransfer.types.includes('text/uri-list') || e.dataTransfer.types.includes('text/plain')) {
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
    }
  }, []);

  const handleCanvasDrop = useCallback(
    (e: React.DragEvent) => {
      const raw = e.dataTransfer.getData('text/uri-list') || e.dataTransfer.getData('text/plain');
      const uri = raw.split(/\s+/).find((line) => line.trim() !== '' && !line.startsWith('#'))?.trim();
      if (!uri) return;
      e.preventDefault();
      addWebCard(uri);
    },
    [addWebCard],
  );

  // Only spaces a card of the active space may be sent to: never across the
  // private/normal boundary (A10).
  const moveTargets = useMemo(
    () => moveTargetSpaces(profiles, sortedSpaces, activeSpace?.id),
    [profiles, sortedSpaces, activeSpace?.id],
  );
  const spaceOptions: CardSpaceOption[] = useMemo(
    () => moveTargets.map((s) => ({ id: s.id, name: s.name, accent: s.accent })),
    [moveTargets],
  );

  const railLayout = useMemo(
    () => (activeSpace ? resolveSpaceLayout(activeSpace, 'xl', cards) : []),
    [activeSpace, cards],
  );

  const activeDownloadsCount = useMemo(
    () => downloads.filter((d) => d.state === 'inProgress').length,
    [downloads],
  );

  const activeMediaTile = useMemo(
    () => Object.values(webTiles).find((t) => t.audioPlaying && Boolean(cards[t.id])),
    [webTiles, cards],
  );
  const mediaActive = Boolean(activeMediaTile);
  const mediaTitle = activeMediaTile
    ? getCardLabel(cards[activeMediaTile.id]!, activeMediaTile.title)
    : undefined;

  const pushbackKind: 'side' | 'palette' | 'sheet' | undefined = useMemo(() => {
    if (permissionRequest !== null) return 'sheet';
    switch (activeOverlay) {
      case 'history':
      case 'bookmarks':
      case 'downloads':
        return 'side';
      case 'palette':
        return 'palette';
      case 'settings':
      case 'widgets':
      case 'newSpace':
      case 'closePrivate':
      case 'tour':
        return 'sheet';
      default:
        return undefined;
    }
  }, [activeOverlay, permissionRequest]);

  const hasCardsInSpace = useMemo(() => {
    if (!activeSpace) return false;
    return Object.values(activeSpace.layouts).some(
      (items) => Array.isArray(items) && items.some((it) => Boolean(cards[it.i])),
    );
  }, [activeSpace, cards]);

  // C8: when the space has no cards the grid unmounts — hide every tile.
  useEffect(() => {
    if (hydrated && (!activeSpace || !hasCardsInSpace)) {
      ipc.sendFrame([]);
    }
  }, [hydrated, activeSpace, hasCardsInSpace]);

  const renderCard = useCallback(
    (ctx: GridCardRenderContext) => {
      const {
        card,
        item,
        cols,
        isDragging,
        isResizing,
        isLifted,
        isSelected,
        isKeyboardFocused,
        isFullscreenFocus,
        registerContentEl,
        onMoveTo,
        onResizeTo,
      } = ctx;

      const handleMoveDirection = (_cardId: string, dir: CardMoveDirection) => {
        if (dir === 'up') onMoveTo(item.x, Math.max(0, item.y - 1));
        else if (dir === 'down') onMoveTo(item.x, item.y + 1);
        else if (dir === 'left') onMoveTo(Math.max(0, item.x - 1), item.y);
        else if (dir === 'right') onMoveTo(Math.min(cols - item.w, item.x + 1), item.y);
        else if (dir === 'top') onMoveTo(0, 0);
      };

      const handleResize = (_cardId: string, w: number, h: number) => {
        onResizeTo(w, h);
      };

      const handleToggleFocus = (id: string) => {
        setFocusedCard(focusedCardId === id ? null : id);
      };

      if (card.kind === 'web') {
        const runtime = webTiles[card.id];
        return (
          <WebCard
            card={card}
            item={item}
            runtime={runtime}
            isWebView2={inWebView2}
            editMode={editMode}
            isFocused={isKeyboardFocused}
            isFocusMode={isFullscreenFocus}
            isSelected={isSelected}
            isDragging={isDragging}
            isResizing={isResizing}
            isLifted={isLifted}
            spaces={spaceOptions}
            activeSpaceId={activeSpace?.id}
            maxCols={cols}
            registerContentEl={registerContentEl}
            onNavigate={(id, nav) => navigateCard(id, nav)}
            onToggleMute={(id) => toggleMuteCard(id)}
            onResume={(id) => resumeCard(id)}
            onClose={(id) => closeCard(id)}
            onFocusCard={(id) => setKeyboardFocusCard(id)}
            onToggleFocusMode={handleToggleFocus}
            onMoveDirection={handleMoveDirection}
            onResizeTo={handleResize}
            onSendToSpace={(id, targetSpaceId) => moveCardToSpace(id, targetSpaceId)}
            onUpdateCard={(id, patch) => updateCard(id, patch)}
            onSelect={(id, additive) => toggleSelectCard(id, additive)}
            onPrint={(id) => void ipc.call('tile.print', { id }).catch(() => {})}
            onDevTools={(id) => void ipc.call('tile.devtools', { id }).catch(() => {})}
            onResetZoom={(id) => useStarlightStore.getState().zoomCard(id, 'reset')}
            onMockNewWindow={(openerId, url) => openFromOpener(openerId, url)}
            onMockPermission={(id, origin, kind) =>
              enqueuePermissionRequest({
                id,
                requestId: mockPermissionRequestId++,
                kind,
                origin,
              })
            }
            onMockContextMenu={(id, x, y, linkUrl) =>
              setContextMenu({
                id,
                x,
                y,
                kind: linkUrl ? 'link' : 'page',
                linkUrl,
              })
            }
            onMockToggleAudio={(id) => {
              const current = webTiles[id];
              updateWebTileRuntime(id, {
                audioPlaying: !(current?.audioPlaying ?? false),
                muted: false,
              });
            }}
          />
        );
      }

      if (card.kind === 'group') {
        return (
          <GroupCard
            card={card}
            cards={cards}
            editMode={editMode}
            isSelected={isSelected}
            isDragging={isDragging}
            isLifted={isLifted}
            isKeyboardFocused={isKeyboardFocused}
            onUngroup={(groupId) => ungroupCard(groupId)}
            onFocusChild={() => setKeyboardFocusCard(card.id)}
            onClose={(groupId) => closeCard(groupId)}
            renderChildCard={(childCard) => {
              if (childCard.kind === 'widget') {
                return (
                  <div style={{ padding: '6px 8px', height: '100%', overflow: 'hidden' }}>
                    <WidgetHost
                      card={childCard}
                      compact
                      onUpdateSettings={(patch) => updateWidgetSettings(childCard.id, patch)}
                    />
                  </div>
                );
              }
              if (childCard.kind === 'web') {
                return (
                  <div
                    style={{
                      padding: '8px 10px',
                      height: '100%',
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'center',
                      gap: 4,
                    }}
                  >
                    <strong style={{ fontSize: 13, color: 'var(--sl-ink)' }}>
                      {getCardLabel(childCard, webTiles[childCard.id]?.title)}
                    </strong>
                    <span style={{ fontSize: 12, color: 'var(--sl-ink-soft)' }}>
                      {childCard.url}
                    </span>
                  </div>
                );
              }
              return null;
            }}
          />
        );
      }

      // Widget card
      const { minW, minH } = getCardMinSize(card, cols);
      return (
        <CardShell
          card={card}
          item={item}
          label={getCardLabel(card)}
          editMode={editMode}
          isFocused={isKeyboardFocused}
          isFocusMode={isFullscreenFocus}
          isSelected={isSelected}
          isDragging={isDragging}
          isResizing={isResizing}
          isLifted={isLifted}
          spaces={spaceOptions}
          activeSpaceId={activeSpace?.id}
          minW={minW}
          minH={minH}
          maxCols={cols}
          onClose={(id) => closeCard(id)}
          onFocusCard={(id) => setKeyboardFocusCard(id)}
          onToggleFocusMode={handleToggleFocus}
          onMoveDirection={handleMoveDirection}
          onResizeTo={handleResize}
          onSendToSpace={(id, targetSpaceId) => moveCardToSpace(id, targetSpaceId)}
          onUpdateCard={(id, patch) => updateCard(id, patch)}
          onSelect={(id, additive) => toggleSelectCard(id, additive)}
        >
          <WidgetHost
            card={card}
            gridSize={{ w: item.w, h: item.h }}
            onUpdateSettings={(patch) => updateWidgetSettings(card.id, patch)}
          />
        </CardShell>
      );
    },
    [
      activeSpace?.id,
      cards,
      closeCard,
      editMode,
      focusedCardId,
      inWebView2,
      moveCardToSpace,
      navigateCard,
      resumeCard,
      enqueuePermissionRequest,
      openFromOpener,
      setContextMenu,
      setFocusedCard,
      setKeyboardFocusCard,
      spaceOptions,
      toggleMuteCard,
      toggleSelectCard,
      ungroupCard,
      updateCard,
      updateWebTileRuntime,
      updateWidgetSettings,
      webTiles,
    ],
  );

  const wallpaperStyle = useMemo(
    () => getSpaceWallpaperStyle(activeSpace),
    [activeSpace],
  );

  const activeStarVid = useMemo(
    () =>
      activeSpace?.wallpaper?.kind === 'video'
        ? getStarVidById(activeSpace.wallpaper.value)
        : undefined,
    [activeSpace],
  );

  const handleAutoCycleWallpaper = useCallback(() => {
    if (activeSpace) {
      cycleSpaceVideoWallpaper(activeSpace.id);
    }
  }, [activeSpace, cycleSpaceVideoWallpaper]);

  const cardLensUrl = useMemo(() => generateAmbientLensMap(160, 120, 18, 22), []);
  const railLensUrl = useMemo(() => generateAmbientLensMap(120, 260, 18, 22), []);

  return (
    <div
      className="sl-app-shell"
      data-private={activeIsPrivate ? 'true' : undefined}
      style={{
        display: 'flex',
        flexDirection: 'column',
        width: '100%',
        height: '100%',
        overflow: 'hidden',
        ...wallpaperStyle,
      }}
    >
      {activeSpace?.wallpaper?.kind === 'video' ? (
        <VideoWallpaper
          videoId={activeSpace.wallpaper.value}
          autoRotate={activeSpace.wallpaper.autoRotate}
          rotateSeconds={activeSpace.wallpaper.rotateSeconds}
          reduceMotion={settings.reduceMotion}
          paused={Boolean(focusedCardId)}
          onAutoCycle={handleAutoCycleWallpaper}
        />
      ) : null}

      <svg className="sl-svg-defs" aria-hidden="true" width="0" height="0">
        <defs>
          <filter id="sl-gooey-filter">
            <feGaussianBlur in="SourceGraphic" stdDeviation="5.5" result="blur" />
            <feColorMatrix
              in="blur"
              mode="matrix"
              values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 20 -9"
              result="goo"
            />
            <feComposite in="SourceGraphic" in2="goo" operator="atop" />
          </filter>
          {cardLensUrl ? (
            <filter
              id="sl-glass-lens-card"
              x="0%"
              y="0%"
              width="100%"
              height="100%"
              filterUnits="objectBoundingBox"
              colorInterpolationFilters="sRGB"
            >
              <feImage
                href={cardLensUrl}
                preserveAspectRatio="none"
                result="cardLensMap"
              />
              <feDisplacementMap
                in="SourceGraphic"
                in2="cardLensMap"
                scale={14}
                xChannelSelector="R"
                yChannelSelector="G"
              />
            </filter>
          ) : null}
          {railLensUrl ? (
            <filter
              id="sl-glass-lens-rail"
              x="0%"
              y="0%"
              width="100%"
              height="100%"
              filterUnits="objectBoundingBox"
              colorInterpolationFilters="sRGB"
            >
              <feImage
                href={railLensUrl}
                preserveAspectRatio="none"
                result="railLensMap"
              />
              <feDisplacementMap
                in="SourceGraphic"
                in2="railLensMap"
                scale={14}
                xChannelSelector="R"
                yChannelSelector="G"
              />
            </filter>
          ) : null}
        </defs>
      </svg>

      <div
        className="sl-app-stage"
        data-pushback={pushbackKind ? 'true' : undefined}
        data-pushback-kind={pushbackKind}
      >
        <TitleBar
          activeSpace={activeSpace}
          editMode={editMode}
          railOpen={leftRailOpen}
          activeDownloadsCount={activeDownloadsCount}
          selectedCount={selectedCardIds.length}
          mediaActive={mediaActive}
          mediaTitle={mediaTitle}
          onAddWebCard={() => setActiveOverlay('palette')}
          onCreateSpace={() => setActiveOverlay('newSpace')}
          onToggleRail={() => setLeftRailOpen(!leftRailOpen)}
          onToggleEditMode={() => toggleEditMode(keyboardFocusCardId)}
          onOpenPanel={(panel) => setActiveOverlay(panel)}
          onWindowAction={handleWindowAction}
          onCaptionRectChange={handleCaptionRect}
          activeSpacePrivate={activeIsPrivate}
          onNewPrivateSpace={() => {
            const id = addSpace(null, null, true);
            if (id) setActiveSpace(id);
          }}
          onClosePrivateSpace={() => setActiveOverlay('closePrivate')}
          rightSlot={
            <>
              <TitleMediaControl
                webTiles={webTiles}
                cards={cards}
                onToggleMute={(id) => toggleMuteCard(id)}
                onShowCard={(id) => {
                  const sid = spaceIdForCard(spaces, id);
                  if (sid && sid !== activeSpace?.id) setActiveSpace(sid);
                  setKeyboardFocusCard(id);
                }}
              />
              {activeSpace && !activeIsPrivate ? (
                <button
                  type="button"
                  className="sl-titlebar-icon-btn sl-video-switcher-btn"
                  data-active={activeSpace.wallpaper?.kind === 'video' ? 'true' : undefined}
                  aria-label={
                    activeStarVid
                      ? `Cambiar fondo animado (Star-Vids) · ${activeStarVid.name}`
                      : 'Cambiar fondo animado (Star-Vids)'
                  }
                  title={
                    activeStarVid
                      ? `${activeStarVid.name} — Cambiar fondo animado (Star-Vids)`
                      : 'Cambiar fondo animado (Star-Vids)'
                  }
                  onClick={() => cycleSpaceVideoWallpaper(activeSpace.id)}
                >
                  <Film size={15} aria-hidden="true" />
                  <span
                    className="sl-video-switcher-dot"
                    style={{ backgroundColor: activeStarVid?.palette.accent ?? activeSpace.accent }}
                    aria-hidden="true"
                  />
                </button>
              ) : null}
              {!activeIsPrivate ? (
                <button
                  type="button"
                  className="sl-titlebar-icon-btn sl-ai-toggle"
                  data-active={aiOpen ? 'true' : undefined}
                  aria-label="Asistente de IA"
                  aria-pressed={aiOpen}
                  title="Asistente de IA (Claude o Gemini)"
                  onClick={(e) => {
                    recordPanelOrigin('ai', e.currentTarget);
                    setAiOpen((v) => !v);
                  }}
                >
                  <Sparkles size={16} aria-hidden="true" />
                </button>
              ) : null}
            </>
          }
          spaceSwitcher={
            activeSpace ? (
              <TitleSpaceSwitcher
                spaces={sortedSpaces}
                activeSpaceId={activeSpace.id}
                privateSpaceIds={privateSpaceIds}
                onSwitchSpace={(id) => setActiveSpace(id)}
                onCreateSpace={() => setActiveOverlay('newSpace')}
              />
            ) : null
          }
        />

        {activeSpace ? (
          <SpaceBar
            spaces={moveTargets}
            activeSpaceId={activeSpace.id}
            editMode={editMode}
            selectedCardIds={selectedCardIds}
            editGridConfig={{
              editGridStyle: settings.editGridStyle,
              editGridDotSize: settings.editGridDotSize,
              editGridOpacity: settings.editGridOpacity,
              editGridColor: settings.editGridColor,
              editGridWave: settings.editGridWave,
            }}
            accentColor={activeSpace.accent || settings.accent}
            onUpdateEditGrid={(patch) => updateSettings(patch)}
            onExitEditMode={() => setEditMode(false)}
            onGroupSelected={() => {
              groupSelectedCards();
            }}
            onMoveSelectedToSpace={(targetId) => moveSelectedToSpace(targetId)}
            onCloseSelected={() => closeSelectedCards()}
          />
        ) : null}

        <div
          className="sl-app-body"
          style={{
            position: 'relative',
            display: 'flex',
            flex: 1,
            minHeight: 0,
            overflow: 'hidden',
          }}
          onDragOver={handleCanvasDragOver}
          onDrop={handleCanvasDrop}
        >
          <LeftRail
            open={leftRailOpen}
            layout={railLayout}
            cards={cards}
            pinnedCardIds={activeSpace?.pinnedCardIds}
            focusedCardId={keyboardFocusCardId ?? focusedCardId}
            runtimeStates={webTiles}
            onFocusCard={(cardId) => setKeyboardFocusCard(cardId)}
            onTogglePin={(cardId) => togglePinCard(cardId)}
          />

          <main
            aria-label={activeSpace ? `Espacio ${activeSpace.name}` : 'Lienzo Starlight'}
            style={{
              position: 'relative',
              flex: 1,
              minWidth: 0,
              minHeight: 0,
              display: 'flex',
              flexDirection: 'column',
              overflow: 'hidden',
            }}
          >
            {activeSpace ? (
              hasCardsInSpace ? (
                <GridCanvas
                  space={activeSpace}
                  cards={cards}
                  density={settings.density}
                  cardRadius={settings.radius}
                  editMode={editMode}
                  editOriginCardId={editOriginCardId}
                  gridStyle={settings.editGridStyle}
                  gridDotSize={settings.editGridDotSize}
                  gridOpacity={settings.editGridOpacity}
                  gridColor={settings.editGridColor}
                  gridWave={settings.editGridWave}
                  selectedCardIds={selectedCardIds}
                  focusedCardId={focusedCardId}
                  keyboardFocusCardId={keyboardFocusCardId}
                  onLayoutChange={(bp, layout, pushUndo, undoBase) =>
                    setSpaceLayout(activeSpace.id, bp, layout, pushUndo, undoBase)
                  }
                  onEnterEditMode={(originId) => setEditMode(true, originId ?? null)}
                  onExitEditMode={() => setEditMode(false)}
                  onSelectCards={(ids) => setSelectedCards(ids)}
                  onToggleSelectCard={(id, multi) => toggleSelectCard(id, multi)}
                  onKeyboardFocusCard={(id) => setKeyboardFocusCard(id)}
                  onFocusCard={(id) => setFocusedCard(id)}
                  onSendFrame={handleSendFrame}
                  renderCard={renderCard}
                />
              ) : (
                <EmptySpaceState
                  onOpenUrl={(q) => addWebCard(q, { typed: true })}
                  onAddWidget={() => setActiveOverlay('widgets')}
                  onUseTemplate={() => applyTemplateToSpace(activeSpace.id)}
                />
              )
            ) : null}

          </main>

          <AiPanel
            open={aiOpen && !activeIsPrivate}
            onClose={() => setAiOpen(false)}
            onOpenAsCard={(url) => {
              setAiOpen(false);
              addWebCard(url);
            }}
          />
        </div>
      </div>

      {/* In normal browser dev mode (outside WebView2), mount overlay directly so Ctrl+K, Settings, Toasts & Gallery work seamlessly in base.html */}
      {embedOverlay ? <OverlayRoot standalone={false} /> : null}
    </div>
  );
}
