use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current IR schema version emitted by the TypeScript compiler and consumed by the Rust engine.
pub const IR_VERSION: u32 = 1;

/// Canonical filename for the generated Policy IR JSON Schema.
pub const SCHEMA_FILE_NAME: &str = "policy.ir.schema.json";

/// Generate the canonical JSON Schema (Draft 2020-12) for `PolicyIr`.
pub fn policy_ir_schema() -> schemars::Schema {
    schemars::schema_for!(PolicyIr)
}

/// Generate the canonical pretty-printed JSON Schema string for `PolicyIr`.
pub fn policy_ir_schema_json() -> String {
    let schema = policy_ir_schema();
    format!(
        "{}\n",
        serde_json::to_string_pretty(&schema).expect("PolicyIr schema serialization cannot fail")
    )
}

/// Context token sentinels emitted by the TypeScript SDK and interpolated at runtime by `pp-engine`.
pub mod context_tokens {
    pub const FILE_PATH: &str = "${{pp:file_path}}";
    pub const LAST_EXEC_OUTPUT: &str = "${{pp:last_exec_output}}";
    pub const COMMAND: &str = "${{pp:command}}";
    pub const TOOL_NAME: &str = "${{pp:tool_name}}";
    pub const AGENT: &str = "${{pp:agent}}";
    pub const CWD: &str = "${{pp:cwd}}";
    pub const SESSION_ID: &str = "${{pp:session_id}}";
    pub const GIT_BRANCH: &str = "${{pp:git_branch}}";
    pub const PROMPT: &str = "${{pp:prompt}}";
}

#[derive(Debug, Error)]
pub enum IrError {
    #[error("unsupported policy IR version {0} (expected {IR_VERSION})")]
    UnsupportedVersion(u32),
    #[error("duplicate rule id `{0}` in phase `{1}`")]
    DuplicateRuleId(String, &'static str),
    #[error("rule id must not be empty")]
    EmptyRuleId,
}

/// Supported coding agents whose hooks prompt-patrol normalizes and routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    Claude,
    Codex,
    Antigravity,
    Opencode,
}

impl AgentKind {
    pub const ALL: [AgentKind; 4] = [
        AgentKind::Claude,
        AgentKind::Codex,
        AgentKind::Antigravity,
        AgentKind::Opencode,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Opencode => "opencode",
        }
    }
}

impl std::fmt::Display for AgentKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for AgentKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Ok(AgentKind::Claude),
            "codex" | "codex-cli" => Ok(AgentKind::Codex),
            "antigravity" | "agy" => Ok(AgentKind::Antigravity),
            "opencode" | "open-code" => Ok(AgentKind::Opencode),
            other => Err(format!(
                "unknown agent `{other}` (expected one of: claude, codex, antigravity, opencode)"
            )),
        }
    }
}

/// Hook lifecycle phase evaluated by prompt-patrol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    SessionStart,
    PreInvocation,
    BeforeTool,
    AfterTool,
    PostInvocation,
    BeforeStop,
}

impl Phase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::SessionStart => "session-start",
            Phase::PreInvocation => "pre-invocation",
            Phase::BeforeTool => "before-tool",
            Phase::AfterTool => "after-tool",
            Phase::PostInvocation => "post-invocation",
            Phase::BeforeStop => "before-stop",
        }
    }
}

impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Phase {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "session-start" | "sessionstart" => Ok(Phase::SessionStart),
            "pre-invocation" | "preinvocation" => Ok(Phase::PreInvocation),
            "before-tool" | "beforetool" => Ok(Phase::BeforeTool),
            "after-tool" | "aftertool" => Ok(Phase::AfterTool),
            "post-invocation" | "postinvocation" => Ok(Phase::PostInvocation),
            "before-stop" | "beforestop" | "stop" => Ok(Phase::BeforeStop),
            other => Err(format!(
                "unknown phase `{other}` (expected: session-start, pre-invocation, before-tool, after-tool, post-invocation, before-stop)"
            )),
        }
    }
}

