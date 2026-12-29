#!/usr/bin/env node
/**
 * Resolves the active multi-vendor release plan from `release-vendors.json`,
 * optional repository variables (`VAR_VENDOR_*`), and optional `workflow_dispatch`
 * overrides (`OVERRIDE_*` = "config" | "true" | "false").
 *
 * Precedence (highest wins):
 *   1. `OVERRIDE_<VENDOR>` (manual workflow_dispatch choice: "true" or "false")
 *   2. `VAR_VENDOR_<VENDOR>` (GitHub Actions repository variable: "true" or "false")
 *   3. `release-vendors.json` (`vendors.<vendor>.enabled`)
 *
 * Usage:
 *   node scripts/release/resolve-plan.mjs          # print plan JSON (and write $GITHUB_OUTPUT if set)
 *   node scripts/release/resolve-plan.mjs --check  # validate release-vendors.json and exit
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const checkOnly = process.argv.includes('--check');

const configPath = path.join(rootDir, 'release-vendors.json');
const config = JSON.parse(fs.readFileSync(configPath, 'utf8'));

function resolveBool(configDefault, varValue, overrideValue) {
  for (const candidate of [overrideValue, varValue]) {
    if (candidate === undefined || candidate === null) continue;
    const normalized = String(candidate).trim().toLowerCase();
    if (normalized === '' || normalized === 'config' || normalized === 'default') continue;
    if (normalized === 'true' || normalized === '1' || normalized === 'yes') return true;
    if (normalized === 'false' || normalized === '0' || normalized === 'no') return false;
    throw new Error(`Invalid boolean override "${candidate}" (expected config, true, or false)`);
  }
  return Boolean(configDefault);
}

// Validate required structure
for (const key of ['repository', 'packageName', 'binaryName', 'vendors', 'targets']) {
  if (!(key in config)) {
    throw new Error(`release-vendors.json is missing required field "${key}"`);
  }
}
for (const vendor of ['github', 'npm', 'pypi', 'crates', 'homebrew', 'scoop']) {
  if (!config.vendors[vendor] || typeof config.vendors[vendor].enabled !== 'boolean') {
    throw new Error(`release-vendors.json is missing vendors.${vendor}.enabled boolean`);
  }
}
if (!Array.isArray(config.targets) || config.targets.length === 0) {
  throw new Error('release-vendors.json must define at least one target');
}

const ghRepoEnv = process.env.GITHUB_REPOSITORY?.trim();
const repository =
  config.repository.startsWith('OWNER/') && ghRepoEnv ? ghRepoEnv : config.repository;

const github = resolveBool(
  config.vendors.github.enabled,
  process.env.VAR_VENDOR_GITHUB,
  process.env.OVERRIDE_GITHUB,
);
const npm = resolveBool(
  config.vendors.npm.enabled,
  process.env.VAR_VENDOR_NPM,
  process.env.OVERRIDE_NPM,
);
const pypi = resolveBool(
  config.vendors.pypi.enabled,
  process.env.VAR_VENDOR_PYPI,
  process.env.OVERRIDE_PYPI,
);
const crates = resolveBool(
  config.vendors.crates.enabled,
  process.env.VAR_VENDOR_CRATES,
  process.env.OVERRIDE_CRATES,
);
const homebrew = resolveBool(
  config.vendors.homebrew.enabled,
  process.env.VAR_VENDOR_HOMEBREW,
  process.env.OVERRIDE_HOMEBREW,
);
const scoop = resolveBool(
  config.vendors.scoop.enabled,
  process.env.VAR_VENDOR_SCOOP,
  process.env.OVERRIDE_SCOOP,
);

// Homebrew and Scoop manifests reference GitHub Release archives, so ensure binary builds run.
const needsBinaries = github || npm || homebrew || scoop;

const binaryMatrix = config.targets.map((t) => ({
  rust_target: t.rustTarget,
  runner: t.runner,
  build_tool: t.buildTool,
  zig_target: t.zigTarget || t.rustTarget,
  os: t.os,
  arch: t.arch,
  libc: t.libc || '',
  archive: t.archive,
  npm_package: t.npmPackage || '',
}));

// PyPI maturin build matrix (`bindings = "bin"` -> one `py3-none-<platform>` wheel per OS/arch/libc)
const pypiMatrix = [
  {
    runner: 'macos-14',
    target: 'aarch64-apple-darwin',
    args: '--release --out dist',
    zig: false,
  },
  {
    runner: 'macos-14',
    target: 'x86_64-apple-darwin',
    args: '--release --out dist',
    zig: false,
  },
  {
    runner: 'ubuntu-22.04',
    target: 'x86_64-unknown-linux-gnu',
    args: '--release --out dist --compatibility manylinux_2_17',
    zig: true,
  },
  {
    runner: 'ubuntu-22.04',
    target: 'aarch64-unknown-linux-gnu',
    args: '--release --out dist --compatibility manylinux_2_17',
    zig: true,
  },
  {
    runner: 'ubuntu-22.04',
    target: 'x86_64-unknown-linux-musl',
    args: '--release --out dist --compatibility musllinux_1_2',
    zig: true,
  },
  {
    runner: 'ubuntu-22.04',
    target: 'aarch64-unknown-linux-musl',
    args: '--release --out dist --compatibility musllinux_1_2',
    zig: true,
  },
  {
    runner: 'windows-latest',
    target: 'x86_64-pc-windows-msvc',
    args: '--release --out dist',
    zig: false,
  },
];

const plan = {
  repository,
  packageName: config.packageName,
  binaryName: config.binaryName,
  vendors: {
    github,
    npm,
    pypi,
    crates,
    homebrew,
    scoop,
  },
  needsBinaries,
  githubInstaller: Boolean(config.vendors.github.installer),
  githubLinuxPackages: Boolean(config.vendors.github.linuxPackages),
  npmAccess: config.vendors.npm.access || 'public',
  npmProvenance: Boolean(config.vendors.npm.provenance),
  pypiSdist: Boolean(config.vendors.pypi.sdist),
  cratesPackages: config.vendors.crates.packages,
  homebrewFormula: config.vendors.homebrew.formula || config.binaryName,
  homebrewBranch: config.vendors.homebrew.branch || 'main',
  scoopManifest: config.vendors.scoop.manifest || config.binaryName,
  scoopBranch: config.vendors.scoop.branch || 'main',
  binaryMatrix,
  pypiMatrix,
};

if (checkOnly) {
  console.log(
    `release-vendors.json valid: repo=${plan.repository}, targets=${plan.binaryMatrix.length}, ` +
      `enabled=[${Object.entries(plan.vendors)
        .filter(([, on]) => on)
        .map(([name]) => name)
        .join(', ')}]`,
  );
  process.exit(0);
}

const ghOutput = process.env.GITHUB_OUTPUT;
if (ghOutput) {
  const lines = [
    `repository=${plan.repository}`,
    `package_name=${plan.packageName}`,
    `binary_name=${plan.binaryName}`,
    `github_enabled=${plan.vendors.github}`,
    `github_installer=${plan.githubInstaller}`,
    `github_linux_packages=${plan.githubLinuxPackages}`,
    `npm_enabled=${plan.vendors.npm}`,
    `npm_access=${plan.npmAccess}`,
    `npm_provenance=${plan.npmProvenance}`,
    `pypi_enabled=${plan.vendors.pypi}`,
    `pypi_sdist=${plan.pypiSdist}`,
    `crates_enabled=${plan.vendors.crates}`,
    `crates_packages=${JSON.stringify(plan.cratesPackages)}`,
    `homebrew_enabled=${plan.vendors.homebrew}`,
    `homebrew_formula=${plan.homebrewFormula}`,
    `homebrew_branch=${plan.homebrewBranch}`,
    `scoop_enabled=${plan.vendors.scoop}`,
    `scoop_manifest=${plan.scoopManifest}`,
    `scoop_branch=${plan.scoopBranch}`,
    `needs_binaries=${plan.needsBinaries}`,
    `binary_matrix=${JSON.stringify({ include: plan.binaryMatrix })}`,
    `pypi_matrix=${JSON.stringify({ include: plan.pypiMatrix })}`,
  ];
  fs.appendFileSync(ghOutput, `${lines.join('\n')}\n`);
}

console.log(JSON.stringify(plan, null, 2));
