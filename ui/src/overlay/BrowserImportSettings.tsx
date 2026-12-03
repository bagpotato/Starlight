import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { Download, Info, RefreshCw, X } from 'lucide-react';
import { ipc } from '../ipc';
import { IpcError } from '../ipc/client';
import { useStarlightStore } from '../store/useStarlightStore';
import type { BrowserImportProgress, BrowserImportReport, BrowserProfile } from '../types/contracts';
import './browserImport.css';

const BROWSER_NAMES: Record<BrowserProfile['browser'], string> = {
  chrome: 'Chrome',
  edge: 'Edge',
  firefox: 'Firefox',
};

/** `import.run` can take minutes on a large history. */
const RUN_TIMEOUT_MS = 30 * 60_000;

const nf = new Intl.NumberFormat('es-ES');

function plural(n: number, one: string, many: string): string {
  return `${nf.format(n)} ${n === 1 ? one : many}`;
}

/** Spanish text for an `import.*` failure (codes from the host / sl-import). */
export function importErrorText(e: unknown): string {
  const code = e instanceof IpcError ? e.code : '';
  switch (code) {
    case 'privateProfile':
      return 'No se puede importar en un perfil privado.';
    case 'cancelled':
      return 'Importación cancelada. Lo que ya se había importado se conserva.';
    case 'busy':
      return 'Ya hay una importación en curso.';
    case 'notFound':
      return 'No se encontró ese perfil. Vuelve a buscar navegadores.';
    case 'invalidProfile':
      return 'La carpeta de ese perfil del navegador ya no existe.';
    case 'forbidden':
      return 'La importación solo se puede iniciar desde Ajustes.';
    default:
      return 'No se pudo completar la importación.';
  }
}

/** One-sentence summary of a finished import (also announced by screen readers). */
export function importSummary(r: BrowserImportReport): string {
  const parts: string[] = [];
  if (r.bookmarksImported > 0) {
    parts.push(`${plural(r.bookmarksImported, 'marcador', 'marcadores')} en ${plural(r.foldersImported, 'carpeta', 'carpetas')}`);
  }
  if (r.historyImported > 0) {
    parts.push(plural(r.historyImported, 'entrada del historial', 'entradas del historial'));
  }
  const source = `${BROWSER_NAMES[r.browser]} (${r.profileName})`;
  const head = parts.length > 0 ? `Importado desde ${source}: ${parts.join(' y ')}.` : `No había nada nuevo que importar desde ${source}.`;
  const skipped = r.bookmarksSkipped + r.historySkipped;
  return skipped > 0 ? `${head} Se omitieron ${plural(skipped, 'elemento', 'elementos')} repetidos o no válidos.` : head;
}

function progressText(p: BrowserImportProgress | null): string {
  if (!p) return 'Preparando la importación…';
  switch (p.stage) {
    case 'bookmarks':
      return 'Importando marcadores…';
    case 'history':
      return p.total !== null && p.total > 0
        ? `Importando historial: ${nf.format(Math.min(p.done, p.total))} de ${nf.format(p.total)}`
        : `Importando historial: ${nf.format(p.done)}`;
    case 'done':
      return 'Terminando…';
  }
}

function progressRatio(p: BrowserImportProgress | null): number | null {
  if (p?.stage === 'done') return 1;
  if (p?.stage === 'history' && p.total !== null && p.total > 0) return Math.min(1, p.done / p.total);
  return null;
}

type Outcome = { kind: 'ok'; report: BrowserImportReport } | { kind: 'error'; message: string };

/**
 * Ajustes → importar marcadores e historial desde Chrome, Edge o Firefox (one-way, `sl-import`).
 *
 * The host only reads `Bookmarks` / `History` / `places.sqlite` (copied first, never cookies or
 * passwords) and refuses private profiles. Self-contained: no props, mounted by SettingsSheet.
 */
