#!/usr/bin/env node
/**
 * Generates a Scoop manifest (`bucket/<name>.json`) from `release-vendors.json`
 * and a `SHA256SUMS.txt` checksums file produced for GitHub Releases.
 *
 * Usage:
 *   node scripts/release/render-scoop.mjs \
 *     --version v0.1.0 \
 *     --checksums ./SHA256SUMS.txt \
 *     --out ./bucket/prompt-patrol.json
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i].startsWith('--')) {
      const name = argv[i].slice(2);
      const val = argv[i + 1];
      args[name] = val;
      i += 1;
    }
  }
  return args;
}

const args = parseArgs(process.argv.slice(2));
if (!args.version || !args.checksums || !args.out) {
  console.error(
    'Usage: node scripts/release/render-scoop.mjs --version <vX.Y.Z> --checksums <SHA256SUMS.txt> --out <bucket/name.json>'
  );
  process.exit(1);
}

const config = JSON.parse(fs.readFileSync(path.join(rootDir, 'release-vendors.json'), 'utf8'));
const ghRepoEnv = process.env.GITHUB_REPOSITORY?.trim();
const repository =
  args.repository ||
  (config.repository.startsWith('OWNER/') && ghRepoEnv ? ghRepoEnv : config.repository);
const binaryName = config.binaryName || 'prompt-patrol';
const manifestName = config.vendors.scoop?.manifest || binaryName;

const tag = args.version.startsWith('v') ? args.version : `v${args.version}`;
const version = tag.slice(1);

const checksumMap = new Map();
const rawChecksums = fs.readFileSync(args.checksums, 'utf8');
for (const line of rawChecksums.split(/\r?\n/)) {
  const trimmed = line.trim();
  if (!trimmed) continue;
  const match = trimmed.match(/^([a-fA-F0-9]{64})\s+\*?(.+)$/);
  if (match) {
    checksumMap.set(path.basename(match[2].trim()), match[1].toLowerCase());
  }
}

const winTarget = 'x86_64-pc-windows-msvc';
const fileName = `${binaryName}-${tag}-${winTarget}.zip`;
const sha = checksumMap.get(fileName);
if (!sha) {
  throw new Error(`Missing SHA-256 entry for ${fileName} in ${args.checksums}`);
}

const manifest = {
  version,
  description:
    'Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode',
  homepage: `https://github.com/${repository}`,
  license: 'MIT',
  architecture: {
    '64bit': {
      url: `https://github.com/${repository}/releases/download/${tag}/${fileName}`,
      hash: sha,
    },
  },
  bin: `${binaryName}.exe`,
  checkver: 'github',
  autoupdate: {
    architecture: {
      '64bit': {
        url: `https://github.com/${repository}/releases/download/v$version/${binaryName}-v$version-${winTarget}.zip`,
      },
    },
    hash: {
      url: '$baseurl/SHA256SUMS.txt',
    },
  },
};

fs.mkdirSync(path.dirname(args.out), { recursive: true });
fs.writeFileSync(args.out, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`Rendered Scoop manifest (${manifestName} ${version}) -> ${args.out}`);
