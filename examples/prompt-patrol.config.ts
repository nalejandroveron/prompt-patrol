import {
  rules,
  Rule,
  and,
  or,
  not,
  IfTool,
  IfGitBranch,
  IfGitDiff,
  IfAgent,
  IfExec,
  Tools,
  Actions,
  Context,
  sh,
} from 'prompt-patrol';

export default rules({
  onError: 'fail-closed',
  stop: {
    maxRetries: 2,
    onMaxRetries: Actions.Notify('Agent stopped after max retries — needs review'),
  },
  BeforeTool: [
    // 1. Block destructive shell commands
    Rule({
      id: 'no-destructive-shell',
      criterion: IfTool({
        tool: Tools.Shell, // Maps to run_command (Antigravity), bash (OpenCode), Bash (Claude/Codex)
        command: /\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard|DROP\s+TABLE)\b/i,
      }),
      action: Actions.Deny('Blocked destructive command.'),
    }),

    // 2. Block skipping git hooks
    Rule({
      id: 'no-skip-verify',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\bgit\s+(commit|push)\b.*--no-verify\b/,
      }),
      action: Actions.Deny('Blocked: do not bypass git hooks with --no-verify.'),
    }),

    // 3. Protect secrets (works for read, edit, write, or shell)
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

    // 4. Never edit or commit directly on main/master
    Rule({
      id: 'no-edits-on-main',
      criterion: and(
        IfGitBranch(/^(main|master)$/),
        or(
          IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
          IfTool({ tool: Tools.Shell, command: /\bgit\s+commit\b/ }),
        ),
      ),
      action: Actions.Deny('Create a feature branch/worktree before modifying code or committing.'),
    }),

    // 5. Enforce repo package manager (either Deny with hint, or auto-Rewrite!)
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
    }),

    // 6. Ask human confirmation for sensitive-but-valid actions
    Rule({
      id: 'confirm-migrations',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\b(prisma\s+migrate\s+deploy|drizzle-kit\s+push)\b/,
      }),
      action: Actions.Ask('Database schema push requires explicit approval.'),
    }),

    // 7. Lock writes to a specific package (with an exception)
    Rule({
      id: 'lock-generated-files',
      criterion: and(
        IfTool({ tool: [Tools.FileWrite, Tools.FileEdit], path: 'src/generated/**' }),
        not(IfAgent('codex')), // Escape hatch if ever needed per-agent
      ),
      action: Actions.Deny('Do not edit generated files directly; run `pnpm codegen` instead.'),
    }),

    // 8. IfExec — custom predicate (exit 0 = matched, non-zero = not matched)
    Rule({
      id: 'respect-codeowners',
      criterion: and(
        IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
        IfExec(['./scripts/is-restricted-owner.sh', Context.FilePath], { timeoutMs: 2000 }),
      ),
      action: Actions.Deny('This file belongs to a restricted CODEOWNERS team.'),
    }),

    // 9. Actions.Exec — delegate the full decision (allow/deny/ask/rewrite) to a script
    Rule({
      id: 'custom-sql-guard',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\b(psql|mysql|sqlite3)\b/,
      }),
      action: Actions.Exec(['python3', './scripts/sql-policy.py'], {
        timeoutMs: 3000,
      }),
    }),
  ],

  AfterTool: [
    // 1. Auto-format edited TS/JS files immediately
    Rule({
      id: 'auto-format',
      criterion: IfTool({
        tool: [Tools.FileWrite, Tools.FileEdit],
        path: '**/*.{ts,tsx,js,jsx,json}',
      }),
      action: Actions.Shell(sh`pnpm biome format --write ${Context.FilePath}`),
    }),

    // 2. Scan written files for accidentally hardcoded secrets
    Rule({
      id: 'scan-hardcoded-secrets',
      criterion: IfTool({
        tool: [Tools.FileWrite, Tools.FileEdit],
        content: /(AKIA[0-9A-Z]{16}|sk_live_[0-9a-zA-Z]{24,}|ghp_[0-9a-zA-Z]{36})/,
      }),
      action: Actions.Warn('Potential hardcoded secret detected in edited file. Remove it immediately.'),
    }),

    // 3. Cross-agent audit log
    Rule({
      id: 'audit-log',
      criterion: IfTool({ tool: Tools.Any }),
      action: Actions.Log('.prompt-patrol/audit.jsonl'),
    }),

    // 4. Actions.FindAndReplace — modify the edited file on disk after a write/edit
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
    }),
  ],

  BeforeStop: [
    // 1. Block stopping if debug leftovers exist in git diff
    Rule({
      id: 'no-debug-leftovers',
      criterion: IfGitDiff({
        files: 'src/**/*.{ts,tsx}',
        addedLines: /\b(console\.log|debugger|\.only\()\b/,
      }),
      action: Actions.Continue(
        'Remove debug statements (`console.log`, `debugger`, `.only`) before finishing.',
      ),
    }),

    // 2. Require typecheck & tests to pass when code changed
    Rule({
      id: 'require-checks-pass',
      criterion: and(
        IfGitDiff({ files: 'src/**' }),
        IfExec(['pnpm', 'typecheck'], {
          expectExitCode: 'non-zero',
        }),
      ),
      action: Actions.Deny(
        `Typecheck failed. Fix the errors before finishing:\n${Context.LastExecOutput}`,
      ),
    }),

    // 3. IfExec + Actions.Continue also pairs cleanly for custom stop gates
    Rule({
      id: 'require-migrations-synced',
      criterion: IfExec(['./scripts/check-schema-drift.sh'], {
        expectExitCode: 1,
      }),
      action: Actions.Continue('Schema drift detected. Run `pnpm db:generate` before finishing.'),
    }),

    // 4. Notify once all stop checks pass
    Rule({
      id: 'notify-done',
      criterion: IfGitDiff({ hasChanges: true }),
      action: Actions.Notify('Agent finished and all checks passed.'),
    }),
  ],
});
