mod audit;
mod config;
mod init;
mod sdk;
mod skills;

use anyhow::{Result, anyhow};
use clap::{Parser, Subcommand, ValueEnum};
use pp_adapters::{adapter, all_adapters};
use pp_engine::event::{CanonicalTool, HookEvent};
use pp_engine::{EvalOptions, evaluate};
use pp_ir::{ActionIr, AgentKind, OnErrorPolicy, Phase};
use serde_json::json;
use std::io::{self, Read};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Parser)]
#[command(
    name = "prompt-patrol",
    version,
    about = "Unified workspace hook router and policy engine for Claude Code, Codex, Antigravity, and OpenCode"
)]
struct Cli {
    /// Agent invoking this hook (claude, codex, antigravity, opencode)
    #[arg(long)]
    agent: Option<String>,

    /// Execute SessionStart hook
    #[arg(long = "session-start", conflicts_with_all = ["pre_invocation", "before_tool", "after_tool", "post_invocation", "before_stop"])]
    session_start: bool,

    /// Execute PreInvocation hook (UserPromptSubmit on Claude/Codex, PreInvocation on Antigravity)
    #[arg(long = "pre-invocation", conflicts_with_all = ["session_start", "before_tool", "after_tool", "post_invocation", "before_stop"])]
    pre_invocation: bool,

    /// Execute BeforeTool hook (reads agent JSON from stdin, writes response JSON to stdout)
    #[arg(long = "before-tool", conflicts_with_all = ["session_start", "pre_invocation", "after_tool", "post_invocation", "before_stop"])]
    before_tool: bool,

    /// Execute AfterTool hook
    #[arg(long = "after-tool", conflicts_with_all = ["session_start", "pre_invocation", "before_tool", "post_invocation", "before_stop"])]
    after_tool: bool,

    /// Execute PostInvocation hook
    #[arg(long = "post-invocation", conflicts_with_all = ["session_start", "pre_invocation", "before_tool", "after_tool", "before_stop"])]
    post_invocation: bool,

    /// Execute BeforeStop hook
    #[arg(long = "before-stop", conflicts_with_all = ["session_start", "pre_invocation", "before_tool", "after_tool", "post_invocation"])]
    before_stop: bool,

