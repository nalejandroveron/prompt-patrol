import re
from prompt_patrol import (
    Actions,
    Always,
    Context,
    IfAgent,
    IfExec,
    IfGitBranch,
    IfGitDiff,
    IfInvocation,
    IfTool,
    Rule,
    Tools,
    and_,
    not_,
    or_,
    regex,
    rules,
    sh,
)

policy = rules(
    on_error="fail-closed",
    stop={"max_retries": 5},
    SessionStart=[
        Rule(
            id="session-guidelines",
            criterion=Always(),
            action=Actions.Inject(
                "Workspace policy is enforced by prompt-patrol: use uv instead of pip, never edit secrets."
            ),
        ),
    ],
    PreInvocation=[
        Rule(
            id="turn-start-audit",
            criterion=IfInvocation(first_only=True),
            action=Actions.Log(".prompt-patrol/audit.jsonl"),
        ),
    ],
    BeforeTool=[
        # 1. Block destructive shell commands
        Rule(
            id="no-destructive-shell",
            criterion=IfTool(
                tool=Tools.Shell,
                command=re.compile(
                    r"\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard|DROP\s+TABLE)\b",
                    re.IGNORECASE,
                ),
            ),
            action=Actions.Deny("Blocked destructive command."),
        ),
        # 2. Protect secrets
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
        ),
        # 3. Never edit or commit directly on main/master
        Rule(
            id="no-edits-on-main",
            criterion=and_(
                IfGitBranch(re.compile(r"^(main|master)$")),
                or_(
                    IfTool(tool=[Tools.FileWrite, Tools.FileEdit]),
                    IfTool(tool=Tools.Shell, command=re.compile(r"\bgit\s+commit\b")),
                ),
            ),
            action=Actions.Deny(
                "Create a feature branch/worktree before modifying code or committing."
            ),
        ),
        # 4. Enforce uv over pip
        Rule(
            id="enforce-uv",
            criterion=IfTool(
                tool=Tools.Shell,
                command=re.compile(r"^\s*pip3?\s+install\s+"),
            ),
            action=Actions.ReplaceCommand(
                find=re.compile(r"^\s*pip3?\s+install\s+"),
                replace="uv add ",
            ),
        ),
        # 5. Lock generated protobuf/schema files (with optional per-agent escape hatch)
        Rule(
            id="lock-generated-files",
            criterion=and_(
                IfTool(tool=[Tools.FileWrite, Tools.FileEdit], path="src/generated/**"),
                not_(IfAgent("codex")),
            ),
            action=Actions.Deny(
                "Do not edit generated files directly; run `uv run codegen` instead."
            ),
        ),
    ],
    AfterTool=[
        # 1. Auto-format edited Python files
        Rule(
            id="auto-format-py",
            criterion=IfTool(tool=[Tools.FileWrite, Tools.FileEdit], path="**/*.py"),
            action=Actions.Shell(sh("ruff", "format", Context.FilePath)),
        ),
        # 2. Scan written files for accidentally hardcoded secrets
        Rule(
            id="scan-hardcoded-secrets",
            criterion=IfTool(
                tool=[Tools.FileWrite, Tools.FileEdit],
                content=re.compile(
                    r"(AKIA[0-9A-Z]{16}|sk_live_[0-9a-zA-Z]{24,}|ghp_[0-9a-zA-Z]{36})"
                ),
            ),
            action=Actions.Warn(
                "Potential hardcoded secret detected in edited file. Remove it immediately."
            ),
        ),
        # 3. Replace raw requests.get( with wrapped http_client.get(
        Rule(
            id="replace-raw-requests",
            criterion=IfTool(tool=[Tools.FileWrite, Tools.FileEdit], path="src/client/**/*.py"),
            action=Actions.FindAndReplace(
                file=Context.FilePath,
                find=regex(r"\brequests\.get\(", "g"),
                replace="http_client.get(",
            ),
        ),
        # 4. Cross-agent audit log
        Rule(
            id="audit-log",
            criterion=IfTool(tool=Tools.Any),
            action=Actions.Log(".prompt-patrol/audit.jsonl"),
        ),
    ],
    BeforeStop=[
        # 1. Block stopping if debugger leftovers exist in git diff
        Rule(
            id="no-debug-leftovers",
            criterion=IfGitDiff(
                files="src/**/*.py",
                added_lines=re.compile(r"\b(breakpoint\(|pdb\.set_trace\()"),
            ),
            action=Actions.Continue(
                "Remove debugger statements (`breakpoint()`, `pdb.set_trace()`) before finishing."
            ),
        ),
        # 2. Require ruff check to pass when Python code changed
        Rule(
            id="require-ruff-pass",
            criterion=and_(
                IfGitDiff(files="src/**/*.py"),
                IfExec(["ruff", "check", "src"], expect_exit_code="non-zero"),
            ),
            action=Actions.Continue(
                f"Ruff check failed. Fix lint issues before finishing:\n{Context.LastExecOutput}"
            ),
        ),
    ],
)
