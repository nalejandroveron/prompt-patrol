# Configuration Reference (YAML)

> **Formats:** [TypeScript](./configuration.md) | [Python](./configuration_py.md) | [TOML](./configuration_toml.md) | **YAML** | [JSON](./configuration_json.md)

`prompt-patrol.config.yaml` (or `.yml`) is parsed natively in Rust with no external JS or Python runtime required. It maps directly to the canonical Policy IR and validates against [`schemas/policy.ir.schema.json`](../schemas/policy.ir.schema.json) (wired automatically via `# yaml-language-server: $schema=./.prompt-patrol/policy.ir.schema.json` by `prompt-patrol init --format yaml`). See a complete working example in [`examples/prompt-patrol.config.yaml`](../examples/prompt-patrol.config.yaml).

---

## Top-Level Structure

```yaml
# yaml-language-server: $schema=./.prompt-patrol/policy.ir.schema.json
version: 1
onError: fail-closed # fail-closed (default) | fail-open
stop:
  maxRetries: 5 # default: 5 (writes warning to stderr when reached)
  # Optional: override what happens when maxRetries is reached:
  # onMaxRetries:
  #   type: notify
  #   message: Agent stopped after max retries — needs review

SessionStart: []
PreInvocation: []
BeforeTool: []
AfterTool: []
PostInvocation: []
BeforeStop: []
```

### Error Handling (`onError`)
- `fail-closed` *(default)*: if a rule, regex, `ifExec`, or config parse fails during `BeforeTool` or `PreInvocation`, `prompt-patrol` catches the error internally and emits a valid exit-`0` agent-specific `deny` response.
- `fail-open`: allows execution to proceed and records a warning.

### Stop Loop Cap (`stop`)
- `maxRetries` defaults to `5` even if `stop` is omitted, preventing infinite stop-hook loops.
- When the cap is reached, `prompt-patrol` resets the session retry counter, prints a warning to `stderr` (or runs `onMaxRetries` if configured), and allows the agent to stop.
- You can optionally enable OS desktop notifications (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows) by configuring `onMaxRetries` with `type: notify` (or using a `notify` action in any rule).

---

## Lifecycle Phases

| Phase Key | CLI Hook Flag | When It Runs | Primary Uses |
| :--- | :--- | :--- | :--- |
| `SessionStart` | `--session-start` | Once when a session starts | Inject workspace guidelines (`inject`), audit session start |
| `PreInvocation` | `--pre-invocation` | Before model invocation / user prompt submit | Block unsafe prompts (`ifPrompt` + `deny`), turn-start reminders (`ifInvocation` + `inject`) |
| `BeforeTool` | `--before-tool` | Before a tool executes | Block dangerous commands/secrets (`deny`), human confirmation (`ask`), auto-rewrite commands (`replaceCommand`), delegate policy (`exec`) |
| `AfterTool` | `--after-tool` | After a tool finishes | Auto-format (`shell`), codemod (`findAndReplace`), scan written content (`warn`), cross-agent audit (`log`) |
| `PostInvocation` | `--post-invocation` | After tool calls finish (native on Antigravity) | Mid-turn context injection (`inject`) or forced continuation (`continue`) |
| `BeforeStop` | `--before-stop` | When the agent tries to finish a turn | Stop gates (`ifGitDiff` / `ifExec` + `continue` / `deny`), opt-in completion notifications (`notify`) |

---

## Rules, Matchers & Criteria

Each phase takes a list of rule mappings:

```yaml
- id: rule-id
  enabled: true # optional (default: true)
  criterion:
    # ...
  action:
    # ...
```

Rule `id`s must be non-empty and unique within their phase.

### Matchers

