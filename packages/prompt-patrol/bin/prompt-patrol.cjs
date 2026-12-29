#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const PLATFORM_SCOPE = '@prompt-patrol';

function detectLinuxLibc() {
  if (typeof process.report?.getReport === 'function') {
    try {
      const report = process.report.getReport();
      if (report?.header?.glibcVersionRuntime) {
        return 'gnu';
      }
    } catch {
      // Ignore report inspection errors and fall back below.
    }
  }

  if (fs.existsSync('/etc/alpine-release')) {
    return 'musl';
  }

  try {
    const ldd = spawnSync('ldd', ['--version'], { encoding: 'utf8' });
    const out = `${ldd.stdout || ''}\n${ldd.stderr || ''}`.toLowerCase();
    if (out.includes('musl')) {
      return 'musl';
    }
  } catch {
    // Default to gnu if ldd is unavailable.
  }

  return 'gnu';
}

function getPlatformPackage(platform = process.platform, arch = process.arch, libc) {
  if (platform === 'darwin') {
    if (arch === 'arm64') return { pkg: `${PLATFORM_SCOPE}/cli-darwin-arm64`, bin: 'bin/prompt-patrol' };
    if (arch === 'x64') return { pkg: `${PLATFORM_SCOPE}/cli-darwin-x64`, bin: 'bin/prompt-patrol' };
  }

  if (platform === 'linux') {
    const resolvedLibc = libc || detectLinuxLibc();
    if (arch === 'x64' && resolvedLibc === 'gnu') {
      return { pkg: `${PLATFORM_SCOPE}/cli-linux-x64-gnu`, bin: 'bin/prompt-patrol' };
    }
    if (arch === 'arm64' && resolvedLibc === 'gnu') {
      return { pkg: `${PLATFORM_SCOPE}/cli-linux-arm64-gnu`, bin: 'bin/prompt-patrol' };
    }
    if (arch === 'x64' && resolvedLibc === 'musl') {
      return { pkg: `${PLATFORM_SCOPE}/cli-linux-x64-musl`, bin: 'bin/prompt-patrol' };
    }
    if (arch === 'arm64' && resolvedLibc === 'musl') {
      return { pkg: `${PLATFORM_SCOPE}/cli-linux-arm64-musl`, bin: 'bin/prompt-patrol' };
    }
  }

  if (platform === 'win32') {
    if (arch === 'x64') {
      return { pkg: `${PLATFORM_SCOPE}/cli-win32-x64-msvc`, bin: 'bin/prompt-patrol.exe' };
    }
  }

  return null;
}

function resolveBinaryPath(options = {}) {
  const envOverride = options.env?.PROMPT_PATROL_BINARY ?? process.env.PROMPT_PATROL_BINARY;
  if (envOverride && envOverride.trim().length > 0) {
    return envOverride;
  }

  const platform = options.platform ?? process.platform;
  const arch = options.arch ?? process.arch;
  const libc = options.libc;
  const target = getPlatformPackage(platform, arch, libc);

  if (!target) {
    throw new Error(
      `Unsupported platform for prompt-patrol: ${platform}/${arch}.\n` +
        `You can still install from source with \`cargo install prompt-patrol\` or download a binary from GitHub Releases.`
    );
  }

  const resolveFn = options.resolve ?? require.resolve;
  const specifier = `${target.pkg}/${target.bin}`;
  try {
    return resolveFn(specifier);
  } catch {
    // Try Linux fallback between gnu and musl if only one was installed
    if (platform === 'linux') {
      const altLibc = (libc || detectLinuxLibc()) === 'musl' ? 'gnu' : 'musl';
      const alt = getPlatformPackage(platform, arch, altLibc);
      if (alt) {
        try {
          return resolveFn(`${alt.pkg}/${alt.bin}`);
        } catch {
          // Fall through to helpful error below
        }
      }
    }

    throw new Error(
      `Could not find the native prompt-patrol binary package \`${target.pkg}\`.\n` +
        `If you installed with \`--no-optional\` or \`--omit=optional\`, reinstall without that flag so npm/pnpm/bun can fetch \`${target.pkg}\`.\n` +
        `Alternatively, set PROMPT_PATROL_BINARY=/path/to/prompt-patrol or install via Homebrew, \`uvx prompt-patrol\`, or \`cargo install prompt-patrol\`.`
    );
  }
}

function run(argv = process.argv.slice(2)) {
  let binaryPath;
  try {
    binaryPath = resolveBinaryPath();
  } catch (err) {
    console.error(`[prompt-patrol] ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }

  const result = spawnSync(binaryPath, argv, {
    stdio: 'inherit',
    env: process.env,
  });

  if (result.error) {
    console.error(
      `[prompt-patrol] Failed to execute ${path.resolve(binaryPath)}: ${result.error.message}`
    );
    process.exit(1);
  }

  if (result.signal) {
    process.kill(process.pid, result.signal);
  }

  process.exit(result.status ?? 0);
}

module.exports = {
  getPlatformPackage,
  resolveBinaryPath,
  detectLinuxLibc,
  run,
};

if (require.main === module) {
  run();
}
