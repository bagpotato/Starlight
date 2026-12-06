import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import {
  Copy,
  ExternalLink,
  Maximize2,
  Moon,
  Play,
  RefreshCw,
  Terminal,
  Trash2,
  Volume2,
  VolumeX,
} from 'lucide-react';
import { ipc } from '../ipc';
import { safeAccent } from '../security/css';
import { sanitizeNavigationUrl } from '../security/url';
import { computeCardOwners, useStarlightStore } from '../store/useStarlightStore';
import { useSlidingHighlight } from '../theme/motionHooks';

export function ContextMenu() {
  const contextMenu = useStarlightStore((s) => s.contextMenu);
  const spaces = useStarlightStore((s) => s.spaces);
  const activeSpaceId = useStarlightStore((s) => s.activeSpaceId);
  const cards = useStarlightStore((s) => s.cards);
  const webTiles = useStarlightStore((s) => s.webTiles);
  const focusedCardId = useStarlightStore((s) => s.focusedCardId);

  const setContextMenu = useStarlightStore((s) => s.setContextMenu);
  const addWebCard = useStarlightStore((s) => s.addWebCard);
  const setFocusedCard = useStarlightStore((s) => s.setFocusedCard);
  const navigateCard = useStarlightStore((s) => s.navigateCard);
  const toggleMuteCard = useStarlightStore((s) => s.toggleMuteCard);
  const suspendCard = useStarlightStore((s) => s.suspendCard);
  const resumeCard = useStarlightStore((s) => s.resumeCard);
  const closeCard = useStarlightStore((s) => s.closeCard);
  const pushToast = useStarlightStore((s) => s.pushToast);

  const menuRef = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number; origin: string; quadrant: string }>({
    left: 0,
    top: 0,
    origin: 'top left',
    quadrant: 'top-left',
  });
  const [hoveredItem, setHoveredItem] = useState<string | null>(null);

  const sortedSpaces = useMemo(
    () => [...spaces].sort((a, b) => (a.order ?? 0) - (b.order ?? 0)),
    [spaces],
  );

  // Links may only be opened in spaces of the same profile as the source
  // card, so a private page can never leak a URL into a normal space.
  const otherSpaces = useMemo(() => {
    if (!contextMenu) return [];
    const ownerSpaceId = computeCardOwners({ spaces, cards }).get(contextMenu.id) ?? activeSpaceId;
    const ownerProfile = spaces.find((s) => s.id === ownerSpaceId)?.profileId;
    return sortedSpaces.filter((s) => s.id !== ownerSpaceId && s.profileId === ownerProfile);
  }, [contextMenu, spaces, cards, sortedSpaces, activeSpaceId]);

  const hoverHighlight = useSlidingHighlight(
    menuRef,
    '[data-context-hover="true"]',
    [hoveredItem, contextMenu?.id, contextMenu?.linkUrl, otherSpaces.length],
  );

  useLayoutEffect(() => {
    if (!contextMenu) return;
    const el = menuRef.current;
    const width = el?.offsetWidth || 256;
    const height = el?.offsetHeight || 280;
    const margin = 10;
    const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
    const vh = typeof window !== 'undefined' ? window.innerHeight : 720;

    const left = Math.max(margin, Math.min(contextMenu.x, vw - width - margin));
    const top = Math.max(margin, Math.min(contextMenu.y, vh - height - margin));
    const originX = Math.max(0, Math.min(width, contextMenu.x - left));
    const originY = Math.max(0, Math.min(height, contextMenu.y - top));
    const quadrant = `${originY > height / 2 ? 'bottom' : 'top'}-${originX > width / 2 ? 'right' : 'left'}`;
    setPos({
      left: Math.round(left),
      top: Math.round(top),
      origin: `${Math.round(originX)}px ${Math.round(originY)}px`,
      quadrant,
    });
    setHoveredItem(null);
  }, [contextMenu]);

  useEffect(() => {
    if (!contextMenu) return;
    // Capture phase: the menu consumes Esc before grid/base handlers see it.
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) {
        e.preventDefault();
        e.stopPropagation();
        setContextMenu(null);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [contextMenu, setContextMenu]);

  if (!contextMenu) return null;

  const card = cards[contextMenu.id];
  const runtime = webTiles[contextMenu.id];
  const isMuted = runtime?.muted ?? (card?.kind === 'web' ? Boolean(card.muted) : false);
  const isSuspended = card?.kind === 'web' ? Boolean(card.suspended) : false;
  const isFocused = focusedCardId === contextMenu.id;

  const close = () => setContextMenu(null);
  const linkUrl = sanitizeNavigationUrl(contextMenu.linkUrl) ?? undefined;

  const handleCopyLink = () => {
    if (!linkUrl) return;
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(linkUrl).catch(() => {});
    }
    pushToast({ message: 'Enlace copiado al portapapeles' });
    close();
  };

  return (
    <div
      className="sl-overlay-backdrop sl-overlay-backdrop--transparent"
      data-hit-region="true"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          close();
        }
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        close();
      }}
    >
      <div
        ref={menuRef}
        className="sl-context-menu"
        data-hit-region="true"
        data-quadrant={pos.quadrant}
        data-pill-visible={hoverHighlight.visible ? 'true' : undefined}
        role="menu"
        aria-label="Menú contextual de tarjeta"
        style={{ left: pos.left, top: pos.top, transformOrigin: pos.origin }}
        onMouseLeave={() => setHoveredItem(null)}
      >
        <span
          className="sl-context-hover-pill"
          aria-hidden="true"
          data-danger={hoveredItem === 'close' ? 'true' : undefined}
          data-ready={hoverHighlight.ready ? 'true' : undefined}
          style={{
            width: hoverHighlight.width,
            height: hoverHighlight.height,
            transform: `translate3d(${hoverHighlight.x}px, ${hoverHighlight.y}px, 0)`,
            opacity: hoverHighlight.visible ? 1 : 0,
          }}
        />
        {linkUrl && (
          <>
            <button
              type="button"
              role="menuitem"
              className="sl-context-item"
              data-context-hover={hoveredItem === 'open-link' ? 'true' : undefined}
              style={{ '--sl-stagger-i': 0 } as CSSProperties}
              onMouseEnter={() => setHoveredItem('open-link')}
              onClick={() => {
                addWebCard(linkUrl!);
                close();
              }}
            >
              <ExternalLink size={15} aria-hidden="true" />
              <span>Abrir enlace en tarjeta nueva</span>
            </button>

            {otherSpaces.length > 0 && (
              <div className="sl-context-spaces-group" style={{ '--sl-stagger-i': 1 } as CSSProperties}>
                <div className="sl-context-spaces-label">Abrir en otro espacio</div>
                <div className="sl-context-spaces">
                  {otherSpaces.map((space) => (
                    <button
                      key={space.id}
                      type="button"
                      role="menuitem"
                      className="sl-context-space-chip"
                      onMouseEnter={() => setHoveredItem(null)}
                      onClick={() => {
                        addWebCard(linkUrl!, { spaceId: space.id });
                        pushToast({ message: `Enlace abierto en ${space.name}` });
                        close();
                      }}
                    >
                      <span className="sl-space-dot" style={{ backgroundColor: safeAccent(space.accent) }} />
                      <span>{space.name}</span>
                    </button>
                  ))}
                </div>
              </div>
            )}

            <button
              type="button"
              role="menuitem"
              className="sl-context-item"
              data-context-hover={hoveredItem === 'copy-link' ? 'true' : undefined}
              style={{ '--sl-stagger-i': otherSpaces.length > 0 ? 2 : 1 } as CSSProperties}
              onMouseEnter={() => setHoveredItem('copy-link')}
              onClick={handleCopyLink}
            >
              <Copy size={15} aria-hidden="true" />
              <span>Copiar enlace</span>
            </button>

            <div className="sl-context-sep" role="separator" />
          </>
        )}

        <button
          type="button"
          role="menuitem"
          className="sl-context-item"
          data-context-hover={hoveredItem === 'focus' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 3 : 0 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('focus')}
          onClick={() => {
            setFocusedCard(isFocused ? null : contextMenu.id);
            close();
          }}
        >
          <Maximize2 size={15} aria-hidden="true" />
          <span>{isFocused ? 'Salir de modo foco' : 'Modo foco'}</span>
        </button>

        <button
          type="button"
          role="menuitem"
          className="sl-context-item"
          data-context-hover={hoveredItem === 'reload' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 4 : 1 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('reload')}
          onClick={() => {
            navigateCard(contextMenu.id, 'reload');
            close();
          }}
        >
          <RefreshCw size={15} aria-hidden="true" />
          <span>Recargar</span>
        </button>

        <button
          type="button"
          role="menuitem"
          className="sl-context-item"
          data-context-hover={hoveredItem === 'mute' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 5 : 2 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('mute')}
          onClick={() => {
            toggleMuteCard(contextMenu.id);
            close();
          }}
        >
          {isMuted ? (
            <Volume2 size={15} aria-hidden="true" />
          ) : (
            <VolumeX size={15} aria-hidden="true" />
          )}
          <span>{isMuted ? 'Activar sonido' : 'Silenciar'}</span>
        </button>

        <button
          type="button"
          role="menuitem"
          className="sl-context-item"
          data-context-hover={hoveredItem === 'suspend' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 6 : 3 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('suspend')}
          onClick={() => {
            if (isSuspended) {
              resumeCard(contextMenu.id);
            } else {
              suspendCard(contextMenu.id);
            }
            close();
          }}
        >
          {isSuspended ? (
            <Play size={15} aria-hidden="true" />
          ) : (
            <Moon size={15} aria-hidden="true" />
          )}
          <span>{isSuspended ? 'Reanudar tarjeta' : 'Suspender tarjeta'}</span>
        </button>

        <button
          type="button"
          role="menuitem"
          className="sl-context-item"
          data-context-hover={hoveredItem === 'devtools' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 7 : 4 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('devtools')}
          onClick={() => {
            void ipc.call('tile.devtools', { id: contextMenu.id }).catch(() => {});
            close();
          }}
        >
          <Terminal size={15} aria-hidden="true" />
          <span>Inspeccionar</span>
        </button>

        <div className="sl-context-sep" role="separator" />

        <button
          type="button"
          role="menuitem"
          className="sl-context-item sl-context-item--danger"
          data-context-hover={hoveredItem === 'close' ? 'true' : undefined}
          style={{ '--sl-stagger-i': linkUrl ? 8 : 5 } as CSSProperties}
          onMouseEnter={() => setHoveredItem('close')}
          onClick={() => {
            closeCard(contextMenu.id);
            close();
          }}
        >
          <Trash2 size={15} aria-hidden="true" />
          <span>Cerrar tarjeta</span>
        </button>
      </div>
    </div>
  );
}
