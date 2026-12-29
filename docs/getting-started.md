# Getting Started

This guide gets `prompt-patrol` running in your repository in under two minutes — so every coding agent you use (Claude Code, Codex CLI, Antigravity, and OpenCode) follows the same rules automatically.

## Prerequisites

- **Rust toolchain** (`cargo` 1.85+) to install the `prompt-patrol` binary.
- **For TypeScript configs (`prompt-patrol.config.ts`):** either [Bun](https://bun.sh) or Node.js `>= 22.6` (Node 24 recommended). You do **not** need `node_modules` or `package.json` in your repo — `prompt-patrol` bundles its TypeScript helpers inside the binary.
- **For Python configs (`prompt-patrol.config.py`):** `python3` (`>= 3.9`). You do **not** need `pip install` or a virtualenv — `prompt-patrol` bundles `prompt_patrol.py` inside the binary.
- **For TOML / YAML / JSON configs (`prompt-patrol.config.{toml,yaml,json}`):** no JS or Python runtime needed at all.

## 1. Install the `prompt-patrol` Binary

From a clone of this repository:

```bash
cargo install --path crates/pp-cli
```

Confirm it is on your `PATH`:

```bash
prompt-patrol --version
```

> **Tip for GUI-launched agents (Antigravity, IDEs, Orca):** GUI apps sometimes spawn hooks with a minimal `PATH` (`/usr/bin:/bin`) that excludes `~/.cargo/bin`. Passing `--bin auto` to `init --install` or `install` writes the absolute path of the installed binary into the workspace hook files so GUI agents always find it.

## 2. Initialize a Workspace

`prompt-patrol` is strictly **workspace-scoped** — configs, hooks, audit logs, and built-in skills live inside each repository rather than globally.

Inside any repository root:

```bash
# TypeScript config (default) + install hooks for all 4 agents + install /pp:learn skill
prompt-patrol init --install --bin auto
```

Prefer Python, or native TOML / YAML / JSON (no Bun/Node needed)?

```bash
prompt-patrol init --format py --install --bin auto
prompt-patrol init --format toml --install --bin auto
prompt-patrol init --format yaml --install --bin auto
prompt-patrol init --format json --install --bin auto
```

Only want specific agents, or want to skip installing built-in skills?

```bash
prompt-patrol init --install --agents claude,antigravity --no-skills
```

### What `init --install` creates

```text
your-repo/
├── prompt-patrol.config.ts            # Your rules (source of truth)
├── .prompt-patrol/
│   ├── policy.ir.json                 # Cached compiled policy (auto-updated when config changes)
│   ├── policy.ir.schema.json          # JSON Schema for editor validation/autocomplete
│   └── skills.lock.json               # Tracks installed workspace skills
├── .claude/settings.json              # Claude Code hooks
├── .codex/hooks.json                  # Codex CLI hooks
├── .agents/
│   ├── hooks.json                     # Antigravity hooks
│   └── skills/pp-learn/SKILL.md       # Built-in /pp:learn skill (Antigravity, Codex, OpenCode)
├── .claude/skills/pp-learn            # Symlink -> ../../.agents/skills/pp-learn (Claude Code)
└── .opencode/plugins/prompt-patrol.ts # OpenCode plugin
```

## 3. Check Your Setup with `doctor`

```bash
prompt-patrol doctor
```

`doctor` reports:
- Embedded SDK path & fingerprint
- Detected TypeScript runtimes (`bun` / `node`)
- Whether `prompt-patrol` is on `PATH`
- Workspace config format & IR cache freshness
- Installed status for every agent
- Managed skill status (`/pp:learn`)
- Any cross-agent capability notes (e.g. `Actions.Ask` fallbacks, Codex linked worktrees)

## 4. Test Rules Offline with `simulate`

Before launching an agent, test rules directly from the terminal without spending LLM tokens:

```bash
# Should deny destructive shell command
prompt-patrol simulate --agent claude --event before-tool --tool shell --cmd "rm -rf src/"

# Should deny secret access via Codex apply_patch
prompt-patrol simulate --agent codex --event before-tool --tool file-edit --path ".env.local"

# Should allow normal command
prompt-patrol simulate --agent opencode --event before-tool --tool shell --cmd "git status"
```

`simulate` runs in **dry-run mode** by default (no files edited, no audit log written, no shell actions executed). Pass `--apply` if you want to test side effects too.

## 5. Editor Autocomplete Without Installing Packages

Even without `node_modules/prompt-patrol` or `pip install`, `prompt-patrol sync` compiles `.ts` and `.py` configs automatically using its built-in SDKs.

If you also want IDE IntelliSense in your editor:

```bash
# TypeScript: print embedded index.ts path for tsconfig.json `paths`
prompt-patrol sdk-path --lang ts

# Python: print directory containing prompt_patrol.py for pyright / pylance extraPaths
prompt-patrol sdk-path --lang python
```

Or use `prompt-patrol.config.toml` (`#:schema`), `.yaml` (`# yaml-language-server`), or `.json` (`$schema`), which wire `.prompt-patrol/policy.ir.schema.json` automatically for editor validation and autocomplete.

## 6. What to Commit vs `.gitignore`

Recommended `.gitignore` entries for teams committing `prompt-patrol.config.ts`:

```gitignore
# Runtime caches & logs (regenerated automatically)
.prompt-patrol/policy.ir.json
.prompt-patrol/state/
.prompt-patrol/audit.jsonl
```

Commit `prompt-patrol.config.{ts,json,yaml}` (and optionally the static hook files if your team uses bare `--bin prompt-patrol`, or have each teammate run `prompt-patrol install --bin auto` once).

## Next Steps

- [Recipes & Troubleshooting](./recipes.md)
- [Configuration & Rule DSL Reference](./configuration.md)
- [Agent Integrations](./agents.md)
- [Built-in Skills & `/pp:learn`](./skills.md)
- [CLI Reference](./cli-reference.md)
