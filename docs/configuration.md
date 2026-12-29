# Configuration & Rule DSL Reference

> **Formats:** **TypeScript** | [Python](./configuration_py.md) | [TOML](./configuration_toml.md) | [YAML](./configuration_yaml.md) | [JSON](./configuration_json.md)

`prompt-patrol` supports five workspace config formats (auto-discovered at the workspace root, walking up to `.git`):

1. **TypeScript / JavaScript:** `prompt-patrol.config.{ts,mts,mjs,js}` (uses Bun or Node `>= 22.6` with the bundled SDK — documented below)
2. **Python:** `prompt-patrol.config.py` ([Python reference](./configuration_py.md) — uses `python3` with the bundled `prompt_patrol.py` module)
3. **TOML:** `prompt-patrol.config.toml` ([TOML reference](./configuration_toml.md) — native parser, no external runtime; supports `#:schema ./.prompt-patrol/policy.ir.schema.json` for Taplo / Even Better TOML editors)
4. **YAML:** `prompt-patrol.config.{yaml,yml}` ([YAML reference](./configuration_yaml.md) — native parser, no external runtime; supports `# yaml-language-server: $schema=...`)
5. **JSON:** `prompt-patrol.config.json` ([JSON reference](./configuration_json.md) — native parser, no external runtime; supports `"$schema"`)

All five validate against [`schemas/policy.ir.schema.json`](../schemas/policy.ir.schema.json). See complete working examples in [`examples/`](../examples/).

---

## Top-Level Structure (`rules({ ... })`)

```ts
import {
  rules,
  Rule,
  Always,
  and,
  or,
  not,
  IfTool,
  IfGitBranch,
  IfGitDiff,
  IfAgent,
  IfPrompt,
  IfInvocation,
  IfExec,
  Tools,
  Actions,
  Context,
  sh,
} from 'prompt-patrol';

export default rules({
  onError: 'fail-closed', // 'fail-closed' (default) | 'fail-open'
  stop: {
    maxRetries: 5,        // default: 5 (writes warning to stderr when reached)
    // Optional: override what happens when maxRetries is reached:
    // onMaxRetries: Actions.Notify('Agent stopped after max retries — needs review'),
  },
  SessionStart: [],
  PreInvocation: [],
  BeforeTool: [],
  AfterTool: [],
  PostInvocation: [],
  BeforeStop: [],
});
```

### Error Handling (`onError`)
- `'fail-closed'` *(default)*: if a rule, regex, `IfExec`, or config compile fails during `BeforeTool` or `PreInvocation`, `prompt-patrol` catches the error internally and emits a valid exit-`0` agent-specific `deny` response.
- `'fail-open'`: allows execution to proceed and records a warning.

### Stop Loop Cap (`stop`)
- `maxRetries` defaults to `5` even if `stop` is omitted, preventing infinite stop-hook loops.
- When the cap is reached, `prompt-patrol` resets the session retry counter, prints a warning to `stderr` (or runs `onMaxRetries` if configured), and allows the agent to stop.
- You can optionally enable OS desktop notifications (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows) by configuring `onMaxRetries: Actions.Notify(...)` (or using `Actions.Notify(...)` in any rule).

---

## Lifecycle Phases

| Phase | CLI Hook Flag | When It Runs | Primary Uses |
| :--- | :--- | :--- | :--- |
| `SessionStart` | `--session-start` | Once when a session starts | Inject workspace guidelines (`Actions.Inject`), audit session start |
| `PreInvocation` | `--pre-invocation` | Before model invocation / user prompt submit | Block unsafe prompts (`IfPrompt` + `Deny`), turn-start reminders (`IfInvocation({ firstOnly: true })` + `Inject`) |
| `BeforeTool` | `--before-tool` | Before a tool executes | Block dangerous commands/secrets (`Deny`), human confirmation (`Ask`), auto-rewrite commands (`ReplaceCommand`), delegate policy (`Exec`) |
| `AfterTool` | `--after-tool` | After a tool finishes | Auto-format (`Shell`), codemod (`FindAndReplace`), scan written content (`Warn`), cross-agent audit (`Log`) |
| `PostInvocation` | `--post-invocation` | After tool calls finish (native on Antigravity) | Mid-turn context injection (`Inject`) or forced continuation (`Continue`) |
| `BeforeStop` | `--before-stop` | When the agent tries to finish a turn | Stop gates (`IfGitDiff` / `IfExec` + `Continue` / `Deny`), opt-in completion notifications (`Notify`) |

