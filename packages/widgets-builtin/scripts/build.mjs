// Builds every built-in widget into <widget>/dist/index.js.
// With --pack, also writes unsigned <widget>/release/<id>-<version>.slw packages
// and copies them into packages/widgets-builtin/release/ for convenience.
import { copyFileSync, mkdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';

export const WIDGETS = [
  'descargas',
  'marcadores',
  'calendario',
  'rss',
  'musica',
  'monitor',
  'portapapeles',
  'buscador',
  'tiempo',
];

const here = fileURLToPath(new URL('..', import.meta.url));
const shouldPack = process.argv.includes('--pack');
const distReleaseDir = join(here, 'release');

if (shouldPack) {
  mkdirSync(distReleaseDir, { recursive: true });
}

for (const name of WIDGETS) {
  const root = join(here, name);
  await build({
    root,
    configFile: false,
    logLevel: 'warn',
    publicDir: false,
    build: {
      outDir: join(root, 'dist'),
      emptyOutDir: true,
      target: 'es2022',
      lib: {
        entry: join(root, 'src', 'main.ts'),
        // Starlight loads widget entries as classic deferred scripts (WebView2 blocks
        // module scripts from the sandboxed frame), so the bundle must not contain
        // import/export statements: emit a self-contained IIFE.
        formats: ['iife'],
        name: 'StarlightWidget',
        fileName: () => 'index.js',
      },
      rollupOptions: {
        output: { inlineDynamicImports: true },
      },
    },
  });
  console.log(`built ${name}/dist/index.js`);
  if (shouldPack) {
    const { pack } = await import('../../create-starlight-widget/template/scripts/pack.mjs');
    const outPath = await pack(root);
    copyFileSync(outPath, join(distReleaseDir, basename(outPath)));
    console.log(`packed (unsigned) ${outPath}`);
  }
}
