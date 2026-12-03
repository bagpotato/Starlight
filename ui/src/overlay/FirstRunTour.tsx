import { useState } from 'react';
import { GripVertical, Maximize2, Sparkles, X } from 'lucide-react';
import { useStarlightStore } from '../store/useStarlightStore';
import { useDialogFocus } from './useDialogFocus';

interface TourStep {
  title: string;
  copy: string;
}

const TOUR_STEPS: readonly TourStep[] = [
  {
    title: 'Tarjetas vivas en tu lienzo',
    copy: 'Todo es una tarjeta: arrástrala por ⠿ y cámbiale el tamaño desde la esquina.',
  },
  {
    title: 'Cuadrícula bajo demanda',
    copy: 'Pulsa Editar para ver la cuadrícula y reorganizar.',
  },
  {
    title: 'Modo foco al instante',
    copy: 'Doble clic en una tarjeta para verla a pantalla completa; Esc para volver.',
  },
];

export function FirstRunTour() {
  // Focus trap + restore for this modal (MEDIO 19).
  const dialogFocusRef = useDialogFocus<HTMLElement>();
  const [stepIndex, setStepIndex] = useState(0);
  const updateSettings = useStarlightStore((s) => s.updateSettings);
  const setActiveOverlay = useStarlightStore((s) => s.setActiveOverlay);

  const currentStep = TOUR_STEPS[stepIndex] ?? TOUR_STEPS[0]!;
  const isFirst = stepIndex === 0;
  const isLast = stepIndex === TOUR_STEPS.length - 1;

  const finishTour = () => {
    updateSettings({ tourCompleted: true });
    setActiveOverlay(null);
  };

  return (
    <div
      className="sl-overlay-backdrop"
      data-hit-region="true"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          finishTour();
        }
      }}
    >
      <section
        className="sl-tour-card"
        ref={dialogFocusRef}
        data-hit-region="true"
        role="dialog"
        aria-modal="true"
        aria-labelledby="sl-tour-title"
      >
        <div className="sl-tour-top">
          <span className="sl-badge sl-tabular">
            <Sparkles size={13} aria-hidden="true" />
            {stepIndex + 1}/{TOUR_STEPS.length}
          </span>
          <button
            type="button"
            className="sl-icon-btn"
            onClick={finishTour}
            aria-label="Cerrar recorrido inicial"
          >
            <X size={16} aria-hidden="true" />
          </button>
        </div>

        <div className="sl-tour-visual" aria-hidden="true">
          {stepIndex === 0 && (
            <>
              <div className="sl-tour-mini-card">
                <div style={{ display: 'flex', alignItems: 'center', gap: 4, color: 'var(--sl-accent)' }}>
                  <GripVertical size={13} />
                  <span style={{ fontSize: 11, fontWeight: 600, color: 'var(--sl-ink)' }}>Tarjeta</span>
                </div>
                <div style={{ display: 'flex', justifyContent: 'flex-end' }}>
                  <span
                    style={{
                      width: 10,
                      height: 10,
                      borderRight: '2px solid var(--sl-accent)',
                      borderBottom: '2px solid var(--sl-accent)',
                      borderRadius: '0 0 3px 0',
                    }}
                  />
                </div>
              </div>
              <div className="sl-tour-mini-card" style={{ opacity: 0.72 }}>
                <div style={{ width: '58%', height: 6, borderRadius: 4, background: 'var(--sl-cell)' }} />
                <div style={{ width: '84%', height: 22, borderRadius: 6, background: 'var(--sl-accent-soft)' }} />
              </div>
            </>
          )}
          {stepIndex === 1 && (
            <div className="sl-tour-mini-cells">
              {Array.from({ length: 8 }, (_, idx) => (
                <div
                  key={idx}
                  className={`sl-tour-mini-cell${idx === 1 || idx === 2 || idx === 5 ? ' sl-tour-mini-cell--lit' : ''}`}
                />
              ))}
            </div>
          )}
          {stepIndex === 2 && (
            <div
              className="sl-tour-mini-card"
              style={{ width: 210, height: 78, borderColor: 'var(--sl-accent)' }}
            >
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span style={{ fontSize: 11, fontWeight: 600, color: 'var(--sl-ink)' }}>Pantalla completa</span>
                <Maximize2 size={13} color="var(--sl-accent)" />
              </div>
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                <span style={{ fontSize: 11, color: 'var(--sl-ink-soft)' }}>Volver al lienzo</span>
                <span className="sl-kbd">Esc</span>
              </div>
            </div>
          )}
        </div>

        <div>
          <h2 id="sl-tour-title" className="sl-tour-title">
            {currentStep.title}
          </h2>
          <p className="sl-tour-copy" style={{ marginTop: 6 }}>
            {currentStep.copy}
          </p>
        </div>

        <div className="sl-tour-footer">
          <div className="sl-tour-dots" aria-hidden="true">
            {TOUR_STEPS.map((_, idx) => (
              <span
                key={idx}
                className={`sl-tour-dot${idx === stepIndex ? ' sl-tour-dot--active' : ''}`}
              />
            ))}
          </div>

          <div className="sl-inline-actions">
            {!isFirst && (
              <button
                type="button"
                className="sl-btn sl-btn--secondary"
                onClick={() => setStepIndex((prev) => Math.max(0, prev - 1))}
              >
                Anterior
              </button>
            )}
            {!isLast ? (
              <button
                type="button"
                className="sl-btn sl-btn--primary"
                onClick={() => setStepIndex((prev) => Math.min(TOUR_STEPS.length - 1, prev + 1))}
              >
                Siguiente
              </button>
            ) : (
              <button type="button" className="sl-btn sl-btn--primary" onClick={finishTour}>
                Empezar
              </button>
            )}
          </div>
        </div>
      </section>
    </div>
  );
}
