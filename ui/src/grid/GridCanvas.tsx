import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { bottom } from 'react-grid-layout/core';
import type { TileGeometry } from '../types/contracts';
import type {
  Breakpoint,
  Card,
  CardId,
  DensityMode,
  EditGridStyle,
  LayoutItem,
  Space,
} from '../types/model';
import { ConstellationGrid } from './ConstellationGrid';
import { captureRects, playFlip } from './flip';
import {
  computeGridMetrics,
  computeGridPixelHeight,
  itemToPixelRect,
  moveCardInLayout,
  resizeCardInLayout,
  resolveSpaceLayout,
} from './layoutEngine';
import { useGridInteraction } from './useGridInteraction';

export interface GridCardRenderContext {
  card: Card;
  item: LayoutItem;
  cols: number;
  isDragging: boolean;
  isResizing: boolean;
  isLifted: boolean;
  isSelected: boolean;
  isKeyboardFocused: boolean;
  isFullscreenFocus: boolean;
  editMode: boolean;
  registerContentEl: (el: HTMLElement | null) => void;
  onMoveTo: (x: number, y: number) => void;
  onResizeTo: (w: number, h: number) => void;
}

export interface GridCanvasProps {
  space: Space;
  cards: Record<CardId, Card>;
  density: DensityMode;
  cardRadius: number;
  editMode: boolean;
  editOriginCardId: CardId | null;
  gridStyle?: EditGridStyle;
  gridDotSize?: number;
  gridOpacity?: number;
  gridColor?: string;
  gridWave?: boolean;
  selectedCardIds: CardId[];
  focusedCardId: CardId | null;
  keyboardFocusCardId: CardId | null;
  /**
   * `undoBase`: the layout before the gesture started. Previews already wrote
   * intermediate layouts to the store, so the commit must tell the store what
   * Ctrl+Z should restore (A11).
   */
  onLayoutChange: (
    bp: Breakpoint,
    layout: LayoutItem[],
    pushUndo?: boolean,
    undoBase?: LayoutItem[],
  ) => void;
  onEnterEditMode: (originCardId?: CardId | null) => void;
  onExitEditMode: () => void;
  onSelectCards: (ids: CardId[]) => void;
  onToggleSelectCard: (id: CardId, multi: boolean) => void;
  onKeyboardFocusCard: (id: CardId | null) => void;
  onFocusCard: (id: CardId | null) => void;
  onSendFrame?: (tiles: TileGeometry[]) => void;
  renderCard: (ctx: GridCardRenderContext) => React.ReactNode;
}

const FLIP_TRACKING_WINDOW_MS = 260;

