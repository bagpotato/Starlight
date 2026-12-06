import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ExternalLink, X } from 'lucide-react';
import { ipc } from '../ipc';
import {
  useButtonToPanelFlip,
  useSlidingHighlight,
} from '../theme/motionHooks';
import { DEFAULT_PROFILE_ID } from '../types/model';
import { AI_PANEL_TILE_ID, AI_PROVIDERS, aiPanelWidth, type AiProvider, useAiProvider } from './aiAssistant';
import './aiPanel.css';

export interface AiPanelProps {
  open: boolean;
  onClose: () => void;
  /** Opens the current assistant as a normal web card in the grid. */
  onOpenAsCard: (url: string) => void;
}

/**
 * Side panel with Claude or Gemini. The page is a real WebView2 tile (composited above the
 * base UI), so the panel reserves its column in the flex layout and reports the content
 * rect as an extra frame tile; the grid never sits under it.
 */
export function AiPanel({ open, onClose, onOpenAsCard }: AiPanelProps) {
  const [provider, setProvider] = useAiProvider();
  const contentRef = useRef<HTMLDivElement | null>(null);
  const headRef = useRef<HTMLElement | null>(null);
  const switchRef = useRef<HTMLDivElement | null>(null);
  const createdRef = useRef<AiProvider | null>(null);
  const [width, setWidth] = useState(() => aiPanelWidth(typeof window === 'undefined' ? 0 : window.innerWidth));

  // Animate only the header from the AI button origin so .sl-ai-panel-content stays transform-free (MEDIO 14).
  useButtonToPanelFlip(headRef, 'ai', open);
  const switchHighlight = useSlidingHighlight(switchRef, '[aria-checked="true"]', [
    provider,
    open,
  ]);

  useEffect(() => {
    const onResize = () => setWidth(aiPanelWidth(window.innerWidth));
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // Create the page the first time the panel opens; later just navigate on provider change.
  // Closing keeps it alive (hidden) so the conversation survives.
  useEffect(() => {
    if (!open) return;
    const url = AI_PROVIDERS[provider].url;
    if (createdRef.current === null) {
      createdRef.current = provider;
      // Always the default, non-private profile: the panel is never shown in a
      // private space and must not inherit whatever the host defaults to (MEDIO 14).
      void ipc.call('tile.create', { id: AI_PANEL_TILE_ID, url, profileId: DEFAULT_PROFILE_ID, private: false }).catch(() => {
        createdRef.current = null;
      });
    } else if (createdRef.current !== provider) {
      createdRef.current = provider;
      void ipc.call('tile.navigate', { id: AI_PANEL_TILE_ID, nav: { url } }).catch(() => {});
    }
  }, [open, provider]);

  useEffect(() => () => {
    ipc.setExtraTiles([]);
    if (createdRef.current !== null) void ipc.call('tile.destroy', { id: AI_PANEL_TILE_ID }).catch(() => {});
  }, []);

  useLayoutEffect(() => {
    if (!open) {
      ipc.setExtraTiles([]);
      return;
    }
    const el = contentRef.current;
    if (!el) return;
    const report = () => {
      const box = el.getBoundingClientRect();
      const rect = {
        x: Math.round(box.left),
        y: Math.round(box.top),
        w: Math.max(0, Math.round(box.width)),
        h: Math.max(0, Math.round(box.height)),
      };
      const visible = rect.w > 1 && rect.h > 1;
      ipc.setExtraTiles([
        { id: AI_PANEL_TILE_ID, rect, radius: 12, scale: 1, z: 20, visible, live: true, resizing: false },
      ]);
    };
    report();
    const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(report) : null;
    observer?.observe(el);
    window.addEventListener('resize', report);
    // The entrance animation only fades the frame (no transform on the content
    // box), but re-measure once it ends anyway: a transform never triggers the
    // ResizeObserver, so a stale first rect would otherwise stick (MEDIO 14).
    const panel = el.closest('.sl-ai-panel');
    panel?.addEventListener('animationend', report);
    panel?.addEventListener('animationcancel', report);
    panel?.addEventListener('transitionend', report);
    panel?.addEventListener('transitioncancel', report);
    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', report);
      panel?.removeEventListener('animationend', report);
      panel?.removeEventListener('animationcancel', report);
      panel?.removeEventListener('transitionend', report);
      panel?.removeEventListener('transitioncancel', report);
    };
  }, [open, width]);

  if (!open) return null;

  return (
    <aside className="sl-ai-panel" aria-label="Asistente de IA" style={{ width: `${width}px` }}>
      <header ref={headRef} className="sl-ai-panel-head">
        <div
          ref={switchRef}
          className="sl-ai-switch"
          data-sliding={switchHighlight.visible ? 'true' : undefined}
          role="radiogroup"
          aria-label="Asistente"
        >
          <span
            className="sl-ai-switch-pill"
            aria-hidden="true"
            data-visible={switchHighlight.visible ? 'true' : undefined}
            data-ready={switchHighlight.ready ? 'true' : undefined}
            style={{
              width: switchHighlight.width,
              height: switchHighlight.height,
              transform: `translate3d(${switchHighlight.x}px, ${switchHighlight.y}px, 0)`,
            }}
          />
          {(Object.keys(AI_PROVIDERS) as AiProvider[]).map((p) => (
            <button
              key={p}
              type="button"
              role="radio"
              aria-checked={provider === p}
              className="sl-ai-switch-btn"
              onClick={() => setProvider(p)}
            >
              {AI_PROVIDERS[p].label}
            </button>
          ))}
        </div>
        <div className="sl-ai-panel-actions">
          <button
            type="button"
            className="sl-titlebar-icon-btn"
            aria-label="Abrir como tarjeta"
            title="Abrir como tarjeta"
            onClick={() => onOpenAsCard(AI_PROVIDERS[provider].url)}
          >
            <ExternalLink size={15} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="sl-titlebar-icon-btn"
            aria-label="Cerrar asistente"
            title="Cerrar asistente"
            onClick={onClose}
          >
            <X size={15} aria-hidden="true" />
          </button>
        </div>
      </header>
      <div ref={contentRef} className="sl-ai-panel-content" data-testid="ai-panel-content">
        <p className="sl-ai-panel-hint">Cargando {AI_PROVIDERS[provider].label}…</p>
      </div>
    </aside>
  );
}
