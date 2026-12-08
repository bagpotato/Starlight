import { useEffect, useId, useRef } from 'react';
import { RotateCcw, X } from 'lucide-react';
import {
  clampEditGridDotSize,
  clampEditGridOpacity,
  EDIT_GRID_COLOR_SWATCHES,
  EDIT_GRID_DOT_SIZE_MAX,
  EDIT_GRID_DOT_SIZE_MIN,
  EDIT_GRID_STYLE_OPTIONS,
  hexToRgbTuple,
  type EditGridConfig,
} from '../grid/editGridConfig';
import { isHexColor } from '../security/css';
import {
  useButtonToPanelFlip,
  usePresence,
  useSlidingHighlight,
} from '../theme/motionHooks';
import './editGridPopover.css';

export interface EditGridPopoverProps {
  open?: boolean;
  config: EditGridConfig;
  accentColor?: string;
  onChange: (patch: Partial<EditGridConfig>) => void;
  onReset: () => void;
  onClose: () => void;
}

function toColorInputHex(color: string, fallbackAccent?: string): string {
  const candidate = isHexColor(color)
    ? color
    : isHexColor(fallbackAccent)
      ? fallbackAccent
      : '#2F66F5';
  const rgb = hexToRgbTuple(candidate);
  if (!rgb) return '#2f66f5';
  return (
    '#' +
    rgb
      .map((n) => Math.max(0, Math.min(255, n)).toString(16).padStart(2, '0'))
      .join('')
  );
}