---

## Rules & Criteria

Each phase takes an array of `Rule({ id, enabled?, criterion, action })`. Rule `id`s must be non-empty and unique within their phase.

### Combinators
- `Always()` — always matches (useful for `SessionStart`, `audit-log`, etc.).
- `and(...criteria)` — short-circuit logical AND.
- `or(...criteria)` — short-circuit logical OR.
- `not(criterion)` — logical negation.

### `IfTool({ tool, command?, path?, content? })`
Matches a tool invocation. All specified fields must match.
- `tool`: a single `ToolRef` or array of `ToolRef`s:
  - `Tools.Shell` — `Bash` (Claude/Codex), `exec_command` (Codex), `run_command` (Antigravity), `bash`/`shell` (OpenCode)
  - `Tools.FileRead` — `Read` (Claude/Codex), `read_file`/`view_file` (Antigravity), `read` (OpenCode)
  - `Tools.FileWrite` — `Write` (Claude/Codex), `write_file`/`write_to_file` (Antigravity), `write` (OpenCode)
  - `Tools.FileEdit` — `Edit`/`MultiEdit`/`NotebookEdit` (Claude), `apply_patch` (Codex — parses every touched file path in multi-file patches), `edit_file`/`replace_file_content`/`multi_replace_file_content` (Antigravity), `edit`/`patch` (OpenCode)
  - `Tools.Any` — matches every tool
  - `Tools.Mcp(server, tool?)` — matches MCP tools (`mcp__<server>__<tool>`, omit `tool` or pass `'*'` for any tool on that server)
  - `Tools.Raw(name)` — exact escape hatch for an agent-native tool name
- `command`: `RegExp | string` (substring match for string; regex flags `i`, `m`, `s` supported)
- `path`: `string | string[] | RegExp` — glob patterns support `**`, brace expansion (`**/*.{ts,tsx}`), and `~/` home expansion (`~/.ssh/**`). Matches against both relative and absolute paths.
- `content`: `RegExp | string` — matches written/edited content from tool arguments (including multi-edit arrays) or falls back to reading the file on disk in `AfterTool`.

### `IfGitBranch(pattern)`
Matches the current git branch name (`git rev-parse --abbrev-ref HEAD`, cached per evaluation). Accepts `RegExp | string`.

### `IfGitDiff({ files?, addedLines?, removedLines?, hasChanges? })`
Inspects working-tree + staged changes against `HEAD` (cached per evaluation).
- `files`: `string | string[] | RegExp` — glob/regex against changed/untracked file paths.
- `addedLines` / `removedLines`: `RegExp | string` — **scoped strictly to the files matching `files`** (if `files` is set).
- `hasChanges`: `boolean` — matches whether the workspace has any uncommitted changes.

### `IfAgent(agent | agents)`
Matches the calling agent: `'claude' | 'codex' | 'antigravity' | 'opencode'`.

### `IfPrompt(pattern)`
Matches the user's prompt / `lastUserInput` (primarily in `PreInvocation`). Accepts `RegExp | string`.

### `IfInvocation({ num?, firstOnly? })`
Matches the model invocation index within a turn. Use `IfInvocation({ firstOnly: true })` in `PreInvocation` so turn-start reminders or audit logs fire once per turn (`invocationNum === 0`) rather than before every tool round.

### `IfExec(argv, { timeoutMs?, expectExitCode? })`
Runs an external predicate command (default timeout: `30000` ms) and stores combined stdout+stderr in `Context.LastExecOutput`.
- `expectExitCode`: `'zero'` *(default)*, `'non-zero'`, or an exact exit code integer (e.g. `1`).

---

## Actions

