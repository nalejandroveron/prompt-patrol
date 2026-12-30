(() => {
  const INSTALL_OPTIONS = {
    npx: {
      cmd: "npx prompt-patrol init --install --bin auto",
      followup: "Scaffolds <code>prompt-patrol.config.ts</code>, wires all 4 agents, and installs <code>/pp:learn</code>.",
    },
    shell: {
      cmd: "curl -fsSL https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.sh | sh",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
    brew: {
      cmd: "brew tap nalejandroveron/prompt-patrol https://github.com/nalejandroveron/prompt-patrol && brew install nalejandroveron/prompt-patrol/prompt-patrol",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
    uvx: {
      cmd: "uvx prompt-patrol init --format py --install --bin auto",
      followup: "Scaffolds <code>prompt-patrol.config.py</code>, wires all 4 agents, and installs <code>/pp:learn</code>.",
    },
    cargo: {
      cmd: "cargo install prompt-patrol",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
    powershell: {
      cmd: "irm https://github.com/nalejandroveron/prompt-patrol/releases/latest/download/prompt-patrol-installer.ps1 | iex",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
    scoop: {
      cmd: "scoop bucket add prompt-patrol https://github.com/nalejandroveron/prompt-patrol; scoop install prompt-patrol/prompt-patrol",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
    nix: {
      cmd: "nix profile install github:nalejandroveron/prompt-patrol",
      followup: "Then run <code>prompt-patrol init --install --bin auto</code> inside any repository root.",
    },
  };

  const AGENT_NATIVE_TOOL = {
    claude: { shell: "Bash", fileRead: "Read", beforeStop: "Stop" },
    codex: { shell: "exec_command", fileRead: "read_file", beforeStop: "Stop" },
    antigravity: { shell: "run_command", fileRead: "view_file", beforeStop: "Stop" },
    opencode: { shell: "bash", fileRead: "read_file", beforeStop: "session.idle" },
  };

  function buildWireJson(agent, scenario) {
    if (scenario.kind === "rewrite") {
      if (agent === "claude" || agent === "codex") {
        return {
          hookSpecificOutput: {
            hookEventName: "PreToolUse",
            permissionDecision: "allow",
            updatedInput: { command: scenario.rewritten },
          },
        };
      }
      if (agent === "antigravity") {
        return {
          decision: "allow",
          overwrite: { CommandLine: scenario.rewritten },
        };
      }
      return {
        decision: "allow",
        updatedArgs: { command: scenario.rewritten },
      };
    }

    if (scenario.kind === "deny") {
      if (agent === "claude" || agent === "codex") {
        return {
          hookSpecificOutput: {
            hookEventName: "PreToolUse",
            permissionDecision: "deny",
            permissionDecisionReason: scenario.reason,
          },
        };
      }
      return {
        decision: "deny",
        reason: scenario.reason,
      };
    }

    if (scenario.kind === "ask") {
      if (agent === "claude") {
        return {
          hookSpecificOutput: {
            hookEventName: "PreToolUse",
            permissionDecision: "ask",
            permissionDecisionReason: scenario.reason,
          },
        };
      }
      if (agent === "codex") {
        return {
          hookSpecificOutput: {
            hookEventName: "PreToolUse",
            permissionDecision: "deny",
            permissionDecisionReason: `[ask -> deny on codex] ${scenario.reason}`,
          },
        };
      }
      if (agent === "antigravity") {
        return {
          decision: "ask",
          reason: scenario.reason,
        };
      }
      return {
        decision: "deny",
        reason: `[ask -> deny on opencode] ${scenario.reason}`,
      };
    }

    if (scenario.kind === "continue") {
      if (agent === "claude" || agent === "codex") {
        return {
          decision: "block",
          reason: scenario.reason,
        };
      }
      if (agent === "antigravity") {
        return {
          decision: "continue",
          reason: scenario.reason,
        };
      }
      return {
        decision: "continue",
        prompt: scenario.reason,
      };
    }

    return {};
  }

  const PRESET_SCENARIOS = {
    rewrite: {
      phase: "before-tool",
      toolKind: "shell",
      canonicalTool: "Tools.Shell",
      cliArgs: '--event before-tool --tool shell --cmd "npm install zod"',
      kind: "rewrite",
      rule: "enforce-pnpm",
      decision: "Allow (command rewritten)",
      highlightLabel: "Rewritten command",
      highlightValue: "pnpm install zod",
      rewritten: "pnpm install zod",
      latency: "8 ms",
    },
    secrets: {
      phase: "before-tool",
      toolKind: "fileRead",
      canonicalTool: "Tools.FileRead",
      cliArgs: '--event before-tool --tool file-read --path ".env.production"',
      kind: "deny",
      rule: "protect-secrets",
      decision: "Deny",
      reason: "Access to secret files is restricted.",
      highlightLabel: "Block reason returned to agent",
      highlightValue: "Access to secret files is restricted.",
      latency: "7 ms",
    },
    destructive: {
      phase: "before-tool",
      toolKind: "shell",
      canonicalTool: "Tools.Shell",
      cliArgs: '--event before-tool --tool shell --cmd "rm -rf src/"',
      kind: "deny",
      rule: "no-destructive-shell",
      decision: "Deny",
      reason: "Blocked destructive command.",
      highlightLabel: "Block reason returned to agent",
      highlightValue: "Blocked destructive command.",
      latency: "6 ms",
    },
    migration: {
      phase: "before-tool",
      toolKind: "shell",
      canonicalTool: "Tools.Shell",
      cliArgs: '--event before-tool --tool shell --cmd "prisma migrate deploy"',
      kind: "ask",
      rule: "confirm-migrations",
      decision: "Ask (fallback: Deny)",
      reason: "Database schema push requires explicit approval.",
      highlightLabel: "Cross-agent safety behavior",
      highlightValue: "Prompts on Claude and Antigravity; fails closed to Deny on Codex and OpenCode.",
      latency: "9 ms",
    },
    stop: {
      phase: "before-stop",
      toolKind: "beforeStop",
      canonicalTool: "IfGitDiff(src/**)",
      cliArgs: "--event before-stop",
      kind: "continue",
      rule: "no-debug-leftovers",
      decision: "Continue (retry 1 / 5)",
      reason: "Remove debug statements (console.log, debugger, .only) from src/ before finishing.",
      highlightLabel: "Feedback injected back to agent",
      highlightValue: "Remove debug statements (console.log, debugger, .only) from src/ before finishing.",
      latency: "11 ms",
    },
  };

  function evaluateCustomCommand(rawCmd) {
    const cmd = rawCmd.trim();
    if (!cmd) return null;

    if (/\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard|DROP\s+TABLE)\b/i.test(cmd)) {
      return {
        phase: "before-tool",
        toolKind: "shell",
        canonicalTool: "Tools.Shell",
        cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
        kind: "deny",
        rule: "no-destructive-shell",
        decision: "Deny",
        reason: "Blocked destructive command.",
        highlightLabel: "Block reason returned to agent",
        highlightValue: "Blocked destructive command.",
        latency: "7 ms",
      };
    }

    if (/\bgit\s+(commit|push)\b.*--no-verify\b/.test(cmd)) {
      return {
        phase: "before-tool",
        toolKind: "shell",
        canonicalTool: "Tools.Shell",
        cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
        kind: "deny",
        rule: "no-skip-verify",
        decision: "Deny",
        reason: "Blocked: do not bypass git hooks with --no-verify.",
        highlightLabel: "Block reason returned to agent",
        highlightValue: "Blocked: do not bypass git hooks with --no-verify.",
        latency: "7 ms",
      };
    }

    if (/\b(cat|less|head|tail|printenv)\b.*\.env\b/.test(cmd)) {
      return {
        phase: "before-tool",
        toolKind: "shell",
        canonicalTool: "Tools.Shell",
        cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
        kind: "deny",
        rule: "protect-secrets",
        decision: "Deny",
        reason: "Access to secret files is restricted.",
        highlightLabel: "Block reason returned to agent",
        highlightValue: "Access to secret files is restricted.",
        latency: "8 ms",
      };
    }

    if (/^\s*(npm|yarn)\s+/.test(cmd)) {
      const rewritten = cmd.replace(/^\s*(npm|yarn)\s+/, "pnpm ");
      return {
        phase: "before-tool",
        toolKind: "shell",
        canonicalTool: "Tools.Shell",
        cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
        kind: "rewrite",
        rule: "enforce-pnpm",
        decision: "Allow (command rewritten)",
        highlightLabel: "Rewritten command",
        highlightValue: rewritten,
        rewritten,
        latency: "8 ms",
      };
    }

    if (/\b(prisma\s+migrate\s+deploy|drizzle-kit\s+push)\b/.test(cmd)) {
      return {
        phase: "before-tool",
        toolKind: "shell",
        canonicalTool: "Tools.Shell",
        cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
        kind: "ask",
        rule: "confirm-migrations",
        decision: "Ask (fallback: Deny)",
        reason: "Database schema push requires explicit approval.",
        highlightLabel: "Cross-agent safety behavior",
        highlightValue: "Prompts on Claude and Antigravity; fails closed to Deny on Codex and OpenCode.",
        latency: "9 ms",
      };
    }

    return {
      phase: "before-tool",
      toolKind: "shell",
      canonicalTool: "Tools.Shell",
      cliArgs: `--event before-tool --tool shell --cmd ${JSON.stringify(cmd)}`,
      kind: "allow",
      rule: "(none)",
      decision: "Allow",
      highlightLabel: "Result",
      highlightValue: "No blocking rule matched; command executes normally.",
      latency: "6 ms",
    };
  }

  const FORMAT_CONFIGS = {
    ts: {
      filename: "prompt-patrol.config.ts",
      note: "Embedded TypeScript SDK provides full autocomplete without installing packages into node_modules.",
      init: "prompt-patrol init --install --bin auto",
      code: `import {
  rules, Rule, and, or,
  IfTool, IfGitBranch, IfGitDiff, IfExec,
  Tools, Actions, Context, sh,
} from 'prompt-patrol';

export default rules({
  onError: 'fail-closed',
  stop: { maxRetries: 5 },

  BeforeTool: [
    Rule({
      id: 'protect-secrets',
      criterion: or(
        IfTool({ tool: [Tools.FileRead, Tools.FileWrite, Tools.FileEdit], path: ['**/.env*', '**/*.key'] }),
        IfTool({ tool: Tools.Shell, command: /\\b(cat|less|head|tail|printenv)\\b.*\\.env\\b/ }),
      ),
      action: Actions.Deny('Access to secret files is restricted.'),
    }),
    Rule({
      id: 'enforce-pnpm',
      criterion: IfTool({ tool: Tools.Shell, command: /^\\s*(npm|yarn)\\s+/ }),
      action: Actions.ReplaceCommand({ find: /^\\s*(npm|yarn)\\s+/, replace: 'pnpm ' }),
    }),
  ],

  AfterTool: [
    Rule({
      id: 'auto-format',
      criterion: IfTool({ tool: [Tools.FileWrite, Tools.FileEdit], path: '**/*.{ts,tsx,js,jsx}' }),
      action: Actions.Shell(sh\`pnpm biome format --write \${Context.FilePath}\`),
    }),
  ],

  BeforeStop: [
    Rule({
      id: 'require-typecheck',
      criterion: and(
        IfGitDiff({ files: 'src/**' }),
        IfExec(['pnpm', 'typecheck'], { expectExitCode: 'non-zero' }),
      ),
      action: Actions.Continue(\`Typecheck failed:\\n\${Context.LastExecOutput}\`),
    }),
  ],
});`,
    },
    py: {
      filename: "prompt-patrol.config.py",
      note: "Embedded Python SDK works without creating a virtualenv or adding dependencies to pyproject.toml.",
      init: "prompt-patrol init --format py --install --bin auto",
      code: `import re
from prompt_patrol import (
    Actions, Context, IfExec, IfGitDiff, IfTool,
    Rule, Tools, and_, or_, rules, sh,
)

policy = rules(
    on_error="fail-closed",
    stop={"max_retries": 5},
    BeforeTool=[
        Rule(
            id="protect-secrets",
            criterion=or_(
                IfTool(
                    tool=[Tools.FileRead, Tools.FileWrite, Tools.FileEdit],
                    path=["**/.env*", "**/*.key"],
                ),
                IfTool(tool=Tools.Shell, command=re.compile(r"\\b(cat|less|head|tail|printenv)\\b.*\\.env\\b")),
            ),
            action=Actions.Deny("Access to secret files is restricted."),
        ),
        Rule(
            id="enforce-uv",
            criterion=IfTool(tool=Tools.Shell, command=re.compile(r"^\\s*pip3?\\s+install\\s+")),
            action=Actions.ReplaceCommand(find=re.compile(r"^\\s*pip3?\\s+install\\s+"), replace="uv add "),
        ),
    ],
    AfterTool=[
        Rule(
            id="auto-format-py",
            criterion=IfTool(tool=[Tools.FileWrite, Tools.FileEdit], path="**/*.py"),
            action=Actions.Shell(sh("ruff", "format", Context.FilePath)),
        ),
    ],
    BeforeStop=[
        Rule(
            id="require-ruff-pass",
            criterion=and_(
                IfGitDiff(files="src/**/*.py"),
                IfExec(["ruff", "check", "src"], expect_exit_code="non-zero"),
            ),
            action=Actions.Continue(f"Ruff check failed:\\n{Context.LastExecOutput}"),
        ),
    ],
)`,
    },
    toml: {
      filename: "prompt-patrol.config.toml",
      note: "Loaded directly by the Rust runtime with Taplo / Even Better TOML JSON Schema autocomplete.",
      init: "prompt-patrol init --format toml --install --bin auto",
      code: `#:schema ./.prompt-patrol/policy.ir.schema.json
version = 1
onError = "fail-closed"

[stop]
maxRetries = 5

[[BeforeTool]]
id = "no-destructive-shell"
enabled = true

[BeforeTool.criterion]
type = "ifTool"
tools = [{ kind = "shell" }]
command = { kind = "regex", pattern = '\\b(rm\\s+-rf|git\\s+push\\s+(--force|-f))\\b', flags = "i" }

[BeforeTool.action]
type = "deny"
reason = "Blocked destructive command."

[[AfterTool]]
id = "rustfmt-on-edit"
enabled = true

[AfterTool.criterion]
type = "ifTool"
tools = [{ kind = "fileWrite" }, { kind = "fileEdit" }]
path = { kind = "globs", patterns = ["**/*.rs"] }

[AfterTool.action]
type = "shell"
argv = ["rustfmt", "\${{pp:file_path}}"]

[[BeforeStop]]
id = "no-rust-debug-macros"
enabled = true

[BeforeStop.criterion]
type = "ifGitDiff"
files = { kind = "globs", patterns = ["src/**/*.rs", "crates/**/*.rs"] }
addedLines = { kind = "regex", pattern = '\\b(dbg!|todo!|unimplemented!)\\(', flags = "" }

[BeforeStop.action]
type = "continue"
reason = "Remove debug/placeholder macros before finishing."`,
    },
    yaml: {
      filename: "prompt-patrol.config.yaml",
      note: "Loaded natively with yaml-language-server schema validation — no compilation step needed.",
      init: "prompt-patrol init --format yaml --install --bin auto",
      code: `# yaml-language-server: $schema=./.prompt-patrol/policy.ir.schema.json
version: 1
onError: fail-closed
stop:
  maxRetries: 5

BeforeTool:
  - id: protect-secrets
    criterion:
      type: ifTool
      tools:
        - kind: fileRead
        - kind: fileWrite
        - kind: fileEdit
      path:
        kind: globs
        patterns: ['**/.env*', '**/*.pem', '**/*.key']
    action:
      type: deny
      reason: Access to secret files is restricted.

  - id: enforce-pnpm
    criterion:
      type: ifTool
      tools: [{ kind: shell }]
      command:
        kind: regex
        pattern: '^\\s*(npm|yarn)\\s+'
    action:
      type: replaceCommand
      find: { kind: regex, pattern: '^\\s*(npm|yarn)\\s+' }
      replace: 'pnpm '

AfterTool:
  - id: audit-log
    criterion:
      type: ifTool
      tools: [{ kind: any }]
    action:
      type: log
      path: .prompt-patrol/audit.jsonl`,
    },
    json: {
      filename: "prompt-patrol.config.json",
      note: "Zero-overhead declarative IR with built-in $schema support across VS Code, Cursor, and JetBrains.",
      init: "prompt-patrol init --format json --install --bin auto",
      code: `{
  "$schema": "./.prompt-patrol/policy.ir.schema.json",
  "version": 1,
  "onError": "fail-closed",
  "stop": { "maxRetries": 5 },
  "BeforeTool": [
    {
      "id": "enforce-pnpm",
      "criterion": {
        "type": "ifTool",
        "tools": [{ "kind": "shell" }],
        "command": { "kind": "regex", "pattern": "^\\\\s*(npm|yarn)\\\\s+" }
      },
      "action": {
        "type": "replaceCommand",
        "find": { "kind": "regex", "pattern": "^\\\\s*(npm|yarn)\\\\s+" },
        "replace": "pnpm "
      }
    }
  ],
  "AfterTool": [
    {
      "id": "audit-log",
      "criterion": { "type": "ifTool", "tools": [{ "kind": "any" }] },
      "action": { "type": "log", "path": ".prompt-patrol/audit.jsonl" }
    }
  ]
}`,
    },
  };

  const RECIPES = [
    {
      id: "enforce-pnpm",
      phase: "BeforeTool",
      badgeClass: "badge-rewrite",
      title: "Auto-rewrite npm or yarn to pnpm",
      desc: "Silently rewrites commands in flight instead of rejecting them and burning an extra LLM turn.",
      code: `Rule({
  id: 'enforce-pnpm',
  criterion: IfTool({
    tool: Tools.Shell,
    command: /^\\s*(npm|yarn)\\s+/,
  }),
  action: Actions.ReplaceCommand({
    find: /^\\s*(npm|yarn)\\s+/,
    replace: 'pnpm ',
  }),
})`,
    },
    {
      id: "no-edits-on-main",
      phase: "BeforeTool",
      badgeClass: "badge-deny",
      title: "Block edits and commits on main",
      desc: "Forces every coding agent to create a feature branch or git worktree before modifying source code.",
      code: `Rule({
  id: 'no-edits-on-main',
  criterion: and(
    IfGitBranch(/^(main|master)$/),
    or(
      IfTool({ tool: [Tools.FileWrite, Tools.FileEdit] }),
      IfTool({ tool: Tools.Shell, command: /\\bgit\\s+commit\\b/ }),
    ),
  ),
  action: Actions.Deny('Create a feature branch first.'),
})`,
    },
    {
      id: "guard-mcp",
      phase: "BeforeTool",
      badgeClass: "badge-ask",
      title: "Require approval for MCP SQL tools",
      desc: "Targets specific MCP servers and tools uniformly across agents, failing closed when ask is unsupported.",
      code: `Rule({
  id: 'confirm-prod-db-mcp',
  criterion: IfTool({
    tool: Tools.Mcp('postgres', 'execute_sql'),
  }),
  action: Actions.Ask('SQL via postgres MCP needs approval.'),
})`,
    },
    {
      id: "auto-format",
      phase: "AfterTool",
      badgeClass: "badge-allow",
      title: "Format edited files immediately",
      desc: "Runs your formatter right after every edit using shell-safe argument escaping via sh.",
      code: `Rule({
  id: 'auto-format',
  criterion: IfTool({
    tool: [Tools.FileWrite, Tools.FileEdit],
    path: '**/*.{ts,tsx,js,jsx,json}',
  }),
  action: Actions.Shell(
    sh\`pnpm biome format --write \${Context.FilePath}\`,
  ),
})`,
    },
    {
      id: "replace-fetch",
      phase: "AfterTool",
      badgeClass: "badge-rewrite",
      title: "Replace raw fetch with apiFetch",
      desc: "Automatically migrates deprecated calls on disk after an agent writes or edits client files.",
      code: `Rule({
  id: 'replace-raw-fetch',
  criterion: IfTool({
    tool: [Tools.FileWrite, Tools.FileEdit],
    path: 'src/client/**/*.{ts,tsx}',
  }),
  action: Actions.FindAndReplace({
    file: Context.FilePath,
    find: /\\bfetch\\(/g,
    replace: 'apiFetch(',
  }),
})`,
    },
    {
      id: "stop-typecheck",
      phase: "BeforeStop",
      badgeClass: "badge-continue",
      title: "Require clean typecheck before stopping",
      desc: "Runs typecheck only when src/ changed and bounces exact stderr output back to the agent.",
      code: `Rule({
  id: 'require-typecheck',
  criterion: and(
    IfGitDiff({ files: 'src/**' }),
    IfExec(['pnpm', 'typecheck'], {
      expectExitCode: 'non-zero',
    }),
  ),
  action: Actions.Continue(
    \`Fix type errors:\\n\${Context.LastExecOutput}\`,
  ),
})`,
    },
  ];

  const LADDER_DATA = {
    4: {
      kicker: "Level 4 · Deterministic prevention",
      title: "Block or rewrite before the tool ever executes",
      body: "Choose Level 4 for hard safety walls, forbidden files, protected branches, wrong package managers, or mistakes the model repeatedly ignores. Prefer ReplaceCommand over Deny when an automatic rewrite is unambiguous.",
      code: `Rule({
  id: 'lock-generated-files',
  criterion: IfTool({
    tool: [Tools.FileWrite, Tools.FileEdit],
    path: 'src/generated/**',
  }),
  action: Actions.Deny('Do not edit generated files directly; run \`pnpm codegen\` instead.'),
})`,
      checks: [
        "Positive check: edit src/generated/api.ts -> Deny [lock-generated-files]",
        "Negative check: edit src/api/client.ts -> Allow (no false positive)",
      ],
    },
    3: {
      kicker: "Level 3 · Post-action verification",
      title: "Auto-format after edits or gate completion at BeforeStop",
      body: "Use Level 3 when an agent should stay free to write code, then have deterministic checks verify the resulting diff, run formatters, or catch debug leftovers before the turn ends.",
      code: `Rule({
  id: 'no-debug-leftovers',
  criterion: IfGitDiff({
    files: 'src/**/*.{ts,tsx}',
    addedLines: /\\b(console\\.log|debugger|\\.only\\()\\b/,
  }),
  action: Actions.Continue('Remove debug statements from src/ before finishing.'),
})`,
      checks: [
        "Positive check: diff adds console.log in src/app.ts -> Continue [no-debug-leftovers]",
        "Negative check: diff adds console.log in scripts/seed.ts -> Allow (scoped to src/)",
      ],
    },
    2: {
      kicker: "Level 2 · Scoped just-in-time context",
      title: "Inject concise workflow reminders without repeating every turn",
      body: "When a rule requires multi-step judgment rather than a regex, /pp:learn uses IfInvocation({ firstOnly: true }) or a scoped skill so guidance arrives once without polluting every tool call.",
      code: `Rule({
  id: 'remind-targeted-tests',
  criterion: IfInvocation({ firstOnly: true }),
  action: Actions.Inject('Run targeted unit tests after editing core modules.'),
})`,
      checks: [
        "Positive check: invocation #1 -> Inject [remind-targeted-tests]",
        "Negative check: invocation #2 -> Allow (does not spam subsequent tool rounds)",
      ],
    },
    1: {
      kicker: "Level 1 · Semantic taste and architecture",
      title: "Keep purely subjective conventions in AGENTS.md",
      body: "If a mistake cannot be checked deterministically by a tool payload, git diff, or script, /pp:learn refuses to invent a brittle regex and proposes a crisp 1 to 2 line addition to AGENTS.md instead.",
      code: `# AGENTS.md
- Prefer small, composable domain helpers over deep class hierarchies.`,
      checks: [
        "Harness check: avoids brittle false-positive hooks on subjective code style",
        "Prompt stays concise: deterministic rules stay out of AGENTS.md",
      ],
    },
  };

  // State
  let currentAgent = "claude";
  let currentScenarioKey = "rewrite";
  let customScenario = null;

  // Mobile menu toggle
  const menuBtn = document.getElementById("mobile-menu-toggle");
  const mobileMenu = document.getElementById("mobile-menu");
  if (menuBtn && mobileMenu) {
    menuBtn.addEventListener("click", () => {
      const expanded = menuBtn.getAttribute("aria-expanded") === "true";
      menuBtn.setAttribute("aria-expanded", String(!expanded));
      mobileMenu.hidden = expanded;
    });
    mobileMenu.querySelectorAll("a").forEach((link) => {
      link.addEventListener("click", () => {
        menuBtn.setAttribute("aria-expanded", "false");
        mobileMenu.hidden = true;
      });
    });
  }

  // Install tabs
  const installCmdEl = document.getElementById("install-cmd");
  const installFollowupEl = document.getElementById("install-followup");
  document.querySelectorAll("[data-install]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const key = btn.getAttribute("data-install");
      const entry = key ? INSTALL_OPTIONS[key] : null;
      if (!entry) return;
      document.querySelectorAll("[data-install]").forEach((b) => {
        b.classList.toggle("is-active", b === btn);
        b.setAttribute("aria-selected", String(b === btn));
      });
      if (installCmdEl) installCmdEl.textContent = entry.cmd;
      if (installFollowupEl) installFollowupEl.innerHTML = entry.followup;
    });
  });

  // Simulator rendering
  const simStatusDot = document.getElementById("sim-status-dot");
  const simTitle = document.getElementById("sim-title");
  const simLatency = document.getElementById("sim-latency");
  const simCliCommand = document.getElementById("sim-cli-command");
  const simDecision = document.getElementById("sim-decision");
  const simRule = document.getElementById("sim-rule");
  const simTool = document.getElementById("sim-tool");
  const simHighlightLabel = document.getElementById("sim-highlight-label");
  const simHighlightValue = document.getElementById("sim-highlight-value");
  const simWireJson = document.getElementById("sim-wire-json");

  function syncAgentTabs() {
    document.querySelectorAll("[data-sim-agent]").forEach((b) => {
      const active = b.getAttribute("data-sim-agent") === currentAgent;
      b.classList.toggle("is-active", active);
      b.setAttribute("aria-selected", String(active));
    });
  }

  function syncScenarioButtons() {
    document.querySelectorAll("[data-scenario]").forEach((b) => {
      const active = !customScenario && b.getAttribute("data-scenario") === currentScenarioKey;
      b.classList.toggle("is-active", active);
    });
  }

  function renderSimulator() {
    const sc = customScenario || PRESET_SCENARIOS[currentScenarioKey];
    const nativeTool = AGENT_NATIVE_TOOL[currentAgent][sc.toolKind] || "Tool";
    const wire = buildWireJson(currentAgent, sc);

    simStatusDot.className = "status-dot";
    if (sc.kind === "deny") simStatusDot.classList.add("is-deny");
    else if (sc.kind === "ask") simStatusDot.classList.add(currentAgent === "codex" || currentAgent === "opencode" ? "is-deny" : "is-ask");
    else if (sc.kind === "rewrite") simStatusDot.classList.add("is-rewrite");
    else if (sc.kind === "continue") simStatusDot.classList.add("is-continue");

    simTitle.textContent = `simulate (${currentAgent} / ${sc.phase})`;
    simLatency.textContent = sc.latency;
    simCliCommand.textContent = `prompt-patrol simulate --agent ${currentAgent} ${sc.cliArgs}`;

    if (sc.kind === "ask" && (currentAgent === "codex" || currentAgent === "opencode")) {
      simDecision.textContent = `Deny (ask fallback on ${currentAgent})`;
    } else {
      simDecision.textContent = sc.decision;
    }

    simRule.textContent = sc.rule;
    simTool.textContent = `${nativeTool} -> ${sc.canonicalTool}`;
    simHighlightLabel.textContent = sc.highlightLabel;
    simHighlightValue.textContent = sc.highlightValue;
    simWireJson.innerHTML = highlightCode(JSON.stringify(wire, null, 2), "json");
  }

  document.querySelectorAll("[data-sim-agent]").forEach((btn) => {
    btn.addEventListener("click", () => {
      currentAgent = btn.getAttribute("data-sim-agent") || "claude";
      syncAgentTabs();
      renderSimulator();
    });
  });

  document.querySelectorAll("[data-scenario]").forEach((btn) => {
    btn.addEventListener("click", () => {
      customScenario = null;
      currentScenarioKey = btn.getAttribute("data-scenario") || "rewrite";
      syncScenarioButtons();
      renderSimulator();
    });
  });

  // Hero trace click -> load exact agent + scenario in simulator and scroll
  document.querySelectorAll("[data-jump-agent]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const agent = btn.getAttribute("data-jump-agent");
      const scenario = btn.getAttribute("data-jump-scenario");
      if (agent && AGENT_NATIVE_TOOL[agent]) currentAgent = agent;
      if (scenario && PRESET_SCENARIOS[scenario]) {
        customScenario = null;
        currentScenarioKey = scenario;
      }
      syncAgentTabs();
      syncScenarioButtons();
      renderSimulator();
      const simEl = document.getElementById("simulator");
      if (simEl) simEl.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  });

  const customInput = document.getElementById("custom-cmd-input");
  const customRunBtn = document.getElementById("run-custom-cmd");
  function triggerCustomEval() {
    if (!customInput) return;
    const evaluated = evaluateCustomCommand(customInput.value);
    if (!evaluated) return;
    customScenario = evaluated;
    syncScenarioButtons();
    renderSimulator();
  }
  if (customRunBtn) customRunBtn.addEventListener("click", triggerCustomEval);
  if (customInput) {
    customInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        triggerCustomEval();
      }
    });
  }

  // 5-Format Switcher with line numbers
  const formatCodeEl = document.getElementById("format-code");
  const formatFilenameEl = document.getElementById("format-filename");
  const formatNoteEl = document.getElementById("format-note");
  const formatInitEl = document.getElementById("format-init");

  function renderNumberedLines(html) {
    return html
      .split("\n")
      .map((line) => `<span class="code-line">${line || " "}</span>`)
      .join("");
  }

  function renderFormat(fmt) {
    const lang = FORMAT_CONFIGS[fmt] ? fmt : "ts";
    const entry = FORMAT_CONFIGS[lang];
    formatFilenameEl.textContent = entry.filename;
    if (formatNoteEl) formatNoteEl.textContent = entry.note;
    if (formatInitEl) formatInitEl.textContent = entry.init;
    formatCodeEl.innerHTML = renderNumberedLines(highlightCode(entry.code, lang));
    formatCodeEl.dataset.rawCode = entry.code;
  }

  document.querySelectorAll("[data-format]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const fmt = btn.getAttribute("data-format") || "ts";
      document.querySelectorAll("[data-format]").forEach((b) => {
        b.classList.toggle("is-active", b === btn);
        b.setAttribute("aria-selected", String(b === btn));
      });
      renderFormat(fmt);
    });
  });

  // Recipe Gallery with per-recipe Copy buttons
  const recipeGrid = document.getElementById("recipe-grid");
  function renderRecipes(filter) {
    const items = filter === "all" ? RECIPES : RECIPES.filter((r) => r.phase === filter);
    recipeGrid.innerHTML = "";
    items.forEach((r) => {
      const card = document.createElement("article");
      card.className = "recipe-card";
      card.innerHTML = `
        <div class="recipe-body">
          <div class="recipe-top">
            <h3 class="recipe-title">${escapeHtml(r.title)}</h3>
            <div class="recipe-top-right">
              <span class="badge ${r.badgeClass}">${escapeHtml(r.phase)}</span>
              <button type="button" class="recipe-copy-btn" data-recipe-id="${escapeHtml(r.id)}" aria-label="Copy ${escapeHtml(r.title)} rule">Copy</button>
            </div>
          </div>
          <p class="recipe-desc">${escapeHtml(r.desc)}</p>
        </div>
        <div class="recipe-code-wrap">
          <pre class="code-pre"><code>${highlightCode(r.code, "ts")}</code></pre>
        </div>
      `;
      recipeGrid.appendChild(card);
    });

    recipeGrid.querySelectorAll(".recipe-copy-btn").forEach((btn) => {
      btn.addEventListener("click", async () => {
        const id = btn.getAttribute("data-recipe-id");
        const recipe = RECIPES.find((item) => item.id === id);
        if (!recipe) return;
        await copyWithFeedback(btn, recipe.code);
      });
    });
  }

  document.querySelectorAll("[data-recipe-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const filter = btn.getAttribute("data-recipe-filter") || "all";
      document.querySelectorAll("[data-recipe-filter]").forEach((b) => {
        b.classList.toggle("is-active", b === btn);
        b.setAttribute("aria-selected", String(b === btn));
      });
      renderRecipes(filter);
    });
  });

  // /pp:learn Escalation Ladder
  const ladderKicker = document.getElementById("ladder-kicker");
  const ladderTitle = document.getElementById("ladder-title");
  const ladderBody = document.getElementById("ladder-body");
  const ladderCode = document.getElementById("ladder-code");
  const ladderVerify = document.getElementById("ladder-verify");

  function renderLadder(level) {
    const item = LADDER_DATA[level] || LADDER_DATA[4];
    ladderKicker.textContent = item.kicker;
    ladderTitle.textContent = item.title;
    ladderBody.textContent = item.body;
    ladderCode.innerHTML = highlightCode(item.code, level === 1 ? "md" : "ts");
    ladderVerify.innerHTML = item.checks
      .map(
        (line) =>
          `<div class="verify-row"><span class="verify-pass">PASS</span><span>${escapeHtml(line)}</span></div>`
      )
      .join("");
  }

  document.querySelectorAll("[data-ladder]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const level = Number(btn.getAttribute("data-ladder") || "4");
      document.querySelectorAll("[data-ladder]").forEach((b) => {
        b.classList.toggle("is-active", b === btn);
        b.setAttribute("aria-selected", String(b === btn));
      });
      renderLadder(level);
    });
  });

  // Copy helper
  async function copyWithFeedback(btn, text) {
    try {
      await navigator.clipboard.writeText(text);
      const touchSpan = btn.querySelector(".touch-target");
      const prevLabel = btn.textContent.trim();
      btn.textContent = "Copied";
      if (touchSpan) btn.prepend(touchSpan);
      setTimeout(() => {
        btn.textContent = prevLabel;
        if (touchSpan) btn.prepend(touchSpan);
      }, 1500);
    } catch {
      // Clipboard API unavailable
    }
  }

  document.querySelectorAll("[data-copy-target]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const targetId = btn.getAttribute("data-copy-target");
      const target = targetId ? document.getElementById(targetId) : null;
      if (!target) return;
      const raw = target.dataset.rawCode || target.textContent || "";
      await copyWithFeedback(btn, raw);
    });
  });

  function escapeHtml(str) {
    return str
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;");
  }

  function tok(cls, text) {
    return `<span class="tok-${cls}">${escapeHtml(text)}</span>`;
  }

  function scanTokens(code, regex, classify) {
    let out = "";
    let last = 0;
    let match;
    regex.lastIndex = 0;
    while ((match = regex.exec(code)) !== null) {
      if (match.index > last) {
        out += escapeHtml(code.slice(last, match.index));
      }
      out += classify(match);
      last = regex.lastIndex;
    }
    if (last < code.length) {
      out += escapeHtml(code.slice(last));
    }
    return out;
  }

  function highlightTemplateString(raw, mode) {
    const interpRe = mode === "py" ? /\{([^{}]+)\}/g : /\$\{([^}]+)\}/g;
    let out = "";
    let last = 0;
    let match;
    while ((match = interpRe.exec(raw)) !== null) {
      if (match.index > last) {
        out += tok("str", raw.slice(last, match.index));
      }
      const open = mode === "py" ? "{" : "${";
      out += tok("kw", open) + (mode === "py" ? highlightPy(match[1]) : highlightTs(match[1])) + tok("kw", "}");
      last = interpRe.lastIndex;
    }
    if (last < raw.length) {
      out += tok("str", raw.slice(last));
    }
    return out;
  }

  function highlightJson(code) {
    const re = /"(?:\\.|[^"\\])*"(?=\s*:)|"(?:\\.|[^"\\])*"|\b(?:true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?|[{}[\],:]/g;
    return scanTokens(code, re, (m) => {
      const s = m[0];
      if (s[0] === '"') {
        const nextIdx = m.index + s.length;
        const isKey = /^\s*:/.test(code.slice(nextIdx));
        return tok(isKey ? "prop" : "str", s);
      }
      if (s === "true" || s === "false" || s === "null") return tok("kw", s);
      if (/^[{}[\],:]$/.test(s)) return tok("punct", s);
      return tok("num", s);
    });
  }

  function highlightTs(code) {
    const re = /\/\/[^\n]*|`(?:\\.|[^`\\])*`|'(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*"|\/(?:\\.|[^/\\\n])+\/[gimsuy]*|\b(?:import|from|export|default|const|let|var|return|true|false|null|undefined|and|or|not)\b|\b(?:BeforeTool|AfterTool|BeforeStop|PreInvocation|SessionStart|PostInvocation|Tools|Actions|Context)\b|\b\d+(?:\.\d+)?\b|\b[A-Za-z_$][\w$]*(?=\s*:)|\b(?:Rule|IfTool|IfGitBranch|IfGitDiff|IfExec|IfInvocation|rules|sh)\b|\b[A-Za-z_$][\w$]*(?=\s*\()|[{}()[\],.:]/g;
    return scanTokens(code, re, (m) => {
      const s = m[0];
      if (s.startsWith("//")) return tok("comment", s);
      if (s.startsWith("`")) return highlightTemplateString(s, "ts");
      if (s[0] === "'" || s[0] === '"') return tok("str", s);
      if (s[0] === "/") return tok("regex", s);
      if (/^(?:import|from|export|default|const|let|var|return|true|false|null|undefined|and|or|not)$/.test(s)) return tok("kw", s);
      if (/^(?:BeforeTool|AfterTool|BeforeStop|PreInvocation|SessionStart|PostInvocation|Tools|Actions|Context)$/.test(s)) return tok("type", s);
      if (/^\d/.test(s)) return tok("num", s);
      if (/^[{}()[\],.:]$/.test(s)) return tok("punct", s);
      const after = code.slice(m.index + s.length);
      if (/^\s*:/.test(after)) return tok("prop", s);
      return tok("fn", s);
    });
  }

  function highlightPy(code) {
    const re = /#[^\n]*|\b[rfbRFB]?"(?:\\.|[^"\\])*"|\b[rfbRFB]?'(?:\\.|[^'\\])*'|\b(?:import|from|def|return|True|False|None|and_|or_|not_)\b|\b(?:BeforeTool|AfterTool|BeforeStop|PreInvocation|SessionStart|PostInvocation|Tools|Actions|Context)\b|\b\d+(?:\.\d+)?\b|\b[A-Za-z_]\w*(?=\s*=)|\b[A-Za-z_]\w*(?=\s*\()|[{}()[\],.:=]/g;
    return scanTokens(code, re, (m) => {
      const s = m[0];
      if (s.startsWith("#")) return tok("comment", s);
      if (/^[fF]["']/.test(s)) return tok("kw", s[0]) + highlightTemplateString(s.slice(1), "py");
      if (/^[rR]["']/.test(s)) return tok("kw", s[0]) + tok("regex", s.slice(1));
      if (s[0] === "'" || s[0] === '"') return tok("str", s);
      if (/^(?:import|from|def|return|True|False|None|and_|or_|not_)$/.test(s)) return tok("kw", s);
      if (/^(?:BeforeTool|AfterTool|BeforeStop|PreInvocation|SessionStart|PostInvocation|Tools|Actions|Context)$/.test(s)) return tok("type", s);
      if (/^\d/.test(s)) return tok("num", s);
      if (/^[{}()[\],.:=]$/.test(s)) return tok("punct", s);
      const after = code.slice(m.index + s.length);
      if (/^\s*=/.test(after)) return tok("prop", s);
      return tok("fn", s);
    });
  }

  function highlightTomlValue(val) {
    const re = /'(?:[^']*)'|"(?:\\.|[^"\\])*"|\b(?:true|false)\b|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][\w-]*(?=\s*=)|[{}[\],=]/g;
    return scanTokens(val, re, (m) => {
      const s = m[0];
      if (s[0] === "'" || s[0] === '"') {
        if (s.includes("${{")) {
          return s
            .replace(/\$\{\{[^}]+\}\}/g, (tpl) => `\u0000${tpl}\u0000`)
            .split("\u0000")
            .map((part) => (part.startsWith("${{") ? tok("kw", part) : tok("str", part)))
            .join("");
        }
        return tok("str", s);
      }
      if (s === "true" || s === "false") return tok("kw", s);
      if (/^\d/.test(s)) return tok("num", s);
      if (/^[{}[\],=]$/.test(s)) return tok("punct", s);
      return tok("prop", s);
    });
  }

  function highlightToml(code) {
    return code
      .split("\n")
      .map((line) => {
        if (/^\s*#/.test(line)) return tok("comment", line);
        const sec = line.match(/^(\s*)(\[\[?)([^\]]+)(\]\]?)(.*)$/);
        if (sec) {
          return (
            escapeHtml(sec[1]) +
            tok("punct", sec[2]) +
            tok("type", sec[3]) +
            tok("punct", sec[4]) +
            escapeHtml(sec[5])
          );
        }
        const kv = line.match(/^(\s*)([A-Za-z_][\w-]*)(\s*=\s*)(.*)$/);
        if (kv) {
          return escapeHtml(kv[1]) + tok("prop", kv[2]) + tok("punct", kv[3]) + highlightTomlValue(kv[4]);
        }
        return escapeHtml(line);
      })
      .join("\n");
  }

  function highlightYamlInline(val) {
    const re = /'(?:[^']*)'|"(?:\\.|[^"\\])*"|\b(?:true|false|null)\b|\b\d+(?:\.\d+)?\b|\b[A-Za-z_][\w-]*(?=\s*:)|[{}[\],:]|[^\s{}[\],:'"]+/g;
    return scanTokens(val, re, (m) => {
      const s = m[0];
      if (s[0] === "'" || s[0] === '"') return tok("str", s);
      if (s === "true" || s === "false" || s === "null") return tok("kw", s);
      if (/^\d+(?:\.\d+)?$/.test(s)) return tok("num", s);
      if (/^[{}[\],:]$/.test(s)) return tok("punct", s);
      const after = val.slice(m.index + s.length);
      if (/^\s*:/.test(after)) return tok("prop", s);
      return tok("str", s);
    });
  }

  function highlightYaml(code) {
    return code
      .split("\n")
      .map((line) => {
        if (/^\s*#/.test(line)) return tok("comment", line);
        const kv = line.match(/^(\s*)(-\s+)?([A-Za-z_][\w-]*)(:)(.*)$/);
        if (kv) {
          const indent = escapeHtml(kv[1]);
          const dash = kv[2] ? tok("punct", kv[2]) : "";
          const key = /^(?:BeforeTool|AfterTool|BeforeStop|PreInvocation|SessionStart|PostInvocation)$/.test(kv[3])
            ? tok("type", kv[3])
            : tok("prop", kv[3]);
          const colon = tok("punct", kv[4]);
          const rest = kv[5];
          if (!rest.trim()) return indent + dash + key + colon;
          const leadSpace = rest.match(/^\s*/)[0];
          const trimmed = rest.slice(leadSpace.length);
          let valHtml;
          if (/^[{[]/.test(trimmed) || /^['"]/.test(trimmed)) {
            valHtml = highlightYamlInline(trimmed);
          } else if (/^(?:true|false|null)$/.test(trimmed)) {
            valHtml = tok("kw", trimmed);
          } else if (/^\d+(?:\.\d+)?$/.test(trimmed)) {
            valHtml = tok("num", trimmed);
          } else {
            valHtml = tok("str", trimmed);
          }
          return indent + dash + key + colon + escapeHtml(leadSpace) + valHtml;
        }
        return escapeHtml(line);
      })
      .join("\n");
  }

  function highlightMd(code) {
    return code
      .split("\n")
      .map((line) => {
        if (/^#+\s/.test(line)) return tok("type", line);
        const bullet = line.match(/^(\s*-\s+)(.*)$/);
        if (bullet) return tok("kw", bullet[1]) + escapeHtml(bullet[2]);
        return escapeHtml(line);
      })
      .join("\n");
  }

  function highlightCode(code, lang) {
    if (lang === "json") return highlightJson(code);
    if (lang === "ts") return highlightTs(code);
    if (lang === "py") return highlightPy(code);
    if (lang === "toml") return highlightToml(code);
    if (lang === "yaml") return highlightYaml(code);
    if (lang === "md") return highlightMd(code);
    return escapeHtml(code);
  }

  // Initial renders
  renderSimulator();
  renderFormat("ts");
  renderRecipes("all");
  renderLadder(4);
})();
