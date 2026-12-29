import re
import unittest

from prompt_patrol import (
    Actions,
    Always,
    Context,
    IfAgent,
    IfExec,
    IfGitBranch,
    IfGitDiff,
    IfInvocation,
    IfPrompt,
    IfTool,
    Rule,
    Tools,
    all_of,
    any_of,
    not_,
    regex,
    rules,
    sh,
)


class TestPromptPatrolPythonDsl(unittest.TestCase):
    def test_sh_helper_argv_safe(self) -> None:
        cmd1 = sh("ruff", "format", Context.FilePath)
        self.assertEqual(cmd1.argv, ["ruff", "format", "${{pp:file_path}}"])

        cmd2 = sh("ruff format {file}", file=Context.FilePath)
        self.assertEqual(cmd2.argv, ["ruff", "format", "${{pp:file_path}}"])

    def test_serializes_full_policy_ir(self) -> None:
        policy = rules(
            on_error="fail-closed",
            stop={"max_retries": 5},
            SessionStart=[
                Rule(
                    id="welcome",
                    criterion=Always(),
                    action=Actions.Inject("Workspace rules active."),
                )
            ],
            PreInvocation=[
                Rule(
                    id="block-prod",
                    criterion=all_of(
                        IfInvocation(first_only=True),
                        IfPrompt(re.compile(r"drop\s+prod", re.IGNORECASE)),
                    ),
                    action=Actions.Deny("Refusing production drop."),
                )
            ],
            BeforeTool=[
                Rule(
                    id="lock-generated",
                    criterion=all_of(
                        IfTool(
                            tool=[Tools.FileWrite, Tools.FileEdit],
                            path="src/generated/**",
                        ),
                        not_(IfAgent("codex")),
                    ),
                    action=Actions.Deny("Do not edit generated files."),
                ),
                Rule(
                    id="enforce-uv",
                    criterion=IfTool(
                        tool=Tools.Shell,
                        command=re.compile(r"^\s*pip\s+install\s+"),
                    ),
                    action=Actions.ReplaceCommand(
                        find=re.compile(r"^\s*pip\s+install\s+"),
                        replace="uv add ",
                    ),
                ),
            ],
            AfterTool=[
                Rule(
                    id="replace-fetch",
                    criterion=any_of(
                        IfTool(tool=Tools.FileWrite, path="src/**/*.py"),
                        IfTool(tool=Tools.FileEdit, path="src/**/*.py"),
                    ),
                    action=Actions.FindAndReplace(
                        file=Context.FilePath,
                        find=regex(r"\brequests\.get\(", "g"),
                        replace="http_client.get(",
                    ),
                )
            ],
            BeforeStop=[
                Rule(
                    id="require-pytest",
                    criterion=all_of(
                        IfGitDiff(files="src/**/*.py"),
                        IfExec(["pytest", "-q"], expect_exit_code="non-zero"),
                    ),
                    action=Actions.Continue(f"Tests failed:\n{Context.LastExecOutput}"),
                )
            ],
        )

        self.assertEqual(policy["version"], 1)
        self.assertEqual(policy["onError"], "fail-closed")
        self.assertEqual(policy["stop"], {"maxRetries": 5})
        self.assertEqual(len(policy["BeforeTool"]), 2)
        self.assertEqual(
            policy["PreInvocation"][0]["criterion"]["criteria"][1]["matcher"],
            {"kind": "regex", "pattern": r"drop\s+prod", "flags": "i"},
        )
        self.assertEqual(
            policy["AfterTool"][0]["action"]["find"],
            {"kind": "regex", "pattern": r"\brequests\.get\(", "flags": "g"},
        )
        self.assertEqual(
            policy["BeforeStop"][0]["action"],
            {"type": "continue", "reason": "Tests failed:\n${{pp:last_exec_output}}"},
        )


if __name__ == "__main__":
    unittest.main()
