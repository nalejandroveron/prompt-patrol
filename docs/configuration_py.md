# Configuration & Rule DSL Reference (Python)

> **Formats:** [TypeScript](./configuration.md) | **Python** | [TOML](./configuration_toml.md) | [YAML](./configuration_yaml.md) | [JSON](./configuration_json.md)

`prompt-patrol.config.py` uses `python3` (`>= 3.9`) with the bundled zero-dependency `prompt_patrol` module (no `pip install` or virtualenv required — or run `uv add --dev prompt-patrol` / `prompt-patrol sdk-path --lang python` for IDE IntelliSense).

Define `policy = rules(...)` at module level (`config` and `default`, or a zero-arg function returning `rules(...)`, are also accepted). Every policy compiles to the canonical IR validated against [`schemas/policy.ir.schema.json`](../schemas/policy.ir.schema.json). See a complete working example in [`examples/prompt-patrol.config.py`](../examples/prompt-patrol.config.py).

---

## Top-Level Structure (`rules(...)`)

```python
import re
from prompt_patrol import (
    rules,
    stop_config,
    Rule,
    Always,
    and_,
    or_,
    not_,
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
    regex,
    sh,
)

policy = rules(
    on_error="fail-closed",  # "fail-closed" (default) | "fail-open"
    stop=stop_config(
        max_retries=5,  # default: 5 (writes warning to stderr when reached)
        # Optional: override what happens when max_retries is reached:
        # on_max_retries=Actions.Notify("Agent stopped after max retries — needs review"),
    ),
    SessionStart=[],
    PreInvocation=[],
    BeforeTool=[],
    AfterTool=[],
    PostInvocation=[],
    BeforeStop=[],
)
```

*(Note: Python helpers accept both `snake_case` — e.g. `on_error`, `max_retries`, `added_lines`, `first_only`, `timeout_ms`, `expect_exit_code` — and `camelCase` keyword aliases. `stop` also accepts a plain dict like `{"max_retries": 5}`.)*

### Error Handling (`on_error`)
- `"fail-closed"` *(default)*: if a rule, regex, `IfExec`, or config compile fails during `BeforeTool` or `PreInvocation`, `prompt-patrol` catches the error internally and emits a valid exit-`0` agent-specific `deny` response.
- `"fail-open"`: allows execution to proceed and records a warning.

### Stop Loop Cap (`stop`)
- `max_retries` defaults to `5` even if `stop` is omitted, preventing infinite stop-hook loops.
- When the cap is reached, `prompt-patrol` resets the session retry counter, prints a warning to `stderr` (or runs `on_max_retries` if configured), and allows the agent to stop.
- You can optionally enable OS desktop notifications (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows) by configuring `on_max_retries=Actions.Notify(...)` (or using `Actions.Notify(...)` in any rule).

---

## Lifecycle Phases

| Phase | CLI Hook Flag | When It Runs | Primary Uses |
| :--- | :--- | :--- | :--- |
| `SessionStart` | `--session-start` | Once when a session starts | Inject workspace guidelines (`Actions.Inject`), audit session start |
| `PreInvocation` | `--pre-invocation` | Before model invocation / user prompt submit | Block unsafe prompts (`IfPrompt` + `Deny`), turn-start reminders (`IfInvocation(first_only=True)` + `Inject`) |
| `BeforeTool` | `--before-tool` | Before a tool executes | Block dangerous commands/secrets (`Deny`), human confirmation (`Ask`), auto-rewrite commands (`ReplaceCommand`), delegate policy (`Exec`) |
| `AfterTool` | `--after-tool` | After a tool finishes | Auto-format (`Shell`), codemod (`FindAndReplace`), scan written content (`Warn`), cross-agent audit (`Log`) |
| `PostInvocation` | `--post-invocation` | After tool calls finish (native on Antigravity) | Mid-turn context injection (`Inject`) or forced continuation (`Continue`) |
| `BeforeStop` | `--before-stop` | When the agent tries to finish a turn | Stop gates (`IfGitDiff` / `IfExec` + `Continue` / `Deny`), opt-in completion notifications (`Notify`) |

---

## Rules & Criteria

Each phase takes a list of `Rule(id=..., criterion=..., action=..., enabled=True)`. Rule `id`s must be non-empty and unique within their phase.

### Combinators
- `Always()` — always matches (useful for `SessionStart`, `audit-log`, etc.).
- `and_(*criteria)` *(alias: `all_of`)* — short-circuit logical AND.
- `or_(*criteria)` *(alias: `any_of`)* — short-circuit logical OR.
- `not_(criterion)` — logical negation.

