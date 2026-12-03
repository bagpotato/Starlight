import {
  bottom,
  calcGridItemPosition,
  calcWH,
  calcXY,
  cloneLayout,
  collides,
  getAllCollisions,
  sortLayoutItemsByRowCol,
  type PositionParams,
} from 'react-grid-layout/core';
import { DENSITY_GUTTERS } from '../theme/applyTheme';
import type { Rect } from '../types/contracts';
import type {
  Breakpoint,
  Card,
  CardId,
  DensityMode,
  LayoutItem,
  Space,
} from '../types/model';

export const BREAKPOINT_COLS: Record<Breakpoint, number> = {
  xl: 12,
  lg: 8,
  md: 6,
  sm: 4,
};

export const BREAKPOINT_ORDER: readonly Breakpoint[] = ['xl', 'lg', 'md', 'sm'];

export function getBreakpointForWidth(width: number): Breakpoint {
  if (width >= 1440) return 'xl';
  if (width >= 1024) return 'lg';
  if (width >= 768) return 'md';
  return 'sm';
}

export interface GridMetrics {
  breakpoint: Breakpoint;
  cols: number;
  gutter: number;
  cellSize: number;
  containerPadding: number;
  containerWidth: number;
}

export interface LayoutMoveOptions {
  freePlacement?: boolean;
  cardMap?: Record<CardId, Card>;
}

const MIN_CELL_SIZE = 56;

export function computeGridMetrics(
  containerWidth: number,
  density: DensityMode,
): GridMetrics {
  const safeWidth =
    Number.isFinite(containerWidth) && containerWidth > 0 ? containerWidth : 1280;
  const breakpoint = getBreakpointForWidth(safeWidth);
  const cols = BREAKPOINT_COLS[breakpoint];
  const gutter = DENSITY_GUTTERS[density] ?? 16;
  const containerPadding =
    density === 'compact' ? 16 : density === 'spacious' ? 28 : 24;

  const usableWidth = Math.max(0, safeWidth - containerPadding * 2);
  const rawCell = Math.floor((usableWidth - gutter * (cols - 1)) / cols);
  const cellSize = Math.max(MIN_CELL_SIZE, rawCell);

  return {
    breakpoint,
    cols,
    gutter,
    cellSize,
    containerPadding,
    containerWidth:
      cols * cellSize + gutter * (cols - 1) + containerPadding * 2,
  };
}

function toPositionParams(metrics: GridMetrics): PositionParams {
  return {
    margin: [metrics.gutter, metrics.gutter],
    containerPadding: [metrics.containerPadding, metrics.containerPadding],
    containerWidth: metrics.containerWidth,
    cols: metrics.cols,
    rowHeight: metrics.cellSize,
    maxRows: Infinity,
  };
}

export function itemToPixelRect(item: LayoutItem, metrics: GridMetrics): Rect {
  const pos = calcGridItemPosition(
    toPositionParams(metrics),
    item.x,
    item.y,
    item.w,
    item.h,
  );
  return {
    x: pos.left,
    y: pos.top,
    w: pos.width,
    h: pos.height,
  };
}

export function pixelToGridPos(
  px: number,
  py: number,
  metrics: GridMetrics,
  w = 1,
  h = 1,
): { x: number; y: number } {
  const safeW = Math.max(1, Math.min(metrics.cols, Math.round(w)));
  const safeH = Math.max(1, Math.round(h));
  const { x, y } = calcXY(toPositionParams(metrics), py, px, safeW, safeH);
  return {
    x: Math.max(0, Math.min(metrics.cols - safeW, x)),
    y: Math.max(0, y),
  };
}

export function pixelToGridSize(
  pw: number,
  ph: number,
  metrics: GridMetrics,
  x = 0,
  y = 0,
): { w: number; h: number } {
  const safeX = Math.max(0, Math.min(metrics.cols - 1, Math.round(x)));
  const safeY = Math.max(0, Math.round(y));
  const { w, h } = calcWH(
    toPositionParams(metrics),
    Math.max(metrics.cellSize, pw),
    Math.max(metrics.cellSize, ph),
    safeX,
    safeY,
    'se',
  );
  return {
    w: Math.max(1, Math.min(metrics.cols - safeX, w)),
    h: Math.max(1, h),
  };
}

export function computeGridRows(layout: LayoutItem[], minRows = 6): number {
  return Math.max(minRows, bottom(layout));
}

export function computeGridPixelHeight(
  layout: LayoutItem[],
  metrics: GridMetrics,
  minRows = 6,
): number {
  const rows = computeGridRows(layout, minRows);
  return (
    metrics.containerPadding * 2 +
    rows * metrics.cellSize +
    Math.max(0, rows - 1) * metrics.gutter
  );
}