export function BrowserImportSettings() {
  const profiles = useStarlightStore((s) => s.profiles);
  const regular = useMemo(() => profiles.filter((p) => !p.private), [profiles]);
  const [sources, setSources] = useState<BrowserProfile[] | null>(null);
  const [detectError, setDetectError] = useState<string | null>(null);
  const [sourceIdx, setSourceIdx] = useState(0);
  const [targetId, setTargetId] = useState<string>(regular[0]?.id ?? 'default');
  const [bookmarks, setBookmarks] = useState(true);
  const [history, setHistory] = useState(true);
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<BrowserImportProgress | null>(null);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const mounted = useRef(true);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const detect = useCallback(async () => {
    setSources(null);
    setDetectError(null);
    try {
      const list = await ipc.call('import.detectBrowsers', {}, 30_000);
      if (!mounted.current) return;
      setSources(list);
      setSourceIdx(0);
    } catch {
      if (!mounted.current) return;
      setSources([]);
      setDetectError('No se pudieron buscar otros navegadores.');
    }
  }, []);

  useEffect(() => {
    void detect();
  }, [detect]);

  // The target must stay a regular (non-private) profile.
  useEffect(() => {
    if (!regular.some((p) => p.id === targetId)) setTargetId(regular[0]?.id ?? 'default');
  }, [regular, targetId]);

  const source = sources?.[sourceIdx] ?? null;
  const canBookmarks = source?.hasBookmarks ?? false;
  const canHistory = source?.hasHistory ?? false;
  const wantBookmarks = bookmarks && canBookmarks;
  const wantHistory = history && canHistory;

  const run = async () => {
    if (!source || running || (!wantBookmarks && !wantHistory)) return;
    setRunning(true);
    setProgress(null);
    setOutcome(null);
    const off = ipc.onEvent('import.progress', (p) => {
      if (mounted.current) setProgress(p);
    });
    try {
      const report = await ipc.call(
        'import.run',
        {
          targetProfileId: targetId,
          browser: source.browser,
          profileId: source.id,
          scope: { bookmarks: wantBookmarks, history: wantHistory },
          ...(wantBookmarks ? { targetFolderName: `Importado de ${BROWSER_NAMES[source.browser]}` } : {}),
        },
        RUN_TIMEOUT_MS,
      );
      if (mounted.current) setOutcome({ kind: 'ok', report });
    } catch (e) {
      if (mounted.current) setOutcome({ kind: 'error', message: importErrorText(e) });
    } finally {
      off();
      if (mounted.current) setRunning(false);
    }
  };

  const cancel = async () => {
    try {
      await ipc.call('import.cancel', {});
    } catch {
      // The run's own reply reports the outcome.
    }
  };

  const ratio = progressRatio(progress);

  return (
    <section className="sl-settings-section" aria-labelledby="sl-import-title">
      <h4 id="sl-import-title" className="sl-settings-section-title">
        Importar desde otro navegador
      </h4>
      <div className="sl-info-banner">
        <Info size={18} style={{ flexShrink: 0, marginTop: 2 }} aria-hidden="true" />
        <p style={{ margin: 0 }}>
          Copia marcadores e historial de Chrome, Edge o Firefox. Starlight solo lee una copia de esos archivos: nunca
          toca contraseñas, cookies ni tarjetas, y el otro navegador no cambia.
        </p>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <label className="sl-settings-label" htmlFor="sl-import-source">
            Navegador y perfil
          </label>
          <span className="sl-settings-desc">
            {sources === null
              ? 'Buscando navegadores…'
              : (detectError ?? (sources.length === 0 ? 'No se encontró Chrome, Edge ni Firefox en este equipo.' : source?.path))}
          </span>
        </div>
        <div className="sl-inline-actions">
          <select
            id="sl-import-source"
            className="sl-select"
            value={sourceIdx}
            disabled={running || !sources || sources.length === 0}
            onChange={(e) => setSourceIdx(Number(e.target.value))}
          >
            {(sources ?? []).map((s, i) => (
              <option key={`${s.browser}:${s.id}`} value={i}>
                {BROWSER_NAMES[s.browser]} · {s.displayName}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="sl-icon-btn"
            aria-label="Volver a buscar navegadores"
            disabled={running || sources === null}
            onClick={() => void detect()}
          >
            <RefreshCw size={15} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <label className="sl-settings-label" htmlFor="sl-import-target">
            Perfil de Starlight
          </label>
          <span className="sl-settings-desc">Los espacios privados no guardan nada importado.</span>
        </div>
        <select
          id="sl-import-target"
          className="sl-select"
          value={targetId}
          disabled={running}
          onChange={(e) => setTargetId(e.target.value)}
        >
          {regular.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
      </div>

      <fieldset className="sl-settings-row" style={{ border: 0, margin: 0, display: 'block' }} disabled={running}>
        <legend className="sl-settings-label">Qué importar</legend>
        <label className="sl-check-row">
          <input type="checkbox" checked={wantBookmarks} disabled={!canBookmarks} onChange={(e) => setBookmarks(e.target.checked)} />
          <span>
            <span className="sl-settings-label">Marcadores</span>
            <span className="sl-settings-desc">
              {source && !canBookmarks ? 'Este perfil no tiene marcadores.' : 'Se guardan en una carpeta nueva con el nombre del navegador.'}
            </span>
          </span>
        </label>
        <label className="sl-check-row">
          <input type="checkbox" checked={wantHistory} disabled={!canHistory} onChange={(e) => setHistory(e.target.checked)} />
          <span>
            <span className="sl-settings-label">Historial</span>
            <span className="sl-settings-desc">
              {source && !canHistory ? 'Este perfil no tiene historial.' : 'Hasta 100.000 visitas recientes.'}
            </span>
          </span>
        </label>
      </fieldset>

      <div className="sl-inline-actions">
        {running ? (
          <button type="button" className="sl-btn sl-btn--secondary" onClick={() => void cancel()}>
            <X size={15} aria-hidden="true" />
            <span>Cancelar importación</span>
          </button>
        ) : (
          <button
            type="button"
            className="sl-btn sl-btn--primary"
            disabled={!source || (!wantBookmarks && !wantHistory)}
            onClick={() => void run()}
          >
            <Download size={15} aria-hidden="true" />
            <span>Importar</span>
          </button>
        )}
      </div>

      {running ? (
        <div className="sl-import-progress">
          <div className="sl-import-progress-meta">
            <span id="sl-import-progress-label">{progressText(progress)}</span>
            {ratio !== null ? <span>{Math.round(ratio * 100)} %</span> : null}
          </div>
          <div
            className="sl-import-track"
            role="progressbar"
            aria-labelledby="sl-import-progress-label"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={ratio !== null ? Math.round(ratio * 100) : undefined}
            aria-valuetext={progressText(progress)}
          >
            <div
              className={ratio === null ? 'sl-import-bar sl-import-bar--indeterminate' : 'sl-import-bar'}
              style={ratio === null ? undefined : ({ '--sl-import-ratio': String(ratio) } as CSSProperties)}
            />
          </div>
        </div>
      ) : null}

      <div aria-live="polite" role="status">
        {outcome?.kind === 'ok' ? (
          <div className="sl-import-summary" data-testid="import-summary">
            <span>{importSummary(outcome.report)}</span>
            {outcome.report.errors.length > 0 ? (
              <>
                <span className="sl-settings-desc">Algunas partes no se pudieron leer:</span>
                <ul>
                  {outcome.report.errors.slice(0, 5).map((e, i) => (
                    <li key={i}>{e}</li>
                  ))}
                </ul>
              </>
            ) : null}
          </div>
        ) : null}
        {outcome?.kind === 'error' ? (
          <div className="sl-import-summary sl-import-summary--error" data-testid="import-summary">
            <span>{outcome.message}</span>
          </div>
        ) : null}
      </div>
    </section>
  );
}
