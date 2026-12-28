use crate::{AdapterError, adapter};
use pp_ir::AgentKind;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub agent: AgentKind,
    pub path: PathBuf,
    pub action: String,
}

pub(crate) const HOOK_MARKER: &str = "prompt-patrol";

const PHASE_FLAGS: &[&str] = &[
    "--session-start",
    "--pre-invocation",
    "--before-tool",
    "--after-tool",
    "--post-invocation",
    "--before-stop",
];

const CLAUDE_CODEX_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
];

pub fn target_path(agent: AgentKind, workspace_root: &Path) -> PathBuf {
    adapter(agent).target_path(workspace_root)
}

pub fn install_agent(
    agent: AgentKind,
    workspace_root: &Path,
    bin_cmd: &str,
) -> Result<InstallReport, AdapterError> {
    adapter(agent).install(workspace_root, bin_cmd)
}

pub fn uninstall_agent(
    agent: AgentKind,
    workspace_root: &Path,
) -> Result<InstallReport, AdapterError> {
    adapter(agent).uninstall(workspace_root)
}

pub fn is_installed(agent: AgentKind, workspace_root: &Path) -> bool {
    adapter(agent).is_installed(workspace_root)
}

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<(), AdapterError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

pub(crate) fn read_json_or_empty(path: &Path) -> Result<Value, AdapterError> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(path)?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    Ok(serde_json::from_str(&text)?)
}

pub(crate) fn write_json_pretty(path: &Path, val: &Value) -> Result<(), AdapterError> {
    let serialized = serde_json::to_string_pretty(val)?;
    fs::write(path, format!("{serialized}\n"))?;
    Ok(())
}

fn is_pp_hook_group(entry: &Value) -> bool {
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .map(|hooks| {
            hooks.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .map(|c| PHASE_FLAGS.iter().any(|flag| c.contains(flag)))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

/// Shared installer for Claude Code (`.claude/settings.json`) and Codex (`.codex/hooks.json`),
/// which both use the `hooks.<EventName>[{ matcher?, hooks: [{ type, command }] }]` schema.
pub(crate) fn install_claude_codex_hooks(
    path: &Path,
    agent: AgentKind,
    bin_cmd: &str,
    tool_matcher: &str,
) -> Result<InstallReport, AdapterError> {
    ensure_parent_dir(path)?;

    let mut root = read_json_or_empty(path)?;
    if !root.is_object() {
        root = json!({});
    }
    let hooks_obj = root
        .as_object_mut()
        .unwrap()
        .entry("hooks")
        .or_insert_with(|| json!({}));
    if !hooks_obj.is_object() {
        *hooks_obj = json!({});
    }

    let agent_flag = agent.as_str();
    let specs = [
        ("SessionStart", "--session-start", false),
        ("UserPromptSubmit", "--pre-invocation", false),
        ("PreToolUse", "--before-tool", true),
        ("PostToolUse", "--after-tool", true),
        ("Stop", "--before-stop", false),
    ];

    for (event_name, phase_flag, has_matcher) in specs {
        let entry = if has_matcher {
            json!({
                "matcher": tool_matcher,
                "hooks": [
                    {
                        "type": "command",
                        "command": format!("{bin_cmd} --agent {agent_flag} {phase_flag}"),
                    }
                ]
            })
        } else {
            json!({
                "hooks": [
                    {
                        "type": "command",
                        "command": format!("{bin_cmd} --agent {agent_flag} {phase_flag}"),
                    }
                ]
            })
        };

        let arr = hooks_obj
            .as_object_mut()
            .unwrap()
            .entry(event_name)
            .or_insert_with(|| json!([]));
        if !arr.is_array() {
            *arr = json!([]);
        }
        let list = arr.as_array_mut().unwrap();
        list.retain(|existing| !is_pp_hook_group(existing));
        list.push(entry);
    }

    write_json_pretty(path, &root)?;

    Ok(InstallReport {
        agent,
        path: path.to_path_buf(),
        action: "installed".into(),
    })
}

pub(crate) fn uninstall_claude_codex_hooks(
    path: &Path,
    agent: AgentKind,
) -> Result<InstallReport, AdapterError> {
    if !path.exists() {
        return Ok(InstallReport {
            agent,
            path: path.to_path_buf(),
            action: "not-present".into(),
        });
    }

    let mut root = read_json_or_empty(path)?;
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for event in CLAUDE_CODEX_EVENTS {
            if let Some(arr) = hooks.get_mut(*event).and_then(Value::as_array_mut) {
                arr.retain(|entry| !is_pp_hook_group(entry));
            }
        }
    }
    write_json_pretty(path, &root)?;

    Ok(InstallReport {
        agent,
        path: path.to_path_buf(),
        action: "uninstalled".into(),
    })
}

pub(crate) fn is_claude_codex_installed(path: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("hooks").cloned())
        .map(|hooks| {
            CLAUDE_CODEX_EVENTS.iter().any(|ev| {
                hooks
                    .get(*ev)
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().any(is_pp_hook_group))
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}
