# Built-in Skills & `/pp:learn`

`prompt-patrol` ships an embedded registry of workspace-local agent skills that install automatically alongside your hooks (unless you opt out with `--no-skills`).

## `/pp:learn` — Turn Corrections into Verified Guardrails

When an agent makes a mistake and you correct it in chat, invoke `/pp:learn` (or ask the agent to run the `pp:learn` skill).

Rather than dumping more prose into `AGENTS.md` (which causes context rot) or writing brittle regex blocks for nuanced tasks, `/pp:learn` follows the **Harness Engineering 4-tier escalation ladder** — always choosing the **weakest level that genuinely holds**:

| Tier | Mechanism | Best For |
| :--- | :--- | :--- |
| **4. Block it** | `BeforeTool` (`Deny`, `Ask`, `ReplaceCommand`) | Hard safety boundaries, forbidden files/branches, wrong package manager, or mistakes the model keeps repeating |
| **3. Check it** | `AfterTool` (`Warn`, `Shell`, `FindAndReplace`) or `BeforeStop` (`IfGitDiff` / `IfExec` + `Continue`) | Auto-formatting, post-edit secret/pattern scans, or end-of-turn verification gates |
| **2. Show it** | Scoped skill or `SessionStart` / `PreInvocation` `Actions.Inject` | Multi-step workflows or concise turn-start reminders (`IfInvocation({ firstOnly: true })`) |
| **1. Tell it** | 1–2 lines in `AGENTS.md` / `CLAUDE.md` | Purely semantic or architectural conventions that cannot be reliably checked by a hook |

### What `/pp:learn` Does Step by Step

1. **Introspects** the mistake and correction from the current conversation.
2. **Picks the right tier** (and explicitly tells you if a hook would be brittle and a 1-line `AGENTS.md` note is better).
3. **Reads your existing config** (`prompt-patrol.config.{ts,json,yaml}`) so it extends an existing rule instead of duplicating.
4. **Writes an actionable rule** — error/warning messages instruct the agent *what to do instead*, not just `"Blocked."`.
5. **Validates and tests** with `prompt-patrol sync` plus **both** a positive `prompt-patrol simulate` case (catches the mistake) and a negative `prompt-patrol simulate` case (does not false-positive on valid work).

See the full skill source in [`skills/pp-learn/SKILL.md`](../skills/pp-learn/SKILL.md).

---

## Repo-Only Layout

All skills are strictly workspace-contained:

- **Canonical path:** `.agents/skills/pp-learn/SKILL.md` — discovered natively by **Antigravity**, **Codex**, and **OpenCode**.
- **Claude Code link:** `.claude/skills/pp-learn` — relative symlink to `../../.agents/skills/pp-learn` (falls back to a managed copy on platforms without symlink support).
- **Lockfile:** `.prompt-patrol/skills.lock.json` — tracks installed skill versions so updates never overwrite your local edits.

---

## Auto-Install, Opt-Out & Safe Auto-Update

- **Auto-install:** `prompt-patrol install` and `prompt-patrol init --install` install all built-in skills automatically.
- **Opt-out:** pass `--no-skills` to skip installing skills. Without `.prompt-patrol/skills.lock.json`, passive auto-update never installs skills behind your back.
- **Active auto-update:** runs during `prompt-patrol sync` and `prompt-patrol skills update`.
- **Passive auto-update:** runs on session start when you upgrade `prompt-patrol` (does nothing when skills are already up to date).
- **Preserves local edits:** if you edit `.agents/skills/pp-learn/SKILL.md` yourself, auto-update detects your customization and leaves your file untouched. Run `prompt-patrol skills update --force` if you want to overwrite it with the latest built-in version.
- **Clean removal:** `prompt-patrol skills remove` or `prompt-patrol uninstall` removes only prompt-patrol's own skills, never touching skills you wrote yourself.
