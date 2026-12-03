import React, { useState } from 'react';
import { LayoutGrid, Search, Sparkles } from 'lucide-react';
import './base.css';

export interface EmptySpaceStateProps {
  onOpenUrl: (queryOrUrl: string) => void;
  onAddWidget: () => void;
  onUseTemplate: () => void;
}

const CONSTELLATION_LIT = new Set([1, 2, 5, 6, 9, 10, 14]);

export function EmptySpaceState({
  onOpenUrl,
  onAddWidget,
  onUseTemplate,
}: EmptySpaceStateProps) {
  const [query, setQuery] = useState('');

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    const trimmed = query.trim();
    if (!trimmed) return;
    onOpenUrl(trimmed);
    setQuery('');
  };

  return (
    <div className="sl-empty-space">
      <div className="sl-empty-space-card">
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
