use crate::install::{
    InstallReport, install_claude_codex_hooks, is_claude_codex_installed,
    uninstall_claude_codex_hooks,
};
use crate::{
    AdapterCapabilities, AdapterError, AgentAdapter, extract_string_field, parse_mcp_tool,
};
use pp_engine::event::{CanonicalTool, HookEvent};
use pp_engine::{EngineDecision, EvalOutcome};
use pp_ir::{AgentKind, AskFallback, Phase};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Hook protocol and workspace installer adapter for OpenAI Codex CLI.
pub struct CodexAdapter;

fn classify_tool(name: &str) -> CanonicalTool {
    if let Some(mcp) = parse_mcp_tool(name) {
        return mcp;
    }
    match name {
        "Bash" | "bash" | "shell" | "exec_command" | "local_shell" => CanonicalTool::Shell,
        "Read" | "read_file" | "view_file" => CanonicalTool::FileRead,
        "Write" | "write_file" => CanonicalTool::FileWrite,
        "Edit" | "apply_patch" | "patch" => CanonicalTool::FileEdit,
        other => CanonicalTool::Other {
            name: other.to_string(),
        },
    }
}

/// Extract all touched file paths from Codex's `apply_patch` payload format:
///   *** Update File: path/to/file.ts
///   *** Add File: path/to/new.ts
///   *** Delete File: path/to/old.ts
///   *** Move to: path/to/dest.ts
pub fn extract_apply_patch_paths(patch_text: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in patch_text.lines() {
        let trimmed = line.trim();
        for prefix in [
            "*** Update File:",
            "*** Add File:",
            "*** Delete File:",
            "*** Move to:",
        ] {
            if let Some(rest) = trimmed.strip_prefix(prefix) {
                let p = rest.trim().to_string();
                if !p.is_empty() && !paths.contains(&p) {
                    paths.push(p);
                }
            }
        }
    }
    paths
}

