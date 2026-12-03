#!/usr/bin/env node
// npm create starlight-widget <dir> [--id com.you.widget] [--name "My widget"] [--sdk <npm spec>] [--force]
import { parseArgs } from 'node:util';
import { relative } from 'node:path';
import { scaffold } from '../lib/scaffold.js';

const HELP = `Usage: npm create starlight-widget <dir> -- [options]

Options:
  --id <id>       widget id (default com.example.<dir>), [A-Za-z0-9._-]
  --name <name>   display name (default: <dir>)
  --sdk <spec>    @starlight/widget-sdk version or path (default ^0.1.0; e.g. file:../widget-sdk)
  --force         scaffold into a non-empty directory
  -h, --help      show this help`;

function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      id: { type: 'string' },
      name: { type: 'string' },
      sdk: { type: 'string' },
      force: { type: 'boolean' },
      help: { type: 'boolean', short: 'h' },
    },
  });
  if (values.help) {
    console.log(HELP);
    return 0;
  }
  const dir = positionals[0];
  if (!dir) {
    console.error(HELP);
    return 1;
  }
  try {
    const r = scaffold({ dir, id: values.id, name: values.name, sdk: values.sdk, force: values.force });
    const rel = relative(process.cwd(), r.dir) || '.';
    console.log(`Created ${r.name} (${r.id}) in ${rel}\n\n  cd ${rel}\n  npm install\n  npm run dev     # mocked host with hot reload\n  npm run pack    # unsigned .slw in release/\n`);
    return 0;
  } catch (e) {
    console.error(`create-starlight-widget: ${e instanceof Error ? e.message : String(e)}`);
    return 1;
  }
}

process.exitCode = main();
