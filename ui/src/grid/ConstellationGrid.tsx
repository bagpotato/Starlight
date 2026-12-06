import React, { useMemo } from 'react';
import { isHexColor } from '../security/css';
import {
  clampEditGridDotSize,
  clampEditGridOpacity,
  sanitizeEditGridStyle,
  type EditGridStyle,
} from './editGridConfig';
import type { GridMetrics } from './layoutEngine';

export interface ConstellationGridProps {
  metrics: GridMetrics;
  rows: number;
  origin: { x: number; y: number } | null;
  visible: boolean;
  style?: EditGridStyle;
  dotSize?: number;
  opacity?: number;
  color?: string;
  waveEnabled?: boolean;
}

type ContainerStyle = React.CSSProperties & {
  '--sl-grid-dot-size'?: string;
  '--sl-grid-opacity'?: string;
  '--sl-grid-color'?: string;
};

type CellStyle = React.CSSProperties & {
  '--sl-wave-delay': string;
};

export const ConstellationGrid: React.FC<ConstellationGridProps> = React.memo(
  function ConstellationGrid({
    metrics,
    rows,
    origin,
    visible,
    style = 'dots',
    dotSize,
    opacity,
    color,
    waveEnabled = true,
  }) {
    const safeRows = Math.max(4, Math.min(80, Math.ceil(rows)));
    const { cols, cellSize, gutter, containerPadding } = metrics;
    const resolvedStyle = sanitizeEditGridStyle(style, 'dots');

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
          const delayMs = waveEnabled ? Math.min(420, Math.round(dist * 34)) : 0;
          list.push({
            key: `${cx}-${cy}`,
            left,
            top,
            delayMs,
          });
        }
      }
      return list;
    }, [cols, safeRows, cellSize, gutter, containerPadding, origin, waveEnabled]);

    if (!visible) {
      return null;
    }

    const containerStyle: ContainerStyle = {
      position: 'absolute',
      inset: 0,
      pointerEvents: 'none',
      zIndex: 1,
    };

    if (dotSize !== undefined) {
      containerStyle['--sl-grid-dot-size'] = `${clampEditGridDotSize(dotSize)}px`;
    }
    if (opacity !== undefined) {
      containerStyle['--sl-grid-opacity'] = String(clampEditGridOpacity(opacity));
    }
    if (color !== undefined && isHexColor(color.trim())) {
      containerStyle['--sl-grid-color'] = color.trim();
    }

    return (
      <div
        aria-hidden="true"
        data-constellation-grid="true"
        data-grid-style={resolvedStyle}
        data-grid-wave={waveEnabled ? 'true' : 'false'}
        style={containerStyle}
      >
        {cells.map((cell) => {
          const cellStyle: CellStyle = {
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
              style={cellStyle}
            />
          );
        })}
      </div>
    );
  },
);