/// Behavior when rule evaluation encounters an unexpected error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum OnErrorPolicy {
    #[default]
    FailClosed,
    FailOpen,
}

/// Fallback decision when an agent does not support interactive `ask` prompts (e.g. Codex, OpenCode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AskFallback {
    #[default]
    Deny,
    Warn,
    Allow,
}

/// Canonical prompt-patrol Policy IR consumed by the Rust rule engine and authored via TS, Python, TOML, JSON, or YAML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(title = "Prompt Patrol Policy")]
pub struct PolicyIr {
    /// Optional JSON Schema URI for editor validation and autocomplete.
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    /// Policy IR schema version (currently 1).
    #[serde(default = "default_version")]
    pub version: u32,
    /// Error-handling behavior when a rule or predicate fails (`fail-closed` or `fail-open`).
    #[serde(default)]
    pub on_error: OnErrorPolicy,
    /// Retry guard configuration for `BeforeStop` continuation loops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<StopConfig>,
    /// Rules evaluated when an agent session starts.
    #[serde(default, rename = "SessionStart")]
    pub session_start: Vec<RuleIr>,
    /// Rules evaluated before each agent turn / prompt invocation.
    #[serde(default, rename = "PreInvocation")]
    pub pre_invocation: Vec<RuleIr>,
    /// Rules evaluated before a tool call executes.
    #[serde(default, rename = "BeforeTool")]
    pub before_tool: Vec<RuleIr>,
    /// Rules evaluated after a tool call finishes.
    #[serde(default, rename = "AfterTool")]
    pub after_tool: Vec<RuleIr>,
    /// Rules evaluated after an agent turn finishes (Antigravity PostInvocation).
    #[serde(default, rename = "PostInvocation")]
    pub post_invocation: Vec<RuleIr>,
    /// Rules evaluated before the agent stops responding.
    #[serde(default, rename = "BeforeStop")]
    pub before_stop: Vec<RuleIr>,
}

fn default_version() -> u32 {
    IR_VERSION
}

impl Default for PolicyIr {
    fn default() -> Self {
        Self {
            schema: None,
            version: IR_VERSION,
            on_error: OnErrorPolicy::FailClosed,
            stop: None,
            session_start: Vec::new(),
            pre_invocation: Vec::new(),
            before_tool: Vec::new(),
            after_tool: Vec::new(),
            post_invocation: Vec::new(),
            before_stop: Vec::new(),
        }
    }
}

impl PolicyIr {
    pub fn validate(&self) -> Result<(), IrError> {
        if self.version != IR_VERSION {
            return Err(IrError::UnsupportedVersion(self.version));
        }
        for (phase_name, rules) in [
            ("SessionStart", &self.session_start),
            ("PreInvocation", &self.pre_invocation),
            ("BeforeTool", &self.before_tool),
            ("AfterTool", &self.after_tool),
            ("PostInvocation", &self.post_invocation),
            ("BeforeStop", &self.before_stop),
        ] {
            let mut seen = std::collections::HashSet::new();
            for rule in rules {
                if rule.id.trim().is_empty() {
                    return Err(IrError::EmptyRuleId);
                }
                if !seen.insert(rule.id.as_str()) {
                    return Err(IrError::DuplicateRuleId(rule.id.clone(), phase_name));
                }
            }
        }
        Ok(())
    }

    pub fn rules_for_phase(&self, phase: Phase) -> &[RuleIr] {
        match phase {
            Phase::SessionStart => &self.session_start,
            Phase::PreInvocation => &self.pre_invocation,
            Phase::BeforeTool => &self.before_tool,
            Phase::AfterTool => &self.after_tool,
            Phase::PostInvocation => &self.post_invocation,
            Phase::BeforeStop => &self.before_stop,
        }
    }
}

