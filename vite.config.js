import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const pages = ['index', 'como-funciona', 'demo', 'widgets', 'por-dentro', 'descargar'];

export default defineConfig({
  plugins: [react()],
  server: {
    port: 8080,
    strictPort: false,
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    rollupOptions: {
      input: Object.fromEntries(pages.map((p) => [p, resolve(__dirname, `${p}.html`)])),
    },
  },
});
