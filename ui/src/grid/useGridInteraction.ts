import { useCallback, useEffect, useRef, useState } from 'react';
import type { Rect } from '../types/contracts';
import type { Breakpoint, Card, CardId, LayoutItem } from '../types/model';
import {
  getCardMinSize,
  itemToPixelRect,
  moveCardInLayout,
  moveMultipleCards,
  pixelToGridPos,
  pixelToGridSize,
  resizeCardInLayout,
  type GridMetrics,
} from './layoutEngine';

const DRAG_THRESHOLD_PX = 5;
const LONG_PRESS_MS = 450;

export interface ActiveDragState {
  primaryCardId: CardId;
  cardIds: CardId[];
  startRects: Record<CardId, Rect>;
  deltaX: number;
  deltaY: number;
  freePlacement: boolean;
  ghostItems: LayoutItem[];
}

export interface ActiveResizeState {
  cardId: CardId;
  liveWidth: number;
  liveHeight: number;
  scale: number;
  freePlacement: boolean;
  ghostItem: LayoutItem;
}

export interface UseGridInteractionOptions {
  gridRef: React.RefObject<HTMLDivElement | null>;
  scrollContainerRef: React.RefObject<HTMLDivElement | null>;
  metrics: GridMetrics;
  layout: LayoutItem[];
  cards: Record<CardId, Card>;
  editMode: boolean;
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
  beforeLayoutMutation?: () => void;
  /** Identity of the layout being edited (space|breakpoint). Changing it aborts any gesture. */
  layoutKey?: string;
}

export interface GridInteractionResult {
  activeDrag: ActiveDragState | null;
  activeResize: ActiveResizeState | null;
  marqueeRect: Rect | null;
  liftedCardId: CardId | null;
  announcement: string;
  handleCanvasPointerDown: (e: React.PointerEvent<HTMLDivElement>) => void;
  handleCardPointerDown: (
    cardId: CardId,
    e: React.PointerEvent<HTMLDivElement>,
  ) => void;
  handleCardClick: (
    cardId: CardId,
    e: React.MouseEvent<HTMLDivElement>,
  ) => void;
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  if (target.isContentEditable) return true;
  if (target.closest('[contenteditable="true"]')) return true;
  return false;
}

function isInsideDialog(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.closest('[role="dialog"], [role="alertdialog"], [role="menu"]') !== null;
}

function getCardLabel(cards: Record<CardId, Card>, cardId: CardId): string {
  const card = cards[cardId];
  if (!card) return cardId;
  if (card.title && card.title.trim()) return card.title.trim();
  if (card.kind === 'web') return card.url;
  return card.id;
}

function layoutsEqual(a: LayoutItem[], b: LayoutItem[]): boolean {
  if (a.length !== b.length) return false;
  const mapA = new Map<CardId, LayoutItem>();
  for (const item of a) mapA.set(item.i, item);
  for (const item of b) {
    const other = mapA.get(item.i);
    if (
      !other ||
      other.x !== item.x ||
      other.y !== item.y ||
      other.w !== item.w ||
      other.h !== item.h
    ) {
      return false;
    }
  }
  return true;
}

function rectsIntersect(a: Rect, b: Rect): boolean {
  return (
    a.x < b.x + b.w &&
    a.x + a.w > b.x &&
    a.y < b.y + b.h &&
    a.y + a.h > b.y
  );
}

function findSpatialNeighbor(
  layout: LayoutItem[],
  currentId: CardId | null,
  direction: 'left' | 'right' | 'up' | 'down',
): CardId | null {
  if (layout.length === 0) return null;

  const sorted = [...layout].sort((a, b) => a.y - b.y || a.x - b.x);
  if (!currentId) {
    return sorted[0]?.i ?? null;
  }

  const current = layout.find((it) => it.i === currentId);
  if (!current) {
    return sorted[0]?.i ?? null;
  }

  const cx = current.x + current.w / 2;
  const cy = current.y + current.h / 2;

  let bestId: CardId | null = null;
  let bestScore = Infinity;

  for (const candidate of layout) {
    if (candidate.i === current.i) continue;
    const nx = candidate.x + candidate.w / 2;
    const ny = candidate.y + candidate.h / 2;
    const dx = nx - cx;
    const dy = ny - cy;

    let primary = 0;
    let secondary = 0;

    if (direction === 'right') {
      if (dx <= 0.01) continue;
      primary = dx;
      secondary = Math.abs(dy);
    } else if (direction === 'left') {
      if (dx >= -0.01) continue;
      primary = -dx;
      secondary = Math.abs(dy);
    } else if (direction === 'down') {
      if (dy <= 0.01) continue;
      primary = dy;
      secondary = Math.abs(dx);
    } else {
      if (dy >= -0.01) continue;
      primary = -dy;
      secondary = Math.abs(dx);
    }

    const score = primary + secondary * 2.5;
    if (score < bestScore) {
      bestScore = score;
      bestId = candidate.i;
    }
  }

  return bestId ?? currentId;
}

