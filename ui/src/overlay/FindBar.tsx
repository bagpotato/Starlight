import { useEffect, useRef, useState } from 'react';
import { CaseSensitive, ChevronDown, ChevronUp, Search, X } from 'lucide-react';
import { ipc } from '../ipc';
import { useStarlightStore } from '../store/useStarlightStore';
import { usePresence } from '../theme/motionHooks';

/**
 * Find in page (Ctrl+F) for one web card, over `tile.find` (WebView2's Find API with its own
 * highlighting; the default find dialog is suppressed). Enter / Shift+Enter: next / previous;
 * Esc closes and clears the highlights.
 */
export function FindBar() {
  const findCardId = useStarlightStore((s) => s.findCardId);
  const title = useStarlightStore((s) => (s.findCardId ? (s.webTiles[s.findCardId]?.title ?? '') : ''));
  const closeFind = useStarlightStore((s) => s.closeFind);
  const [query, setQuery] = useState('');
  const [matchCase, setMatchCase] = useState(false);
  const [matches, setMatches] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const seq = useRef(0);
  const { mounted, phase } = usePresence(Boolean(findCardId), 170);

  useEffect(() => {
    if (!findCardId) return;
    inputRef.current?.focus();
    inputRef.current?.select();
  }, [findCardId]);

  const run = (q: string, forward: boolean, caseSensitive = matchCase) => {
    if (!findCardId) return;
    const n = ++seq.current;
    void ipc
      .call('tile.find', { id: findCardId, query: q, forward, matchCase: caseSensitive })
      .then((r) => {
        if (n !== seq.current) return;
        setError(null);
        setMatches(q ? (typeof r?.matches === 'number' ? r.matches : 0) : null);
      })
      .catch((e: unknown) => {
        if (n !== seq.current) return;
        setMatches(null);
        setError(e instanceof Error ? e.message : 'No se pudo buscar en esta página');
      });
  };

  // Typing searches (debounced); a new term restarts the search.
  useEffect(() => {
    const t = setTimeout(() => run(query, true), 150);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query, findCardId]);

  if (!mounted) return null;

  const countText = error
    ? error
    : matches === null
      ? ''
      : matches === 1
        ? '1 coincidencia'
        : `${matches} coincidencias`;

  return (
    <section
      className="sl-findbar sl-fold-panel"
      data-hit-region="true"
      data-phase={phase}
      role="search"
      aria-label={`Buscar en la página${title ? `: ${title}` : ''}`}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          closeFind();
        }
      }}
    >
      <Search size={14} aria-hidden="true" className="sl-findbar-icon" />
      <input
        ref={inputRef}
        className="sl-findbar-input"
        type="search"
        value={query}
        placeholder="Buscar en la página"
        aria-label="Texto a buscar"
        onChange={(e) => setQuery(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            run(query, !e.shiftKey);
          }
        }}
      />
      <span className="sl-findbar-count sl-tabular" role="status" aria-live="polite">
        {countText ? (
          <span
            key={error ? `err-${error}` : `m-${matches}-${query}`}
            className="sl-findbar-count-pill"
          >
            {countText}
          </span>
        ) : null}
      </span>
      <button
        type="button"
        className="sl-icon-btn"
        aria-pressed={matchCase}
        aria-label="Distinguir mayúsculas y minúsculas"
        title="Distinguir mayúsculas y minúsculas"
        data-active={matchCase ? 'true' : undefined}
        onClick={() => {
          const next = !matchCase;
          setMatchCase(next);
          run(query, true, next);
        }}
      >
        <CaseSensitive size={15} aria-hidden="true" />
      </button>
      <button type="button" className="sl-icon-btn" aria-label="Anterior (Mayús+Intro)" onClick={() => run(query, false)} disabled={!query}>
        <ChevronUp size={15} aria-hidden="true" />
      </button>
      <button type="button" className="sl-icon-btn" aria-label="Siguiente (Intro)" onClick={() => run(query, true)} disabled={!query}>
        <ChevronDown size={15} aria-hidden="true" />
      </button>
      <button type="button" className="sl-icon-btn" aria-label="Cerrar búsqueda (Esc)" onClick={() => closeFind()}>
        <X size={15} aria-hidden="true" />
      </button>
    </section>
  );
}
