use crate::config::{ensure_runtime_gitignore, write_schema_beside_ir};
use anyhow::{Result, bail};
use pp_ir::{
    ActionIr, CriterionIr, IR_VERSION, OnErrorPolicy, PathMatcher, PolicyIr, RuleIr,
    SCHEMA_FILE_NAME, StopConfig, TextMatcher, ToolRef,
};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitFormat {
    Ts,
    Py,
    Toml,
    Json,
    Yaml,
}

pub struct InitResult {
    pub config_path: PathBuf,
    pub schema_path: Option<PathBuf>,
    pub detected_stack: Vec<&'static str>,
}

fn default_starter_policy() -> PolicyIr {
    PolicyIr {
        schema: Some(format!("./.prompt-patrol/{SCHEMA_FILE_NAME}")),
        version: IR_VERSION,
        on_error: OnErrorPolicy::FailClosed,
        stop: Some(StopConfig {
            max_retries: 5,
            on_max_retries: None,
        }),
        session_start: vec![RuleIr {
            id: "session-guidelines".into(),
            enabled: true,
            criterion: CriterionIr::Always,
            action: ActionIr::Inject {
                message: "Workspace policy is enforced by prompt-patrol: never edit secrets or push directly to main.".into(),
            },
        }],
        pre_invocation: vec![RuleIr {
            id: "turn-start-audit".into(),
            enabled: true,
            criterion: CriterionIr::IfInvocation {
                num: None,
                first_only: Some(true),
            },
            action: ActionIr::Log {
                path: ".prompt-patrol/audit.jsonl".into(),
            },
        }],
        before_tool: vec![
            RuleIr {
                id: "no-destructive-shell".into(),
                enabled: true,
                criterion: CriterionIr::IfTool {
                    tools: vec![ToolRef::Shell],
                    command: Some(TextMatcher::Regex {
                        pattern: r"\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard|DROP\s+TABLE)\b".into(),
                        flags: "i".into(),
                    }),
                    path: None,
                    content: None,
                },
                action: ActionIr::Deny {
                    reason: "Blocked destructive command.".into(),
                },
            },
            RuleIr {
                id: "no-skip-verify".into(),
                enabled: true,
                criterion: CriterionIr::IfTool {
                    tools: vec![ToolRef::Shell],
                    command: Some(TextMatcher::Regex {
                        pattern: r"\bgit\s+(commit|push)\b.*--no-verify\b".into(),
                        flags: "".into(),
                    }),
                    path: None,
                    content: None,
                },
                action: ActionIr::Deny {
                    reason: "Blocked: do not bypass git hooks with --no-verify.".into(),
                },
            },
            RuleIr {
                id: "protect-secrets".into(),
                enabled: true,
                criterion: CriterionIr::Or {
                    criteria: vec![
                        CriterionIr::IfTool {
                            tools: vec![ToolRef::FileRead, ToolRef::FileWrite, ToolRef::FileEdit],
                            command: None,
                            path: Some(PathMatcher::Globs {
                                patterns: vec![
                                    "**/.env*".into(),
                                    "**/*.pem".into(),
                                    "**/*.key".into(),
                                    "~/.ssh/**".into(),
                                ],
                            }),
                            content: None,
                        },
                        CriterionIr::IfTool {
                            tools: vec![ToolRef::Shell],
                            command: Some(TextMatcher::Regex {
                                pattern: r"\b(cat|less|head|tail|printenv)\b.*\.env\b".into(),
                                flags: "".into(),
                            }),
                            path: None,
                            content: None,
                        },
                    ],
                },
                action: ActionIr::Deny {
                    reason: "Access to secret files is restricted.".into(),
                },
            },
            RuleIr {
                id: "no-edits-on-main".into(),
                enabled: true,
                criterion: CriterionIr::And {
                    criteria: vec![
                        CriterionIr::IfGitBranch {
                            matcher: TextMatcher::Regex {
                                pattern: r"^(main|master)$".into(),
                                flags: "".into(),
                            },
                        },
                        CriterionIr::Or {
                            criteria: vec![
                                CriterionIr::IfTool {
                                    tools: vec![ToolRef::FileWrite, ToolRef::FileEdit],
                                    command: None,
                                    path: None,
                                    content: None,
                                },
                                CriterionIr::IfTool {
                                    tools: vec![ToolRef::Shell],
                                    command: Some(TextMatcher::Regex {
                                        pattern: r"\bgit\s+commit\b".into(),
                                        flags: "".into(),
                                    }),
                                    path: None,
                                    content: None,
                                },
                            ],
                        },
                    ],
                },
                action: ActionIr::Deny {
                    reason: "Create a feature branch/worktree before modifying code or committing.".into(),
                },
            },
        ],
        after_tool: vec![
            RuleIr {
                id: "scan-hardcoded-secrets".into(),
                enabled: true,
                criterion: CriterionIr::IfTool {
                    tools: vec![ToolRef::FileWrite, ToolRef::FileEdit],
                    command: None,
                    path: None,
                    content: Some(TextMatcher::Regex {
                        pattern: r"(AKIA[0-9A-Z]{16}|sk_live_[0-9a-zA-Z]{24,}|ghp_[0-9a-zA-Z]{36})".into(),
                        flags: "".into(),
                    }),
                },
                action: ActionIr::Warn {
                    message: "Potential hardcoded secret detected in edited file. Remove it immediately.".into(),
                },
            },
            RuleIr {
                id: "audit-log".into(),
                enabled: true,
                criterion: CriterionIr::IfTool {
                    tools: vec![ToolRef::Any],
                    command: None,
                    path: None,
                    content: None,
                },
                action: ActionIr::Log {
                    path: ".prompt-patrol/audit.jsonl".into(),
                },
            },
        ],
        post_invocation: vec![],
        before_stop: vec![],
    }
}