### Regexes (`re.compile` vs `regex`)
- Standard Python `re.compile(r"...", re.I | re.M | re.S)` works anywhere a regex is accepted (`re.IGNORECASE`, `re.MULTILINE`, `re.DOTALL` map to `i`, `m`, `s`).
- Use `regex(r"pattern", "g")` (or `"gi"`) when you need the global replacement flag `g` for `Actions.ReplaceCommand` or `Actions.FindAndReplace`.
- Passing a plain `str` matches as a literal substring (for `command`, `content`, `IfGitBranch`, `IfPrompt`, `added_lines`, `removed_lines`) or a glob pattern (for `path` and `files`).

### `IfTool(tool=..., command=None, path=None, content=None)`
Matches a tool invocation. All specified fields must match.
- `tool`: a single tool ref or list of tool refs:
  - `Tools.Shell` — `Bash` (Claude/Codex), `exec_command` (Codex), `run_command` (Antigravity), `bash`/`shell` (OpenCode)
  - `Tools.FileRead` — `Read` (Claude/Codex), `read_file`/`view_file` (Antigravity), `read` (OpenCode)
  - `Tools.FileWrite` — `Write` (Claude/Codex), `write_file`/`write_to_file` (Antigravity), `write` (OpenCode)
  - `Tools.FileEdit` — `Edit`/`MultiEdit`/`NotebookEdit` (Claude), `apply_patch` (Codex — parses every touched file path in multi-file patches), `edit_file`/`replace_file_content`/`multi_replace_file_content` (Antigravity), `edit`/`patch` (OpenCode)
  - `Tools.Any` — matches every tool
  - `Tools.Mcp(server, tool=None)` — matches MCP tools (`mcp__<server>__<tool>`, omit `tool` or pass `"*"` for any tool on that server)
  - `Tools.Raw(name)` — exact escape hatch for an agent-native tool name
- `command`: `re.Pattern | regex(...) | str`
- `path`: `str | list[str] | re.Pattern | regex(...)` — glob patterns support `**`, brace expansion (`**/*.{py,pyi}`), and `~/` home expansion (`~/.ssh/**`). Matches against both relative and absolute paths.
- `content`: `re.Pattern | regex(...) | str` — matches written/edited content from tool arguments (including multi-edit arrays) or falls back to reading the file on disk in `AfterTool`.

```python
Rule(
    id="protect-secrets",
    criterion=or_(
        IfTool(
            tool=[Tools.FileRead, Tools.FileWrite, Tools.FileEdit],
            path=["**/.env*", "**/*.pem", "**/*.key", "~/.ssh/**"],
        ),
        IfTool(
            tool=Tools.Shell,
            command=re.compile(r"\b(cat|less|head|tail|printenv)\b.*\.env\b"),
        ),
    ),
    action=Actions.Deny("Access to secret files is restricted."),
)
```

### `IfGitBranch(matcher)`
Matches the current git branch name (`git rev-parse --abbrev-ref HEAD`, cached per evaluation). Accepts `re.Pattern | regex(...) | str`.

```python
IfGitBranch(re.compile(r"^(main|master)$"))
```

### `IfGitDiff(files=None, added_lines=None, removed_lines=None, has_changes=None)`
Inspects working-tree + staged changes against `HEAD` (cached per evaluation).
- `files`: `str | list[str] | re.Pattern | regex(...)` — glob/regex against changed/untracked file paths.
- `added_lines` / `removed_lines`: `re.Pattern | regex(...) | str` — **scoped strictly to the files matching `files`** (if `files` is set).
- `has_changes`: `bool` — matches whether the workspace has any uncommitted changes.

```python
IfGitDiff(
    files="src/**/*.py",
    added_lines=re.compile(r"\b(breakpoint\(|pdb\.set_trace\()"),
)
```

### `IfAgent(agent)`
Matches the calling agent (`"claude"`, `"codex"`, `"antigravity"`, `"opencode"`) or a list of agent names.

```python
IfAgent(["claude", "antigravity"])
```

### `IfPrompt(matcher)`
Matches the user's prompt / `lastUserInput` (primarily in `PreInvocation`). Accepts `re.Pattern | regex(...) | str`.

```python
IfPrompt(re.compile(r"\bdrop\s+production\b", re.I))
```

### `IfInvocation(num=None, first_only=None)`
Matches the model invocation index within a turn. Use `IfInvocation(first_only=True)` in `PreInvocation` so turn-start reminders or audit logs fire once per turn (`invocationNum == 0`) rather than before every tool round.

