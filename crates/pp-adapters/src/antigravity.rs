use crate::install::{
    HOOK_MARKER, InstallReport, ensure_parent_dir, read_json_or_empty, write_json_pretty,
};
use crate::{
    AdapterCapabilities, AdapterError, AgentAdapter, extract_string_field, parse_mcp_tool,
};
use pp_engine::event::{CanonicalTool, HookEvent};
use pp_engine::{EngineDecision, EvalOutcome};
use pp_ir::{AgentKind, Phase};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Hook protocol and workspace installer adapter for Google Antigravity.
pub struct AntigravityAdapter;

fn classify_tool(name: &str) -> CanonicalTool {
    if let Some(mcp) = parse_mcp_tool(name) {
        return mcp;
    }
    match name {
        "run_command" => CanonicalTool::Shell,
        "read_file" | "view_file" | "view_file_outline" | "view_code_item" => {
            CanonicalTool::FileRead
        }
        "write_file" | "write_to_file" => CanonicalTool::FileWrite,
        "edit_file" | "replace_file_content" | "multi_replace_file_content" => {
            CanonicalTool::FileEdit
        }
        other => CanonicalTool::Other {
            name: other.to_string(),
        },
    }
}

impl AgentAdapter for AntigravityAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Antigravity
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            native_ask: true,
            native_post_invocation: true,
        }
    }

    fn parse(&self, phase: Phase, raw: &Value, fallback_cwd: PathBuf) -> HookEvent {
        let session_id = extract_string_field(raw, &["conversationId", "sessionId"])
            .unwrap_or_default()
            .to_string();
        let cwd = extract_string_field(raw, &["cwd"])
            .map(PathBuf::from)
            .unwrap_or(fallback_cwd);

        let tool_call = raw.get("toolCall").cloned().unwrap_or_else(|| json!({}));
        let raw_tool_name = extract_string_field(&tool_call, &["name"]).map(str::to_string);
        let tool = raw_tool_name.as_deref().map(classify_tool);
        let args = tool_call
            .get("args")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let command =
            extract_string_field(&args, &["CommandLine", "command", "cmd"]).map(str::to_string);

        let mut paths = Vec::new();
        if let Some(p) = extract_string_field(
            &args,
            &["Path", "TargetFile", "AbsolutePath", "file_path", "path"],
        ) {
            paths.push(p.to_string());
        }

        let content = extract_string_field(
            &args,
            &[
                "Content",
                "CodeContent",
                "Replacement",
                "ReplacementContent",
            ],
        )
        .map(str::to_string)
        .or_else(|| {
            // Multi-edit payloads: `Edits[].Replacement` (edit_file) or `ReplacementChunks[].ReplacementContent`
            for (arr_key, item_key) in [
                ("Edits", "Replacement"),
                ("ReplacementChunks", "ReplacementContent"),
            ] {
                if let Some(items) = args.get(arr_key).and_then(Value::as_array) {
                    let joined = items
                        .iter()
                        .filter_map(|e| e.get(item_key).and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !joined.is_empty() {
                        return Some(joined);
                    }
                }
            }
            None
        });

        let tool_output = raw
            .get("result")
            .and_then(Value::as_str)
            .map(str::to_string);

        let prompt = extract_string_field(raw, &["lastUserInput", "prompt"]).map(str::to_string);
        let invocation_num = raw
            .get("invocationNum")
            .and_then(Value::as_u64)
            .map(|n| n as u32);

        let stop_continuation_active = raw
            .get("continuationActive")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        HookEvent {
            agent: AgentKind::Antigravity,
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
            raw_args: args,
            stop_continuation_active,
        }
    }

    /// Emit strict camelCase protojson matching Antigravity's hooks.json contract.
    fn format(&self, phase: Phase, event: &HookEvent, outcome: &EvalOutcome) -> Value {
        match phase {
            Phase::SessionStart => {
                let mut steps = Vec::new();
                for msg in outcome.injections.iter().chain(outcome.warnings.iter()) {
                    steps.push(json!({
                        "systemMessage": { "systemMessage": msg }
                    }));
                }
                if steps.is_empty() {
                    json!({})
                } else {
                    json!({ "injectSteps": steps })
                }
            }
            Phase::PreInvocation => {
                let mut steps = Vec::new();
                for msg in outcome.injections.iter().chain(outcome.warnings.iter()) {
                    steps.push(json!({
                        "systemMessage": { "systemMessage": msg }
                    }));
                }
                let termination = match &outcome.decision {
                    EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => {
                        steps.push(json!({
                            "errorMessage": { "userMessage": reason }
                        }));
                        "terminate"
                    }
                    _ => "",
                };
                json!({
                    "injectSteps": steps,
                    "terminationBehavior": termination,
                })
            }
            Phase::PostInvocation => {
                let mut steps = Vec::new();
                for msg in outcome.injections.iter().chain(outcome.warnings.iter()) {
                    steps.push(json!({
                        "systemMessage": { "systemMessage": msg }
                    }));
                }
                let termination = match &outcome.decision {
                    EngineDecision::Continue { reason } => {
                        if !reason.is_empty() {
                            steps.push(json!({
                                "systemMessage": { "systemMessage": reason }
                            }));
                        }
                        "force_continue"
                    }
                    EngineDecision::Deny { reason } => {
                        steps.push(json!({
                            "errorMessage": { "userMessage": reason }
                        }));
                        "terminate"
                    }
                    _ => "",
                };
                json!({
                    "injectSteps": steps,
                    "terminationBehavior": termination,
                })
            }
            Phase::BeforeTool => match &outcome.decision {
                EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => json!({
                    "decision": "deny",
                    "reason": reason,
                }),
                EngineDecision::Ask { reason, .. } => json!({
                    "decision": "ask",
                    "reason": reason,
                }),
                EngineDecision::Allow { reason } => {
                    let mut resp = json!({ "decision": "allow" });
                    if let Some(r) = reason {
                        resp["reason"] = Value::String(r.clone());
                    }
                    if let Some(ref new_cmd) = outcome.updated_command {
                        let key = if event.raw_args.get("CommandLine").is_some() {
                            "CommandLine"
                        } else if event.raw_args.get("command").is_some() {
                            "command"
                        } else {
                            "CommandLine"
                        };
                        resp["overwrite"] = json!({ key: new_cmd });
                    }
                    resp
                }
            },
            // PostToolUse in Antigravity receives `result` in stdin and supports `overwriteResult`
            // (strict protojson). Preserve original tool output when appending warnings/injections.
            Phase::AfterTool => {
                let notes: Vec<String> = outcome
                    .warnings
                    .iter()
                    .chain(outcome.injections.iter())
                    .map(|m| format!("[prompt-patrol] {m}"))
                    .collect();
                if notes.is_empty() {
                    json!({})
                } else {
                    let banner = notes.join("\n");
                    let combined = match event.tool_output.as_deref() {
                        Some(orig) if !orig.is_empty() => format!("{orig}\n\n{banner}"),
                        _ => banner,
                    };
                    json!({ "overwriteResult": combined })
                }
            }
            Phase::BeforeStop => match &outcome.decision {
                EngineDecision::Continue { reason } | EngineDecision::Deny { reason } => json!({
                    "decision": "continue",
                    "reason": reason,
                }),
                _ => json!({
                    "decision": "stop",
                }),
            },
        }
    }

    fn target_path(&self, workspace_root: &Path) -> PathBuf {
        workspace_root.join(".agents").join("hooks.json")
    }

    fn install(&self, workspace_root: &Path, bin_cmd: &str) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        ensure_parent_dir(&path)?;

        let mut root = read_json_or_empty(&path)?;
        if !root.is_object() {
            root = json!({});
        }

        let entry = json!({
            "enabled": true,
            "SessionStart": [
                {
                    "type": "command",
                    "command": format!("{bin_cmd} --agent antigravity --session-start"),
                    "timeout": 30
                }
            ],
            "PreInvocation": [
                {
                    "type": "command",
                    "command": format!("{bin_cmd} --agent antigravity --pre-invocation"),
                    "timeout": 30
                }
            ],
            "PreToolUse": [
                {
                    "matcher": "*",
                    "hooks": [
                        {
                            "type": "command",
                            "command": format!("{bin_cmd} --agent antigravity --before-tool"),
                            "timeout": 30
                        }
                    ]
                }
            ],
            "PostToolUse": [
                {
                    "matcher": "*",
                    "hooks": [
                        {
                            "type": "command",
                            "command": format!("{bin_cmd} --agent antigravity --after-tool"),
                            "timeout": 30
                        }
                    ]
                }
            ],
            "PostInvocation": [
                {
                    "type": "command",
                    "command": format!("{bin_cmd} --agent antigravity --post-invocation"),
                    "timeout": 30
                }
            ],
            "Stop": [
                {
                    "type": "command",
                    "command": format!("{bin_cmd} --agent antigravity --before-stop"),
                    "timeout": 30
                }
            ]
        });

        root.as_object_mut()
            .unwrap()
            .insert(HOOK_MARKER.to_string(), entry);
        write_json_pretty(&path, &root)?;

        Ok(InstallReport {
            agent: AgentKind::Antigravity,
            path,
            action: "installed".into(),
        })
    }

    fn uninstall(&self, workspace_root: &Path) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        if !path.exists() {
            return Ok(InstallReport {
                agent: AgentKind::Antigravity,
                path,
                action: "not-present".into(),
            });
        }

        let mut root = read_json_or_empty(&path)?;
        if let Some(obj) = root.as_object_mut() {
            obj.remove(HOOK_MARKER);
        }
        write_json_pretty(&path, &root)?;

        Ok(InstallReport {
            agent: AgentKind::Antigravity,
            path,
            action: "uninstalled".into(),
        })
    }

    fn is_installed(&self, workspace_root: &Path) -> bool {
        let path = self.target_path(workspace_root);
        if !path.exists() {
            return false;
        }
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get(HOOK_MARKER).cloned())
            .is_some()
    }
}
