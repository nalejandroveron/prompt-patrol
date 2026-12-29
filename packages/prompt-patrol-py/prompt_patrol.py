"""
Prompt Patrol Python DSL (zero external dependencies, Python 3.9+).

Author declarative workspace policies in `prompt-patrol.config.py`:

    from prompt_patrol import rules, Rule, and_, or_, IfTool, Tools, Actions
    import re

    policy = rules(
        BeforeTool=[
            Rule(
                id="no-destructive-shell",
                criterion=IfTool(tool=Tools.Shell, command=re.compile(r"\\brm\\s+-rf\\b", re.I)),
                action=Actions.Deny("Blocked destructive command."),
            ),
        ],
    )
"""

from __future__ import annotations

import re
import shlex
from typing import Any, Literal, Pattern, Sequence, Union

IR_VERSION = 1

AgentName = Literal["claude", "codex", "antigravity", "opencode"]
OnErrorPolicy = Literal["fail-closed", "fail-open"]
AskFallback = Literal["deny", "warn", "allow"]
RegexInput = Union[Pattern[str], str, dict[str, Any]]
PathInput = Union[str, Sequence[str], Pattern[str], dict[str, Any]]


class Context:
    FilePath = "${{pp:file_path}}"
    LastExecOutput = "${{pp:last_exec_output}}"
    Command = "${{pp:command}}"
    ToolName = "${{pp:tool_name}}"
    Agent = "${{pp:agent}}"
    Cwd = "${{pp:cwd}}"
    SessionId = "${{pp:session_id}}"
    GitBranch = "${{pp:git_branch}}"
    Prompt = "${{pp:prompt}}"


class ShellTemplate:
    """Argv-safe shell command representation."""

    def __init__(self, argv: Sequence[str]) -> None:
        self.argv: list[str] = [str(a) for a in argv]

    def __repr__(self) -> str:
        return f"ShellTemplate({self.argv!r})"


def sh(*parts: Any, **kwargs: Any) -> ShellTemplate:
    """
    Build an argv-safe command without shell interpretation.

    Two ergonomic forms are supported:
    1. Explicit argv tokens:
       `sh("ruff", "format", Context.FilePath)`
    2. Single command string (split with shlex, optional format kwargs):
       `sh("ruff format {file}", file=Context.FilePath)`
    """
    if len(parts) == 1 and isinstance(parts[0], str) and (" " in parts[0] or kwargs):
        tokens = shlex.split(parts[0])
        if kwargs:
            tokens = [t.format(**kwargs) for t in tokens]
        return ShellTemplate(tokens)
    return ShellTemplate([str(p) for p in parts])


def regex(pattern: str, flags: str = "") -> dict[str, Any]:
    """Explicit regex matcher (useful when passing JS-style flags like `'g'` or `'gi'`)."""
    return {"kind": "regex", "pattern": pattern, "flags": flags}


def _re_flags_to_str(flags: int) -> str:
    out = ""
    if flags & re.IGNORECASE:
        out += "i"
    if flags & re.MULTILINE:
        out += "m"
    if flags & re.DOTALL:
        out += "s"
    return out


def _to_text_matcher(value: RegexInput) -> dict[str, Any]:
    if isinstance(value, dict) and value.get("kind") in ("regex", "literal"):
        return value
    if isinstance(value, re.Pattern):
        return {
            "kind": "regex",
            "pattern": value.pattern,
            "flags": _re_flags_to_str(value.flags),
        }
    return {"kind": "literal", "value": str(value)}


def _to_path_matcher(value: PathInput) -> dict[str, Any]:
    if isinstance(value, dict) and value.get("kind") in ("globs", "regex"):
        return value
    if isinstance(value, re.Pattern):
        return {
            "kind": "regex",
            "pattern": value.pattern,
            "flags": _re_flags_to_str(value.flags),
        }
    if isinstance(value, str):
        return {"kind": "globs", "patterns": [value]}
    return {"kind": "globs", "patterns": [str(p) for p in value]}


def _to_argv(cmd: Union[ShellTemplate, Sequence[str]]) -> list[str]:
    if isinstance(cmd, ShellTemplate):
        return list(cmd.argv)
    return [str(arg) for arg in cmd]


class Tools:
    Shell: dict[str, Any] = {"kind": "shell"}
    FileRead: dict[str, Any] = {"kind": "fileRead"}
    FileWrite: dict[str, Any] = {"kind": "fileWrite"}
    FileEdit: dict[str, Any] = {"kind": "fileEdit"}
    Any: dict[str, Any] = {"kind": "any"}

    @staticmethod
    def Mcp(server: str, tool: str | None = None) -> dict[str, Any]:
        out: dict[str, Any] = {"kind": "mcp", "server": server}
        if tool is not None:
            out["tool"] = tool
        return out

    @staticmethod
    def Raw(name: str) -> dict[str, Any]:
        return {"kind": "raw", "name": name}