export function EditGridPopover({
  open = true,
  config,
  accentColor,
  onChange,
  onReset,
  onClose,
}: EditGridPopoverProps) {
  const sizeInputId = useId();
  const opacityInputId = useId();
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const segmentedRef = useRef<HTMLDivElement | null>(null);
  const { mounted, phase } = usePresence(open, 170);
  useButtonToPanelFlip(popoverRef, 'editGrid', mounted && open);
  const styleHighlight = useSlidingHighlight(
    segmentedRef,
    '[aria-pressed="true"]',
    [config.editGridStyle, mounted],
  );

  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      onClose();
    };
    window.addEventListener('keydown', handleKeyDown, true);
    return () => window.removeEventListener('keydown', handleKeyDown, true);
  }, [open, onClose]);

  if (!mounted) {
    return null;
  }

  const opacityPercent = Math.round(clampEditGridOpacity(config.editGridOpacity) * 100);
  const normalizedColor = config.editGridColor.trim().toLowerCase();
  const pickerHex = toColorInputHex(config.editGridColor, accentColor);

  return (
    <div
      ref={popoverRef}
      className="sl-edit-grid-popover"
      data-phase={phase}
      data-hit-region={open ? 'true' : undefined}
      // The overlay root ignores the pointer; the open menu takes it back.
      style={open ? { pointerEvents: 'auto' } : undefined}
      role="dialog"
      aria-modal="false"
      aria-label="Personalizar cuadrícula"
    >
      <div className="sl-edit-grid-header">
        <h3 className="sl-edit-grid-title">Cuadrícula</h3>
        <button
          type="button"
          className="sl-edit-grid-close-btn"
          aria-label="Cerrar opciones de cuadrícula"
          onClick={onClose}
        >
          <X size={14} aria-hidden="true" />
        </button>
      </div>

      <div className="sl-edit-grid-section">
        <span className="sl-edit-grid-label">Estilo</span>
        <div
          ref={segmentedRef}
          className="sl-edit-grid-segmented"
          data-sliding={styleHighlight.visible ? 'true' : undefined}
          role="group"
          aria-label="Estilo de cuadrícula"
        >
          <span
            className="sl-edit-grid-seg-pill"
            aria-hidden="true"
            data-visible={styleHighlight.visible ? 'true' : undefined}
            data-ready={styleHighlight.ready ? 'true' : undefined}
            style={{
              width: styleHighlight.width,
              height: styleHighlight.height,
              transform: `translate3d(${styleHighlight.x}px, ${styleHighlight.y}px, 0)`,
            }}
          />
          {EDIT_GRID_STYLE_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className="sl-edit-grid-seg-btn"
              aria-pressed={config.editGridStyle === opt.value}
              onClick={() => onChange({ editGridStyle: opt.value })}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="sl-edit-grid-section">
        <div className="sl-edit-grid-row-head">
          <label htmlFor={sizeInputId} className="sl-edit-grid-label">
            Tamaño
          </label>
          <span className="sl-edit-grid-value">{config.editGridDotSize} px</span>
        </div>
        <input
          id={sizeInputId}
          type="range"
          min={EDIT_GRID_DOT_SIZE_MIN}
          max={EDIT_GRID_DOT_SIZE_MAX}
          step={1}
          className="sl-edit-grid-range"
          value={config.editGridDotSize}
          onChange={(e) =>
            onChange({ editGridDotSize: clampEditGridDotSize(Number(e.target.value)) })
          }
        />
      </div>

      <div className="sl-edit-grid-section">
        <div className="sl-edit-grid-row-head">
          <label htmlFor={opacityInputId} className="sl-edit-grid-label">
            Opacidad
          </label>
          <span className="sl-edit-grid-value">{opacityPercent} %</span>
        </div>
        <input
          id={opacityInputId}
          type="range"
          min={15}
          max={100}
          step={1}
          className="sl-edit-grid-range"
          value={opacityPercent}
          onChange={(e) =>
            onChange({
              editGridOpacity: clampEditGridOpacity(Number(e.target.value) / 100),
            })
          }
        />
      </div>

      <div className="sl-edit-grid-section">
        <div className="sl-edit-grid-row-head">
          <span className="sl-edit-grid-label">Color</span>
          <div
            className="sl-edit-grid-color-modes"
            role="group"
            aria-label="Modo de color de cuadrícula"
          >
            <button
              type="button"
              className="sl-edit-grid-chip-btn"
              aria-pressed={normalizedColor === 'auto'}
              onClick={() => onChange({ editGridColor: 'auto' })}
            >
              Auto
            </button>
            <button
              type="button"
              className="sl-edit-grid-chip-btn"
              aria-pressed={normalizedColor === 'accent'}
              onClick={() => onChange({ editGridColor: 'accent' })}
            >
              Acento
            </button>
          </div>
        </div>

        <div
          className="sl-edit-grid-swatches"
          role="group"
          aria-label="Colores predefinidos de cuadrícula"
        >
          {EDIT_GRID_COLOR_SWATCHES.map((swatch) => (
            <button
              key={swatch.hex}
              type="button"
              className="sl-edit-grid-swatch"
              style={{ backgroundColor: swatch.hex }}
              title={swatch.label}
              aria-label={`Color ${swatch.label}`}
              aria-pressed={normalizedColor === swatch.hex.toLowerCase()}
              onClick={() => onChange({ editGridColor: swatch.hex })}
            />
          ))}
          <input
            type="color"
            className="sl-edit-grid-color-input"
            aria-label="Color personalizado de cuadrícula"
            value={pickerHex}
            onChange={(e) => onChange({ editGridColor: e.target.value })}
          />
        </div>
      </div>

      <div className="sl-edit-grid-toggle-row">
        <span className="sl-edit-grid-label">Onda al entrar</span>
        <button
          type="button"
          role="switch"
          aria-checked={config.editGridWave}
          aria-label="Onda al entrar"
          className="sl-edit-grid-switch"
          onClick={() => onChange({ editGridWave: !config.editGridWave })}
        >
          <span className="sl-edit-grid-switch-thumb" />
        </button>
      </div>

      <div className="sl-edit-grid-footer">
        <button
          type="button"
          className="sl-edit-grid-reset-btn"
          onClick={onReset}
        >
          <RotateCcw size={12} aria-hidden="true" />
          Restablecer
        </button>
      </div>
    </div>
  );
}
