use crate::install::{InstallReport, ensure_parent_dir};
use crate::{
    AdapterCapabilities, AdapterError, AgentAdapter, extract_string_field, parse_mcp_tool,
};
use pp_engine::event::{CanonicalTool, HookEvent};
use pp_engine::{EngineDecision, EvalOutcome};
use pp_ir::{AgentKind, AskFallback, Phase};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// Hook protocol and workspace plugin installer adapter for OpenCode.
pub struct OpencodeAdapter;

fn classify_tool(name: &str) -> CanonicalTool {
    if let Some(mcp) = parse_mcp_tool(name) {
        return mcp;
    }
    match name {
        "bash" | "shell" => CanonicalTool::Shell,
        "read" | "read_file" => CanonicalTool::FileRead,
        "write" | "write_file" => CanonicalTool::FileWrite,
        "edit" | "patch" | "multiedit" => CanonicalTool::FileEdit,
        other => CanonicalTool::Other {
            name: other.to_string(),
        },
    }
}

impl AgentAdapter for OpencodeAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Opencode
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            native_ask: false,
            native_post_invocation: false,
        }
    }

    fn parse(&self, phase: Phase, raw: &Value, fallback_cwd: PathBuf) -> HookEvent {
        let session_id = extract_string_field(raw, &["sessionId", "sessionID", "session_id"])
            .unwrap_or_default()
            .to_string();
        let cwd = extract_string_field(raw, &["cwd", "directory"])
            .map(PathBuf::from)
            .unwrap_or(fallback_cwd);

        let raw_tool_name = extract_string_field(raw, &["tool", "toolName"]).map(str::to_string);
        let tool = raw_tool_name.as_deref().map(classify_tool);
        let args = raw.get("args").cloned().unwrap_or_else(|| json!({}));

        let command = extract_string_field(&args, &["command", "cmd"]).map(str::to_string);
        let mut paths = Vec::new();
        if let Some(p) = extract_string_field(&args, &["filePath", "file_path", "path"]) {
            paths.push(p.to_string());
        }
        let content = extract_string_field(&args, &["content", "newString", "new_string"])
            .map(str::to_string);
        let tool_output = raw
            .get("output")
            .and_then(Value::as_str)
            .map(str::to_string);
        let prompt =
            extract_string_field(raw, &["prompt", "text", "lastUserInput"]).map(str::to_string);
        let invocation_num = raw
            .get("invocationNum")
            .and_then(Value::as_u64)
            .map(|n| n as u32);

        HookEvent {
            agent: AgentKind::Opencode,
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
            stop_continuation_active: false,
        }
    }

    fn format(&self, phase: Phase, event: &HookEvent, outcome: &EvalOutcome) -> Value {
        match phase {
            Phase::SessionStart => {
                let mut inject = outcome.injections.clone();
                inject.extend(outcome.warnings.clone());
                json!({ "inject": inject })
            }
            Phase::PreInvocation => match &outcome.decision {
                EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => json!({
                    "decision": "deny",
                    "reason": reason,
                }),
                _ => {
                    let mut inject = outcome.injections.clone();
                    inject.extend(outcome.warnings.clone());
                    json!({
                        "decision": "allow",
                        "inject": inject,
                    })
                }
            },
            Phase::PostInvocation => {
                let mut inject = outcome.injections.clone();
                inject.extend(outcome.warnings.clone());
                match &outcome.decision {
                    EngineDecision::Continue { reason } => json!({
                        "decision": "continue",
                        "reason": reason,
                        "inject": inject,
                    }),
                    EngineDecision::Deny { reason } => json!({
                        "decision": "deny",
                        "reason": reason,
                        "inject": inject,
                    }),
                    _ => json!({
                        "decision": "allow",
                        "inject": inject,
                    }),
                }
            }
            Phase::BeforeTool => match &outcome.decision {
                EngineDecision::Deny { reason } | EngineDecision::Continue { reason } => json!({
                    "decision": "deny",
                    "reason": reason,
                }),
                EngineDecision::Ask { reason, fallback } => match fallback {
                    AskFallback::Deny => json!({
                        "decision": "deny",
                        "reason": format!("[ask -> deny on opencode] {reason}"),
                    }),
                    AskFallback::Warn | AskFallback::Allow => json!({
                        "decision": "allow",
                        "warning": format!("[ask -> allow on opencode] {reason}"),
                    }),
                },
                EngineDecision::Allow { reason } => {
                    let mut resp = json!({ "decision": "allow" });
                    if let Some(r) = reason {
                        resp["reason"] = Value::String(r.clone());
                    }
                    if let Some(ref new_cmd) = outcome.updated_command {
                        let mut updated = event.raw_args.clone();
                        if let Some(obj) = updated.as_object_mut() {
                            obj.insert("command".into(), Value::String(new_cmd.clone()));
                        } else {
                            updated = json!({ "command": new_cmd });
                        }
                        resp["updatedArgs"] = updated;
                    }
                    resp
                }
            },
            Phase::AfterTool => json!({
                "warnings": outcome.warnings,
            }),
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
        workspace_root
            .join(".opencode")
            .join("plugins")
            .join("prompt-patrol.ts")
    }

    fn install(&self, workspace_root: &Path, bin_cmd: &str) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        ensure_parent_dir(&path)?;

        let plugin_src = format!(
            r#"// Auto-generated by prompt-patrol. Safe to regenerate with `prompt-patrol install`.
// Supports both OpenCode v2 (`setup(ctx)`) and OpenCode v1 (`server` factory).
import {{ spawnSync }} from "node:child_process";

const BIN = {bin_json};

function runPromptPatrol(phaseFlag: string, payload: unknown): Record<string, any> {{
  const res = spawnSync(BIN, ["--agent", "opencode", phaseFlag], {{
    input: JSON.stringify(payload),
    encoding: "utf8",
  }});
  if (res.error) {{
    if (phaseFlag === "--before-tool" || phaseFlag === "--pre-invocation") {{
      return {{
        decision: "deny",
        reason: `prompt-patrol binary failed to execute (fail-closed): ${{res.error.message}}`,
      }};
    }}
    return {{}};
  }}
  const stdout = (res.stdout || "").trim();
  if (!stdout) {{
    return {{}};
  }}
  try {{
    return JSON.parse(stdout);
  }} catch {{
    if (phaseFlag === "--before-tool" || phaseFlag === "--pre-invocation") {{
      return {{
        decision: "deny",
        reason: "prompt-patrol returned invalid JSON (fail-closed).",
      }};
    }}
    return {{}};
  }}
}}

// OpenCode v2 native plugin setup (`ctx.tool.hook`, `ctx.session.hook`, `ctx.event.subscribe`)
async function setupOpenCode2(ctx: any) {{
  const disposers: Array<() => void | Promise<void>> = [];
  const cwd = ctx?.location?.directory ?? process.cwd();

  if (typeof ctx?.tool?.hook === "function") {{
    const beforeReg = await ctx.tool.hook("execute.before", async (ev: any) => {{
      const args = ev?.input ?? {{}};
      const result = runPromptPatrol("--before-tool", {{
        sessionId: ev?.sessionID ?? "",
        cwd,
        tool: ev?.tool ?? "",
        args,
      }});
      if (result.updatedArgs && typeof result.updatedArgs === "object" && ev?.input) {{
        Object.assign(ev.input, result.updatedArgs);
      }}
      if (result.decision === "deny") {{
        throw new Error(result.reason || "Blocked by prompt-patrol policy.");
      }}
    }});
    if (beforeReg?.dispose) disposers.push(() => beforeReg.dispose());

    const afterReg = await ctx.tool.hook("execute.after", async (ev: any) => {{
      const rawOutput =
        typeof ev?.result?.output?.output === "string"
          ? ev.result.output.output
          : typeof ev?.result?.output === "string"
            ? ev.result.output
            : "";
      const result = runPromptPatrol("--after-tool", {{
        sessionId: ev?.sessionID ?? "",
        cwd,
        tool: ev?.tool ?? "",
        args: ev?.input ?? {{}},
        output: rawOutput,
      }});
      if (Array.isArray(result.warnings) && result.warnings.length > 0) {{
        const banner = result.warnings.map((w: string) => `[prompt-patrol] ${{w}}`).join("\n");
        if (typeof ev?.result?.output?.output === "string") {{
          ev.result.output.output = `${{ev.result.output.output}}\n${{banner}}`;
        }}
        if (Array.isArray(ev?.result?.content)) {{
          ev.result.content.push({{ type: "text", text: banner }});
        }}
      }}
    }});
    if (afterReg?.dispose) disposers.push(() => afterReg.dispose());
  }}

  if (typeof ctx?.session?.hook === "function") {{
    const promptReg = await ctx.session.hook("prompt", async (ev: any) => {{
      const promptText = typeof ev?.prompt?.text === "string" ? ev.prompt.text : "";
      const result = runPromptPatrol("--pre-invocation", {{
        sessionId: ev?.sessionID ?? "",
        cwd,
        prompt: promptText,
        invocationNum: 0,
      }});
      if (result.decision === "deny") {{
        throw new Error(result.reason || "Prompt blocked by prompt-patrol policy.");
      }}
      if (Array.isArray(result.inject) && result.inject.length > 0 && ev?.prompt) {{
        const banner = result.inject.map((m: string) => `[prompt-patrol] ${{m}}`).join("\n");
        ev.prompt.text = `${{promptText}}\n\n${{banner}}`;
      }}
    }});
    if (promptReg?.dispose) disposers.push(() => promptReg.dispose());
  }}

  if (typeof ctx?.event?.subscribe === "function") {{
    const controller = new AbortController();
    disposers.push(() => controller.abort());
    void (async () => {{
      try {{
        for await (const ev of ctx.event.subscribe({{ signal: controller.signal }})) {{
          if (controller.signal.aborted) break;
          const sessionId = ev?.data?.sessionID ?? ev?.data?.id ?? "";
          if (ev?.type === "session.created") {{
            const result = runPromptPatrol("--session-start", {{ sessionId, cwd }});
            if (Array.isArray(result.inject) && result.inject.length > 0 && sessionId && typeof ctx?.session?.synthetic === "function") {{
              try {{
                await ctx.session.synthetic({{ sessionID: sessionId, text: result.inject.join("\n") }});
              }} catch {{}}
            }}
          }} else if (ev?.type === "session.execution.succeeded") {{
            const result = runPromptPatrol("--before-stop", {{ sessionId, cwd }});
            if (result.decision === "continue" && sessionId && typeof ctx?.session?.prompt === "function") {{
              try {{
                await ctx.session.prompt({{
                  sessionID: sessionId,
                  prompt: {{ text: result.reason || "Continue: stop checks did not pass." }},
                }});
              }} catch {{}}
            }}
          }}
        }}
      }} catch {{}}
    }})();
  }}

  return async () => {{
    for (const dispose of disposers) {{
      try {{
        await dispose();
      }} catch {{}}
    }}
  }};
}}

// OpenCode v1 legacy plugin factory
export const PromptPatrolPlugin = async ({{ client, directory }}: any) => {{
  return {{
    "chat.message": async (input: any, output: any) => {{
      const textParts = Array.isArray(output?.parts)
        ? output.parts.filter((p: any) => p?.type === "text").map((p: any) => p.text).join("\n")
        : "";
      const result = runPromptPatrol("--pre-invocation", {{
        sessionId: input?.sessionID ?? input?.sessionId ?? "",
        cwd: directory ?? process.cwd(),
        prompt: textParts,
        invocationNum: 0,
      }});
      if (result.decision === "deny") {{
        throw new Error(result.reason || "Prompt blocked by prompt-patrol policy.");
      }}
      if (Array.isArray(result.inject) && result.inject.length > 0 && Array.isArray(output?.parts)) {{
        output.parts.push({{
          type: "text",
          text: result.inject.map((m: string) => `[prompt-patrol] ${{m}}`).join("\n"),
        }});
      }}
    }},

    "tool.execute.before": async (input: any, output: any) => {{
      const result = runPromptPatrol("--before-tool", {{
        sessionId: input?.sessionID ?? input?.sessionId ?? "",
        cwd: directory ?? process.cwd(),
        tool: input?.tool ?? "",
        args: output?.args ?? {{}},
      }});
      if (result.updatedArgs && typeof result.updatedArgs === "object") {{
        Object.assign(output.args, result.updatedArgs);
      }}
      if (result.decision === "deny") {{
        throw new Error(result.reason || "Blocked by prompt-patrol policy.");
      }}
    }},

    "tool.execute.after": async (input: any, output: any) => {{
      const result = runPromptPatrol("--after-tool", {{
        sessionId: input?.sessionID ?? input?.sessionId ?? "",
        cwd: directory ?? process.cwd(),
        tool: input?.tool ?? "",
        args: output?.args ?? input?.args ?? {{}},
        output: output?.output ?? "",
      }});
      if (Array.isArray(result.warnings) && result.warnings.length > 0) {{
        const banner = result.warnings.map((w: string) => `[prompt-patrol] ${{w}}`).join("\n");
        if (typeof output?.output === "string") {{
          output.output = `${{output.output}}\n${{banner}}`;
        }}
      }}
    }},

    event: async ({{ event }}: any) => {{
      if (event?.type === "session.created") {{
        const sessionId = event?.properties?.info?.id ?? event?.properties?.sessionID ?? "";
        const result = runPromptPatrol("--session-start", {{
          sessionId,
          cwd: directory ?? process.cwd(),
        }});
        if (Array.isArray(result.inject) && result.inject.length > 0 && sessionId && client?.session?.prompt) {{
          await client.session.prompt({{
            path: {{ id: sessionId }},
            body: {{
              noReply: true,
              parts: [
                {{
                  type: "text",
                  text: result.inject.join("\n"),
                }},
              ],
            }},
          }});
        }}
      }}

      if (event?.type === "session.idle") {{
        const sessionId = event?.properties?.sessionID ?? event?.sessionID ?? "";
        const result = runPromptPatrol("--before-stop", {{
          sessionId,
          cwd: directory ?? process.cwd(),
        }});
        if (result.decision === "continue" && sessionId && client?.session?.prompt) {{
          await client.session.prompt({{
            path: {{ id: sessionId }},
            body: {{
              parts: [
                {{
                  type: "text",
                  text: result.reason || "Continue: stop checks did not pass.",
                }},
              ],
            }},
          }});
        }}
      }}
    }},
  }};
}};

export default {{
  id: "prompt-patrol",
  server: PromptPatrolPlugin,
  setup: setupOpenCode2,
}};
"#,
            bin_json = serde_json::to_string(bin_cmd)?
        );

        fs::write(&path, plugin_src)?;

        Ok(InstallReport {
            agent: AgentKind::Opencode,
            path,
            action: "installed".into(),
        })
    }

    fn uninstall(&self, workspace_root: &Path) -> Result<InstallReport, AdapterError> {
        let path = self.target_path(workspace_root);
        if !path.exists() {
            return Ok(InstallReport {
                agent: AgentKind::Opencode,
                path,
                action: "not-present".into(),
            });
        }

        fs::remove_file(&path)?;

        Ok(InstallReport {
            agent: AgentKind::Opencode,
            path,
            action: "uninstalled".into(),
        })
    }

    fn is_installed(&self, workspace_root: &Path) -> bool {
        self.target_path(workspace_root).exists()
    }
}
