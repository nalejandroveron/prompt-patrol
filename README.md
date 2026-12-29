# prompt-patrol

**Deterministic guardrails, auto-rewrites, and stop gates for Claude Code, Codex CLI, Antigravity, and OpenCode.**

[![Release](https://img.shields.io/github/v/release/nalejandroveron/prompt-patrol?style=flat-square)](https://github.com/nalejandroveron/prompt-patrol/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue?style=flat-square)](./Cargo.toml)
[![npm](https://img.shields.io/npm/v/prompt-patrol?style=flat-square&logo=npm)](https://www.npmjs.com/package/prompt-patrol)
[![PyPI](https://img.shields.io/pypi/v/prompt-patrol?style=flat-square&logo=pypi)](https://pypi.org/project/prompt-patrol/)
[![crates.io](https://img.shields.io/crates/v/prompt-patrol?style=flat-square&logo=rust)](https://crates.io/crates/prompt-patrol)

Write your workspace policy **once** in TypeScript, Python, TOML, YAML, or JSON (`prompt-patrol.config.{ts,py,toml,yaml,json}`), run `prompt-patrol init --install`, and enforce the exact same boundaries, auto-formatters, stop checks, and audit logs across every coding agent — with **zero `node_modules` or `pip install`** in your repo and **~10 ms** hook latency.

**[Try the interactive policy simulator & recipe gallery →](https://nalejandroveron.github.io/prompt-patrol/)**

---

## See It in 15 Seconds

One rule file. Four agents. Silent rewrites instead of wasted turns, fail-closed protection on secrets, and a unified cross-agent audit trail:

![prompt-patrol demo](./demo/demo.gif)

<details>
<summary>Text transcript of the commands shown above (and how to re-record)</summary>

```bash
# 1. Scaffold policy + wire hooks for Claude Code, Codex CLI, Antigravity, and OpenCode
$ prompt-patrol init --install --bin auto

# 2. Agent tries `npm install zod` -> silently rewritten to `pnpm install zod` before running
$ prompt-patrol simulate --agent codex --event before-tool --tool shell --cmd "npm install zod"
=== Simulation (codex / before-tool) ===
Decision: Allow { reason: None }
Rewritten Command: pnpm install zod
Matched Rules: ["enforce-pnpm"]

# 3. Same rule, different wire format automatically
$ prompt-patrol simulate --agent antigravity --event before-tool --tool file-read --path ".env.production"
=== Simulation (antigravity / before-tool) ===
Decision: Deny { reason: "Access to secret files is restricted." }
Matched Rules: ["protect-secrets"]
```

Re-render [`demo/demo.gif`](./demo/demo.gif) locally with [`vhs demo/demo.tape`](./demo/demo.tape) (see [`demo/README.md`](./demo/README.md)).

</details>

---

## Why Not `AGENTS.md` or Native Hooks?

| Capability | `AGENTS.md` / `CLAUDE.md` | Native per-agent hooks | `prompt-patrol` |
| :--- | :--- | :--- | :--- |
| Enforcement | Best-effort prose (easily ignored under long context) | Deterministic per agent | **Deterministic & fail-closed** across all 4 agents |
| Multi-agent parity | Manual copy-paste | 4 different hook files, tool names & JSON wire schemas | **Write once**; auto-normalizes `Bash`/`run_command`, `Edit`/`apply_patch`, MCP tools |
| Silent command rewrites | Impossible (costs a retry turn) | Different wire field per agent | **One `ReplaceCommand` rule** (`npm` -> `pnpm`) across every agent |
| Repo footprint | Markdown file | Shell scripts / JS deps per repo | **Zero `node_modules` or venv**; embedded SDK + ~10 ms Rust runtime |
| Testing & observability | Burn LLM tokens to test | Ad-hoc logging | Offline **`simulate`**, unified **`audit --stats`**, **`doctor`**, and **`/pp:learn`** |

---

## How It Works

```mermaid
flowchart LR
  C["prompt-patrol.config.{ts,py,toml,yaml,json}"] -->|compile & cache| IR[".prompt-patrol/policy.ir.json"]
  IR --> E["Rust Policy Engine (~10 ms)"]
  E --> CC["Claude Code\n.claude/settings.json"]
  E --> CX["Codex CLI\n.codex/hooks.json"]
  E --> AG["Antigravity\n.agents/hooks.json"]
  E --> OC["OpenCode\n.opencode/plugins/prompt-patrol.ts"]
  E --> AU[".prompt-patrol/audit.jsonl"]
```

- **Compile once, execute in Rust:** TS/Python configs compile automatically when modified into `.prompt-patrol/policy.ir.json`; TOML/YAML/JSON load natively.
- **Full agent lifecycle:** hook into `SessionStart`, `PreInvocation`, `BeforeTool`, `AfterTool`, `PostInvocation`, and `BeforeStop` (with automatic retry caps).
- **Turn mistakes into verified rules:** the built-in `/pp:learn` skill (auto-installed, opt out with `--no-skills`) applies a 4-level escalation ladder (*Tell → Show → Check → Block*), updates your config, runs `sync`, and verifies positive + negative `simulate` cases.

---

## Quick Start

### 1. Install `prompt-patrol`

**macOS & Linux (shell installer):**
```bash
curl -fsSL https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.sh | sh
```

**macOS & Linux (Homebrew):**
```bash
brew tap nalejandroveron/prompt-patrol https://github.com/nalejandroveron/prompt-patrol
brew install nalejandroveron/prompt-patrol/prompt-patrol
```

<details>
<summary><strong>More install options (Windows Scoop, PowerShell, .deb/.rpm, Nix, npm, PyPI, crates.io)</strong></summary>

**Windows (Scoop):**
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
npx prompt-patrol --version          # npm (TS DSL + native CLI)
uvx prompt-patrol --version          # PyPI (Python DSL + native CLI)
cargo install prompt-patrol          # crates.io
```

</details>

### 2. Initialize a workspace

Inside any repository root:

```bash
# Scaffolds prompt-patrol.config.ts, installs hooks for all 4 agents + /pp:learn skill, and compiles IR
prompt-patrol init --install --bin auto
```

Prefer Python, TOML, YAML, or JSON?

```bash
prompt-patrol init --format py --install --bin auto
prompt-patrol init --format toml --install --bin auto
prompt-patrol init --format yaml --install --bin auto
prompt-patrol init --format json --install --bin auto
```

### 3. Verify, simulate, and inspect

```bash
# Check installed hooks, runtimes, skills, and cross-agent capability notes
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
| [**Configuration & Rule DSL**](./docs/configuration.md) | Complete reference for phases, criteria, actions, `Context.*` variables, and evaluation order — also in [Python](./docs/configuration_py.md), [TOML](./docs/configuration_toml.md), [YAML](./docs/configuration_yaml.md), and [JSON](./docs/configuration_json.md) |
| [**Agent Integrations**](./docs/agents.md) | Hook locations, tool mappings, capability matrix, and tips for Claude Code, Codex CLI (including git worktrees), Antigravity, and OpenCode |
| [**Built-in Skills & `/pp:learn`**](./docs/skills.md) | Turning conversation corrections into verified rules with `/pp:learn`, skill layout, `--no-skills`, and safe auto-updates |
| [**CLI Reference**](./docs/cli-reference.md) | Every command (`init`, `install`, `uninstall`, `sync`, `simulate`, `audit`, `skills`, `schema`, `doctor`, `sdk-path`), flags, and environment variables |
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
