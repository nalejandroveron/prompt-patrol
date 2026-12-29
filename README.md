# prompt-patrol

One set of guardrails and workflows for **Claude Code**, **Codex CLI**, **Antigravity**, and **OpenCode**.

Write your rules **once** in TypeScript, Python, TOML, YAML, or JSON (`prompt-patrol.config.{ts,py,toml,yaml,json}`), run `prompt-patrol init --install`, and enforce the same boundaries, auto-formatters, stop checks, and audit logs across every coding agent — with **zero `node_modules` or `pip install`** required in your repo and ~10 ms hook latency.

## Key Features

- **Write once, enforce everywhere:** works identically across Claude Code, Codex CLI, Antigravity, and OpenCode — normalizing shell commands, file paths (including multi-file `apply_patch` and multi-edit tools), git state, and agent hook formats automatically.
- **TypeScript, Python, TOML, YAML, or JSON configs:** author typed rules in TypeScript or Python with zero packages installed in your repo, or use native TOML/YAML/JSON with JSON Schema autocomplete and no external runtime required.
- **Full agent lifecycle:** hook into `SessionStart`, `PreInvocation`, `BeforeTool`, `AfterTool`, `PostInvocation`, and `BeforeStop` (with automatic retry caps).
- **Everyday utilities included:** test rules offline (`simulate`), search & summarize cross-agent audit logs (`audit`), check setup health (`doctor`), and turn mistakes into verified rules with the built-in `/pp:learn` skill (auto-installed and auto-updated, opt out with `--no-skills`).
- **Workspace-only:** rules, hooks, audit logs, and skills stay neatly inside each repository.

---

## Quick Start

### 1. Install `prompt-patrol`

**macOS & Linux (shell installer):**
```bash
curl -fsSL https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.sh | sh
```

**macOS & Linux (Homebrew — self-hosted tap):**
```bash
brew tap nalejandroveron/prompt-patrol https://github.com/nalejandroveron/prompt-patrol
brew install nalejandroveron/prompt-patrol/prompt-patrol
```

**Windows (Scoop — self-hosted bucket):**
```powershell
scoop bucket add prompt-patrol https://github.com/nalejandroveron/prompt-patrol
scoop install prompt-patrol/prompt-patrol
```

**Windows (PowerShell installer):**
```powershell
irm https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.ps1 | iex
```

