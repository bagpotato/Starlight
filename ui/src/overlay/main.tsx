import '@fontsource-variable/onest';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { configureStoreRole } from '../store/useStarlightStore';
import '../theme/tokens.css';
import '../widgets/widgets.css';
import './overlay.css';
import { OverlayRoot } from './OverlayRoot';

// overlay.html never owns state: mutations are sent to base as intents (C4).
configureStoreRole('overlay');

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <ErrorBoundary layer="overlay">
        <OverlayRoot standalone />
      </ErrorBoundary>
    </StrictMode>,
  );
}
