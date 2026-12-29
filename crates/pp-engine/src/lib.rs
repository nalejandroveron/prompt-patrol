pub mod event;
pub mod exec;
pub mod git;
pub mod matchers;
pub mod state;

use chrono::Utc;
use event::HookEvent;
use exec::ExecError;
use git::GitDiffSummary;
use matchers::MatcherError;
use pp_ir::{
    ActionIr, AskFallback, CriterionIr, ExitCodeExpectation, Phase, PolicyIr, context_tokens,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;

const DEFAULT_STOP_MAX_RETRIES: u32 = 5;
const DEFAULT_STOP_MAX_RETRIES_MSG: &str =
    "Agent stopped after reaching max stop-hook retries (5) — needs review.";

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("matcher error: {0}")]
    Matcher(#[from] MatcherError),
    #[error("exec error: {0}")]
    Exec(#[from] ExecError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid external action JSON: {0}")]
    InvalidExecJson(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "camelCase")]
pub enum EngineDecision {
    Allow {
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Deny {
        reason: String,
    },
    Ask {
        reason: String,
        fallback: AskFallback,
    },
    Continue {
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleTrace {
    pub rule_id: String,
    pub matched: bool,
    pub action_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalOutcome {
    pub decision: EngineDecision,
    pub updated_command: Option<String>,
    pub injections: Vec<String>,
    pub warnings: Vec<String>,
    pub notifications: Vec<String>,
    pub matched_rules: Vec<String>,
    pub trace: Vec<RuleTrace>,
}

#[derive(Debug, Clone, Default)]
pub struct EvalOptions {
    /// When true (e.g. in `prompt-patrol simulate`), skip mutating files on disk,
    /// writing audit logs, or firing OS notifications.
    pub dry_run: bool,
    /// Optional override for project root (where `.prompt-patrol/` lives).
    pub project_root: Option<PathBuf>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExternalActionResponse {
    decision: Option<String>,
    reason: Option<String>,
    updated_command: Option<String>,
    warning: Option<String>,
}

struct EvalContext<'a> {
    event: HookEvent,
    project_root: PathBuf,
    dry_run: bool,
    cached_branch: Option<Option<String>>,
    cached_diff: Option<GitDiffSummary>,
    last_exec_output: String,
    _policy: &'a PolicyIr,
}

impl<'a> EvalContext<'a> {
    fn new(policy: &'a PolicyIr, event: &HookEvent, opts: &EvalOptions) -> Self {
        let project_root = opts
            .project_root
            .clone()
            .unwrap_or_else(|| event.cwd.clone());
        Self {
            event: event.clone(),
            project_root,
            dry_run: opts.dry_run,
            cached_branch: None,
            cached_diff: None,
            last_exec_output: String::new(),
            _policy: policy,
        }
    }

    fn git_branch(&mut self) -> Option<String> {
        if self.cached_branch.is_none() {
            self.cached_branch = Some(git::current_branch(&self.event.cwd));
        }
        self.cached_branch.as_ref().and_then(|b| b.clone())
    }

    fn git_diff(&mut self) -> &GitDiffSummary {
        if self.cached_diff.is_none() {
            self.cached_diff = Some(git::collect_diff(&self.event.cwd));
        }
        self.cached_diff.as_ref().unwrap()
    }

    fn interpolate(&mut self, template: &str) -> String {
        let mut out = template.to_string();
        if out.contains(context_tokens::FILE_PATH) {
            let val = self.event.primary_path().unwrap_or("");
            out = out.replace(context_tokens::FILE_PATH, val);
        }
        if out.contains(context_tokens::LAST_EXEC_OUTPUT) {
            out = out.replace(context_tokens::LAST_EXEC_OUTPUT, &self.last_exec_output);
        }
        if out.contains(context_tokens::COMMAND) {
            let val = self.event.command.as_deref().unwrap_or("");
            out = out.replace(context_tokens::COMMAND, val);
        }
        if out.contains(context_tokens::TOOL_NAME) {
            let val = self.event.raw_tool_name.as_deref().unwrap_or("");
            out = out.replace(context_tokens::TOOL_NAME, val);
        }
        if out.contains(context_tokens::AGENT) {
            out = out.replace(context_tokens::AGENT, self.event.agent.as_str());
        }
        if out.contains(context_tokens::CWD) {
            let cwd = self.event.cwd.to_string_lossy().into_owned();
            out = out.replace(context_tokens::CWD, &cwd);
        }
        if out.contains(context_tokens::SESSION_ID) {
            out = out.replace(context_tokens::SESSION_ID, &self.event.session_id);
        }
        if out.contains(context_tokens::GIT_BRANCH) {
            let branch = self.git_branch().unwrap_or_default();
            out = out.replace(context_tokens::GIT_BRANCH, &branch);
        }
        if out.contains(context_tokens::PROMPT) {
            let prompt = self.event.prompt.as_deref().unwrap_or("");
            out = out.replace(context_tokens::PROMPT, prompt);
        }
        out
    }

    fn interpolate_argv(&mut self, argv: &[String]) -> Vec<String> {
        argv.iter().map(|arg| self.interpolate(arg)).collect()
    }

    fn resolve_content(&self) -> Option<String> {
        if let Some(ref c) = self.event.content {
            return Some(c.clone());
        }
        if let Some(path_str) = self.event.primary_path() {
            let path = resolve_file_path(path_str, &self.event.cwd);
            if let Ok(text) = fs::read_to_string(path) {
                return Some(text);
            }
        }
        None
    }
}

fn resolve_file_path(raw: &str, cwd: &Path) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

fn eval_criterion(ctx: &mut EvalContext<'_>, criterion: &CriterionIr) -> Result<bool, EngineError> {
    match criterion {
        CriterionIr::Always => Ok(true),
        CriterionIr::And { criteria } => {
            for c in criteria {
                if !eval_criterion(ctx, c)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        CriterionIr::Or { criteria } => {
            for c in criteria {
                if eval_criterion(ctx, c)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        CriterionIr::Not { criterion } => Ok(!eval_criterion(ctx, criterion)?),
        CriterionIr::IfTool {
            tools,
            command,
            path,
            content,
        } => {
            let Some(ref canonical_tool) = ctx.event.tool else {
                return Ok(false);
            };
            let raw_name = ctx.event.raw_tool_name.as_deref().unwrap_or("");
            let tool_matched = tools
                .iter()
                .any(|t| canonical_tool.matches_ref(t, raw_name));
            if !tool_matched {
                return Ok(false);
            }

            if let Some(cmd_matcher) = command {
                let Some(ref cmd) = ctx.event.command else {
                    return Ok(false);
                };
                if !matchers::matches_text(cmd_matcher, cmd)? {
                    return Ok(false);
                }
            }

            if let Some(path_matcher) = path {
                if ctx.event.paths.is_empty() {
                    return Ok(false);
                }
                let mut any_path_matched = false;
                for p in &ctx.event.paths {
                    if matchers::matches_path(path_matcher, p, &ctx.event.cwd)? {
                        any_path_matched = true;
                        break;
                    }
                }
                if !any_path_matched {
                    return Ok(false);
                }
            }

            if let Some(content_matcher) = content {
                let Some(actual_content) = ctx.resolve_content() else {
                    return Ok(false);
                };
                if !matchers::matches_text(content_matcher, &actual_content)? {
                    return Ok(false);
                }
            }

            Ok(true)
        }
        CriterionIr::IfGitBranch { matcher } => {
            let Some(branch) = ctx.git_branch() else {
                return Ok(false);
            };
            Ok(matchers::matches_text(matcher, &branch)?)
        }
        CriterionIr::IfGitDiff {
            files,
            added_lines,
            removed_lines,
            has_changes,
        } => {
            let diff = ctx.git_diff().clone();
            if let Some(want_changes) = has_changes {
                if diff.has_changes != *want_changes {
                    return Ok(false);
                }
            }

            // Scope candidate file diffs by `files` first so `addedLines` / `removedLines`
            // are only checked inside files matching the `files` pattern.
            let candidate_files: Vec<&git::FileDiff> = if let Some(file_matcher) = files {
                let mut matched = Vec::new();
                for fd in &diff.file_diffs {
                    if matchers::matches_path(file_matcher, &fd.path, &ctx.event.cwd)? {
                        matched.push(fd);
                    }
                }
                if matched.is_empty() {
                    return Ok(false);
                }
                matched
            } else {
                diff.file_diffs.iter().collect()
            };

            if let Some(added_matcher) = added_lines {
                let mut any_added = false;
                'outer_add: for fd in &candidate_files {
                    for line in &fd.added_lines {
                        if matchers::matches_text(added_matcher, line)? {
                            any_added = true;
                            break 'outer_add;
                        }
                    }
                }
                if !any_added {
                    return Ok(false);
                }
            }

            if let Some(removed_matcher) = removed_lines {
                let mut any_removed = false;
                'outer_rem: for fd in &candidate_files {
                    for line in &fd.removed_lines {
                        if matchers::matches_text(removed_matcher, line)? {
                            any_removed = true;
                            break 'outer_rem;
                        }
                    }
                }
                if !any_removed {
                    return Ok(false);
                }
            }

            Ok(true)
        }
        CriterionIr::IfAgent { agents } => Ok(agents.contains(&ctx.event.agent)),
        CriterionIr::IfPrompt { matcher } => {
            let Some(ref prompt) = ctx.event.prompt else {
                return Ok(false);
            };
            Ok(matchers::matches_text(matcher, prompt)?)
        }
        CriterionIr::IfInvocation { num, first_only } => {
            let current = ctx.event.invocation_num.unwrap_or(0);
            if *first_only == Some(true) && current != 0 {
                return Ok(false);
            }
            if let Some(expected) = num {
                if current != *expected {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        CriterionIr::IfExec {
            argv,
            timeout_ms,
            expect_exit_code,
        } => {
            let resolved = ctx.interpolate_argv(argv);
            let output = exec::run_command(&resolved, &ctx.event.cwd, None, *timeout_ms)?;
            ctx.last_exec_output = output.combined();

            let matched = match expect_exit_code {
                ExitCodeExpectation::Zero => output.exit_code == 0,
                ExitCodeExpectation::NonZero => output.exit_code != 0,
                ExitCodeExpectation::Exact { code } => output.exit_code == *code,
            };
            Ok(matched)
        }
    }
}

fn send_os_notification(message: &str) {
    if std::env::var_os("PROMPT_PATROL_NO_NOTIFY").is_some() {
        return;
    }
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    {
        let escaped = message.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display notification \"{escaped}\" with title \"Prompt Patrol\"");
        let _ = Command::new("osascript")
            .args(["-e", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("notify-send")
            .args(["Prompt Patrol", message])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Pass message via environment variable (no PowerShell interpolation) and XML-escape it.
        const PS_NOTIFY_SCRIPT: &str = "\
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; \
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null; \
$msg = [System.Security.SecurityElement]::Escape($env:PP_NOTIFY_MSG); \
$xml = [Windows.Data.Xml.Dom.XmlDocument]::new(); \
$xml.LoadXml(\"<toast><visual><binding template='ToastText02'><text id='1'>Prompt Patrol</text><text id='2'>$msg</text></binding></visual></toast>\"); \
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml); \
$appId = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe'; \
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)";
        let _ = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                PS_NOTIFY_SCRIPT,
            ])
            .env("PP_NOTIFY_MSG", message)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

fn append_audit_log(
    project_root: &Path,
    log_path: &str,
    rule_id: &str,
    event: &HookEvent,
) -> Result<(), EngineError> {
    let resolved = resolve_file_path(log_path, project_root);
    if let Some(parent) = resolved.parent() {
        fs::create_dir_all(parent)?;
    }
    let entry = json!({
        "timestamp": Utc::now().to_rfc3339(),
        "ruleId": rule_id,
        "agent": event.agent,
        "phase": event.phase,
        "sessionId": event.session_id,
        "cwd": event.cwd,
        "tool": event.tool,
        "rawToolName": event.raw_tool_name,
        "command": event.command,
        "paths": event.paths,
        "prompt": event.prompt,
    });
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(resolved)?;
    writeln!(file, "{entry}")?;
    Ok(())
}

pub fn evaluate(
    policy: &PolicyIr,
    event: &HookEvent,
    opts: &EvalOptions,
) -> Result<EvalOutcome, EngineError> {
    let mut ctx = EvalContext::new(policy, event, opts);

    let mut outcome = EvalOutcome {
        decision: EngineDecision::Allow { reason: None },
        updated_command: None,
        injections: Vec::new(),
        warnings: Vec::new(),
        notifications: Vec::new(),
        matched_rules: Vec::new(),
        trace: Vec::new(),
    };

    // Reset stop retry counter when new tool work happens in the session.
    if event.phase == Phase::BeforeTool && !ctx.dry_run && !event.session_id.is_empty() {
        let mut st = state::load_state(&ctx.project_root, &event.session_id);
        if st.stop_retries > 0 {
            st.stop_retries = 0;
            state::save_state(&ctx.project_root, &event.session_id, &st);
        }
    }

    // Handle stop maxRetries cap before running BeforeStop rules (safe default cap of 5).
    if event.phase == Phase::BeforeStop {
        let max_retries = policy
            .stop
            .as_ref()
            .map(|s| s.max_retries)
            .unwrap_or(DEFAULT_STOP_MAX_RETRIES);
        let st = state::load_state(&ctx.project_root, &event.session_id);
        if st.stop_retries >= max_retries {
            match policy.stop.as_ref().and_then(|s| s.on_max_retries.as_ref()) {
                Some(ActionIr::Notify { message }) => {
                    let msg = ctx.interpolate(message);
                    outcome.notifications.push(msg.clone());
                    if !ctx.dry_run {
                        eprintln!("[prompt-patrol] {msg}");
                        send_os_notification(&msg);
                    }
                }
                Some(ActionIr::Warn { message }) => {
                    let msg = ctx.interpolate(message);
                    outcome.warnings.push(msg.clone());
                    if !ctx.dry_run {
                        eprintln!("[prompt-patrol] {msg}");
                    }
                }
                Some(ActionIr::Log { path }) => {
                    let resolved = ctx.interpolate(path);
                    if !ctx.dry_run {
                        let _ = append_audit_log(
                            &ctx.project_root,
                            &resolved,
                            "stop-max-retries",
                            &ctx.event,
                        );
                    }
                }
                _ => {
                    let msg = if max_retries == DEFAULT_STOP_MAX_RETRIES {
                        DEFAULT_STOP_MAX_RETRIES_MSG.to_string()
                    } else {
                        format!(
                            "Agent stopped after reaching max stop-hook retries ({max_retries}) — needs review."
                        )
                    };
                    outcome.warnings.push(msg.clone());
                    if !ctx.dry_run {
                        eprintln!("[prompt-patrol] {msg}");
                    }
                }
            }
            if !ctx.dry_run && !event.session_id.is_empty() {
                let mut reset = st;
                reset.stop_retries = 0;
                state::save_state(&ctx.project_root, &event.session_id, &reset);
            }
            return Ok(outcome);
        }
    }

    let rules = policy.rules_for_phase(event.phase);

    for rule in rules {
        if !rule.enabled {
            continue;
        }

        let matched = eval_criterion(&mut ctx, &rule.criterion)?;
        if !matched {
            outcome.trace.push(RuleTrace {
                rule_id: rule.id.clone(),
                matched: false,
                action_summary: None,
            });
            continue;
        }

        outcome.matched_rules.push(rule.id.clone());

        match &rule.action {
            ActionIr::Allow { reason } => {
                let interpolated = reason.as_ref().map(|r| ctx.interpolate(r));
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some("allow".into()),
                });
                outcome.decision = EngineDecision::Allow {
                    reason: interpolated,
                };
                if event.phase == Phase::BeforeTool {
                    break;
                }
            }
            ActionIr::Deny { reason } => {
                let msg = ctx.interpolate(reason);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("deny: {msg}")),
                });
                if event.phase == Phase::BeforeStop {
                    increment_stop_retries(&ctx);
                    outcome.decision = EngineDecision::Continue { reason: msg };
                } else {
                    outcome.decision = EngineDecision::Deny { reason: msg };
                }
                break;
            }
            ActionIr::Ask { reason, fallback } => {
                let msg = ctx.interpolate(reason);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("ask: {msg}")),
                });
                outcome.decision = EngineDecision::Ask {
                    reason: msg,
                    fallback: fallback.unwrap_or(AskFallback::Deny),
                };
                break;
            }
            ActionIr::Continue { reason } => {
                let msg = ctx.interpolate(reason);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("continue: {msg}")),
                });
                if event.phase == Phase::BeforeStop {
                    increment_stop_retries(&ctx);
                }
                outcome.decision = EngineDecision::Continue { reason: msg };
                break;
            }
            ActionIr::Inject { message } => {
                let msg = ctx.interpolate(message);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("inject: {msg}")),
                });
                outcome.injections.push(msg);
            }
            ActionIr::Warn { message } => {
                let msg = ctx.interpolate(message);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("warn: {msg}")),
                });
                outcome.warnings.push(msg);
            }
            ActionIr::Notify { message } => {
                let msg = ctx.interpolate(message);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("notify: {msg}")),
                });
                outcome.notifications.push(msg.clone());
                if !ctx.dry_run {
                    send_os_notification(&msg);
                }
            }
            ActionIr::Log { path } => {
                let resolved_path = ctx.interpolate(path);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("log -> {resolved_path}")),
                });
                if !ctx.dry_run {
                    append_audit_log(&ctx.project_root, &resolved_path, &rule.id, &ctx.event)?;
                }
            }
            ActionIr::ReplaceCommand { find, replace } => {
                let replacement = ctx.interpolate(replace);
                if let Some(current_cmd) = ctx.event.command.clone() {
                    let (new_cmd, changed) =
                        matchers::replace_text(find, &current_cmd, &replacement)?;
                    if changed {
                        ctx.event.command = Some(new_cmd.clone());
                        outcome.updated_command = Some(new_cmd.clone());
                        outcome.trace.push(RuleTrace {
                            rule_id: rule.id.clone(),
                            matched: true,
                            action_summary: Some(format!("replaceCommand -> {new_cmd}")),
                        });
                    }
                }
            }
            ActionIr::FindAndReplace {
                file,
                find,
                replace,
            } => {
                let target_raw = match file {
                    Some(f) => ctx.interpolate(f),
                    None => ctx.event.primary_path().unwrap_or("").to_string(),
                };
                let replacement = ctx.interpolate(replace);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("findAndReplace in {target_raw}")),
                });
                if !ctx.dry_run && !target_raw.is_empty() {
                    let path = resolve_file_path(&target_raw, &ctx.event.cwd);
                    if path.exists() {
                        let content = fs::read_to_string(&path)?;
                        let (updated, changed) =
                            matchers::replace_text(find, &content, &replacement)?;
                        if changed {
                            fs::write(&path, updated)?;
                        }
                    }
                }
            }
            ActionIr::Shell { argv, timeout_ms } => {
                let resolved = ctx.interpolate_argv(argv);
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("shell: {}", resolved.join(" "))),
                });
                if !ctx.dry_run {
                    match exec::run_command(&resolved, &ctx.event.cwd, None, *timeout_ms) {
                        Ok(output) => {
                            ctx.last_exec_output = output.combined();
                            if output.exit_code != 0 && event.phase == Phase::AfterTool {
                                outcome.warnings.push(format!(
                                    "rule `{}` shell command exited {}: {}",
                                    rule.id,
                                    output.exit_code,
                                    ctx.last_exec_output
                                ));
                            }
                        }
                        Err(err) if event.phase == Phase::AfterTool => {
                            outcome.warnings.push(format!(
                                "rule `{}` shell command failed: {err}",
                                rule.id
                            ));
                        }
                        Err(err) => return Err(EngineError::Exec(err)),
                    }
                }
            }
            ActionIr::Exec { argv, timeout_ms } => {
                let resolved = ctx.interpolate_argv(argv);
                let payload = serde_json::to_vec(&ctx.event)?;
                let output =
                    exec::run_command(&resolved, &ctx.event.cwd, Some(&payload), *timeout_ms)?;
                ctx.last_exec_output = output.combined();

                if output.stdout.trim().is_empty() {
                    if output.exit_code != 0 {
                        let reason = if output.stderr.trim().is_empty() {
                            format!("Blocked by rule `{}`", rule.id)
                        } else {
                            output.stderr.trim().to_string()
                        };
                        outcome.trace.push(RuleTrace {
                            rule_id: rule.id.clone(),
                            matched: true,
                            action_summary: Some(format!("exec deny (exit {}): {reason}", output.exit_code)),
                        });
                        outcome.decision = EngineDecision::Deny { reason };
                        break;
                    }
                    outcome.trace.push(RuleTrace {
                        rule_id: rule.id.clone(),
                        matched: true,
                        action_summary: Some("exec allow".into()),
                    });
                    continue;
                }

                let parsed: ExternalActionResponse = serde_json::from_str(output.stdout.trim())?;
                if let Some(w) = parsed.warning {
                    outcome.warnings.push(w);
                }
                if let Some(new_cmd) = parsed.updated_command {
                    ctx.event.command = Some(new_cmd.clone());
                    outcome.updated_command = Some(new_cmd);
                }
                let decision_str = parsed.decision.as_deref().unwrap_or("allow");
                outcome.trace.push(RuleTrace {
                    rule_id: rule.id.clone(),
                    matched: true,
                    action_summary: Some(format!("exec -> {decision_str}")),
                });

                match decision_str {
                    "deny" | "block" => {
                        let reason = parsed
                            .reason
                            .unwrap_or_else(|| format!("Blocked by rule `{}`", rule.id));
                        if event.phase == Phase::BeforeStop {
                            increment_stop_retries(&ctx);
                            outcome.decision = EngineDecision::Continue { reason };
                        } else {
                            outcome.decision = EngineDecision::Deny { reason };
                        }
                        break;
                    }
                    "ask" => {
                        let reason = parsed
                            .reason
                            .unwrap_or_else(|| format!("Confirmation required by `{}`", rule.id));
                        outcome.decision = EngineDecision::Ask {
                            reason,
                            fallback: AskFallback::Deny,
                        };
                        break;
                    }
                    "continue" => {
                        let reason = parsed
                            .reason
                            .unwrap_or_else(|| format!("Continue required by `{}`", rule.id));
                        increment_stop_retries(&ctx);
                        outcome.decision = EngineDecision::Continue { reason };
                        break;
                    }
                    _ => {}
                }
            }
        }
    }

    // If BeforeStop passed without continuing, reset stop retry counter.
    if event.phase == Phase::BeforeStop
        && !matches!(outcome.decision, EngineDecision::Continue { .. })
        && !ctx.dry_run
        && !event.session_id.is_empty()
    {
        let mut st = state::load_state(&ctx.project_root, &event.session_id);
        if st.stop_retries > 0 {
            st.stop_retries = 0;
            state::save_state(&ctx.project_root, &event.session_id, &st);
        }
    }

    Ok(outcome)
}