| Action | Behavior |
| :--- | :--- |
| `Actions.Allow(reason?)` | Explicitly allows the call (terminal in `BeforeTool`). |
| `Actions.Deny(reason)` | Hard-blocks the tool call or prompt. In `BeforeStop`, behaves like `Continue` (blocks stop). |
| `Actions.Ask(reason, { fallback? })` | Requests human confirmation on agents with native support (Claude Code, Antigravity). On Codex & OpenCode, degrades to `fallback` (`'deny'` default, `'warn'`, or `'allow'`). |
| `Actions.Continue(reason)` | Blocks stopping in `BeforeStop` (or forces continuation in `PostInvocation`) and feeds `reason` back to the agent. |
| `Actions.Inject(message)` | Injects context/instructions into the conversation (`SessionStart`, `PreInvocation`, `PostInvocation`). |
| `Actions.Warn(message)` | Surfaces a non-blocking warning back to the agent (`AfterTool`: `additionalContext` on Claude/Codex, `overwriteResult` append on Antigravity, appended output on OpenCode). |
| `Actions.Notify(message)` | Sends an OS desktop notification (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows). Opt-in; disabled when `PROMPT_PATROL_NO_NOTIFY=1`. |
| `Actions.Log(path)` | Appends a structured JSONL audit record (timestamp, ruleId, agent, phase, sessionId, cwd, tool, command, paths, prompt). |
| `Actions.ReplaceCommand({ find, replace })` | Rewrites `event.command` in `BeforeTool` and continues evaluating subsequent rules against the rewritten command. Respects `/g` flag. |
| `Actions.FindAndReplace({ file?, find, replace })` | Modifies `file` (defaults to `Context.FilePath`) on disk in `AfterTool`. Respects `/g` flag. |
| `Actions.Shell(cmd, { timeoutMs? })` | Runs an argv-safe command (no shell interpretation). In `AfterTool`, command failures record a warning instead of aborting later rules. |
| `Actions.Exec(cmd, { timeoutMs? })` | Delegates decision to an external script. Receives normalized `HookEvent` JSON on `stdin`; reads `{ decision?, reason?, updatedCommand?, warning? }` JSON on `stdout` (see [`Actions.Exec` Script Protocol](#actionsexec-script-protocol) below). |

### `Actions.Exec` Script Protocol

`Actions.Exec(argv, { timeoutMs? })` spawns `argv` directly (no shell interpolation, `Context.*` tokens supported in `argv`) with working directory `event.cwd` and a default timeout of `30000` ms. Combined stdout+stderr is stored in `Context.LastExecOutput`.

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
- **Non-empty `stdout`:** must be valid JSON matching the object above. Invalid JSON, spawn failures, or timeouts produce an engine error governed by top-level `onError` (`'fail-closed'` by default).

---

## Context Tokens & `sh` Tagged Template

Available interpolation tokens (usable in strings, `IfExec` argv, and `sh\`...\``):

| Token | Value |
| :--- | :--- |
| `Context.FilePath` | Primary file path of the tool call |
| `Context.LastExecOutput` | Combined stdout/stderr of the most recent `IfExec` / `Shell` / `Exec` |
| `Context.Command` | Current shell command (reflects earlier `ReplaceCommand` rewrites) |
| `Context.ToolName` | Raw agent tool name (e.g. `Bash`, `run_command`, `apply_patch`) |
| `Context.Agent` | Agent name (`claude`, `codex`, `antigravity`, `opencode`) |
| `Context.Cwd` | Workspace working directory from the hook payload |
| `Context.SessionId` | Agent session / conversation ID |
| `Context.GitBranch` | Current git branch name |
| `Context.Prompt` | User prompt / `lastUserInput` |

Always prefer the `sh` tagged template for `Actions.Shell` / `IfExec`:

```ts
action: Actions.Shell(sh`pnpm biome format --write ${Context.FilePath}`)
```

`sh` tokenizes static text into a JSON argv array and preserves `${Context.FilePath}` as a discrete argument so filenames with spaces, quotes, or `$(...)` can never cause shell injection.

---

## Evaluation Order

- **`BeforeTool`**: evaluates rules in order. `ReplaceCommand` mutates the working command and continues; `Log`/`Notify`/`Warn`/`Shell` run and continue; `Deny`/`Ask`/`Allow` short-circuit immediately.
- **`AfterTool`**: evaluates all matching rules in order so formatters, secret scanners, codemods, and audit logs all run.
- **`BeforeStop`**: checks `stop.maxRetries` first, then evaluates rules in order; the first matching `Continue` or `Deny` increments the session retry counter and short-circuits (so any trailing `Notify` / `Log` rule runs only if every prior stop gate passed).
