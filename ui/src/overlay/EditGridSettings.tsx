import { useMemo, type CSSProperties } from 'react';
import { RotateCcw } from 'lucide-react';
import {
  DEFAULT_EDIT_GRID,
  EDIT_GRID_COLOR_SWATCHES,
  EDIT_GRID_DOT_SIZE_MAX,
  EDIT_GRID_DOT_SIZE_MIN,
  EDIT_GRID_OPACITY_MAX,
  EDIT_GRID_OPACITY_MIN,
  EDIT_GRID_STYLE_LABELS,
  EDIT_GRID_STYLE_OPTIONS,
  clampEditGridDotSize,
  clampEditGridOpacity,
  hexToRgbTuple,
  resolveEditGridColors,
  sanitizeEditGridColor,
  sanitizeEditGridStyle,
} from '../grid/editGridConfig';
import { DEFAULT_ACCENT, isHexColor } from '../security/css';
import { useStarlightStore } from '../store/useStarlightStore';
import { resolveThemeMode } from '../theme/applyTheme';

const PREVIEW_CELL_COUNT = 21;
const PREVIEW_CELL_INDICES = Array.from({ length: PREVIEW_CELL_COUNT }, (_, i) => i);

type PreviewGridStyle = CSSProperties & {
  '--sl-grid-dot-size': string;
  '--sl-grid-opacity': string;
  '--sl-grid-color': string;
};

function toHex6(color: string, fallback = DEFAULT_ACCENT): string {
  const rgb = hexToRgbTuple(color);
  if (!rgb) return fallback;
  return (
    '#' +
    rgb
      .map((channel) => Math.max(0, Math.min(255, channel)).toString(16).padStart(2, '0'))
      .join('')
  );
}

/**
 * Edit-mode constellation grid customization controls rendered inside
 * Settings → Apariencia ("Cuadrícula y forma").
 */
