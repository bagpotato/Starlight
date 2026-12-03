import { AI_PROVIDERS, type AiProvider, useAiProvider } from '../base/aiAssistant';

/** Ajustes › Avanzado: which assistant the ✦ side panel opens. */
export function AiAssistantSettings() {
  const [provider, setProvider] = useAiProvider();
  return (
    <section className="sl-settings-section">
      <h4 className="sl-settings-section-title">Asistente de IA</h4>
      <div className="sl-settings-row">
        <div className="sl-settings-row-info">
          <span className="sl-settings-label" id="sl-ai-provider-label">
            Asistente del panel lateral
          </span>
          <span className="sl-settings-desc">
            El botón ✦ de la barra de título abre la web del asistente con tu propia cuenta. Las
            extensiones de Chrome de Claude y Gemini no funcionan en WebView2. No se abre en
            espacios privados.
          </span>
        </div>
        <div role="radiogroup" aria-labelledby="sl-ai-provider-label" className="sl-ai-switch">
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
      </div>
    </section>
  );
}