export const GridCanvas: React.FC<GridCanvasProps> = ({
  space,
  cards,
  density,
  cardRadius,
  editMode,
  editOriginCardId,
  gridStyle,
  gridDotSize,
  gridOpacity,
  gridColor,
  gridWave,
  selectedCardIds,
  focusedCardId,
  keyboardFocusCardId,
  onLayoutChange,
  onEnterEditMode,
  onExitEditMode,
  onSelectCards,
  onToggleSelectCard,
  onKeyboardFocusCard,
  onFocusCard,
  onSendFrame,
  renderCard,
}) => {
  const scrollContainerRef = useRef<HTMLDivElement | null>(null);
  const gridRef = useRef<HTMLDivElement | null>(null);

  const [containerSize, setContainerSize] = useState<{
    width: number;
    height: number;
  }>(() => ({
    width: typeof window !== 'undefined' ? window.innerWidth : 1280,
    height: typeof window !== 'undefined' ? window.innerHeight : 800,
  }));

  useEffect(() => {
    const el = scrollContainerRef.current;
    if (!el) return;

    const measure = () => {
      const nextW = el.clientWidth;
      const nextH = el.clientHeight;
      if (nextW > 0 || nextH > 0) {
        setContainerSize((prev) =>
          prev.width === nextW && prev.height === nextH
            ? prev
            : { width: nextW || prev.width, height: nextH || prev.height },
        );
      }
    };

    measure();

    if (typeof ResizeObserver !== 'undefined') {
      const observer = new ResizeObserver(() => {
        measure();
      });
      observer.observe(el);
      return () => observer.disconnect();
    }

    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, []);

  const metrics = useMemo(
    () => computeGridMetrics(containerSize.width, density),
    [containerSize.width, density],
  );

  const layout = useMemo(
    () => resolveSpaceLayout(space, metrics.breakpoint, cards),
    [space, metrics.breakpoint, cards],
  );

  // FLIP snapshot refs
  const pendingFlipRectsRef = useRef<Map<string, DOMRect> | null>(null);
  const lastMeasuredRectsRef = useRef<Map<string, DOMRect>>(new Map());
  const prevLayoutSigRef = useRef<string>('');
  const flipEndTimeRef = useRef<number>(0);

  const beforeLayoutMutation = useCallback(() => {
    const gridEl = gridRef.current;
    if (gridEl) {
      pendingFlipRectsRef.current = captureRects(gridEl);
    }
  }, []);

  const {
    activeDrag,
    activeResize,
    marqueeRect,
    liftedCardId,
    announcement,
    handleCanvasPointerDown,
    handleCardPointerDown,
    handleCardClick,
  } = useGridInteraction({
    gridRef,
    scrollContainerRef,
    metrics,
    layout,
    cards,
    editMode,
    selectedCardIds,
    focusedCardId,
    keyboardFocusCardId,
    onLayoutChange,
    onEnterEditMode,
    onExitEditMode,
    onSelectCards,
    onToggleSelectCard,
    onKeyboardFocusCard,
    onFocusCard,
    beforeLayoutMutation,
    // Abort lift/drag/resize when the space or breakpoint changes (L13).
    layoutKey: `${space.id}|${metrics.breakpoint}`,
  });

  const layoutSignature = useMemo(() => {
    return `${space.id}|${metrics.breakpoint}|${layout
      .map((it) => `${it.i}:${it.x},${it.y},${it.w},${it.h}`)
      .join(';')}`;
  }, [space.id, metrics.breakpoint, layout]);

  // Run FLIP animations whenever card grid positions change
  useLayoutEffect(() => {
    const gridEl = gridRef.current;
    if (!gridEl) return;

    const prevSig = prevLayoutSigRef.current;
    const prevSpacePrefix = prevSig.split('|')[0] ?? '';
    const sameSpace = prevSpacePrefix === space.id;

    if (prevSig !== '' && prevSig !== layoutSignature && sameSpace) {
      const prevRects =
        pendingFlipRectsRef.current ?? lastMeasuredRectsRef.current;

      const skipIds = new Set<string>();
      if (activeDrag) {
        for (const id of activeDrag.cardIds) skipIds.add(id);
      }
      if (activeResize) {
        skipIds.add(activeResize.cardId);
      }
      if (focusedCardId) {
        skipIds.add(focusedCardId);
      }

      const nextRects = captureRects(gridEl);
      playFlip(gridEl, prevRects, skipIds);
      lastMeasuredRectsRef.current = nextRects;
      flipEndTimeRef.current = performance.now() + FLIP_TRACKING_WINDOW_MS;
    } else {
      lastMeasuredRectsRef.current = captureRects(gridEl);
    }

    pendingFlipRectsRef.current = null;
    prevLayoutSigRef.current = layoutSignature;
  }, [layoutSignature, space.id, activeDrag, activeResize, focusedCardId]);

  // Keep baseline rects fresh on container resize/density changes
  useEffect(() => {
    const gridEl = gridRef.current;
    if (!gridEl) return;
    lastMeasuredRectsRef.current = captureRects(gridEl);
  }, [metrics]);

  // Tile geometry frame reporter (rAF loop for WebView2 native tiles)
  const contentElsRef = useRef<Map<CardId, HTMLElement>>(new Map());
  const registerCallbacksRef = useRef<
    Map<CardId, (el: HTMLElement | null) => void>
  >(new Map());
  const rafIdRef = useRef<number | null>(null);
  // null (not '') so the very first frame — even an empty one — is sent (C8).
  const lastFrameSigRef = useRef<string | null>(null);

  const frameStateRef = useRef({
    layout,
    cards,
    cardRadius,
    focusedCardId,
    activeDrag,
    activeResize,
    liftedCardId,
    onSendFrame,
  });
  frameStateRef.current = {
    layout,
    cards,
    cardRadius,
    focusedCardId,
    activeDrag,
    activeResize,
    liftedCardId,
    onSendFrame,
  };

  const emitFrameNow = useCallback(() => {
    const {
      layout: curLayout,
      cards: curCards,
      cardRadius: curRadius,
      focusedCardId: curFocusedId,
      activeDrag: curDrag,
      activeResize: curResize,
      liftedCardId: curLiftedId,
      onSendFrame: sendFrame,
    } = frameStateRef.current;

    if (!sendFrame) return;

    const webCardIds = new Set<CardId>();
    for (const item of curLayout) {
      const card = curCards[item.i];
      if (!card) continue;
      if (card.kind === 'web') {
        webCardIds.add(card.id);
      } else if (card.kind === 'group') {
        for (const child of card.childLayout) {
          const childCard = curCards[child.i];
          if (childCard && childCard.kind === 'web') {
            webCardIds.add(childCard.id);
          }
        }
      }
    }

    const viewportW =
      typeof window !== 'undefined' ? window.innerWidth : 1920;
    const viewportH =
      typeof window !== 'undefined' ? window.innerHeight : 1080;

    const tiles: TileGeometry[] = [];
    for (const cardId of webCardIds) {
      const card = curCards[cardId];
      if (!card || card.kind !== 'web') continue;

      const el = contentElsRef.current.get(cardId);
      const isFullscreenFocus = curFocusedId === cardId;
      const isDragging = curDrag?.cardIds.includes(cardId) ?? false;
      const isResizing = curResize?.cardId === cardId;
      const isLifted = curLiftedId === cardId;

      let rect = { x: 0, y: 0, w: 0, h: 0 };
      let inViewport = false;

      if (el) {
        const box = el.getBoundingClientRect();
        rect = {
          x: Math.round(box.left),
          y: Math.round(box.top),
          w: Math.max(0, Math.round(box.width)),
          h: Math.max(0, Math.round(box.height)),
        };
        inViewport =
          rect.w > 1 &&
          rect.h > 1 &&
          box.bottom > 0 &&
          box.top < viewportH &&
          box.right > 0 &&
          box.left < viewportW;
      }

      const visible =
        curFocusedId !== null
          ? isFullscreenFocus && inViewport
          : inViewport;

      // C8: `rect` already carries the live resized size; the host stretches
      // the page to it, so an extra scale would be applied twice (scale²).
      const scale = 1;
      const z = isFullscreenFocus
        ? 100
        : isDragging || isResizing
          ? 50
          : isLifted
            ? 40
            : 10;

      tiles.push({
        id: cardId,
        rect,
        radius: isFullscreenFocus ? 0 : curRadius,
        scale,
        z,
        visible,
        live: !card.suspended,
        resizing: isResizing,
      });
    }

    const sig = tiles
      .map(
        (t) =>
          `${t.id}:${t.rect.x},${t.rect.y},${t.rect.w},${t.rect.h},${t.radius},${t.scale.toFixed(3)},${t.z},${t.visible ? 1 : 0},${t.live ? 1 : 0},${t.resizing ? 1 : 0}`,
      )
      .join('|');

    if (sig !== lastFrameSigRef.current) {
      lastFrameSigRef.current = sig;
      sendFrame(tiles);
    }
  }, []);

  const scheduleFrameReport = useCallback(() => {
    if (!frameStateRef.current.onSendFrame) return;
    if (rafIdRef.current !== null) return;

    const tick = () => {
      rafIdRef.current = null;
      emitFrameNow();

      const { activeDrag: curDrag, activeResize: curResize } =
        frameStateRef.current;
      const inFlipWindow = performance.now() < flipEndTimeRef.current;
      if (curDrag !== null || curResize !== null || inFlipWindow) {
        rafIdRef.current = requestAnimationFrame(tick);
      }
    };

    rafIdRef.current = requestAnimationFrame(tick);
  }, [emitFrameNow]);

  useEffect(() => {
    scheduleFrameReport();
  }, [
    scheduleFrameReport,
    layoutSignature,
    cards,
    cardRadius,
    focusedCardId,
    activeDrag,
    activeResize,
    liftedCardId,
    containerSize,
    editMode,
  ]);

  useEffect(() => {
    const scrollEl = scrollContainerRef.current;
    if (!scrollEl) return;
    const onScroll = () => scheduleFrameReport();
    scrollEl.addEventListener('scroll', onScroll, { passive: true });
    return () => scrollEl.removeEventListener('scroll', onScroll);
  }, [scheduleFrameReport]);

  useEffect(() => {
    return () => {
      if (rafIdRef.current !== null) {
        cancelAnimationFrame(rafIdRef.current);
        rafIdRef.current = null;
      }
      // C8: the grid is going away (e.g. switching to an empty space) — hide all tiles.
      lastFrameSigRef.current = null;
      frameStateRef.current.onSendFrame?.([]);
    };
  }, []);

  useEffect(() => {
    const activeIds = new Set(layout.map((it) => it.i));
    for (const id of registerCallbacksRef.current.keys()) {
      if (!activeIds.has(id) || !cards[id]) {
        registerCallbacksRef.current.delete(id);
        contentElsRef.current.delete(id);
      }
    }
  }, [layout, cards]);

  const getRegisterContentEl = useCallback(
    (cardId: CardId) => {
      let cb = registerCallbacksRef.current.get(cardId);
      if (!cb) {
        cb = (el: HTMLElement | null) => {
          if (el) {
            contentElsRef.current.set(cardId, el);
          } else {
            contentElsRef.current.delete(cardId);
          }
          scheduleFrameReport();
        };
        registerCallbacksRef.current.set(cardId, cb);
      }
      return cb;
    },
    [scheduleFrameReport],
  );

  // Per-card programmatic move/resize helpers
  const handleCardMoveTo = useCallback(
    (cardId: CardId, x: number, y: number) => {
      beforeLayoutMutation();
      const next = moveCardInLayout(layout, cardId, x, y, metrics.cols, {
        cardMap: cards,
      });
      onLayoutChange(metrics.breakpoint, next, true);
    },
    [beforeLayoutMutation, layout, metrics, cards, onLayoutChange],
  );

  const handleCardResizeTo = useCallback(
    (cardId: CardId, w: number, h: number) => {
      beforeLayoutMutation();
      const next = resizeCardInLayout(layout, cardId, w, h, metrics.cols, {
        cardMap: cards,
      });
      onLayoutChange(metrics.breakpoint, next, true);
    },
    [beforeLayoutMutation, layout, metrics, cards, onLayoutChange],
  );

  const constellationOrigin = useMemo(() => {
    if (!editOriginCardId) return null;
    const originItem = layout.find((it) => it.i === editOriginCardId);
    if (!originItem) return null;
    return {
      x: originItem.x + (originItem.w - 1) / 2,
      y: originItem.y + (originItem.h - 1) / 2,
    };
  }, [editOriginCardId, layout]);

  const visibleRowEstimate = Math.ceil(
    containerSize.height / Math.max(1, metrics.cellSize + metrics.gutter),
  );
  const gridRows = Math.max(8, bottom(layout) + 3, visibleRowEstimate + 1);
  const gridMinHeight = computeGridPixelHeight(layout, metrics, gridRows);

  const ghostItems: LayoutItem[] = activeDrag
    ? activeDrag.ghostItems
    : activeResize
      ? [activeResize.ghostItem]
      : [];

  const selectedSet = useMemo(() => new Set(selectedCardIds), [selectedCardIds]);

  return (
    <div
      ref={scrollContainerRef}
      data-grid-scroll="true"
      onPointerDown={handleCanvasPointerDown}
      style={{
        position: 'relative',
        width: '100%',
        height: '100%',
        overflowY: focusedCardId ? 'hidden' : 'auto',
        overflowX: 'hidden',
        overscrollBehavior: 'contain',
      }}
    >
      <div
        ref={gridRef}
        data-grid-canvas="true"
        data-breakpoint={metrics.breakpoint}
        data-edit-mode={editMode ? 'true' : 'false'}
        style={{
          position: 'relative',
          width: metrics.containerWidth,
          minHeight: Math.max(containerSize.height, gridMinHeight + 112),
          margin: '0 auto',
          paddingBottom: 112,
        }}
      >
        <ConstellationGrid
          metrics={metrics}
          rows={gridRows}
          origin={constellationOrigin}
          visible={editMode}
          style={gridStyle}
          dotSize={gridDotSize}
          opacity={gridOpacity}
          color={gridColor}
          waveEnabled={gridWave}
        />

        {/* Drag / resize snap ghost placeholders */}
        {ghostItems.map((ghost) => {
          const rect = itemToPixelRect(ghost, metrics);
          return (
            <div
              key={`ghost-${ghost.i}`}
              aria-hidden="true"
              data-grid-ghost="true"
              style={{
                position: 'absolute',
                left: rect.x,
                top: rect.y,
                width: rect.w,
                height: rect.h,
                borderRadius: `${cardRadius}px`,
                background: 'var(--sl-accent-soft)',
                border: '2px dashed var(--sl-accent)',
                pointerEvents: 'none',
                zIndex: 5,
                transition:
                  'left 120ms var(--sl-motion-ease), top 120ms var(--sl-motion-ease), width 120ms var(--sl-motion-ease), height 120ms var(--sl-motion-ease)',
              }}
            />
          );
        })}

        {/* Cards */}
        {layout.map((item) => {
          const card = cards[item.i];
          if (!card) return null;

          const isFullscreenFocus = focusedCardId === item.i;
          const isDragging = activeDrag?.cardIds.includes(item.i) ?? false;
          const isResizing = activeResize?.cardId === item.i;
          const isLifted = liftedCardId === item.i;
          const isSelected = selectedSet.has(item.i);
          const isKeyboardFocused = keyboardFocusCardId === item.i;

          const baseRect = itemToPixelRect(item, metrics);

          let wrapperStyle: React.CSSProperties;
          if (isFullscreenFocus) {
            const scrollTop = scrollContainerRef.current?.scrollTop ?? 0;
            // The grid is centered inside the scroll container; cover the whole
            // container, not just the grid's width (focus-mode margins).
            const gridOffsetLeft = gridRef.current?.offsetLeft ?? 0;
            wrapperStyle = {
              position: 'absolute',
              top: scrollTop,
              left: -gridOffsetLeft,
              width: containerSize.width || '100%',
              height: containerSize.height || '100%',
              zIndex: 45,
            };
          } else {
            const dragStartRect =
              isDragging && activeDrag
                ? activeDrag.startRects[item.i] ?? baseRect
                : baseRect;
            const width =
              isResizing && activeResize
                ? activeResize.liveWidth
                : isDragging
                  ? dragStartRect.w
                  : baseRect.w;
            const height =
              isResizing && activeResize
                ? activeResize.liveHeight
                : isDragging
                  ? dragStartRect.h
                  : baseRect.h;

            wrapperStyle = {
              position: 'absolute',
              left: isDragging ? dragStartRect.x : baseRect.x,
              top: isDragging ? dragStartRect.y : baseRect.y,
              width,
              height,
              zIndex:
                isDragging || isResizing
                  ? 35
                  : isLifted
                    ? 30
                    : isSelected
                      ? 14
                      : 10,
              transform:
                isDragging && activeDrag
                  ? `translate3d(${activeDrag.deltaX}px, ${activeDrag.deltaY}px, 0)`
                  : undefined,
              willChange: isDragging || isResizing ? 'transform, width, height' : undefined,
              cursor: isDragging ? 'grabbing' : undefined,
            };
          }

          return (
            <div
              key={item.i}
              data-card-id={item.i}
              data-dragging={isDragging ? 'true' : undefined}
              data-resizing={isResizing ? 'true' : undefined}
              data-lifted={isLifted ? 'true' : undefined}
              data-selected={isSelected ? 'true' : undefined}
              onPointerDown={(e) => handleCardPointerDown(item.i, e)}
              onClick={(e) => handleCardClick(item.i, e)}
              style={wrapperStyle}
            >
              {renderCard({
                card,
                item,
                cols: metrics.cols,
                isDragging,
                isResizing,
                isLifted,
                isSelected,
                isKeyboardFocused,
                isFullscreenFocus,
                editMode,
                registerContentEl: getRegisterContentEl(item.i),
                onMoveTo: (x, y) => handleCardMoveTo(item.i, x, y),
                onResizeTo: (w, h) => handleCardResizeTo(item.i, w, h),
              })}
            </div>
          );
        })}

        {/* Marquee selection rectangle */}
        {marqueeRect && (
          <div
            aria-hidden="true"
            data-grid-marquee="true"
            style={{
              position: 'absolute',
              left: marqueeRect.x,
              top: marqueeRect.y,
              width: marqueeRect.w,
              height: marqueeRect.h,
              background: 'var(--sl-accent-soft)',
              border: '1.5px solid var(--sl-accent)',
              borderRadius: 6,
              pointerEvents: 'none',
              zIndex: 40,
            }}
          />
        )}
      </div>

      {/* Screen reader live region for keyboard grid actions */}
      <div role="status" aria-live="assertive" className="sl-sr-only">
        {announcement}
      </div>
    </div>
  );
};
