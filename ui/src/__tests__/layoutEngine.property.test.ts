import fc from 'fast-check';
import { describe, expect, it } from 'vitest';
import {
  BREAKPOINT_COLS,
  BREAKPOINT_ORDER,
  compactVertical,
  computeGridMetrics,
  generateBreakpointLayout,
  getBreakpointForWidth,
  getCardMinSize,
  hasAnyOverlap,
  itemToPixelRect,
  moveCardInLayout,
  moveMultipleCards,
  pixelToGridPos,
  pixelToGridSize,
  resizeCardInLayout,
  resolveSpaceLayout,
} from '../grid/layoutEngine';
import type { Breakpoint, Card, CardId, LayoutItem, Space } from '../types/model';

type CardKind = Card['kind'];

interface GeneratedScenario {
  layout: LayoutItem[];
  cardMap: Record<CardId, Card>;
  expectedIds: Set<CardId>;
}

function makeCard(id: CardId, kind: CardKind): Card {
  if (kind === 'web') {
    return { id, kind: 'web', url: `https://example.com/${id}`, title: id };
  }
  if (kind === 'group') {
    return { id, kind: 'group', title: id, childLayout: [] };
  }
  return {
    id,
    kind: 'widget',
    widgetId: 'metric-ingresos',
    title: id,
    instanceSettings: {},
  };
}

function scenarioArb(cols: number, minCards = 0, maxCards = 14): fc.Arbitrary<GeneratedScenario> {
  const itemSpecArb = fc.record({
    kind: fc.constantFrom<CardKind>('web', 'widget', 'group'),
    x: fc.integer({ min: -3, max: cols + 3 }),
    y: fc.integer({ min: -2, max: 32 }),
    w: fc.integer({ min: 0, max: cols + 4 }),
    h: fc.integer({ min: 0, max: 9 }),
  });

  return fc.array(itemSpecArb, { minLength: minCards, maxLength: maxCards }).map((specs) => {
    const layout: LayoutItem[] = [];
    const cardMap: Record<CardId, Card> = {};
    const expectedIds = new Set<CardId>();

    specs.forEach((spec, idx) => {
      const id = `c-${idx}`;
      expectedIds.add(id);
      cardMap[id] = makeCard(id, spec.kind);
      layout.push({
        i: id,
        x: spec.x,
        y: spec.y,
        w: spec.w,
        h: spec.h,
      });
    });

    return { layout, cardMap, expectedIds };
  });
}

function assertLayoutInvariants(
  result: LayoutItem[],
  expectedIds: Set<CardId>,
  cols: number,
  cardMap: Record<CardId, Card>,
): void {
  expect(hasAnyOverlap(result)).toBe(false);

  const actualIds = new Set<CardId>();
  for (const item of result) {
    expect(actualIds.has(item.i)).toBe(false);
    actualIds.add(item.i);

    expect(Number.isInteger(item.x)).toBe(true);
    expect(Number.isInteger(item.y)).toBe(true);
    expect(Number.isInteger(item.w)).toBe(true);
    expect(Number.isInteger(item.h)).toBe(true);

    const { minW, minH } = getCardMinSize(cardMap[item.i], cols);
    expect(item.w).toBeGreaterThanOrEqual(minW);
    expect(item.h).toBeGreaterThanOrEqual(minH);
    expect(item.x).toBeGreaterThanOrEqual(0);
    expect(item.y).toBeGreaterThanOrEqual(0);
    expect(item.x + item.w).toBeLessThanOrEqual(cols);
  }

  expect(actualIds.size).toBe(expectedIds.size);
  for (const id of expectedIds) {
    expect(actualIds.has(id)).toBe(true);
  }
}

