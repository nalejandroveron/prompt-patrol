# Recipes & Troubleshooting

Practical, copy-pasteable patterns for common team workflows — plus quick answers when something doesn't behave as expected.

---

## Common Rule Recipes

### 1. Enforce Your Repo's Package Manager (Auto-Rewrite)
Instead of rejecting `npm` or `yarn` and making the agent retry a full turn, automatically rewrite the command to `pnpm` (or `bun`) before it runs:

```ts
Rule({
  id: 'enforce-pnpm',
  criterion: IfTool({
    tool: Tools.Shell,
    command: /^\s*(npm|yarn)\s+/,
  }),
  action: Actions.ReplaceCommand({
    find: /^\s*(npm|yarn)\s+/,
    replace: 'pnpm ',
  }),
})
```

### 2. Protect Secrets Across File Reads, Edits, and Shell Commands
Block both direct file access and shell inspection of `.env` files, keys, and SSH credentials:

```ts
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
})
```

### 3. Block Edits & Commits on `main` / `master`
Force agents to work on a feature branch or worktree:

```ts
Rule({
  id: 'no-edits-on-main',
  criterion: and(
    IfGitBranch(/^(main|master)$/),
    or(
      IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
      IfTool({ tool: Tools.Shell, command: /\bgit\s+commit\b/ }),
    ),
  ),
  action: Actions.Deny('Create a feature branch or worktree before modifying code or committing.'),
})
```

### 4. Lock Generated Files
Prevent agents from hand-editing generated code and tell them the exact command to run instead:

```ts
Rule({
  id: 'lock-generated-files',
  criterion: IfTool({ tool: [Tools.FileWrite, Tools.FileEdit], path: 'src/generated/**' }),
  action: Actions.Deny('Do not edit generated files directly; run `pnpm codegen` instead.'),
})
```

### 5. Auto-Format Files Right After Every Edit
Use `sh` so filenames with spaces or special characters are always passed safely:

```ts
// In AfterTool:
Rule({
  id: 'auto-format',
  criterion: IfTool({
    tool: [Tools.FileWrite, Tools.FileEdit],
    path: '**/*.{ts,tsx,js,jsx,json}',
  }),
  action: Actions.Shell(sh`pnpm biome format --write ${Context.FilePath}`),
})
```

### 6. Auto-Replace Deprecated Patterns After Edits
Rewrite raw `fetch(` calls into your project's wrapped `apiFetch(` inside client code:

```ts
// In AfterTool:
Rule({
  id: 'replace-raw-fetch',
  criterion: IfTool({
    tool: [Tools.FileWrite, Tools.FileEdit],
    path: 'src/client/**/*.{ts,tsx}',
  }),
  action: Actions.FindAndReplace({
    file: Context.FilePath,
    find: /\bfetch\(/g,
    replace: 'apiFetch(',
  }),
})
```

### 7. Guard an MCP Server Tool
Block destructive calls on a specific MCP server (or ask before running them):

```ts
Rule({
  id: 'confirm-prod-db-mcp',
  criterion: IfTool({ tool: Tools.Mcp('postgres', 'execute_sql') }),
  action: Actions.Ask('Running SQL via the postgres MCP server requires approval.'),
})
```

### 8. Run a Custom Policy Script (`IfExec` vs `Actions.Exec`)
- Use **`IfExec`** when your script just returns a yes/no exit code (e.g. checking `CODEOWNERS`, schema drift, or `pnpm typecheck`):
  ```ts
  // In BeforeStop:
  Rule({
    id: 'require-typecheck',
    criterion: and(
      IfGitDiff({ files: 'src/**' }),
      IfExec(['pnpm', 'typecheck'], { expectExitCode: 'non-zero' }),
    ),
    action: Actions.Continue(`Typecheck failed. Fix these errors before finishing:\n${Context.LastExecOutput}`),
  })
  ```
