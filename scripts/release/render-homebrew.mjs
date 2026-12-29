#!/usr/bin/env node
/**
 * Generates a Homebrew formula (`Formula/<name>.rb`) from `release-vendors.json`
 * and a `SHA256SUMS.txt` checksums file produced for GitHub Releases.
 *
 * Usage:
 *   node scripts/release/render-homebrew.mjs \
 *     --version v0.2.0 \
 *     --checksums ./SHA256SUMS.txt \
 *     --out ./Formula/prompt-patrol.rb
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

function toClassName(formulaName) {
  return formulaName
    .split(/[^a-zA-Z0-9]+/)
    .filter(Boolean)
    .map((part) => part[0].toUpperCase() + part.slice(1))
    .join('');
}

const args = parseArgs(process.argv.slice(2));
if (!args.version || !args.checksums || !args.out) {
  console.error(
    'Usage: node scripts/release/render-homebrew.mjs --version <vX.Y.Z> --checksums <SHA256SUMS.txt> --out <Formula/name.rb>'
  );
  process.exit(1);
}

const config = JSON.parse(fs.readFileSync(path.join(rootDir, 'release-vendors.json'), 'utf8'));
const ghRepoEnv = process.env.GITHUB_REPOSITORY?.trim();
const repository =
  args.repository ||
  (config.repository.startsWith('OWNER/') && ghRepoEnv ? ghRepoEnv : config.repository);
const binaryName = config.binaryName || 'prompt-patrol';
const formulaName = config.vendors.homebrew.formula || binaryName;
const className = toClassName(formulaName);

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

function assetFor(rustTarget) {
  const fileName = `${binaryName}-${tag}-${rustTarget}.tar.gz`;
  const sha = checksumMap.get(fileName);
  if (!sha) {
    throw new Error(`Missing SHA-256 entry for ${fileName} in ${args.checksums}`);
  }
  return {
    url: `https://github.com/${repository}/releases/download/${tag}/${fileName}`,
    sha,
  };
}

const macArm = assetFor('aarch64-apple-darwin');
const macIntel = assetFor('x86_64-apple-darwin');
const linuxArm = assetFor('aarch64-unknown-linux-gnu');
const linuxX64 = assetFor('x86_64-unknown-linux-gnu');

const formula = `class ${className} < Formula
  desc "Cross-agent hook router and Policy IR engine for Claude Code, Codex CLI, Antigravity, and OpenCode"
  homepage "https://github.com/${repository}"
  version "${version}"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "${macArm.url}"
      sha256 "${macArm.sha}"
    else
      url "${macIntel.url}"
      sha256 "${macIntel.sha}"
    end
  end

  on_linux do
    if Hardware::CPU.arm? && Hardware::CPU.is_64_bit?
      url "${linuxArm.url}"
      sha256 "${linuxArm.sha}"
    else
      url "${linuxX64.url}"
      sha256 "${linuxX64.sha}"
    end
  end

  def install
    bin.install "${binaryName}"
  end

  test do
    assert_match "${binaryName}", shell_output("#{bin}/${binaryName} --version")
  end
end
`;

fs.mkdirSync(path.dirname(args.out), { recursive: true });
fs.writeFileSync(args.out, formula);
console.log(`Rendered Homebrew formula (${className} ${version}) -> ${args.out}`);