describe('layoutEngine property tests (fast-check)', () => {
  describe('1. compactVertical invariants across all breakpoints', () => {
    for (const bp of BREAKPOINT_ORDER) {
      const cols = BREAKPOINT_COLS[bp];

      it(`never overlaps, never loses/duplicates cards, stays in bounds, and is idempotent on ${bp} (${cols} cols)`, () => {
        fc.assert(
          fc.property(scenarioArb(cols), ({ layout, cardMap, expectedIds }) => {
            const compacted = compactVertical(layout, cols, cardMap);
            assertLayoutInvariants(compacted, expectedIds, cols, cardMap);

            // Idempotency: compacting a second time yields identical positions
            const again = compactVertical(compacted, cols, cardMap);
            const map1 = new Map(compacted.map((it) => [it.i, it]));
            const map2 = new Map(again.map((it) => [it.i, it]));
            expect(map2.size).toBe(map1.size);
            for (const [id, item] of map1) {
              expect(map2.get(id)).toEqual(item);
            }
          }),
          { numRuns: 100 },
        );
      });
    }
  });

  describe('2. moveCardInLayout invariants (normal & freePlacement) across all breakpoints', () => {
    for (const bp of BREAKPOINT_ORDER) {
      const cols = BREAKPOINT_COLS[bp];

      it(`preserves invariants for normal and freePlacement moves on ${bp} (${cols} cols)`, () => {
        fc.assert(
          fc.property(
            scenarioArb(cols, 1, 14),
            fc.nat(),
            fc.integer({ min: -4, max: cols + 4 }),
            fc.integer({ min: -4, max: 40 }),
            fc.boolean(),
            ({ layout, cardMap, expectedIds }, pickIdx, targetX, targetY, freePlacement) => {
              const cardId = layout[pickIdx % layout.length]!.i;
              const moved = moveCardInLayout(layout, cardId, targetX, targetY, cols, {
                freePlacement,
                cardMap,
              });

              assertLayoutInvariants(moved, expectedIds, cols, cardMap);

              if (freePlacement) {
                const movedItem = moved.find((it) => it.i === cardId)!;
                const expectedX = Math.max(0, Math.min(cols - movedItem.w, targetX));
                const expectedY = Math.max(0, targetY);
                expect(movedItem.x).toBe(expectedX);
                expect(movedItem.y).toBe(expectedY);
              }
            },
          ),
          { numRuns: 100 },
        );
      });
    }
  });

  describe('3. resizeCardInLayout invariants & min sizes across all breakpoints', () => {
    for (const bp of BREAKPOINT_ORDER) {
      const cols = BREAKPOINT_COLS[bp];

      it(`enforces min sizes (web 3x3, widget 2x2, group 4x3) and zero overlaps on ${bp} (${cols} cols)`, () => {
        fc.assert(
          fc.property(
            scenarioArb(cols, 1, 14),
            fc.nat(),
            fc.integer({ min: -2, max: cols + 6 }),
            fc.integer({ min: -2, max: 14 }),
            fc.boolean(),
            ({ layout, cardMap, expectedIds }, pickIdx, targetW, targetH, freePlacement) => {
              const cardId = layout[pickIdx % layout.length]!.i;
              const resized = resizeCardInLayout(layout, cardId, targetW, targetH, cols, {
                freePlacement,
                cardMap,
              });

              assertLayoutInvariants(resized, expectedIds, cols, cardMap);

              const item = resized.find((it) => it.i === cardId)!;
              const card = cardMap[cardId]!;
              if (card.kind === 'web') {
                expect(item.w).toBeGreaterThanOrEqual(Math.min(3, cols));
                expect(item.h).toBeGreaterThanOrEqual(3);
              } else if (card.kind === 'widget') {
                expect(item.w).toBeGreaterThanOrEqual(Math.min(2, cols));
                expect(item.h).toBeGreaterThanOrEqual(2);
              } else if (card.kind === 'group') {
                expect(item.w).toBeGreaterThanOrEqual(Math.min(4, cols));
                expect(item.h).toBeGreaterThanOrEqual(3);
              }
            },
          ),
          { numRuns: 100 },
        );
      });
    }
  });

  describe('4. generateBreakpointLayout migrating xl -> lg, md, sm', () => {
    const targets: Breakpoint[] = ['lg', 'md', 'sm'];

    for (const targetBp of targets) {
      const targetCols = BREAKPOINT_COLS[targetBp];

      it(`migrating any random xl layout to ${targetBp} (${targetCols} cols) never overlaps or loses cards`, () => {
        fc.assert(
          fc.property(scenarioArb(BREAKPOINT_COLS.xl, 0, 16), ({ layout, cardMap, expectedIds }) => {
            const migrated = generateBreakpointLayout(layout, targetCols, cardMap);
            assertLayoutInvariants(migrated, expectedIds, targetCols, cardMap);
          }),
          { numRuns: 100 },
        );
      });
    }
  });

  describe('5. moveMultipleCards invariants across all breakpoints', () => {
    for (const bp of BREAKPOINT_ORDER) {
      const cols = BREAKPOINT_COLS[bp];

      it(`moves any subset of cards without overlaps or lost cards on ${bp} (${cols} cols)`, () => {
        fc.assert(
          fc.property(
            scenarioArb(cols, 1, 14),
            fc.array(fc.boolean(), { minLength: 1, maxLength: 14 }),
            fc.integer({ min: -cols, max: cols }),
            fc.integer({ min: -10, max: 15 }),
            fc.boolean(),
            ({ layout, cardMap, expectedIds }, mask, dx, dy, freePlacement) => {
              const selectedIds = layout
                .filter((_, idx) => mask[idx % mask.length] === true)
                .map((it) => it.i);

              const moved = moveMultipleCards(layout, selectedIds, dx, dy, cols, {
                freePlacement,
                cardMap,
              });
              assertLayoutInvariants(moved, expectedIds, cols, cardMap);
            },
          ),
          { numRuns: 100 },
        );
      });
    }
  });

  describe('6. breakpoints, metrics, coordinate conversions & resolveSpaceLayout', () => {
    it('maps viewport widths to exact breakpoints', () => {
      expect(getBreakpointForWidth(1920)).toBe('xl');
      expect(getBreakpointForWidth(1440)).toBe('xl');
      expect(getBreakpointForWidth(1439)).toBe('lg');
      expect(getBreakpointForWidth(1024)).toBe('lg');
      expect(getBreakpointForWidth(1023)).toBe('md');
      expect(getBreakpointForWidth(768)).toBe('md');
      expect(getBreakpointForWidth(767)).toBe('sm');
      expect(getBreakpointForWidth(480)).toBe('sm');
    });

    it('round-trips grid coordinates to pixel rects and back cleanly', () => {
      const metrics = computeGridMetrics(1440, 'comfortable');
      expect(metrics.cols).toBe(12);
      expect(metrics.gutter).toBe(16);
      expect(metrics.cellSize).toBeGreaterThanOrEqual(56);

      const item: LayoutItem = { i: 'test', x: 3, y: 2, w: 4, h: 3 };
      const rect = itemToPixelRect(item, metrics);
      const pos = pixelToGridPos(rect.x, rect.y, metrics, item.w, item.h);
      const size = pixelToGridSize(rect.w, rect.h, metrics, item.x, item.y);

      expect(pos).toEqual({ x: 3, y: 2 });
      expect(size).toEqual({ w: 4, h: 3 });
    });

    it('resolves missing breakpoints from nearest available layout', () => {
      const cardMap: Record<CardId, Card> = {
        a: makeCard('a', 'web'),
        b: makeCard('b', 'widget'),
      };
      const space: Space = {
        id: 's1',
        profileId: 'p1',
        name: 'Test',
        accent: '#2F66F5',
        order: 0,
        layouts: {
          xl: [
            { i: 'a', x: 0, y: 0, w: 6, h: 4 },
            { i: 'b', x: 6, y: 0, w: 4, h: 2 },
          ],
        },
      };

      const smLayout = resolveSpaceLayout(space, 'sm', cardMap);
      assertLayoutInvariants(smLayout, new Set(['a', 'b']), 4, cardMap);
    });
  });
});
