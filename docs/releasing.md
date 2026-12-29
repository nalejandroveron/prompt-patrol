# Multi-Vendor Releasing

Prompt Patrol uses a `release-plz`-style **Release PR → Merge → Multi-Vendor Publish** pipeline that keeps Rust, npm, Python, and Homebrew versions synchronized from one source of truth.

---

## How It Works

1. **Automated Release PR (`release-please`)**
   - Every push to `main` with [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `perf:`, `feat!:`) opens or updates a single Release PR.
   - Merging that PR bumps versions in lockstep across:
     - `Cargo.toml` (`[workspace.package]` + internal workspace crate dependency versions)
     - `packages/prompt-patrol/package.json`
     - `pyproject.toml`
     - `CHANGELOG.md`
   - Merging also creates the git tag `vX.Y.Z` and triggers `.github/workflows/release.yml` automatically (no PAT required).

2. **Central Vendor Toggles (`release-vendors.json`)**
   - [`release-vendors.json`](../release-vendors.json) controls which vendors publish and which OS/arch binaries are built.
   - By default only `github` is enabled so releases work on day 1 with zero external secrets. Enable each vendor as you configure its registry access.

3. **Three Ways to Toggle Vendors** (highest precedence wins):
   1. **Manual `workflow_dispatch` inputs** in GitHub Actions UI (`config` | `true` | `false`, plus `dry_run: true` to build and validate without publishing).
   2. **GitHub Repository Variables** (`Settings → Secrets and variables → Actions → Variables`):
      - `RELEASE_VENDOR_GITHUB`
      - `RELEASE_VENDOR_NPM`
      - `RELEASE_VENDOR_PYPI`
      - `RELEASE_VENDOR_CRATES`
      - `RELEASE_VENDOR_HOMEBREW`
   3. **`release-vendors.json`** (`vendors.<name>.enabled`).

---

## First-Time Repository Setup

Repository metadata is configured for `nalejandroveron/prompt-patrol` (and `nalejandroveron/homebrew-tap`).

In GitHub **Settings → Actions → General → Workflow permissions**, enable:
- **Read and write permissions**
- **Allow GitHub Actions to create and approve pull requests** (required by `release-please`)

### Cutting the First Release (`v0.1.0`)

Because `.release-please-manifest.json` starts at `0.1.0`, pushing `main` will prompt `release-please` to open a Release PR for the *next* version (`v0.1.1`). To ship `v0.1.0` as your initial release:

```bash
git push -u origin main
git tag v0.1.0
git push origin v0.1.0
```

Pushing `v0.1.0` triggers `.github/workflows/release.yml` directly for all enabled vendors and gives `release-please` its baseline tag so every subsequent release is handled automatically via Release PRs.

---

## Vendor Setup Guide

### 1. GitHub Releases + Installers (`github`)
Enabled by default — uses the built-in `GITHUB_TOKEN`.

Uploads per release:
- Prebuilt `.tar.gz` / `.zip` archives for macOS (`arm64`, `x64`), Linux (`x64`/`arm64`, `gnu` + `musl`), and Windows (`x64`)
- `SHA256SUMS.txt`
- `prompt-patrol-installer.sh` (macOS/Linux `curl | sh` with SHA-256 verification)
- `prompt-patrol-installer.ps1` (Windows PowerShell `irm | iex` with SHA-256 verification)

### 2. npm (`npm`)
Follows the SWC / Biome / esbuild multi-package architecture:
- **Platform binary packages** published under `@prompt-patrol/*`:
  - `@prompt-patrol/cli-darwin-arm64`
  - `@prompt-patrol/cli-darwin-x64`
  - `@prompt-patrol/cli-linux-x64-gnu`
  - `@prompt-patrol/cli-linux-arm64-gnu`
  - `@prompt-patrol/cli-linux-x64-musl`
  - `@prompt-patrol/cli-linux-arm64-musl`
  - `@prompt-patrol/cli-win32-x64-msvc`
- **Main package (`prompt-patrol`)**: ships both the compiled TypeScript DSL (`dist/`) and the CLI shim (`bin/prompt-patrol.cjs`), with `optionalDependencies` pointing to the matching `@prompt-patrol/cli-*` version. Users get both `npx prompt-patrol` and `import { rules } from 'prompt-patrol'`.

**Setup (OIDC Trusted Publishing — no `NPM_TOKEN` secret):**
The workflow uses Node 24 (`npm >= 11.5.1`) with `id-token: write` and publishes exclusively via npm OIDC Trusted Publishing (provenance is attached automatically).

Because npm does not have "Pending Publishers", each package must exist on npmjs.com once before you can attach a Trusted Publisher:

