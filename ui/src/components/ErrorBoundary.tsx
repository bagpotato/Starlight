import { Component, type ErrorInfo, type ReactNode } from 'react';
import { ipc } from '../ipc';

export interface ErrorBoundaryProps {
  layer: 'base' | 'overlay';
  children: ReactNode;
}

interface ErrorBoundaryState {
  failed: boolean;
}

/**
 * If a render error unmounts the tree, release the host-side state that the
 * UI was driving: the overlay sends empty hit regions (otherwise the whole
 * window stays mouse-blocked by stale regions) and base sends an empty frame
 * (otherwise web tiles float over the error screen).
 */
export function releaseHostSurfaces(layer: 'base' | 'overlay'): void {
  try {
    if (layer === 'overlay') ipc.sendHitRegions([]);
    else ipc.sendFrame([]);
  } catch {
    // Never throw from the error path.
  }
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { failed: false };

  static getDerivedStateFromError(): ErrorBoundaryState {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    releaseHostSurfaces(this.props.layer);
    console.error(`[${this.props.layer}] render error`, error, info.componentStack);
  }

  render(): ReactNode {
    if (!this.state.failed) return this.props.children;
    if (this.props.layer === 'overlay') return null; // fully click-through
    return (
      <div role="alert" style={{ padding: 32, fontFamily: 'system-ui, sans-serif' }}>
        <p>Starlight encontró un error al dibujar la interfaz.</p>
        <button type="button" onClick={() => window.location.reload()}>
          Recargar la interfaz
        </button>
      </div>
    );
  }
}