- Use **`Actions.Exec`** when your script wants to inspect the full event JSON on `stdin` and return a dynamic decision (`allow`, `deny`, `ask`, `continue`, or `updatedCommand`) on `stdout` (see the full [script protocol](./configuration.md#actionsexec-script-protocol)):
  ```ts
  Rule({
    id: 'custom-sql-guard',
    criterion: IfTool({ tool: Tools.Shell, command: /\b(psql|mysql|sqlite3)\b/ }),
    action: Actions.Exec(['python3', './scripts/sql-policy.py'], { timeoutMs: 3000 }),
  })
  ```
  Example `./scripts/sql-policy.py`:
  ```python
  import json, re, sys

  event = json.load(sys.stdin)
  cmd = event.get("command") or ""

  if re.search(r"\b(DROP|TRUNCATE)\s+TABLE\b", cmd, re.I):
      print(json.dumps({
          "decision": "deny",
          "reason": "Destructive SQL (DROP/TRUNCATE TABLE) is blocked by sql-policy.py.",
      }))
  elif re.search(r"\b(DELETE|UPDATE)\b", cmd, re.I) and "WHERE" not in cmd.upper():
      print(json.dumps({
          "decision": "ask",
          "reason": "Unfiltered DELETE/UPDATE requires explicit approval.",
      }))
  else:
      print(json.dumps({"decision": "allow"}))
  ```

### 9. Block Debug Leftovers Before an Agent Finishes
`addedLines` is scoped strictly to files matching `files`, so `console.log` inside `scripts/` won't trigger a rule targeting `src/`:

```ts
// In BeforeStop:
Rule({
  id: 'no-debug-leftovers',
  criterion: IfGitDiff({
    files: 'src/**/*.{ts,tsx}',
    addedLines: /\b(console\.log|debugger|\.only\()\b/,
  }),
  action: Actions.Continue('Remove debug statements (`console.log`, `debugger`, `.only`) from `src/` before finishing.'),
})
```

### 10. Inject a Turn-Start Reminder Without Repeating on Every Tool Call
Use `IfInvocation({ firstOnly: true })` so the reminder is injected once at the beginning of a user turn rather than before every tool round:

```ts
// In PreInvocation:
Rule({
  id: 'remind-branch-conventions',
  criterion: IfInvocation({ firstOnly: true }),
  action: Actions.Inject('Run targeted unit tests after editing core modules.'),
})
```

---

## Troubleshooting

### My rule didn't fire — how do I debug it?
1. Run `prompt-patrol doctor` inside your repo to verify your config is discovered, up to date, and hooks are installed for your agent.
2. Run `prompt-patrol simulate` with the exact tool/command/path you expected to match:
   ```bash
   prompt-patrol simulate --agent claude --event before-tool --tool shell --cmd "npm install zod"
   ```
   Check `Matched Rules` and `Decision` in the output.
3. Check `.prompt-patrol/audit.jsonl` with `prompt-patrol audit --last 20` to confirm hooks are actually firing in real sessions.

### Hooks aren't firing in Codex CLI
- **First-time trust:** Open Codex in the repo and run `/hooks` once to trust `.codex/hooks.json` (for non-interactive `codex exec`, pass `--dangerously-bypass-hook-trust`).
- **Git worktrees (e.g. Orca workspaces):** Codex loads `.codex/hooks.json` from the **main git checkout**, not from linked worktrees. Run `prompt-patrol install --agents codex --bin auto` once in the main checkout and trust it via `/hooks`; each worktree will still use its own `prompt-patrol.config.*` automatically.

### A GUI agent (Antigravity / IDE / Orca) can't find `prompt-patrol`
GUI apps often spawn hooks with a minimal `PATH` that omits `~/.cargo/bin`. Re-run:
```bash
prompt-patrol install --bin auto
```
This writes the full path to your `prompt-patrol` binary directly into each agent's hook config.

### I edited `prompt-patrol.config.ts` — do I need to re-run `install`?
No. Hooks point to `prompt-patrol`, and `prompt-patrol` automatically recompiles your config whenever `prompt-patrol.config.ts` is newer than the cached policy. Run `prompt-patrol sync` whenever you want to validate edits immediately.

### How do I silence OS notifications?
OS desktop notifications are off by default and only trigger if you add `Actions.Notify(...)` to your config. To suppress them temporarily (e.g. in CI or automated scripts), set `PROMPT_PATROL_NO_NOTIFY=1`.
