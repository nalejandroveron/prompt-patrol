#!/usr/bin/env node
/**
 * Stages npm packages for release:
 *   1. One `@prompt-patrol/cli-<os>-<arch>[-<libc>]` package per target in `release-vendors.json`
 *   2. The main `prompt-patrol` package (TS DSL `dist/` + CLI shim `bin/` + exact `optionalDependencies`)
 *
 * Usage:
 *   node scripts/release/stage-npm.mjs \
 *     --version 0.2.0 \
 *     --binaries-dir ./dist-binaries \
 *     --out-dir ./dist-npm
 *
 * Expects each binary at `<binaries-dir>/<rustTarget>/prompt-patrol[.exe]`.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    if (key.startsWith('--')) {
      const name = key.slice(2);
      const val = argv[i + 1];
      if (!val || val.startsWith('--')) {
        args[name] = 'true';
      } else {
        args[name] = val;
        i += 1;
      }
    }
  }
  return args;
}

function copyDir(src, dest) {
  fs.mkdirSync(dest, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const srcPath = path.join(src, entry.name);
    const destPath = path.join(dest, entry.name);
    if (entry.isDirectory()) {
      copyDir(srcPath, destPath);
    } else if (entry.isFile()) {
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

const args = parseArgs(process.argv.slice(2));
const rawVersion = args.version;
const binariesDir = args['binaries-dir'];
const outDir = args['out-dir'];
const allowPartial = args['allow-partial'] === 'true';

if (!rawVersion || !binariesDir || !outDir) {
  console.error(
    'Usage: node scripts/release/stage-npm.mjs --version <X.Y.Z> --binaries-dir <dir> --out-dir <dir> [--allow-partial]'
  );
  process.exit(1);
}

const version = rawVersion.replace(/^v/, '');
const vendorsConfig = JSON.parse(fs.readFileSync(path.join(rootDir, 'release-vendors.json'), 'utf8'));
const repoUrl = `git+https://github.com/${vendorsConfig.repository}.git`;
const binaryName = vendorsConfig.binaryName || 'prompt-patrol';
const mainPkgSrcDir = path.join(rootDir, 'packages/prompt-patrol');
const mainPkgDistDir = path.join(mainPkgSrcDir, 'dist');

if (!fs.existsSync(path.join(mainPkgDistDir, 'index.js'))) {
  console.error(
    `Missing built TypeScript output in ${mainPkgDistDir}. Run \`bun run build:ts\` first.`
  );
  process.exit(1);
}

fs.rmSync(outDir, { recursive: true, force: true });
fs.mkdirSync(outDir, { recursive: true });

const optionalDependencies = {};
const stagedPackages = [];

for (const target of vendorsConfig.targets) {
  if (!target.npmPackage) continue;

  const exeName = target.os === 'win32' ? `${binaryName}.exe` : binaryName;
  const binSrc = path.join(binariesDir, target.rustTarget, exeName);
  if (!fs.existsSync(binSrc)) {
    if (allowPartial) {
      console.warn(`Skipping missing target binary (allow-partial): ${binSrc}`);
      continue;
    }
    console.error(`Missing built binary for ${target.rustTarget}: ${binSrc}`);
    process.exit(1);
  }

  optionalDependencies[target.npmPackage] = version;

  const pkgFolderName = target.npmPackage.replace(/^@/, '').replace(/\//g, '__');
  const pkgDir = path.join(outDir, pkgFolderName);
  const pkgBinDir = path.join(pkgDir, 'bin');
  fs.mkdirSync(pkgBinDir, { recursive: true });

  const binDest = path.join(pkgBinDir, exeName);
  fs.copyFileSync(binSrc, binDest);
  if (target.os !== 'win32') {
    fs.chmodSync(binDest, 0o755);
  }

  const pkgJson = {
    name: target.npmPackage,
    version,
    description: `Prebuilt ${binaryName} binary for ${target.os}-${target.arch}${target.libc ? ` (${target.libc})` : ''}`,
    license: 'MIT',
    repository: {
      type: 'git',
      url: repoUrl,
    },
    os: [target.os],
    cpu: [target.arch],
    ...(target.libc ? { libc: [target.libc === 'gnu' ? 'glibc' : target.libc] } : {}),
    files: ['bin/'],
    preferUnplugged: true,
  };

  fs.writeFileSync(path.join(pkgDir, 'package.json'), `${JSON.stringify(pkgJson, null, 2)}\n`);
  stagedPackages.push({ name: target.npmPackage, dir: pkgDir, kind: 'platform' });
}

// Stage the main `prompt-patrol` package last so publish order always publishes
// `@prompt-patrol/cli-*` platform packages before the main wrapper package.
const mainStageDir = path.join(outDir, vendorsConfig.vendors.npm.package || 'prompt-patrol');
fs.mkdirSync(mainStageDir, { recursive: true });
copyDir(path.join(mainPkgSrcDir, 'bin'), path.join(mainStageDir, 'bin'));
copyDir(path.join(mainPkgSrcDir, 'dist'), path.join(mainStageDir, 'dist'));
copyDir(path.join(mainPkgSrcDir, 'src'), path.join(mainStageDir, 'src'));
fs.chmodSync(path.join(mainStageDir, 'bin', 'prompt-patrol.cjs'), 0o755);

// Remove test files from staged src/
for (const entry of fs.readdirSync(path.join(mainStageDir, 'src'))) {
  if (entry.endsWith('.test.ts')) {
    fs.rmSync(path.join(mainStageDir, 'src', entry));
  }
}

fs.copyFileSync(path.join(rootDir, 'README.md'), path.join(mainStageDir, 'README.md'));

const mainPkgJson = JSON.parse(fs.readFileSync(path.join(mainPkgSrcDir, 'package.json'), 'utf8'));
mainPkgJson.name = vendorsConfig.vendors.npm.package || mainPkgJson.name;
mainPkgJson.version = version;
mainPkgJson.repository = {
  type: 'git',
  url: repoUrl,
  directory: 'packages/prompt-patrol',
};
mainPkgJson.optionalDependencies = optionalDependencies;
delete mainPkgJson.scripts;
delete mainPkgJson.devDependencies;

fs.writeFileSync(path.join(mainStageDir, 'package.json'), `${JSON.stringify(mainPkgJson, null, 2)}\n`);
stagedPackages.push({ name: mainPkgJson.name, dir: mainStageDir, kind: 'main' });

const manifestPath = path.join(outDir, 'manifest.json');
fs.writeFileSync(
  manifestPath,
  `${JSON.stringify({ version, packages: stagedPackages }, null, 2)}\n`
);

console.log(`Staged ${stagedPackages.length} npm packages for v${version} in ${outDir}:`);
for (const pkg of stagedPackages) {
  console.log(`  - [${pkg.kind}] ${pkg.name} -> ${path.relative(rootDir, pkg.dir)}`);
}
