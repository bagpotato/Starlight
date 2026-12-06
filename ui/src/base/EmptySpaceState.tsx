import React, { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { LayoutGrid, Search, Sparkles } from 'lucide-react';
import { useStarlightStore } from '../store/useStarlightStore';
import { generateLiquidGlassMaps } from './liquidGlass';
import './base.css';
import './liquidGlass.css';

export interface EmptySpaceStateProps {
  onOpenUrl: (queryOrUrl: string) => void;
  onAddWidget: () => void;
  onUseTemplate: () => void;
}

const CONSTELLATION_LIT = new Set([1, 2, 5, 6, 9, 10, 14]);
const DEFAULT_CARD_WIDTH = 520;
const DEFAULT_CARD_HEIGHT = 308;
const GLASS_RADIUS = 26;
const GLASS_BEZEL_WIDTH = 30;
const GLASS_IOR = 1.52;
const GLASS_THICKNESS = 26;

function quantize4(value: number, fallback: number): number {
  if (!Number.isFinite(value) || value <= 0) return fallback;
  return Math.max(120, Math.round(value / 4) * 4);
}

export function EmptySpaceState({
  onOpenUrl,
  onAddWidget,
  onUseTemplate,
}: EmptySpaceStateProps) {
  const [query, setQuery] = useState('');
  const [cardSize, setCardSize] = useState<{ width: number; height: number }>({
    width: DEFAULT_CARD_WIDTH,
    height: DEFAULT_CARD_HEIGHT,
  });

  const cardRef = useRef<HTMLDivElement | null>(null);
  const reduceMotion = useStarlightStore((s) => s.settings.reduceMotion);

  const rawId = useId();
  const filterId = useMemo(
    () => `sl-lg-${rawId.replace(/[^a-zA-Z0-9_-]/g, '')}`,
    [rawId],
  );

  // Measure card dimensions quantized to 4px steps for crisp 1:1 optical maps
  useEffect(() => {
    const el = cardRef.current;
    if (!el) return;

    const updateFromRect = (w: number, h: number) => {
      const nextW = quantize4(w, DEFAULT_CARD_WIDTH);
      const nextH = quantize4(h, DEFAULT_CARD_HEIGHT);
      setCardSize((prev) =>
        prev.width === nextW && prev.height === nextH ? prev : { width: nextW, height: nextH },
      );
    };

    const rect = el.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      updateFromRect(rect.width, rect.height);
    }

    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      const box = entry.borderBoxSize?.[0];
      const w = box ? box.inlineSize : entry.contentRect.width;
      const h = box ? box.blockSize : entry.contentRect.height;
      if (w > 0 && h > 0) {
        updateFromRect(w, h);
      }
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const maps = useMemo(
    () =>
      generateLiquidGlassMaps({
        // 0.5x optical map resolution cuts pixel compute & PNG memory by 4x while feImage scales smoothly
        width: Math.max(64, Math.round(cardSize.width * 0.5)),
        height: Math.max(64, Math.round(cardSize.height * 0.5)),
        radius: Math.round(GLASS_RADIUS * 0.5),
        bezelWidth: Math.round(GLASS_BEZEL_WIDTH * 0.5),
        ior: GLASS_IOR,
        thickness: GLASS_THICKNESS,
      }),
    [cardSize.width, cardSize.height],
  );

  const handlePointerMove = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      if (reduceMotion) return;
      const el = cardRef.current;
      if (!el) return;
      if (!Number.isFinite(event.clientX) || !Number.isFinite(event.clientY)) return;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const pctX = Math.max(0, Math.min(100, ((event.clientX - rect.left) / rect.width) * 100));
      const pctY = Math.max(0, Math.min(100, ((event.clientY - rect.top) / rect.height) * 100));
      el.style.setProperty('--lg-x', `${pctX.toFixed(1)}%`);
      el.style.setProperty('--lg-y', `${pctY.toFixed(1)}%`);
      el.style.setProperty('--lg-active', '1');
    },
    [reduceMotion],
  );

  const handlePointerLeave = useCallback(() => {
    const el = cardRef.current;
    if (!el) return;
    el.style.setProperty('--lg-active', '0');
  }, []);

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    const trimmed = query.trim();
    if (!trimmed) return;
    onOpenUrl(trimmed);
    setQuery('');
  };

  const w = cardSize.width;
  const h = cardSize.height;
  // Exact physical Snell displacement scale (feDisplacementMap shifts by scale * (channel - 0.5))
  const baseScale = maps ? Number((maps.maxDisp * 2).toFixed(2)) : 0;
  const redScale = Number((baseScale * 1.12).toFixed(2));
  const greenScale = baseScale;
  const blueScale = Number((baseScale * 0.88).toFixed(2));

  return (
    <div className="sl-empty-space">
      <svg className="sl-liquid-glass-defs" aria-hidden="true" width="0" height="0">
        <defs>
          <filter
            id={filterId}
            x="0"
            y="0"
            width={w}
            height={h}
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            {maps ? (
              <feImage
                href={maps.dispDataUrl}
                x="0"
                y="0"
                width={w}
                height={h}
                preserveAspectRatio="none"
                result="dispMap"
              />
            ) : null}

            <feDisplacementMap
              in="SourceGraphic"
              in2={maps ? 'dispMap' : 'SourceGraphic'}
              scale={redScale}
              xChannelSelector="R"
              yChannelSelector="G"
              result="dispR"
            />
            <feColorMatrix
              in="dispR"
              type="matrix"
              values="1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0"
              result="onlyR"
            />

            <feDisplacementMap
              in="SourceGraphic"
              in2={maps ? 'dispMap' : 'SourceGraphic'}
              scale={greenScale}
              xChannelSelector="R"
              yChannelSelector="G"
              result="dispG"
            />
            <feColorMatrix
              in="dispG"
              type="matrix"
              values="0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0"
              result="onlyG"
            />

            <feDisplacementMap
              in="SourceGraphic"
              in2={maps ? 'dispMap' : 'SourceGraphic'}
              scale={blueScale}
              xChannelSelector="R"
              yChannelSelector="G"
              result="dispB"
            />
            <feColorMatrix
              in="dispB"
              type="matrix"
              values="0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0"
              result="onlyB"
            />

            <feBlend in="onlyR" in2="onlyG" mode="screen" result="rg" />
            <feBlend in="rg" in2="onlyB" mode="screen" result="refracted" />

            {maps ? (
              <>
                <feImage
                  href={maps.specDataUrl}
                  x="0"
                  y="0"
                  width={w}
                  height={h}
                  preserveAspectRatio="none"
                  result="specMap"
                />
                <feBlend in="refracted" in2="specMap" mode="screen" />
              </>
            ) : null}
          </filter>
        </defs>
      </svg>

      <div
        ref={cardRef}
        className="sl-empty-space-card"
        data-liquid-glass="true"
        style={
          {
            '--sl-lg-filter': maps ? `url(#${filterId})` : 'none',
          } as React.CSSProperties
        }
        onPointerMove={handlePointerMove}
        onPointerLeave={handlePointerLeave}
      >
        <div className="sl-empty-constellation" aria-hidden="true">
          {Array.from({ length: 16 }, (_, idx) => (
            <span
              key={idx}
              className="sl-empty-cell"
              data-lit={CONSTELLATION_LIT.has(idx) ? 'true' : undefined}
            />
          ))}
        </div>

        <p className="sl-empty-copy">
          Este espacio está vacío. Escribe una dirección o pulsa Ctrl+K para abrir tu primera tarjeta.
        </p>

        <form className="sl-empty-form" onSubmit={handleSubmit}>
          <div className="sl-empty-input-wrap">
            <Search size={15} aria-hidden="true" />
            <input
              type="text"
              className="sl-empty-input"
              aria-label="Escribe una dirección o búsqueda"
              placeholder="Escribe una dirección o busca…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <button type="submit" className="sl-empty-submit">
            Abrir
          </button>
        </form>

        <div className="sl-empty-actions">
          <button
            type="button"
            className="sl-empty-secondary-btn"
            onClick={onAddWidget}
          >
            <LayoutGrid size={15} aria-hidden="true" />
            Añadir widget
          </button>
          <button
            type="button"
            className="sl-empty-secondary-btn"
            onClick={onUseTemplate}
          >
            <Sparkles size={15} aria-hidden="true" />
            Usar plantilla
          </button>
        </div>
      </div>
    </div>
  );
}