def Always() -> dict[str, Any]:
    return {"type": "always"}


def and_(*criteria: dict[str, Any]) -> dict[str, Any]:
    return {"type": "and", "criteria": list(criteria)}


def or_(*criteria: dict[str, Any]) -> dict[str, Any]:
    return {"type": "or", "criteria": list(criteria)}


def not_(criterion: dict[str, Any]) -> dict[str, Any]:
    return {"type": "not", "criterion": criterion}


# Ergonomic Pythonic aliases for boolean combinators
all_of = and_
any_of = or_


def IfTool(
    *,
    tool: Union[dict[str, Any], Sequence[dict[str, Any]]],
    command: RegexInput | None = None,
    path: PathInput | None = None,
    content: RegexInput | None = None,
) -> dict[str, Any]:
    tools = [tool] if isinstance(tool, dict) else list(tool)
    out: dict[str, Any] = {"type": "ifTool", "tools": tools}
    if command is not None:
        out["command"] = _to_text_matcher(command)
    if path is not None:
        out["path"] = _to_path_matcher(path)
    if content is not None:
        out["content"] = _to_text_matcher(content)
    return out


def IfGitBranch(matcher: RegexInput) -> dict[str, Any]:
    return {"type": "ifGitBranch", "matcher": _to_text_matcher(matcher)}


def IfGitDiff(
    *,
    files: PathInput | None = None,
    added_lines: RegexInput | None = None,
    addedLines: RegexInput | None = None,
    removed_lines: RegexInput | None = None,
    removedLines: RegexInput | None = None,
    has_changes: bool | None = None,
    hasChanges: bool | None = None,
) -> dict[str, Any]:
    out: dict[str, Any] = {"type": "ifGitDiff"}
    if files is not None:
        out["files"] = _to_path_matcher(files)
    added = added_lines if added_lines is not None else addedLines
    if added is not None:
        out["addedLines"] = _to_text_matcher(added)
    removed = removed_lines if removed_lines is not None else removedLines
    if removed is not None:
        out["removedLines"] = _to_text_matcher(removed)
    changes = has_changes if has_changes is not None else hasChanges
    if changes is not None:
        out["hasChanges"] = bool(changes)
    return out


def IfAgent(agent: Union[AgentName, Sequence[AgentName]]) -> dict[str, Any]:
    agents = [agent] if isinstance(agent, str) else list(agent)
    return {"type": "ifAgent", "agents": agents}


def IfPrompt(matcher: RegexInput) -> dict[str, Any]:
    return {"type": "ifPrompt", "matcher": _to_text_matcher(matcher)}


def IfInvocation(
    *,
    num: int | None = None,
    first_only: bool | None = None,
    firstOnly: bool | None = None,
) -> dict[str, Any]:
    out: dict[str, Any] = {"type": "ifInvocation"}
    if num is not None:
        out["num"] = int(num)
    first = first_only if first_only is not None else firstOnly
    if first is not None:
        out["firstOnly"] = bool(first)
    return out


def IfExec(
    command: Union[ShellTemplate, Sequence[str]],
    *,
    timeout_ms: int | None = None,
    timeoutMs: int | None = None,
    expect_exit_code: Union[int, Literal["zero", "non-zero"]] = "zero",
    expectExitCode: Union[int, Literal["zero", "non-zero"]] | None = None,
) -> dict[str, Any]:
    expect = expectExitCode if expectExitCode is not None else expect_exit_code
    if expect == "non-zero":
        expect_ir: dict[str, Any] = {"kind": "nonZero"}
    elif isinstance(expect, int):
        expect_ir = {"kind": "exact", "code": expect}
    else:
        expect_ir = {"kind": "zero"}

    out: dict[str, Any] = {
        "type": "ifExec",
        "argv": _to_argv(command),
        "expectExitCode": expect_ir,
    }
    timeout = timeout_ms if timeout_ms is not None else timeoutMs
    if timeout is not None:
        out["timeoutMs"] = int(timeout)
    return out