/// Retry cap configuration for `BeforeStop` stop-gate loops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StopConfig {
    /// Maximum number of consecutive stop blocks allowed before letting the agent stop.
    pub max_retries: u32,
    /// Optional action (such as `notify` or `log`) executed when `maxRetries` is reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_max_retries: Option<ActionIr>,
}

/// A single policy rule binding a criterion predicate to an action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleIr {
    /// Unique identifier for this rule within its phase.
    pub id: String,
    /// Whether this rule is active (defaults to `true`).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Predicate that determines whether this rule matches the current hook event.
    pub criterion: CriterionIr,
    /// Action taken when `criterion` matches.
    pub action: ActionIr,
}

fn default_true() -> bool {
    true
}

/// Matches text against either a regular expression or a literal substring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum TextMatcher {
    Regex {
        pattern: String,
        #[serde(default)]
        flags: String,
    },
    Literal {
        value: String,
    },
}

/// Matches file paths against glob patterns or a regular expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum PathMatcher {
    Globs {
        patterns: Vec<String>,
    },
    Regex {
        pattern: String,
        #[serde(default)]
        flags: String,
    },
}

/// Canonical tool selector, MCP server/tool selector, or agent-specific raw tool name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolRef {
    Shell,
    FileRead,
    FileWrite,
    FileEdit,
    Any,
    Mcp {
        server: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
    },
    Raw {
        name: String,
    },
}

/// Expected exit code for `ifExec` predicates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ExitCodeExpectation {
    Zero,
    NonZero,
    Exact { code: i32 },
}

impl Default for ExitCodeExpectation {
    fn default() -> Self {
        Self::Zero
    }
}

/// Declarative predicate evaluated against a normalized hook event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CriterionIr {
    Always,
    And {
        criteria: Vec<CriterionIr>,
    },
    Or {
        criteria: Vec<CriterionIr>,
    },
    Not {
        criterion: Box<CriterionIr>,
    },
    IfTool {
        tools: Vec<ToolRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<TextMatcher>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<PathMatcher>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<TextMatcher>,
    },
    IfGitBranch {
        matcher: TextMatcher,
    },
    IfGitDiff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files: Option<PathMatcher>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        added_lines: Option<TextMatcher>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        removed_lines: Option<TextMatcher>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        has_changes: Option<bool>,
    },
    IfAgent {
        agents: Vec<AgentKind>,
    },
    IfPrompt {
        matcher: TextMatcher,
    },
    IfInvocation {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        num: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_only: Option<bool>,
    },
    IfExec {
        argv: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
        #[serde(default)]
        expect_exit_code: ExitCodeExpectation,
    },
}

