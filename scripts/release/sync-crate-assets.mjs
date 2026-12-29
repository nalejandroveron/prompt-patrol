#!/usr/bin/env node
/**
 * Syncs canonical workspace SDK & skill files into `crates/pp-cli/assets/` so
 * `cargo package` / `cargo publish` produces a self-contained `.crate` archive.
 *
 * Usage:
 *   node scripts/release/sync-crate-assets.mjs          # sync files
 *   node scripts/release/sync-crate-assets.mjs --check  # fail if out of sync
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const checkOnly = process.argv.includes('--check');

const MAPPINGS = [
  ['packages/prompt-patrol/src/index.ts', 'crates/pp-cli/assets/sdk-index.ts'],
  ['packages/prompt-patrol/src/types.ts', 'crates/pp-cli/assets/sdk-types.ts'],
  ['packages/prompt-patrol-py/prompt_patrol/__init__.py', 'crates/pp-cli/assets/sdk-python.py'],
  ['skills/pp-learn/SKILL.md', 'crates/pp-cli/assets/pp-learn.SKILL.md'],
];

let outOfSync = 0;

for (const [srcRel, destRel] of MAPPINGS) {
  const srcPath = path.join(rootDir, srcRel);
  const destPath = path.join(rootDir, destRel);

  const srcBytes = fs.readFileSync(srcPath);
  const destBytes = fs.existsSync(destPath) ? fs.readFileSync(destPath) : null;

  if (destBytes && Buffer.compare(srcBytes, destBytes) === 0) {
    continue;
  }

  outOfSync += 1;
  if (checkOnly) {
    console.error(`Out of sync: ${destRel} (source: ${srcRel})`);
  } else {
    fs.mkdirSync(path.dirname(destPath), { recursive: true });
    fs.writeFileSync(destPath, srcBytes);
    console.log(`Synced ${srcRel} -> ${destRel}`);
  }
}

if (checkOnly && outOfSync > 0) {
  console.error('\nRun `node scripts/release/sync-crate-assets.mjs` to refresh crate assets.');
  process.exit(1);
}

if (outOfSync === 0) {
  console.log('All crates/pp-cli/assets files are up to date.');
}
