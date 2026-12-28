pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod install;
pub mod opencode;

pub use install::InstallReport;

use pp_engine::event::{CanonicalTool, HookEvent};
use pp_engine::{EngineDecision, EvalOutcome};
use pp_ir::{AgentKind, OnErrorPolicy, Phase};
use serde_json::Value;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("failed to parse hook stdin JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// Static capability flags describing what an agent's native hook protocol supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterCapabilities {
    /// Whether the agent natively supports interactive `Ask` prompts in `BeforeTool`.
    pub native_ask: bool,
    /// Whether the agent natively supports a `PostInvocation` lifecycle hook.
    pub native_post_invocation: bool,
}

/// Unified contract for every coding agent supported by prompt-patrol.
///
/// Each agent adapter is a zero-sized unit struct implementing `AgentAdapter`,
/// dispatched through [`adapter`] as `&'static dyn AgentAdapter`.
pub trait AgentAdapter: Send + Sync {
    /// Canonical agent identifier.
    fn kind(&self) -> AgentKind;

    /// Native protocol capabilities for diagnostics and fallback behavior.
    fn capabilities(&self) -> AdapterCapabilities;

    /// Parse raw JSON stdin payload from the agent into a canonical [`HookEvent`].
    fn parse(&self, phase: Phase, raw: &Value, fallback_cwd: PathBuf) -> HookEvent;

    /// Format an [`EvalOutcome`] into the agent's native JSON hook response.
    fn format(&self, phase: Phase, event: &HookEvent, outcome: &EvalOutcome) -> Value;

    /// Workspace-relative target path where this agent's root hooks/plugin live.
    fn target_path(&self, workspace_root: &Path) -> PathBuf;

    /// Idempotently install workspace root hooks for this agent.
    fn install(&self, workspace_root: &Path, bin_cmd: &str) -> Result<InstallReport, AdapterError>;

    /// Remove prompt-patrol hooks for this agent while preserving unrelated user config.
    fn uninstall(&self, workspace_root: &Path) -> Result<InstallReport, AdapterError>;

    /// Return whether prompt-patrol hooks are currently installed for this agent in `workspace_root`.
    fn is_installed(&self, workspace_root: &Path) -> bool;
}

/// Resolve the static [`AgentAdapter`] implementation for a given [`AgentKind`].
pub fn adapter(agent: AgentKind) -> &'static dyn AgentAdapter {
    match agent {
        AgentKind::Claude => &claude::ClaudeAdapter,
        AgentKind::Codex => &codex::CodexAdapter,
        AgentKind::Antigravity => &antigravity::AntigravityAdapter,
        AgentKind::Opencode => &opencode::OpencodeAdapter,
    }
}

/// Return all registered agent adapters in canonical [`AgentKind::ALL`] order.
pub fn all_adapters() -> impl Iterator<Item = &'static dyn AgentAdapter> {
    AgentKind::ALL.into_iter().map(adapter)
}

pub fn parse_event(
    agent: AgentKind,
    phase: Phase,
    stdin: &str,
    fallback_cwd: PathBuf,
) -> Result<HookEvent, AdapterError> {
    let raw: Value = if stdin.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_json::from_str(stdin)?
    };

    Ok(adapter(agent).parse(phase, &raw, fallback_cwd))
}

pub fn format_response(
    agent: AgentKind,
    phase: Phase,
    event: &HookEvent,
    outcome: &EvalOutcome,
) -> Value {
    adapter(agent).format(phase, event, outcome)
}

pub fn format_error_response(
    agent: AgentKind,
    phase: Phase,
    on_error: OnErrorPolicy,
    err_msg: &str,
) -> Value {
    let decision = match on_error {
        OnErrorPolicy::FailClosed => match phase {
            Phase::BeforeTool | Phase::PreInvocation => EngineDecision::Deny {
                reason: format!("prompt-patrol error (fail-closed): {err_msg}"),
            },
            Phase::BeforeStop => EngineDecision::Continue {
                reason: format!("prompt-patrol error (fail-closed): {err_msg}"),
            },
            Phase::AfterTool | Phase::SessionStart | Phase::PostInvocation => {
                EngineDecision::Allow { reason: None }
            }
        },
        OnErrorPolicy::FailOpen => EngineDecision::Allow { reason: None },
    };

    let dummy_event = HookEvent {
        agent,
        phase,
        session_id: String::new(),
        cwd: PathBuf::new(),
        tool: None,
        raw_tool_name: None,
        command: None,
        paths: vec![],
        content: None,
        tool_output: None,
        prompt: None,
        invocation_num: None,
        raw_args: Value::Object(Default::default()),
        stop_continuation_active: false,
    };

    let outcome = EvalOutcome {
        decision,
        updated_command: None,
        injections: vec![],
        warnings: if on_error == OnErrorPolicy::FailOpen {
            vec![format!("prompt-patrol error (fail-open): {err_msg}")]
        } else {
            vec![]
        },
        notifications: vec![],
        matched_rules: vec![],
        trace: vec![],
    };

    adapter(agent).format(phase, &dummy_event, &outcome)
}

pub(crate) fn parse_mcp_tool(name: &str) -> Option<CanonicalTool> {
    // Claude / Codex / OpenCode / Antigravity MCP naming patterns:
    //   mcp__<server>__<tool>
    if let Some(rest) = name.strip_prefix("mcp__") {
        let mut parts = rest.splitn(2, "__");
        let server = parts.next()?.to_string();
        let tool = parts.next().unwrap_or("*").to_string();
        return Some(CanonicalTool::Mcp { server, tool });
    }
    None
}

pub(crate) fn extract_string_field<'a>(obj: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for k in keys {
        if let Some(s) = obj.get(*k).and_then(Value::as_str)
            && !s.is_empty()
        {
            return Some(s);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_adapters_roundtrip_install_and_wire_dispatch_via_dyn() {
        let ws = tempfile::tempdir().unwrap();

        for a in all_adapters() {
            assert!(!a.is_installed(ws.path()));

            let report = a.install(ws.path(), "prompt-patrol").unwrap();
            assert_eq!(report.agent, a.kind());
            assert_eq!(report.action, "installed");
            assert_eq!(report.path, a.target_path(ws.path()));
            assert!(a.is_installed(ws.path()));

            // Installing twice stays idempotent
            a.install(ws.path(), "prompt-patrol").unwrap();
            assert!(a.is_installed(ws.path()));

            // Polymorphic parse + format works for every adapter
            let event = a.parse(
                Phase::BeforeTool,
                &serde_json::json!({}),
                ws.path().to_path_buf(),
            );
            assert_eq!(event.agent, a.kind());
            let outcome = EvalOutcome {
                decision: EngineDecision::Deny {
                    reason: "blocked".into(),
                },
                updated_command: None,
                injections: vec![],
                warnings: vec![],
                notifications: vec![],
                matched_rules: vec![],
                trace: vec![],
            };
            let resp = a.format(Phase::BeforeTool, &event, &outcome);
            assert!(resp.is_object());

            let removed = a.uninstall(ws.path()).unwrap();
            assert_eq!(removed.action, "uninstalled");
            assert!(!a.is_installed(ws.path()));
        }
    }
}