**Linux (`.deb` / `.rpm`) & Nix:**
- Download `.deb` (`amd64`/`arm64`) or `.rpm` (`x86_64`/`aarch64`) directly from [GitHub Releases](https://github.com/nalejandroveron/prompt-patrol/releases/latest).
- Nix Flake: `nix run github:nalejandroveron/prompt-patrol` (or `nix profile install github:nalejandroveron/prompt-patrol`).

**Package registries:**
```bash
# npm (TS DSL + native CLI) — global or project-local (adds node_modules/.bin/prompt-patrol)
npm install -g prompt-patrol
npm install -D prompt-patrol

# PyPI (Python DSL + native CLI) — global or project-local (adds .venv/bin/prompt-patrol)
uv tool install prompt-patrol
uv add --dev prompt-patrol

# crates.io (native CLI)
cargo install prompt-patrol
```

### 2. Initialize a workspace

Inside any repository root:

```bash
# Scaffolds prompt-patrol.config.ts, installs hooks for all 4 agents + /pp:learn skill, and compiles IR
prompt-patrol init --install --bin auto
```

Or use Python, TOML, YAML, or JSON:

```bash
prompt-patrol init --format py --install --bin auto
prompt-patrol init --format toml --install --bin auto
prompt-patrol init --format yaml --install --bin auto
```

### 3. Verify & simulate

```bash
# Check installed hooks, runtimes, skills, and capability notes
prompt-patrol doctor

# Test a rule offline without spending LLM tokens
prompt-patrol simulate --agent antigravity --event before-tool --tool shell --cmd "rm -rf src/"

# Inspect cross-agent audit logs
prompt-patrol audit --last 20
prompt-patrol audit --stats
```

---

## Example Policy (`prompt-patrol.config.ts`)

```ts
import {
  rules,
  Rule,
  and,
  or,
  IfTool,
  IfGitBranch,
  IfGitDiff,
  IfExec,
  Tools,
  Actions,
  Context,
  sh,
} from 'prompt-patrol';

export default rules({
  onError: 'fail-closed',
  stop: { maxRetries: 5 },

  BeforeTool: [
    Rule({
      id: 'no-destructive-shell',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard)\b/i,
      }),
      action: Actions.Deny('Blocked destructive command.'),
    }),

    Rule({
      id: 'protect-secrets',
      criterion: or(
        IfTool({
          tool: [Tools.FileRead, Tools.FileWrite, Tools.FileEdit],
          path: ['**/.env*', '**/*.pem', '**/*.key', '~/.ssh/**'],
        }),
        IfTool({
          tool: Tools.Shell,
          command: /\b(cat|less|head|tail|printenv)\b.*\.env\b/,
        }),
      ),
      action: Actions.Deny('Access to secret files is restricted.'),
    }),

    Rule({
      id: 'enforce-pnpm',
      criterion: IfTool({ tool: Tools.Shell, command: /^\s*(npm|yarn)\s+/ }),
      action: Actions.ReplaceCommand({ find: /^\s*(npm|yarn)\s+/, replace: 'pnpm ' }),
    }),

    Rule({
      id: 'no-edits-on-main',
      criterion: and(
        IfGitBranch(/^(main|master)$/),
        IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
      ),
      action: Actions.Deny('Create a feature branch or worktree before modifying code.'),
    }),
  ],

  AfterTool: [
    Rule({
      id: 'auto-format',
      criterion: IfTool({ tool: [Tools.FileWrite, Tools.FileEdit], path: '**/*.{ts,tsx,js,jsx}' }),
      action: Actions.Shell(sh`pnpm biome format --write ${Context.FilePath}`),
    }),
    Rule({
      id: 'audit-log',
      criterion: IfTool({ tool: Tools.Any }),
      action: Actions.Log('.prompt-patrol/audit.jsonl'),
    }),
  ],

  BeforeStop: [
    Rule({
      id: 'no-debug-leftovers',
      criterion: IfGitDiff({
        files: 'src/**/*.{ts,tsx}',
        addedLines: /\b(console\.log|debugger|\.only\()\b/,
      }),
      action: Actions.Continue('Remove debug statements from src/ before finishing.'),
    }),
    Rule({
      id: 'require-typecheck',
      criterion: and(
        IfGitDiff({ files: 'src/**' }),
        IfExec(['pnpm', 'typecheck'], { expectExitCode: 'non-zero' }),
      ),
      action: Actions.Continue(`Typecheck failed:\n${Context.LastExecOutput}`),
    }),
  ],
});
```

Full examples in all five formats:
- [`examples/prompt-patrol.config.ts`](./examples/prompt-patrol.config.ts)
- [`examples/prompt-patrol.config.py`](./examples/prompt-patrol.config.py)
- [`examples/prompt-patrol.config.toml`](./examples/prompt-patrol.config.toml)
- [`examples/prompt-patrol.config.yaml`](./examples/prompt-patrol.config.yaml)
- [`examples/prompt-patrol.config.json`](./examples/prompt-patrol.config.json)

---

## Documentation

| Guide | What You'll Learn |
| :--- | :--- |
| [**Getting Started**](./docs/getting-started.md) | Installing `prompt-patrol`, initializing a workspace (`ts`/`py`/`toml`/`yaml`/`json`), `--bin auto` for GUI agents, IDE autocomplete, and `.gitignore` setup |
| [**Recipes & Troubleshooting**](./docs/recipes.md) | Copy-paste rules for common workflows (secrets, package managers, formatting, MCP guards, stop gates, custom scripts) and fixes for common gotchas |
| [**Configuration & Rule DSL**](./docs/configuration.md) | Complete reference for phases, criteria, actions, `Context.*` variables, argv-safe `sh`, and rule evaluation order |
| [**Agent Integrations**](./docs/agents.md) | Hook locations, tool mappings, capability matrix, and tips for Claude Code, Codex CLI (including git worktrees), Antigravity, and OpenCode |
| [**Built-in Skills & `/pp:learn`**](./docs/skills.md) | Turning conversation corrections into verified rules with `/pp:learn`, repo-only skill layout, `--no-skills`, and safe auto-updates |
| [**CLI Reference**](./docs/cli-reference.md) | Every command (`init`, `install`, `uninstall`, `sync`, `simulate`, `audit`, `skills`, `schema`, `doctor`, `sdk-path`), flags, and environment variables |
| [**Multi-Vendor Releasing**](./docs/releasing.md) | Automated `release-please` PRs, `release-vendors.json` toggles, and zero-PAT publishing to GitHub Releases (`.deb`/`.rpm` + installers), self-hosted Homebrew & Scoop, Nix Flake, npm, PyPI, and crates.io |
| [**JSON Schema**](./schemas/policy.ir.schema.json) | Schema for editor validation and authoring YAML/JSON configs |

---

## Development

```bash
# Install TypeScript workspace dependencies
bun install

# Run TypeScript tests and typecheck
bun run test:ts && bun run build:ts

# Run Rust unit + end-to-end tests
cargo test

# Install local release binary into ~/.cargo/bin/prompt-patrol
cargo install --path crates/pp-cli
```