/// Declarative action executed when a rule matches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ActionIr {
    Allow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Deny {
        reason: String,
    },
    Ask {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fallback: Option<AskFallback>,
    },
    Continue {
        reason: String,
    },
    Inject {
        message: String,
    },
    Warn {
        message: String,
    },
    Notify {
        message: String,
    },
    Log {
        path: String,
    },
    ReplaceCommand {
        find: TextMatcher,
        replace: String,
    },
    FindAndReplace {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        find: TextMatcher,
        replace: String,
    },
    Shell {
        argv: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
    Exec {
        argv: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_ms: Option<u64>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_policy_ir() {
        let ir = PolicyIr {
            schema: None,
            version: IR_VERSION,
            on_error: OnErrorPolicy::FailClosed,
            stop: Some(StopConfig {
                max_retries: 2,
                on_max_retries: Some(ActionIr::Notify {
                    message: "stopped".into(),
                }),
            }),
            session_start: vec![RuleIr {
                id: "welcome".into(),
                enabled: true,
                criterion: CriterionIr::Always,
                action: ActionIr::Inject {
                    message: "Follow workspace rules.".into(),
                },
            }],
            pre_invocation: vec![RuleIr {
                id: "first-turn-reminder".into(),
                enabled: true,
                criterion: CriterionIr::IfInvocation {
                    num: None,
                    first_only: Some(true),
                },
                action: ActionIr::Inject {
                    message: "Run tests before finishing.".into(),
                },
            }],
            before_tool: vec![RuleIr {
                id: "no-rm".into(),
                enabled: true,
                criterion: CriterionIr::IfTool {
                    tools: vec![ToolRef::Shell],
                    command: Some(TextMatcher::Regex {
                        pattern: r"\brm\s+-rf\b".into(),
                        flags: "i".into(),
                    }),
                    path: None,
                    content: None,
                },
                action: ActionIr::Deny {
                    reason: "Blocked destructive command.".into(),
                },
            }],
            after_tool: vec![],
            post_invocation: vec![],
            before_stop: vec![],
        };

        let json = serde_json::to_string_pretty(&ir).unwrap();
        let parsed: PolicyIr = serde_json::from_str(&json).unwrap();
        assert_eq!(ir, parsed);
        assert!(parsed.validate().is_ok());
    }

    #[test]
    fn checked_in_schema_is_up_to_date() {
        let Some(workspace_root) = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        // Skip workspace-level schema sync check when compiled from a standalone `.crate` tarball.
        if !workspace_root.join("Cargo.toml").is_file() {
            return;
        }
        let schema_path = workspace_root.join("schemas").join(SCHEMA_FILE_NAME);
        let checked_in = std::fs::read_to_string(&schema_path).unwrap_or_else(|e| {
            panic!(
                "missing checked-in schema at {}: {e}\nRun `cargo run --bin prompt-patrol -- schema --out schemas/{SCHEMA_FILE_NAME}`",
                schema_path.display()
            )
        });
        let generated = policy_ir_schema_json();
        assert_eq!(
            checked_in, generated,
            "schemas/{SCHEMA_FILE_NAME} is out of date with pp-ir! Regenerate with:\n  cargo run --bin prompt-patrol -- schema --out schemas/{SCHEMA_FILE_NAME}"
        );
    }

    #[test]
    fn schema_validates_valid_policy_and_rejects_unknown_fields() {
        let schema_val: serde_json::Value = serde_json::from_str(&policy_ir_schema_json()).unwrap();
        let validator = jsonschema::validator_for(&schema_val).expect("valid JSON Schema");

        let valid = serde_json::json!({
            "$schema": "./policy.ir.schema.json",
            "version": 1,
            "onError": "fail-closed",
            "BeforeTool": [
                {
                    "id": "block-rm",
                    "criterion": {
                        "type": "ifTool",
                        "tools": [{ "kind": "shell" }],
                        "command": { "kind": "regex", "pattern": "\\brm\\s+-rf\\b", "flags": "i" }
                    },
                    "action": {
                        "type": "deny",
                        "reason": "Blocked."
                    }
                }
            ]
        });
        assert!(
            validator.is_valid(&valid),
            "expected valid policy to pass schema validation"
        );
        let parsed: PolicyIr = serde_json::from_value(valid).unwrap();
        assert!(parsed.validate().is_ok());

        // Typo in top-level phase key (`beforeTool` instead of `BeforeTool`)
        let invalid_typo = serde_json::json!({
            "version": 1,
            "beforeTool": []
        });
        assert!(!validator.is_valid(&invalid_typo));
        assert!(serde_json::from_value::<PolicyIr>(invalid_typo).is_err());

        // Unknown field inside criterion
        let invalid_nested = serde_json::json!({
            "version": 1,
            "BeforeTool": [
                {
                    "id": "bad",
                    "criterion": {
                        "type": "ifTool",
                        "tools": [{ "kind": "shell" }],
                        "unknownField": true
                    },
                    "action": { "type": "deny", "reason": "nope" }
                }
            ]
        });
        assert!(!validator.is_valid(&invalid_nested));
        assert!(serde_json::from_value::<PolicyIr>(invalid_nested).is_err());
    }
}
