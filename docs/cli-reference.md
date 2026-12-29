# CLI Reference

`prompt-patrol` acts as both a developer CLI (scaffolding, installing, simulating, auditing, diagnostics) and the low-latency runtime invoked directly by agent hooks.

## Commands

### `prompt-patrol init`
Scaffolds a workspace config file (`prompt-patrol.config.ts`, `.py`, `.toml`, `.yaml`, or `.json`) and creates `.prompt-patrol/.gitignore` (if missing) so runtime artifacts (`policy.ir.json`, `state/`, `audit.jsonl`) stay untracked.

```bash
prompt-patrol init [OPTIONS]
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--format <ts\|py\|toml\|json\|yaml>` | `ts` | Config format to scaffold |
| `--force` | `false` | Overwrite an existing config file |
| `--install` | `false` | Also install workspace root hooks, built-in skills, and compile policy IR |
| `--agents <list>` | all 4 | Comma-separated agents (`claude,codex,antigravity,opencode`) when used with `--install` |
| `--bin <cmd>` | `prompt-patrol` | Command written into hooks (`auto` resolves the current executable's absolute path) |
| `--no-skills` | `false` | Skip installing built-in workspace skills (e.g. `/pp:learn`) |

---

### `prompt-patrol install`
Installs static workspace root hooks, installs built-in skills (unless `--no-skills`), and compiles the workspace config into `.prompt-patrol/policy.ir.json`.

```bash
prompt-patrol install [--agents claude,codex,antigravity,opencode] [--bin auto] [--no-skills]
```

---

### `prompt-patrol uninstall`
Removes prompt-patrol workspace hooks and managed skills (preserving your other hooks and custom skills).

```bash
prompt-patrol uninstall [--agents <list>] [--keep-skills]
```

---

### `prompt-patrol sync`
Compiles and validates `prompt-patrol.config.{ts,py,toml,json,yaml}` into `.prompt-patrol/policy.ir.json` (plus `.prompt-patrol/policy.ir.schema.json` and `.prompt-patrol/.gitignore` if missing), and auto-updates unmodified managed workspace skills.

```bash
prompt-patrol sync [--config <path>]
```

---

### `prompt-patrol simulate`
Tests a synthetic hook event against your workspace policy and prints the decision, matched rules, and exact agent wire JSON. Runs in dry-run mode unless `--apply` is passed.

```bash
prompt-patrol simulate [OPTIONS]
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--agent <agent>` | `claude` | Target agent wire format (`claude`, `codex`, `antigravity`, `opencode`) |
| `--event <phase>` | `before-tool` | `session-start`, `pre-invocation`, `before-tool`, `after-tool`, `post-invocation`, `before-stop` |
| `--tool <tool>` | — | `shell`, `file-read`, `file-write`, `file-edit` |
| `--raw-tool <name>` | — | Explicit agent-native tool name (e.g. `apply_patch`, `mcp__postgres__query`) |
| `--cmd <command>` | — | Shell command payload |
| `--path <path>` | — | File path payload |
| `--content <text>` | — | File/edit content payload |
| `--prompt <text>` | — | User prompt payload (for `pre-invocation`) |
| `--invocation-num <n>` | — | Model invocation index (for `IfInvocation`) |
| `--config <path>` | auto | Explicit config or `policy.ir.json` path |
| `--apply` | `false` | Execute side effects (`Shell`, `FindAndReplace`, `Log`, `Notify`) instead of dry-run |

---

### `prompt-patrol audit`
Inspects and filters `.prompt-patrol/audit.jsonl`.

```bash
prompt-patrol audit [OPTIONS]
```

| Flag | Default | Description |
| :--- | :--- | :--- |
| `--file <path>` | `.prompt-patrol/audit.jsonl` | Explicit audit log path |
| `--agent <agent>` | — | Filter by agent |
| `--phase <phase>` | — | Filter by lifecycle phase |
| `--rule <rule-id>` | — | Filter by exact rule ID |
| `--tool <name>` | — | Filter by canonical or raw tool name |
| `--session <id>` | — | Filter by session / conversation ID |
| `--grep <text>` | — | Case-insensitive substring search across command, paths, prompt, tool, and rule ID |
| `--last <n>` | `50` | Number of most recent matching entries (`0` = all) |
| `--json` | `false` | Emit raw filtered JSONL (ideal for piping to `jq`) |
| `--stats` | `false` | Print aggregate counts grouped by agent, phase, tool, and rule |

---

### `prompt-patrol skills`
Manages built-in workspace skills from the embedded skill registry.

```bash
prompt-patrol skills list
prompt-patrol skills install [--no-claude] [--force]
prompt-patrol skills update [--force]
prompt-patrol skills remove
```

---

### `prompt-patrol schema`
Prints or writes the canonical JSON Schema (Draft 2020-12) for the Policy IR format.

```bash
prompt-patrol schema [-o <path>]
```

---

### `prompt-patrol doctor`
Inspects embedded SDK status, detected TS runtimes, `PATH` availability, workspace config & IR freshness, installed agent hooks, managed skill status, and cross-agent capability notes.

---

### `prompt-patrol sdk-path`
Prints the path to the materialized embedded SDK for IDE configuration (`--lang ts` prints `index.ts` for `tsconfig.json` `paths`; `--lang python` prints the folder containing `prompt_patrol.py` for Pyright/Pylance `extraPaths` or `PYTHONPATH`).

```bash
prompt-patrol sdk-path [--lang ts|python]
```

---

## Hook Runtime Invocation (Called by Agents)

Registered hooks invoke `prompt-patrol` directly with JSON on `stdin` and read agent-specific JSON from `stdout`:

```bash
prompt-patrol --agent <claude|codex|antigravity|opencode> \
  <--session-start | --pre-invocation | --before-tool | --after-tool | --post-invocation | --before-stop>
```

On each invocation, `prompt-patrol` reads the cached `.prompt-patrol/policy.ir.json` directly in Rust (~10 ms). If `policy.ir.json` is missing (for example in a fresh clone or new git worktree) or older than `prompt-patrol.config.*`, it automatically recompiles and refreshes the cache (and creates `.prompt-patrol/.gitignore` if missing).

---

## Environment Variables

| Variable | Effect |
| :--- | :--- |
| `PROMPT_PATROL_RUNTIME` | Pin the TS config compiler runtime (`bun` or `node`) |
| `PROMPT_PATROL_SDK_DIR` | Override where the embedded TypeScript SDK is materialized |
| `PROMPT_PATROL_NO_NOTIFY` | When set (any value), suppresses OS desktop notifications (`osascript` / `notify-send` / Windows Toast) |
