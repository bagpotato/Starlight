import React, { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import { FolderPlus, Globe, LayoutGrid, Pencil, Plus } from 'lucide-react';
import { usePresence } from '../theme/motionHooks';
import './gooeyMenu.css';

export interface GooeyMenuProps {
  editMode: boolean;
  onAddWebCard: (triggerEl: HTMLButtonElement) => void;
  onOpenWidgets: (triggerEl: HTMLButtonElement) => void;
  onToggleEditMode: () => void;
  onCreateSpace: () => void;
}

interface GooeyActionItem {
  id: string;
  label: string;
  title: string;
  icon: React.ReactNode;
  active?: boolean;
  onSelect: (el: HTMLButtonElement) => void;
}

export function GooeyMenu({
  editMode,
  onAddWebCard,
  onOpenWidgets,
  onToggleEditMode,
  onCreateSpace,
}: GooeyMenuProps) {
  const [open, setOpen] = useState(false);
  const { mounted, phase } = usePresence(open, 210);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const toggleRef = useRef<HTMLButtonElement | null>(null);
  const menuId = useId();
  const localFilterId = `sl-gooey-filter-${useId().replace(/:/g, '')}`;
  const [hasGlobalFilter, setHasGlobalFilter] = useState<boolean>(() =>
    typeof document !== 'undefined' ? Boolean(document.getElementById('sl-gooey-filter')) : true,
  );

  useLayoutEffect(() => {
    setHasGlobalFilter(Boolean(document.getElementById('sl-gooey-filter')));
  }, []);

  useEffect(() => {
    if (!open) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      toggleRef.current?.focus();
    };

    const handleMouseDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (rootRef.current && target && !rootRef.current.contains(target)) {
        setOpen(false);
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    document.addEventListener('mousedown', handleMouseDown);
    return () => {
      window.removeEventListener('keydown', handleKeyDown, true);
      document.removeEventListener('mousedown', handleMouseDown);
    };
  }, [open]);

  const actions: GooeyActionItem[] = [
    {
      id: 'web',
      label: 'Nueva tarjeta web',
      title: 'Buscar o nueva web (Ctrl+K)',
      icon: <Globe size={14} aria-hidden="true" />,
      onSelect: (el) => onAddWebCard(el),
    },
    {
      id: 'widgets',
      label: 'Añadir widget',
      title: 'Galería de widgets',
      icon: <LayoutGrid size={14} aria-hidden="true" />,
      onSelect: (el) => onOpenWidgets(el),
    },
    {
      id: 'edit',
      label: 'Modo edición',
      title: 'Modo edición (Ctrl+E)',
      icon: <Pencil size={14} aria-hidden="true" />,
      active: editMode,
      onSelect: () => onToggleEditMode(),
    },
    {
      id: 'space',
      label: 'Nuevo espacio',
      title: 'Crear nuevo espacio',
      icon: <FolderPlus size={14} aria-hidden="true" />,
      onSelect: () => onCreateSpace(),
    },
  ];

  const expandedPhase = mounted ? phase : 'exit';

  return (
    <div
      ref={rootRef}
      className="sl-gooey-menu"
      data-open={open ? 'true' : undefined}
      data-phase={expandedPhase}
      style={{ '--sl-gooey-count': actions.length } as React.CSSProperties}
    >
      {!hasGlobalFilter ? (
        <svg className="sl-gooey-local-defs" aria-hidden="true" width="0" height="0">
          <defs>
            <filter id={localFilterId}>
              <feGaussianBlur in="SourceGraphic" stdDeviation="5.5" result="blur" />
              <feColorMatrix
                in="blur"
                mode="matrix"
                values="1 0 0 0 0  0 1 0 0 0  0 0 1 0 0  0 0 0 20 -9"
                result="goo"
              />
              <feComposite in="SourceGraphic" in2="goo" operator="atop" />
            </filter>
          </defs>
        </svg>
      ) : null}

      {/* Filtered metaball backdrop layer (purely visual; crisp icons render above) */}
      <div
        className="sl-gooey-metaballs"
        aria-hidden="true"
        style={hasGlobalFilter ? undefined : { filter: `url(#${localFilterId})` }}
      >
        <span className="sl-gooey-ball-anchor" />
        {mounted
          ? actions.map((action, idx) => (
              <span
                key={action.id}
                className="sl-gooey-ball"
                data-active={action.active ? 'true' : undefined}
                style={{ '--gooey-i': idx + 1 } as React.CSSProperties}
              />
            ))
          : null}
      </div>

      {/* Unfiltered foreground interactive buttons aligned to the exact same coordinates */}
      <div className="sl-gooey-fg">
        <button
          ref={toggleRef}
          type="button"
          className="sl-gooey-toggle"
          aria-label="Acciones rápidas"
          aria-expanded={open}
          aria-controls={menuId}
          title="Acciones rápidas"
          onClick={() => setOpen((v) => !v)}
        >
          <Plus size={15} aria-hidden="true" />
        </button>

        {mounted ? (
          <div id={menuId} className="sl-gooey-items" role="group" aria-label="Acciones rápidas">
            {actions.map((action, idx) => (
              <button
                key={action.id}
                type="button"
                className="sl-gooey-item"
                data-active={action.active ? 'true' : undefined}
                aria-label={action.label}
                aria-pressed={action.id === 'edit' ? Boolean(action.active) : undefined}
                title={action.title}
                style={{ '--gooey-i': idx + 1 } as React.CSSProperties}
                onClick={(e) => {
                  const btn = e.currentTarget;
                  setOpen(false);
                  action.onSelect(btn);
                }}
              >
                {action.icon}
              </button>
            ))}
          </div>
        ) : null}
      </div>
    </div>
  );
}