- **Text matcher** (`command`, `content`, `matcher`, `addedLines`, `removedLines`, `find`):
  - Regex (use single-quoted strings `'...'` so backslashes don't need double-escaping; flags `i`, `m`, `s`, plus `g` for replace actions):
    ```yaml
    kind: regex
    pattern: '\brm\s+-rf\b'
    flags: i
    ```
  - Literal substring:
    ```yaml
    kind: literal
    value: --no-verify
    ```
- **Path matcher** (`path`, `files`):
  - Globs (supports `**`, brace expansion `**/*.{ts,tsx}`, and `~/` home expansion):
    ```yaml
    kind: globs
    patterns:
      - '**/.env*'
      - '**/*.pem'
      - '~/.ssh/**'
    ```
  - Regex:
    ```yaml
    kind: regex
    pattern: '^src/generated/'
    ```

### Combinators

- **`always`** — always matches:
  ```yaml
  type: always
  ```
- **`and`** — short-circuit logical AND:
  ```yaml
  type: and
  criteria:
    - # ...
  ```
- **`or`** — short-circuit logical OR:
  ```yaml
  type: or
  criteria:
    - # ...
  ```
- **`not`** — logical negation:
  ```yaml
  type: not
  criterion:
    # ...
  ```

### `ifTool`
Matches a tool invocation. All specified fields must match.
- `tools`: list of tool refs:
  - `kind: shell` — `Bash` (Claude/Codex), `exec_command` (Codex), `run_command` (Antigravity), `bash`/`shell` (OpenCode)
  - `kind: fileRead` — `Read` (Claude/Codex), `read_file`/`view_file` (Antigravity), `read` (OpenCode)
  - `kind: fileWrite` — `Write` (Claude/Codex), `write_file`/`write_to_file` (Antigravity), `write` (OpenCode)
  - `kind: fileEdit` — `Edit`/`MultiEdit`/`NotebookEdit` (Claude), `apply_patch` (Codex), `edit_file`/`replace_file_content`/`multi_replace_file_content` (Antigravity), `edit`/`patch` (OpenCode)
  - `kind: any` — matches every tool
  - `kind: mcp` with `server: postgres` and optional `tool: query` (omit `tool` or use `'*'` for any tool on that server)
  - `kind: raw` with `name: SomeAgentTool` — exact escape hatch for an agent-native tool name
- `command` *(optional)*: text matcher
- `path` *(optional)*: path matcher (matches against both relative and absolute paths)
- `content` *(optional)*: text matcher (matches written/edited content or falls back to reading the file on disk in `AfterTool`)

```yaml
type: ifTool
tools:
  - kind: fileWrite
  - kind: fileEdit
path:
  kind: globs
  patterns:
    - 'src/generated/**'
```

### `ifGitBranch`
Matches the current git branch name (`git rev-parse --abbrev-ref HEAD`, cached per evaluation):

```yaml
type: ifGitBranch
matcher:
  kind: regex
  pattern: '^(main|master)$'
```

### `ifGitDiff`
Inspects working-tree + staged changes against `HEAD` (cached per evaluation):
- `files` *(optional)*: path matcher against changed/untracked file paths.
- `addedLines` / `removedLines` *(optional)*: text matcher — **scoped strictly to the files matching `files`** (if `files` is set).
- `hasChanges` *(optional)*: boolean — matches whether the workspace has any uncommitted changes.

```yaml
type: ifGitDiff
files:
  kind: globs
  patterns:
    - 'src/**/*.{ts,tsx}'
addedLines:
  kind: regex
  pattern: '\b(console\.log|debugger)\b'
```

### `ifAgent`
Matches the calling agent (`claude`, `codex`, `antigravity`, `opencode`):

```yaml
type: ifAgent
agents:
  - claude
  - antigravity
```

### `ifPrompt`
Matches the user's prompt / `lastUserInput` (primarily in `PreInvocation`):

```yaml
type: ifPrompt
matcher:
  kind: regex
  pattern: '\bdrop\s+production\b'
  flags: i
```

### `ifInvocation`
Matches the model invocation index within a turn. Use `firstOnly: true` in `PreInvocation` so turn-start reminders or audit logs fire once per turn (`invocationNum === 0`) rather than before every tool round:

```yaml
type: ifInvocation
firstOnly: true
```

*(You can also pass `num: 0` to match a specific invocation index.)*

### `ifExec`
Runs an external predicate command (default timeout: `30000` ms) and stores combined stdout+stderr in `${{pp:last_exec_output}}`.
- `expectExitCode` *(optional, default `kind: zero`)*:
  - `kind: zero`
  - `kind: nonZero`
  - `kind: exact` with `code: 1`

```yaml
type: ifExec
argv:
  - pnpm
  - typecheck
timeoutMs: 30000
expectExitCode:
  kind: nonZero
```

---

## Actions

| Action Type | Fields & Behavior |
| :--- | :--- |
| `allow` | `reason?` — explicitly allows the call (terminal in `BeforeTool`). |
| `deny` | `reason` — hard-blocks the tool call or prompt. In `BeforeStop`, behaves like `continue` (blocks stop). |
| `ask` | `reason`, `fallback?` (`deny` default, `warn`, or `allow`) — requests human confirmation on Claude Code / Antigravity; degrades to `fallback` on Codex & OpenCode. |
| `continue` | `reason` — blocks stopping in `BeforeStop` (or forces continuation in `PostInvocation`) and feeds `reason` back to the agent. |
| `inject` | `message` — injects context/instructions into the conversation (`SessionStart`, `PreInvocation`, `PostInvocation`). |
| `warn` | `message` — surfaces a non-blocking warning back to the agent (`AfterTool`). |
| `notify` | `message` — sends an OS desktop notification (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows). Opt-in; disabled when `PROMPT_PATROL_NO_NOTIFY=1`. |
| `log` | `path` — appends a structured JSONL audit record (timestamp, ruleId, agent, phase, sessionId, cwd, tool, command, paths, prompt). |
| `replaceCommand` | `find` (text matcher), `replace` — rewrites `event.command` in `BeforeTool` and continues evaluating subsequent rules against the rewritten command. Respects `flags: g`. |
| `findAndReplace` | `file?` (defaults to `${{pp:file_path}}`), `find` (text matcher), `replace` — modifies `file` on disk in `AfterTool`. Respects `flags: g`. |
| `shell` | `argv` (list of strings), `timeoutMs?` — runs an argv-safe command (no shell interpretation). In `AfterTool`, command failures record a warning instead of aborting later rules. |
| `exec` | `argv` (list of strings), `timeoutMs?` — delegates decision to an external script. Receives normalized `HookEvent` JSON on `stdin`; reads `{ decision?, reason?, updatedCommand?, warning? }` JSON on `stdout` (see [`exec` Script Protocol](#exec-script-protocol) below). |

Example actions in YAML:

```yaml
# ReplaceCommand
action:
  type: replaceCommand
  find:
    kind: regex
    pattern: '^\s*(npm|yarn)\s+'
  replace: 'pnpm '

# Shell (argv-safe)
action:
  type: shell
  argv:
    - pnpm
    - biome
    - format
    - --write
    - '${{pp:file_path}}'

# Exec (delegate to external script)
action:
  type: exec
  argv:
    - python3
    - ./scripts/sql-policy.py
  timeoutMs: 3000
```

### `exec` Script Protocol

`type: exec` spawns `argv` directly (no shell interpolation, context tokens supported in `argv`) with working directory `event.cwd` and a default timeout of `30000` ms. Combined stdout+stderr is stored in `${{pp:last_exec_output}}`.

#### Input (`stdin`)
`prompt-patrol` writes the normalized `HookEvent` as JSON to `stdin`:

```json
{
  "agent": "claude",
  "phase": "before-tool",
  "sessionId": "session-123",
  "cwd": "/path/to/repo",
  "tool": { "kind": "shell" },
  "rawToolName": "Bash",
  "command": "psql -c 'DROP TABLE users;'",
  "paths": [],
  "content": null,
  "toolOutput": null,
  "prompt": null,
  "invocationNum": null,
  "rawArgs": { "command": "psql -c 'DROP TABLE users;'" },
  "stopContinuationActive": false
}
```

- `agent`: `"claude" | "codex" | "antigravity" | "opencode"`
- `phase`: `"session-start" | "pre-invocation" | "before-tool" | "after-tool" | "post-invocation" | "before-stop"`
- `tool`: `null` or one of `{ "kind": "shell" | "fileRead" | "fileWrite" | "fileEdit" }`, `{ "kind": "mcp", "server": "...", "tool": "..." }`, or `{ "kind": "other", "name": "..." }`

#### Output (`stdout`)
Return a JSON object on `stdout` (all fields are optional):

| Field | Type | Behavior |
| :--- | :--- | :--- |
| `decision` | `"allow" \| "deny" \| "block" \| "ask" \| "continue"` | Defaults to `"allow"` when omitted. `"deny"`/`"block"`, `"ask"`, and `"continue"` short-circuit immediately; `"allow"` continues evaluating later rules. In `BeforeStop`, `"deny"`/`"block"` behaves like `"continue"` and increments the stop retry counter. |
| `reason` | `string` | Message returned to the agent or user for `"deny"`, `"ask"`, or `"continue"`. |
| `updatedCommand` | `string` | Rewrites `event.command` in `BeforeTool` (later rules see the rewritten command if `decision` is `"allow"`/omitted). |
| `warning` | `string` | Appends a non-blocking warning to the hook response. |

#### Exit-Code Fallback & Error Handling
- **Empty `stdout` + exit `0`:** treated as `"allow"` (continues evaluating subsequent rules).
- **Empty `stdout` + non-zero exit:** treated as `"deny"` using trimmed `stderr` as the reason (or `"Blocked by rule \`<id>\`"` if `stderr` is empty).
- **Non-empty `stdout`:** must be valid JSON matching the object above. Invalid JSON, spawn failures, or timeouts produce an engine error governed by top-level `onError` (`fail-closed` by default).

---

## Context Tokens

Available interpolation tokens (usable in action messages/reasons, `file`, and `argv` elements — quote them in YAML strings):

| Token | Value |
| :--- | :--- |
| `${{pp:file_path}}` | Primary file path of the tool call |
| `${{pp:last_exec_output}}` | Combined stdout/stderr of the most recent `ifExec` / `shell` / `exec` |
| `${{pp:command}}` | Current shell command (reflects earlier `replaceCommand` rewrites) |
| `${{pp:tool_name}}` | Raw agent tool name (e.g. `Bash`, `run_command`, `apply_patch`) |
| `${{pp:agent}}` | Agent name (`claude`, `codex`, `antigravity`, `opencode`) |
| `${{pp:cwd}}` | Workspace working directory from the hook payload |
| `${{pp:session_id}}` | Agent session / conversation ID |
| `${{pp:git_branch}}` | Current git branch name |
| `${{pp:prompt}}` | User prompt / `lastUserInput` |

Pass commands as discrete `argv` elements (never concatenated into a shell string) so filenames with spaces, quotes, or `$(...)` can never cause shell injection:

```yaml
action:
  type: shell
  argv: ['pnpm', 'biome', 'format', '--write', '${{pp:file_path}}']
```

---

## Evaluation Order

- **`BeforeTool`**: evaluates rules in order. `replaceCommand` mutates the working command and continues; `log`/`notify`/`warn`/`shell` run and continue; `deny`/`ask`/`allow` short-circuit immediately.
- **`AfterTool`**: evaluates all matching rules in order so formatters, secret scanners, codemods, and audit logs all run.
- **`BeforeStop`**: checks `stop.maxRetries` first, then evaluates rules in order; the first matching `continue` or `deny` increments the session retry counter and short-circuits (so any trailing `notify` / `log` rule runs only if every prior stop gate passed).
