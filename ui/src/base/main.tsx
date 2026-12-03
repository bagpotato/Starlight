import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/onest';
import { ErrorBoundary } from '../components/ErrorBoundary';
import { configureStoreRole } from '../store/useStarlightStore';
import '../theme/tokens.css';
import '../cards/cards.css';
import '../widgets/widgets.css';
import '../overlay/overlay.css';
import './base.css';
import { BaseApp } from './BaseApp';

// base.html is the single authority for host events, persistence and undo (C4).
configureStoreRole('base');

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <ErrorBoundary layer="base">
        <BaseApp />
      </ErrorBoundary>
    </StrictMode>,
  );
}