fn increment_stop_retries(ctx: &EvalContext<'_>) {
    if ctx.dry_run || ctx.event.session_id.is_empty() {
        return;
    }
    let mut st = state::load_state(&ctx.project_root, &ctx.event.session_id);
    st.stop_retries += 1;
    state::save_state(&ctx.project_root, &ctx.event.session_id, &st);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::CanonicalTool;
    use pp_ir::{AgentKind, OnErrorPolicy, RuleIr, TextMatcher, ToolRef};

    #[test]
    fn rewrites_npm_to_pnpm_and_denies_destructive() {
        let policy = PolicyIr {
            schema: None,
            version: 1,
            on_error: OnErrorPolicy::FailClosed,
            stop: None,
            session_start: vec![],
            pre_invocation: vec![],
            before_tool: vec![
                RuleIr {
                    id: "enforce-pnpm".into(),
                    enabled: true,
                    criterion: CriterionIr::IfTool {
                        tools: vec![ToolRef::Shell],
                        command: Some(TextMatcher::Regex {
                            pattern: r"^\s*(npm|yarn)\s+".into(),
                            flags: "".into(),
                        }),
                        path: None,
                        content: None,
                    },
                    action: ActionIr::ReplaceCommand {
                        find: TextMatcher::Regex {
                            pattern: r"^\s*(npm|yarn)\s+".into(),
                            flags: "".into(),
                        },
                        replace: "pnpm ".into(),
                    },
                },
                RuleIr {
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
                },
            ],
            after_tool: vec![],
            post_invocation: vec![],
            before_stop: vec![],
        };

        let event = HookEvent {
            agent: AgentKind::Claude,
            phase: Phase::BeforeTool,
            session_id: "sess-1".into(),
            cwd: PathBuf::from("/tmp"),
            tool: Some(CanonicalTool::Shell),
            raw_tool_name: Some("Bash".into()),
            command: Some("npm install zod".into()),
            paths: vec![],
            content: None,
            tool_output: None,
            prompt: None,
            invocation_num: None,
            raw_args: json!({"command": "npm install zod"}),
            stop_continuation_active: false,
        };

        let out = evaluate(&policy, &event, &EvalOptions { dry_run: true, project_root: None }).unwrap();
        assert_eq!(out.decision, EngineDecision::Allow { reason: None });
        assert_eq!(out.updated_command.as_deref(), Some("pnpm install zod"));
        assert_eq!(out.matched_rules, vec!["enforce-pnpm"]);
    }
}
