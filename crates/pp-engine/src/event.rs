use pp_ir::{AgentKind, Phase, ToolRef};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CanonicalTool {
    Shell,
    FileRead,
    FileWrite,
    FileEdit,
    Mcp { server: String, tool: String },
    Other { name: String },
}

impl CanonicalTool {
    pub fn matches_ref(&self, tool_ref: &ToolRef, raw_name: &str) -> bool {
        match tool_ref {
            ToolRef::Any => true,
            ToolRef::Shell => matches!(self, CanonicalTool::Shell),
            ToolRef::FileRead => matches!(self, CanonicalTool::FileRead),
            ToolRef::FileWrite => matches!(self, CanonicalTool::FileWrite),
            ToolRef::FileEdit => matches!(self, CanonicalTool::FileEdit),
            ToolRef::Mcp { server, tool } => match self {
                CanonicalTool::Mcp {
                    server: s,
                    tool: t,
                } => {
                    s == server
                        && match tool {
                            None => true,
                            Some(want) if want == "*" => true,
                            Some(want) => t == want,
                        }
                }
                _ => false,
            },
            ToolRef::Raw { name } => raw_name == name,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookEvent {
    pub agent: AgentKind,
    pub phase: Phase,
    pub session_id: String,
    pub cwd: PathBuf,
    pub tool: Option<CanonicalTool>,
    pub raw_tool_name: Option<String>,
    pub command: Option<String>,
    pub paths: Vec<String>,
    pub content: Option<String>,
    pub tool_output: Option<String>,
    pub prompt: Option<String>,
    pub invocation_num: Option<u32>,
    pub raw_args: Value,
    pub stop_continuation_active: bool,
}

impl HookEvent {
    pub fn primary_path(&self) -> Option<&str> {
        self.paths.first().map(String::as_str)
    }
}