pub fn scaffold_workspace_config(
    workspace_root: &Path,
    format: InitFormat,
    force: bool,
) -> Result<InitResult> {
    let filename = match format {
        InitFormat::Ts => "prompt-patrol.config.ts",
        InitFormat::Py => "prompt-patrol.config.py",
        InitFormat::Toml => "prompt-patrol.config.toml",
        InitFormat::Json => "prompt-patrol.config.json",
        InitFormat::Yaml => "prompt-patrol.config.yaml",
    };
    let config_path = workspace_root.join(filename);
    if config_path.exists() && !force {
        bail!(
            "{} already exists (pass --force to overwrite)",
            config_path.display()
        );
    }

    let mut stack = Vec::new();
    if workspace_root.join("Cargo.toml").is_file() {
        stack.push("rust");
    }
    if workspace_root.join("package.json").is_file() {
        stack.push("node/ts");
    }
    if workspace_root.join("pyproject.toml").is_file()
        || workspace_root.join("requirements.txt").is_file()
    {
        stack.push("python");
    }
    if workspace_root.join("go.mod").is_file() {
        stack.push("go");
    }

    ensure_runtime_gitignore(&workspace_root.join(".prompt-patrol"))?;

    let schema_path = match format {
        InitFormat::Ts => {
            fs::write(&config_path, TS_STARTER_TEMPLATE)?;
            None
        }
        InitFormat::Py => {
            fs::write(&config_path, PY_STARTER_TEMPLATE)?;
            None
        }
        InitFormat::Toml => {
            let ir_path = workspace_root.join(".prompt-patrol").join("policy.ir.json");
            let schema_path = write_schema_beside_ir(&ir_path)?;
            let mut policy = default_starter_policy();
            // TOML editors (Taplo / Even Better TOML) use the `#:schema` directive comment.
            policy.schema = None;
            let toml_body = toml::to_string_pretty(&policy)?;
            let content = format!(
                "#:schema ./.prompt-patrol/{SCHEMA_FILE_NAME}\n\n{toml_body}"
            );
            fs::write(&config_path, content)?;
            Some(schema_path)
        }
        InitFormat::Json => {
            let ir_path = workspace_root.join(".prompt-patrol").join("policy.ir.json");
            let schema_path = write_schema_beside_ir(&ir_path)?;
            let policy = default_starter_policy();
            fs::write(
                &config_path,
                format!("{}\n", serde_json::to_string_pretty(&policy)?),
            )?;
            Some(schema_path)
        }
        InitFormat::Yaml => {
            let ir_path = workspace_root.join(".prompt-patrol").join("policy.ir.json");
            let schema_path = write_schema_beside_ir(&ir_path)?;
            let mut policy = default_starter_policy();
            // YAML editors use the `# yaml-language-server` header comment rather than a `$schema` key.
            policy.schema = None;
            let yaml_body = serde_yaml_ng::to_string(&policy)?;
            let content = format!(
                "# yaml-language-server: $schema=./.prompt-patrol/{SCHEMA_FILE_NAME}\n{yaml_body}"
            );
            fs::write(&config_path, content)?;
            Some(schema_path)
        }
    };

    Ok(InitResult {
        config_path,
        schema_path,
        detected_stack: stack,
    })
}

