use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub agent: Option<String>,
    pub phase: Option<String>,
    pub rule: Option<String>,
    pub tool: Option<String>,
    pub session: Option<String>,
    pub grep: Option<String>,
    pub last: usize,
    pub json: bool,
    pub stats: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub rule_id: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub phase: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub tool: Option<Value>,
    #[serde(default)]
    pub raw_tool_name: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub prompt: Option<String>,
}

impl AuditEntry {
    fn tool_label(&self) -> String {
        if let Some(ref t) = self.tool {
            if let Some(kind) = t.get("kind").and_then(Value::as_str) {
                if kind == "mcp" {
                    let server = t.get("server").and_then(Value::as_str).unwrap_or("?");
                    let tool = t.get("tool").and_then(Value::as_str).unwrap_or("*");
                    return format!("mcp:{server}/{tool}");
                }
                if kind == "other" {
                    if let Some(name) = t.get("name").and_then(Value::as_str) {
                        return name.to_string();
                    }
                }
                return kind.to_string();
            }
        }
        self.raw_tool_name
            .clone()
            .unwrap_or_else(|| "-".to_string())
    }

    fn summary_target(&self) -> String {
        if let Some(ref cmd) = self.command {
            return truncate(cmd, 80);
        }
        if !self.paths.is_empty() {
            return truncate(&self.paths.join(", "), 80);
        }
        if let Some(ref prompt) = self.prompt {
            return format!("prompt: {}", truncate(prompt, 72));
        }
        "-".to_string()
    }

    fn matches(&self, f: &AuditFilter) -> bool {
        if let Some(ref a) = f.agent {
            if !self.agent.eq_ignore_ascii_case(a) {
                return false;
            }
        }
        if let Some(ref p) = f.phase {
            if !self.phase.eq_ignore_ascii_case(p) {
                return false;
            }
        }
        if let Some(ref r) = f.rule {
            if self.rule_id != *r {
                return false;
            }
        }
        if let Some(ref s) = f.session {
            if self.session_id != *s {
                return false;
            }
        }
        if let Some(ref t) = f.tool {
            let want = t.to_ascii_lowercase();
            let canonical = self.tool_label().to_ascii_lowercase();
            let raw = self
                .raw_tool_name
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();
            if canonical != want && raw != want {
                return false;
            }
        }
        if let Some(ref q) = f.grep {
            let needle = q.to_ascii_lowercase();
            let haystack = format!(
                "{} {} {} {} {} {}",
                self.rule_id,
                self.tool_label(),
                self.raw_tool_name.as_deref().unwrap_or(""),
                self.command.as_deref().unwrap_or(""),
                self.paths.join(" "),
                self.prompt.as_deref().unwrap_or("")
            )
            .to_ascii_lowercase();
            if !haystack.contains(&needle) {
                return false;
            }
        }
        true
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let single_line = s.replace('\n', " ");
    let count = single_line.chars().count();
    if count <= max_chars {
        single_line
    } else {
        let prefix: String = single_line.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

pub fn run_audit(log_path: &Path, filter: &AuditFilter) -> Result<()> {
    if !log_path.is_file() {
        println!("No audit log found at {}", log_path.display());
        return Ok(());
    }

    let content = fs::read_to_string(log_path)
        .with_context(|| format!("failed to read audit log {}", log_path.display()))?;

    let mut matched: Vec<(String, AuditEntry)> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<AuditEntry>(trimmed) {
            if entry.matches(filter) {
                matched.push((trimmed.to_string(), entry));
            }
        }
    }

    if filter.stats {
        print_stats(&matched);
        return Ok(());
    }

    let total = matched.len();
    let slice = if filter.last > 0 && total > filter.last {
        &matched[total - filter.last..]
    } else {
        &matched[..]
    };

    if filter.json {
        for (raw, _) in slice {
            println!("{raw}");
        }
        return Ok(());
    }

    if slice.is_empty() {
        println!("No matching audit entries in {}", log_path.display());
        return Ok(());
    }

    println!(
        "{:<20} {:<11} {:<14} {:<10} {:<22} {}",
        "TIMESTAMP", "AGENT", "PHASE", "TOOL", "RULE", "TARGET"
    );
    println!("{}", "-".repeat(100));
    for (_, entry) in slice {
        let ts = entry.timestamp.get(0..19).unwrap_or(&entry.timestamp);
        println!(
            "{:<20} {:<11} {:<14} {:<10} {:<22} {}",
            ts,
            truncate(&entry.agent, 11),
            truncate(&entry.phase, 14),
            truncate(&entry.tool_label(), 10),
            truncate(&entry.rule_id, 22),
            entry.summary_target(),
        );
    }

    if total > slice.len() {
        println!(
            "\nShowing last {} of {} matching entries (pass --last 0 for all).",
            slice.len(),
            total
        );
    }

    Ok(())
}

fn print_stats(entries: &[(String, AuditEntry)]) {
    println!("Audit Summary ({} matching entries)", entries.len());
    println!("=====================================");

    let mut by_agent: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_phase: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_tool: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_rule: BTreeMap<String, usize> = BTreeMap::new();

    for (_, e) in entries {
        *by_agent.entry(e.agent.clone()).or_default() += 1;
        *by_phase.entry(e.phase.clone()).or_default() += 1;
        *by_tool.entry(e.tool_label()).or_default() += 1;
        *by_rule.entry(e.rule_id.clone()).or_default() += 1;
    }

    print_bucket("By Agent", &by_agent);
    print_bucket("By Phase", &by_phase);
    print_bucket("By Tool", &by_tool);
    print_bucket("By Rule", &by_rule);
}

fn print_bucket(title: &str, counts: &BTreeMap<String, usize>) {
    println!("\n{title}:");
    if counts.is_empty() {
        println!("  (none)");
        return;
    }
    for (k, v) in counts {
        println!("  {:<24} {}", k, v);
    }
}
