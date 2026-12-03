import React, { useMemo } from 'react';
import type { GridMetrics } from './layoutEngine';

export interface ConstellationGridProps {
  metrics: GridMetrics;
  rows: number;
  origin: { x: number; y: number } | null;
  visible: boolean;
}

type CellStyle = React.CSSProperties & {
  '--sl-wave-delay': string;
};

export const ConstellationGrid: React.FC<ConstellationGridProps> = React.memo(
  function ConstellationGrid({ metrics, rows, origin, visible }) {
    const safeRows = Math.max(4, Math.min(80, Math.ceil(rows)));
    const { cols, cellSize, gutter, containerPadding } = metrics;

    const cells = useMemo(() => {
      const originX = origin ? origin.x : (cols - 1) / 2;
      const originY = origin ? origin.y : Math.min(2, (safeRows - 1) / 2);
      const list: Array<{
        key: string;
        left: number;
        top: number;
        delayMs: number;
      }> = [];

      const step = cellSize + gutter;
      for (let cy = 0; cy < safeRows; cy++) {
        const top = containerPadding + cy * step;
        for (let cx = 0; cx < cols; cx++) {
          const left = containerPadding + cx * step;
          const dist = Math.hypot(cx - originX, cy - originY);
          const delayMs = Math.min(420, Math.round(dist * 34));
          list.push({
            key: `${cx}-${cy}`,
            left,
            top,
            delayMs,
          });
        }
      }
      return list;
    }, [cols, safeRows, cellSize, gutter, containerPadding, origin]);

    if (!visible) {
      return null;
    }

    return (
      <div
        aria-hidden="true"
        data-constellation-grid="true"
        style={{
          position: 'absolute',
          inset: 0,
          pointerEvents: 'none',
          zIndex: 1,
        }}
      >
        {cells.map((cell) => {
          const style: CellStyle = {
            position: 'absolute',
            left: cell.left,
            top: cell.top,
            width: cellSize,
            height: cellSize,
            '--sl-wave-delay': `${cell.delayMs}ms`,
          };
          return (
            <div
              key={cell.key}
              className="sl-constellation-cell"
              style={style}
            />
          );
        })}
      </div>
    );
  },
);