const TS_STARTER_TEMPLATE: &str = r#"import {
  rules,
  Rule,
  and,
  or,
  Always,
  IfTool,
  IfGitBranch,
  IfInvocation,
  Tools,
  Actions,
} from 'prompt-patrol';

export default rules({
  onError: 'fail-closed',
  stop: {
    maxRetries: 5,
  },

  SessionStart: [
    Rule({
      id: 'session-guidelines',
      criterion: Always(),
      action: Actions.Inject(
        'Workspace policy is enforced by prompt-patrol: never edit secrets or push directly to main.',
      ),
    }),
  ],

  PreInvocation: [
    Rule({
      id: 'turn-start-audit',
      criterion: IfInvocation({ firstOnly: true }),
      action: Actions.Log('.prompt-patrol/audit.jsonl'),
    }),
  ],

  BeforeTool: [
    Rule({
      id: 'no-destructive-shell',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\b(rm\s+-rf|git\s+push\s+(--force|-f)|git\s+reset\s+--hard|DROP\s+TABLE)\b/i,
      }),
      action: Actions.Deny('Blocked destructive command.'),
    }),

    Rule({
      id: 'no-skip-verify',
      criterion: IfTool({
        tool: Tools.Shell,
        command: /\bgit\s+(commit|push)\b.*--no-verify\b/,
      }),
      action: Actions.Deny('Blocked: do not bypass git hooks with --no-verify.'),
    }),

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
  ],

  AfterTool: [
    Rule({
      id: 'scan-hardcoded-secrets',
      criterion: IfTool({
        tool: [Tools.FileWrite, Tools.FileEdit],
        content: /(AKIA[0-9A-Z]{16}|sk_live_[0-9a-zA-Z]{24,}|ghp_[0-9a-zA-Z]{36})/,
      }),
      action: Actions.Warn('Potential hardcoded secret detected in edited file. Remove it immediately.'),
    }),

    Rule({
      id: 'audit-log',
      criterion: IfTool({ tool: Tools.Any }),
      action: Actions.Log('.prompt-patrol/audit.jsonl'),
    }),
  ],

  BeforeStop: [],
});
"#;

const PY_STARTER_TEMPLATE: &str = r#"import re
from prompt_patrol import (
    Actions,
    Always,
    IfGitBranch,
    IfInvocation,
    IfTool,
    Rule,
    Tools,
    and_,
    or_,
    rules,
)

policy = rules(
    on_error="fail-closed",
    stop={"max_retries": 5},
    SessionStart=[
        Rule(
            id="session-guidelines",
            criterion=Always(),
            action=Actions.Inject(
                "Workspace policy is enforced by prompt-patrol: never edit secrets or push directly to main."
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
        Rule(
            id="no-skip-verify",
            criterion=IfTool(
                tool=Tools.Shell,
                command=re.compile(r"\bgit\s+(commit|push)\b.*--no-verify\b"),
            ),
            action=Actions.Deny("Blocked: do not bypass git hooks with --no-verify."),
        ),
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
    ],
    AfterTool=[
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
        Rule(
            id="audit-log",
            criterion=IfTool(tool=Tools.Any),
            action=Actions.Log(".prompt-patrol/audit.jsonl"),
        ),
    ],
    BeforeStop=[],
)
"#;