class Actions:
    @staticmethod
    def Allow(reason: str | None = None) -> dict[str, Any]:
        out: dict[str, Any] = {"type": "allow"}
        if reason is not None:
            out["reason"] = reason
        return out

    @staticmethod
    def Deny(reason: str) -> dict[str, Any]:
        return {"type": "deny", "reason": reason}

    @staticmethod
    def Ask(reason: str, *, fallback: AskFallback | None = None) -> dict[str, Any]:
        out: dict[str, Any] = {"type": "ask", "reason": reason}
        if fallback is not None:
            out["fallback"] = fallback
        return out

    @staticmethod
    def Continue(reason: str) -> dict[str, Any]:
        return {"type": "continue", "reason": reason}

    @staticmethod
    def Inject(message: str) -> dict[str, Any]:
        return {"type": "inject", "message": message}

    @staticmethod
    def Warn(message: str) -> dict[str, Any]:
        return {"type": "warn", "message": message}

    @staticmethod
    def Notify(message: str) -> dict[str, Any]:
        return {"type": "notify", "message": message}

    @staticmethod
    def Log(path: str) -> dict[str, Any]:
        return {"type": "log", "path": path}

    @staticmethod
    def ReplaceCommand(*, find: RegexInput, replace: str) -> dict[str, Any]:
        return {
            "type": "replaceCommand",
            "find": _to_text_matcher(find),
            "replace": replace,
        }

    @staticmethod
    def FindAndReplace(
        *,
        find: RegexInput,
        replace: str,
        file: str | None = None,
    ) -> dict[str, Any]:
        out: dict[str, Any] = {
            "type": "findAndReplace",
            "find": _to_text_matcher(find),
            "replace": replace,
        }
        if file is not None:
            out["file"] = str(file)
        return out

    @staticmethod
    def Shell(
        command: Union[ShellTemplate, Sequence[str]],
        *,
        timeout_ms: int | None = None,
        timeoutMs: int | None = None,
    ) -> dict[str, Any]:
        out: dict[str, Any] = {"type": "shell", "argv": _to_argv(command)}
        timeout = timeout_ms if timeout_ms is not None else timeoutMs
        if timeout is not None:
            out["timeoutMs"] = int(timeout)
        return out

    @staticmethod
    def Exec(
        command: Union[ShellTemplate, Sequence[str]],
        *,
        timeout_ms: int | None = None,
        timeoutMs: int | None = None,
    ) -> dict[str, Any]:
        out: dict[str, Any] = {"type": "exec", "argv": _to_argv(command)}
        timeout = timeout_ms if timeout_ms is not None else timeoutMs
        if timeout is not None:
            out["timeoutMs"] = int(timeout)
        return out


def Rule(
    *,
    id: str,
    criterion: dict[str, Any],
    action: dict[str, Any],
    enabled: bool = True,
) -> dict[str, Any]:
    return {
        "id": id,
        "enabled": bool(enabled),
        "criterion": criterion,
        "action": action,
    }


def stop_config(
    *,
    max_retries: int = 5,
    maxRetries: int | None = None,
    on_max_retries: dict[str, Any] | None = None,
    onMaxRetries: dict[str, Any] | None = None,
) -> dict[str, Any]:
    retries = maxRetries if maxRetries is not None else max_retries
    out: dict[str, Any] = {"maxRetries": int(retries)}
    action = on_max_retries if on_max_retries is not None else onMaxRetries
    if action is not None:
        out["onMaxRetries"] = action
    return out


def rules(
    *,
    on_error: OnErrorPolicy | None = None,
    onError: OnErrorPolicy | None = None,
    stop: dict[str, Any] | None = None,
    SessionStart: Sequence[dict[str, Any]] = (),
    PreInvocation: Sequence[dict[str, Any]] = (),
    BeforeTool: Sequence[dict[str, Any]] = (),
    AfterTool: Sequence[dict[str, Any]] = (),
    PostInvocation: Sequence[dict[str, Any]] = (),
    BeforeStop: Sequence[dict[str, Any]] = (),
) -> dict[str, Any]:
    err_policy = on_error or onError or "fail-closed"
    out: dict[str, Any] = {
        "version": IR_VERSION,
        "onError": err_policy,
        "SessionStart": list(SessionStart),
        "PreInvocation": list(PreInvocation),
        "BeforeTool": list(BeforeTool),
        "AfterTool": list(AfterTool),
        "PostInvocation": list(PostInvocation),
        "BeforeStop": list(BeforeStop),
    }
    if stop is not None:
        # Accept either camelCase or snake_case keys inside stop dict
        normalized_stop: dict[str, Any] = {
            "maxRetries": int(stop.get("maxRetries", stop.get("max_retries", 5)))
        }
        on_max = stop.get("onMaxRetries", stop.get("on_max_retries"))
        if on_max is not None:
            normalized_stop["onMaxRetries"] = on_max
        out["stop"] = normalized_stop
    return out
