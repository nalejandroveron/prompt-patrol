import { describe, expect, test } from 'bun:test';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const launcher = require('../bin/prompt-patrol.cjs') as {
  getPlatformPackage: (
    platform?: string,
    arch?: string,
    libc?: string,
  ) => { pkg: string; bin: string } | null;
  resolveBinaryPath: (options?: {
    platform?: string;
    arch?: string;
    libc?: string;
    env?: Record<string, string | undefined>;
    resolve?: (specifier: string) => string;
  }) => string;
};

describe('npm CLI launcher', () => {
  test('maps supported platforms to @prompt-patrol/cli-* packages', () => {
    expect(launcher.getPlatformPackage('darwin', 'arm64')).toEqual({
      pkg: '@prompt-patrol/cli-darwin-arm64',
      bin: 'bin/prompt-patrol',
    });
    expect(launcher.getPlatformPackage('darwin', 'x64')).toEqual({
      pkg: '@prompt-patrol/cli-darwin-x64',
      bin: 'bin/prompt-patrol',
    });
    expect(launcher.getPlatformPackage('linux', 'x64', 'gnu')).toEqual({
      pkg: '@prompt-patrol/cli-linux-x64-gnu',
      bin: 'bin/prompt-patrol',
    });
    expect(launcher.getPlatformPackage('linux', 'arm64', 'musl')).toEqual({
      pkg: '@prompt-patrol/cli-linux-arm64-musl',
      bin: 'bin/prompt-patrol',
    });
    expect(launcher.getPlatformPackage('win32', 'x64')).toEqual({
      pkg: '@prompt-patrol/cli-win32-x64-msvc',
      bin: 'bin/prompt-patrol.exe',
    });
    expect(launcher.getPlatformPackage('freebsd', 'x64')).toBeNull();
  });

  test('honors PROMPT_PATROL_BINARY override', () => {
    const resolved = launcher.resolveBinaryPath({
      env: { PROMPT_PATROL_BINARY: '/custom/prompt-patrol' },
    });
    expect(resolved).toBe('/custom/prompt-patrol');
  });

  test('resolves platform package specifier and falls back cleanly on Linux libc', () => {
    const resolved = launcher.resolveBinaryPath({
      env: {},
      platform: 'linux',
      arch: 'x64',
      libc: 'musl',
      resolve: (spec) => {
        if (spec === '@prompt-patrol/cli-linux-x64-gnu/bin/prompt-patrol') {
          return '/mock/node_modules/@prompt-patrol/cli-linux-x64-gnu/bin/prompt-patrol';
        }
        throw new Error(`not found: ${spec}`);
      },
    });
    expect(resolved).toBe('/mock/node_modules/@prompt-patrol/cli-linux-x64-gnu/bin/prompt-patrol');
  });
});