1. Create the `@prompt-patrol` organization on npmjs.com (free for public packages).
2. Run a one-time local bootstrap right before your first release (new trusted publishers expire if their first OIDC publish does not run within **2 days**):
   - Log in locally (`npm login`, with npm ≥ 11.15.0 for `npm trust`).
   - Publish a `0.0.0` placeholder for `prompt-patrol` and each of the 7 `@prompt-patrol/cli-*` packages with `"repository": { "type": "git", "url": "git+https://github.com/nalejandroveron/prompt-patrol.git" }`.
   - Bind OIDC Trusted Publishing to `release.yml` for all 8 packages via `npm trust github <pkg> --repo nalejandroveron/prompt-patrol --file release.yml --allow-publish --yes`.
3. Enable npm publishing via `release-vendors.json` (`vendors.npm.enabled = true`) or repo variable `RELEASE_VENDOR_NPM=true`.

### 3. PyPI (`pypi`)
Uses `maturin` with `bindings = "bin"` (the same pattern used by Astral's `ruff` and `uv`):
- Builds a single `py3-none-<platform>.whl` per OS/arch/libc (compatible with all Python 3.9+ versions without needing per-Python-version builds).
- Bundles the compiled Rust `prompt-patrol` binary directly into the wheel's `scripts/` directory **plus** the pure-Python `prompt_patrol` DSL package (`prompt_patrol/__init__.py`, `__main__.py`, `py.typed`).
- Users can run `uvx prompt-patrol`, `pipx install prompt-patrol`, or `pip install prompt-patrol` (getting both the CLI and `import prompt_patrol` IDE types).

**Setup (OIDC Trusted Publishing — no API token needed):**
1. On [pypi.org](https://pypi.org/manage/account/publishing/), add a **Pending Publisher** (or Trusted Publisher once created):
   - Project name: `prompt-patrol`
   - Owner / Repository: your GitHub repo
   - Workflow name: `release.yml`
2. Set `vendors.pypi.enabled = true` in `release-vendors.json` (or `RELEASE_VENDOR_PYPI=true`).

### 4. crates.io (`crates`)
Publishes workspace crates in dependency order:
1. `prompt-patrol-ir`
2. `prompt-patrol-engine`
3. `prompt-patrol-adapters`
4. `prompt-patrol` (installable via `cargo install prompt-patrol`)

Embedded SDK and skill files are kept in `crates/pp-cli/assets/` so `.crate` archives are completely self-contained. If you edit the TypeScript SDK, Python SDK, or built-in skill, run:

```bash
node scripts/release/sync-crate-assets.mjs
```

**Setup (OIDC Trusted Publishing — no `CARGO_REGISTRY_TOKEN` secret):**
The workflow uses `rust-lang/crates-io-auth-action@v1` with `id-token: write` to mint a short-lived crates.io token per release (auto-revoked when the job finishes).

Because crates.io does not have "Pending Publishers", each of the 4 crates must be published once before you can attach a Trusted Publisher:

1. Create a temporary crates.io API token with `publish-new` scope and publish `0.1.0` locally in dependency order (`prompt-patrol-ir`, `prompt-patrol-engine`, `prompt-patrol-adapters`, `prompt-patrol`).
2. On crates.io, open **Settings → Trusted Publishing** for each of the 4 crates and add GitHub Actions:
   - Repository owner: `nalejandroveron`
   - Repository name: `prompt-patrol`
   - Workflow filename: `release.yml`
3. Revoke the temporary crates.io API token.
4. Enable crates publishing via `release-vendors.json` (`vendors.crates.enabled = true`) or repo variable `RELEASE_VENDOR_CRATES=true`.

### 5. Homebrew (`homebrew`)
Generates `Formula/prompt-patrol.rb` using the GitHub Release tarballs and `SHA256SUMS.txt` (macOS arm64/Intel + Linux arm64/x64) and pushes it to your tap repository (`<owner>/homebrew-tap`).

**Setup:**
1. Create a public repo named `<owner>/homebrew-tap`.
2. Create a fine-grained GitHub PAT with `Contents: Read and write` access to `<owner>/homebrew-tap` and save it as repository secret `HOMEBREW_TAP_TOKEN`.
3. Set `vendors.homebrew.enabled = true` in `release-vendors.json` (or `RELEASE_VENDOR_HOMEBREW=true`).

---

## Testing & Dry Runs

Before enabling a vendor on a live release, run the workflow manually from GitHub Actions (**Actions → Release → Run workflow**):
- Set **`dry_run`: `true`**
- Flip the vendors you want to test to **`true`**
- All builds, staging scripts, `npm publish --dry-run`, `cargo package`, maturin wheels, and Homebrew formula rendering run without publishing anything live.

Local checks you can run anytime:

```bash
# Verify embedded crate assets match canonical workspace files
node scripts/release/sync-crate-assets.mjs --check

# Validate release-vendors.json and preview the resolved release plan
node scripts/release/resolve-plan.mjs --check

# Test local Python wheel build (requires uv)
uvx maturin build --release --out /tmp/pp-wheels
```
