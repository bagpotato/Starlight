import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { GripVertical, Plus, Search, X } from 'lucide-react';
import type { WidgetCard } from '../types/model';
import {
  WIDGET_CATALOG,
  type WidgetCategory,
  type WidgetManifest,
  type WidgetSizePreset,
} from './catalog';
import { WidgetHost, isBuiltinWidget } from './WidgetHost';
import { packageToCatalogEntry, useWidgetPackages } from './useWidgetPackages';
import './widgets.css';
import { useDialogFocus } from '../overlay/useDialogFocus';
import {
  consumePanelOrigin,
  useButtonToPanelFlip,
  useSlidingHighlight,
} from '../theme/motionHooks';

export interface WidgetGalleryProps {
  onAddWidget: (manifest: WidgetManifest, size: WidgetSizePreset) => void;
  onClose: () => void;
}

type CategoryFilter = 'Todos' | WidgetCategory;

const CATEGORIES: CategoryFilter[] = [
  'Todos',
  'Analítica',
  'Productividad',
  'Utilidades',
  'Instalados',
];

const SIZE_PRESETS: WidgetSizePreset[] = ['S', 'M', 'L'];

const NOOP_UPDATE = () => {
  // Preview instances inside the gallery do not persist edits.
};

export function WidgetGallery({ onAddWidget, onClose }: WidgetGalleryProps) {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const sheetRef = useRef<HTMLElement | null>(null);
  const filtersRef = useRef<HTMLDivElement | null>(null);
  const setSheetRef = useCallback(
    (el: HTMLElement | null) => {
      sheetRef.current = el;
      dialogFocusRef(el);
    },
    [dialogFocusRef],
  );
  const [originRect] = useState(() => consumePanelOrigin('widgets'));
  useButtonToPanelFlip(sheetRef, originRect);

  const [query, setQuery] = useState('');
  const [category, setCategory] = useState<CategoryFilter>('Todos');
  const filterHighlight = useSlidingHighlight(filtersRef, '.sl-wg-filter-pill.is-active', [category]);
  const [selectedSizes, setSelectedSizes] = useState<Record<string, WidgetSizePreset>>(
    () => {
      const initial: Record<string, WidgetSizePreset> = {};
      for (const manifest of WIDGET_CATALOG) {
        initial[manifest.id] = manifest.defaultSize;
      }
      return initial;
    },
  );

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const { state: installed } = useWidgetPackages();
  // Built-ins first, then installed, enabled packages: code widgets (live sandboxed preview)
  // and declarative cards (rendered by the shell). A package can never shadow a built-in id.
  const catalog = useMemo<WidgetManifest[]>(
    () => [
      ...WIDGET_CATALOG,
      ...installed.packages
        .filter((p) => p.enabled && (p.kind === 'code' || p.kind === 'declarative') && !isBuiltinWidget(p.id))
        .map(packageToCatalogEntry),
    ],
    [installed],
  );

  useEffect(() => {
    searchInputRef.current?.focus();
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose]);

  const filteredWidgets = useMemo(() => {
    const q = query.trim().toLowerCase();
    return catalog.filter((manifest) => {
      if (category !== 'Todos' && manifest.category !== category) {
        return false;
      }
      if (!q) return true;
      return (
        manifest.name.toLowerCase().includes(q) ||
        manifest.description.toLowerCase().includes(q) ||
        manifest.category.toLowerCase().includes(q)
      );
    });
  }, [catalog, category, query]);

  const handleSizeChange = (widgetId: string, size: WidgetSizePreset) => {
    setSelectedSizes((prev) => ({ ...prev, [widgetId]: size }));
  };

  return (
    <div
      className="sl-wg-backdrop"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <section
        className="sl-wg-sheet"
        ref={setSheetRef}
        role="dialog"
        aria-modal="true"
        aria-labelledby="sl-wg-title"
      >
        <header className="sl-wg-header">
          <div className="sl-wg-heading">
            <h2 id="sl-wg-title" className="sl-wg-title">
              Galería de widgets
            </h2>
            <p className="sl-wg-subtitle">
              Elige un tamaño y añade módulos interactivos a tu espacio.
            </p>
          </div>
          <button
            type="button"
            className="sl-wg-close"
            onClick={onClose}
            aria-label="Cerrar galería de widgets"
          >
            <X size={18} strokeWidth={2} />
          </button>
        </header>

        <div className="sl-wg-toolbar">
          <div className="sl-wg-search">
            <Search size={15} className="sl-wg-search-icon" aria-hidden="true" />
            <input
              ref={searchInputRef}
              type="search"
              className="sl-wg-search-input"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Buscar widgets…"
              aria-label="Buscar widgets"
            />
          </div>

          <div
            ref={filtersRef}
            className="sl-wg-filters"
            role="group"
            aria-label="Filtrar por categoría"
            data-pill-visible={filterHighlight.visible ? 'true' : undefined}
          >
            <span
              className="sl-wg-filter-pill-bg"
              aria-hidden="true"
              data-ready={filterHighlight.ready ? 'true' : undefined}
              style={{
                width: filterHighlight.width,
                height: filterHighlight.height,
                transform: `translate3d(${filterHighlight.x}px, ${filterHighlight.y}px, 0)`,
                opacity: filterHighlight.visible ? 1 : 0,
              }}
            />
            {CATEGORIES.map((cat) => {
              const active = category === cat;
              return (
                <button
                  key={cat}
                  type="button"
                  className={`sl-wg-filter-pill${active ? ' is-active' : ''}`}
                  aria-pressed={active}
                  onClick={() => setCategory(cat)}
                >
                  {cat}
                </button>
              );
            })}
          </div>
        </div>

        <div className="sl-wg-body">
          {filteredWidgets.length === 0 ? (
            <div className="sl-wg-empty">
              <p className="sl-wg-empty-text">
                No se encontraron widgets para «{query.trim()}».
              </p>
              <button
                type="button"
                className="sl-wg-reset-btn"
                onClick={() => {
                  setQuery('');
                  setCategory('Todos');
                }}
              >
                Mostrar todos
              </button>
            </div>
          ) : (
            <div className="sl-wg-grid">
              {filteredWidgets.map((manifest, idx) => {
                const size = selectedSizes[manifest.id] ?? manifest.defaultSize;
                const packaged = !isBuiltinWidget(manifest.id);
                const dims = manifest.sizes[size];
                const previewCard: WidgetCard = {
                  id: `preview-${manifest.id}`,
                  kind: 'widget',
                  widgetId: manifest.id,
                  title: manifest.name,
                  pill: manifest.defaultPill,
                  instanceSettings: manifest.defaultSettings,
                };

                return (
                  <article
                    key={manifest.id}
                    className="sl-wg-item"
                    style={{ '--sl-stagger-i': Math.min(idx, 12) } as CSSProperties}
                  >
                    <div className="sl-wg-preview-stage">
                      <div className={`sl-wg-preview-card sl-wg-preview-card--${size.toLowerCase()}`}>
                        <div className="sl-wg-preview-header">
                          <span className="sl-wg-preview-title">
                            <GripVertical
                              size={12}
                              className="sl-wg-preview-grip"
                              aria-hidden="true"
                            />
                            {manifest.name}
                          </span>
                          {manifest.defaultPill ? (
                            <span className="sl-wg-preview-pill">
                              {manifest.defaultPill}
                            </span>
                          ) : null}
                        </div>
                        <div className="sl-wg-preview-content">
                          <WidgetHost
                            card={previewCard}
                            onUpdateSettings={NOOP_UPDATE}
                            compact
                            preview={packaged}
                            livePreview={packaged}
                            gridSize={manifest.sizes.S}
                          />
                        </div>
                      </div>
                    </div>

                    <div className="sl-wg-item-info">
                      <div className="sl-wg-item-top">
                        <h3 className="sl-wg-item-name">{manifest.name}</h3>
                        <span className="sl-wg-item-cat">{manifest.category}</span>
                      </div>
                      <p className="sl-wg-item-desc">{manifest.description}</p>
                    </div>

                    <div className="sl-wg-item-actions">
                      <div className="sl-wg-size-group">
                        <div
                          className="sl-wg-size-toggle"
                          role="group"
                          aria-label={`Tamaño para ${manifest.name}`}
                        >
                          {SIZE_PRESETS.map((preset) => {
                            const isSelected = size === preset;
                            return (
                              <button
                                key={preset}
                                type="button"
                                className={`sl-wg-size-btn${isSelected ? ' is-selected' : ''}`}
                                aria-pressed={isSelected}
                                onClick={() => handleSizeChange(manifest.id, preset)}
                              >
                                {preset}
                              </button>
                            );
                          })}
                        </div>
                        <span className="sl-wg-dims-badge sl-tabular">
                          {dims.w} × {dims.h}
                        </span>
                      </div>

                      <button
                        type="button"
                        className="sl-wg-add-btn"
                        onClick={() => onAddWidget(manifest, size)}
                      >
                        <Plus size={15} strokeWidth={2.2} aria-hidden="true" />
                        Añadir
                      </button>
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