export function getCardMinSize(
  card?: Card,
  cols?: number,
  isPillMode?: boolean,
): { minW: number; minH: number } {
  const compactPill =
    isPillMode === true ||
    (card?.kind === 'widget' &&
      card.instanceSettings['compactPill'] === true);

  let minW: number;
  let minH: number;

  if (compactPill) {
    minW = 2;
    minH = 1;
  } else if (!card) {
    minW = 1;
    minH = 1;
  } else if (card.kind === 'web') {
    minW = 3;
    minH = 3;
  } else if (card.kind === 'group') {
    minW = 4;
    minH = 3;
  } else {
    minW = 2;
    minH = 2;
  }

  if (cols !== undefined && Number.isFinite(cols)) {
    const safeCols = Math.max(1, Math.floor(cols));
    minW = Math.min(minW, safeCols);
  }

  return { minW, minH };
}

export function getCardDefaultSize(
  kind: Card['kind'],
  cols: number,
): { w: number; h: number } {
  const safeCols = Math.max(1, Math.floor(cols));
  if (kind === 'web') {
    return { w: Math.min(6, safeCols), h: 4 };
  }
  if (kind === 'group') {
    return { w: Math.min(6, safeCols), h: 3 };
  }
  return { w: Math.min(3, safeCols), h: 2 };
}

function toPlainItem(item: {
  i: string;
  x: number;
  y: number;
  w: number;
  h: number;
}): LayoutItem {
  return {
    i: item.i,
    x: item.x,
    y: item.y,
    w: item.w,
    h: item.h,
  };
}

function normalizeItem(
  item: LayoutItem,
  cols: number,
  cardMap?: Record<CardId, Card>,
): LayoutItem {
  const safeCols = Math.max(1, Math.floor(cols));
  const { minW, minH } = getCardMinSize(cardMap?.[item.i], safeCols);
  const rawW = Number.isFinite(item.w) ? Math.round(item.w) : minW;
  const rawH = Number.isFinite(item.h) ? Math.round(item.h) : minH;
  const w = Math.max(minW, Math.min(safeCols, rawW));
  const h = Math.max(minH, rawH);

  const rawX = Number.isFinite(item.x) ? Math.round(item.x) : 0;
  const rawY = Number.isFinite(item.y) ? Math.round(item.y) : 0;
  const x = Math.max(0, Math.min(safeCols - w, rawX));
  const y = Math.max(0, rawY);

  return { i: item.i, x, y, w, h };
}

export function normalizeLayout(
  layout: LayoutItem[],
  cols: number,
  cardMap?: Record<CardId, Card>,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(cols));
  const seen = new Set<CardId>();
  const result: LayoutItem[] = [];

  for (const raw of cloneLayout(layout)) {
    if (seen.has(raw.i)) continue;
    seen.add(raw.i);
    result.push(normalizeItem(toPlainItem(raw), safeCols, cardMap));
  }

  return result;
}

export function hasAnyOverlap(layout: LayoutItem[]): boolean {
  for (let a = 0; a < layout.length; a++) {
    const itemA = layout[a]!;
    for (let b = a + 1; b < layout.length; b++) {
      const itemB = layout[b]!;
      if (collides(itemA, itemB)) {
        return true;
      }
    }
  }
  return false;
}

function pushDownUntilClear(placed: LayoutItem[], item: LayoutItem): void {
  let collisions = getAllCollisions(placed, item);
  while (collisions.length > 0) {
    let nextY = item.y + 1;
    for (const col of collisions) {
      const candidate = col.y + col.h;
      if (candidate > nextY) {
        nextY = candidate;
      }
    }
    item.y = nextY;
    collisions = getAllCollisions(placed, item);
  }
}

/**
 * Resolves all overlaps by keeping pinned items at their requested coordinates
 * (resolving any internal pinned-pinned overlap first) and pushing colliding
 * non-pinned items downward in reading order.
 */
function resolveCollisionsPushDown(
  normalized: LayoutItem[],
  pinnedIds: ReadonlySet<CardId>,
): LayoutItem[] {
  const pinnedRaw: LayoutItem[] = [];
  const otherRaw: LayoutItem[] = [];

  for (const item of normalized) {
    if (pinnedIds.has(item.i)) {
      pinnedRaw.push(toPlainItem(item));
    } else {
      otherRaw.push(toPlainItem(item));
    }
  }

  const placed: LayoutItem[] = [];

  // Place pinned items first; if any two pinned items themselves collide,
  // resolve by pushing the later one down so output is strictly overlap-free.
  for (const raw of sortLayoutItemsByRowCol(pinnedRaw)) {
    const item = toPlainItem(raw);
    pushDownUntilClear(placed, item);
    placed.push(item);
  }

  // Place remaining items in reading order, cascading collisions downward.
  for (const raw of sortLayoutItemsByRowCol(otherRaw)) {
    const item = toPlainItem(raw);
    pushDownUntilClear(placed, item);
    placed.push(item);
  }

  return placed;
}