    /// Optional explicit path to prompt-patrol.config.{ts,py,toml,json,yaml} or policy.ir.json
    #[arg(long)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Scaffold a workspace prompt-patrol.config.{ts,py,toml,json,yaml} (optionally installing root hooks immediately)
    Init {
        /// Config file format to scaffold (ts, py, toml, json, or yaml)
        #[arg(long, value_enum, default_value = "ts")]
        format: CliInitFormat,
        /// Overwrite existing config file if present
        #[arg(long)]
        force: bool,
        /// Also install workspace root hooks and compile policy IR right away
        #[arg(long)]
        install: bool,
        /// Comma-separated list of agents when used with --install
        #[arg(long, value_delimiter = ',')]
        agents: Option<Vec<String>>,
        /// Command/path invoked by hooks when used with --install (default: `prompt-patrol`)
        #[arg(long, default_value = "prompt-patrol")]
        bin: String,
        /// Skip installing built-in workspace skills (e.g. /pp:learn) when used with --install
        #[arg(long = "no-skills")]
        no_skills: bool,
    },
    /// Install static workspace root hooks into agent configuration folders and sync policy IR
    Install {
        /// Comma-separated list of agents (default: claude,codex,antigravity,opencode)
        #[arg(long, value_delimiter = ',')]
        agents: Option<Vec<String>>,
        /// Command/path invoked by hooks (default: `prompt-patrol`)
        #[arg(long, default_value = "prompt-patrol")]
        bin: String,
        /// Skip installing built-in workspace skills (e.g. /pp:learn)
        #[arg(long = "no-skills")]
        no_skills: bool,
    },
    /// Remove prompt-patrol workspace root hooks from agent configuration folders
    Uninstall {
        #[arg(long, value_delimiter = ',')]
        agents: Option<Vec<String>>,
        /// Keep managed workspace skills installed in .agents/skills/ and .claude/skills/
        #[arg(long = "keep-skills")]
        keep_skills: bool,
    },
    /// Compile/validate prompt-patrol.config.{ts,py,toml,json,yaml} into .prompt-patrol/policy.ir.json
    Sync {
        /// Path to prompt-patrol.config.{ts,py,toml,json,yaml}
        #[arg(long)]
        config: Option<PathBuf>,
    },
    /// Simulate a hook event against your workspace policy without invoking a real agent
    Simulate {
        #[arg(long, default_value = "claude")]
        agent: String,
        #[arg(long, value_enum, default_value = "before-tool")]
        event: SimPhase,
        #[arg(long, value_enum)]
        tool: Option<SimTool>,
        #[arg(long)]
        raw_tool: Option<String>,
        #[arg(long)]
        cmd: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        prompt: Option<String>,
        #[arg(long)]
        invocation_num: Option<u32>,
        #[arg(long)]
        config: Option<PathBuf>,
        /// Execute side effects (Shell, FindAndReplace, Log, Notify) instead of dry-run
        #[arg(long)]
        apply: bool,
    },
    /// Inspect and filter the workspace audit log (.prompt-patrol/audit.jsonl)
    Audit {
        /// Path to audit JSONL file (defaults to <workspace>/.prompt-patrol/audit.jsonl)
        #[arg(long)]
        file: Option<PathBuf>,
        /// Filter by agent (claude, codex, antigravity, opencode)
        #[arg(long)]
        agent: Option<String>,
        /// Filter by lifecycle phase (session-start, pre-invocation, before-tool, after-tool, post-invocation, before-stop)
        #[arg(long)]
        phase: Option<String>,
        /// Filter by exact rule id
        #[arg(long)]
        rule: Option<String>,
        /// Filter by canonical or raw tool name (shell, fileRead, fileWrite, fileEdit, Bash, ...)
        #[arg(long)]
        tool: Option<String>,
        /// Filter by session/conversation id
        #[arg(long)]
        session: Option<String>,
        /// Case-insensitive substring filter across command, paths, prompt, tool, and rule id
        #[arg(long)]
        grep: Option<String>,
        /// Number of most recent entries to display (0 = all)
        #[arg(long, default_value_t = 50)]
        last: usize,
        /// Output filtered entries as raw JSONL
        #[arg(long)]
        json: bool,
        /// Show aggregate summary counts instead of individual rows
        #[arg(long)]
        stats: bool,
    },
    /// Print or write the canonical JSON Schema (Draft 2020-12) for the Policy IR format
    Schema {
        /// Write schema to this file path instead of stdout
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
    /// Manage built-in workspace skills (e.g. /pp:learn) from the embedded registry
    Skills {
        #[command(subcommand)]
        action: SkillsAction,
    },
    /// Inspect workspace hook registrations, config/IR freshness, and cross-agent capability notes
    Doctor,
    /// Print the path to the materialized embedded SDK (useful for IDE tsconfig/PYTHONPATH)
    SdkPath {
        /// Target SDK language (`ts` or `python`)
        #[arg(long, value_enum, default_value = "ts")]
        lang: SdkLang,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SdkLang {
    Ts,
    Python,
}

#[derive(Debug, Subcommand)]
enum SkillsAction {
    /// List built-in registry skills and their workspace install/drift status
    List,
    /// Install built-in skills into .agents/skills/ (and .claude/skills/ symlink)
    Install {
        /// Skip creating the .claude/skills/ symlink
        #[arg(long = "no-claude")]
        no_claude: bool,
        /// Overwrite locally customized SKILL.md files
        #[arg(long)]
        force: bool,
    },
    /// Update installed managed skills from the embedded registry
    Update {
        /// Overwrite locally customized SKILL.md files
        #[arg(long)]
        force: bool,
    },
    /// Remove all prompt-patrol-managed skills from this workspace
    Remove,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliInitFormat {
    Ts,
    Py,
    Toml,
    Json,
    Yaml,
}

impl From<CliInitFormat> for init::InitFormat {
    fn from(v: CliInitFormat) -> Self {
        match v {
            CliInitFormat::Ts => init::InitFormat::Ts,
            CliInitFormat::Py => init::InitFormat::Py,
            CliInitFormat::Toml => init::InitFormat::Toml,
            CliInitFormat::Json => init::InitFormat::Json,
            CliInitFormat::Yaml => init::InitFormat::Yaml,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SimPhase {
    SessionStart,
    PreInvocation,
    BeforeTool,
    AfterTool,
    PostInvocation,
    BeforeStop,
}

impl From<SimPhase> for Phase {
    fn from(v: SimPhase) -> Self {
        match v {
            SimPhase::SessionStart => Phase::SessionStart,
            SimPhase::PreInvocation => Phase::PreInvocation,
            SimPhase::BeforeTool => Phase::BeforeTool,
            SimPhase::AfterTool => Phase::AfterTool,
            SimPhase::PostInvocation => Phase::PostInvocation,
            SimPhase::BeforeStop => Phase::BeforeStop,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum SimTool {
    Shell,
    FileRead,
    FileWrite,
    FileEdit,
}

fn main() {
    let cli = Cli::parse();

    let phase = if cli.session_start {
        Some(Phase::SessionStart)
    } else if cli.pre_invocation {
        Some(Phase::PreInvocation)
    } else if cli.before_tool {
        Some(Phase::BeforeTool)
    } else if cli.after_tool {
        Some(Phase::AfterTool)
    } else if cli.post_invocation {
        Some(Phase::PostInvocation)
    } else if cli.before_stop {
        Some(Phase::BeforeStop)
    } else {
        None
    };

    if let Some(phase) = phase {
        run_hook_mode(cli.agent.as_deref(), phase, cli.config.as_ref());
        return;
    }

    let result = match cli.command {
        Some(Commands::Init {
            format,
            force,
            install,
            agents,
            bin,
            no_skills,
        }) => cmd_init(format.into(), force, install, agents, &bin, no_skills),
        Some(Commands::Install {
            agents,
            bin,
            no_skills,
        }) => cmd_install(agents, &bin, no_skills),
        Some(Commands::Uninstall {
            agents,
            keep_skills,
        }) => cmd_uninstall(agents, keep_skills),
        Some(Commands::Sync { config }) => cmd_sync(config.or(cli.config)),
        Some(Commands::Simulate {
            agent,
            event,
            tool,
            raw_tool,
            cmd,
            path,
            content,
            prompt,
            invocation_num,
            config,
            apply,
        }) => cmd_simulate(
            &agent,
            event.into(),
            tool,
            raw_tool,
            cmd,
            path,
            content,
            prompt,
            invocation_num,
            config.or(cli.config),
            apply,
        ),
        Some(Commands::Audit {
            file,
            agent,
            phase,
            rule,
            tool,
            session,
            grep,
            last,
            json,
            stats,
        }) => cmd_audit(
            file,
            audit::AuditFilter {
                agent,
                phase,
                rule,
                tool,
                session,
                grep,
                last,
                json,
                stats,
            },
        ),
        Some(Commands::Schema { out }) => cmd_schema(out),
        Some(Commands::Skills { action }) => cmd_skills(action),
        Some(Commands::Doctor) => cmd_doctor(),
        Some(Commands::SdkPath { lang }) => cmd_sdk_path(lang),
        None => {
            eprintln!("Usage: prompt-patrol <init|install|uninstall|sync|simulate|audit|schema|skills|doctor|sdk-path>");
            eprintln!("   or: prompt-patrol --agent <claude|codex|antigravity|opencode> <--session-start|--pre-invocation|--before-tool|--after-tool|--post-invocation|--before-stop>");
            std::process::exit(2);
        }
    };

    if let Err(err) = result {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run_hook_mode(agent_arg: Option<&str>, phase: Phase, explicit_config: Option<&PathBuf>) {
    let agent = match agent_arg {
        Some(a) => match AgentKind::from_str(a) {
            Ok(kind) => kind,
            Err(msg) => {
                let err_resp = pp_adapters::format_error_response(
                    AgentKind::Claude,
                    phase,
                    OnErrorPolicy::FailClosed,
                    &msg,
                );
                println!("{err_resp}");
                return;
            }
        },
        None => AgentKind::Claude,
    };

    let mut stdin_buf = String::new();
    let _ = io::stdin().read_to_string(&mut stdin_buf);
    let fallback_cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let event = match pp_adapters::parse_event(agent, phase, &stdin_buf, fallback_cwd) {
        Ok(ev) => ev,
        Err(err) => {
            let resp = pp_adapters::format_error_response(
                agent,
                phase,
                OnErrorPolicy::FailClosed,
                &err.to_string(),
            );
            println!("{resp}");
            return;
        }
    };

    let discovered = match explicit_config {
        Some(p) => match config::from_explicit_path(p, &event.cwd) {
            Ok(c) => Some(c),
            Err(err) => {
                let resp = pp_adapters::format_error_response(
                    agent,
                    phase,
                    OnErrorPolicy::FailClosed,
                    &format!("{err:#}"),
                );
                println!("{resp}");
                return;
            }
        },
        None => config::discover_config(&event.cwd),
    };

    let Some(cfg) = discovered else {
        let empty = pp_engine::EvalOutcome {
            decision: pp_engine::EngineDecision::Allow { reason: None },
            updated_command: None,
            injections: vec![],
            warnings: vec![],
            notifications: vec![],
            matched_rules: vec![],
            trace: vec![],
        };
        let resp = pp_adapters::format_response(agent, phase, &event, &empty);
        println!("{resp}");
        return;
    };

    let policy = match config::load_or_compile_policy(&cfg) {
        Ok(p) => p,
        Err(err) => {
            let resp = pp_adapters::format_error_response(
                agent,
                phase,
                OnErrorPolicy::FailClosed,
                &format!("{err:#}"),
            );
            println!("{resp}");
            return;
        }
    };

    // Passive auto-update of managed workspace skills on SessionStart (fast-path no-op when
    // up-to-date or when the workspace opted out with `--no-skills`).
    if phase == Phase::SessionStart {
        let _ = skills::auto_update_if_enabled(&cfg.project_root, false);
    }

    let eval_opts = EvalOptions {
        dry_run: false,
        project_root: Some(cfg.project_root),
    };

    match evaluate(&policy, &event, &eval_opts) {
        Ok(outcome) => {
            let resp = pp_adapters::format_response(agent, phase, &event, &outcome);
            println!("{resp}");
        }
        Err(err) => {
            let resp =
                pp_adapters::format_error_response(agent, phase, policy.on_error, &err.to_string());
            println!("{resp}");
        }
    }
}

fn parse_agents(agents: Option<Vec<String>>) -> Result<Vec<AgentKind>> {
    match agents {
        None => Ok(AgentKind::ALL.to_vec()),
        Some(list) => {
            let mut out = Vec::new();
            for item in list {
                let kind = AgentKind::from_str(&item).map_err(|e| anyhow!(e))?;
                if !out.contains(&kind) {
                    out.push(kind);
                }
            }
            Ok(out)
        }
    }
}

fn cmd_init(
    format: init::InitFormat,
    force: bool,
    install: bool,
    agents: Option<Vec<String>>,
    bin_cmd: &str,
    no_skills: bool,
) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let res = init::scaffold_workspace_config(&cwd, format, force)?;
    println!("Created {}", res.config_path.display());
    if let Some(ref schema_path) = res.schema_path {
        println!("Wrote JSON Schema -> {}", schema_path.display());
    }
    if !res.detected_stack.is_empty() {
        println!("Detected workspace stack: {}", res.detected_stack.join(", "));
    }

    if install {
        cmd_install(agents, bin_cmd, no_skills)?;
    } else {
        println!("Next: run `prompt-patrol install` to register workspace hooks and compile policy IR.");
    }
    Ok(())
}

fn resolve_install_bin(bin_arg: &str) -> String {
    if bin_arg == "auto" {
        if let Ok(exe) = std::env::current_exe() {
            return exe.to_string_lossy().into_owned();
        }
    }
    bin_arg.to_string()
}

fn cmd_install(agents: Option<Vec<String>>, bin_cmd: &str, no_skills: bool) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let targets = parse_agents(agents)?;
    let resolved_bin = resolve_install_bin(bin_cmd);
    let include_claude = targets.contains(&AgentKind::Claude);

    for agent in &targets {
        let report = adapter(*agent).install(&cwd, &resolved_bin)?;
        println!(
            "[{}] {} -> {}",
            report.agent,
            report.action,
            report.path.display()
        );
    }

    if !no_skills {
        let skill_reports = skills::install_skills(&cwd, include_claude, false)?;
        for sr in skill_reports {
            match sr.claude_path {
                Some(ref cp) => println!(
                    "[skill:{}] {} -> {} (claude link: {})",
                    sr.command_name,
                    sr.action.as_str(),
                    sr.canonical_path.display(),
                    cp.display()
                ),
                None => println!(
                    "[skill:{}] {} -> {}",
                    sr.command_name,
                    sr.action.as_str(),
                    sr.canonical_path.display()
                ),
            }
        }
    }

    if let Some(cfg) = config::discover_config(&cwd) {
        if let Some(ref src) = cfg.config_path {
            let ir = config::sync_config(src, &cfg.ir_path)?;
            println!(
                "synced {} -> {} (SessionStart={} PreInvocation={} BeforeTool={} AfterTool={} PostInvocation={} BeforeStop={})",
                src.display(),
                cfg.ir_path.display(),
                ir.session_start.len(),
                ir.pre_invocation.len(),
                ir.before_tool.len(),
                ir.after_tool.len(),
                ir.post_invocation.len(),
                ir.before_stop.len()
            );
        }
    }

    Ok(())
}

fn cmd_uninstall(agents: Option<Vec<String>>, keep_skills: bool) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let removing_all = agents.is_none();
    let targets = parse_agents(agents)?;

    for agent in &targets {
        let report = adapter(*agent).uninstall(&cwd)?;
        println!(
            "[{}] {} ({})",
            report.agent,
            report.action,
            report.path.display()
        );
    }

    if !keep_skills {
        if removing_all {
            let removed = skills::uninstall_skills(&cwd)?;
            for sr in removed {
                println!(
                    "[skill:{}] {} ({})",
                    sr.command_name,
                    sr.action.as_str(),
                    sr.canonical_path.display()
                );
            }
        } else if targets.contains(&AgentKind::Claude) {
            skills::remove_claude_links_only(&cwd)?;
        }
    }

    Ok(())
}

fn cmd_sync(explicit_config: Option<PathBuf>) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let cfg = match explicit_config {
        Some(path) => config::from_explicit_path(&path, &cwd)?,
        None => config::discover_config(&cwd).ok_or_else(|| {
            anyhow!(
                "no workspace prompt-patrol.config.{{ts,json,yaml}} found in {}",
                cwd.display()
            )
        })?,
    };

    let src = cfg
        .config_path
        .as_ref()
        .ok_or_else(|| anyhow!("no source config file to sync (already an IR file)"))?;
    let ir = config::sync_config(src, &cfg.ir_path)?;
    println!("Synced {} -> {}", src.display(), cfg.ir_path.display());
    println!(
        "  onError={:?}  SessionStart={}  PreInvocation={}  BeforeTool={}  AfterTool={}  PostInvocation={}  BeforeStop={}",
        ir.on_error,
        ir.session_start.len(),
        ir.pre_invocation.len(),
        ir.before_tool.len(),
        ir.after_tool.len(),
        ir.post_invocation.len(),
        ir.before_stop.len()
    );

    // Active auto-update of managed skills if installed in this workspace.
    if let Ok(skill_reports) = skills::auto_update_if_enabled(&cfg.project_root, false) {
        for sr in skill_reports {
            if matches!(
                sr.action,
                skills::SkillAction::Installed
                    | skills::SkillAction::Updated
                    | skills::SkillAction::SkippedCustomized
            ) {
                println!("[skill:{}] {}", sr.command_name, sr.action.as_str());
            }
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_simulate(
    agent_str: &str,
    phase: Phase,
    tool: Option<SimTool>,
    raw_tool: Option<String>,
    cmd: Option<String>,
    path: Option<String>,
    content: Option<String>,
    prompt: Option<String>,
    invocation_num: Option<u32>,
    explicit_config: Option<PathBuf>,
    apply: bool,
) -> Result<()> {
    let agent = AgentKind::from_str(agent_str).map_err(|e| anyhow!(e))?;
    let cwd = std::env::current_dir()?;

    let cfg = match explicit_config {
        Some(p) => config::from_explicit_path(&p, &cwd)?,
        None => config::discover_config(&cwd).ok_or_else(|| {
            anyhow!("no workspace prompt-patrol.config.{{ts,json,yaml}} or policy.ir.json found")
        })?,
    };

    let policy = config::load_or_compile_policy(&cfg)?;

    let canonical_tool = match tool {
        Some(SimTool::Shell) => Some(CanonicalTool::Shell),
        Some(SimTool::FileRead) => Some(CanonicalTool::FileRead),
        Some(SimTool::FileWrite) => Some(CanonicalTool::FileWrite),
        Some(SimTool::FileEdit) => Some(CanonicalTool::FileEdit),
        None => raw_tool
            .as_ref()
            .map(|name| CanonicalTool::Other { name: name.clone() }),
    };

    let raw_tool_name = raw_tool.or_else(|| {
        canonical_tool.as_ref().map(|t| match (agent, t) {
            (AgentKind::Antigravity, CanonicalTool::Shell) => "run_command".into(),
            (AgentKind::Opencode, CanonicalTool::Shell) => "bash".into(),
            (_, CanonicalTool::Shell) => "Bash".into(),
            (AgentKind::Antigravity, CanonicalTool::FileRead) => "read_file".into(),
            (_, CanonicalTool::FileRead) => "Read".into(),
            (AgentKind::Antigravity, CanonicalTool::FileWrite) => "write_file".into(),
            (_, CanonicalTool::FileWrite) => "Write".into(),
            (AgentKind::Codex, CanonicalTool::FileEdit) => "apply_patch".into(),
            (AgentKind::Antigravity, CanonicalTool::FileEdit) => "edit_file".into(),
            (_, CanonicalTool::FileEdit) => "Edit".into(),
            (_, CanonicalTool::Other { name }) => name.clone(),
            (_, CanonicalTool::Mcp { server, tool }) => format!("mcp__{server}__{tool}"),
        })
    });

    let mut raw_args = json!({});
    if let Some(ref c) = cmd {
        if agent == AgentKind::Antigravity {
            raw_args["CommandLine"] = json!(c);
        } else {
            raw_args["command"] = json!(c);
        }
    }
    if let Some(ref p) = path {
        raw_args["file_path"] = json!(p);
    }

    let event = HookEvent {
        agent,
        phase,
        session_id: "simulate".into(),
        cwd: cwd.clone(),
        tool: canonical_tool,
        raw_tool_name,
        command: cmd,
        paths: path.into_iter().collect(),
        content,
        tool_output: None,
        prompt,
        invocation_num,
        raw_args,
        stop_continuation_active: false,
    };

    let outcome = evaluate(
        &policy,
        &event,
        &EvalOptions {
            dry_run: !apply,
            project_root: Some(cfg.project_root),
        },
    )?;

    let wire = pp_adapters::format_response(agent, phase, &event, &outcome);

    println!("=== Simulation ({agent} / {phase}) ===");
    println!("Decision: {:?}", outcome.decision);
    if let Some(ref updated) = outcome.updated_command {
        println!("Rewritten Command: {updated}");
    }
    if !outcome.injections.is_empty() {
        println!("Injections: {:?}", outcome.injections);
    }
    if !outcome.warnings.is_empty() {
        println!("Warnings: {:?}", outcome.warnings);
    }
    if !outcome.notifications.is_empty() {
        println!("Notifications: {:?}", outcome.notifications);
    }
    println!("Matched Rules: {:?}", outcome.matched_rules);
    println!(
        "\nAgent Wire Response:\n{}",
        serde_json::to_string_pretty(&wire)?
    );

    Ok(())
}

fn cmd_audit(file: Option<PathBuf>, filter: audit::AuditFilter) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let log_path = match file {
        Some(p) => p,
        None => match config::discover_config(&cwd) {
            Some(cfg) => cfg.project_root.join(".prompt-patrol").join("audit.jsonl"),
            None => cwd.join(".prompt-patrol").join("audit.jsonl"),
        },
    };
    audit::run_audit(&log_path, &filter)
}

fn cmd_schema(out: Option<PathBuf>) -> Result<()> {
    let schema_json = pp_ir::policy_ir_schema_json();
    match out {
        Some(path) => {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, &schema_json)?;
            println!("Wrote Policy IR JSON Schema -> {}", path.display());
        }
        None => {
            print!("{schema_json}");
        }
    }
    Ok(())
}

fn cmd_doctor() -> Result<()> {
    let cwd = std::env::current_dir()?;

    println!("Prompt Patrol Doctor (Workspace)");
    println!("================================");

    match sdk::ensure_materialized_sdk() {
        Ok(mat) => println!(
            "Embedded TS SDK: {} ({})",
            mat.entry_file.display(),
            mat.fingerprint
        ),
        Err(err) => println!("Embedded TS SDK: error ({err})"),
    }
    match sdk::ensure_materialized_python_sdk() {
        Ok(mat) => println!(
            "Embedded Python SDK: {} ({})",
            mat.entry_file.display(),
            mat.fingerprint
        ),
        Err(err) => println!("Embedded Python SDK: error ({err})"),
    }
    let runtimes = config::detect_available_runtimes();
    println!(
        "TS Runtimes: {}",
        if runtimes.is_empty() {
            "none found (install bun or node >= 22.6 for .ts configs; .toml/.json/.yaml work natively)"
                .into()
        } else {
            runtimes.join(", ")
        }
    );
    println!(
        "Python Runtime: {}",
        config::detect_available_python_runtime()
            .unwrap_or_else(|| "none found (install python3 for .py configs)".into())
    );
    let on_path = config::resolve_runtime_bin("prompt-patrol");
    println!(
        "Binary on PATH: {}",
        match on_path {
            Some(p) => p.display().to_string(),
            None => "not found on PATH (run `cargo install --path crates/pp-cli` or pass `--bin auto` to `install`)".into(),
        }
    );

    let cfg = config::discover_config(&cwd);
    match &cfg {
        Some(c) => {
            let cfg_desc = match &c.config_path {
                Some(p) => {
                    let fmt = config::ConfigFormat::from_path(p)
                        .map(|f| f.as_str())
                        .unwrap_or("unknown");
                    format!("{} ({fmt})", p.display())
                }
                None => "(IR only)".into(),
            };
            println!("Workspace Config: {cfg_desc}");
            println!(
                "IR Cache: {} ({})",
                c.ir_path.display(),
                if config::is_ir_stale(c) {
                    "stale / missing"
                } else {
                    "fresh"
                }
            );
            let schema_path = c
                .ir_path
                .parent()
                .map(|p| p.join(pp_ir::SCHEMA_FILE_NAME));
            if let Some(sp) = schema_path {
                println!(
                    "JSON Schema: {} ({})",
                    sp.display(),
                    if sp.is_file() { "present" } else { "not written yet" }
                );
            }
        }
        None => {
            println!("Workspace Config: none found (run `prompt-patrol init`)");
        }
    }

    println!("\nInstalled Workspace Root Hooks:");
    for a in all_adapters() {
        let installed = a.is_installed(&cwd);
        println!(
            "  {:<12} installed={:<5} ({})",
            a.kind().as_str(),
            if installed { "yes" } else { "no" },
            a.target_path(&cwd).display(),
        );
    }

    println!("\nWorkspace Skills (Embedded Registry):");
    for row in skills::list_status(&cwd) {
        println!(
            "  /{:<11} v{:<6} status={:<18} claude-link={:<3} ({})",
            row.command_name,
            row.version,
            row.status.as_str(),
            if row.claude_linked { "yes" } else { "no" },
            row.canonical_path.display(),
        );
    }

    if let Some(c) = &cfg {
        if let Ok(ir) = config::load_or_compile_policy(c) {
            let mut notes = Vec::new();
            if let Some(main_root) = detect_linked_worktree_main_root(&cwd) {
                notes.push(format!(
                    "Codex linked worktree detected: Codex loads .codex/hooks.json from the main checkout ({}), not this linked worktree. Install Codex hooks in the main checkout (and trust via `/hooks`) so Codex hooks fire inside worktrees too.",
                    main_root.join(".codex").join("hooks.json").display()
                ));
            }
            let ask_rules: Vec<&str> = ir
                .before_tool
                .iter()
                .filter(|r| matches!(r.action, ActionIr::Ask { .. }))
                .map(|r| r.id.as_str())
                .collect();
            if !ask_rules.is_empty() {
                let native: Vec<&str> = all_adapters()
                    .filter(|a| a.capabilities().native_ask)
                    .map(|a| a.kind().as_str())
                    .collect();
                let fallback: Vec<&str> = all_adapters()
                    .filter(|a| !a.capabilities().native_ask)
                    .map(|a| a.kind().as_str())
                    .collect();
                notes.push(format!(
                    "Actions.Ask ({}): native on {}; degrades to fallback (default: deny) on {}.",
                    ask_rules.join(", "),
                    native.join(", "),
                    fallback.join(", "),
                ));
            }
            if !ir.post_invocation.is_empty() {
                let native: Vec<&str> = all_adapters()
                    .filter(|a| a.capabilities().native_post_invocation)
                    .map(|a| a.kind().as_str())
                    .collect();
                notes.push(format!(
                    "PostInvocation ({} rule(s)): native on {}; other agents use AfterTool / BeforeStop.",
                    ir.post_invocation.len(),
                    native.join(", "),
                ));
            }
            if !notes.is_empty() {
                println!("\nCapability Notes:");
                for n in notes {
                    println!("  - {n}");
                }
            }
        }
    }

    Ok(())
}

fn cmd_sdk_path(lang: SdkLang) -> Result<()> {
    match lang {
        SdkLang::Ts => {
            let mat = sdk::ensure_materialized_sdk()?;
            println!("{}", mat.entry_file.display());
        }
        SdkLang::Python => {
            let mat = sdk::ensure_materialized_python_sdk()?;
            println!("{}", mat.python_path_dir.display());
        }
    }
    Ok(())
}

/// If `cwd` is a linked git worktree (`.git` is a file containing `gitdir: <main>/.git/worktrees/<name>`),
/// return the main checkout root directory.
fn detect_linked_worktree_main_root(cwd: &std::path::Path) -> Option<PathBuf> {
    let dot_git = cwd.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let content = std::fs::read_to_string(&dot_git).ok()?;
    let gitdir = content.trim().strip_prefix("gitdir:")?.trim();
    let gitdir_path = if std::path::Path::new(gitdir).is_absolute() {
        PathBuf::from(gitdir)
    } else {
        cwd.join(gitdir)
    };
    // `<main>/.git/worktrees/<name>` -> parent -> `<main>/.git/worktrees` -> parent -> `<main>/.git` -> parent -> `<main>`
    let worktrees_dir = gitdir_path.parent()?;
    if worktrees_dir.file_name().and_then(|s| s.to_str()) != Some("worktrees") {
        return None;
    }
    let dot_git_dir = worktrees_dir.parent()?;
    dot_git_dir.parent().map(PathBuf::from)
}

fn cmd_skills(action: SkillsAction) -> Result<()> {
    let cwd = std::env::current_dir()?;
    match action {
        SkillsAction::List => {
            println!("Prompt Patrol Built-in Skills:");
            for (def, row) in skills::BUILTIN_SKILLS
                .iter()
                .zip(skills::list_status(&cwd).into_iter())
            {
                println!(
                    "  /{:<11} [{}] v{}  status={}  claude-link={}",
                    row.command_name,
                    def.id,
                    row.version,
                    row.status.as_str(),
                    if row.claude_linked { "yes" } else { "no" },
                );
                println!("    {}", def.description);
                println!("    path: {}", row.canonical_path.display());
            }
        }
        SkillsAction::Install { no_claude, force } => {
            let reports = skills::install_skills(&cwd, !no_claude, force)?;
            for sr in reports {
                match sr.claude_path {
                    Some(ref cp) => println!(
                        "[skill:{}] {} -> {} (claude link: {})",
                        sr.command_name,
                        sr.action.as_str(),
                        sr.canonical_path.display(),
                        cp.display()
                    ),
                    None => println!(
                        "[skill:{}] {} -> {}",
                        sr.command_name,
                        sr.action.as_str(),
                        sr.canonical_path.display()
                    ),
                }
            }
        }
        SkillsAction::Update { force } => {
            if skills::load_lock(&cwd).is_none() {
                println!(
                    "No managed skills installed in this workspace. Run `prompt-patrol skills install` first."
                );
                return Ok(());
            }
            let reports = skills::auto_update_if_enabled(&cwd, force)?;
            if reports.is_empty() {
                println!("All installed skills are already up to date.");
            } else {
                for sr in reports {
                    println!(
                        "[skill:{}] {} -> {}",
                        sr.command_name,
                        sr.action.as_str(),
                        sr.canonical_path.display()
                    );
                }
            }
        }
        SkillsAction::Remove => {
            let reports = skills::uninstall_skills(&cwd)?;
            if reports.is_empty() {
                println!("No managed skills found to remove.");
            } else {
                for sr in reports {
                    println!(
                        "[skill:{}] {} ({})",
                        sr.command_name,
                        sr.action.as_str(),
                        sr.canonical_path.display()
                    );
                }
            }
        }
    }
    Ok(())
}