impl AgentAdapter for CodexAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Codex
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            native_ask: false,
            native_post_invocation: false,
        }
    }

    fn parse(&self, phase: Phase, raw: &Value, fallback_cwd: PathBuf) -> HookEvent {
        let session_id = extract_string_field(raw, &["session_id", "sessionId", "thread_id"])
            .unwrap_or_default()
            .to_string();
        let cwd = extract_string_field(raw, &["cwd"])
            .map(PathBuf::from)
            .unwrap_or(fallback_cwd);

        let raw_tool_name =
            extract_string_field(raw, &["tool_name", "toolName"]).map(str::to_string);
        let tool = raw_tool_name.as_deref().map(classify_tool);
        let tool_input = raw
            .get("tool_input")
            .or_else(|| raw.get("toolInput"))
            .cloned()
            .unwrap_or_else(|| json!({}));

        let command = extract_string_field(&tool_input, &["command", "cmd"]).map(str::to_string);

        let mut paths = Vec::new();
        if let Some(p) = extract_string_field(&tool_input, &["file_path", "path"]) {
            paths.push(p.to_string());
        }
        if raw_tool_name.as_deref() == Some("apply_patch") {
            let patch_str = extract_string_field(&tool_input, &["input", "patch", "command"])
                .or_else(|| tool_input.as_str());
            if let Some(patch_text) = patch_str {
                for p in extract_apply_patch_paths(patch_text) {
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            }
        }

        let content =
            extract_string_field(&tool_input, &["content", "input", "patch", "new_string"])
                .map(str::to_string);
        let tool_output = extract_string_field(raw, &["tool_response", "tool_output", "result"])
            .map(str::to_string);
        let prompt = extract_string_field(raw, &["prompt", "user_prompt", "lastUserInput"])
            .map(str::to_string);
        let invocation_num = raw
            .get("invocation_num")
            .or_else(|| raw.get("invocationNum"))
            .and_then(Value::as_u64)
            .map(|n| n as u32);

        let stop_continuation_active = raw
            .get("stop_hook_active")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        HookEvent {
            agent: AgentKind::Codex,
            phase,
            session_id,
            cwd,
            tool,
            raw_tool_name,
            command,
            paths,
            content,
            tool_output,
            prompt,
            invocation_num,
            raw_args: tool_input,
            stop_continuation_active,
        }
    }

    fn format(&self, phase: Phase, event: &HookEvent, outcome: &EvalOutcome) -> Value {
        match phase {
            Phase::SessionStart => {
                let mut ctx_parts = outcome.injections.clone();
                ctx_parts.extend(outcome.warnings.clone());
                if ctx_parts.is_empty() {
                    json!({})
                } else {
                    json!({
                        "hookSpecificOutput": {
                            "hookEventName": "SessionStart",
                            "additionalContext": ctx_parts.join("\n"),
                        }
                    })
                }
            }
            Phase::PreInvocation => match &outcome.decision {
                EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => json!({
                    "decision": "block",
                    "reason": reason,
                }),
                _ => {
                    let mut ctx_parts = outcome.injections.clone();
                    ctx_parts.extend(outcome.warnings.clone());
                    if ctx_parts.is_empty() {
                        json!({})
                    } else {
                        json!({
                            "hookSpecificOutput": {
                                "hookEventName": "UserPromptSubmit",
                                "additionalContext": ctx_parts.join("\n"),
                            }
                        })
                    }
                }
            },
            Phase::PostInvocation => {
                let mut ctx_parts = outcome.injections.clone();
                ctx_parts.extend(outcome.warnings.clone());
                if ctx_parts.is_empty() {
                    json!({})
                } else {
                    json!({
                        "hookSpecificOutput": {
                            "hookEventName": "PostInvocation",
                            "additionalContext": ctx_parts.join("\n"),
                        }
                    })
                }
            }
            Phase::BeforeTool => match &outcome.decision {
                EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => json!({
                    "hookSpecificOutput": {
                        "hookEventName": "PreToolUse",
                        "permissionDecision": "deny",
                        "permissionDecisionReason": reason,
                    }
                }),
                // Codex PreToolUse does not natively support `permissionDecision: "ask"`.
                // Apply configured fallback cleanly so it never accidentally fails open.
                EngineDecision::Ask { reason, fallback } => match fallback {
                    AskFallback::Deny => json!({
                        "hookSpecificOutput": {
                            "hookEventName": "PreToolUse",
                            "permissionDecision": "deny",
                            "permissionDecisionReason": format!("[ask -> deny on codex] {reason}"),
                        }
                    }),
                    AskFallback::Warn | AskFallback::Allow => json!({
                        "hookSpecificOutput": {
                            "hookEventName": "PreToolUse",
                            "permissionDecision": "allow",
                            "permissionDecisionReason": format!("[ask -> allow on codex] {reason}"),
                        }
                    }),
                },
                EngineDecision::Allow { reason } => {
                    if let Some(ref new_cmd) = outcome.updated_command {
                        let mut updated_input = event.raw_args.clone();
                        if let Some(obj) = updated_input.as_object_mut() {
                            obj.insert("command".into(), Value::String(new_cmd.clone()));
                        } else {
                            updated_input = json!({ "command": new_cmd });
                        }
                        let mut hso = json!({
                            "hookEventName": "PreToolUse",
                            "permissionDecision": "allow",
                            "updatedInput": updated_input,
                        });
                        if let Some(r) = reason {
                            hso["permissionDecisionReason"] = Value::String(r.clone());
                        }
                        json!({ "hookSpecificOutput": hso })
                    } else {
                        json!({})
                    }
                }
            },
            Phase::AfterTool => {
                let mut ctx_parts = outcome.injections.clone();
                ctx_parts.extend(outcome.warnings.clone());
                if ctx_parts.is_empty() {
                    json!({})
                } else {
                    json!({
                        "hookSpecificOutput": {
                            "hookEventName": "PostToolUse",
                            "additionalContext": ctx_parts.join("\n"),
                        }
                    })
                }
            }
            Phase::BeforeStop => match &outcome.decision {
                EngineDecision::Continue { reason } | EngineDecision::Deny { reason } => json!({
                    "decision": "block",
                    "reason": reason,
                }),
                _ => json!({}),
            },
        }
    }

    fn target_path(&self, workspace_root: &Path) -> PathBuf {
        workspace_root.join(".codex").join("hooks.json")
    }

    fn install(&self, workspace_root: &Path, bin_cmd: &str) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        install_claude_codex_hooks(&path, AgentKind::Codex, bin_cmd, ".*")
    }

    fn uninstall(&self, workspace_root: &Path) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        uninstall_claude_codex_hooks(&path, AgentKind::Codex)
    }

    fn is_installed(&self, workspace_root: &Path) -> bool {
        is_claude_codex_installed(&self.target_path(workspace_root))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_multi_file_apply_patch_paths() {
        let patch = "*** Begin Patch\n*** Update File: src/generated/api.ts\n@@\n-a\n+b\n*** Add File: .env.local\n+SECRET=1\n*** End Patch";
        let paths = extract_apply_patch_paths(patch);
        assert_eq!(paths, vec!["src/generated/api.ts", ".env.local"]);
    }
}