export function compactVertical(
  layout: LayoutItem[],
  cols: number,
  cardMap?: Record<CardId, Card>,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(cols));
  const normalized = normalizeLayout(layout, safeCols, cardMap);
  const sorted = sortLayoutItemsByRowCol(normalized);
  const placed: LayoutItem[] = [];

  for (const raw of sorted) {
    const item = toPlainItem(raw);

    // Move upward to the tightest floor below horizontally overlapping items
    // already placed above `item.y`, without jumping over existing blockers.
    let floorY = 0;
    for (const p of placed) {
      const overlapsX = p.x < item.x + item.w && p.x + p.w > item.x;
      if (!overlapsX) continue;
      const pBottom = p.y + p.h;
      if (pBottom <= item.y && pBottom > floorY) {
        floorY = pBottom;
      }
    }
    item.y = floorY;

    // If any collision still exists at floorY (e.g. overlapping raw input),
    // push downward past all colliding items.
    pushDownUntilClear(placed, item);
    placed.push(item);
  }

  return placed;
}

export function moveCardInLayout(
  layout: LayoutItem[],
  cardId: CardId,
  targetX: number,
  targetY: number,
  cols: number,
  opts?: LayoutMoveOptions,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(cols));
  const normalized = normalizeLayout(layout, safeCols, opts?.cardMap);
  const targetIndex = normalized.findIndex((it) => it.i === cardId);

  if (targetIndex === -1) {
    return opts?.freePlacement
      ? resolveCollisionsPushDown(normalized, new Set())
      : compactVertical(normalized, safeCols, opts?.cardMap);
  }

  const current = normalized[targetIndex]!;
  const clampedX = Math.max(
    0,
    Math.min(
      safeCols - current.w,
      Number.isFinite(targetX) ? Math.round(targetX) : current.x,
    ),
  );
  const clampedY = Math.max(
    0,
    Number.isFinite(targetY) ? Math.round(targetY) : current.y,
  );

  const moved: LayoutItem = {
    ...current,
    x: clampedX,
    y: clampedY,
  };

  if (opts?.freePlacement) {
    const updated = normalized.map((it) => (it.i === cardId ? moved : it));
    return resolveCollisionsPushDown(updated, new Set([cardId]));
  }

  // Compact siblings first so dragging a card downward lets siblings slide
  // cleanly upward into vacated space before placing the moved card.
  const siblings = normalized.filter((it) => it.i !== cardId);
  const compactedSiblings = compactVertical(siblings, safeCols, opts?.cardMap);
  const resolved = resolveCollisionsPushDown(
    [moved, ...compactedSiblings],
    new Set([cardId]),
  );
  return compactVertical(resolved, safeCols, opts?.cardMap);
}

export function resizeCardInLayout(
  layout: LayoutItem[],
  cardId: CardId,
  targetW: number,
  targetH: number,
  cols: number,
  opts?: LayoutMoveOptions,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(cols));
  const normalized = normalizeLayout(layout, safeCols, opts?.cardMap);
  const targetIndex = normalized.findIndex((it) => it.i === cardId);

  if (targetIndex === -1) {
    return opts?.freePlacement
      ? resolveCollisionsPushDown(normalized, new Set())
      : compactVertical(normalized, safeCols, opts?.cardMap);
  }

  const current = normalized[targetIndex]!;
  const { minW, minH } = getCardMinSize(opts?.cardMap?.[cardId], safeCols);
  // A card touching the right edge may still grow: it shifts left instead of
  // being capped at `cols - x` (size presets "Grande"/"Ancho", "+" button).
  const maxW = Math.max(minW, safeCols);
  const nextW = Math.max(
    minW,
    Math.min(maxW, Number.isFinite(targetW) ? Math.round(targetW) : current.w),
  );
  const nextH = Math.max(
    minH,
    Number.isFinite(targetH) ? Math.round(targetH) : current.h,
  );
  const nextX = Math.max(0, Math.min(safeCols - nextW, current.x));

  const resized: LayoutItem = {
    ...current,
    x: nextX,
    w: nextW,
    h: nextH,
  };

  const updated = normalized.map((it) => (it.i === cardId ? resized : it));
  const resolved = resolveCollisionsPushDown(updated, new Set([cardId]));

  if (opts?.freePlacement) {
    return resolved;
  }
  return compactVertical(resolved, safeCols, opts?.cardMap);
}

