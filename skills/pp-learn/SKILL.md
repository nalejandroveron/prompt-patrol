---
name: pp:learn
description: >-
  Turn a mistake or user correction from this conversation into a durable workspace guardrail.
  Applies the harness-engineering escalation ladder (tell, show, check, block — choosing the
  weakest level that genuinely holds), updates prompt-patrol.config.{ts,json,yaml}, compiles
  with `prompt-patrol sync`, and verifies with positive and negative `prompt-patrol simulate`
  checks.
---

# `/pp:learn` — Turn Corrections into Durable Workspace Rules

When invoked after a mistake or user correction in this conversation, introspect what went
wrong and harden the workspace harness so the same mistake does not recur across Claude Code,
Codex, Antigravity, or OpenCode.

## Core Principle (Harness Engineering Ladder)

Always choose the **weakest enforcement level that genuinely holds** — do not bloat
`AGENTS.md` with prose when a deterministic check works, and do not write brittle regex blocks
for nuanced judgment calls.

| Level | Mechanism | Use When |
| :--- | :--- | :--- |
| **4. Block it** | `BeforeTool` (`Actions.Deny`, `Actions.Ask`, `Actions.ReplaceCommand`) | Hard safety walls, forbidden files/branches, wrong CLI/package manager, or a mistake the model repeatedly ignores. Prefer `ReplaceCommand` over `Deny` when an automatic rewrite is unambiguous. |
| **3. Check it** | `AfterTool` (`Actions.Warn`, `Actions.Shell`, `Actions.FindAndReplace`) or `BeforeStop` (`IfGitDiff` / `IfExec` + `Actions.Continue`) | Automated formatting/rewrites after edits, post-write secret/pattern scans, or end-of-turn verification gates (tests, typecheck, lint, debug leftovers). |
| **2. Show it** | Scoped skill in `.agents/skills/` or `SessionStart` / `PreInvocation` `Actions.Inject` | Multi-step workflows or concise turn-start reminders (`IfInvocation({ firstOnly: true })`). |
| **1. Tell it** | 1–2 lines in `AGENTS.md` / `CLAUDE.md` | Purely semantic, architectural, or taste conventions that cannot be deterministically detected by a tool call, diff, or script. |

## Procedure

1. **Introspect the correction**
   - Identify the exact trigger: tool call (`Shell`, `FileRead`, `FileWrite`, `FileEdit`, `Mcp`, `Raw`), command, file glob, edited content, git branch, git diff, or user prompt.
   - Decide whether it is deterministically checkable. If it is **not** deterministically checkable, tell the user clearly why a `prompt-patrol` rule would be brittle and propose a concise 1–2 line `AGENTS.md` entry instead (ask before editing `AGENTS.md`).

2. **Inspect the existing workspace policy**
   - Locate `prompt-patrol.config.ts`, `prompt-patrol.config.yaml`, or `prompt-patrol.config.json` at the workspace root (run `prompt-patrol doctor` if unsure).
   - If no config exists yet, offer to scaffold one with `prompt-patrol init --install`.
   - Read existing rules first. If an existing rule already covers the same concern (e.g. `protect-secrets`, `no-destructive-shell`, `no-debug-leftovers`), **extend that rule** instead of creating a duplicate.
   - For JSON/YAML configs, follow `.prompt-patrol/policy.ir.schema.json`.

3. **Draft a tight, actionable rule**
   - Pick a short, descriptive kebab-case `id` (unique within its phase).
   - Scope matchers tightly (`tool`, `path`, `command`, `files` on `IfGitDiff`) to minimize false positives.
   - **Treat error/warning/continue messages as instructions:** tell the agent *what to do instead* (e.g. `"Use pnpm instead of npm."`, `"Run pnpm codegen instead of editing src/generated/** directly."`), not just `"Blocked."`.
   - Prefer `Actions.ReplaceCommand` / `Actions.FindAndReplace` / `Actions.Shell` when auto-fixing beats interrupting the agent.
   - For `PreInvocation` injections, gate on `IfInvocation({ firstOnly: true })` so reminders do not repeat on every tool round.

4. **Compile and verify (mandatory)**
   - Run `prompt-patrol sync` and confirm it exits `0` with zero schema or validation errors.
   - Run **at least two** `prompt-patrol simulate` checks:
     1. **Positive case:** reproduces the exact mistake from this conversation and confirms the new/updated rule matches and produces the intended decision (`Deny`, `Ask`, `ReplaceCommand`, `Warn`, `Continue`, or `Inject`).
     2. **Negative case:** tests a realistic nearby valid action and confirms the rule does **not** false-positive.
   - If the positive case fails or the negative case false-positives, tighten the matcher and re-verify before finishing.

5. **Report concisely**
   - State the chosen harness level and why.
   - Name the rule `id`, phase, and file edited.
   - Include the positive and negative `prompt-patrol simulate` outcomes.