export function EditGridSettings() {
  const settings = useStarlightStore((s) => s.settings);
  const spaces = useStarlightStore((s) => s.spaces);
  const activeSpaceId = useStarlightStore((s) => s.activeSpaceId);
  const updateSettings = useStarlightStore((s) => s.updateSettings);

  const activeSpace = useMemo(
    () => spaces.find((space) => space.id === activeSpaceId),
    [spaces, activeSpaceId],
  );

  const resolvedTheme = resolveThemeMode(settings.theme);
  const effectiveAccent = isHexColor(activeSpace?.accent)
    ? activeSpace.accent
    : isHexColor(settings.accent)
      ? settings.accent
      : resolvedTheme === 'dark'
        ? '#5B8CFF'
        : DEFAULT_ACCENT;

  const gridStyle = sanitizeEditGridStyle(settings.editGridStyle);
  const dotSize = clampEditGridDotSize(settings.editGridDotSize);
  const opacity = clampEditGridOpacity(settings.editGridOpacity);
  const opacityPct = Math.round(opacity * 100);
  const gridColor = sanitizeEditGridColor(settings.editGridColor);
  const waveEnabled =
    typeof settings.editGridWave === 'boolean'
      ? settings.editGridWave
      : DEFAULT_EDIT_GRID.editGridWave;

  const { color: resolvedGridColor } = resolveEditGridColors(
    gridColor,
    gridStyle,
    effectiveAccent,
    resolvedTheme,
  );

  const customColorValue = isHexColor(gridColor)
    ? toHex6(gridColor, DEFAULT_ACCENT)
    : toHex6(effectiveAccent, DEFAULT_ACCENT);

  const previewStyle: PreviewGridStyle = {
    position: 'relative',
    height: 112,
    borderRadius: 10,
    backgroundColor: 'var(--sl-canvas)',
    border: '1px solid var(--sl-border)',
    padding: '10px 12px',
    overflow: 'hidden',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    '--sl-grid-dot-size': `${dotSize}px`,
    '--sl-grid-opacity': String(opacity),
    '--sl-grid-color': resolvedGridColor,
  };

  const sizeDescription =
    gridStyle === 'squares'
      ? 'Los cuadrados ocupan toda la celda; el tamaño se aplica a puntos, cruces y líneas.'
      : gridStyle === 'lines'
        ? 'Ajusta el grosor de las líneas de la cuadrícula.'
        : gridStyle === 'cross'
          ? 'Tamaño de cada cruz sobre el fondo del lienzo.'
          : 'Diámetro de cada punto en la cuadrícula del lienzo.';

  return (
    <>
      <div className="sl-settings-row sl-settings-row--stack">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">Vista previa de cuadrícula en modo edición</span>
          <span className="sl-settings-desc">
            {`Así se verá la guía sobre el lienzo al pulsar Editar o ${settings.shortcuts.editMode}: ${EDIT_GRID_STYLE_LABELS[gridStyle].toLowerCase()}, ${dotSize} px, ${opacityPct} %.`}
          </span>
        </div>
        <div
          role="img"
          aria-label={`Vista previa de cuadrícula: ${EDIT_GRID_STYLE_LABELS[gridStyle]}, ${dotSize} px, ${opacityPct} %`}
          data-edit-grid-preview="true"
          data-grid-style={gridStyle}
          data-grid-wave="false"
          style={previewStyle}
        >
          <div
            aria-hidden="true"
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(7, 26px)',
              gap: 6,
            }}
          >
            {PREVIEW_CELL_INDICES.map((index) => (
              <div
                key={index}
                className="sl-constellation-cell"
                style={{
                  width: 26,
                  height: 26,
                  backgroundColor: gridStyle === 'squares' ? undefined : 'transparent',
                }}
              />
            ))}
          </div>
          <div
            aria-hidden="true"
            style={{
              position: 'absolute',
              right: 14,
              bottom: 12,
              width: 66,
              height: 40,
              borderRadius: 'calc(var(--sl-radius-card, 18px) * 0.45)',
              background: 'var(--sl-card)',
              border: '1px solid var(--sl-border-strong)',
              boxShadow: 'var(--sl-shadow-card)',
              pointerEvents: 'none',
            }}
          />
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">Estilo de cuadrícula</span>
          <span className="sl-settings-desc">
            Forma de las guías visibles al reorganizar tarjetas en modo edición.
          </span>
        </div>
        <div className="sl-segmented" role="group" aria-label="Estilo de cuadrícula">
          {EDIT_GRID_STYLE_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              type="button"
              className={`sl-segmented-btn${gridStyle === opt.value ? ' sl-segmented-btn--active' : ''}`}
              aria-pressed={gridStyle === opt.value}
              onClick={() => updateSettings({ editGridStyle: opt.value })}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <label htmlFor="sl-edit-grid-dot-size" className="sl-settings-label">
            Tamaño de marca
          </label>
          <span className="sl-settings-desc">{sizeDescription}</span>
        </div>
        <div className="sl-slider-wrap">
          <input
            id="sl-edit-grid-dot-size"
            type="range"
            min={EDIT_GRID_DOT_SIZE_MIN}
            max={EDIT_GRID_DOT_SIZE_MAX}
            step={1}
            className="sl-slider"
            disabled={gridStyle === 'squares'}
            value={dotSize}
            onChange={(e) =>
              updateSettings({ editGridDotSize: clampEditGridDotSize(Number(e.target.value)) })
            }
          />
          <span className="sl-slider-val">{dotSize} px</span>
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <label htmlFor="sl-edit-grid-opacity" className="sl-settings-label">
            Opacidad
          </label>
          <span className="sl-settings-desc">
            Transparencia de la cuadrícula sobre el fondo del espacio.
          </span>
        </div>
        <div className="sl-slider-wrap">
          <input
            id="sl-edit-grid-opacity"
            type="range"
            min={Math.round(EDIT_GRID_OPACITY_MIN * 100)}
            max={Math.round(EDIT_GRID_OPACITY_MAX * 100)}
            step={1}
            className="sl-slider"
            value={opacityPct}
            onChange={(e) =>
              updateSettings({
                editGridOpacity: clampEditGridOpacity(Number(e.target.value) / 100),
              })
            }
          />
          <span className="sl-slider-val">{opacityPct} %</span>
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">Color de cuadrícula</span>
          <span className="sl-settings-desc">
            Automático se adapta al tema; Acento sigue el color del espacio activo.
          </span>
        </div>
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'flex-end',
            gap: 8,
          }}
        >
          <div className="sl-segmented" role="group" aria-label="Modo de color de cuadrícula">
            <button
              type="button"
              className={`sl-segmented-btn${gridColor === 'auto' ? ' sl-segmented-btn--active' : ''}`}
              aria-pressed={gridColor === 'auto'}
              onClick={() => updateSettings({ editGridColor: 'auto' })}
            >
              Automático
            </button>
            <button
              type="button"
              className={`sl-segmented-btn${gridColor === 'accent' ? ' sl-segmented-btn--active' : ''}`}
              aria-pressed={gridColor === 'accent'}
              onClick={() => updateSettings({ editGridColor: 'accent' })}
            >
              Acento
            </button>
          </div>
          <div className="sl-swatches">
            {EDIT_GRID_COLOR_SWATCHES.map((swatch) => {
              const isSelected = gridColor.toLowerCase() === swatch.hex.toLowerCase();
              return (
                <button
                  key={swatch.hex}
                  type="button"
                  className={`sl-swatch${isSelected ? ' sl-swatch--active' : ''}`}
                  style={{
                    backgroundColor: swatch.hex,
                    borderColor:
                      !isSelected && swatch.hex.toUpperCase() === '#FFFFFF'
                        ? 'var(--sl-border-strong)'
                        : undefined,
                  }}
                  title={swatch.label}
                  aria-label={`Color de cuadrícula ${swatch.label}`}
                  onClick={() => updateSettings({ editGridColor: swatch.hex })}
                />
              );
            })}
            <input
              type="color"
              className="sl-color-input"
              value={customColorValue}
              onChange={(e) => updateSettings({ editGridColor: e.target.value })}
              aria-label="Elegir color personalizado para la cuadrícula"
            />
          </div>
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">
            Onda de constelación al entrar en modo edición
          </span>
          <span className="sl-settings-desc">
            Anima las celdas en cascada desde la tarjeta activa (se desactiva si reduces el movimiento).
          </span>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={waveEnabled}
          aria-label="Onda de constelación al entrar en modo edición"
          className="sl-toggle"
          onClick={() => updateSettings({ editGridWave: !waveEnabled })}
        >
          <span className="sl-toggle-thumb" />
        </button>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label">Restablecer estilo de cuadrícula</span>
          <span className="sl-settings-desc">
            Vuelve a puntos discretos de 6 px, opacidad al 78 %, color automático y onda activa.
          </span>
        </div>
        <button
          type="button"
          className="sl-btn sl-btn--secondary sl-btn--sm"
          onClick={() => updateSettings({ ...DEFAULT_EDIT_GRID })}
        >
          <RotateCcw size={14} aria-hidden="true" />
          <span>Restablecer cuadrícula</span>
        </button>
      </div>
    </>
  );
}