### `IfExec(command, *, timeout_ms=None, expect_exit_code="zero")`
Runs an external predicate command (list of strings or `sh(...)`; default timeout: `30000` ms) and stores combined stdout+stderr in `Context.LastExecOutput`.
- `expect_exit_code`: `"zero"` *(default)*, `"non-zero"`, or an exact exit code integer (e.g. `1`).

```python
IfExec(["ruff", "check", "src"], timeout_ms=10000, expect_exit_code="non-zero")
```

---

## Actions

| Action | Behavior |
| :--- | :--- |
| `Actions.Allow(reason=None)` | Explicitly allows the call (terminal in `BeforeTool`). |
| `Actions.Deny(reason)` | Hard-blocks the tool call or prompt. In `BeforeStop`, behaves like `Continue` (blocks stop). |
| `Actions.Ask(reason, *, fallback=None)` | Requests human confirmation on agents with native support (Claude Code, Antigravity). On Codex & OpenCode, degrades to `fallback` (`"deny"` default, `"warn"`, or `"allow"`). |
| `Actions.Continue(reason)` | Blocks stopping in `BeforeStop` (or forces continuation in `PostInvocation`) and feeds `reason` back to the agent. |
| `Actions.Inject(message)` | Injects context/instructions into the conversation (`SessionStart`, `PreInvocation`, `PostInvocation`). |
| `Actions.Warn(message)` | Surfaces a non-blocking warning back to the agent (`AfterTool`: `additionalContext` on Claude/Codex, `overwriteResult` append on Antigravity, appended output on OpenCode). |
| `Actions.Notify(message)` | Sends an OS desktop notification (`osascript` on macOS, `notify-send` on Linux, PowerShell Toast on Windows). Opt-in; disabled when `PROMPT_PATROL_NO_NOTIFY=1`. |
| `Actions.Log(path)` | Appends a structured JSONL audit record (timestamp, ruleId, agent, phase, sessionId, cwd, tool, command, paths, prompt). |
| `Actions.ReplaceCommand(find=..., replace=...)` | Rewrites `event.command` in `BeforeTool` and continues evaluating subsequent rules against the rewritten command. Use `regex(pat, "g")` for global replace. |
| `Actions.FindAndReplace(find=..., replace=..., file=None)` | Modifies `file` (defaults to `Context.FilePath`) on disk in `AfterTool`. Use `regex(pat, "g")` for global replace. |
| `Actions.Shell(cmd, *, timeout_ms=None)` | Runs an argv-safe command (`sh(...)` or `list[str]`, no shell interpretation). In `AfterTool`, command failures record a warning instead of aborting later rules. |
| `Actions.Exec(cmd, *, timeout_ms=None)` | Delegates decision to an external script. Receives normalized `HookEvent` JSON on `stdin`; reads `{ decision?, reason?, updatedCommand?, warning? }` JSON on `stdout` (see [`Actions.Exec` Script Protocol](#actionsexec-script-protocol) below). |

### `Actions.Exec` Script Protocol

`Actions.Exec(argv, timeout_ms=...)` spawns `argv` directly (no shell interpolation, `Context.*` tokens supported in `argv`) with working directory `event.cwd` and a default timeout of `30000` ms. Combined stdout+stderr is stored in `Context.LastExecOutput`.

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
- **Non-empty `stdout`:** must be valid JSON matching the object above. Invalid JSON, spawn failures, or timeouts produce an engine error governed by top-level `on_error` (`"fail-closed"` by default).

---

## Context Tokens & `sh(...)` Helper

Available interpolation tokens (usable in f-strings, `IfExec` argv, `Actions.Shell`, and `Actions.Exec`):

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

Use `sh(...)` (or an explicit argv list) for `Actions.Shell` / `IfExec`:

```python
# Form 1: explicit argv tokens (safest)
action=Actions.Shell(sh("ruff", "format", Context.FilePath))

# Form 2: shlex-split command string with format kwargs
action=Actions.Shell(sh("ruff format {file}", file=Context.FilePath))
```

Both emit a JSON argv array with `${{pp:file_path}}` as a discrete argument so filenames with spaces, quotes, or `$(...)` can never cause shell injection.

---

## Evaluation Order

- **`BeforeTool`**: evaluates rules in order. `ReplaceCommand` mutates the working command and continues; `Log`/`Notify`/`Warn`/`Shell` run and continue; `Deny`/`Ask`/`Allow` short-circuit immediately.
- **`AfterTool`**: evaluates all matching rules in order so formatters, secret scanners, codemods, and audit logs all run.
- **`BeforeStop`**: checks `stop.max_retries` first, then evaluates rules in order; the first matching `Continue` or `Deny` increments the session retry counter and short-circuits (so any trailing `Notify` / `Log` rule runs only if every prior stop gate passed).
