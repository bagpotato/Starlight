import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/onest';
import './styles/tokens.css';
import './styles/global.css';

export function mount(node) {
  createRoot(document.getElementById('root')).render(<StrictMode>{node}</StrictMode>);
}
