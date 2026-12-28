# Agent Integrations & Capability Matrix

`prompt-patrol install` writes one static root hook per lifecycle phase into each agent's workspace configuration. Editing `prompt-patrol.config.{ts,json,yaml}` never modifies those hook registrations.

## Installed Workspace Files

| Agent | Hook File | Skills Path |
| :--- | :--- | :--- |
| **Claude Code** | `.claude/settings.json` | `.claude/skills/pp-learn` *(symlink → `../../.agents/skills/pp-learn`)* |
| **Codex CLI** | `.codex/hooks.json` | `.agents/skills/pp-learn/SKILL.md` |
| **Antigravity** | `.agents/hooks.json` | `.agents/skills/pp-learn/SKILL.md` |
| **OpenCode** | `.opencode/plugins/prompt-patrol.ts` | `.agents/skills/pp-learn/SKILL.md` |

All installers are **idempotent** and preserve your existing non-prompt-patrol hooks.

---

## Capability Matrix

| Feature | Claude Code | Codex CLI | Antigravity | OpenCode (v2 / v1) |
| :--- | :---: | :---: | :---: | :---: |
| `SessionStart` (`Actions.Inject`) | Native (`additionalContext`) | Native (`additionalContext`) | Native (`injectSteps`) | Native (`session.created`) |
| `PreInvocation` (`IfPrompt`, `Deny`, `Inject`) | Native (`UserPromptSubmit`) | Native (`UserPromptSubmit`) | Native (`PreInvocation`, `terminationBehavior`) | Native (`session.hook("prompt")` / `chat.message`) |
| `BeforeTool` (`Deny`) | Native | Native | Native | Native (throws in `execute.before`) |
| `BeforeTool` (`ReplaceCommand`) | Native (`updatedInput`) | Native (`updatedInput`) | Native (`overwrite`) | Native (mutates `ev.input` / `output.args`) |
| `BeforeTool` (`Ask`) | Native (`ask`) | Fallback (default `deny`) | Native (`ask`) | Fallback (default `deny`) |
| `AfterTool` (`Warn`) | Native (`additionalContext`) | Native (`additionalContext`) | Native (`overwriteResult`, preserves `result`) | Native (appends to tool result) |
| `PostInvocation` (`Inject`, `Continue`) | — | — | Native (`force_continue` / `terminate`) | — |
| `BeforeStop` (`Continue`) | Native (`Stop` → `block`) | Native (`Stop` → `block`) | Native (`Stop` → `continue`) | Native (`session.execution.succeeded` / `session.idle` → `session.prompt`) |

---

## Tool Normalization

`Tools.*` maps automatically across each agent's native tool names:

| Canonical Tool | Claude Code | Codex CLI | Antigravity | OpenCode |
| :--- | :--- | :--- | :--- | :--- |
| `Tools.Shell` | `Bash`, `bash`, `shell` | `Bash`, `bash`, `shell`, `exec_command`, `local_shell` | `run_command` | `shell`, `bash` |
| `Tools.FileRead` | `Read`, `NotebookRead` | `Read`, `read_file`, `view_file` | `read_file`, `view_file`, `view_file_outline`, `view_code_item` | `read`, `read_file` |
| `Tools.FileWrite` | `Write` | `Write`, `write_file` | `write_file`, `write_to_file` | `write`, `write_file` |
| `Tools.FileEdit` | `Edit`, `MultiEdit`, `NotebookEdit` | `Edit`, `apply_patch`, `patch` | `edit_file`, `replace_file_content`, `multi_replace_file_content` | `edit`, `patch`, `multiedit` |
| `Tools.Mcp(server, tool?)` | `mcp__<server>__<tool>` | `mcp__<server>__<tool>` | `mcp__<server>__<tool>` | `mcp__<server>__<tool>` |

---

## Agent-Specific Notes

### Claude Code
- Hooks are merged under `hooks.{SessionStart,UserPromptSubmit,PreToolUse,PostToolUse,Stop}` in `.claude/settings.json`.
- `MultiEdit` payloads (`edits[].new_string`) are joined automatically so `IfTool({ content })` inspects every edit chunk.

### Codex CLI
- **One-time hook trust:** Codex requires reviewing local hooks once via `/hooks` in the TUI (or passing `--dangerously-bypass-hook-trust` in automated `codex exec` runs). Because `prompt-patrol` keeps the command string in `.codex/hooks.json` constant, editing `prompt-patrol.config.ts` does **not** invalidate Codex's trust hash.
- **Linked git worktrees:** Codex resolves `.codex/hooks.json` from the **main git checkout** rather than a linked worktree (e.g. Orca child worktrees). Install Codex hooks in the main checkout once; `prompt-patrol` dynamically resolves `prompt-patrol.config.{ts,json,yaml}` from Codex's `event.cwd`, so each worktree still enforces its own policy. `prompt-patrol doctor` detects linked worktrees and reminds you automatically.
- **`apply_patch` multi-file inspection:** `prompt-patrol` parses every `*** Update File:`, `*** Add File:`, `*** Delete File:`, and `*** Move to:` path in a patch payload so path guards catch multi-file patches cleanly.
- **`Actions.Ask`:** Codex `PreToolUse` does not support `permissionDecision: "ask"`; `prompt-patrol` applies the rule's `fallback` (`deny` by default) so it never accidentally fails open.

### Antigravity
- Hooks are installed under the `"prompt-patrol"` entry in `.agents/hooks.json`, leaving any other hooks untouched.
- `AfterTool` warnings (`Actions.Warn`) append `[prompt-patrol] ...` onto the tool's original output via `overwriteResult`, so the agent sees both the result and the warning.
- `onError: 'fail-closed'` is enforced inside `prompt-patrol` itself so unexpected hook errors still cleanly block tool execution.

### OpenCode
- Generates a dual-compatible plugin at `.opencode/plugins/prompt-patrol.ts`:
  - **OpenCode v2.x:** uses `export default { id: "prompt-patrol", setup }` with `ctx.tool.hook("execute.before" | "execute.after")`, `ctx.session.hook("prompt")`, and `ctx.event.subscribe(...)`.
  - **OpenCode v1.x:** also exports `server: PromptPatrolPlugin` for backwards compatibility.
- If the `prompt-patrol` binary fails to execute or returns invalid JSON during `BeforeTool` or `PreInvocation`, the plugin fails closed with a clear error.