export function moveMultipleCards(
  layout: LayoutItem[],
  cardIds: CardId[],
  dx: number,
  dy: number,
  cols: number,
  opts?: LayoutMoveOptions,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(cols));
  const normalized = normalizeLayout(layout, safeCols, opts?.cardMap);
  const idSet = new Set(cardIds);
  const selected = normalized.filter((it) => idSet.has(it.i));

  if (selected.length === 0) {
    return opts?.freePlacement
      ? resolveCollisionsPushDown(normalized, new Set())
      : compactVertical(normalized, safeCols, opts?.cardMap);
  }

  const safeDx = Number.isFinite(dx) ? Math.round(dx) : 0;
  const safeDy = Number.isFinite(dy) ? Math.round(dy) : 0;

  let minDx = -Infinity;
  let maxDx = Infinity;
  let minDy = -Infinity;

  for (const item of selected) {
    minDx = Math.max(minDx, -item.x);
    maxDx = Math.min(maxDx, safeCols - item.w - item.x);
    minDy = Math.max(minDy, -item.y);
  }

  const clampedDx =
    minDx <= maxDx ? Math.max(minDx, Math.min(maxDx, safeDx)) : 0;
  const clampedDy = Math.max(minDy, safeDy);

  const movedSelected = selected.map((it) => ({
    ...it,
    x: Math.max(0, Math.min(safeCols - it.w, it.x + clampedDx)),
    y: Math.max(0, it.y + clampedDy),
  }));

  const selectedIds = new Set(movedSelected.map((it) => it.i));

  if (opts?.freePlacement) {
    const movedMap = new Map(movedSelected.map((it) => [it.i, it]));
    const updated = normalized.map((it) => movedMap.get(it.i) ?? it);
    return resolveCollisionsPushDown(updated, selectedIds);
  }

  const siblings = normalized.filter((it) => !selectedIds.has(it.i));
  const compactedSiblings = compactVertical(siblings, safeCols, opts?.cardMap);
  const resolved = resolveCollisionsPushDown(
    [...movedSelected, ...compactedSiblings],
    selectedIds,
  );
  return compactVertical(resolved, safeCols, opts?.cardMap);
}

export function generateBreakpointLayout(
  sourceLayout: LayoutItem[],
  targetCols: number,
  cardMap?: Record<CardId, Card>,
): LayoutItem[] {
  const safeCols = Math.max(1, Math.floor(targetCols));
  const seen = new Set<CardId>();
  const unique: LayoutItem[] = [];

  for (const raw of cloneLayout(sourceLayout)) {
    if (seen.has(raw.i)) continue;
    seen.add(raw.i);
    unique.push(toPlainItem(raw));
  }

  const sorted = sortLayoutItemsByRowCol(unique);
  const placed: LayoutItem[] = [];

  for (const raw of sorted) {
    const { minW, minH } = getCardMinSize(cardMap?.[raw.i], safeCols);
    const w = Math.max(
      minW,
      Math.min(safeCols, Number.isFinite(raw.w) ? Math.round(raw.w) : minW),
    );
    const h = Math.max(
      minH,
      Number.isFinite(raw.h) ? Math.round(raw.h) : minH,
    );

    // Exact candidate Y coordinates: 0 and every placed item's bottom edge.
    const candidateYSet = new Set<number>([0]);
    for (const p of placed) {
      candidateYSet.add(p.y + p.h);
    }
    const candidateYs = Array.from(candidateYSet).sort((a, b) => a - b);

    let chosenX = 0;
    let chosenY = bottom(placed);
    let found = false;

    for (const cy of candidateYs) {
      for (let cx = 0; cx <= safeCols - w; cx++) {
        const probe: LayoutItem = { i: raw.i, x: cx, y: cy, w, h };
        if (getAllCollisions(placed, probe).length === 0) {
          chosenX = cx;
          chosenY = cy;
          found = true;
          break;
        }
      }
      if (found) break;
    }

    placed.push({ i: raw.i, x: chosenX, y: chosenY, w, h });
  }

  return placed;
}

export function resolveSpaceLayout(
  space: Space,
  breakpoint: Breakpoint,
  cards: Record<CardId, Card>,
): LayoutItem[] {
  const targetCols = BREAKPOINT_COLS[breakpoint];
  // Drop orphan items whose card no longer exists.
  const keep = (items: LayoutItem[] | undefined) =>
    items === undefined ? undefined : items.filter((it) => Object.prototype.hasOwnProperty.call(cards, it.i));
  const existing = keep(space.layouts[breakpoint]);

  if (existing !== undefined) {
    const normalized = normalizeLayout(existing, targetCols, cards);
    if (!hasAnyOverlap(normalized)) {
      return normalized;
    }
    return compactVertical(normalized, targetCols, cards);
  }

  // Pick nearest available breakpoint, preferring xl -> lg -> md -> sm
  for (const candidateBp of BREAKPOINT_ORDER) {
    const candidateLayout = keep(space.layouts[candidateBp]);
    if (candidateLayout !== undefined) {
      return generateBreakpointLayout(candidateLayout, targetCols, cards);
    }
  }

  return [];
}