export function useGridInteraction(
  options: UseGridInteractionOptions,
): GridInteractionResult {
  const [activeDrag, setActiveDrag] = useState<ActiveDragState | null>(null);
  const [activeResize, setActiveResize] = useState<ActiveResizeState | null>(
    null,
  );
  const [marqueeRect, setMarqueeRect] = useState<Rect | null>(null);
  const [liftedCardId, setLiftedCardId] = useState<CardId | null>(null);
  const [announcement, setAnnouncement] = useState<string>('');

  const latestRef = useRef(options);
  latestRef.current = options;

  const liftStartLayoutRef = useRef<LayoutItem[] | null>(null);
  const suppressNextClickRef = useRef<boolean>(false);
  const cleanupPointerRef = useRef<(() => void) | null>(null);

  // Cancel keyboard lift if edit mode exits externally
  useEffect(() => {
    if (!options.editMode && liftedCardId !== null) {
      setLiftedCardId(null);
      liftStartLayoutRef.current = null;
    }
  }, [options.editMode, liftedCardId]);

  // L13: switching space or breakpoint mid-gesture must not write the old
  // layout into the new space/breakpoint — abort everything without committing.
  const layoutKeyRef = useRef(options.layoutKey);
  useEffect(() => {
    if (layoutKeyRef.current === options.layoutKey) return;
    layoutKeyRef.current = options.layoutKey;
    cleanupPointerRef.current?.();
    cleanupPointerRef.current = null;
    setActiveDrag(null);
    setActiveResize(null);
    setMarqueeRect(null);
    setLiftedCardId(null);
    liftStartLayoutRef.current = null;
  }, [options.layoutKey]);

  // Cleanup any in-flight pointer listeners on unmount
  useEffect(() => {
    return () => {
      cleanupPointerRef.current?.();
      cleanupPointerRef.current = null;
    };
  }, []);

  const announce = useCallback((msg: string) => {
    // Clear then set if identical text repeats so screen readers re-announce
    setAnnouncement((prev) => (prev === msg ? `${msg} ` : msg));
  }, []);

  const startDragSession = useCallback(
    (cardId: CardId, e: React.PointerEvent<HTMLDivElement>) => {
      cleanupPointerRef.current?.();

      const {
        layout: startLayout,
        metrics,
        cards,
        selectedCardIds,
        scrollContainerRef,
      } = latestRef.current;

      const primaryStartItem = startLayout.find((it) => it.i === cardId);
      if (!primaryStartItem) return;

      const movingIds =
        selectedCardIds.includes(cardId) && selectedCardIds.length > 1
          ? selectedCardIds.filter((id) =>
              startLayout.some((it) => it.i === id),
            )
          : [cardId];

      const primaryStartRect = itemToPixelRect(primaryStartItem, metrics);
      const startRects: Record<CardId, Rect> = {};
      for (const id of movingIds) {
        const it = startLayout.find((item) => item.i === id);
        if (it) {
          startRects[id] = itemToPixelRect(it, metrics);
        }
      }
      const startClientX = e.clientX;
      const startClientY = e.clientY;
      const startScrollLeft = scrollContainerRef.current?.scrollLeft ?? 0;
      const startScrollTop = scrollContainerRef.current?.scrollTop ?? 0;

      const startKey = latestRef.current.layoutKey;
      let activated = false;
      let freePlacement = e.altKey;
      let lastClientX = e.clientX;
      let lastClientY = e.clientY;
      let lastGridX = primaryStartItem.x;
      let lastGridY = primaryStartItem.y;
      let lastAlt = freePlacement;
      let latestLayout = startLayout;

      const applyDragUpdate = (
        clientX: number,
        clientY: number,
        altKey: boolean,
        forceEval = false,
      ) => {
        const cur = latestRef.current;
        if (cur.layoutKey !== startKey) {
          cleanup();
          return;
        }
        const scrollLeft = cur.scrollContainerRef.current?.scrollLeft ?? 0;
        const scrollTop = cur.scrollContainerRef.current?.scrollTop ?? 0;
        const dx = clientX - startClientX + (scrollLeft - startScrollLeft);
        const dy = clientY - startClientY + (scrollTop - startScrollTop);

        if (!activated) {
          if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) {
            return;
          }
          activated = true;
          suppressNextClickRef.current = true;
        }

        freePlacement = altKey;

        const targetPixelX = primaryStartRect.x + dx;
        const targetPixelY = primaryStartRect.y + dy;
        const { x: targetX, y: targetY } = pixelToGridPos(
          targetPixelX,
          targetPixelY,
          cur.metrics,
          primaryStartItem.w,
          primaryStartItem.h,
        );

        const cellDeltaX = targetX - primaryStartItem.x;
        const cellDeltaY = targetY - primaryStartItem.y;

        if (
          forceEval ||
          targetX !== lastGridX ||
          targetY !== lastGridY ||
          altKey !== lastAlt
        ) {
          lastGridX = targetX;
          lastGridY = targetY;
          lastAlt = altKey;

          const nextLayout =
            movingIds.length > 1
              ? moveMultipleCards(
                  startLayout,
                  movingIds,
                  cellDeltaX,
                  cellDeltaY,
                  cur.metrics.cols,
                  { freePlacement: altKey, cardMap: cards },
                )
              : moveCardInLayout(
                  startLayout,
                  cardId,
                  targetX,
                  targetY,
                  cur.metrics.cols,
                  { freePlacement: altKey, cardMap: cards },
                );

          latestLayout = nextLayout;
          cur.beforeLayoutMutation?.();
          cur.onLayoutChange(cur.metrics.breakpoint, nextLayout, false);
        }

        const ghostItems = movingIds
          .map((id) => latestLayout.find((it) => it.i === id))
          .filter((it): it is LayoutItem => it !== undefined);

        setActiveDrag({
          primaryCardId: cardId,
          cardIds: movingIds,
          startRects,
          deltaX: dx,
          deltaY: dy,
          freePlacement,
          ghostItems,
        });
      };

      const finish = (cancelled: boolean) => {
        cleanup();
        const cur = latestRef.current;
        if (activated && cur.layoutKey !== startKey) {
          setActiveDrag(null);
          return;
        }
        if (activated) {
          setActiveDrag(null);
          if (cancelled) {
            cur.beforeLayoutMutation?.();
            cur.onLayoutChange(cur.metrics.breakpoint, startLayout, false);
          } else if (!layoutsEqual(startLayout, latestLayout)) {
            cur.onLayoutChange(cur.metrics.breakpoint, latestLayout, true, startLayout);
          }
        }
      };

      const onPointerMove = (ev: PointerEvent) => {
        lastClientX = ev.clientX;
        lastClientY = ev.clientY;
        applyDragUpdate(ev.clientX, ev.clientY, ev.altKey);
      };

      const onPointerUp = () => finish(false);
      const onPointerCancel = () => finish(true);

      const onKeyDown = (ev: KeyboardEvent) => {
        if (ev.key === 'Escape') {
          ev.preventDefault();
          finish(true);
        } else if (ev.key === 'Alt') {
          // Stop Windows from activating the menu bar / stealing focus.
          ev.preventDefault();
          if (activated) applyDragUpdate(lastClientX, lastClientY, true, true);
        }
      };

      const onKeyUp = (ev: KeyboardEvent) => {
        if (ev.key === 'Alt') {
          ev.preventDefault();
          if (activated) applyDragUpdate(lastClientX, lastClientY, false, true);
        }
      };

      const cleanup = () => {
        window.removeEventListener('pointermove', onPointerMove);
        window.removeEventListener('pointerup', onPointerUp);
        window.removeEventListener('pointercancel', onPointerCancel);
        window.removeEventListener('keydown', onKeyDown, true);
        window.removeEventListener('keyup', onKeyUp, true);
        if (cleanupPointerRef.current === cleanup) {
          cleanupPointerRef.current = null;
        }
      };

      cleanupPointerRef.current = cleanup;
      window.addEventListener('pointermove', onPointerMove);
      window.addEventListener('pointerup', onPointerUp);
      window.addEventListener('pointercancel', onPointerCancel);
      window.addEventListener('keydown', onKeyDown, true);
      window.addEventListener('keyup', onKeyUp, true);
    },
    [],
  );

  const startResizeSession = useCallback(
    (cardId: CardId, e: React.PointerEvent<HTMLDivElement>) => {
      cleanupPointerRef.current?.();

      const {
        layout: startLayout,
        metrics,
        cards,
        scrollContainerRef,
      } = latestRef.current;

      const startItem = startLayout.find((it) => it.i === cardId);
      if (!startItem) return;

      const startRect = itemToPixelRect(startItem, metrics);
      const { minW, minH } = getCardMinSize(cards[cardId], metrics.cols);
      const maxW = Math.max(minW, metrics.cols - startItem.x);
      const minPixelW =
        minW * metrics.cellSize + Math.max(0, minW - 1) * metrics.gutter;
      const maxPixelW =
        maxW * metrics.cellSize + Math.max(0, maxW - 1) * metrics.gutter;
      const minPixelH =
        minH * metrics.cellSize + Math.max(0, minH - 1) * metrics.gutter;

      const startClientX = e.clientX;
      const startClientY = e.clientY;
      const startScrollLeft = scrollContainerRef.current?.scrollLeft ?? 0;
      const startScrollTop = scrollContainerRef.current?.scrollTop ?? 0;

      const startKey = latestRef.current.layoutKey;
      let activated = false;
      let lastClientX = e.clientX;
      let lastClientY = e.clientY;
      let lastW = startItem.w;
      let lastH = startItem.h;
      let lastAlt = e.altKey;
      let latestLayout = startLayout;

      const applyResizeUpdate = (
        clientX: number,
        clientY: number,
        altKey: boolean,
        forceEval = false,
      ) => {
        const cur = latestRef.current;
        if (cur.layoutKey !== startKey) {
          cleanup();
          return;
        }
        const scrollLeft = cur.scrollContainerRef.current?.scrollLeft ?? 0;
        const scrollTop = cur.scrollContainerRef.current?.scrollTop ?? 0;
        const dx = clientX - startClientX + (scrollLeft - startScrollLeft);
        const dy = clientY - startClientY + (scrollTop - startScrollTop);

        if (!activated) {
          if (Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) {
            return;
          }
          activated = true;
          suppressNextClickRef.current = true;
        }

        const liveWidth = Math.max(
          minPixelW,
          Math.min(maxPixelW, startRect.w + dx),
        );
        const liveHeight = Math.max(minPixelH, startRect.h + dy);
        const scale = startRect.w > 0 ? liveWidth / startRect.w : 1;

        const snapped = pixelToGridSize(
          liveWidth,
          liveHeight,
          cur.metrics,
          startItem.x,
          startItem.y,
        );
        const targetW = Math.max(minW, Math.min(maxW, snapped.w));
        const targetH = Math.max(minH, snapped.h);

        if (
          forceEval ||
          targetW !== lastW ||
          targetH !== lastH ||
          altKey !== lastAlt
        ) {
          lastW = targetW;
          lastH = targetH;
          lastAlt = altKey;

          const nextLayout = resizeCardInLayout(
            startLayout,
            cardId,
            targetW,
            targetH,
            cur.metrics.cols,
            { freePlacement: altKey, cardMap: cards },
          );
          latestLayout = nextLayout;
          cur.beforeLayoutMutation?.();
          cur.onLayoutChange(cur.metrics.breakpoint, nextLayout, false);
        }

        const ghostItem = latestLayout.find((it) => it.i === cardId) ?? {
          ...startItem,
          w: targetW,
          h: targetH,
        };

        setActiveResize({
          cardId,
          liveWidth,
          liveHeight,
          scale,
          freePlacement: altKey,
          ghostItem,
        });
      };

      const finish = (cancelled: boolean) => {
        cleanup();
        const cur = latestRef.current;
        if (activated && cur.layoutKey !== startKey) {
          setActiveResize(null);
          return;
        }
        if (activated) {
          setActiveResize(null);
          if (cancelled) {
            cur.beforeLayoutMutation?.();
            cur.onLayoutChange(cur.metrics.breakpoint, startLayout, false);
          } else if (!layoutsEqual(startLayout, latestLayout)) {
            cur.onLayoutChange(cur.metrics.breakpoint, latestLayout, true, startLayout);
          }
        }
      };

      const onPointerMove = (ev: PointerEvent) => {
        lastClientX = ev.clientX;
        lastClientY = ev.clientY;
        applyResizeUpdate(ev.clientX, ev.clientY, ev.altKey);
      };

      const onPointerUp = () => finish(false);
      const onPointerCancel = () => finish(true);

      const onKeyDown = (ev: KeyboardEvent) => {
        if (ev.key === 'Escape') {
          ev.preventDefault();
          finish(true);
        } else if (ev.key === 'Alt') {
          ev.preventDefault();
          if (activated) applyResizeUpdate(lastClientX, lastClientY, true, true);
        }
      };

      const onKeyUp = (ev: KeyboardEvent) => {
        if (ev.key === 'Alt') {
          ev.preventDefault();
          if (activated) applyResizeUpdate(lastClientX, lastClientY, false, true);
        }
      };

      const cleanup = () => {
        window.removeEventListener('pointermove', onPointerMove);
        window.removeEventListener('pointerup', onPointerUp);
        window.removeEventListener('pointercancel', onPointerCancel);
        window.removeEventListener('keydown', onKeyDown, true);
        window.removeEventListener('keyup', onKeyUp, true);
        if (cleanupPointerRef.current === cleanup) {
          cleanupPointerRef.current = null;
        }
      };

      cleanupPointerRef.current = cleanup;
      window.addEventListener('pointermove', onPointerMove);
      window.addEventListener('pointerup', onPointerUp);
      window.addEventListener('pointercancel', onPointerCancel);
      window.addEventListener('keydown', onKeyDown, true);
      window.addEventListener('keyup', onKeyUp, true);
    },
    [],
  );

  const handleCardPointerDown = useCallback(
    (cardId: CardId, e: React.PointerEvent<HTMLDivElement>) => {
      if (e.button !== 0) return;

      const target = e.target instanceof HTMLElement ? e.target : null;
      if (!target) return;

      if (target.closest('[data-resize-handle]')) {
        e.stopPropagation();
        e.preventDefault();
        startResizeSession(cardId, e);
        return;
      }

      if (target.closest('[data-drag-handle]')) {
        e.stopPropagation();
        e.preventDefault();
        startDragSession(cardId, e);
      }
    },
    [startDragSession, startResizeSession],
  );

  const handleCardClick = useCallback(
    (cardId: CardId, e: React.MouseEvent<HTMLDivElement>) => {
      if (suppressNextClickRef.current) {
        suppressNextClickRef.current = false;
        return;
      }

      const cur = latestRef.current;
      cur.onKeyboardFocusCard(cardId);

      if (e.ctrlKey || e.metaKey) {
        e.stopPropagation();
        cur.onToggleSelectCard(cardId, true);
        return;
      }

      if (e.shiftKey) {
        e.stopPropagation();
        if (cur.selectedCardIds.includes(cardId)) {
          cur.onSelectCards(cur.selectedCardIds);
        } else {
          cur.onSelectCards([...cur.selectedCardIds, cardId]);
        }
        return;
      }

      if (cur.editMode) {
        cur.onToggleSelectCard(cardId, false);
      }
    },
    [],
  );

  const handleCanvasPointerDown = useCallback(
    (e: React.PointerEvent<HTMLDivElement>) => {
      if (e.button !== 0) return;

      const target = e.target instanceof HTMLElement ? e.target : null;
      if (target && target.closest('[data-card-id]')) {
        return;
      }

      cleanupPointerRef.current?.();
      const cur = latestRef.current;

      // Mode A: Not in edit mode -> long-press 450ms on empty background enters edit mode
      if (!cur.editMode) {
        const startX = e.clientX;
        const startY = e.clientY;
        let fired = false;

        const timer = setTimeout(() => {
          fired = true;
          cleanup();
          latestRef.current.onEnterEditMode(null);
          announce('Modo edición activado');
        }, LONG_PRESS_MS);

        const onMove = (ev: PointerEvent) => {
          if (Math.hypot(ev.clientX - startX, ev.clientY - startY) >= DRAG_THRESHOLD_PX) {
            cleanup();
          }
        };

        const onEnd = () => {
          if (!fired) cleanup();
        };

        const cleanup = () => {
          clearTimeout(timer);
          window.removeEventListener('pointermove', onMove);
          window.removeEventListener('pointerup', onEnd);
          window.removeEventListener('pointercancel', onEnd);
          if (cleanupPointerRef.current === cleanup) {
            cleanupPointerRef.current = null;
          }
        };

        cleanupPointerRef.current = cleanup;
        window.addEventListener('pointermove', onMove);
        window.addEventListener('pointerup', onEnd);
        window.addEventListener('pointercancel', onEnd);
        return;
      }

      // Mode B: In edit mode -> drag on empty background draws marquee selection
      const gridEl = cur.gridRef.current;
      if (!gridEl) return;

      const gridBounds = gridEl.getBoundingClientRect();
      const startLocalX = e.clientX - gridBounds.left;
      const startLocalY = e.clientY - gridBounds.top;
      const startClientX = e.clientX;
      const startClientY = e.clientY;
      let marqueeActive = false;

      const onMove = (ev: PointerEvent) => {
        const dx = ev.clientX - startClientX;
        const dy = ev.clientY - startClientY;
        if (!marqueeActive && Math.hypot(dx, dy) < DRAG_THRESHOLD_PX) {
          return;
        }
        marqueeActive = true;

        const latestCur = latestRef.current;
        const el = latestCur.gridRef.current;
        if (!el) return;
        const rect = el.getBoundingClientRect();
        const curX = ev.clientX - rect.left;
        const curY = ev.clientY - rect.top;

        const box: Rect = {
          x: Math.min(startLocalX, curX),
          y: Math.min(startLocalY, curY),
          w: Math.abs(curX - startLocalX),
          h: Math.abs(curY - startLocalY),
        };
        setMarqueeRect(box);

        const selected: CardId[] = [];
        for (const item of latestCur.layout) {
          const itemRect = itemToPixelRect(item, latestCur.metrics);
          if (rectsIntersect(box, itemRect)) {
            selected.push(item.i);
          }
        }
        latestCur.onSelectCards(selected);
      };

      const finishMarquee = () => {
        cleanup();
        if (marqueeActive) {
          setMarqueeRect(null);
        } else {
          // Plain click on empty background clears selection & drops lifted card
          latestRef.current.onSelectCards([]);
          setLiftedCardId(null);
          liftStartLayoutRef.current = null;
        }
      };

      const cleanup = () => {
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', finishMarquee);
        window.removeEventListener('pointercancel', finishMarquee);
        if (cleanupPointerRef.current === cleanup) {
          cleanupPointerRef.current = null;
        }
      };

      cleanupPointerRef.current = cleanup;
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', finishMarquee);
      window.addEventListener('pointercancel', finishMarquee);
    },
    [announce],
  );

  // Keyboard navigation + Space lift/move/resize/drop/cancel
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (isEditableElement(e.target) || isInsideDialog(e.target)) {
        return;
      }
      if (e.ctrlKey || e.metaKey) {
        return;
      }

      const cur = latestRef.current;
      const { layout, metrics, cards, editMode, focusedCardId, keyboardFocusCardId } = cur;

      // 1. Lifted card controls in edit mode
      if (editMode && liftedCardId !== null) {
        const liftedItem = layout.find((it) => it.i === liftedCardId);
        if (!liftedItem) {
          setLiftedCardId(null);
          liftStartLayoutRef.current = null;
          return;
        }

        const label = getCardLabel(cards, liftedCardId);

        if (e.key === 'Escape') {
          e.preventDefault();
          const original = liftStartLayoutRef.current;
          setLiftedCardId(null);
          liftStartLayoutRef.current = null;
          if (original) {
            cur.beforeLayoutMutation?.();
            cur.onLayoutChange(metrics.breakpoint, original, false);
          }
          announce('Movimiento cancelado');
          return;
        }

        if (e.key === ' ' || e.key === 'Enter') {
          e.preventDefault();
          const original = liftStartLayoutRef.current;
          setLiftedCardId(null);
          liftStartLayoutRef.current = null;
          if (original && !layoutsEqual(original, layout)) {
            cur.onLayoutChange(metrics.breakpoint, layout, true, original);
          }
          announce(
            `Tarjeta ${label} colocada en columna ${liftedItem.x + 1}, fila ${liftedItem.y + 1}`,
          );
          return;
        }

        if (
          e.key === 'ArrowLeft' ||
          e.key === 'ArrowRight' ||
          e.key === 'ArrowUp' ||
          e.key === 'ArrowDown'
        ) {
          e.preventDefault();
          const dx =
            e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
          const dy =
            e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;

          if (e.shiftKey) {
            const nextLayout = resizeCardInLayout(
              layout,
              liftedCardId,
              liftedItem.w + dx,
              liftedItem.h + dy,
              metrics.cols,
              { freePlacement: e.altKey, cardMap: cards },
            );
            const resized =
              nextLayout.find((it) => it.i === liftedCardId) ?? liftedItem;
            cur.beforeLayoutMutation?.();
            cur.onLayoutChange(metrics.breakpoint, nextLayout, false);
            announce(`Tamaño ${resized.w} por ${resized.h}`);
          } else {
            const nextLayout = moveCardInLayout(
              layout,
              liftedCardId,
              liftedItem.x + dx,
              liftedItem.y + dy,
              metrics.cols,
              { freePlacement: e.altKey, cardMap: cards },
            );
            const moved =
              nextLayout.find((it) => it.i === liftedCardId) ?? liftedItem;
            cur.beforeLayoutMutation?.();
            cur.onLayoutChange(metrics.breakpoint, nextLayout, false);
            announce(`Movida a columna ${moved.x + 1}, fila ${moved.y + 1}`);
          }
          return;
        }
        return;
      }

      // 2. Escape handling when not lifted
      if (e.key === 'Escape') {
        if (focusedCardId !== null) {
          e.preventDefault();
          cur.onFocusCard(null);
          announce('Modo enfoque desactivado');
          return;
        }
        if (editMode) {
          e.preventDefault();
          cur.onExitEditMode();
          announce('Modo edición desactivado');
          return;
        }
        return;
      }

      // 3. Spatial arrow navigation between cards
      if (
        !e.shiftKey &&
        !e.altKey &&
        (e.key === 'ArrowLeft' ||
          e.key === 'ArrowRight' ||
          e.key === 'ArrowUp' ||
          e.key === 'ArrowDown')
      ) {
        if (layout.length === 0 || focusedCardId !== null) return;
        e.preventDefault();
        const dir =
          e.key === 'ArrowLeft'
            ? 'left'
            : e.key === 'ArrowRight'
              ? 'right'
              : e.key === 'ArrowUp'
                ? 'up'
                : 'down';
        const nextId = findSpatialNeighbor(layout, keyboardFocusCardId, dir);
        if (nextId) {
          cur.onKeyboardFocusCard(nextId);
          const item = layout.find((it) => it.i === nextId);
          const label = getCardLabel(cards, nextId);
          if (item) {
            announce(
              `Tarjeta ${label} en columna ${item.x + 1}, fila ${item.y + 1}`,
            );
          }
        }
        return;
      }

      // 4. Space in edit mode lifts focused card
      if (editMode && e.key === ' ') {
        const targetId = keyboardFocusCardId ?? layout[0]?.i ?? null;
        if (!targetId) return;
        const item = layout.find((it) => it.i === targetId);
        if (!item) return;

        e.preventDefault();
        cur.onKeyboardFocusCard(targetId);
        liftStartLayoutRef.current = layout.map((it) => ({ ...it }));
        setLiftedCardId(targetId);
        const label = getCardLabel(cards, targetId);
        announce(
          `Tarjeta ${label} levantada en columna ${item.x + 1}, fila ${item.y + 1}. Usa flechas para mover, Shift y flechas para redimensionar, Espacio para soltar, Escape para cancelar.`,
        );
        return;
      }

      // 5. Enter outside edit mode focuses web card
      if (!editMode && e.key === 'Enter' && focusedCardId === null) {
        if (!keyboardFocusCardId) return;
        const card = cards[keyboardFocusCardId];
        if (card && card.kind === 'web') {
          e.preventDefault();
          cur.onFocusCard(keyboardFocusCardId);
          announce(`Enfoque en ${getCardLabel(cards, keyboardFocusCardId)}`);
        }
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [liftedCardId, announce]);

  return {
    activeDrag,
    activeResize,
    marqueeRect,
    liftedCardId,
    announcement,
    handleCanvasPointerDown,
    handleCardPointerDown,
    handleCardClick,
  };
}
